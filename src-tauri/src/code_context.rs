use crate::app_context::{self, AppContext};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use tracing::{info, warn};

const MAX_SYMBOLS: usize = 200;
const MAX_FILES: usize = 200;
const MAX_ACCESSIBILITY_ELEMENTS: usize = 3000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeContext {
    pub symbols: Vec<String>,
    pub files: Vec<String>,
}

pub fn collect_for_context(context: &AppContext) -> Option<CodeContext> {
    if !app_context::supports_variable_recognition(context)
        && !app_context::supports_file_tagging(context)
    {
        return None;
    }

    let snapshot = current_accessibility_snapshot().unwrap_or_default();
    let mut symbols = extract_symbols(&snapshot);
    let mut files = extract_files(&snapshot);

    if let Some(window_title) = &context.window_title {
        merge_unique(&mut symbols, extract_symbols(window_title), MAX_SYMBOLS);
        merge_unique(&mut files, extract_files(window_title), MAX_FILES);
    }

    merge_cached_files(&mut files);
    cache_files(&files);

    if symbols.is_empty() && files.is_empty() {
        return None;
    }

    info!(
        symbol_count = symbols.len(),
        file_count = files.len(),
        "collected active IDE code context"
    );
    Some(CodeContext { symbols, files })
}

#[cfg(target_os = "macos")]
fn current_accessibility_snapshot() -> Option<String> {
    let script = format!(
        r#"
set maxItems to {max_items}
set collectedText to ""
set visitedItems to 0

on appendText(valueText)
  global collectedText
  if valueText is missing value then return
  set valueString to valueText as text
  if valueString is "" then return
  set collectedText to collectedText & linefeed & valueString
end appendText

on collectElement(elementRef)
  global visitedItems
  global maxItems
  if visitedItems is greater than maxItems then return
  set visitedItems to visitedItems + 1

  try
    appendText(name of elementRef)
  end try
  try
    appendText(value of elementRef)
  end try
  try
    appendText(description of elementRef)
  end try
  try
    appendText(title of elementRef)
  end try
  try
    set childItems to UI elements of elementRef
    repeat with childItem in childItems
      collectElement(childItem)
      if visitedItems is greater than maxItems then exit repeat
    end repeat
  end try
end collectElement

tell application "System Events"
  set frontProcess to first application process whose frontmost is true
  try
    collectElement(front window of frontProcess)
  on error
    collectElement(frontProcess)
  end try
end tell

return collectedText
"#,
        max_items = MAX_ACCESSIBILITY_ELEMENTS
    );

    match Command::new("osascript").args(["-e", &script]).output() {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            (!text.is_empty()).then_some(text)
        }
        Ok(output) => {
            warn!(
                stderr = %String::from_utf8_lossy(&output.stderr),
                "active IDE accessibility context collection failed"
            );
            None
        }
        Err(error) => {
            warn!(%error, "active IDE accessibility context collection unavailable");
            None
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn current_accessibility_snapshot() -> Option<String> {
    None
}

pub fn extract_symbols(text: &str) -> Vec<String> {
    let tokens = code_tokens(text);
    let mut functions = Vec::new();
    let mut classes = Vec::new();
    let mut variables = Vec::new();

    for (index, token) in tokens.iter().enumerate() {
        if !is_identifier(token) {
            continue;
        }

        let previous = index.checked_sub(1).and_then(|i| tokens.get(i));
        let next = tokens.get(index + 1).map(String::as_str);

        if previous
            .map(|value| FUNCTION_KEYWORDS.contains(&value.as_str()))
            .unwrap_or(false)
            || next == Some("(")
        {
            push_identifier(&mut functions, token, 50);
            continue;
        }

        if previous
            .map(|value| CLASS_KEYWORDS.contains(&value.as_str()))
            .unwrap_or(false)
        {
            push_identifier(&mut classes, token, 50);
            continue;
        }

        if previous
            .map(|value| VARIABLE_KEYWORDS.contains(&value.as_str()))
            .unwrap_or(false)
            || matches!(next, Some("=" | ":" | ":=" | "<-" | "=>"))
        {
            push_identifier(&mut variables, token, 100);
        }
    }

    let mut symbols = Vec::new();
    merge_unique(&mut symbols, functions, MAX_SYMBOLS);
    merge_unique(&mut symbols, classes, MAX_SYMBOLS);
    merge_unique(&mut symbols, variables, MAX_SYMBOLS);
    symbols
}

pub fn extract_files(text: &str) -> Vec<String> {
    let mut files = Vec::new();

    for token in text
        .split(|ch: char| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '"' | '\'' | '`' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | ','
                )
        })
        .map(|token| token.trim_matches(|ch: char| matches!(ch, ':' | ';' | '.')))
    {
        let Some(filename) = normalize_file_token(token) else {
            continue;
        };
        push_unique(&mut files, filename, MAX_FILES);
    }

    files
}

fn code_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch.is_alphanumeric() || ch == '_' || ch == '$' {
            current.push(ch);
            continue;
        }

        if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }

        match ch {
            ':' if chars.peek() == Some(&'=') => {
                chars.next();
                tokens.push(":=".to_string());
            }
            '=' if chars.peek() == Some(&'>') => {
                chars.next();
                tokens.push("=>".to_string());
            }
            '<' if chars.peek() == Some(&'-') => {
                chars.next();
                tokens.push("<-".to_string());
            }
            '(' | ')' | '=' | ':' | ';' | ',' | '.' | '{' | '}' | '[' | ']' => {
                tokens.push(ch.to_string())
            }
            _ => {}
        }
    }

    if !current.is_empty() {
        tokens.push(current);
    }

    tokens
}

fn is_identifier(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 50 || RESERVED_WORDS.contains(&value) {
        return false;
    }

    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_alphabetic() || first == '_' || first == '$') {
        return false;
    }

    chars.all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '$')
        && value.chars().any(|ch| ch.is_alphabetic())
}

fn push_identifier(values: &mut Vec<String>, value: &str, limit: usize) {
    if is_identifier(value) {
        push_unique(values, value.to_string(), limit);
    }
}

fn normalize_file_token(token: &str) -> Option<String> {
    let token = token.trim().trim_start_matches('@');
    if token.is_empty() || !token.contains('.') {
        return None;
    }

    let filename = token
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(token)
        .trim_matches(|ch: char| matches!(ch, ':' | ';' | '.'));
    let (stem, extension) = filename.rsplit_once('.')?;
    if stem.is_empty()
        || extension.is_empty()
        || stem.chars().count() > 80
        || extension.chars().count() > 12
    {
        return None;
    }

    if !SUPPORTED_FILE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()) {
        return None;
    }

    Some(filename.to_string())
}

fn merge_cached_files(files: &mut Vec<String>) {
    if let Ok(cache) = file_cache().lock() {
        merge_unique(files, cache.clone(), MAX_FILES);
    }
}

fn cache_files(files: &[String]) {
    if let Ok(mut cache) = file_cache().lock() {
        merge_unique(&mut cache, files.to_vec(), MAX_FILES);
    }
}

fn file_cache() -> &'static Mutex<Vec<String>> {
    static FILE_CACHE: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    FILE_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn merge_unique(values: &mut Vec<String>, incoming: Vec<String>, limit: usize) {
    for value in incoming {
        push_unique(values, value, limit);
    }
}

fn push_unique(values: &mut Vec<String>, value: String, limit: usize) {
    if values.len() >= limit {
        return;
    }
    let key = value.to_ascii_lowercase();
    if values
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&key))
    {
        return;
    }
    values.push(value);
}

const FUNCTION_KEYWORDS: &[&str] = &[
    "def", "fn", "func", "function", "sub", "method", "async", "await",
];
const CLASS_KEYWORDS: &[&str] = &[
    "class",
    "struct",
    "enum",
    "interface",
    "trait",
    "type",
    "protocol",
    "record",
];
const VARIABLE_KEYWORDS: &[&str] = &[
    "let",
    "const",
    "var",
    "mut",
    "static",
    "final",
    "val",
    "public",
    "private",
    "protected",
];
const RESERVED_WORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "def",
    "default",
    "defer",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "final",
    "for",
    "from",
    "func",
    "function",
    "go",
    "if",
    "impl",
    "import",
    "in",
    "interface",
    "let",
    "match",
    "mod",
    "mut",
    "new",
    "nil",
    "none",
    "null",
    "package",
    "private",
    "protocol",
    "public",
    "return",
    "self",
    "static",
    "struct",
    "super",
    "switch",
    "this",
    "throw",
    "trait",
    "true",
    "try",
    "type",
    "use",
    "val",
    "var",
    "void",
    "while",
];
const SUPPORTED_FILE_EXTENSIONS: &[&str] = &[
    "c", "cc", "cpp", "cxx", "go", "h", "hpp", "java", "js", "jsx", "mjs", "py", "rs", "swift",
    "ts", "tsx",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_symbols_from_supported_code_shapes() {
        let code = r#"
            export function clearPasteboard(value) { const userSettings = loadUserSettings(); }
            class AudioCapture {}
            fn process_text(raw_text: &str) -> String { let transcript_history = raw_text; }
            type UsageStatsSnapshot struct { totalWords int }
        "#;

        let symbols = extract_symbols(code);

        assert!(symbols.contains(&"clearPasteboard".to_string()));
        assert!(symbols.contains(&"AudioCapture".to_string()));
        assert!(symbols.contains(&"process_text".to_string()));
        assert!(symbols.contains(&"UsageStatsSnapshot".to_string()));
        assert!(symbols.contains(&"userSettings".to_string()));
        assert!(symbols.contains(&"transcript_history".to_string()));
    }

    #[test]
    fn skips_overlong_or_reserved_identifiers() {
        let code = "function this() {} const extremelyLongIdentifierNameThatShouldBeSkippedBecauseItIsOverFiftyCharacters = true;";

        let symbols = extract_symbols(code);

        assert!(!symbols.contains(&"this".to_string()));
        assert!(symbols.is_empty());
    }

    #[test]
    fn extracts_supported_filenames_from_paths_and_mentions() {
        let text =
            "Open /tmp/project/src/main.rs and @app.config.ts, then ignore README.md and style.css";

        let files = extract_files(text);

        assert_eq!(files, vec!["main.rs", "app.config.ts"]);
    }
}
