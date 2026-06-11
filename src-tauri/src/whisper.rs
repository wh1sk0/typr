use crate::config::WhisperModelSize;
use crate::model_manager;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, warn};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

#[derive(Clone, Default)]
pub struct WhisperEngine {
    loaded: Arc<RwLock<Option<LoadedModel>>>,
}

#[derive(Clone)]
struct LoadedModel {
    size: WhisperModelSize,
    context: Arc<WhisperContext>,
}

impl WhisperEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn preload(&self, model_size: WhisperModelSize) -> Result<(), String> {
        self.context_for(model_size).await.map(|_| ())
    }

    pub async fn transcribe(
        &self,
        pcm: &[f32],
        model_size: WhisperModelSize,
        initial_prompt: Option<&str>,
        language: Option<&str>,
    ) -> Result<String, String> {
        let context = self.context_for(model_size).await?;
        let audio = pcm.to_vec();
        let prompt = initial_prompt.map(str::to_string);
        let language = language.map(str::to_string);

        tokio::task::spawn_blocking(move || run_inference(context, audio, prompt, language))
            .await
            .map_err(|e| format!("Whisper task panicked: {}", e))?
    }

    async fn context_for(
        &self,
        model_size: WhisperModelSize,
    ) -> Result<Arc<WhisperContext>, String> {
        if let Some(loaded) = self.loaded.read().await.as_ref() {
            if loaded.size == model_size {
                return Ok(Arc::clone(&loaded.context));
            }
        }

        let mut loaded = self.loaded.write().await;
        if let Some(current) = loaded.as_ref() {
            if current.size == model_size {
                return Ok(Arc::clone(&current.context));
            }
        }

        let model_path = model_manager::model_path(&model_size);
        if !model_path.exists() {
            return Err(format!(
                "Model not downloaded: {}. Download it from Settings first.",
                model_size.model_name()
            ));
        }

        let path = model_path.to_string_lossy().to_string();
        info!(model = model_size.model_name(), "loading whisper model");
        let context = tokio::task::spawn_blocking(move || {
            WhisperContext::new_with_params(&path, WhisperContextParameters::default())
                .map_err(|e| format!("Failed to load Whisper model: {}", e))
        })
        .await
        .map_err(|e| format!("Whisper load task panicked: {}", e))??;

        let context = Arc::new(context);
        *loaded = Some(LoadedModel {
            size: model_size,
            context: Arc::clone(&context),
        });
        info!(model = model_size.model_name(), "whisper model ready");

        Ok(context)
    }
}

fn run_inference(
    context: Arc<WhisperContext>,
    audio: Vec<f32>,
    initial_prompt: Option<String>,
    language: Option<String>,
) -> Result<String, String> {
    if audio.is_empty() {
        return Err("No audio captured".to_string());
    }

    let mut state = context
        .create_state()
        .map_err(|e| format!("Failed to create Whisper state: {}", e))?;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    if let Some(language) = language.as_deref().filter(|language| !language.is_empty()) {
        params.set_language(Some(language));
    }
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    if let Some(prompt) = initial_prompt
        .as_deref()
        .filter(|prompt| !prompt.is_empty())
    {
        params.set_initial_prompt(&prompt.replace('\0', " "));
    }

    state
        .full(params, &audio)
        .map_err(|e| format!("Transcription failed: {}", e))?;

    let num_segments = state
        .full_n_segments()
        .map_err(|e| format!("Failed to get segments: {}", e))?;

    let mut text = String::new();
    for i in 0..num_segments {
        match state.full_get_segment_text(i) {
            Ok(segment) => text.push_str(&segment),
            Err(error) => warn!(%error, segment = i, "failed to read whisper segment"),
        }
    }

    Ok(text.trim().to_string())
}
