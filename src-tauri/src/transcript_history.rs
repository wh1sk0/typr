use crate::config::LocalDataStoragePolicy;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const HISTORY_TTL_MS: u64 = 24 * 60 * 60 * 1_000;
const RECOVERY_TTL_MS: u64 = 14 * 24 * 60 * 60 * 1_000;
const MIN_RECOVERABLE_RECORDING_MS: u64 = 500;
const HISTORY_LIMIT: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranscriptRecord {
    pub id: String,
    pub text: String,
    pub created_at_ms: u64,
    #[serde(default)]
    pub status: TranscriptStatus,
    #[serde(default)]
    pub audio_path: Option<String>,
    #[serde(default)]
    pub recording_ms: Option<u64>,
    #[serde(default)]
    pub recoverable_until_ms: Option<u64>,
    #[serde(default)]
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptStatus {
    #[default]
    Complete,
    Dismissed,
    Failed,
}

#[derive(Debug)]
pub struct RecoverableAudio {
    pub samples: Vec<f32>,
    pub recording_ms: u64,
}

pub struct TranscriptHistory {
    latest: Mutex<Option<String>>,
    records: Mutex<Vec<TranscriptRecord>>,
    path: PathBuf,
}

impl Default for TranscriptHistory {
    fn default() -> Self {
        Self::with_path(history_path())
    }
}

impl TranscriptHistory {
    pub fn with_path(path: PathBuf) -> Self {
        let records = load_records(&path);
        let latest = records
            .iter()
            .find(|record| record.status == TranscriptStatus::Complete && !record.text.is_empty())
            .map(|record| record.text.clone());

        Self {
            latest: Mutex::new(latest),
            records: Mutex::new(records),
            path,
        }
    }

    pub fn remember_with_policy(
        &self,
        text: &str,
        policy: LocalDataStoragePolicy,
    ) -> Result<(), String> {
        self.remember_at(text, policy, now_ms())
    }

    pub fn remember_at(
        &self,
        text: &str,
        policy: LocalDataStoragePolicy,
        created_at_ms: u64,
    ) -> Result<(), String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(());
        }

        {
            let mut latest = self
                .latest
                .lock()
                .map_err(|e| format!("Transcript history lock error: {}", e))?;
            *latest = Some(trimmed.to_string());
        }

        let mut records = self
            .records
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?;

        if policy == LocalDataStoragePolicy::NeverStore {
            let removed_audio = records
                .iter()
                .filter_map(|record| record.audio_path.clone())
                .collect::<Vec<_>>();
            records.clear();
            remove_history_file(&self.path)?;
            remove_audio_files(removed_audio);
            return Ok(());
        }

        records.insert(
            0,
            TranscriptRecord {
                id: record_id(created_at_ms, trimmed),
                text: trimmed.to_string(),
                created_at_ms,
                status: TranscriptStatus::Complete,
                audio_path: None,
                recording_ms: None,
                recoverable_until_ms: None,
                error_message: None,
            },
        );
        let (_, removed_audio) = apply_policy_to_records(&mut records, policy, created_at_ms);
        remove_audio_files(removed_audio);
        persist_records(&self.path, &records)
    }

    pub fn remember_dismissed_audio_with_policy(
        &self,
        samples: &[f32],
        recording_ms: u64,
        policy: LocalDataStoragePolicy,
    ) -> Result<Option<TranscriptRecord>, String> {
        self.remember_dismissed_audio_at(samples, recording_ms, policy, now_ms())
    }

    pub fn remember_dismissed_audio_at(
        &self,
        samples: &[f32],
        recording_ms: u64,
        policy: LocalDataStoragePolicy,
        created_at_ms: u64,
    ) -> Result<Option<TranscriptRecord>, String> {
        if policy == LocalDataStoragePolicy::NeverStore || samples.is_empty() {
            return Ok(None);
        }

        let id = dismissed_record_id(created_at_ms, samples.len());
        let (audio_path, recoverable_until_ms) = if recording_ms >= MIN_RECOVERABLE_RECORDING_MS {
            let audio_path = recovery_audio_path(&self.path, &id);
            persist_audio_samples(&audio_path, samples)?;
            (
                Some(audio_path.to_string_lossy().to_string()),
                Some(created_at_ms.saturating_add(RECOVERY_TTL_MS)),
            )
        } else {
            (None, None)
        };
        let record = TranscriptRecord {
            id,
            text: String::new(),
            created_at_ms,
            status: TranscriptStatus::Dismissed,
            audio_path,
            recording_ms: Some(recording_ms),
            recoverable_until_ms,
            error_message: None,
        };

        let mut records = self
            .records
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?;
        records.insert(0, record.clone());
        let (_, removed_audio) = apply_policy_to_records(&mut records, policy, created_at_ms);
        remove_audio_files(removed_audio);
        persist_records(&self.path, &records)?;
        Ok(Some(record))
    }

    pub fn remember_failed_audio_with_policy(
        &self,
        samples: &[f32],
        recording_ms: u64,
        error_message: &str,
        policy: LocalDataStoragePolicy,
    ) -> Result<Option<TranscriptRecord>, String> {
        self.remember_failed_audio_at(samples, recording_ms, error_message, policy, now_ms())
    }

    pub fn remember_failed_audio_at(
        &self,
        samples: &[f32],
        recording_ms: u64,
        error_message: &str,
        policy: LocalDataStoragePolicy,
        created_at_ms: u64,
    ) -> Result<Option<TranscriptRecord>, String> {
        if policy == LocalDataStoragePolicy::NeverStore || samples.is_empty() {
            return Ok(None);
        }

        let id = failed_record_id(created_at_ms, samples.len());
        let (audio_path, recoverable_until_ms) = if recording_ms >= MIN_RECOVERABLE_RECORDING_MS {
            let audio_path = recovery_audio_path(&self.path, &id);
            persist_audio_samples(&audio_path, samples)?;
            (
                Some(audio_path.to_string_lossy().to_string()),
                Some(created_at_ms.saturating_add(RECOVERY_TTL_MS)),
            )
        } else {
            (None, None)
        };
        let record = TranscriptRecord {
            id,
            text: String::new(),
            created_at_ms,
            status: TranscriptStatus::Failed,
            audio_path,
            recording_ms: Some(recording_ms),
            recoverable_until_ms,
            error_message: Some(error_message.trim().to_string())
                .filter(|message| !message.is_empty()),
        };

        let mut records = self
            .records
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?;
        records.insert(0, record.clone());
        let (_, removed_audio) = apply_policy_to_records(&mut records, policy, created_at_ms);
        remove_audio_files(removed_audio);
        persist_records(&self.path, &records)?;
        Ok(Some(record))
    }

    pub fn latest(&self) -> Result<String, String> {
        self.latest
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?
            .clone()
            .ok_or_else(|| "No transcript available to paste.".to_string())
    }

    pub fn records(&self, policy: LocalDataStoragePolicy) -> Result<Vec<TranscriptRecord>, String> {
        self.records_at(policy, now_ms())
    }

    pub fn records_at(
        &self,
        policy: LocalDataStoragePolicy,
        timestamp_ms: u64,
    ) -> Result<Vec<TranscriptRecord>, String> {
        let mut records = self
            .records
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?;

        if policy == LocalDataStoragePolicy::NeverStore {
            let removed_audio = records
                .iter()
                .filter_map(|record| record.audio_path.clone())
                .collect::<Vec<_>>();
            records.clear();
            remove_history_file(&self.path)?;
            remove_audio_files(removed_audio);
            return Ok(Vec::new());
        }

        let (changed, removed_audio) = apply_policy_to_records(&mut records, policy, timestamp_ms);
        if changed {
            remove_audio_files(removed_audio);
            persist_records(&self.path, &records)?;
        }

        Ok(records.clone())
    }

    pub fn recoverable_audio(
        &self,
        id: &str,
        policy: LocalDataStoragePolicy,
    ) -> Result<RecoverableAudio, String> {
        self.recoverable_audio_at(id, policy, now_ms())
    }

    pub fn recoverable_audio_at(
        &self,
        id: &str,
        policy: LocalDataStoragePolicy,
        timestamp_ms: u64,
    ) -> Result<RecoverableAudio, String> {
        if policy == LocalDataStoragePolicy::NeverStore {
            return Err("History storage is disabled.".to_string());
        }

        let mut records = self
            .records
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?;
        let (_, removed_audio) = apply_policy_to_records(&mut records, policy, timestamp_ms);
        remove_audio_files(removed_audio);
        persist_records(&self.path, &records)?;

        let record = records
            .iter()
            .find(|record| record.id == id)
            .ok_or_else(|| "History item not found.".to_string())?;
        if !matches!(
            record.status,
            TranscriptStatus::Dismissed | TranscriptStatus::Failed
        ) {
            return Err("History item is not recoverable.".to_string());
        }
        let recoverable_until_ms = record
            .recoverable_until_ms
            .ok_or_else(|| "Recovery audio is unavailable.".to_string())?;
        if timestamp_ms > recoverable_until_ms {
            return Err("Recovery audio has expired.".to_string());
        }

        let audio_path = record
            .audio_path
            .as_deref()
            .ok_or_else(|| "Recovery audio is missing.".to_string())?;
        Ok(RecoverableAudio {
            samples: load_audio_samples(&PathBuf::from(audio_path))?,
            recording_ms: record.recording_ms.unwrap_or(MIN_RECOVERABLE_RECORDING_MS),
        })
    }

    pub fn mark_recovered(
        &self,
        id: &str,
        text: &str,
        policy: LocalDataStoragePolicy,
    ) -> Result<TranscriptRecord, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Recovered transcript was empty.".to_string());
        }

        let mut records = self
            .records
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?;
        let record = records
            .iter_mut()
            .find(|record| record.id == id)
            .ok_or_else(|| "History item not found.".to_string())?;
        let audio_path = record.audio_path.take();
        record.text = trimmed.to_string();
        record.status = TranscriptStatus::Complete;
        record.recoverable_until_ms = None;
        record.error_message = None;
        let recovered = record.clone();

        if let Some(audio_path) = audio_path {
            remove_audio_files(vec![audio_path]);
        }

        if policy != LocalDataStoragePolicy::NeverStore {
            persist_records(&self.path, &records)?;
        } else {
            remove_history_file(&self.path)?;
        }

        let mut latest = self
            .latest
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?;
        *latest = Some(trimmed.to_string());

        Ok(recovered)
    }

    pub fn delete(&self, id: &str, policy: LocalDataStoragePolicy) -> Result<(), String> {
        let mut records = self
            .records
            .lock()
            .map_err(|e| format!("Transcript history lock error: {}", e))?;
        let original_len = records.len();
        let removed_audio = records
            .iter()
            .filter(|record| record.id == id)
            .filter_map(|record| record.audio_path.clone())
            .collect::<Vec<_>>();
        records.retain(|record| record.id != id);
        let (_, mut policy_removed_audio) = apply_policy_to_records(&mut records, policy, now_ms());
        policy_removed_audio.extend(removed_audio);
        remove_audio_files(policy_removed_audio);

        if policy == LocalDataStoragePolicy::NeverStore {
            remove_history_file(&self.path)?;
        } else if records.len() != original_len {
            persist_records(&self.path, &records)?;
        }

        Ok(())
    }
}

fn load_records(path: &PathBuf) -> Vec<TranscriptRecord> {
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };

    serde_json::from_str::<Vec<TranscriptRecord>>(&contents).unwrap_or_default()
}

fn apply_policy_to_records(
    records: &mut Vec<TranscriptRecord>,
    policy: LocalDataStoragePolicy,
    timestamp_ms: u64,
) -> (bool, Vec<String>) {
    let original_len = records.len();
    let mut removed_audio = Vec::new();
    let mut changed = false;

    if policy == LocalDataStoragePolicy::AutoDeleteAfter24Hours {
        let cutoff = timestamp_ms.saturating_sub(HISTORY_TTL_MS);
        records.retain(|record| {
            let keep = record.created_at_ms >= cutoff;
            if !keep {
                collect_audio_path(record, &mut removed_audio);
            }
            keep
        });
    }

    for record in records.iter_mut() {
        if record
            .recoverable_until_ms
            .map(|expiry| timestamp_ms > expiry)
            .unwrap_or(false)
        {
            collect_audio_path(record, &mut removed_audio);
            record.audio_path = None;
            record.recoverable_until_ms = None;
            changed = true;
        }
    }

    if records.len() > HISTORY_LIMIT {
        let removed = records.split_off(HISTORY_LIMIT);
        for record in removed {
            collect_audio_path(&record, &mut removed_audio);
        }
    }

    (changed || records.len() != original_len, removed_audio)
}

fn collect_audio_path(record: &TranscriptRecord, audio_paths: &mut Vec<String>) {
    if let Some(path) = &record.audio_path {
        audio_paths.push(path.clone());
    }
}

fn persist_records(path: &PathBuf, records: &[TranscriptRecord]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create history dir: {}", e))?;
    }

    let json = serde_json::to_string_pretty(records).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| format!("Failed to save transcript history: {}", e))
}

fn remove_history_file(path: &PathBuf) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Failed to remove transcript history: {}", error)),
    }
}

fn remove_audio_files(paths: Vec<String>) {
    for path in paths {
        let _ = fs::remove_file(path);
    }
}

fn persist_audio_samples(path: &PathBuf, samples: &[f32]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create recovery audio dir: {}", e))?;
    }

    let mut bytes = Vec::with_capacity(samples.len() * std::mem::size_of::<f32>());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(path, bytes).map_err(|e| format!("Failed to save recovery audio: {}", e))
}

fn load_audio_samples(path: &PathBuf) -> Result<Vec<f32>, String> {
    let bytes = fs::read(path).map_err(|e| format!("Failed to read recovery audio: {}", e))?;
    if bytes.len() % std::mem::size_of::<f32>() != 0 {
        return Err("Recovery audio is corrupted.".to_string());
    }

    Ok(bytes
        .chunks_exact(std::mem::size_of::<f32>())
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect())
}

fn recovery_audio_path(history_path: &PathBuf, id: &str) -> PathBuf {
    history_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("recovery-audio")
        .join(format!("{}.f32", sanitize_audio_id(id)))
}

fn sanitize_audio_id(id: &str) -> String {
    id.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn history_path() -> PathBuf {
    let dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typr");
    fs::create_dir_all(&dir).ok();
    dir.join("transcript-history.json")
}

fn record_id(created_at_ms: u64, text: &str) -> String {
    format!("{}-{}", created_at_ms, stable_text_hash(text))
}

fn dismissed_record_id(created_at_ms: u64, sample_count: usize) -> String {
    format!("{}-dismissed-{}", created_at_ms, sample_count)
}

fn failed_record_id(created_at_ms: u64, sample_count: usize) -> String {
    format!("{}-failed-{}", created_at_ms, sample_count)
}

fn stable_text_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_latest_non_empty_transcript() {
        let path = unique_history_path("remembers_latest_non_empty_transcript");
        let history = TranscriptHistory::with_path(path.clone());

        history
            .remember_with_policy(
                "First transcript",
                crate::config::LocalDataStoragePolicy::StoreLocally,
            )
            .unwrap();
        history
            .remember_with_policy(
                "Second transcript",
                crate::config::LocalDataStoragePolicy::StoreLocally,
            )
            .unwrap();

        assert_eq!(history.latest().unwrap(), "Second transcript");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn ignores_blank_transcripts() {
        let path = unique_history_path("ignores_blank_transcripts");
        let history = TranscriptHistory::with_path(path.clone());

        history
            .remember_with_policy(
                "Useful text",
                crate::config::LocalDataStoragePolicy::StoreLocally,
            )
            .unwrap();
        history
            .remember_with_policy("   ", crate::config::LocalDataStoragePolicy::StoreLocally)
            .unwrap();

        assert_eq!(history.latest().unwrap(), "Useful text");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reports_missing_transcript() {
        let history = TranscriptHistory::with_path(unique_history_path("reports_missing"));

        assert_eq!(
            history.latest().unwrap_err(),
            "No transcript available to paste."
        );
    }

    #[test]
    fn stores_transcript_records_newest_first() {
        let path = unique_history_path("stores_transcript_records_newest_first");
        let history = TranscriptHistory::with_path(path.clone());

        history
            .remember_at(
                "First transcript",
                crate::config::LocalDataStoragePolicy::StoreLocally,
                1_000,
            )
            .unwrap();
        history
            .remember_at(
                "Second transcript",
                crate::config::LocalDataStoragePolicy::StoreLocally,
                2_000,
            )
            .unwrap();

        let records = history
            .records_at(crate::config::LocalDataStoragePolicy::StoreLocally, 2_000)
            .unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].text, "Second transcript");
        assert_eq!(records[1].text, "First transcript");

        let reloaded = TranscriptHistory::with_path(path.clone());
        assert_eq!(
            reloaded
                .records_at(crate::config::LocalDataStoragePolicy::StoreLocally, 2_000)
                .unwrap()
                .len(),
            2
        );

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn never_store_keeps_latest_but_not_history_records() {
        let path = unique_history_path("never_store_keeps_latest_but_not_history_records");
        let history = TranscriptHistory::with_path(path.clone());

        history
            .remember_at(
                "Sensitive transcript",
                crate::config::LocalDataStoragePolicy::NeverStore,
                1_000,
            )
            .unwrap();

        assert_eq!(history.latest().unwrap(), "Sensitive transcript");
        assert!(history
            .records_at(crate::config::LocalDataStoragePolicy::NeverStore, 1_000)
            .unwrap()
            .is_empty());
        assert!(!path.exists());
    }

    #[test]
    fn auto_delete_removes_records_older_than_twenty_four_hours() {
        let path = unique_history_path("auto_delete_removes_records_older_than_twenty_four_hours");
        let history = TranscriptHistory::with_path(path.clone());
        let day_ms = 24 * 60 * 60 * 1_000;

        history
            .remember_at(
                "Old transcript",
                crate::config::LocalDataStoragePolicy::StoreLocally,
                1_000,
            )
            .unwrap();
        history
            .remember_at(
                "Fresh transcript",
                crate::config::LocalDataStoragePolicy::StoreLocally,
                day_ms + 2_000,
            )
            .unwrap();

        let records = history
            .records_at(
                crate::config::LocalDataStoragePolicy::AutoDeleteAfter24Hours,
                day_ms + 2_000,
            )
            .unwrap();

        assert_eq!(records.len(), 1);
        assert_eq!(records[0].text, "Fresh transcript");

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn dismissed_audio_can_be_recovered_and_marked_complete() {
        let path = unique_history_path("dismissed_audio_can_be_recovered");
        let history = TranscriptHistory::with_path(path.clone());
        let samples = vec![0.0, 0.25, -0.25, 0.5];

        let record = history
            .remember_dismissed_audio_at(
                &samples,
                750,
                crate::config::LocalDataStoragePolicy::StoreLocally,
                1_000,
            )
            .unwrap()
            .expect("dismissed recording should be saved");
        assert_eq!(record.status, TranscriptStatus::Dismissed);
        assert_eq!(record.recoverable_until_ms, Some(1_000 + RECOVERY_TTL_MS));
        assert!(record
            .audio_path
            .as_ref()
            .is_some_and(|path| PathBuf::from(path).exists()));

        let recovered_audio = history
            .recoverable_audio_at(
                &record.id,
                crate::config::LocalDataStoragePolicy::StoreLocally,
                2_000,
            )
            .unwrap();
        assert_eq!(recovered_audio.samples, samples);
        assert_eq!(recovered_audio.recording_ms, 750);

        let completed = history
            .mark_recovered(
                &record.id,
                "Recovered text",
                crate::config::LocalDataStoragePolicy::StoreLocally,
            )
            .unwrap();
        assert_eq!(completed.status, TranscriptStatus::Complete);
        assert_eq!(completed.text, "Recovered text");
        assert_eq!(completed.audio_path, None);
        assert_eq!(history.latest().unwrap(), "Recovered text");
        assert!(!PathBuf::from(record.audio_path.unwrap()).exists());

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn failed_audio_can_be_retried_and_marked_complete() {
        let path = unique_history_path("failed_audio_can_be_retried");
        let history = TranscriptHistory::with_path(path.clone());
        let samples = vec![0.0, 0.1, -0.1, 0.2];

        let record = history
            .remember_failed_audio_at(
                &samples,
                1_200,
                "No speech detected",
                crate::config::LocalDataStoragePolicy::StoreLocally,
                1_000,
            )
            .unwrap()
            .expect("failed recording should be saved");
        assert_eq!(record.status, TranscriptStatus::Failed);
        assert_eq!(record.error_message.as_deref(), Some("No speech detected"));
        assert_eq!(record.recoverable_until_ms, Some(1_000 + RECOVERY_TTL_MS));

        let retry_audio = history
            .recoverable_audio_at(
                &record.id,
                crate::config::LocalDataStoragePolicy::StoreLocally,
                2_000,
            )
            .unwrap();
        assert_eq!(retry_audio.samples, samples);
        assert_eq!(retry_audio.recording_ms, 1_200);

        let completed = history
            .mark_recovered(
                &record.id,
                "Retried text",
                crate::config::LocalDataStoragePolicy::StoreLocally,
            )
            .unwrap();
        assert_eq!(completed.status, TranscriptStatus::Complete);
        assert_eq!(completed.error_message, None);
        assert_eq!(completed.audio_path, None);
        assert_eq!(history.latest().unwrap(), "Retried text");

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn dismissed_audio_expires_after_fourteen_days() {
        let path = unique_history_path("dismissed_audio_expires_after_fourteen_days");
        let history = TranscriptHistory::with_path(path.clone());
        let record = history
            .remember_dismissed_audio_at(
                &[0.1, 0.2],
                600,
                crate::config::LocalDataStoragePolicy::StoreLocally,
                1_000,
            )
            .unwrap()
            .unwrap();
        let audio_path = record.audio_path.clone().unwrap();

        let records = history
            .records_at(
                crate::config::LocalDataStoragePolicy::StoreLocally,
                1_000 + RECOVERY_TTL_MS + 1,
            )
            .unwrap();

        assert_eq!(records.len(), 1);
        assert_eq!(records[0].status, TranscriptStatus::Dismissed);
        assert_eq!(records[0].audio_path, None);
        assert_eq!(records[0].recoverable_until_ms, None);
        assert!(!PathBuf::from(audio_path).exists());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn never_store_skips_and_tiny_recordings_keep_nonrecoverable_history() {
        let path = unique_history_path(
            "never_store_skips_and_tiny_recordings_keep_nonrecoverable_history",
        );
        let history = TranscriptHistory::with_path(path.clone());

        assert!(history
            .remember_dismissed_audio_at(
                &[0.1, 0.2],
                600,
                crate::config::LocalDataStoragePolicy::NeverStore,
                1_000,
            )
            .unwrap()
            .is_none());
        let short_record = history
            .remember_dismissed_audio_at(
                &[0.1, 0.2],
                250,
                crate::config::LocalDataStoragePolicy::StoreLocally,
                1_000,
            )
            .unwrap()
            .expect("short dismissed recordings stay visible in history");
        assert_eq!(short_record.status, TranscriptStatus::Dismissed);
        assert_eq!(short_record.audio_path, None);
        assert_eq!(short_record.recoverable_until_ms, None);
        assert_eq!(
            history
                .recoverable_audio_at(
                    &short_record.id,
                    crate::config::LocalDataStoragePolicy::StoreLocally,
                    1_000,
                )
                .unwrap_err(),
            "Recovery audio is unavailable."
        );
        assert!(path.exists());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn legacy_history_records_default_to_complete_status() {
        let records: Vec<TranscriptRecord> = serde_json::from_str(
            r#"[{
                "id": "legacy",
                "text": "Legacy transcript",
                "created_at_ms": 1000
            }]"#,
        )
        .expect("legacy transcript history should deserialize");

        assert_eq!(records[0].status, TranscriptStatus::Complete);
        assert_eq!(records[0].audio_path, None);
        assert_eq!(records[0].recording_ms, None);
        assert_eq!(records[0].recoverable_until_ms, None);
        assert_eq!(records[0].error_message, None);
    }

    fn unique_history_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("typr-history-{}-{}.json", name, std::process::id()))
    }
}
