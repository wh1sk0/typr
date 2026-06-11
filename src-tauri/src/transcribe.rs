use crate::config::{Config, EnginePreference};
use crate::postprocess;
use crate::whisper::WhisperEngine;
use std::time::Duration;
use tracing::warn;

/// Transcribe audio using the configured engine preference.
/// Audio must be 16kHz mono f32 PCM.
pub async fn transcribe(
    audio: &[f32],
    config: &Config,
    whisper: &WhisperEngine,
    http: &reqwest::Client,
) -> Result<String, String> {
    match config.transcription_engine_for_processing() {
        EnginePreference::LocalOnly => transcribe_local(audio, config, whisper).await,
        EnginePreference::CloudOnly => {
            transcribe_groq(
                audio,
                config.groq_api_key.as_deref(),
                config.transcription_language_for_engine(),
                http,
            )
            .await
        }
        EnginePreference::LocalFirst => {
            match tokio::time::timeout(
                Duration::from_secs(10),
                transcribe_local(audio, config, whisper),
            )
            .await
            {
                Ok(Ok(text)) => Ok(text),
                Ok(Err(error)) => {
                    warn!(%error, "local whisper failed; falling back to groq");
                    transcribe_groq(
                        audio,
                        config.groq_api_key.as_deref(),
                        config.transcription_language_for_engine(),
                        http,
                    )
                    .await
                }
                Err(_) => {
                    warn!("local whisper timed out; falling back to groq");
                    transcribe_groq(
                        audio,
                        config.groq_api_key.as_deref(),
                        config.transcription_language_for_engine(),
                        http,
                    )
                    .await
                }
            }
        }
    }
}

async fn transcribe_local(
    audio: &[f32],
    config: &Config,
    whisper: &WhisperEngine,
) -> Result<String, String> {
    let prompt = postprocess::whisper_prompt(config);
    whisper
        .transcribe(
            audio,
            config.whisper_model_size,
            prompt.as_deref(),
            config.transcription_language_for_engine(),
        )
        .await
}

async fn transcribe_groq(
    audio: &[f32],
    api_key: Option<&str>,
    language: Option<&str>,
    http: &reqwest::Client,
) -> Result<String, String> {
    let api_key = api_key.ok_or("Groq API key not configured")?;

    let wav_data = encode_wav(audio, 16000)?;
    let part = reqwest::multipart::Part::bytes(wav_data)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|e| format!("MIME error: {}", e))?;

    let mut form = reqwest::multipart::Form::new()
        .part("file", part)
        .text("model", "whisper-large-v3-turbo")
        .text("response_format", "text");

    if let Some(language) = language.filter(|language| !language.is_empty()) {
        form = form.text("language", language.to_string());
    }

    let response = http
        .post("https://api.groq.com/openai/v1/audio/transcriptions")
        .header("Authorization", format!("Bearer {}", api_key))
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("Groq request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Groq API error {}: {}", status, body));
    }

    let text = response
        .text()
        .await
        .map_err(|e| format!("Failed to read Groq response: {}", e))?;

    Ok(text.trim().to_string())
}

/// Encode raw f32 PCM samples into a WAV byte buffer.
pub(crate) fn encode_wav(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, String> {
    let num_samples = samples.len() as u32;
    let byte_rate = sample_rate * 2;
    let data_size = num_samples * 2;
    let file_size = 36 + data_size;

    let mut buf = Vec::with_capacity(file_size as usize + 8);

    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");

    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());

    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_size.to_le_bytes());

    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let int_sample = (clamped * i16::MAX as f32) as i16;
        buf.extend_from_slice(&int_sample.to_le_bytes());
    }

    Ok(buf)
}
