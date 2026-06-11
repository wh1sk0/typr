use crate::config::Config;
use serde::{Deserialize, Serialize};

pub fn command_mode_system_prompt(selected_text: Option<&str>) -> String {
    let mut prompt = "You are Typr Command Mode, a voice-controlled writing assistant. Follow the spoken command exactly while preserving concrete facts, URLs, hyperlinks, Markdown link syntax, and HTML anchors.".to_string();

    if selected_text
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .is_some()
    {
        prompt.push_str(" The user has a highlighted selection. Transform or answer using that selection as context, then replace the highlighted selection. Return only the replacement text.");
    } else {
        prompt.push_str(" There is no highlighted selection. Generate the requested answer or content to insert at the cursor. Return only the text to insert.");
    }

    prompt
}

pub fn command_user_prompt(command: &str, selected_text: Option<&str>) -> Result<String, String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("Speak a command before releasing Command Mode.".to_string());
    }

    if let Some(selection) = selected_text.and_then(non_empty_trimmed) {
        validate_selection(selection)?;
        return Ok(format!(
            "Spoken command:\n{}\n\nHighlighted selection:\n{}",
            command, selection
        ));
    }

    Ok(format!("Spoken command:\n{}", command))
}

pub fn should_replace_selection(selected_text: Option<&str>, transformed_text: &str) -> bool {
    let Some(selection) = selected_text.and_then(non_empty_trimmed) else {
        return !transformed_text.trim().is_empty();
    };

    normalize_for_comparison(selection) != normalize_for_comparison(transformed_text)
}

pub fn cancelled_message() -> &'static str {
    "Command Mode cancelled."
}

pub fn paste_fallback_message() -> &'static str {
    "Could not paste the Command Mode result, so Typr copied it to the clipboard. Press Cmd+V to paste it manually."
}

pub async fn run_command_mode(
    command: &str,
    selected_text: Option<&str>,
    config: &Config,
    http: &reqwest::Client,
) -> Result<String, String> {
    let user_prompt = command_user_prompt(command, selected_text)?;
    if !config.cloud_processing_allowed() {
        return Err("Command Mode is unavailable while Privacy Mode is on.".to_string());
    }

    let api_key = config
        .groq_api_key
        .as_deref()
        .ok_or("Groq API key is required for Command Mode.")?;

    let request = ChatRequest {
        model: COMMAND_MODE_MODEL,
        temperature: 0.2,
        messages: vec![
            ChatMessage {
                role: "system",
                content: command_mode_system_prompt(selected_text),
            },
            ChatMessage {
                role: "user",
                content: user_prompt,
            },
        ],
    };

    let response = http
        .post(GROQ_CHAT_URL)
        .header("Authorization", format!("Bearer {}", api_key))
        .json(&request)
        .send()
        .await
        .map_err(|e| format!("Command Mode request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Command Mode error {}: {}", status, body));
    }

    let body: ChatResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to read Command Mode response: {}", e))?;
    let content = body
        .choices
        .first()
        .map(|choice| choice.message.content.trim().to_string())
        .filter(|content| !content.is_empty())
        .ok_or("Command Mode returned empty text")?;

    if !should_replace_selection(selected_text, &content) {
        return Err("Your text looks good.".to_string());
    }

    Ok(content)
}

fn validate_selection(text: &str) -> Result<(), String> {
    if word_count(text) > 1000 {
        return Err("Command Mode supports up to 1,000 selected words at a time.".to_string());
    }
    Ok(())
}

fn non_empty_trimmed(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn normalize_for_comparison(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| !word.is_empty())
        .count()
}

const GROQ_CHAT_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
const COMMAND_MODE_MODEL: &str = "llama-3.1-8b-instant";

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
    use crate::config::Config;

    fn sample_words(count: usize) -> String {
        (0..count)
            .map(|index| format!("word{}", index))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn command_mode_defaults_to_enabled() {
        let config = Config::default();

        assert!(config.command_mode.enabled);
    }

    #[tokio::test]
    async fn privacy_mode_blocks_command_mode_before_cloud_auth() {
        let config = Config {
            privacy_mode: crate::config::PrivacyModeConfig { enabled: true },
            ..Config::default()
        };

        let result =
            run_command_mode("make this shorter", None, &config, &reqwest::Client::new()).await;

        assert_eq!(
            result,
            Err("Command Mode is unavailable while Privacy Mode is on.".to_string())
        );
    }

    #[test]
    fn command_prompt_with_selection_replaces_highlighted_text() {
        let prompt = command_mode_system_prompt(Some("This paragraph is too long."));

        assert!(prompt.contains("highlighted selection"));
        assert!(prompt.contains("Return only the replacement text"));
    }

    #[test]
    fn command_prompt_without_selection_inserts_answer_at_cursor() {
        let prompt = command_mode_system_prompt(None);

        assert!(prompt.contains("no highlighted selection"));
        assert!(prompt.contains("insert at the cursor"));
        assert!(prompt.contains("Return only the text to insert"));
    }

    #[test]
    fn command_user_prompt_includes_command_and_selection() {
        let prompt = command_user_prompt(
            "Make this more assertive and concise",
            Some("I think maybe we should probably follow up soon."),
        )
        .unwrap();

        assert!(prompt.contains("Make this more assertive and concise"));
        assert!(prompt.contains("I think maybe we should probably follow up soon."));
    }

    #[test]
    fn command_mode_rejects_blank_spoken_command() {
        assert_eq!(
            command_user_prompt("   ", Some("Selected text")).unwrap_err(),
            "Speak a command before releasing Command Mode."
        );
    }

    #[test]
    fn command_mode_rejects_selection_over_one_thousand_words() {
        assert_eq!(
            command_user_prompt("Summarize this", Some(&sample_words(1001))).unwrap_err(),
            "Command Mode supports up to 1,000 selected words at a time."
        );
    }

    #[test]
    fn should_replace_selection_detects_unchanged_output() {
        assert!(!should_replace_selection(
            Some("This text is already clear."),
            "This text is already clear."
        ));
        assert!(should_replace_selection(
            Some("This text is already clear."),
            "This text is clearer."
        ));
        assert!(should_replace_selection(None, "An inserted answer."));
    }

    #[test]
    fn command_mode_cancelled_message_matches_notification_copy() {
        assert_eq!(cancelled_message(), "Command Mode cancelled.");
    }

    #[test]
    fn paste_fallback_message_tells_user_to_paste_manually() {
        let message = paste_fallback_message();

        assert!(message.contains("copied it to the clipboard"));
        assert!(message.contains("Cmd+V"));
    }
}
