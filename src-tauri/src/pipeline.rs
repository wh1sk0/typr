use crate::app_context::{self, AppContext};
use crate::audio::AudioCapture;
use crate::code_context::{self, CodeContext};
use crate::config::{Config, StyleCategory};
use crate::postprocess;
use crate::transcribe;
use crate::whisper::WhisperEngine;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tracing::{error, info, warn};

pub const STATUS_EVENT: &str = "typr://status";
pub const TRANSCRIPT_EVENT: &str = "typr://transcript";
pub const METRICS_EVENT: &str = "typr://metrics";
const FLOW_BAR_FLAT_AFTER_MS: u64 = 5_000;
const MICROPHONE_NOTICE_AFTER_MS: u64 = 15_000;
pub const NO_AUDIO_RECEIVED_NOTICE: &str = "No audio received";
pub const MICROPHONE_NOT_WORKING_NOTICE: &str = "Microphone is not working";
pub const NO_MICROPHONE_DETECTED_NOTICE: &str = "No microphone detected";
pub const SELECTED_MICROPHONE_UNAVAILABLE_NOTICE: &str = "Selected microphone is unavailable";
pub const MICROPHONE_UNAVAILABLE_NOTICE: &str = "Microphone unavailable";
pub const MICROPHONE_ERROR_NOTICE: &str = "Microphone error";

#[derive(Debug, Clone, serde::Serialize)]
pub struct TranscriptEvent {
    pub text: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DictationMetrics {
    pub recording_ms: u64,
    pub transcription_ms: u64,
    pub cleanup_ms: u64,
    pub paste_ms: Option<u64>,
    pub total_ms: u64,
    pub samples: usize,
    pub chars: usize,
    pub truncated: bool,
    pub paste_ok: Option<bool>,
    pub style_category: StyleCategory,
}

impl DictationMetrics {
    pub fn record_paste(&mut self, paste_ms: u64, paste_ok: bool) {
        self.paste_ms = Some(paste_ms);
        self.paste_ok = Some(paste_ok);
        self.total_ms = self.total_ms.saturating_add(paste_ms);
    }
}

pub struct ProcessedText {
    pub text: String,
    pub press_enter: bool,
    pub correction_terms: Vec<String>,
    pub metrics: DictationMetrics,
}

pub struct CancelledRecording {
    pub audio: Vec<f32>,
    pub recording_ms: u64,
}

pub struct FailedRecording {
    pub audio: Vec<f32>,
    pub recording_ms: u64,
    pub error: String,
}

/// Status updates emitted during the pipeline.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStatus {
    Idle,
    Recording,
    RecordingSilent,
    RecordingTruncated,
    Transcribing,
    Done,
    Notice(String),
    Error(String),
}

enum CaptureState {
    Idle,
    Recording {
        capture: AudioCapture,
        started_at: Instant,
        max_record_seconds: u32,
        app_context: Option<AppContext>,
        code_context: Option<CodeContext>,
    },
    Captured {
        audio: Vec<f32>,
        truncated: bool,
        recording_ms: u64,
        app_context: Option<AppContext>,
        code_context: Option<CodeContext>,
    },
}

/// Manages the recording and transcription pipeline.
pub struct Pipeline {
    app: AppHandle,
    capture: Arc<Mutex<CaptureState>>,
    failed_recording: Arc<Mutex<Option<FailedRecording>>>,
}

impl Pipeline {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            capture: Arc::new(Mutex::new(CaptureState::Idle)),
            failed_recording: Arc::new(Mutex::new(None)),
        }
    }

    /// Start recording audio in hold-to-talk mode.
    pub fn start_recording(&self, config: &Config) -> Result<(), String> {
        {
            let guard = self.capture.lock().map_err(|e| e.to_string())?;
            if !matches!(*guard, CaptureState::Idle) {
                return Ok(());
            }
        }
        self.clear_failed_recording();

        let app_context = detect_app_context_for_recording(config);
        let code_context = detect_code_context_for_recording(config, app_context.as_ref());
        let capture =
            match AudioCapture::start(config.mic_device.as_deref(), config.max_record_seconds) {
                Ok(capture) => capture,
                Err(error) => {
                    emit_status(
                        &self.app,
                        PipelineStatus::Notice(
                            microphone_start_failure_notice(&error, config.mic_device.as_deref())
                                .to_string(),
                        ),
                    );
                    return Err(error);
                }
            };
        let mut guard = self.capture.lock().map_err(|e| e.to_string())?;
        if !matches!(*guard, CaptureState::Idle) {
            let _ = capture.stop();
            return Ok(());
        }
        *guard = CaptureState::Recording {
            capture,
            started_at: Instant::now(),
            max_record_seconds: config.max_record_seconds,
            app_context,
            code_context,
        };
        drop(guard);

        emit_status(&self.app, PipelineStatus::Recording);
        self.spawn_recording_monitor();
        info!("recording started");
        Ok(())
    }

    /// Stop recording, transcribe, and return the final text.
    pub async fn stop_and_process(
        &self,
        config: &Config,
        whisper: &WhisperEngine,
        http: &reqwest::Client,
    ) -> Result<ProcessedText, String> {
        let result = self.stop_and_process_inner(config, whisper, http).await;
        match &result {
            Ok(_) => emit_status(&self.app, PipelineStatus::Done),
            Err(error) => emit_status(&self.app, PipelineStatus::Error(error.clone())),
        }
        result
    }

    pub async fn process_recovered_audio(
        &self,
        audio: Vec<f32>,
        recording_ms: u64,
        config: &Config,
        whisper: &WhisperEngine,
        http: &reqwest::Client,
    ) -> Result<ProcessedText, String> {
        let result = self
            .process_audio_inner(
                audio,
                false,
                recording_ms,
                config,
                whisper,
                http,
                None,
                None,
            )
            .await;
        match &result {
            Ok(_) => emit_status(&self.app, PipelineStatus::Done),
            Err(error) => emit_status(&self.app, PipelineStatus::Error(error.clone())),
        }
        result
    }

    pub async fn stop_and_transcribe_raw(
        &self,
        config: &Config,
        whisper: &WhisperEngine,
        http: &reqwest::Client,
    ) -> Result<String, String> {
        let (audio, truncated, _, _, _) = self.take_audio()?;

        if truncated {
            emit_status(&self.app, PipelineStatus::RecordingTruncated);
        }
        emit_status(&self.app, PipelineStatus::Transcribing);

        let raw_text = transcribe::transcribe(&audio, config, whisper, http).await?;
        let trimmed = raw_text.trim().to_string();
        if trimmed.is_empty() {
            return Err("No speech detected".to_string());
        }

        Ok(trimmed)
    }

    async fn stop_and_process_inner(
        &self,
        config: &Config,
        whisper: &WhisperEngine,
        http: &reqwest::Client,
    ) -> Result<ProcessedText, String> {
        let (audio, truncated, recording_ms, app_context, code_context) = self.take_audio()?;

        if truncated {
            emit_status(&self.app, PipelineStatus::RecordingTruncated);
        }

        let failed_audio = audio.clone();
        let result = self
            .process_audio_inner(
                audio,
                truncated,
                recording_ms,
                config,
                whisper,
                http,
                app_context.as_ref(),
                code_context.as_ref(),
            )
            .await;

        if let Err(error) = &result {
            self.remember_failed_recording(failed_audio, recording_ms, error.clone());
        }

        result
    }

    async fn process_audio_inner(
        &self,
        audio: Vec<f32>,
        truncated: bool,
        recording_ms: u64,
        config: &Config,
        whisper: &WhisperEngine,
        http: &reqwest::Client,
        app_context: Option<&AppContext>,
        code_context: Option<&CodeContext>,
    ) -> Result<ProcessedText, String> {
        emit_status(&self.app, PipelineStatus::Transcribing);

        let transcription_started = Instant::now();
        let raw_text = transcribe::transcribe(&audio, config, whisper, http).await?;
        let transcription_ms = duration_ms(transcription_started.elapsed());
        info!(
            duration_ms = transcription_ms,
            samples = audio.len(),
            "transcription finished"
        );

        let cleanup_started = Instant::now();
        let processing_config = config_for_processing(config, app_context, code_context);
        let processed_text = postprocess::process_text(&raw_text, &processing_config, http).await?;
        let cleanup_ms = duration_ms(cleanup_started.elapsed());
        if processed_text.text.is_empty() && !processed_text.press_enter {
            return Err("No speech detected".to_string());
        }

        emit_transcript(&self.app, &processed_text.text);
        let metrics = DictationMetrics {
            recording_ms,
            transcription_ms,
            cleanup_ms,
            paste_ms: None,
            total_ms: recording_ms
                .saturating_add(transcription_ms)
                .saturating_add(cleanup_ms),
            samples: audio.len(),
            chars: processed_text.text.chars().count(),
            truncated,
            paste_ok: None,
            style_category: processing_config.style_category,
        };

        Ok(ProcessedText {
            text: processed_text.text,
            press_enter: processed_text.press_enter,
            correction_terms: processed_text.correction_terms,
            metrics,
        })
    }

    fn take_audio(
        &self,
    ) -> Result<(Vec<f32>, bool, u64, Option<AppContext>, Option<CodeContext>), String> {
        let mut guard = self.capture.lock().map_err(|e| e.to_string())?;
        match std::mem::replace(&mut *guard, CaptureState::Idle) {
            CaptureState::Recording {
                capture,
                started_at,
                max_record_seconds: _,
                app_context,
                code_context,
            } => {
                let truncated = capture.is_truncated();
                Ok((
                    capture.stop()?,
                    truncated,
                    duration_ms(started_at.elapsed()),
                    app_context,
                    code_context,
                ))
            }
            CaptureState::Captured {
                audio,
                truncated,
                recording_ms,
                app_context,
                code_context,
            } => Ok((audio, truncated, recording_ms, app_context, code_context)),
            CaptureState::Idle => Err("Not currently recording".to_string()),
        }
    }

    pub fn has_audio_to_process(&self) -> bool {
        self.capture
            .lock()
            .map(|guard| {
                matches!(
                    *guard,
                    CaptureState::Recording { .. } | CaptureState::Captured { .. }
                )
            })
            .unwrap_or(false)
    }

    pub fn cancel_recording(&self) -> Result<Option<CancelledRecording>, String> {
        let mut guard = self.capture.lock().map_err(|e| e.to_string())?;
        match std::mem::replace(&mut *guard, CaptureState::Idle) {
            CaptureState::Recording {
                capture,
                started_at,
                ..
            } => match capture.stop() {
                Ok(audio) => Ok(Some(CancelledRecording {
                    audio,
                    recording_ms: duration_ms(started_at.elapsed()),
                })),
                Err(error) => Err(error),
            },
            CaptureState::Captured {
                audio,
                recording_ms,
                ..
            } => Ok(Some(CancelledRecording {
                audio,
                recording_ms,
            })),
            CaptureState::Idle => Ok(None),
        }
    }

    pub fn take_failed_recording(&self) -> Result<Option<FailedRecording>, String> {
        let mut failed = self
            .failed_recording
            .lock()
            .map_err(|e| format!("Failed recording lock error: {}", e))?;
        Ok(failed.take())
    }

    pub fn emit_idle(&self) {
        emit_status(&self.app, PipelineStatus::Idle);
    }

    fn remember_failed_recording(&self, audio: Vec<f32>, recording_ms: u64, error: String) {
        match self.failed_recording.lock() {
            Ok(mut failed) => {
                *failed = Some(FailedRecording {
                    audio,
                    recording_ms,
                    error,
                });
            }
            Err(error) => warn!(%error, "failed recording lock poisoned"),
        }
    }

    fn clear_failed_recording(&self) {
        match self.failed_recording.lock() {
            Ok(mut failed) => {
                *failed = None;
            }
            Err(error) => warn!(%error, "failed recording lock poisoned"),
        }
    }

    fn spawn_recording_monitor(&self) {
        let capture = Arc::clone(&self.capture);
        let app = self.app.clone();

        tauri::async_runtime::spawn(async move {
            let mut warning_emitted = false;
            let mut flat_waveform_emitted = false;
            let mut no_audio_notice_emitted = false;
            let mut microphone_notice_emitted = false;
            loop {
                tokio::time::sleep(Duration::from_millis(50)).await;
                let status = match capture.lock() {
                    Ok(guard) => match &*guard {
                        CaptureState::Recording {
                            capture,
                            started_at,
                            max_record_seconds,
                            ..
                        } => {
                            let elapsed_seconds = started_at.elapsed().as_secs();
                            let activity = capture.activity().unwrap_or_else(|error| {
                                warn!(%error, "failed to read capture activity");
                                crate::audio::AudioActivity {
                                    captured_ms: 0,
                                    silent_for_ms: 0,
                                    sound_detected: false,
                                }
                            });
                            (
                                capture.is_truncated(),
                                (!warning_emitted
                                    && recording_limit_warning_seconds(*max_record_seconds)
                                        .map(|threshold| elapsed_seconds >= u64::from(threshold))
                                        .unwrap_or(false))
                                .then_some(recording_limit_warning_message(*max_record_seconds)),
                                activity.silent_for_ms,
                            )
                        }
                        CaptureState::Idle | CaptureState::Captured { .. } => return,
                    },
                    Err(error) => {
                        error!(%error, "capture state lock poisoned");
                        emit_status(
                            &app,
                            PipelineStatus::Error("Audio state unavailable".to_string()),
                        );
                        return;
                    }
                };
                let (truncated, warning, silent_for_ms) = status;

                if let Some(message) = warning {
                    warning_emitted = true;
                    emit_status(&app, PipelineStatus::Notice(message));
                }

                if silent_for_ms >= FLOW_BAR_FLAT_AFTER_MS && !flat_waveform_emitted {
                    flat_waveform_emitted = true;
                    emit_status(&app, PipelineStatus::RecordingSilent);
                } else if silent_for_ms < FLOW_BAR_FLAT_AFTER_MS && flat_waveform_emitted {
                    flat_waveform_emitted = false;
                    no_audio_notice_emitted = false;
                    microphone_notice_emitted = false;
                    emit_status(&app, PipelineStatus::Recording);
                }

                if silent_for_ms >= FLOW_BAR_FLAT_AFTER_MS && !no_audio_notice_emitted {
                    no_audio_notice_emitted = true;
                    emit_status(
                        &app,
                        PipelineStatus::Notice(NO_AUDIO_RECEIVED_NOTICE.to_string()),
                    );
                }

                if silent_for_ms >= MICROPHONE_NOTICE_AFTER_MS && !microphone_notice_emitted {
                    microphone_notice_emitted = true;
                    emit_status(
                        &app,
                        PipelineStatus::Notice(MICROPHONE_NOT_WORKING_NOTICE.to_string()),
                    );
                }

                if !truncated {
                    continue;
                }

                let stopped = match capture.lock() {
                    Ok(mut guard) => match std::mem::replace(&mut *guard, CaptureState::Idle) {
                        CaptureState::Recording {
                            capture: active,
                            started_at,
                            max_record_seconds: _,
                            app_context,
                            code_context,
                        } => match active.stop() {
                            Ok(audio) => {
                                *guard = CaptureState::Captured {
                                    audio,
                                    truncated: true,
                                    recording_ms: duration_ms(started_at.elapsed()),
                                    app_context,
                                    code_context,
                                };
                                true
                            }
                            Err(error) => {
                                *guard = CaptureState::Idle;
                                emit_status(&app, PipelineStatus::Error(error));
                                true
                            }
                        },
                        other => {
                            *guard = other;
                            true
                        }
                    },
                    Err(error) => {
                        error!(%error, "capture state lock poisoned");
                        emit_status(
                            &app,
                            PipelineStatus::Error("Audio state unavailable".to_string()),
                        );
                        true
                    }
                };

                if stopped {
                    emit_status(&app, PipelineStatus::RecordingTruncated);
                    info!("recording stopped at configured cap");
                    return;
                }
            }
        });
    }
}

fn recording_limit_warning_seconds(max_record_seconds: u32) -> Option<u32> {
    max_record_seconds
        .checked_sub(60)
        .filter(|threshold| *threshold >= 60)
}

fn recording_limit_warning_message(max_record_seconds: u32) -> String {
    let remaining = max_record_seconds
        .saturating_sub(recording_limit_warning_seconds(max_record_seconds).unwrap_or(0));
    if remaining == 60 {
        "Recording will stop in 1 minute.".to_string()
    } else {
        format!("Recording will stop in {} seconds.", remaining)
    }
}

pub fn microphone_start_failure_notice(error: &str, configured_mic: Option<&str>) -> &'static str {
    let error = error.to_lowercase();
    let has_configured_mic = configured_mic
        .map(|mic| !mic.trim().is_empty())
        .unwrap_or(false);

    if error.contains("no default input device")
        || error.contains("no input device")
        || error.contains("failed to list devices")
    {
        NO_MICROPHONE_DETECTED_NOTICE
    } else if has_configured_mic && error.contains("not found") {
        SELECTED_MICROPHONE_UNAVAILABLE_NOTICE
    } else if error.contains("failed to start stream")
        || error.contains("failed to build stream")
        || error.contains("no supported input config")
        || error.contains("busy")
        || error.contains("in use")
        || error.contains("unavailable")
    {
        MICROPHONE_UNAVAILABLE_NOTICE
    } else {
        MICROPHONE_ERROR_NOTICE
    }
}

fn detect_app_context_for_recording(config: &Config) -> Option<AppContext> {
    if !config.auto_style_category
        && !config.file_tagging.enabled
        && !config.variable_recognition.enabled
    {
        return None;
    }

    match app_context::current_app_context() {
        Some(context) => {
            let category = app_context::detect_style_category(&context);
            let supports_file_tagging = app_context::supports_file_tagging(&context);
            let supports_variable_recognition =
                app_context::supports_variable_recognition(&context);
            info!(
                app_name = %context.app_name,
                window_title = ?context.window_title,
                bundle_id = ?context.bundle_id,
                ?category,
                supports_file_tagging,
                supports_variable_recognition,
                "detected active app context"
            );
            Some(context)
        }
        None => {
            info!("active app context unavailable; using configured flow style category and disabling context-gated features");
            None
        }
    }
}

fn detect_code_context_for_recording(
    config: &Config,
    recorded_context: Option<&AppContext>,
) -> Option<CodeContext> {
    if !config.file_tagging.enabled && !config.variable_recognition.enabled {
        return None;
    }

    let context = recorded_context?;
    let code_context = code_context::collect_for_context(context);
    if code_context.is_none() {
        info!("active IDE code context unavailable; using configured Vibe Coding entries");
    }
    code_context
}

fn config_for_processing(
    config: &Config,
    recorded_context: Option<&AppContext>,
    code_context: Option<&CodeContext>,
) -> Config {
    let mut processing_config = config.clone();

    if processing_config.auto_style_category {
        if let Some(context) = recorded_context {
            processing_config.style_category = app_context::detect_style_category(context);
        }
    }

    if processing_config.file_tagging.enabled {
        processing_config.file_tagging.enabled = recorded_context
            .map(app_context::supports_file_tagging)
            .unwrap_or(false);
        if processing_config.file_tagging.enabled {
            if let Some(code_context) = code_context {
                merge_context_values(
                    &mut processing_config.file_tagging.files,
                    &code_context.files,
                );
            }
        }
    }

    if processing_config.variable_recognition.enabled {
        processing_config.variable_recognition.enabled = recorded_context
            .map(app_context::supports_variable_recognition)
            .unwrap_or(false);
        if processing_config.variable_recognition.enabled {
            if let Some(code_context) = code_context {
                merge_context_values(
                    &mut processing_config.variable_recognition.symbols,
                    &code_context.symbols,
                );
            }
        }
    }

    processing_config.suppress_french_typographic_spacing = recorded_context
        .map(app_context::is_developer_context)
        .unwrap_or(false);

    processing_config
}

fn merge_context_values(values: &mut Vec<String>, context_values: &[String]) {
    for value in context_values {
        let trimmed = value.trim();
        if trimmed.is_empty()
            || values
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(trimmed))
        {
            continue;
        }
        values.push(trimmed.to_string());
    }
}

pub fn emit_status(app: &AppHandle, status: PipelineStatus) {
    if let Err(error) = app.emit(STATUS_EVENT, status) {
        warn!(%error, "failed to emit status event");
    }
}

pub fn emit_metrics(app: &AppHandle, metrics: DictationMetrics) {
    info!(
        recording_ms = metrics.recording_ms,
        transcription_ms = metrics.transcription_ms,
        cleanup_ms = metrics.cleanup_ms,
        paste_ms = metrics.paste_ms.unwrap_or_default(),
        total_ms = metrics.total_ms,
        samples = metrics.samples,
        chars = metrics.chars,
        truncated = metrics.truncated,
        paste_ok = metrics.paste_ok.unwrap_or(false),
        ?metrics.style_category,
        "dictation metrics"
    );
    if let Err(error) = app.emit(METRICS_EVENT, metrics) {
        warn!(%error, "failed to emit metrics event");
    }
}

fn emit_transcript(app: &AppHandle, text: &str) {
    let event = TranscriptEvent {
        text: text.to_string(),
    };
    if let Err(error) = app.emit(TRANSCRIPT_EVENT, event) {
        warn!(%error, "failed to emit transcript event");
    }
}

pub fn duration_ms(duration: Duration) -> u64 {
    duration.as_millis().try_into().unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{FileTaggingConfig, StyleCategory, VariableRecognitionConfig};

    #[test]
    fn auto_style_category_uses_recorded_app_context() {
        let config = Config {
            style_category: StyleCategory::Other,
            auto_style_category: true,
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Slack".to_string(),
            window_title: None,
            bundle_id: Some("com.tinyspeck.slackmacgap".to_string()),
        };

        let processing_config = config_for_processing(&config, Some(&context), None);

        assert_eq!(processing_config.style_category, StyleCategory::Work);
    }

    #[test]
    fn flow_recording_warning_fires_at_nineteen_minutes() {
        assert_eq!(recording_limit_warning_seconds(20 * 60), Some(19 * 60));
        assert_eq!(
            recording_limit_warning_message(20 * 60),
            "Recording will stop in 1 minute."
        );
    }

    #[test]
    fn microphone_silence_thresholds_match_flow_bar_behavior() {
        assert_eq!(FLOW_BAR_FLAT_AFTER_MS, 5_000);
        assert_eq!(MICROPHONE_NOTICE_AFTER_MS, 15_000);
        assert_eq!(NO_AUDIO_RECEIVED_NOTICE, "No audio received");
        assert_eq!(MICROPHONE_NOT_WORKING_NOTICE, "Microphone is not working");
    }

    #[test]
    fn microphone_start_failures_map_to_flow_style_notices() {
        assert_eq!(
            microphone_start_failure_notice("No default input device", None),
            "No microphone detected"
        );
        assert_eq!(
            microphone_start_failure_notice("Device 'USB Mic' not found", Some("USB Mic")),
            "Selected microphone is unavailable"
        );
        assert_eq!(
            microphone_start_failure_notice("Failed to start stream: device is busy", None),
            "Microphone unavailable"
        );
        assert_eq!(
            microphone_start_failure_notice("Unsupported sample format: I24", None),
            "Microphone error"
        );
    }

    #[test]
    fn shorter_custom_recording_caps_warn_one_minute_before_stop() {
        assert_eq!(recording_limit_warning_seconds(5 * 60), Some(4 * 60));
        assert_eq!(recording_limit_warning_seconds(30), None);
    }

    #[test]
    fn manual_style_category_ignores_recorded_app_context() {
        let config = Config {
            style_category: StyleCategory::Email,
            auto_style_category: false,
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Messages".to_string(),
            window_title: None,
            bundle_id: Some("com.apple.MobileSMS".to_string()),
        };

        let processing_config = config_for_processing(&config, Some(&context), None);

        assert_eq!(processing_config.style_category, StyleCategory::Email);
    }

    #[test]
    fn file_tagging_stays_enabled_in_cursor() {
        let config = Config {
            file_tagging: FileTaggingConfig {
                enabled: true,
                files: vec!["index.ts".to_string()],
            },
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Cursor".to_string(),
            window_title: Some("typr - Cursor".to_string()),
            bundle_id: Some("com.todesktop.230313mzl4w4u92".to_string()),
        };

        let processing_config = config_for_processing(&config, Some(&context), None);

        assert!(processing_config.file_tagging.enabled);
    }

    #[test]
    fn file_tagging_is_disabled_outside_cursor_and_windsurf() {
        let config = Config {
            file_tagging: FileTaggingConfig {
                enabled: true,
                files: vec!["index.ts".to_string()],
            },
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Slack".to_string(),
            window_title: None,
            bundle_id: Some("com.tinyspeck.slackmacgap".to_string()),
        };

        let processing_config = config_for_processing(&config, Some(&context), None);

        assert!(!processing_config.file_tagging.enabled);
    }

    #[test]
    fn file_tagging_is_disabled_in_vscode() {
        let config = Config {
            file_tagging: FileTaggingConfig {
                enabled: true,
                files: vec!["index.ts".to_string()],
            },
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Visual Studio Code".to_string(),
            window_title: Some("typr - Visual Studio Code".to_string()),
            bundle_id: Some("com.microsoft.VSCode".to_string()),
        };

        let processing_config = config_for_processing(&config, Some(&context), None);

        assert!(!processing_config.file_tagging.enabled);
    }

    #[test]
    fn file_tagging_is_disabled_in_cursor_terminal_windows() {
        let config = Config {
            file_tagging: FileTaggingConfig {
                enabled: true,
                files: vec!["index.ts".to_string()],
            },
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Cursor".to_string(),
            window_title: Some("Terminal - zsh - Cursor".to_string()),
            bundle_id: Some("com.todesktop.230313mzl4w4u92".to_string()),
        };

        let processing_config = config_for_processing(&config, Some(&context), None);

        assert!(!processing_config.file_tagging.enabled);
    }

    #[test]
    fn variable_recognition_stays_enabled_in_supported_ide_editors() {
        let config = Config {
            variable_recognition: VariableRecognitionConfig {
                enabled: true,
                symbols: vec!["clearPasteboard".to_string()],
            },
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Visual Studio Code".to_string(),
            window_title: Some("paste.rs - Visual Studio Code".to_string()),
            bundle_id: Some("com.microsoft.VSCode".to_string()),
        };

        let processing_config = config_for_processing(&config, Some(&context), None);

        assert!(processing_config.variable_recognition.enabled);
    }

    #[test]
    fn active_code_context_extends_vibe_coding_symbols_and_files() {
        let config = Config {
            file_tagging: FileTaggingConfig {
                enabled: true,
                files: vec!["configured.ts".to_string()],
            },
            variable_recognition: VariableRecognitionConfig {
                enabled: true,
                symbols: vec!["configuredSymbol".to_string()],
            },
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Cursor".to_string(),
            window_title: Some("main.rs - Cursor".to_string()),
            bundle_id: Some("com.todesktop.230313mzl4w4u92".to_string()),
        };
        let code_context = CodeContext {
            symbols: vec![
                "activeEditorSymbol".to_string(),
                "configuredSymbol".to_string(),
            ],
            files: vec!["main.rs".to_string(), "configured.ts".to_string()],
        };

        let processing_config = config_for_processing(&config, Some(&context), Some(&code_context));

        assert_eq!(
            processing_config.variable_recognition.symbols,
            vec!["configuredSymbol", "activeEditorSymbol"]
        );
        assert_eq!(
            processing_config.file_tagging.files,
            vec!["configured.ts", "main.rs"]
        );
    }

    #[test]
    fn variable_recognition_is_disabled_outside_supported_ide_editors() {
        let config = Config {
            variable_recognition: VariableRecognitionConfig {
                enabled: true,
                symbols: vec!["clearPasteboard".to_string()],
            },
            ..Config::default()
        };
        let context = AppContext {
            app_name: "Slack".to_string(),
            window_title: Some("Studio Resonate".to_string()),
            bundle_id: Some("com.tinyspeck.slackmacgap".to_string()),
        };

        let processing_config = config_for_processing(&config, Some(&context), None);

        assert!(!processing_config.variable_recognition.enabled);
    }

    #[test]
    fn french_typographic_spacing_is_suppressed_in_developer_contexts() {
        let config = Config {
            transcription_languages: crate::config::TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["fr".to_string()],
            },
            ..Config::default()
        };
        let cursor_context = AppContext {
            app_name: "Cursor".to_string(),
            window_title: Some("main.rs".to_string()),
            bundle_id: Some("com.todesktop.230313mzl4w4u92".to_string()),
        };
        let processing_config = config_for_processing(&config, Some(&cursor_context), None);

        assert!(processing_config.suppress_french_typographic_spacing);
        assert!(!processing_config.uses_french_typographic_spacing());
    }
}
