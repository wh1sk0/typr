use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub hotkey: String,
    pub mic_device: Option<String>,
    pub whisper_engine: EnginePreference,
    pub whisper_model_size: WhisperModelSize,
    #[serde(default)]
    pub transcription_languages: TranscriptionLanguageConfig,
    #[serde(default)]
    pub privacy_mode: PrivacyModeConfig,
    #[serde(default)]
    pub local_data_storage: LocalDataStoragePolicy,
    #[serde(default)]
    pub cleanup_level: CleanupLevel,
    #[serde(default = "default_personal_dictionary")]
    pub personal_dictionary: Vec<String>,
    #[serde(default)]
    pub auto_dictionary: AutoDictionaryConfig,
    #[serde(default)]
    pub starred_dictionary: Vec<String>,
    #[serde(default)]
    pub replacement_rules: Vec<ReplacementRule>,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    #[serde(default)]
    pub style_category: StyleCategory,
    #[serde(default = "default_auto_style_category")]
    pub auto_style_category: bool,
    #[serde(default)]
    pub flow_styles: FlowStyles,
    #[serde(default)]
    pub file_tagging: FileTaggingConfig,
    #[serde(default)]
    pub variable_recognition: VariableRecognitionConfig,
    #[serde(default)]
    pub transforms: TransformSettings,
    #[serde(default)]
    pub command_mode: CommandModeConfig,
    #[serde(default)]
    pub hands_free: HandsFreeConfig,
    #[serde(default)]
    pub direct_dictation: DirectDictationConfig,
    #[serde(default)]
    pub scratchpad: ScratchpadConfig,
    #[serde(default)]
    pub flow_bar: FlowBarConfig,
    #[serde(default)]
    pub focus_mode: FocusModeConfig,
    #[serde(default = "default_press_enter_enabled")]
    pub press_enter_enabled: bool,
    #[serde(default)]
    pub press_enter_confirmed: bool,
    #[serde(default = "default_max_record_seconds")]
    pub max_record_seconds: u32,
    #[serde(skip)]
    pub suppress_french_typographic_spacing: bool,
    pub groq_api_key: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EnginePreference {
    LocalFirst,
    CloudOnly,
    LocalOnly,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CleanupLevel {
    None,
    #[default]
    Light,
    Polished,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReplacementRule {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snippet {
    pub trigger: String,
    pub expansion: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutoDictionaryConfig {
    #[serde(default = "default_auto_dictionary_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub terms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranscriptionLanguageConfig {
    #[serde(default)]
    pub auto_detect: bool,
    #[serde(default = "default_selected_languages")]
    pub selected_languages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrivacyModeConfig {
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum LocalDataStoragePolicy {
    #[default]
    #[serde(rename = "store_locally")]
    StoreLocally,
    #[serde(rename = "auto_delete_after_24_hours")]
    AutoDeleteAfter24Hours,
    #[serde(rename = "never_store")]
    NeverStore,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StyleCategory {
    Personal,
    Work,
    Email,
    #[default]
    Other,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FlowStyle {
    Formal,
    Casual,
    VeryCasual,
    Excited,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FlowStyles {
    pub personal: FlowStyle,
    pub work: FlowStyle,
    pub email: FlowStyle,
    pub other: FlowStyle,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileTaggingConfig {
    #[serde(default = "default_file_tagging_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VariableRecognitionConfig {
    #[serde(default = "default_variable_recognition_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub symbols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransformSettings {
    #[serde(default = "default_transforms_enabled")]
    pub enabled: bool,
    #[serde(default = "default_transform_rules")]
    pub rules: Vec<TransformRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransformRule {
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub shortcut: Option<String>,
    #[serde(default)]
    pub writing_samples: Vec<String>,
    #[serde(default)]
    pub built_in: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandModeConfig {
    #[serde(default = "default_command_mode_enabled")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HandsFreeConfig {
    #[serde(default = "default_hands_free_enabled")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct DirectDictationConfig {
    #[serde(default)]
    pub slack_shortcut: Option<String>,
    #[serde(default)]
    pub email_shortcut: Option<String>,
    #[serde(default)]
    pub calendar_shortcut: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScratchpadConfig {
    #[serde(default = "default_scratchpad_notes")]
    pub notes: Vec<ScratchpadNote>,
    #[serde(default)]
    pub tags: Vec<ScratchpadTag>,
    #[serde(default = "default_scratchpad_active_note_id")]
    pub active_note_id: Option<String>,
    #[serde(default)]
    pub read_mode: bool,
    #[serde(default)]
    pub open_last_pinned_note: bool,
    #[serde(default)]
    pub last_active_pinned_note_id: Option<String>,
    #[serde(default)]
    pub shortcut: Option<String>,
    #[serde(default)]
    pub last_shortcut: Option<String>,
    #[serde(default = "default_scratchpad_spotlight_indexing")]
    pub spotlight_indexing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FlowBarConfig {
    #[serde(default)]
    pub dock: FlowBarDock,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FlowBarDock {
    Floating,
    Top,
    #[default]
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FocusModeConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_focus_mode_shortcut")]
    pub shortcut: Option<String>,
    #[serde(default)]
    pub blocked_apps: Vec<FocusBlockedApp>,
    #[serde(default)]
    pub blocked_urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FocusBlockedApp {
    pub name: String,
    #[serde(default)]
    pub bundle_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScratchpadNote {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub bullet_tags: Vec<ScratchpadBulletTags>,
    #[serde(default)]
    pub updated_at_ms: u64,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScratchpadTag {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScratchpadBulletTags {
    pub line_index: u32,
    #[serde(default)]
    pub tag_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WhisperModelSize {
    Tiny,
    Base,
    Small,
    Medium,
    Large,
}

impl WhisperModelSize {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "tiny" => Some(Self::Tiny),
            "base" => Some(Self::Base),
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "large" => Some(Self::Large),
            _ => None,
        }
    }

    pub fn model_name(&self) -> &str {
        match self {
            WhisperModelSize::Tiny => "ggml-tiny.bin",
            WhisperModelSize::Base => "ggml-base.bin",
            WhisperModelSize::Small => "ggml-small.bin",
            WhisperModelSize::Medium => "ggml-medium.bin",
            WhisperModelSize::Large => "ggml-large-v3.bin",
        }
    }

    pub fn download_url(&self) -> String {
        let base = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
        format!("{}/{}", base, self.model_name())
    }
}

impl Default for FlowStyle {
    fn default() -> Self {
        Self::Formal
    }
}

impl Default for FlowStyles {
    fn default() -> Self {
        Self {
            personal: FlowStyle::Formal,
            work: FlowStyle::Formal,
            email: FlowStyle::Formal,
            other: FlowStyle::Formal,
        }
    }
}

impl Default for TranscriptionLanguageConfig {
    fn default() -> Self {
        Self {
            auto_detect: false,
            selected_languages: default_selected_languages(),
        }
    }
}

impl Default for PrivacyModeConfig {
    fn default() -> Self {
        Self { enabled: false }
    }
}

impl Default for AutoDictionaryConfig {
    fn default() -> Self {
        Self {
            enabled: default_auto_dictionary_enabled(),
            terms: Vec::new(),
        }
    }
}

impl Default for FileTaggingConfig {
    fn default() -> Self {
        Self {
            enabled: default_file_tagging_enabled(),
            files: Vec::new(),
        }
    }
}

impl Default for VariableRecognitionConfig {
    fn default() -> Self {
        Self {
            enabled: default_variable_recognition_enabled(),
            symbols: Vec::new(),
        }
    }
}

impl Default for TransformSettings {
    fn default() -> Self {
        Self {
            enabled: default_transforms_enabled(),
            rules: default_transform_rules(),
        }
    }
}

impl Default for CommandModeConfig {
    fn default() -> Self {
        Self {
            enabled: default_command_mode_enabled(),
        }
    }
}

impl Default for HandsFreeConfig {
    fn default() -> Self {
        Self {
            enabled: default_hands_free_enabled(),
        }
    }
}

impl Default for ScratchpadConfig {
    fn default() -> Self {
        Self {
            notes: default_scratchpad_notes(),
            tags: Vec::new(),
            active_note_id: default_scratchpad_active_note_id(),
            read_mode: false,
            open_last_pinned_note: false,
            last_active_pinned_note_id: None,
            shortcut: None,
            last_shortcut: None,
            spotlight_indexing: default_scratchpad_spotlight_indexing(),
        }
    }
}

impl Default for FlowBarConfig {
    fn default() -> Self {
        Self {
            dock: FlowBarDock::Bottom,
            x: None,
            y: None,
        }
    }
}

impl Default for FocusModeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            shortcut: default_focus_mode_shortcut(),
            blocked_apps: Vec::new(),
            blocked_urls: Vec::new(),
        }
    }
}

impl FlowStyles {
    pub fn style_for(&self, category: StyleCategory) -> FlowStyle {
        let style = match category {
            StyleCategory::Personal => self.personal,
            StyleCategory::Work => self.work,
            StyleCategory::Email => self.email,
            StyleCategory::Other => self.other,
        };

        if style.is_available_for(category) {
            style
        } else {
            FlowStyle::Formal
        }
    }
}

impl FlowStyle {
    pub fn is_available_for(self, category: StyleCategory) -> bool {
        match self {
            FlowStyle::Formal | FlowStyle::Casual => true,
            FlowStyle::VeryCasual => category == StyleCategory::Personal,
            FlowStyle::Excited => category != StyleCategory::Personal,
        }
    }
}

impl Config {
    pub fn cloud_processing_allowed(&self) -> bool {
        !self.privacy_mode.enabled
    }

    pub fn transcription_engine_for_processing(&self) -> EnginePreference {
        if self.privacy_mode.enabled {
            EnginePreference::LocalOnly
        } else {
            self.whisper_engine
        }
    }

    pub fn transcription_language_for_engine(&self) -> Option<&str> {
        if self.transcription_languages.auto_detect {
            return None;
        }

        let mut selected = self
            .transcription_languages
            .selected_languages
            .iter()
            .map(|language| language.trim())
            .filter(|language| !language.is_empty());

        let first = selected.next()?;
        if selected.next().is_some() {
            None
        } else {
            Some(engine_language_code(first))
        }
    }

    pub fn uses_french_typographic_spacing(&self) -> bool {
        !self.transcription_languages.auto_detect
            && !self.suppress_french_typographic_spacing
            && self
                .transcription_languages
                .selected_languages
                .iter()
                .any(|language| engine_language_code(language.trim()) == "fr")
    }

    pub fn dictionary_terms(&self) -> Vec<String> {
        unique_terms(
            self.personal_dictionary
                .iter()
                .chain(self.auto_dictionary.terms.iter())
                .chain(self.starred_dictionary.iter()),
        )
    }

    pub fn prioritized_dictionary_terms(&self) -> Vec<String> {
        unique_terms(
            self.starred_dictionary
                .iter()
                .chain(self.personal_dictionary.iter())
                .chain(self.auto_dictionary.terms.iter()),
        )
    }
}

fn unique_terms<'a>(terms: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();

    for term in terms {
        let trimmed = term.trim();
        if trimmed.is_empty() {
            continue;
        }

        let normalized = trimmed.to_lowercase();
        if seen.insert(normalized) {
            result.push(trimmed.to_string());
        }
    }

    result
}

fn engine_language_code(language: &str) -> &str {
    match language {
        "en-US" | "en-GB" => "en",
        "de-DE" | "de-CH" => "de",
        "hi-Latn" => "hi",
        "zh-Hans" | "zh-Hant" | "yue" => "zh",
        other => other,
    }
}

pub const FLOW_MAX_RECORD_SECONDS: u32 = 20 * 60;

fn default_max_record_seconds() -> u32 {
    FLOW_MAX_RECORD_SECONDS
}

fn default_selected_languages() -> Vec<String> {
    vec!["en-US".to_string()]
}

fn default_press_enter_enabled() -> bool {
    true
}

fn default_auto_style_category() -> bool {
    true
}

fn default_auto_dictionary_enabled() -> bool {
    true
}

fn default_file_tagging_enabled() -> bool {
    true
}

fn default_variable_recognition_enabled() -> bool {
    false
}

fn default_transforms_enabled() -> bool {
    true
}

fn default_command_mode_enabled() -> bool {
    true
}

fn default_hands_free_enabled() -> bool {
    true
}

fn default_scratchpad_active_note_id() -> Option<String> {
    Some("default".to_string())
}

fn default_scratchpad_spotlight_indexing() -> bool {
    true
}

fn default_focus_mode_shortcut() -> Option<String> {
    Some("Option+F".to_string())
}

fn default_scratchpad_notes() -> Vec<ScratchpadNote> {
    vec![ScratchpadNote {
        id: "default".to_string(),
        title: "Scratchpad".to_string(),
        body: String::new(),
        bullet_tags: Vec::new(),
        updated_at_ms: 0,
        archived: false,
        pinned: false,
    }]
}

fn default_transform_rules() -> Vec<TransformRule> {
    vec![
        TransformRule {
            name: "Polish".to_string(),
            prompt: "Fix grammar and spelling, improve clarity, and keep the original tone and meaning.".to_string(),
            shortcut: Some("Option+1".to_string()),
            writing_samples: Vec::new(),
            built_in: true,
        },
        TransformRule {
            name: "Prompt Engineer".to_string(),
            prompt: "Rewrite this as a clearer, more specific AI prompt. Preserve all concrete requirements, constraints, and examples.".to_string(),
            shortcut: Some("Option+2".to_string()),
            writing_samples: Vec::new(),
            built_in: true,
        },
    ]
}

fn default_personal_dictionary() -> Vec<String> {
    [
        "Studio Resonate",
        "SiriusXM",
        "Sirius XM Media",
        "Pandora",
        "AdsWizz",
        "Brand Amplifier",
        "Host Read",
        "Monday.com",
        "Sonic Strategy",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: "Control+Option+Space".to_string(),
            mic_device: None,
            whisper_engine: EnginePreference::LocalFirst,
            whisper_model_size: WhisperModelSize::Base,
            transcription_languages: TranscriptionLanguageConfig::default(),
            privacy_mode: PrivacyModeConfig::default(),
            local_data_storage: LocalDataStoragePolicy::default(),
            cleanup_level: CleanupLevel::Light,
            personal_dictionary: default_personal_dictionary(),
            auto_dictionary: AutoDictionaryConfig::default(),
            starred_dictionary: Vec::new(),
            replacement_rules: Vec::new(),
            snippets: Vec::new(),
            style_category: StyleCategory::Other,
            auto_style_category: default_auto_style_category(),
            flow_styles: FlowStyles::default(),
            file_tagging: FileTaggingConfig::default(),
            variable_recognition: VariableRecognitionConfig::default(),
            transforms: TransformSettings::default(),
            command_mode: CommandModeConfig::default(),
            hands_free: HandsFreeConfig::default(),
            direct_dictation: DirectDictationConfig::default(),
            scratchpad: ScratchpadConfig::default(),
            flow_bar: FlowBarConfig::default(),
            focus_mode: FocusModeConfig::default(),
            press_enter_enabled: default_press_enter_enabled(),
            press_enter_confirmed: false,
            max_record_seconds: default_max_record_seconds(),
            suppress_french_typographic_spacing: false,
            groq_api_key: None,
        }
    }
}

fn config_path() -> PathBuf {
    let dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typr");
    fs::create_dir_all(&dir).ok();
    dir.join("config.json")
}

pub fn load_config() -> Config {
    let path = config_path();
    match fs::read_to_string(&path) {
        Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
        Err(_) => {
            let config = Config::default();
            save_config(&config).ok();
            config
        }
    }
}

pub fn save_config(config: &Config) -> Result<(), String> {
    let path = config_path();
    let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_flow_styles_default_to_formal_for_all_categories() {
        let styles = FlowStyles::default();

        assert_eq!(styles.style_for(StyleCategory::Personal), FlowStyle::Formal);
        assert_eq!(styles.style_for(StyleCategory::Work), FlowStyle::Formal);
        assert_eq!(styles.style_for(StyleCategory::Email), FlowStyle::Formal);
        assert_eq!(styles.style_for(StyleCategory::Other), FlowStyle::Formal);
    }

    #[test]
    fn very_casual_is_only_available_for_personal_messages() {
        let styles = FlowStyles {
            personal: FlowStyle::VeryCasual,
            work: FlowStyle::VeryCasual,
            email: FlowStyle::VeryCasual,
            other: FlowStyle::VeryCasual,
        };

        assert_eq!(
            styles.style_for(StyleCategory::Personal),
            FlowStyle::VeryCasual
        );
        assert_eq!(styles.style_for(StyleCategory::Work), FlowStyle::Formal);
        assert_eq!(styles.style_for(StyleCategory::Email), FlowStyle::Formal);
        assert_eq!(styles.style_for(StyleCategory::Other), FlowStyle::Formal);
    }

    #[test]
    fn excited_is_not_available_for_personal_messages() {
        let styles = FlowStyles {
            personal: FlowStyle::Excited,
            work: FlowStyle::Excited,
            email: FlowStyle::Excited,
            other: FlowStyle::Excited,
        };

        assert_eq!(styles.style_for(StyleCategory::Personal), FlowStyle::Formal);
        assert_eq!(styles.style_for(StyleCategory::Work), FlowStyle::Excited);
        assert_eq!(styles.style_for(StyleCategory::Email), FlowStyle::Excited);
        assert_eq!(styles.style_for(StyleCategory::Other), FlowStyle::Excited);
    }

    #[test]
    fn hands_free_dictation_defaults_to_enabled() {
        let config = Config::default();

        assert!(config.hands_free.enabled);
    }

    #[test]
    fn direct_dictation_shortcuts_are_opt_in_by_default() {
        let config = Config::default();

        assert_eq!(config.direct_dictation.slack_shortcut, None);
        assert_eq!(config.direct_dictation.email_shortcut, None);
        assert_eq!(config.direct_dictation.calendar_shortcut, None);
    }

    #[test]
    fn press_enter_confirmation_defaults_to_unconfirmed() {
        let config = Config::default();

        assert!(!config.press_enter_confirmed);
    }

    #[test]
    fn recording_limit_defaults_to_flow_twenty_minutes() {
        let config = Config::default();

        assert_eq!(config.max_record_seconds, 20 * 60);
    }

    #[test]
    fn legacy_configs_include_flow_recording_limit_default() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert_eq!(config.max_record_seconds, 20 * 60);
    }

    #[test]
    fn legacy_configs_include_press_enter_confirmation_default() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert!(!config.press_enter_confirmed);
    }

    #[test]
    fn variable_recognition_defaults_to_disabled() {
        let config = Config::default();

        assert!(!config.variable_recognition.enabled);
        assert!(config.variable_recognition.symbols.is_empty());
    }

    #[test]
    fn legacy_configs_include_variable_recognition_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert!(!config.variable_recognition.enabled);
        assert!(config.variable_recognition.symbols.is_empty());
    }

    #[test]
    fn auto_dictionary_defaults_to_enabled() {
        let config = Config::default();

        assert!(config.auto_dictionary.enabled);
        assert!(config.auto_dictionary.terms.is_empty());
        assert!(config.starred_dictionary.is_empty());
    }

    #[test]
    fn legacy_configs_include_auto_dictionary_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert!(config.auto_dictionary.enabled);
        assert!(config.auto_dictionary.terms.is_empty());
        assert!(config.starred_dictionary.is_empty());
    }

    #[test]
    fn dictionary_terms_include_manual_auto_and_starred_without_duplicates() {
        let config = Config {
            personal_dictionary: vec!["Studio Resonate".to_string(), "FigJam".to_string()],
            auto_dictionary: AutoDictionaryConfig {
                enabled: true,
                terms: vec!["figjam".to_string(), "OpenAI".to_string()],
            },
            starred_dictionary: vec!["SiriusXM".to_string(), "OpenAI".to_string()],
            ..Config::default()
        };

        assert_eq!(
            config.dictionary_terms(),
            vec!["Studio Resonate", "FigJam", "OpenAI", "SiriusXM"]
        );
        assert_eq!(
            config.prioritized_dictionary_terms(),
            vec!["SiriusXM", "OpenAI", "Studio Resonate", "FigJam"]
        );
    }

    #[test]
    fn legacy_configs_enable_hands_free_by_default() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert!(config.hands_free.enabled);
    }

    #[test]
    fn legacy_configs_include_direct_dictation_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert_eq!(config.direct_dictation.slack_shortcut, None);
        assert_eq!(config.direct_dictation.email_shortcut, None);
        assert_eq!(config.direct_dictation.calendar_shortcut, None);
    }

    #[test]
    fn scratchpad_defaults_to_a_local_editable_note() {
        let config = Config::default();

        assert_eq!(config.scratchpad.notes.len(), 1);
        assert_eq!(config.scratchpad.active_note_id.as_deref(), Some("default"));
        assert_eq!(config.scratchpad.notes[0].id, "default");
        assert_eq!(config.scratchpad.notes[0].title, "Scratchpad");
        assert!(config.scratchpad.tags.is_empty());
        assert!(config.scratchpad.notes[0].bullet_tags.is_empty());
        assert!(!config.scratchpad.notes[0].pinned);
        assert!(!config.scratchpad.open_last_pinned_note);
        assert_eq!(config.scratchpad.last_active_pinned_note_id, None);
        assert_eq!(config.scratchpad.shortcut, None);
        assert_eq!(config.scratchpad.last_shortcut, None);
        assert!(config.scratchpad.spotlight_indexing);
    }

    #[test]
    fn legacy_configs_include_scratchpad_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert_eq!(config.scratchpad.notes.len(), 1);
        assert_eq!(config.scratchpad.active_note_id.as_deref(), Some("default"));
        assert!(config.scratchpad.tags.is_empty());
    }

    #[test]
    fn legacy_configs_include_flow_bar_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert_eq!(config.flow_bar.dock, FlowBarDock::Bottom);
        assert_eq!(config.flow_bar.x, None);
        assert_eq!(config.flow_bar.y, None);
    }

    #[test]
    fn focus_mode_defaults_to_disabled_with_flow_shortcut() {
        let config = Config::default();

        assert!(!config.focus_mode.enabled);
        assert_eq!(config.focus_mode.shortcut.as_deref(), Some("Option+F"));
        assert!(config.focus_mode.blocked_apps.is_empty());
        assert!(config.focus_mode.blocked_urls.is_empty());
    }

    #[test]
    fn legacy_configs_include_focus_mode_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert!(!config.focus_mode.enabled);
        assert_eq!(config.focus_mode.shortcut.as_deref(), Some("Option+F"));
        assert!(config.focus_mode.blocked_apps.is_empty());
        assert!(config.focus_mode.blocked_urls.is_empty());
    }

    #[test]
    fn legacy_scratchpad_notes_default_to_unarchived() {
        let note: ScratchpadNote = serde_json::from_str(
            r#"{
                "id": "note-1",
                "title": "Old note",
                "body": "Saved before archive support",
                "updated_at_ms": 123
            }"#,
        )
        .expect("legacy scratchpad note should deserialize");

        assert!(!note.archived);
    }

    #[test]
    fn legacy_scratchpad_notes_default_to_unpinned() {
        let note: ScratchpadNote = serde_json::from_str(
            r#"{
                "id": "note-1",
                "title": "Old note",
                "body": "Saved before pin support",
                "updated_at_ms": 123
            }"#,
        )
        .expect("legacy scratchpad note should deserialize");

        assert!(!note.pinned);
    }

    #[test]
    fn legacy_scratchpad_notes_default_to_no_bullet_tags() {
        let note: ScratchpadNote = serde_json::from_str(
            r#"{
                "id": "note-1",
                "title": "Old note",
                "body": "- Saved before tags",
                "updated_at_ms": 123
            }"#,
        )
        .expect("legacy scratchpad note should deserialize");

        assert!(note.bullet_tags.is_empty());
    }

    #[test]
    fn legacy_scratchpad_config_defaults_pinned_open_behavior_off() {
        let scratchpad: ScratchpadConfig = serde_json::from_str(
            r#"{
                "notes": [],
                "active_note_id": null,
                "read_mode": false
            }"#,
        )
        .expect("legacy scratchpad config should deserialize");

        assert!(!scratchpad.open_last_pinned_note);
        assert_eq!(scratchpad.last_active_pinned_note_id, None);
        assert_eq!(scratchpad.shortcut, None);
        assert_eq!(scratchpad.last_shortcut, None);
        assert!(scratchpad.spotlight_indexing);
        assert!(scratchpad.tags.is_empty());
    }

    #[test]
    fn transcription_languages_default_to_single_english_selection() {
        let config = Config::default();

        assert!(!config.transcription_languages.auto_detect);
        assert_eq!(
            config.transcription_languages.selected_languages,
            vec!["en-US"]
        );
        assert_eq!(config.transcription_language_for_engine(), Some("en"));
    }

    #[test]
    fn regional_language_variants_map_to_engine_codes() {
        let british = Config {
            transcription_languages: TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["en-GB".to_string()],
            },
            ..Config::default()
        };
        let swiss_german = Config {
            transcription_languages: TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["de-CH".to_string()],
            },
            ..Config::default()
        };
        let traditional_chinese = Config {
            transcription_languages: TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["zh-Hant".to_string()],
            },
            ..Config::default()
        };

        assert_eq!(british.transcription_language_for_engine(), Some("en"));
        assert_eq!(swiss_german.transcription_language_for_engine(), Some("de"));
        assert_eq!(
            traditional_chinese.transcription_language_for_engine(),
            Some("zh")
        );
    }

    #[test]
    fn french_spacing_applies_when_french_is_selected() {
        let config = Config {
            transcription_languages: TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["en-US".to_string(), "fr".to_string()],
            },
            ..Config::default()
        };

        assert!(config.uses_french_typographic_spacing());
    }

    #[test]
    fn french_spacing_skips_auto_detect_and_developer_contexts() {
        let auto_detect = Config {
            transcription_languages: TranscriptionLanguageConfig {
                auto_detect: true,
                selected_languages: vec!["fr".to_string()],
            },
            ..Config::default()
        };
        let developer_context = Config {
            transcription_languages: TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["fr".to_string()],
            },
            suppress_french_typographic_spacing: true,
            ..Config::default()
        };

        assert!(!auto_detect.uses_french_typographic_spacing());
        assert!(!developer_context.uses_french_typographic_spacing());
    }

    #[test]
    fn legacy_configs_include_transcription_language_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert!(!config.transcription_languages.auto_detect);
        assert_eq!(config.transcription_language_for_engine(), Some("en"));
    }

    #[test]
    fn auto_detect_omits_forced_engine_language() {
        let config = Config {
            transcription_languages: TranscriptionLanguageConfig {
                auto_detect: true,
                selected_languages: vec!["en".to_string()],
            },
            ..Config::default()
        };

        assert_eq!(config.transcription_language_for_engine(), None);
    }

    #[test]
    fn multiple_selected_languages_use_engine_auto_detection() {
        let config = Config {
            transcription_languages: TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["en".to_string(), "de".to_string()],
            },
            ..Config::default()
        };

        assert_eq!(config.transcription_language_for_engine(), None);
    }

    #[test]
    fn privacy_mode_defaults_to_off() {
        let config = Config::default();

        assert!(!config.privacy_mode.enabled);
        assert!(config.cloud_processing_allowed());
        assert_eq!(
            config.transcription_engine_for_processing(),
            EnginePreference::LocalFirst
        );
    }

    #[test]
    fn legacy_configs_include_privacy_mode_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "cloud_only",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert!(!config.privacy_mode.enabled);
        assert!(config.cloud_processing_allowed());
    }

    #[test]
    fn privacy_mode_forces_local_transcription() {
        let config = Config {
            whisper_engine: EnginePreference::CloudOnly,
            privacy_mode: PrivacyModeConfig { enabled: true },
            ..Config::default()
        };

        assert!(!config.cloud_processing_allowed());
        assert_eq!(
            config.transcription_engine_for_processing(),
            EnginePreference::LocalOnly
        );
    }

    #[test]
    fn local_data_storage_defaults_to_store_locally() {
        let config = Config::default();

        assert_eq!(
            config.local_data_storage,
            LocalDataStoragePolicy::StoreLocally
        );
    }

    #[test]
    fn legacy_configs_include_local_data_storage_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "hotkey": "Control+Option+Space",
                "whisper_engine": "local_first",
                "whisper_model_size": "base"
            }"#,
        )
        .expect("legacy config should deserialize");

        assert_eq!(
            config.local_data_storage,
            LocalDataStoragePolicy::StoreLocally
        );
    }
}
