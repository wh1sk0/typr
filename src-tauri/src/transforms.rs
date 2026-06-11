use crate::config::{Config, TransformRule, TransformSettings};
use serde::{Deserialize, Serialize};

#[cfg(test)]
pub fn primary_transform(settings: &TransformSettings) -> Option<&TransformRule> {
    if !settings.enabled {
        return None;
    }

    settings.rules.iter().find(|rule| rule.is_complete())
}

pub fn transform_at_slot(settings: &TransformSettings, slot: usize) -> Option<&TransformRule> {
    if !settings.enabled || slot >= 9 {
        return None;
    }

    settings
        .rules
        .iter()
        .filter(|rule| rule.is_complete())
        .nth(slot)
}

pub fn transform_system_prompt(rule: &TransformRule) -> String {
    let mut prompt = format!(
        "Rewrite the selected text according to this transform rule:\n{}\n\nPreserve the user's meaning unless the rule explicitly asks for a different structure, language, or tone. Always preserve all URLs, hyperlinks, Markdown link syntax [text](url), and HTML anchor tags exactly as written. Return only the transformed text.",
        rule.prompt.trim()
    );

    let samples = valid_writing_samples(rule);
    if !samples.is_empty() {
        prompt.push_str("\n\nUse these writing samples only as style guidance:");
        for (index, sample) in samples.iter().enumerate() {
            prompt.push_str(&format!("\n\nWriting sample {}:\n{}", index + 1, sample));
        }
    }

    prompt
}

pub fn validate_selection(text: &str) -> Result<(), String> {
    let words = word_count(text);
    if words == 0 {
        return Err("Select text before running a transform.".to_string());
    }
    if words > 1000 {
        return Err("Transforms support up to 1,000 words at a time.".to_string());
    }
    Ok(())
}

pub async fn transform_text(
    selected_text: &str,
    rule: &TransformRule,
    config: &Config,
    http: &reqwest::Client,
) -> Result<String, String> {
    validate_selection(selected_text)?;
    if !config.cloud_processing_allowed() {
        return Err("Transforms are unavailable while Privacy Mode is on.".to_string());
    }

    let api_key = config
        .groq_api_key
        .as_deref()
        .ok_or("Groq API key is required for transforms.")?;

    let request = ChatRequest {
        model: TRANSFORM_MODEL,
        temperature: 0.1,
        messages: vec![
            ChatMessage {
                role: "system",
                content: transform_system_prompt(rule),
            },
            ChatMessage {
                role: "user",
                content: selected_text.trim().to_string(),
            },
        ],
    };

    let response = http
        .post(GROQ_CHAT_URL)
        .header("Authorization", format!("Bearer {}", api_key))
        .json(&request)
        .send()
        .await
        .map_err(|e| format!("Transform request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Transform error {}: {}", status, body));
    }

    let body: ChatResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to read transform response: {}", e))?;
    let content = body
        .choices
        .first()
        .map(|choice| choice.message.content.trim().to_string())
        .filter(|content| !content.is_empty())
        .ok_or("Transform returned empty text")?;

    Ok(content)
}

impl TransformRule {
    pub fn is_complete(&self) -> bool {
        !self.name.trim().is_empty() && !self.prompt.trim().is_empty()
    }
}

fn valid_writing_samples(rule: &TransformRule) -> Vec<&str> {
    rule.writing_samples
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|sample| {
            let words = word_count(sample);
            (50..=500).contains(&words)
        })
        .take(5)
        .collect()
}

fn word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| !word.is_empty())
        .count()
}

const GROQ_CHAT_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
const TRANSFORM_MODEL: &str = "llama-3.1-8b-instant";

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    temperature: f32,
    messages: Vec<ChatMessage>,
}

#[derive(Serialize)]
struct ChatMessage {
    role: &'static str,
    content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Deserialize)]
struct ChatChoiceMessage {
    content: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_words(count: usize) -> String {
        (0..count)
            .map(|index| format!("word{}", index))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn default_transforms_include_polish_and_prompt_engineer() {
        let settings = TransformSettings::default();

        assert!(settings.enabled);
        assert_eq!(settings.rules.len(), 2);
        assert_eq!(settings.rules[0].name, "Polish");
        assert_eq!(settings.rules[0].shortcut.as_deref(), Some("Option+1"));
        assert_eq!(settings.rules[1].name, "Prompt Engineer");
        assert_eq!(settings.rules[1].shortcut.as_deref(), Some("Option+2"));
    }

    #[test]
    fn transform_at_slot_uses_flow_transform_slots() {
        let settings = TransformSettings {
            enabled: true,
            rules: (1..=9)
                .map(|slot| TransformRule {
                    name: format!("Slot {}", slot),
                    prompt: format!("Apply transform slot {}.", slot),
                    shortcut: Some(format!("Option+{}", slot)),
                    writing_samples: Vec::new(),
                    built_in: slot <= 2,
                })
                .collect(),
        };

        assert_eq!(transform_at_slot(&settings, 0).unwrap().name, "Slot 1");
        assert_eq!(transform_at_slot(&settings, 1).unwrap().name, "Slot 2");
        assert_eq!(transform_at_slot(&settings, 8).unwrap().name, "Slot 9");
        assert!(transform_at_slot(&settings, 9).is_none());
    }

    #[test]
    fn transform_slots_accept_legacy_rules_without_saved_shortcuts() {
        let settings = TransformSettings {
            enabled: true,
            rules: vec![
                TransformRule {
                    name: "Polish".to_string(),
                    prompt: "Fix grammar.".to_string(),
                    shortcut: Some("Control+Cmd+P".to_string()),
                    writing_samples: Vec::new(),
                    built_in: true,
                },
                TransformRule {
                    name: "Prompt Engineer".to_string(),
                    prompt: "Rewrite as a prompt.".to_string(),
                    shortcut: None,
                    writing_samples: Vec::new(),
                    built_in: true,
                },
            ],
        };

        assert_eq!(transform_at_slot(&settings, 0).unwrap().name, "Polish");
        assert_eq!(
            transform_at_slot(&settings, 1).unwrap().name,
            "Prompt Engineer"
        );
    }

    #[test]
    fn primary_transform_uses_first_complete_rule_when_enabled() {
        let settings = TransformSettings {
            enabled: true,
            rules: vec![
                TransformRule {
                    name: "Incomplete".to_string(),
                    prompt: "".to_string(),
                    shortcut: Some("Control+Cmd+1".to_string()),
                    writing_samples: Vec::new(),
                    built_in: false,
                },
                TransformRule {
                    name: "Make Formal".to_string(),
                    prompt: "Rewrite in a professional tone.".to_string(),
                    shortcut: Some("Control+Cmd+2".to_string()),
                    writing_samples: Vec::new(),
                    built_in: false,
                },
            ],
        };

        assert_eq!(primary_transform(&settings).unwrap().name, "Make Formal");
    }

    #[test]
    fn primary_transform_is_none_when_transforms_are_disabled() {
        let settings = TransformSettings {
            enabled: false,
            ..TransformSettings::default()
        };

        assert!(primary_transform(&settings).is_none());
    }

    #[test]
    fn transform_prompt_preserves_links_and_includes_rule() {
        let rule = TransformRule {
            name: "Fix Grammar".to_string(),
            prompt: "Fix all grammar and spelling errors. Keep the original tone.".to_string(),
            shortcut: Some("Control+Cmd+P".to_string()),
            writing_samples: Vec::new(),
            built_in: false,
        };

        let prompt = transform_system_prompt(&rule);

        assert!(prompt.contains("Fix all grammar and spelling errors"));
        assert!(prompt.contains("preserve all URLs"));
        assert!(prompt.contains("Markdown link syntax"));
        assert!(prompt.contains("Return only the transformed text"));
    }

    #[test]
    fn transform_prompt_includes_up_to_five_valid_writing_samples() {
        let rule = TransformRule {
            name: "My Voice".to_string(),
            prompt: "Rewrite in my style.".to_string(),
            shortcut: Some("Control+Cmd+P".to_string()),
            writing_samples: vec![
                "too short".to_string(),
                sample_words(50),
                sample_words(75),
                sample_words(100),
                sample_words(125),
                sample_words(150),
                sample_words(175),
                sample_words(501),
            ],
            built_in: false,
        };

        let prompt = transform_system_prompt(&rule);

        assert!(!prompt.contains("too short"));
        assert!(!prompt.contains("word500"));
        assert_eq!(prompt.matches("Writing sample").count(), 5);
    }

    #[test]
    fn validate_selection_rejects_more_than_one_thousand_words() {
        assert!(validate_selection(&sample_words(1000)).is_ok());
        assert_eq!(
            validate_selection(&sample_words(1001)).unwrap_err(),
            "Transforms support up to 1,000 words at a time."
        );
    }

    #[tokio::test]
    async fn privacy_mode_blocks_transforms_before_cloud_auth() {
        let config = Config {
            privacy_mode: crate::config::PrivacyModeConfig { enabled: true },
            ..Config::default()
        };
        let rule = TransformRule {
            name: "Polish".to_string(),
            prompt: "Fix grammar.".to_string(),
            shortcut: Some("Control+Cmd+P".to_string()),
            writing_samples: Vec::new(),
            built_in: true,
        };

        let result = transform_text("hello world", &rule, &config, &reqwest::Client::new()).await;

        assert_eq!(
            result,
            Err("Transforms are unavailable while Privacy Mode is on.".to_string())
        );
    }
}
