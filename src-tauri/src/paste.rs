use crate::app_context::{self, AppContext};
use crate::pipeline::{emit_status, PipelineStatus};
use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tracing::{info, warn};

const CLIPBOARD_RETRIES: usize = 20;
const CLIPBOARD_RETRY_DELAY: Duration = Duration::from_millis(5);
const COPY_RETRIES: usize = 50;
const COPY_RETRY_DELAY: Duration = Duration::from_millis(10);
const RESTORE_DELAY: Duration = Duration::from_millis(250);
const CHUNK_PASTE_DELAY: Duration = Duration::from_millis(80);
const CLAUDE_CODE_CHUNK_CHARS: usize = 800;
const CODEX_CHUNK_CHARS: usize = 1_000;
const MULTILINE_CHUNK_NEWLINES: usize = 3;

pub struct PasteController {
    clipboard: Mutex<Option<Clipboard>>,
    enigo: Mutex<Option<SendEnigo>>,
    accessibility_prompted: AtomicBool,
}

/// Enigo's macOS backend wraps CoreGraphics handles that are not Send in the
/// upstream type. Typr keeps one instance behind a mutex and only uses it for
/// short paste keystrokes.
struct SendEnigo(Enigo);
unsafe impl Send for SendEnigo {}

impl PasteController {
    pub fn new() -> Self {
        Self {
            clipboard: Mutex::new(Clipboard::new().ok()),
            enigo: Mutex::new(None),
            accessibility_prompted: AtomicBool::new(false),
        }
    }

    pub fn paste_text_and_maybe_enter(
        &self,
        app: &AppHandle,
        text: &str,
        press_enter: bool,
    ) -> Result<(), String> {
        let app_context = app_context::current_app_context();
        let result = self.try_paste_text(text, press_enter, app_context.as_ref());
        match &result {
            Ok(()) => info!(bytes = text.len(), press_enter, "paste completed"),
            Err(error) => {
                warn!(%error, "paste failed");
                emit_status(app, PipelineStatus::Error(self.status_message(error)));
            }
        }
        result
    }

    pub fn capture_selected_text(&self) -> Result<String, String> {
        self.capture_selected_text_optional()?
            .ok_or_else(|| "Select text before running a transform.".to_string())
    }

    pub fn capture_selected_text_optional(&self) -> Result<Option<String>, String> {
        let sentinel = copy_sentinel();
        let (previous, copied) = {
            let mut clipboard = self.clipboard()?;
            let clipboard = clipboard
                .as_mut()
                .ok_or_else(|| "Clipboard unavailable".to_string())?;
            let previous = clipboard.get_text().ok();
            let copied = clipboard
                .set_text(&sentinel)
                .map_err(|e| format!("Failed to prepare clipboard: {}", e))
                .and_then(|_| self.wait_for_clipboard_text(clipboard, &sentinel))
                .and_then(|_| self.dispatch_copy())
                .and_then(|_| self.wait_for_clipboard_change(clipboard, &sentinel));
            (previous, copied)
        };

        self.restore_clipboard(previous);
        copied.map(|text| {
            if text.trim().is_empty() {
                None
            } else {
                Some(text)
            }
        })
    }

    pub fn copy_text_to_clipboard(&self, text: &str) -> Result<(), String> {
        let mut clipboard = self.clipboard()?;
        let clipboard = clipboard
            .as_mut()
            .ok_or_else(|| "Clipboard unavailable".to_string())?;
        clipboard
            .set_text(text)
            .map_err(|e| format!("Failed to copy text to clipboard: {}", e))?;
        self.wait_for_clipboard_text(clipboard, text)
    }

    fn try_paste_text(
        &self,
        text: &str,
        press_enter: bool,
        app_context: Option<&AppContext>,
    ) -> Result<(), String> {
        if text.trim().is_empty() {
            return if press_enter {
                self.dispatch_enter()
            } else {
                Ok(())
            };
        }

        let segments = paste_segments_for_context(text, app_context);
        let (previous, paste_result) = {
            let mut clipboard = self.clipboard()?;
            let clipboard = clipboard
                .as_mut()
                .ok_or_else(|| "Clipboard unavailable".to_string())?;
            let previous = clipboard.get_text().ok();
            let mut paste_result = Ok(());

            for (index, segment) in segments.iter().enumerate() {
                paste_result = clipboard
                    .set_text(segment)
                    .map_err(|e| format!("Failed to set clipboard: {}", e))
                    .and_then(|_| self.wait_for_clipboard_text(clipboard, segment))
                    .and_then(|_| self.dispatch_paste());

                if paste_result.is_err() {
                    break;
                }

                if segments.len() > 1 && index + 1 < segments.len() {
                    thread::sleep(CHUNK_PASTE_DELAY);
                }
            }

            (previous, paste_result)
        };

        if let Err(error) = paste_result {
            self.restore_clipboard(previous);
            return Err(error);
        }

        let enter_result = if press_enter {
            self.dispatch_enter()
        } else {
            Ok(())
        };
        thread::sleep(RESTORE_DELAY);
        self.restore_clipboard(previous);
        enter_result
    }

    fn clipboard(&self) -> Result<std::sync::MutexGuard<'_, Option<Clipboard>>, String> {
        let guard = self
            .clipboard
            .lock()
            .map_err(|e| format!("Clipboard lock error: {}", e))?;
        if guard.is_none() {
            return Err("Clipboard unavailable".to_string());
        }
        Ok(guard)
    }

    fn wait_for_clipboard_text(
        &self,
        clipboard: &mut Clipboard,
        expected: &str,
    ) -> Result<(), String> {
        for _ in 0..CLIPBOARD_RETRIES {
            match clipboard.get_text() {
                Ok(current) if current == expected => return Ok(()),
                Ok(_) | Err(_) => thread::sleep(CLIPBOARD_RETRY_DELAY),
            }
        }
        Err("Clipboard did not accept transcribed text".to_string())
    }

    fn wait_for_clipboard_change(
        &self,
        clipboard: &mut Clipboard,
        sentinel: &str,
    ) -> Result<String, String> {
        for _ in 0..COPY_RETRIES {
            match clipboard.get_text() {
                Ok(current) if current != sentinel => return Ok(current),
                Ok(_) | Err(_) => thread::sleep(COPY_RETRY_DELAY),
            }
        }
        Ok(String::new())
    }

    fn dispatch_paste(&self) -> Result<(), String> {
        let mut guard = self
            .enigo
            .lock()
            .map_err(|e| format!("Input lock error: {}", e))?;
        if guard.is_none() {
            let enigo = Enigo::new(&Settings::default()).map_err(|e| {
                format!("Accessibility permission may be required: failed to initialize input simulator: {}", e)
            })?;
            *guard = Some(SendEnigo(enigo));
        }
        let enigo = guard
            .as_mut()
            .ok_or_else(|| "Input simulator unavailable".to_string())?;

        enigo
            .0
            .key(Key::Meta, Direction::Press)
            .map_err(|e| format!("Accessibility permission may be required: {}", e))?;
        let click_result = enigo
            .0
            .key(Key::Unicode('v'), Direction::Click)
            .map_err(|e| format!("Accessibility permission may be required: {}", e));
        let release_result = enigo
            .0
            .key(Key::Meta, Direction::Release)
            .map_err(|e| format!("Accessibility permission may be required: {}", e));

        click_result.and(release_result)
    }

    fn dispatch_copy(&self) -> Result<(), String> {
        let mut guard = self
            .enigo
            .lock()
            .map_err(|e| format!("Input lock error: {}", e))?;
        if guard.is_none() {
            let enigo = Enigo::new(&Settings::default()).map_err(|e| {
                format!("Accessibility permission may be required: failed to initialize input simulator: {}", e)
            })?;
            *guard = Some(SendEnigo(enigo));
        }
        let enigo = guard
            .as_mut()
            .ok_or_else(|| "Input simulator unavailable".to_string())?;

        enigo
            .0
            .key(Key::Meta, Direction::Press)
            .map_err(|e| format!("Accessibility permission may be required: {}", e))?;
        let click_result = enigo
            .0
            .key(Key::Unicode('c'), Direction::Click)
            .map_err(|e| format!("Accessibility permission may be required: {}", e));
        let release_result = enigo
            .0
            .key(Key::Meta, Direction::Release)
            .map_err(|e| format!("Accessibility permission may be required: {}", e));

        click_result.and(release_result)
    }

    fn dispatch_enter(&self) -> Result<(), String> {
        let mut guard = self
            .enigo
            .lock()
            .map_err(|e| format!("Input lock error: {}", e))?;
        if guard.is_none() {
            let enigo = Enigo::new(&Settings::default()).map_err(|e| {
                format!("Accessibility permission may be required: failed to initialize input simulator: {}", e)
            })?;
            *guard = Some(SendEnigo(enigo));
        }
        let enigo = guard
            .as_mut()
            .ok_or_else(|| "Input simulator unavailable".to_string())?;

        enigo
            .0
            .key(Key::Return, Direction::Click)
            .map_err(|e| format!("Accessibility permission may be required: {}", e))
    }

    fn restore_clipboard(&self, previous: Option<String>) {
        let Ok(mut guard) = self.clipboard.lock() else {
            return;
        };
        let Some(clipboard) = guard.as_mut() else {
            return;
        };

        let result = match previous {
            Some(text) => clipboard.set_text(text),
            None => clipboard.clear(),
        };

        if let Err(error) = result {
            warn!(%error, "failed to restore clipboard");
        }
    }

    fn status_message(&self, error: &str) -> String {
        if error.contains("Accessibility permission")
            && !self.accessibility_prompted.swap(true, Ordering::Relaxed)
        {
            return "Accessibility permission is required before Typr can paste text. Open System Settings and allow Typr under Privacy & Security > Accessibility.".to_string();
        }

        error.to_string()
    }
}

fn copy_sentinel() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("__TYPR_COPY_SENTINEL_{}__", nanos)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AiCliPasteTarget {
    ClaudeCode,
    Codex,
}

impl AiCliPasteTarget {
    fn max_chars(self) -> usize {
        match self {
            AiCliPasteTarget::ClaudeCode => CLAUDE_CODE_CHUNK_CHARS,
            AiCliPasteTarget::Codex => CODEX_CHUNK_CHARS,
        }
    }
}

fn paste_segments_for_context(text: &str, app_context: Option<&AppContext>) -> Vec<String> {
    let Some(target) = ai_cli_paste_target(app_context) else {
        return vec![text.to_string()];
    };

    let max_chars = target.max_chars();
    let char_count = text.chars().count();
    let newline_count = text.chars().filter(|ch| *ch == '\n').count();

    if char_count <= max_chars && newline_count < MULTILINE_CHUNK_NEWLINES {
        return vec![text.to_string()];
    }

    if char_count <= max_chars {
        return split_after_newlines(text);
    }

    split_at_soft_boundaries(text, max_chars)
}

fn ai_cli_paste_target(app_context: Option<&AppContext>) -> Option<AiCliPasteTarget> {
    let context = app_context?;
    let app_identity = normalize_context_parts(&[
        context.app_name.as_str(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);
    let searchable = normalize_context_parts(&[
        context.app_name.as_str(),
        context.window_title.as_deref().unwrap_or_default(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);

    let is_cli_host = contains_any(&app_identity, AI_CLI_HOST_MARKERS);
    let is_direct_ai_cli = contains_any(&app_identity, DIRECT_AI_CLI_MARKERS);
    if !is_cli_host && !is_direct_ai_cli {
        return None;
    }

    if searchable.contains("codex") {
        return Some(AiCliPasteTarget::Codex);
    }

    if searchable.contains("claude code") || searchable.contains("claude-code") {
        return Some(AiCliPasteTarget::ClaudeCode);
    }

    if is_cli_host && searchable.contains("claude") {
        return Some(AiCliPasteTarget::ClaudeCode);
    }

    None
}

fn split_after_newlines(text: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut start = 0;

    for (index, ch) in text.char_indices() {
        if ch == '\n' {
            let end = index + ch.len_utf8();
            segments.push(text[start..end].to_string());
            start = end;
        }
    }

    if start < text.len() {
        segments.push(text[start..].to_string());
    }

    segments
}

fn split_at_soft_boundaries(text: &str, max_chars: usize) -> Vec<String> {
    let mut segments = Vec::new();
    let mut remaining = text;

    while remaining.chars().count() > max_chars {
        let cut = chunk_boundary(remaining, max_chars);
        let (head, tail) = remaining.split_at(cut);
        segments.push(head.to_string());
        remaining = tail;
    }

    if !remaining.is_empty() {
        segments.push(remaining.to_string());
    }

    segments
}

fn chunk_boundary(text: &str, max_chars: usize) -> usize {
    let hard_cut = byte_index_after_chars(text, max_chars);
    if hard_cut >= text.len() {
        return text.len();
    }

    let minimum_soft_cut = hard_cut / 2;
    text[..hard_cut]
        .char_indices()
        .rev()
        .find(|(index, ch)| *index >= minimum_soft_cut && matches!(ch, ' ' | '\n' | '\t'))
        .map(|(index, ch)| index + ch.len_utf8())
        .unwrap_or(hard_cut)
}

fn byte_index_after_chars(text: &str, max_chars: usize) -> usize {
    for (count, (index, _)) in text.char_indices().enumerate() {
        if count == max_chars {
            return index;
        }
    }
    text.len()
}

fn normalize_context_parts(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|part| !part.trim().is_empty())
        .map(|part| part.to_lowercase())
        .collect::<Vec<_>>()
        .join("\n")
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

const AI_CLI_HOST_MARKERS: &[&str] = &[
    "terminal",
    "com.apple.terminal",
    "iterm",
    "com.googlecode.iterm2",
    "warp",
    "dev.warp.warp-stable",
    "cursor",
    "com.todesktop.230313mzl4w4u92",
    "windsurf",
    "com.exafunction.windsurf",
    "visual studio code",
    "com.microsoft.vscode",
    "vscode",
];

const DIRECT_AI_CLI_MARKERS: &[&str] = &["claude code", "claude-code", "codex"];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_context::AppContext;

    fn context(app_name: &str, window_title: Option<&str>, bundle_id: Option<&str>) -> AppContext {
        AppContext {
            app_name: app_name.to_string(),
            window_title: window_title.map(str::to_string),
            bundle_id: bundle_id.map(str::to_string),
        }
    }

    #[test]
    fn claude_code_paste_segments_split_prompts_over_eight_hundred_characters() {
        let text = (0..180)
            .map(|index| format!("word{}", index))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.chars().count() > 800);

        let segments = paste_segments_for_context(
            &text,
            Some(&context(
                "Terminal",
                Some("claude - zsh"),
                Some("com.apple.Terminal"),
            )),
        );

        assert!(segments.len() > 1);
        assert_eq!(segments.concat(), text);
        assert!(segments
            .iter()
            .all(|segment| segment.chars().count() <= 800));
    }

    #[test]
    fn claude_code_paste_segments_split_short_multiline_prompts() {
        let text = "First paragraph.\nSecond paragraph.\nThird paragraph.\nFourth paragraph.";

        let segments = paste_segments_for_context(
            text,
            Some(&context(
                "iTerm2",
                Some("Claude Code"),
                Some("com.googlecode.iterm2"),
            )),
        );

        assert!(segments.len() > 1);
        assert_eq!(segments.concat(), text);
    }

    #[test]
    fn codex_paste_segments_split_prompts_over_one_thousand_characters() {
        let text = (0..210)
            .map(|index| format!("token{}", index))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.chars().count() > 1_000);

        let segments = paste_segments_for_context(
            &text,
            Some(&context(
                "Terminal",
                Some("codex - typr"),
                Some("com.apple.Terminal"),
            )),
        );

        assert!(segments.len() > 1);
        assert_eq!(segments.concat(), text);
        assert!(segments
            .iter()
            .all(|segment| segment.chars().count() <= 1_000));
    }

    #[test]
    fn non_ai_cli_targets_paste_as_one_segment() {
        let text = "a".repeat(1_200);

        let segments = paste_segments_for_context(
            &text,
            Some(&context(
                "Slack",
                Some("Studio Resonate"),
                Some("com.tinyspeck.slackmacgap"),
            )),
        );

        assert_eq!(segments, vec![text]);
    }
}
