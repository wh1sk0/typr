use crate::config::{Config, ReplacementRule};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_IMPORT_ITEMS: usize = 1_000;
const MAX_WORD_CHARS: usize = 60;
const MAX_CORRECTION_CHARS: usize = 4_000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DictionaryImportReport {
    pub imported_words: usize,
    pub imported_replacements: usize,
    pub skipped_duplicates: usize,
    pub skipped_conflicts: usize,
    pub skipped_invalid: usize,
    pub skipped_limit: usize,
}

pub fn import_dictionary_csv(config: &mut Config, csv: &str) -> DictionaryImportReport {
    let mut report = DictionaryImportReport::default();
    let mut imported_items = 0;
    let existing_dictionary_terms = config.dictionary_terms();
    let mut dictionary_terms = normalized_set(existing_dictionary_terms.iter().map(String::as_str));
    let mut replacement_sources = normalized_set(
        config
            .replacement_rules
            .iter()
            .map(|rule| rule.from.as_str()),
    );
    let snippet_triggers = normalized_set(
        config
            .snippets
            .iter()
            .map(|snippet| snippet.trigger.as_str()),
    );

    for row in parse_csv_rows(csv) {
        let Ok(fields) = row else {
            report.skipped_invalid += 1;
            continue;
        };

        let fields = fields
            .into_iter()
            .map(|field| field.trim().to_string())
            .collect::<Vec<_>>();

        if fields.iter().all(|field| field.is_empty()) {
            continue;
        }

        match fields.as_slice() {
            [word] => import_word(
                config,
                word,
                &snippet_triggers,
                &mut dictionary_terms,
                &mut imported_items,
                &mut report,
            ),
            [from, to] => import_replacement(
                config,
                from,
                to,
                &snippet_triggers,
                &mut dictionary_terms,
                &mut replacement_sources,
                &mut imported_items,
                &mut report,
            ),
            _ => report.skipped_invalid += 1,
        }
    }

    report
}

fn import_word(
    config: &mut Config,
    word: &str,
    snippet_triggers: &HashSet<String>,
    dictionary_terms: &mut HashSet<String>,
    imported_items: &mut usize,
    report: &mut DictionaryImportReport,
) {
    if !valid_word(word) {
        report.skipped_invalid += 1;
        return;
    }

    let normalized = normalize_key(word);
    if snippet_triggers.contains(&normalized) {
        report.skipped_conflicts += 1;
        return;
    }

    if dictionary_terms.contains(&normalized) {
        report.skipped_duplicates += 1;
        return;
    }

    if *imported_items >= MAX_IMPORT_ITEMS {
        report.skipped_limit += 1;
        return;
    }

    dictionary_terms.insert(normalized);
    config.personal_dictionary.push(word.to_string());
    report.imported_words += 1;
    *imported_items += 1;
}

#[allow(clippy::too_many_arguments)]
fn import_replacement(
    config: &mut Config,
    from: &str,
    to: &str,
    snippet_triggers: &HashSet<String>,
    dictionary_terms: &mut HashSet<String>,
    replacement_sources: &mut HashSet<String>,
    imported_items: &mut usize,
    report: &mut DictionaryImportReport,
) {
    if !valid_word(from) || !valid_correction(to) {
        report.skipped_invalid += 1;
        return;
    }

    let normalized_from = normalize_key(from);
    let normalized_to = normalize_key(to);
    if snippet_triggers.contains(&normalized_from) || snippet_triggers.contains(&normalized_to) {
        report.skipped_conflicts += 1;
        return;
    }

    if replacement_sources.contains(&normalized_from) {
        report.skipped_duplicates += 1;
        return;
    }

    if *imported_items >= MAX_IMPORT_ITEMS {
        report.skipped_limit += 1;
        return;
    }

    replacement_sources.insert(normalized_from);
    config.replacement_rules.push(ReplacementRule {
        from: from.to_string(),
        to: to.to_string(),
    });
    report.imported_replacements += 1;
    *imported_items += 1;

    if valid_word(to) && !dictionary_terms.contains(&normalized_to) {
        dictionary_terms.insert(normalized_to);
        config.personal_dictionary.push(to.to_string());
    }
}

fn parse_csv_rows(csv: &str) -> Vec<Result<Vec<String>, ()>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = csv.chars().peekable();
    let mut in_quotes = false;
    let mut field_started = false;
    let mut record_started = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            match ch {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => in_quotes = false,
                _ => field.push(ch),
            }
            record_started = true;
            continue;
        }

        match ch {
            '"' if !field_started => {
                in_quotes = true;
                field_started = true;
                record_started = true;
            }
            ',' => {
                row.push(field.trim().to_string());
                field.clear();
                field_started = false;
                record_started = true;
            }
            '\n' => {
                finish_csv_row(&mut rows, &mut row, &mut field, record_started);
                field_started = false;
                record_started = false;
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                finish_csv_row(&mut rows, &mut row, &mut field, record_started);
                field_started = false;
                record_started = false;
            }
            _ => {
                field.push(ch);
                field_started = true;
                record_started = true;
            }
        }
    }

    if in_quotes {
        rows.push(Err(()));
    } else {
        finish_csv_row(&mut rows, &mut row, &mut field, record_started);
    }

    rows
}

fn finish_csv_row(
    rows: &mut Vec<Result<Vec<String>, ()>>,
    row: &mut Vec<String>,
    field: &mut String,
    record_started: bool,
) {
    if record_started || !row.is_empty() || !field.is_empty() {
        row.push(field.trim().to_string());
        rows.push(Ok(std::mem::take(row)));
        field.clear();
    }
}

fn valid_word(word: &str) -> bool {
    !word.trim().is_empty() && word.chars().count() <= MAX_WORD_CHARS
}

fn valid_correction(correction: &str) -> bool {
    !correction.trim().is_empty() && correction.chars().count() <= MAX_CORRECTION_CHARS
}

fn normalized_set<'a>(items: impl Iterator<Item = &'a str>) -> HashSet<String> {
    items
        .map(normalize_key)
        .filter(|item| !item.is_empty())
        .collect()
}

fn normalize_key(value: &str) -> String {
    value.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Snippet};

    #[test]
    fn imports_vocabulary_words_and_replacement_rules_from_csv() {
        let mut config = Config::default();
        config.personal_dictionary.clear();

        let report = import_dictionary_csv(
            &mut config,
            r#"Manvi
"Whisper Flow","Wispr Flow"
"hello, world"
"#,
        );

        assert_eq!(report.imported_words, 2);
        assert_eq!(report.imported_replacements, 1);
        assert_eq!(
            config.personal_dictionary,
            vec![
                "Manvi".to_string(),
                "Wispr Flow".to_string(),
                "hello, world".to_string(),
            ]
        );
        assert_eq!(
            config.replacement_rules,
            vec![ReplacementRule {
                from: "Whisper Flow".to_string(),
                to: "Wispr Flow".to_string(),
            }]
        );
    }

    #[test]
    fn skips_duplicates_case_insensitively_against_existing_entries_and_file_rows() {
        let mut config = Config {
            personal_dictionary: vec!["Wispr Flow".to_string()],
            replacement_rules: vec![ReplacementRule {
                from: "Monvi".to_string(),
                to: "Manvi".to_string(),
            }],
            ..Config::default()
        };

        let report = import_dictionary_csv(
            &mut config,
            r#"wispr flow
"Monvi","Manvi"
Nick
nick
"#,
        );

        assert_eq!(report.imported_words, 1);
        assert_eq!(report.imported_replacements, 0);
        assert_eq!(report.skipped_duplicates, 3);
        assert!(config.personal_dictionary.contains(&"Nick".to_string()));
    }

    #[test]
    fn skips_entries_that_conflict_with_snippet_triggers() {
        let mut config = Config {
            personal_dictionary: Vec::new(),
            snippets: vec![Snippet {
                trigger: "by the way".to_string(),
                expansion: "btw".to_string(),
            }],
            ..Config::default()
        };

        let report = import_dictionary_csv(
            &mut config,
            r#"by the way
"btw","by the way"
FigJam
"#,
        );

        assert_eq!(report.imported_words, 1);
        assert_eq!(report.imported_replacements, 0);
        assert_eq!(report.skipped_conflicts, 2);
        assert_eq!(config.personal_dictionary, vec!["FigJam".to_string()]);
    }

    #[test]
    fn skips_malformed_and_overlong_rows() {
        let mut config = Config {
            personal_dictionary: Vec::new(),
            ..Config::default()
        };
        let long_word = "a".repeat(61);
        let long_correction = "b".repeat(4_001);
        let csv = format!(
            "Valid\n{}\n\"wrong\",\"{}\"\none,two,three\n\"unterminated\n",
            long_word, long_correction
        );

        let report = import_dictionary_csv(&mut config, &csv);

        assert_eq!(report.imported_words, 1);
        assert_eq!(report.imported_replacements, 0);
        assert_eq!(report.skipped_invalid, 4);
        assert_eq!(config.personal_dictionary, vec!["Valid".to_string()]);
    }

    #[test]
    fn caps_each_import_at_one_thousand_items() {
        let mut config = Config {
            personal_dictionary: Vec::new(),
            ..Config::default()
        };
        let csv = (0..1_005)
            .map(|index| format!("Term {}", index))
            .collect::<Vec<_>>()
            .join("\n");

        let report = import_dictionary_csv(&mut config, &csv);

        assert_eq!(report.imported_words, 1_000);
        assert_eq!(report.skipped_limit, 5);
        assert_eq!(config.personal_dictionary.len(), 1_000);
    }
}
