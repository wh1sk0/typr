use crate::audio;
use crate::config::{self, Config, EnginePreference, ScratchpadConfig, WhisperModelSize};
use crate::dictionary_import::{import_dictionary_csv, DictionaryImportReport};
use crate::model_manager;
use crate::paste::PasteController;
use crate::pipeline::Pipeline;
use crate::transcript_history::{TranscriptHistory, TranscriptRecord};
use crate::usage_stats::{UsageStatsSnapshot, UsageStatsStore};
use crate::whisper::WhisperEngine;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, State};
use tracing::{info, warn};

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct TransformDiff {
    pub rule_name: String,
    pub original_text: String,
    pub transformed_text: String,
}

pub struct AppState {
    pub pipeline: Pipeline,
    pub config: Mutex<Config>,
    pub whisper: WhisperEngine,
    pub http: reqwest::Client,
    pub paste: PasteController,
    pub transcripts: TranscriptHistory,
    pub usage: UsageStatsStore,
    pub last_transform_diff: Mutex<Option<TransformDiff>>,
}

impl AppState {
    pub fn new(app: AppHandle) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120))
            .build()
            .unwrap_or_else(|error| {
                warn!(%error, "failed to build configured http client; using default");
                reqwest::Client::new()
            });

        Self {
            pipeline: Pipeline::new(app),
            config: Mutex::new(config::load_config()),
            whisper: WhisperEngine::new(),
            http,
            paste: PasteController::new(),
            transcripts: TranscriptHistory::default(),
            usage: UsageStatsStore::default(),
            last_transform_diff: Mutex::new(None),
        }
    }
}

#[tauri::command]
pub fn get_config(state: State<AppState>) -> Result<Config, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?;
    Ok(config.clone())
}

#[tauri::command]
pub async fn save_config_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    config: Config,
) -> Result<(), String> {
    crate::sync_configured_scratchpad_shortcut(&app, &config)?;
    config::save_config(&config)?;

    let previous = {
        let mut current = state.config.lock().map_err(|e| e.to_string())?;
        let previous = current.clone();
        *current = config.clone();
        previous
    };
    crate::sync_focus_mode_after_config_save(&app, &config)?;
    sync_scratchpad_index_without_blocking_save(&config);

    let should_preload = previous.whisper_model_size != config.whisper_model_size
        && config.whisper_engine != EnginePreference::CloudOnly;

    if should_preload {
        let whisper = state.whisper.clone();
        let model_size = config.whisper_model_size;
        tauri::async_runtime::spawn(async move {
            if let Err(error) = whisper.preload(model_size).await {
                warn!(%error, "failed to preload whisper model after settings change");
            }
        });
    }

    state.transcripts.records(config.local_data_storage)?;

    Ok(())
}

#[tauri::command]
pub async fn save_scratchpad_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    scratchpad: ScratchpadConfig,
) -> Result<(), String> {
    let config = {
        let current = state.config.lock().map_err(|e| e.to_string())?;
        let mut config = current.clone();
        config.scratchpad = scratchpad;
        config
    };

    crate::sync_configured_scratchpad_shortcut(&app, &config)?;
    config::save_config(&config)?;
    sync_scratchpad_index_without_blocking_save(&config);

    let mut current = state.config.lock().map_err(|e| e.to_string())?;
    *current = config;

    Ok(())
}

fn sync_scratchpad_index_without_blocking_save(config: &Config) {
    match crate::scratchpad_index::sync_scratchpad_index_for_config(config) {
        Ok(Some(path)) => {
            info!(path = %path.display(), "updated Scratchpad Spotlight export");
        }
        Ok(None) => {
            info!("Scratchpad Spotlight export disabled");
        }
        Err(error) => {
            warn!(%error, "failed to update Scratchpad Spotlight export");
        }
    }
}

#[tauri::command]
pub fn import_dictionary_csv_cmd(
    state: State<'_, AppState>,
    csv: String,
) -> Result<DictionaryImportReport, String> {
    let (next_config, report) = {
        let current = state.config.lock().map_err(|e| e.to_string())?;
        let mut next_config = current.clone();
        let report = import_dictionary_csv(&mut next_config, &csv);
        (next_config, report)
    };

    config::save_config(&next_config)?;

    let mut current = state.config.lock().map_err(|e| e.to_string())?;
    *current = next_config;

    Ok(report)
}

#[tauri::command]
pub fn list_microphones() -> Vec<String> {
    audio::list_input_devices()
}

#[tauri::command]
pub async fn start_recording(state: State<'_, AppState>) -> Result<(), String> {
    let config = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.clone()
    };
    state.pipeline.start_recording(&config)
}

#[tauri::command]
pub async fn stop_recording(state: State<'_, AppState>) -> Result<String, String> {
    let config = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.clone()
    };

    let processed = match state
        .pipeline
        .stop_and_process(&config, &state.whisper, &state.http)
        .await
    {
        Ok(processed) => processed,
        Err(error) => {
            save_failed_recording_for_history(&state, &config, &error);
            return Err(error);
        }
    };
    state
        .transcripts
        .remember_with_policy(&processed.text, config.local_data_storage)?;
    state.usage.record_with_corrections(
        &processed.text,
        processed.metrics.recording_ms,
        processed.metrics.style_category,
        &processed.correction_terms,
    )?;
    crate::auto_dictionary::learn_and_save(
        &state.config,
        &processed.text,
        &processed.correction_terms,
    )?;
    Ok(processed.text)
}

#[tauri::command]
pub fn get_usage_stats_cmd(state: State<'_, AppState>) -> Result<UsageStatsSnapshot, String> {
    let policy = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.local_data_storage
    };
    let transcript_texts = state
        .transcripts
        .records(policy)?
        .into_iter()
        .map(|record| record.text)
        .collect::<Vec<_>>();

    state
        .usage
        .snapshot_with_transcripts(policy, &transcript_texts)
}

#[tauri::command]
pub fn get_transcript_history_cmd(
    state: State<'_, AppState>,
) -> Result<Vec<TranscriptRecord>, String> {
    let policy = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.local_data_storage
    };

    state.transcripts.records(policy)
}

#[tauri::command]
pub fn delete_transcript_history_item_cmd(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let policy = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.local_data_storage
    };

    state.transcripts.delete(&id, policy)
}

#[tauri::command]
pub async fn recover_transcript_history_item_cmd(
    state: State<'_, AppState>,
    id: String,
) -> Result<TranscriptRecord, String> {
    let config = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.clone()
    };
    let audio = state
        .transcripts
        .recoverable_audio(&id, config.local_data_storage)?;
    let processed = state
        .pipeline
        .process_recovered_audio(
            audio.samples,
            audio.recording_ms,
            &config,
            &state.whisper,
            &state.http,
        )
        .await?;
    let record =
        state
            .transcripts
            .mark_recovered(&id, &processed.text, config.local_data_storage)?;
    state.usage.record_with_corrections(
        &processed.text,
        processed.metrics.recording_ms,
        processed.metrics.style_category,
        &processed.correction_terms,
    )?;
    crate::auto_dictionary::learn_and_save(
        &state.config,
        &processed.text,
        &processed.correction_terms,
    )?;
    Ok(record)
}

#[tauri::command]
pub fn download_transcript_history_audio_cmd(
    state: State<'_, AppState>,
    id: String,
) -> Result<String, String> {
    let policy = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.local_data_storage
    };
    let audio = state.transcripts.recoverable_audio(&id, policy)?;
    let wav = crate::transcribe::encode_wav(&audio.samples, 16_000)?;
    let download_dir = dirs::download_dir()
        .or_else(dirs::data_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Typr");
    fs::create_dir_all(&download_dir)
        .map_err(|e| format!("Failed to create Typr downloads dir: {}", e))?;
    let path = download_dir.join(format!("{}.wav", sanitize_filename(&id)));
    fs::write(&path, wav).map_err(|e| format!("Failed to write recovery audio: {}", e))?;
    Ok(path.to_string_lossy().to_string())
}

fn save_failed_recording_for_history(state: &AppState, config: &Config, error: &str) {
    let failed = match state.pipeline.take_failed_recording() {
        Ok(Some(failed)) => failed,
        Ok(None) => return,
        Err(error) => {
            warn!(%error, "failed to read failed recording");
            return;
        }
    };

    if let Err(save_error) = state.transcripts.remember_failed_audio_with_policy(
        &failed.audio,
        failed.recording_ms,
        error,
        config.local_data_storage,
    ) {
        warn!(%save_error, "failed to save failed recording");
    }
}

fn sanitize_filename(value: &str) -> String {
    let sanitized = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();

    if sanitized.is_empty() {
        "typr-recovery-audio".to_string()
    } else {
        sanitized
    }
}

#[tauri::command]
pub fn is_model_downloaded(size: String) -> bool {
    let Some(model_size) = WhisperModelSize::from_key(&size) else {
        return false;
    };
    model_manager::model_exists(&model_size)
}

#[tauri::command]
pub async fn download_model(state: State<'_, AppState>, size: String) -> Result<String, String> {
    let model_size =
        WhisperModelSize::from_key(&size).ok_or_else(|| format!("Unknown model size: {}", size))?;
    let path = model_manager::download_model(&model_size, &state.http).await?;

    let should_preload = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.whisper_model_size == model_size
            && config.whisper_engine != EnginePreference::CloudOnly
    };

    if should_preload {
        state.whisper.preload(model_size).await?;
    }

    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn open_accessibility_settings() -> Result<(), String> {
    info!("opening macOS accessibility settings");
    Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn()
        .map_err(|e| format!("Failed to open System Settings: {}", e))?;
    Ok(())
}

#[tauri::command]
pub fn open_sound_settings() -> Result<(), String> {
    info!("opening macOS sound settings");
    Command::new("open")
        .arg("x-apple.systempreferences:com.apple.Sound-Settings.extension")
        .spawn()
        .map_err(|e| format!("Failed to open Sound Settings: {}", e))?;
    Ok(())
}
