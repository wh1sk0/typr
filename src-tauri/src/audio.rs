use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tracing::{info, warn};

const TARGET_SAMPLE_RATE: u32 = 16_000;
const ACTIVITY_WINDOW_SAMPLES: usize = TARGET_SAMPLE_RATE as usize / 10;
const AUDIO_ACTIVITY_RMS_THRESHOLD: f32 = 0.0008;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioActivity {
    pub captured_ms: u64,
    pub silent_for_ms: u64,
    pub sound_detected: bool,
}

/// Returns a list of available input device names.
pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|devices| devices.filter_map(|device| device.name().ok()).collect())
        .unwrap_or_default()
}

/// Get an input device by name, or the default if name is None.
fn get_device(name: Option<&str>) -> Result<Device, String> {
    let host = cpal::default_host();
    match name {
        Some(name) => host
            .input_devices()
            .map_err(|e| format!("Failed to list devices: {}", e))?
            .find(|device| device.name().ok().as_deref() == Some(name))
            .ok_or_else(|| format!("Device '{}' not found", name)),
        None => host
            .default_input_device()
            .ok_or_else(|| "No default input device".to_string()),
    }
}

/// cpal's dynamic Stream is not Send across every platform. Typr is macOS-only,
/// and the stream is only moved into/out of Pipeline's mutex so it can be
/// stopped cleanly from the Tokio task that owns the recording state.
struct SendStream(Stream);
unsafe impl Send for SendStream {}

impl SendStream {
    fn stop(self) {
        drop(self.0);
    }
}

/// Captured audio buffer that stores capped 16kHz mono f32 samples.
pub struct AudioCapture {
    buffer: Arc<Mutex<CaptureBuffer>>,
    stream: Option<SendStream>,
    truncated: Arc<AtomicBool>,
}

impl AudioCapture {
    /// Start capturing audio from the specified device (or default).
    pub fn start(device_name: Option<&str>, max_record_seconds: u32) -> Result<Self, String> {
        let device = get_device(device_name)?;
        let supported_config = device
            .default_input_config()
            .map_err(|e| format!("No supported input config: {}", e))?;

        let source_sample_rate = supported_config.sample_rate().0;
        let channels = supported_config.channels() as usize;
        let sample_format = supported_config.sample_format();
        let config: StreamConfig = supported_config.into();
        let max_samples = max_record_seconds.max(1) as usize * TARGET_SAMPLE_RATE as usize;
        let truncated = Arc::new(AtomicBool::new(false));
        let buffer = Arc::new(Mutex::new(CaptureBuffer::new(
            source_sample_rate,
            max_samples,
            Arc::clone(&truncated),
        )));

        info!(
            sample_rate = source_sample_rate,
            channels, max_record_seconds, "starting audio capture"
        );

        let stream = match sample_format {
            SampleFormat::F32 => {
                let buffer = Arc::clone(&buffer);
                device.build_input_stream(
                    &config,
                    move |data: &[f32], _| push_f32(data, channels, &buffer),
                    log_stream_error,
                    None,
                )
            }
            SampleFormat::I16 => {
                let buffer = Arc::clone(&buffer);
                device.build_input_stream(
                    &config,
                    move |data: &[i16], _| push_i16(data, channels, &buffer),
                    log_stream_error,
                    None,
                )
            }
            SampleFormat::U16 => {
                let buffer = Arc::clone(&buffer);
                device.build_input_stream(
                    &config,
                    move |data: &[u16], _| push_u16(data, channels, &buffer),
                    log_stream_error,
                    None,
                )
            }
            format => return Err(format!("Unsupported sample format: {:?}", format)),
        }
        .map_err(|e| format!("Failed to build stream: {}", e))?;

        stream
            .play()
            .map_err(|e| format!("Failed to start stream: {}", e))?;

        Ok(Self {
            buffer,
            stream: Some(SendStream(stream)),
            truncated,
        })
    }

    pub fn is_truncated(&self) -> bool {
        self.truncated.load(Ordering::Relaxed)
    }

    pub fn activity(&self) -> Result<AudioActivity, String> {
        let buffer = self
            .buffer
            .lock()
            .map_err(|e| format!("Lock error: {}", e))?;
        Ok(buffer.activity())
    }

    /// Stop capturing and return capped 16kHz mono f32 samples.
    pub fn stop(mut self) -> Result<Vec<f32>, String> {
        if let Some(stream) = self.stream.take() {
            stream.stop();
        }

        let mut buffer = self
            .buffer
            .lock()
            .map_err(|e| format!("Lock error: {}", e))?;
        let samples = std::mem::take(&mut buffer.samples);
        if samples.is_empty() {
            return Err("No audio captured".to_string());
        }

        Ok(samples)
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        if let Some(stream) = self.stream.take() {
            stream.stop();
        }
    }
}

struct CaptureBuffer {
    samples: Vec<f32>,
    max_samples: usize,
    truncated: Arc<AtomicBool>,
    source_sample_rate: f64,
    input_index: f64,
    next_output_at: f64,
    last_sample: Option<f32>,
    activity_energy: f64,
    activity_samples: usize,
    sound_detected: bool,
    last_sound_output_index: usize,
}

impl CaptureBuffer {
    fn new(source_sample_rate: u32, max_samples: usize, truncated: Arc<AtomicBool>) -> Self {
        Self {
            samples: Vec::with_capacity(max_samples),
            max_samples,
            truncated,
            source_sample_rate: source_sample_rate as f64,
            input_index: 0.0,
            next_output_at: 0.0,
            last_sample: None,
            activity_energy: 0.0,
            activity_samples: 0,
            sound_detected: false,
            last_sound_output_index: 0,
        }
    }

    fn push_mono(&mut self, sample: f32) -> bool {
        if self.samples.len() >= self.max_samples {
            self.truncated.store(true, Ordering::Relaxed);
            return false;
        }

        let current_index = self.input_index;
        if let Some(previous) = self.last_sample {
            while self.next_output_at <= current_index {
                let t = (self.next_output_at - (current_index - 1.0)).clamp(0.0, 1.0) as f32;
                let output = previous + (sample - previous) * t;
                if !self.push_output(output) {
                    return false;
                }
                self.next_output_at += self.source_sample_rate / TARGET_SAMPLE_RATE as f64;
            }
        } else if self.next_output_at <= current_index {
            if !self.push_output(sample) {
                return false;
            }
            self.next_output_at += self.source_sample_rate / TARGET_SAMPLE_RATE as f64;
        }

        self.last_sample = Some(sample);
        self.input_index += 1.0;
        true
    }

    fn push_output(&mut self, sample: f32) -> bool {
        if self.samples.len() >= self.max_samples {
            self.truncated.store(true, Ordering::Relaxed);
            return false;
        }
        self.samples.push(sample);
        self.observe_activity(sample);
        true
    }

    fn observe_activity(&mut self, sample: f32) {
        self.activity_energy += f64::from(sample * sample);
        self.activity_samples += 1;

        if self.activity_samples < ACTIVITY_WINDOW_SAMPLES {
            return;
        }

        let rms = (self.activity_energy / self.activity_samples as f64).sqrt() as f32;
        if rms >= AUDIO_ACTIVITY_RMS_THRESHOLD {
            self.sound_detected = true;
            self.last_sound_output_index = self.samples.len();
        }

        self.activity_energy = 0.0;
        self.activity_samples = 0;
    }

    fn activity(&self) -> AudioActivity {
        let captured_ms = samples_to_ms(self.samples.len());
        let silent_samples = if self.sound_detected {
            self.samples
                .len()
                .saturating_sub(self.last_sound_output_index)
        } else {
            self.samples.len()
        };

        AudioActivity {
            captured_ms,
            silent_for_ms: samples_to_ms(silent_samples),
            sound_detected: self.sound_detected,
        }
    }
}

fn samples_to_ms(samples: usize) -> u64 {
    ((samples as u128 * 1_000) / TARGET_SAMPLE_RATE as u128)
        .try_into()
        .unwrap_or(u64::MAX)
}

fn push_f32(data: &[f32], channels: usize, buffer: &Arc<Mutex<CaptureBuffer>>) {
    with_buffer(buffer, |capture| {
        for frame in data.chunks(channels) {
            let mono = frame.iter().copied().sum::<f32>() / channels as f32;
            if !capture.push_mono(mono) {
                break;
            }
        }
    });
}

fn push_i16(data: &[i16], channels: usize, buffer: &Arc<Mutex<CaptureBuffer>>) {
    with_buffer(buffer, |capture| {
        for frame in data.chunks(channels) {
            let mono = frame
                .iter()
                .map(|&sample| sample as f32 / i16::MAX as f32)
                .sum::<f32>()
                / channels as f32;
            if !capture.push_mono(mono) {
                break;
            }
        }
    });
}

fn push_u16(data: &[u16], channels: usize, buffer: &Arc<Mutex<CaptureBuffer>>) {
    with_buffer(buffer, |capture| {
        for frame in data.chunks(channels) {
            let mono = frame
                .iter()
                .map(|&sample| (sample as f32 / u16::MAX as f32) * 2.0 - 1.0)
                .sum::<f32>()
                / channels as f32;
            if !capture.push_mono(mono) {
                break;
            }
        }
    });
}

fn with_buffer(buffer: &Arc<Mutex<CaptureBuffer>>, write: impl FnOnce(&mut CaptureBuffer)) {
    match buffer.lock() {
        Ok(mut guard) => write(&mut guard),
        Err(error) => warn!(%error, "audio buffer lock poisoned"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_initial_near_silence_until_activity_is_detected() {
        let truncated = Arc::new(AtomicBool::new(false));
        let mut buffer =
            CaptureBuffer::new(TARGET_SAMPLE_RATE, TARGET_SAMPLE_RATE as usize, truncated);

        for _ in 0..TARGET_SAMPLE_RATE {
            buffer.push_output(0.0);
        }

        assert_eq!(
            buffer.activity(),
            AudioActivity {
                captured_ms: 1_000,
                silent_for_ms: 1_000,
                sound_detected: false,
            }
        );
    }

    #[test]
    fn resets_silence_duration_after_audible_activity() {
        let truncated = Arc::new(AtomicBool::new(false));
        let mut buffer = CaptureBuffer::new(
            TARGET_SAMPLE_RATE,
            (TARGET_SAMPLE_RATE * 2) as usize,
            truncated,
        );

        for _ in 0..ACTIVITY_WINDOW_SAMPLES {
            buffer.push_output(0.01);
        }
        for _ in 0..(TARGET_SAMPLE_RATE / 2) {
            buffer.push_output(0.0);
        }

        let activity = buffer.activity();
        assert!(activity.sound_detected);
        assert_eq!(activity.captured_ms, 600);
        assert_eq!(activity.silent_for_ms, 500);
    }
}

fn log_stream_error(error: cpal::StreamError) {
    warn!(%error, "audio stream error");
}
