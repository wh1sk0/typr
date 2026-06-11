use crate::config::{LocalDataStoragePolicy, StyleCategory};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const DAY_MS: u64 = 24 * 60 * 60 * 1_000;
const STREAK_RESET_MS: u64 = 48 * 60 * 60 * 1_000;
const VOICE_PROFILE_UNLOCK_WORDS: usize = 2_000;
const USAGE_RECORD_LIMIT: usize = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UsageRecord {
    pub word_count: usize,
    pub recording_ms: u64,
    pub category: StyleCategory,
    pub created_at_ms: u64,
    #[serde(default)]
    pub correction_terms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UsageCategoryStat {
    pub category: StyleCategory,
    pub word_count: usize,
    pub dictation_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UsageStatsSnapshot {
    pub total_words: usize,
    pub dictation_count: usize,
    pub average_wpm: u32,
    pub current_streak_days: u32,
    pub category_breakdown: Vec<UsageCategoryStat>,
    pub voice_profile_available: bool,
    pub voice_profile_unlocked: bool,
    pub voice_profile_words_remaining: usize,
    pub voice_profile: Option<VoiceProfileSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VoiceProfileSnapshot {
    pub persona_label: String,
    pub superlative: String,
    pub peak_hour_label: Option<String>,
    pub catch_phrases: Vec<VoiceProfileTerm>,
    pub top_words: Vec<VoiceProfileTerm>,
    pub corrected_terms: Vec<VoiceProfileTerm>,
    pub share_card: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VoiceProfileTerm {
    pub value: String,
    pub count: usize,
}

pub struct UsageStatsStore {
    records: Mutex<Vec<UsageRecord>>,
    path: PathBuf,
}

impl Default for UsageStatsStore {
    fn default() -> Self {
        Self::with_path(usage_stats_path())
    }
}

impl UsageStatsStore {
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            records: Mutex::new(load_records(&path)),
            path,
        }
    }

    pub fn record_with_corrections(
        &self,
        text: &str,
        recording_ms: u64,
        category: StyleCategory,
        correction_terms: &[String],
    ) -> Result<(), String> {
        self.record_at_with_corrections(text, recording_ms, category, correction_terms, now_ms())
    }

    #[cfg(test)]
    pub fn record_at(
        &self,
        text: &str,
        recording_ms: u64,
        category: StyleCategory,
        created_at_ms: u64,
    ) -> Result<(), String> {
        self.record_at_with_corrections(text, recording_ms, category, &[], created_at_ms)
    }

    pub fn record_at_with_corrections(
        &self,
        text: &str,
        recording_ms: u64,
        category: StyleCategory,
        correction_terms: &[String],
        created_at_ms: u64,
    ) -> Result<(), String> {
        let word_count = word_count(text);
        if word_count == 0 {
            return Ok(());
        }

        let mut records = self
            .records
            .lock()
            .map_err(|e| format!("Usage stats lock error: {}", e))?;
        records.push(UsageRecord {
            word_count,
            recording_ms: recording_ms.max(1),
            category,
            created_at_ms,
            correction_terms: clean_correction_terms(correction_terms),
        });

        if records.len() > USAGE_RECORD_LIMIT {
            let excess = records.len() - USAGE_RECORD_LIMIT;
            records.drain(0..excess);
        }

        persist_records(&self.path, &records)
    }

    pub fn snapshot_with_transcripts(
        &self,
        policy: LocalDataStoragePolicy,
        transcript_texts: &[String],
    ) -> Result<UsageStatsSnapshot, String> {
        self.snapshot_at_with_transcripts(policy, now_ms(), transcript_texts)
    }

    #[cfg(test)]
    pub fn snapshot_at(
        &self,
        policy: LocalDataStoragePolicy,
        timestamp_ms: u64,
    ) -> Result<UsageStatsSnapshot, String> {
        self.snapshot_at_with_transcripts(policy, timestamp_ms, &[])
    }

    pub fn snapshot_at_with_transcripts(
        &self,
        policy: LocalDataStoragePolicy,
        timestamp_ms: u64,
        transcript_texts: &[String],
    ) -> Result<UsageStatsSnapshot, String> {
        let records = self
            .records
            .lock()
            .map_err(|e| format!("Usage stats lock error: {}", e))?
            .clone();
        Ok(snapshot_from_records(
            &records,
            policy,
            timestamp_ms,
            transcript_texts,
        ))
    }
}

fn snapshot_from_records(
    records: &[UsageRecord],
    policy: LocalDataStoragePolicy,
    timestamp_ms: u64,
    transcript_texts: &[String],
) -> UsageStatsSnapshot {
    let total_words = records.iter().map(|record| record.word_count).sum();
    let total_recording_ms: u64 = records.iter().map(|record| record.recording_ms).sum();
    let average_wpm = if total_recording_ms == 0 {
        0
    } else {
        ((total_words as f64 / total_recording_ms as f64) * 60_000.0).round() as u32
    };
    let voice_profile_available = policy == LocalDataStoragePolicy::StoreLocally;
    let voice_profile_unlocked =
        voice_profile_available && total_words >= VOICE_PROFILE_UNLOCK_WORDS;
    let voice_profile_words_remaining = if voice_profile_available {
        VOICE_PROFILE_UNLOCK_WORDS.saturating_sub(total_words)
    } else {
        VOICE_PROFILE_UNLOCK_WORDS
    };
    let category_breakdown = category_breakdown(records);
    let current_streak_days = current_streak_days(records, timestamp_ms);
    let voice_profile = if voice_profile_unlocked {
        Some(build_voice_profile(
            records,
            transcript_texts,
            total_words,
            average_wpm,
            current_streak_days,
            &category_breakdown,
        ))
    } else {
        None
    };

    UsageStatsSnapshot {
        total_words,
        dictation_count: records.len(),
        average_wpm,
        current_streak_days,
        category_breakdown,
        voice_profile_available,
        voice_profile_unlocked,
        voice_profile_words_remaining,
        voice_profile,
    }
}

fn category_breakdown(records: &[UsageRecord]) -> Vec<UsageCategoryStat> {
    let mut stats = [
        UsageCategoryStat {
            category: StyleCategory::Personal,
            word_count: 0,
            dictation_count: 0,
        },
        UsageCategoryStat {
            category: StyleCategory::Work,
            word_count: 0,
            dictation_count: 0,
        },
        UsageCategoryStat {
            category: StyleCategory::Email,
            word_count: 0,
            dictation_count: 0,
        },
        UsageCategoryStat {
            category: StyleCategory::Other,
            word_count: 0,
            dictation_count: 0,
        },
    ];

    for record in records {
        if let Some(stat) = stats
            .iter_mut()
            .find(|stat| stat.category == record.category)
        {
            stat.word_count += record.word_count;
            stat.dictation_count += 1;
        }
    }

    let mut stats = stats
        .into_iter()
        .filter(|stat| stat.word_count > 0)
        .collect::<Vec<_>>();
    stats.sort_by(|left, right| {
        right
            .word_count
            .cmp(&left.word_count)
            .then_with(|| category_rank(left.category).cmp(&category_rank(right.category)))
    });
    stats
}

fn current_streak_days(records: &[UsageRecord], timestamp_ms: u64) -> u32 {
    let Some(latest) = records.iter().max_by_key(|record| record.created_at_ms) else {
        return 0;
    };
    if timestamp_ms.saturating_sub(latest.created_at_ms) > STREAK_RESET_MS {
        return 0;
    }

    let mut days = records
        .iter()
        .map(|record| record.created_at_ms / DAY_MS)
        .collect::<Vec<_>>();
    days.sort_unstable();
    days.dedup();

    let mut streak = 0;
    let mut expected_day = latest.created_at_ms / DAY_MS;
    for day in days.into_iter().rev() {
        if day == expected_day {
            streak += 1;
            expected_day = expected_day.saturating_sub(1);
        } else if day < expected_day {
            break;
        }
    }

    streak
}

fn category_rank(category: StyleCategory) -> u8 {
    match category {
        StyleCategory::Personal => 0,
        StyleCategory::Work => 1,
        StyleCategory::Email => 2,
        StyleCategory::Other => 3,
    }
}

fn build_voice_profile(
    records: &[UsageRecord],
    transcript_texts: &[String],
    total_words: usize,
    average_wpm: u32,
    current_streak_days: u32,
    category_breakdown: &[UsageCategoryStat],
) -> VoiceProfileSnapshot {
    let persona_label = voice_persona_label(category_breakdown, average_wpm, current_streak_days);
    let superlative = voice_superlative(category_breakdown, average_wpm, current_streak_days);
    let peak_hour_label = peak_hour_label(records);
    let catch_phrases = catch_phrases(transcript_texts, 3);
    let top_words = top_words(transcript_texts, 5);
    let corrected_terms = corrected_terms(records, 5);
    let catchphrase = catch_phrases
        .first()
        .map(|term| term.value.as_str())
        .unwrap_or("still gathering");
    let peak = peak_hour_label.as_deref().unwrap_or("still gathering");
    let share_card = format!(
        "Typr Voice Profile\nPersona: {}\nSuperlative: {}\nWords dictated: {}\nAverage pace: {} wpm\nPeak time: {}\nCatchphrase: {}",
        persona_label, superlative, total_words, average_wpm, peak, catchphrase
    );

    VoiceProfileSnapshot {
        persona_label,
        superlative,
        peak_hour_label,
        catch_phrases,
        top_words,
        corrected_terms,
        share_card,
    }
}

fn voice_persona_label(
    category_breakdown: &[UsageCategoryStat],
    average_wpm: u32,
    current_streak_days: u32,
) -> String {
    if current_streak_days >= 7 {
        return "Streak Builder".to_string();
    }
    if average_wpm >= 170 {
        return "Rapid Fire".to_string();
    }

    match category_breakdown.first().map(|stat| stat.category) {
        Some(StyleCategory::Personal) => "Thoughtful Connector",
        Some(StyleCategory::Work) => "Focused Operator",
        Some(StyleCategory::Email) => "Inbox Closer",
        Some(StyleCategory::Other) | None => "Versatile Speaker",
    }
    .to_string()
}

fn voice_superlative(
    category_breakdown: &[UsageCategoryStat],
    average_wpm: u32,
    current_streak_days: u32,
) -> String {
    if average_wpm >= 170 {
        return "Most likely to outrun the keyboard".to_string();
    }
    if current_streak_days >= 7 {
        return "Most likely to keep the streak alive".to_string();
    }

    match category_breakdown.first().map(|stat| stat.category) {
        Some(StyleCategory::Email) => "Most likely to clear the inbox by voice",
        Some(StyleCategory::Work) => "Most likely to turn thoughts into action items",
        Some(StyleCategory::Personal) => "Most likely to say it like a human",
        Some(StyleCategory::Other) | None => "Most likely to dictate wherever the cursor lands",
    }
    .to_string()
}

fn peak_hour_label(records: &[UsageRecord]) -> Option<String> {
    if records.is_empty() {
        return None;
    }

    let mut buckets = [0usize; 24];
    for record in records {
        let hour = ((record.created_at_ms / (60 * 60 * 1_000)) % 24) as usize;
        buckets[hour] += record.word_count.max(1);
    }

    let (hour, count) = buckets
        .iter()
        .enumerate()
        .max_by(|left, right| left.1.cmp(right.1).then_with(|| right.0.cmp(&left.0)))?;
    if *count == 0 {
        return None;
    }

    Some(format!("{:02}:00-{:02}:00 UTC", hour, (hour + 1) % 24))
}

fn top_words(transcript_texts: &[String], limit: usize) -> Vec<VoiceProfileTerm> {
    let mut counts = HashMap::new();
    for text in transcript_texts {
        for word in normalized_words(text) {
            if word.len() > 2 && !is_profile_stopword(&word) {
                add_display_count(&mut counts, word.clone(), word);
            }
        }
    }

    ranked_display_terms(counts, limit, true)
}

fn catch_phrases(transcript_texts: &[String], limit: usize) -> Vec<VoiceProfileTerm> {
    let mut counts = HashMap::new();
    for text in transcript_texts {
        let words = normalized_words(text)
            .into_iter()
            .filter(|word| word.len() > 2 && !is_profile_stopword(word))
            .collect::<Vec<_>>();

        for phrase_len in [2usize, 3] {
            for window in words.windows(phrase_len) {
                let phrase = window.join(" ");
                add_display_count(&mut counts, phrase.clone(), phrase);
            }
        }
    }

    ranked_display_terms(counts, limit, true)
}

fn corrected_terms(records: &[UsageRecord], limit: usize) -> Vec<VoiceProfileTerm> {
    let mut counts = HashMap::new();
    for record in records {
        for term in &record.correction_terms {
            let cleaned = term.trim();
            if !cleaned.is_empty() {
                add_display_count(
                    &mut counts,
                    cleaned.to_ascii_lowercase(),
                    cleaned.to_string(),
                );
            }
        }
    }

    ranked_display_terms(counts, limit, false)
}

fn add_display_count(
    counts: &mut HashMap<String, (String, usize)>,
    key: String,
    display_value: String,
) {
    let entry = counts.entry(key).or_insert((display_value, 0));
    entry.1 += 1;
}

fn ranked_display_terms(
    counts: HashMap<String, (String, usize)>,
    limit: usize,
    prefer_repeated: bool,
) -> Vec<VoiceProfileTerm> {
    let mut terms = counts
        .into_values()
        .map(|(value, count)| VoiceProfileTerm { value, count })
        .collect::<Vec<_>>();
    terms.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.value.cmp(&right.value))
    });

    if prefer_repeated && terms.iter().any(|term| term.count > 1) {
        terms.retain(|term| term.count > 1);
    }

    terms.truncate(limit);
    terms
}

fn normalized_words(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_alphanumeric() && ch != '\'')
        .map(|word| word.trim_matches('\'').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

fn is_profile_stopword(word: &str) -> bool {
    matches!(
        word,
        "about"
            | "after"
            | "again"
            | "also"
            | "and"
            | "are"
            | "because"
            | "but"
            | "can"
            | "could"
            | "did"
            | "for"
            | "from"
            | "get"
            | "had"
            | "has"
            | "have"
            | "her"
            | "him"
            | "his"
            | "how"
            | "into"
            | "its"
            | "just"
            | "let"
            | "like"
            | "make"
            | "more"
            | "not"
            | "now"
            | "our"
            | "out"
            | "please"
            | "she"
            | "that"
            | "the"
            | "their"
            | "then"
            | "there"
            | "this"
            | "through"
            | "to"
            | "too"
            | "was"
            | "were"
            | "what"
            | "when"
            | "with"
            | "you"
            | "your"
    )
}

fn clean_correction_terms(correction_terms: &[String]) -> Vec<String> {
    let mut cleaned = Vec::new();
    for term in correction_terms {
        let value = term.trim();
        if value.is_empty() || value.chars().count() > 80 {
            continue;
        }

        let key = value.to_ascii_lowercase();
        if cleaned
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&key))
        {
            continue;
        }
        cleaned.push(value.to_string());
    }
    cleaned
}

fn load_records(path: &PathBuf) -> Vec<UsageRecord> {
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };

    serde_json::from_str::<Vec<UsageRecord>>(&contents).unwrap_or_default()
}

fn persist_records(path: &PathBuf, records: &[UsageRecord]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create usage dir: {}", e))?;
    }

    let json = serde_json::to_string_pretty(records).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| format!("Failed to save usage stats: {}", e))
}

fn usage_stats_path() -> PathBuf {
    let dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typr");
    fs::create_dir_all(&dir).ok();
    dir.join("usage-stats.json")
}

fn word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| !word.is_empty())
        .count()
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
    use crate::config::{LocalDataStoragePolicy, StyleCategory};

    #[test]
    fn records_total_words_average_wpm_and_category_breakdown() {
        let path = unique_usage_path("records_total_words_average_wpm_and_category_breakdown");
        let stats = UsageStatsStore::with_path(path.clone());

        stats
            .record_at("hello from typr", 1_000, StyleCategory::Work, 1_000)
            .unwrap();
        stats
            .record_at(
                "writing a follow up email",
                2_000,
                StyleCategory::Email,
                2_000,
            )
            .unwrap();

        let snapshot = stats
            .snapshot_at(LocalDataStoragePolicy::StoreLocally, 2_000)
            .unwrap();
        assert_eq!(snapshot.total_words, 8);
        assert_eq!(snapshot.dictation_count, 2);
        assert_eq!(snapshot.average_wpm, 160);
        assert_eq!(
            snapshot.category_breakdown[0].category,
            StyleCategory::Email
        );
        assert_eq!(snapshot.category_breakdown[0].word_count, 5);
        assert_eq!(snapshot.category_breakdown[1].category, StyleCategory::Work);
        assert_eq!(snapshot.category_breakdown[1].word_count, 3);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn current_streak_counts_active_days_and_resets_after_forty_eight_hours() {
        let path = unique_usage_path("current_streak_counts_active_days");
        let stats = UsageStatsStore::with_path(path.clone());
        let day_ms = 24 * 60 * 60 * 1_000;

        stats
            .record_at("day one words", 1_000, StyleCategory::Other, 1_000)
            .unwrap();
        stats
            .record_at("day two words", 1_000, StyleCategory::Other, day_ms + 1_000)
            .unwrap();

        let active = stats
            .snapshot_at(LocalDataStoragePolicy::StoreLocally, day_ms * 2)
            .unwrap();
        assert_eq!(active.current_streak_days, 2);

        let expired = stats
            .snapshot_at(LocalDataStoragePolicy::StoreLocally, day_ms * 4)
            .unwrap();
        assert_eq!(expired.current_streak_days, 0);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn voice_profile_progress_unlocks_at_two_thousand_locally_stored_words() {
        let path = unique_usage_path("voice_profile_progress_unlocks");
        let stats = UsageStatsStore::with_path(path.clone());

        stats
            .record_at(
                &sample_words(1_999),
                120_000,
                StyleCategory::Personal,
                1_000,
            )
            .unwrap();
        let locked = stats
            .snapshot_at(LocalDataStoragePolicy::StoreLocally, 1_000)
            .unwrap();
        assert!(!locked.voice_profile_unlocked);
        assert_eq!(locked.voice_profile_words_remaining, 1);

        stats
            .record_at("final", 1_000, StyleCategory::Personal, 2_000)
            .unwrap();
        let unlocked = stats
            .snapshot_at(LocalDataStoragePolicy::StoreLocally, 2_000)
            .unwrap();
        assert!(unlocked.voice_profile_unlocked);
        assert_eq!(unlocked.voice_profile_words_remaining, 0);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn voice_profile_builds_local_insights_and_share_card() {
        let path = unique_usage_path("voice_profile_builds_local_insights");
        let stats = UsageStatsStore::with_path(path.clone());
        let corrections = vec!["SiriusXM".to_string()];
        let afternoon_ms = 14 * 60 * 60 * 1_000;

        stats
            .record_at_with_corrections(
                &sample_words(900),
                360_000,
                StyleCategory::Work,
                &corrections,
                1_000,
            )
            .unwrap();
        stats
            .record_at_with_corrections(
                &sample_words(1_100),
                440_000,
                StyleCategory::Work,
                &corrections,
                afternoon_ms,
            )
            .unwrap();

        let transcripts = vec![
            "Brand Amplifier solves audio. Brand Amplifier drives audio. Brand Amplifier makes audio work."
                .to_string(),
        ];
        let snapshot = stats
            .snapshot_at_with_transcripts(
                LocalDataStoragePolicy::StoreLocally,
                afternoon_ms,
                &transcripts,
            )
            .unwrap();
        let profile = snapshot.voice_profile.expect("profile should unlock");

        assert_eq!(profile.persona_label, "Focused Operator");
        assert_eq!(profile.peak_hour_label, Some("14:00-15:00 UTC".to_string()));
        assert_eq!(profile.catch_phrases[0].value, "brand amplifier");
        assert_eq!(profile.catch_phrases[0].count, 3);
        assert_eq!(profile.corrected_terms[0].value, "SiriusXM");
        assert_eq!(profile.corrected_terms[0].count, 2);
        assert!(profile.share_card.contains("Persona: Focused Operator"));

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn voice_profile_is_unavailable_when_transcripts_are_not_stored_locally() {
        let path = unique_usage_path("voice_profile_unavailable_without_history");
        let stats = UsageStatsStore::with_path(path.clone());

        stats
            .record_at(&sample_words(2_000), 120_000, StyleCategory::Other, 1_000)
            .unwrap();

        let snapshot = stats
            .snapshot_at(LocalDataStoragePolicy::NeverStore, 1_000)
            .unwrap();
        assert_eq!(snapshot.total_words, 2_000);
        assert!(!snapshot.voice_profile_available);
        assert!(!snapshot.voice_profile_unlocked);
        assert_eq!(snapshot.voice_profile, None);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn legacy_usage_records_default_to_no_correction_terms() {
        let records: Vec<UsageRecord> = serde_json::from_str(
            r#"[{
                "word_count": 3,
                "recording_ms": 1000,
                "category": "work",
                "created_at_ms": 1000
            }]"#,
        )
        .expect("legacy usage records should deserialize");

        assert!(records[0].correction_terms.is_empty());
    }

    fn unique_usage_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("typr-usage-{}-{}.json", name, std::process::id()))
    }

    fn sample_words(count: usize) -> String {
        (0..count)
            .map(|index| format!("word{}", index))
            .collect::<Vec<_>>()
            .join(" ")
    }
}
