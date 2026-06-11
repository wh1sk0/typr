use crate::config::{
    CleanupLevel, Config, FileTaggingConfig, FlowStyle, ReplacementRule, Snippet, StyleCategory,
    VariableRecognitionConfig,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tracing::warn;

const GROQ_CHAT_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
const POLISH_MODEL: &str = "llama-3.1-8b-instant";

pub async fn process_text(
    raw_text: &str,
    config: &Config,
    http: &reqwest::Client,
) -> Result<ProcessedText, String> {
    let mut text = normalize_whitespace(&raw_text.replace("[BLANK_AUDIO]", ""));
    let dictionary_terms = config.dictionary_terms();
    let dictionary_result = apply_dictionary(&text, &dictionary_terms, &config.replacement_rules);
    let replacement_changed_text = dictionary_result.replacement_changed_text;
    let correction_terms = dictionary_result.correction_terms;
    text = dictionary_result.text;

    text = match config.cleanup_level {
        CleanupLevel::None => text,
        CleanupLevel::Light => light_cleanup(&text),
        CleanupLevel::Polished if !config.cloud_processing_allowed() => light_cleanup(&text),
        CleanupLevel::Polished => match polish_with_groq(&text, config, http).await {
            Ok(polished) => polished,
            Err(error) => {
                warn!(%error, "polished cleanup failed; using light cleanup");
                light_cleanup(&text)
            }
        },
    };

    if !replacement_changed_text {
        text = apply_file_tagging(&text, &config.file_tagging);
        text = apply_variable_recognition(&text, &config.variable_recognition);
    }
    text = apply_snippets(&text, &config.snippets);
    if config.uses_french_typographic_spacing() {
        text = apply_french_typographic_spacing(&text);
    }

    let mut processed = apply_press_enter_command(&text, config.press_enter_enabled);
    processed.correction_terms = correction_terms;
    Ok(processed)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessedText {
    pub text: String,
    pub press_enter: bool,
    pub correction_terms: Vec<String>,
}

pub fn whisper_prompt(config: &Config) -> Option<String> {
    let terms: Vec<String> = config
        .prioritized_dictionary_terms()
        .into_iter()
        .map(|term| term.trim().to_string())
        .filter(|term| !term.is_empty())
        .take(200)
        .collect();

    if terms.is_empty() {
        None
    } else {
        Some(format!(
            "Prefer these names, brands, acronyms, and terms when transcribing: {}.",
            terms.join(", ")
        ))
    }
}

fn light_cleanup(text: &str) -> String {
    let text = remove_fillers(text);
    let text = remove_repeated_words(&text);
    let text = apply_backtrack(&text);
    let text = apply_spoken_punctuation(&text);
    let text = apply_numbered_list_formatting(&text);
    capitalize_sentences(&normalize_smart_spacing(&text))
}

fn apply_french_typographic_spacing(text: &str) -> String {
    let chars = text.chars().collect::<Vec<_>>();
    let mut output = String::with_capacity(text.len());
    let mut index = 0;

    while index < chars.len() {
        let ch = chars[index];

        if matches!(ch, ';' | '?' | '!' | '»') {
            trim_trailing_regular_spaces(&mut output);
            output.push('\u{202f}');
            output.push(ch);
            index += 1;
            continue;
        }

        if ch == ':' {
            if french_colon_needs_spacing(&chars, index) {
                trim_trailing_regular_spaces(&mut output);
                output.push('\u{202f}');
            }
            output.push(ch);
            index += 1;
            continue;
        }

        if ch == '«' {
            output.push(ch);
            index += 1;
            while chars.get(index).is_some_and(|next| *next == ' ') {
                index += 1;
            }
            output.push('\u{202f}');
            continue;
        }

        output.push(ch);
        index += 1;
    }

    output
}

fn french_colon_needs_spacing(chars: &[char], index: usize) -> bool {
    let previous = chars.get(index.wrapping_sub(1)).copied();
    let next = chars.get(index + 1).copied();

    if previous.is_some_and(|ch| ch.is_ascii_digit()) && next.is_some_and(|ch| ch.is_ascii_digit())
    {
        return false;
    }

    if next == Some('/') {
        return false;
    }

    if colon_is_inside_url_token(chars, index) {
        return false;
    }

    true
}

fn colon_is_inside_url_token(chars: &[char], index: usize) -> bool {
    let start = (0..index)
        .rfind(|position| chars[*position].is_whitespace())
        .map(|position| position + 1)
        .unwrap_or(0);
    let end = ((index + 1)..chars.len())
        .find(|position| chars[*position].is_whitespace())
        .unwrap_or(chars.len());
    let token: String = chars[start..end].iter().collect();

    token.contains("://") || token.starts_with("www.")
}

fn trim_trailing_regular_spaces(text: &mut String) {
    while text.ends_with(' ') || text.ends_with('\u{202f}') {
        text.pop();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DictionaryResult {
    text: String,
    replacement_changed_text: bool,
    correction_terms: Vec<String>,
}

fn apply_dictionary(
    text: &str,
    dictionary: &[String],
    replacements: &[ReplacementRule],
) -> DictionaryResult {
    let mut output = text.to_string();
    let mut replacement_changed_text = false;
    let mut correction_terms = Vec::new();

    for rule in replacements {
        let from = rule.from.trim();
        let to = rule.to.trim();
        if from.is_empty() || to.is_empty() {
            continue;
        }
        let replaced = replace_case_insensitive(&output, from, to);
        if replaced != output {
            replacement_changed_text = true;
            correction_terms.push(to.to_string());
        }
        output = replaced;
    }

    for term in dictionary {
        let term = term.trim();
        if term.is_empty() {
            continue;
        }
        output = replace_case_insensitive(&output, term, term);
    }

    DictionaryResult {
        text: output,
        replacement_changed_text,
        correction_terms,
    }
}

fn apply_snippets(text: &str, snippets: &[Snippet]) -> String {
    let mut usable = snippets
        .iter()
        .map(|snippet| (snippet.trigger.trim(), snippet.expansion.trim()))
        .filter(|(trigger, expansion)| !trigger.is_empty() && !expansion.is_empty())
        .collect::<Vec<_>>();

    usable.sort_by(|(left, _), (right, _)| right.len().cmp(&left.len()));

    let trigger_only = strip_surrounding_punctuation(text);
    for (trigger, expansion) in &usable {
        if trigger_only.eq_ignore_ascii_case(trigger) {
            return (*expansion).to_string();
        }
    }

    let mut output = text.to_string();
    for (trigger, expansion) in usable {
        output = replace_case_insensitive(&output, trigger, expansion);
    }

    output
}

fn apply_file_tagging(text: &str, config: &FileTaggingConfig) -> String {
    if !config.enabled || config.files.is_empty() {
        return text.to_string();
    }

    let mut aliases = config
        .files
        .iter()
        .filter_map(|file| FileTagAlias::for_file(file))
        .flat_map(|alias| alias.phrases())
        .collect::<Vec<_>>();

    aliases.sort_by(|left, right| {
        right
            .phrase
            .len()
            .cmp(&left.phrase.len())
            .then_with(|| right.filename.len().cmp(&left.filename.len()))
    });

    let mut output = text.to_string();
    for alias in aliases {
        output = replace_file_tag_phrase(&output, &alias.phrase, &alias.filename);
    }

    output
}

fn apply_variable_recognition(text: &str, config: &VariableRecognitionConfig) -> String {
    if !config.enabled || config.symbols.is_empty() {
        return text.to_string();
    }

    let mut aliases = config
        .symbols
        .iter()
        .filter_map(|symbol| CodeSymbolAlias::for_symbol(symbol))
        .flat_map(|alias| alias.phrases())
        .collect::<Vec<_>>();

    aliases.sort_by(|left, right| {
        right
            .phrase
            .len()
            .cmp(&left.phrase.len())
            .then_with(|| right.symbol.len().cmp(&left.symbol.len()))
    });

    let mut output = text.to_string();
    for alias in aliases {
        output = replace_code_symbol_phrase(&output, &alias.phrase, &alias.symbol);
    }

    output
}

#[derive(Debug, Clone)]
struct FileTagAlias {
    filename: String,
    stem_words: String,
    dot_words: String,
    is_dotfile: bool,
}

#[derive(Debug, Clone)]
struct FileTagPhrase {
    filename: String,
    phrase: String,
}

#[derive(Debug, Clone)]
struct CodeSymbolAlias {
    symbol: String,
    spoken: String,
}

#[derive(Debug, Clone)]
struct CodeSymbolPhrase {
    symbol: String,
    phrase: String,
}

impl FileTagAlias {
    fn for_file(file: &str) -> Option<Self> {
        let filename = file.trim().trim_start_matches('@').to_string();
        if filename.is_empty() || !filename.contains('.') {
            return None;
        }

        let is_dotfile = filename.starts_with('.');
        let (stem, extension) = if is_dotfile {
            (filename.trim_start_matches('.'), "")
        } else {
            let (stem, extension) = filename.rsplit_once('.')?;
            if stem.is_empty() || extension.is_empty() {
                return None;
            }
            (stem, extension)
        };

        let stem_words = spoken_words(stem);
        if stem_words.is_empty() {
            return None;
        }

        let dot_words = if is_dotfile {
            format!("dot {}", stem_words)
        } else {
            let extension_words = spoken_words(extension);
            if extension_words.is_empty() {
                return None;
            }
            format!("{} dot {}", stem_words, extension_words)
        };

        Some(Self {
            filename,
            stem_words,
            dot_words,
            is_dotfile,
        })
    }

    fn phrases(self) -> Vec<FileTagPhrase> {
        let mut phrases = Vec::new();
        let filename = self.filename;

        phrases.push(FileTagPhrase {
            filename: filename.clone(),
            phrase: self.dot_words.clone(),
        });
        phrases.push(FileTagPhrase {
            filename: filename.clone(),
            phrase: filename.to_ascii_lowercase(),
        });

        if !self.is_dotfile {
            for trigger in ["tag", "tagged", "at", "@"] {
                phrases.push(FileTagPhrase {
                    filename: filename.clone(),
                    phrase: format!("{} {}", trigger, self.stem_words),
                });
                phrases.push(FileTagPhrase {
                    filename: filename.clone(),
                    phrase: format!("{} {}", trigger, self.dot_words),
                });
            }

            if self.stem_words.split_whitespace().nth(1).is_some() {
                phrases.push(FileTagPhrase {
                    filename,
                    phrase: self.stem_words,
                });
            }
        }

        phrases
    }
}

impl CodeSymbolAlias {
    fn for_symbol(symbol: &str) -> Option<Self> {
        let symbol = symbol.trim().trim_matches('`').to_string();
        if symbol.is_empty() || !symbol.chars().any(|ch| ch.is_alphanumeric()) {
            return None;
        }

        let spoken = spoken_words(&symbol);
        if spoken.is_empty() {
            return None;
        }

        Some(Self { symbol, spoken })
    }

    fn phrases(self) -> Vec<CodeSymbolPhrase> {
        let mut seen = HashSet::new();
        let mut phrases = Vec::new();

        for phrase in [self.spoken, self.symbol.to_ascii_lowercase()] {
            let phrase = phrase.trim().to_string();
            if phrase.is_empty() || !seen.insert(phrase.clone()) {
                continue;
            }

            phrases.push(CodeSymbolPhrase {
                symbol: self.symbol.clone(),
                phrase,
            });
        }

        phrases
    }
}

fn spoken_words(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let chars = value.chars().collect::<Vec<_>>();

    for (index, ch) in chars.iter().copied().enumerate() {
        if ch == '_' || ch == '-' || ch == '.' || ch.is_whitespace() {
            push_word_space(&mut output);
            continue;
        }

        if ch.is_ascii_uppercase() && index > 0 {
            let previous = chars[index - 1];
            let next = chars.get(index + 1).copied();
            if previous.is_ascii_lowercase()
                || previous.is_ascii_digit()
                || (previous.is_ascii_uppercase()
                    && next.map(|next| next.is_ascii_lowercase()).unwrap_or(false))
            {
                push_word_space(&mut output);
            }
        }

        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                output.push(lower);
            }
        } else {
            push_word_space(&mut output);
        }
    }

    normalize_whitespace(&output)
}

fn push_word_space(output: &mut String) {
    if !output.ends_with(' ') && !output.is_empty() {
        output.push(' ');
    }
}

fn replace_file_tag_phrase(text: &str, phrase: &str, filename: &str) -> String {
    if phrase.is_empty() {
        return text.to_string();
    }

    let lower_text = text.to_ascii_lowercase();
    let lower_phrase = phrase.to_ascii_lowercase();
    let mut result = String::with_capacity(text.len());
    let mut search_start = 0;

    while let Some(relative_match) = lower_text[search_start..].find(&lower_phrase) {
        let match_start = search_start + relative_match;
        let match_end = match_start + lower_phrase.len();

        if !is_char_boundary(text, match_start)
            || !is_char_boundary(text, match_end)
            || !is_file_tag_boundary(text, match_start, match_end)
        {
            result.push_str(&text[search_start..match_end]);
            search_start = match_end;
            continue;
        }

        result.push_str(&text[search_start..match_start]);
        result.push('@');
        result.push_str(filename);
        search_start = match_end;
    }

    result.push_str(&text[search_start..]);
    result
}

fn replace_code_symbol_phrase(text: &str, phrase: &str, symbol: &str) -> String {
    if phrase.is_empty() {
        return text.to_string();
    }

    let lower_text = text.to_ascii_lowercase();
    let lower_phrase = phrase.to_ascii_lowercase();
    let mut result = String::with_capacity(text.len());
    let mut search_start = 0;

    while let Some(relative_match) = lower_text[search_start..].find(&lower_phrase) {
        let match_start = search_start + relative_match;
        let match_end = match_start + lower_phrase.len();

        if !is_char_boundary(text, match_start)
            || !is_char_boundary(text, match_end)
            || !is_code_symbol_boundary(text, match_start, match_end)
            || is_inside_backticks(text, match_start)
        {
            result.push_str(&text[search_start..match_end]);
            search_start = match_end;
            continue;
        }

        result.push_str(&text[search_start..match_start]);
        result.push('`');
        result.push_str(symbol);
        result.push('`');
        search_start = match_end;
    }

    result.push_str(&text[search_start..]);
    result
}

fn is_file_tag_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    before != Some('@') && !is_word_char(before) && !is_word_char(after)
}

fn is_code_symbol_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    before != Some('@')
        && before != Some('`')
        && after != Some('`')
        && !is_word_char(before)
        && !is_word_char(after)
}

fn is_inside_backticks(text: &str, index: usize) -> bool {
    text[..index].chars().filter(|ch| *ch == '`').count() % 2 == 1
}

fn apply_press_enter_command(text: &str, enabled: bool) -> ProcessedText {
    let text = text.trim();
    if !enabled {
        return ProcessedText {
            text: text.to_string(),
            press_enter: false,
            correction_terms: Vec::new(),
        };
    }

    let command_trimmed = text
        .trim_end_matches(|ch: char| ch.is_whitespace() || (!ch.is_alphanumeric() && ch != '\''));
    let lower = command_trimmed.to_ascii_lowercase();
    let Some(command_start) = lower
        .strip_suffix("press enter")
        .map(|_| command_trimmed.len().saturating_sub("press enter".len()))
    else {
        return ProcessedText {
            text: text.to_string(),
            press_enter: false,
            correction_terms: Vec::new(),
        };
    };

    let before_command = &command_trimmed[..command_start];
    if !before_command.is_empty()
        && !before_command
            .chars()
            .next_back()
            .map(char::is_whitespace)
            .unwrap_or(false)
    {
        return ProcessedText {
            text: text.to_string(),
            press_enter: false,
            correction_terms: Vec::new(),
        };
    }

    ProcessedText {
        text: before_command.trim_end().to_string(),
        press_enter: true,
        correction_terms: Vec::new(),
    }
}

fn apply_backtrack(text: &str) -> String {
    apply_scratch_that_backtrack(&apply_actually_backtrack(text))
}

fn apply_actually_backtrack(text: &str) -> String {
    let words = split_words(text);
    let Some(index) = words
        .iter()
        .rposition(|word| normalized_word(word) == "actually")
    else {
        return text.to_string();
    };

    let before = &words[..index];
    let after = &words[index + 1..];
    if before.is_empty() || after.is_empty() {
        return text.to_string();
    }

    let replacement_len = replacement_span_len(before, after.len());
    if replacement_len == 0 {
        return text.to_string();
    }

    let mut output = before[..before.len().saturating_sub(replacement_len)].join(" ");
    if !output.is_empty() {
        output.push(' ');
    }
    output.push_str(&after.join(" "));
    output
}

fn apply_scratch_that_backtrack(text: &str) -> String {
    let words = split_words(text);
    let Some(index) = words.windows(2).rposition(|window| {
        normalized_word(window[0]) == "scratch" && normalized_word(window[1]) == "that"
    }) else {
        return text.to_string();
    };

    let before = &words[..index];
    let after = &words[index + 2..];
    if before.is_empty() || after.is_empty() {
        return text.to_string();
    }

    let replacement_len = replacement_span_len(before, after.len());
    if replacement_len == 0 {
        return text.to_string();
    }

    let mut output = before[..before.len().saturating_sub(replacement_len)].join(" ");
    if !output.is_empty() {
        output.push(' ');
    }
    output.push_str(&after.join(" "));
    output
}

fn replacement_span_len(before: &[&str], after_len: usize) -> usize {
    if after_len == 0 {
        return 0;
    }

    if let Some(preposition_index) = before.iter().rposition(|word| {
        matches!(
            normalized_word(word).as_str(),
            "at" | "for" | "to" | "by" | "on" | "in"
        )
    }) {
        return before.len().saturating_sub(preposition_index + 1).max(1);
    }

    after_len.min(before.len())
}

fn apply_spoken_punctuation(text: &str) -> String {
    let mut output = format_spoken_phrase_commands(text);
    for (phrase, replacement) in SPOKEN_PUNCTUATION {
        output = replace_spoken_command(&output, phrase, replacement);
    }
    output
}

fn format_spoken_phrase_commands(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let words = split_words(text);
    let mut index = 0;

    while index < words.len() {
        if words[index].eq_ignore_ascii_case("new")
            && words
                .get(index + 1)
                .map(|word| word.eq_ignore_ascii_case("line"))
                .unwrap_or(false)
        {
            trim_trailing_spaces(&mut output);
            output.push('\n');
            index += 2;
            continue;
        }

        if words[index].eq_ignore_ascii_case("line")
            && words
                .get(index + 1)
                .map(|word| word.eq_ignore_ascii_case("break"))
                .unwrap_or(false)
        {
            trim_trailing_spaces(&mut output);
            output.push('\n');
            index += 2;
            continue;
        }

        if words[index].eq_ignore_ascii_case("new")
            && words
                .get(index + 1)
                .map(|word| word.eq_ignore_ascii_case("paragraph"))
                .unwrap_or(false)
        {
            trim_trailing_spaces(&mut output);
            output.push_str("\n\n");
            index += 2;
            continue;
        }

        if words[index].eq_ignore_ascii_case("open")
            && words
                .get(index + 1)
                .map(|word| matches!(normalized_word(word).as_str(), "parenthesis" | "paren"))
                .unwrap_or(false)
        {
            trim_trailing_spaces(&mut output);
            output.push('(');
            index += 2;
            continue;
        }

        if words[index].eq_ignore_ascii_case("close")
            && words
                .get(index + 1)
                .map(|word| matches!(normalized_word(word).as_str(), "parenthesis" | "paren"))
                .unwrap_or(false)
        {
            trim_trailing_spaces(&mut output);
            output.push(')');
            output.push(' ');
            index += 2;
            continue;
        }

        push_word_token(&mut output, words[index]);
        index += 1;
    }

    output
}

fn replace_spoken_command(text: &str, phrase: &str, replacement: &str) -> String {
    let words = split_words(text);
    let phrase_words = phrase.split_whitespace().collect::<Vec<_>>();
    if !words
        .iter()
        .enumerate()
        .any(|(index, _)| phrase_matches(&words, index, &phrase_words))
    {
        return text.to_string();
    }

    let mut output = String::with_capacity(text.len());
    let mut index = 0;

    while index < words.len() {
        if phrase_matches(&words, index, &phrase_words) {
            trim_trailing_spaces(&mut output);
            output.push_str(replacement);
            output.push(' ');
            index += phrase_words.len();
        } else {
            push_word_token(&mut output, words[index]);
            index += 1;
        }
    }

    output.trim_end().to_string()
}

fn phrase_matches(words: &[&str], start: usize, phrase_words: &[&str]) -> bool {
    if start + phrase_words.len() > words.len() {
        return false;
    }

    phrase_words
        .iter()
        .enumerate()
        .all(|(offset, expected)| normalized_word(words[start + offset]) == *expected)
}

fn push_word_token(output: &mut String, word: &str) {
    if !output.is_empty()
        && !output.ends_with(' ')
        && !output.ends_with('\n')
        && !output.ends_with('(')
    {
        output.push(' ');
    }
    output.push_str(word);
    output.push(' ');
}

fn apply_numbered_list_formatting(text: &str) -> String {
    if text.contains('\n') {
        return text.to_string();
    }

    let words = split_words(text);
    let Some(first_marker) = words
        .iter()
        .position(|word| sequence_number(normalized_word(word).as_str()) == Some(1))
    else {
        return text.to_string();
    };
    if first_marker == 0 {
        return text.to_string();
    }

    let mut items = Vec::new();
    let mut marker_index = first_marker;
    let mut expected = 1;

    while marker_index < words.len() {
        let Some(marker_number) = sequence_number(normalized_word(words[marker_index]).as_str())
        else {
            break;
        };
        if marker_number != expected {
            break;
        }

        let item_start = marker_index + 1;
        let next_marker = words[item_start..]
            .iter()
            .position(|word| sequence_number(normalized_word(word).as_str()) == Some(expected + 1));
        let item_end = next_marker
            .map(|offset| item_start + offset)
            .unwrap_or(words.len());
        let item = words[item_start..item_end].join(" ");
        if item.trim().is_empty() {
            break;
        }
        items.push(item);

        let Some(next_marker) = next_marker else {
            break;
        };
        marker_index = item_start + next_marker;
        expected += 1;
    }

    if items.len() < 2 {
        return text.to_string();
    }

    let prefix = words[..first_marker].join(" ");
    let mut output = if prefix.trim().is_empty() {
        String::new()
    } else {
        format!("{}:", prefix.trim_end_matches(':'))
    };

    for (index, item) in items.iter().enumerate() {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&(index + 1).to_string());
        output.push_str(". ");
        output.push_str(item);
    }

    output
}

fn sequence_number(word: &str) -> Option<usize> {
    match word {
        "one" | "first" => Some(1),
        "two" | "second" => Some(2),
        "three" | "third" => Some(3),
        "four" | "fourth" => Some(4),
        "five" | "fifth" => Some(5),
        "six" | "sixth" => Some(6),
        "seven" | "seventh" => Some(7),
        "eight" | "eighth" => Some(8),
        "nine" | "ninth" => Some(9),
        "ten" | "tenth" => Some(10),
        _ => None,
    }
}

fn remove_fillers(text: &str) -> String {
    let mut kept = Vec::new();
    for word in text.split_whitespace() {
        let normalized = word
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')
            .to_ascii_lowercase();
        if matches!(
            normalized.as_str(),
            "um" | "uh" | "umm" | "uhh" | "erm" | "ah"
        ) {
            continue;
        }
        kept.push(word);
    }
    kept.join(" ")
}

fn remove_repeated_words(text: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut previous = String::new();

    for word in text.split_whitespace() {
        let comparable = word
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')
            .to_ascii_lowercase();
        if !comparable.is_empty() && comparable == previous {
            continue;
        }
        previous = comparable;
        kept.push(word);
    }

    kept.join(" ")
}

fn split_words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

fn normalized_word(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')
        .to_ascii_lowercase()
}

fn capitalize_sentences(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut capitalize_next = true;

    for ch in text.chars() {
        if capitalize_next && ch.is_alphabetic() {
            for upper in ch.to_uppercase() {
                output.push(upper);
            }
            capitalize_next = false;
            continue;
        }

        output.push(ch);

        if matches!(ch, '.' | '!' | '?' | '\n') {
            capitalize_next = true;
        } else if !ch.is_whitespace() {
            capitalize_next = false;
        }
    }

    output
}

fn normalize_smart_spacing(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut previous_was_space = false;
    let mut previous_was_newline = false;

    for ch in text.chars() {
        if ch == '\n' {
            trim_trailing_spaces(&mut output);
            output.push('\n');
            previous_was_space = false;
            previous_was_newline = true;
            continue;
        }

        if ch.is_whitespace() {
            if !previous_was_space && !previous_was_newline {
                output.push(' ');
            }
            previous_was_space = true;
            continue;
        }

        output.push(ch);
        previous_was_space = false;
        previous_was_newline = false;
    }

    output.trim().to_string()
}

fn normalize_whitespace(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut previous_was_space = false;

    for ch in text.chars() {
        if ch.is_whitespace() {
            if !previous_was_space {
                output.push(' ');
                previous_was_space = true;
            }
        } else {
            output.push(ch);
            previous_was_space = false;
        }
    }

    output.trim().to_string()
}

fn trim_trailing_spaces(output: &mut String) {
    while output.ends_with(' ') {
        output.pop();
    }
}

const SPOKEN_PUNCTUATION: &[(&str, &str)] = &[
    ("question mark", "?"),
    ("exclamation point", "!"),
    ("exclamation mark", "!"),
    ("period", "."),
    ("full stop", "."),
    ("comma", ","),
    ("colon", ":"),
    ("semicolon", ";"),
    ("em dash", "--"),
    ("em-dash", "--"),
    ("dash", "-"),
    ("quotation mark", "\""),
    ("apostrophe", "'"),
    ("single quote", "'"),
    ("asterisk", "*"),
    ("star", "*"),
    ("ampersand", "&"),
    ("percent sign", "%"),
    ("per cent", "%"),
    ("percentage symbol", "%"),
    ("ellipsis", "..."),
    ("slash", "/"),
    ("forward slash", "/"),
    ("backslash", "\\"),
    ("underscore", "_"),
    ("hashtag", "#"),
    ("hash", "#"),
    ("tilde", "~"),
    ("at symbol", "@"),
    ("at sign", "@"),
    ("plus sign", "+"),
    ("plus", "+"),
    ("minus sign", "-"),
    ("minus", "-"),
    ("equals sign", "="),
    ("equals", "="),
    ("trademark", "TM"),
    ("registered trademark", "registered trademark"),
    ("copyright symbol", "copyright"),
    ("copyright", "copyright"),
    ("degree symbol", "degrees"),
    ("degree sign", "degrees"),
];

fn strip_surrounding_punctuation(text: &str) -> &str {
    text.trim()
        .trim_matches(|ch: char| !ch.is_alphanumeric())
        .trim()
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }

    let lower_haystack = haystack.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut result = String::with_capacity(haystack.len());
    let mut search_start = 0;

    while let Some(relative_match) = lower_haystack[search_start..].find(&lower_needle) {
        let match_start = search_start + relative_match;
        let match_end = match_start + lower_needle.len();

        if !is_char_boundary(haystack, match_start) || !is_char_boundary(haystack, match_end) {
            result.push_str(&haystack[search_start..match_end]);
            search_start = match_end;
            continue;
        }

        if !is_term_boundary(haystack, match_start, match_end) {
            result.push_str(&haystack[search_start..match_end]);
            search_start = match_end;
            continue;
        }

        result.push_str(&haystack[search_start..match_start]);
        result.push_str(replacement);
        search_start = match_end;
    }

    result.push_str(&haystack[search_start..]);
    result
}

fn is_char_boundary(text: &str, index: usize) -> bool {
    index == text.len() || text.is_char_boundary(index)
}

fn is_term_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !is_word_char(before) && !is_word_char(after)
}

fn is_word_char(ch: Option<char>) -> bool {
    ch.map(|c| c.is_alphanumeric() || c == '_' || c == '-')
        .unwrap_or(false)
}

async fn polish_with_groq(
    text: &str,
    config: &Config,
    http: &reqwest::Client,
) -> Result<String, String> {
    let api_key = config
        .groq_api_key
        .as_deref()
        .ok_or("Groq API key not configured")?;
    if text.trim().is_empty() {
        return Ok(String::new());
    }

    let terms = config
        .prioritized_dictionary_terms()
        .into_iter()
        .map(|term| term.trim().to_string())
        .filter(|term| !term.is_empty())
        .take(200)
        .collect::<Vec<_>>()
        .join(", ");

    let system = polish_system_prompt(config, &terms);

    let request = ChatRequest {
        model: POLISH_MODEL,
        temperature: 0.1,
        messages: vec![
            ChatMessage {
                role: "system",
                content: system,
            },
            ChatMessage {
                role: "user",
                content: text.to_string(),
            },
        ],
    };

    let response = http
        .post(GROQ_CHAT_URL)
        .header("Authorization", format!("Bearer {}", api_key))
        .json(&request)
        .send()
        .await
        .map_err(|e| format!("Groq cleanup request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Groq cleanup error {}: {}", status, body));
    }

    let body: ChatResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to read Groq cleanup response: {}", e))?;
    let content = body
        .choices
        .first()
        .map(|choice| choice.message.content.trim().to_string())
        .filter(|content| !content.is_empty())
        .ok_or("Groq cleanup returned empty text")?;

    Ok(content)
}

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

fn polish_system_prompt(config: &Config, terms: &str) -> String {
    let style = config.flow_styles.style_for(config.style_category);
    format!(
        "Clean up dictated text for pasting. Remove filler words, fix grammar and punctuation, and make it concise while preserving the user's meaning. {} Preserve names, brands, acronyms, and specialized terms exactly. Important terms: {}. Return only the final text.",
        flow_style_instruction(config.style_category, style),
        terms
    )
}

fn flow_style_instruction(category: StyleCategory, style: FlowStyle) -> &'static str {
    match (category, style) {
        (_, FlowStyle::Formal) => {
            "Use a polished, professional tone with complete sentences and restrained punctuation."
        }
        (_, FlowStyle::Casual) => {
            "Use a natural, conversational tone without becoming sloppy or overly enthusiastic."
        }
        (StyleCategory::Personal, FlowStyle::VeryCasual) => {
            "Use a very casual personal-message tone, with relaxed phrasing while preserving meaning."
        }
        (_, FlowStyle::VeryCasual) => {
            "Use a polished, professional tone with complete sentences and restrained punctuation."
        }
        (StyleCategory::Personal, FlowStyle::Excited) => {
            "Use a polished, professional tone with complete sentences and restrained punctuation."
        }
        (_, FlowStyle::Excited) => {
            "Use an upbeat, energetic tone with clear enthusiasm while preserving meaning."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_cleanup_removes_fillers_and_repeated_words() {
        assert_eq!(
            light_cleanup("um hello hello there. uh how are are you?"),
            "Hello there. How are you?"
        );
    }

    #[test]
    fn smart_formatting_inserts_spoken_punctuation() {
        assert_eq!(
            light_cleanup("i can't wait to see you exclamation point let's meet at seven period"),
            "I can't wait to see you! Let's meet at seven."
        );
    }

    #[test]
    fn smart_formatting_inserts_line_breaks_and_paragraphs() {
        assert_eq!(
            light_cleanup("first line new line second line new paragraph third line"),
            "First line\nSecond line\n\nThird line"
        );
    }

    #[test]
    fn smart_formatting_creates_numbered_lists_from_sequence_words() {
        assert_eq!(
            light_cleanup(
                "my top goals this week are one finish the report two send the presentation"
            ),
            "My top goals this week are:\n1. Finish the report\n2. Send the presentation"
        );
    }

    #[test]
    fn backtrack_uses_actually_and_scratch_that_to_replace_false_starts() {
        assert_eq!(
            light_cleanup("let's do coffee at 2 actually 3"),
            "Let's do coffee at 3"
        );
        assert_eq!(
            light_cleanup("schedule the meeting for friday scratch that next monday"),
            "Schedule the meeting for next monday"
        );
    }

    #[tokio::test]
    async fn raw_cleanup_level_leaves_smart_formatting_phrases_literal() {
        let config = Config {
            cleanup_level: CleanupLevel::None,
            press_enter_enabled: false,
            ..Config::default()
        };
        let http = reqwest::Client::new();

        let processed = process_text("hello new line world period", &config, &http)
            .await
            .unwrap();

        assert_eq!(
            processed,
            ProcessedText {
                text: "hello new line world period".to_string(),
                press_enter: false,
                correction_terms: Vec::new(),
            }
        );
    }

    #[tokio::test]
    async fn french_typographic_spacing_applies_to_selected_french() {
        let config = Config {
            transcription_languages: crate::config::TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["fr".to_string()],
            },
            cleanup_level: CleanupLevel::None,
            press_enter_enabled: false,
            ..Config::default()
        };
        let http = reqwest::Client::new();

        let processed = process_text(
            "Quoi? C'est vrai! Regarde: «bonjour» à 12:30 https://example.com/a:b",
            &config,
            &http,
        )
        .await
        .unwrap();

        assert_eq!(
            processed.text,
            "Quoi\u{202f}? C'est vrai\u{202f}! Regarde\u{202f}: «\u{202f}bonjour\u{202f}» à 12:30 https://example.com/a:b"
        );
    }

    #[tokio::test]
    async fn french_typographic_spacing_is_not_applied_without_french() {
        let config = Config {
            transcription_languages: crate::config::TranscriptionLanguageConfig {
                auto_detect: false,
                selected_languages: vec!["en-US".to_string()],
            },
            cleanup_level: CleanupLevel::None,
            press_enter_enabled: false,
            ..Config::default()
        };
        let http = reqwest::Client::new();

        let processed = process_text("Quoi? C'est vrai!", &config, &http)
            .await
            .unwrap();

        assert_eq!(processed.text, "Quoi? C'est vrai!");
    }

    #[test]
    fn dictionary_applies_case_and_replacements() {
        let replacements = vec![ReplacementRule {
            from: "sirius x m".to_string(),
            to: "SiriusXM".to_string(),
        }];
        let dictionary = vec!["Studio Resonate".to_string()];
        let result = apply_dictionary(
            "studio resonate works with sirius x m.",
            &dictionary,
            &replacements,
        );
        assert_eq!(result.text, "Studio Resonate works with SiriusXM.");
        assert!(result.replacement_changed_text);
        assert_eq!(result.correction_terms, vec!["SiriusXM"]);
    }

    #[test]
    fn whisper_prompt_prioritizes_starred_manual_and_auto_terms() {
        let config = Config {
            starred_dictionary: vec!["OpenAI".to_string()],
            personal_dictionary: vec!["Studio Resonate".to_string()],
            auto_dictionary: crate::config::AutoDictionaryConfig {
                enabled: true,
                terms: vec!["FigJam".to_string()],
            },
            ..Config::default()
        };

        let prompt = whisper_prompt(&config).unwrap();

        assert!(prompt.contains("OpenAI, Studio Resonate"));
        assert!(prompt.contains("FigJam"));
    }

    #[test]
    fn snippets_expand_trigger_phrase_inside_sentence() {
        let snippets = vec![Snippet {
            trigger: "my address".to_string(),
            expansion: "123 Main Street, San Francisco, CA 94102".to_string(),
        }];

        assert_eq!(
            apply_snippets("send the package to my address tomorrow.", &snippets),
            "send the package to 123 Main Street, San Francisco, CA 94102 tomorrow."
        );
    }

    #[test]
    fn snippets_match_trigger_only_even_with_trailing_punctuation() {
        let snippets = vec![Snippet {
            trigger: "meeting link".to_string(),
            expansion: "Join the meeting: https://zoom.us/j/example".to_string(),
        }];

        assert_eq!(
            apply_snippets("meeting link.", &snippets),
            "Join the meeting: https://zoom.us/j/example"
        );
    }

    #[test]
    fn snippets_preserve_saved_expansion_casing_at_start() {
        let snippets = vec![Snippet {
            trigger: "github link".to_string(),
            expansion: "https://github.com/nickfletcher".to_string(),
        }];

        assert_eq!(
            apply_snippets("github link", &snippets),
            "https://github.com/nickfletcher"
        );
    }

    #[test]
    fn file_tagging_tags_full_filename_with_dot_separator() {
        let config = FileTaggingConfig {
            enabled: true,
            files: vec!["index.ts".to_string()],
        };

        assert_eq!(
            apply_file_tagging("Can you fix index dot ts please", &config),
            "Can you fix @index.ts please"
        );
    }

    #[test]
    fn file_tagging_uses_trigger_word_without_extension() {
        let config = FileTaggingConfig {
            enabled: true,
            files: vec!["my_python_script.py".to_string()],
        };

        assert_eq!(
            apply_file_tagging("Can you explain this code, tag my python script.", &config),
            "Can you explain this code, @my_python_script.py."
        );
    }

    #[test]
    fn file_tagging_matches_camel_case_names_as_spoken_words() {
        let config = FileTaggingConfig {
            enabled: true,
            files: vec!["cursorFormatting.ts".to_string()],
        };

        assert_eq!(
            apply_file_tagging("Look at cursor formatting for the styles.", &config),
            "Look @cursorFormatting.ts for the styles."
        );
    }

    #[test]
    fn file_tagging_prefers_longest_matching_filename() {
        let config = FileTaggingConfig {
            enabled: true,
            files: vec!["app.ts".to_string(), "app.config.ts".to_string()],
        };

        assert_eq!(
            apply_file_tagging("Open app config dot ts", &config),
            "Open @app.config.ts"
        );
    }

    #[test]
    fn file_tagging_can_be_disabled() {
        let config = FileTaggingConfig {
            enabled: false,
            files: vec!["index.ts".to_string()],
        };

        assert_eq!(
            apply_file_tagging("Can you fix index dot ts please", &config),
            "Can you fix index dot ts please"
        );
    }

    #[test]
    fn variable_recognition_wraps_symbols_from_natural_speech() {
        let config = VariableRecognitionConfig {
            enabled: true,
            symbols: vec![
                "clearPasteboard".to_string(),
                "user_settings".to_string(),
                "HTTPServerError".to_string(),
            ],
        };

        assert_eq!(
            apply_variable_recognition(
                "Can you update clear pasteboard and check user settings for the HTTP server error?",
                &config,
            ),
            "Can you update `clearPasteboard` and check `user_settings` for the `HTTPServerError`?"
        );
    }

    #[test]
    fn variable_recognition_preserves_existing_backticks_and_file_tags() {
        let config = VariableRecognitionConfig {
            enabled: true,
            symbols: vec!["clearPasteboard".to_string(), "index".to_string()],
        };

        assert_eq!(
            apply_variable_recognition(
                "Keep `clearPasteboard` and @index.ts but mention clear pasteboard again.",
                &config,
            ),
            "Keep `clearPasteboard` and @index.ts but mention `clearPasteboard` again."
        );
    }

    #[test]
    fn variable_recognition_is_disabled_by_toggle() {
        let config = VariableRecognitionConfig {
            enabled: false,
            symbols: vec!["clearPasteboard".to_string()],
        };

        assert_eq!(
            apply_variable_recognition("Update clear pasteboard.", &config),
            "Update clear pasteboard."
        );
    }

    #[tokio::test]
    async fn variable_recognition_is_skipped_when_replacement_rule_changes_text() {
        let config = Config {
            cleanup_level: CleanupLevel::None,
            replacement_rules: vec![ReplacementRule {
                from: "clear paste board".to_string(),
                to: "clearPasteboard".to_string(),
            }],
            variable_recognition: VariableRecognitionConfig {
                enabled: true,
                symbols: vec!["clearPasteboard".to_string()],
            },
            ..Config::default()
        };
        let http = reqwest::Client::new();

        let processed = process_text("Use clear paste board", &config, &http)
            .await
            .unwrap();

        assert_eq!(
            processed,
            ProcessedText {
                text: "Use clearPasteboard".to_string(),
                press_enter: false,
                correction_terms: vec!["clearPasteboard".to_string()],
            }
        );
    }

    #[tokio::test]
    async fn file_tagging_is_skipped_when_replacement_rule_changes_text() {
        let config = Config {
            cleanup_level: CleanupLevel::None,
            replacement_rules: vec![ReplacementRule {
                from: "index dot tee ess".to_string(),
                to: "index dot ts".to_string(),
            }],
            file_tagging: FileTaggingConfig {
                enabled: true,
                files: vec!["index.ts".to_string()],
            },
            ..Config::default()
        };
        let http = reqwest::Client::new();

        let processed = process_text("Check index dot tee ess", &config, &http)
            .await
            .unwrap();

        assert_eq!(
            processed,
            ProcessedText {
                text: "Check index dot ts".to_string(),
                press_enter: false,
                correction_terms: vec!["index dot ts".to_string()],
            }
        );
    }

    #[test]
    fn press_enter_command_strips_suffix_and_requests_enter() {
        assert_eq!(
            apply_press_enter_command("Hello world. Press enter.", true),
            ProcessedText {
                text: "Hello world.".to_string(),
                press_enter: true,
                correction_terms: Vec::new(),
            }
        );
    }

    #[test]
    fn press_enter_command_can_press_enter_without_text() {
        assert_eq!(
            apply_press_enter_command("press enter.", true),
            ProcessedText {
                text: String::new(),
                press_enter: true,
                correction_terms: Vec::new(),
            }
        );
    }

    #[test]
    fn press_enter_command_is_literal_when_disabled() {
        assert_eq!(
            apply_press_enter_command("Hello world. Press enter.", false),
            ProcessedText {
                text: "Hello world. Press enter.".to_string(),
                press_enter: false,
                correction_terms: Vec::new(),
            }
        );
    }

    #[test]
    fn polish_prompt_uses_configured_flow_style_for_selected_category() {
        let config = Config {
            style_category: StyleCategory::Email,
            flow_styles: crate::config::FlowStyles {
                email: FlowStyle::Excited,
                ..crate::config::FlowStyles::default()
            },
            ..Config::default()
        };

        let prompt = polish_system_prompt(&config, "Studio Resonate");

        assert!(prompt.contains("upbeat, energetic tone"));
        assert!(prompt.contains("Studio Resonate"));
    }

    #[test]
    fn polish_prompt_falls_back_when_style_is_unavailable_for_category() {
        let config = Config {
            style_category: StyleCategory::Email,
            flow_styles: crate::config::FlowStyles {
                email: FlowStyle::VeryCasual,
                ..crate::config::FlowStyles::default()
            },
            ..Config::default()
        };

        let prompt = polish_system_prompt(&config, "");

        assert!(prompt.contains("polished, professional tone"));
        assert!(!prompt.contains("very casual personal-message tone"));
    }
}
