use crate::config::WhisperModelSize;
use std::fs;
use std::path::PathBuf;

pub fn models_dir() -> PathBuf {
    let dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typr")
        .join("models");
    fs::create_dir_all(&dir).ok();
    dir
}

pub fn model_path(size: &WhisperModelSize) -> PathBuf {
    models_dir().join(size.model_name())
}

pub fn model_exists(size: &WhisperModelSize) -> bool {
    model_path(size).exists()
}

pub async fn download_model(
    size: &WhisperModelSize,
    http: &reqwest::Client,
) -> Result<PathBuf, String> {
    let path = model_path(size);
    if path.exists() {
        return Ok(path);
    }

    let url = size.download_url();
    let response = http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {}", e))?;

    if !response.status().is_success() {
        return Err(format!(
            "Download failed with status: {}",
            response.status()
        ));
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("Failed to read response: {}", e))?;

    fs::write(&path, &bytes).map_err(|e| format!("Failed to write model: {}", e))?;

    Ok(path)
}
