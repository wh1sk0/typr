use crate::config::{self, Config};
use std::collections::HashSet;
use std::sync::Mutex;

const AUTO_DICTIONARY_LIMIT: usize = 500;
const MAX_AUTO_TERM_CHARS: usize = 60;

pub fn learn_and_save(
    config: &Mutex<Config>,
    _text: &str,
    correction_terms: &[String],
) -> Result<Vec<String>, String> {
    let learned = {
        let mut config = config.lock().map_err(|e| e.to_string())?;
        learn_from_corrections(&mut config, correction_terms)
    };

    if !learned.is_empty() {
        let config = config.lock().map_err(|e| e.to_string())?;
        config::save_config(&config)?;
    }

    Ok(learned)
}

pub fn learn_from_corrections(config: &mut Config, correction_terms: &[String]) -> Vec<String> {
    if !config.auto_dictionary.enabled {
        return Vec::new();
    }

    let mut known = normalized_set(
        config
            .personal_dictionary
            .iter()
            .chain(config.auto_dictionary.terms.iter())
            .chain(config.starred_dictionary.iter())
            .map(String::as_str),
    );
    let snippet_triggers = normalized_set(
        config
            .snippets
            .iter()
            .map(|snippet| snippet.trigger.as_str()),
    );
    let mut learned = Vec::new();

    for term in correction_terms {
        let candidate = normalize_auto_term(term);
        if candidate.is_empty()
            || !is_auto_learn_candidate(&candidate)
            || snippet_triggers.contains(&candidate.to_lowercase())
            || known.contains(&candidate.to_lowercase())
        {
            continue;
        }

        known.insert(candidate.to_lowercase());
        config.auto_dictionary.terms.push(candidate.clone());
        learned.push(candidate);

        if config.auto_dictionary.terms.len() >= AUTO_DICTIONARY_LIMIT {
            break;
        }
    }

    learned
}

fn normalize_auto_term(term: &str) -> String {
    term.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_auto_learn_candidate(term: &str) -> bool {
    let char_count = term.chars().count();
    if char_count == 0 || char_count > MAX_AUTO_TERM_CHARS {
        return false;
    }

    if !term
        .chars()
        .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '&' | '.' | '-' | '\'' | '_'))
    {
        return false;
    }

    let words = term
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphabetic))
        .collect::<Vec<_>>();
    if words.is_empty() || words.len() > 4 {
        return false;
    }

    if words
        .iter()
        .all(|word| common_dictionary_word(&word.to_lowercase()))
    {
        return false;
    }

    words.iter().any(|word| {
        is_acronym(word)
            || has_internal_capital(word)
            || (words.len() > 1 && starts_uppercase(word))
            || (words.len() == 1
                && starts_uppercase(word)
                && !common_dictionary_word(&word.to_lowercase()))
    })
}

fn is_acronym(word: &str) -> bool {
    let letters = word
        .chars()
        .filter(|ch| ch.is_alphabetic())
        .collect::<Vec<_>>();
    letters.len() >= 2 && letters.len() <= 10 && letters.iter().all(|ch| ch.is_uppercase())
}

fn has_internal_capital(word: &str) -> bool {
    let mut chars = word.chars();
    let _ = chars.next();
    chars.any(|ch| ch.is_uppercase())
}

fn starts_uppercase(word: &str) -> bool {
    word.chars()
        .find(|ch| ch.is_alphabetic())
        .is_some_and(|ch| ch.is_uppercase())
}

fn common_dictionary_word(word: &str) -> bool {
    matches!(
        word,
        "a" | "an"
            | "and"
            | "are"
            | "as"
            | "at"
            | "be"
            | "but"
            | "by"
            | "call"
            | "calls"
            | "can"
            | "client"
            | "clients"
            | "copy"
            | "draft"
            | "email"
            | "feature"
            | "for"
            | "from"
            | "hello"
            | "hi"
            | "in"
            | "is"
            | "it"
            | "meeting"
            | "message"
            | "no"
            | "note"
            | "notes"
            | "of"
            | "ok"
            | "okay"
            | "on"
            | "please"
            | "project"
            | "roadmap"
            | "sprint"
            | "that"
            | "the"
            | "this"
            | "to"
            | "thanks"
            | "thank"
            | "we"
            | "with"
            | "work"
            | "yes"
            | "you"
            | "your"
    )
}

fn normalized_set<'a>(items: impl Iterator<Item = &'a str>) -> HashSet<String> {
    items
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AutoDictionaryConfig, Config, Snippet};

    #[test]
    fn learns_proper_nouns_from_correction_terms() {
        let mut config = Config {
            personal_dictionary: vec!["Studio Resonate".to_string()],
            auto_dictionary: AutoDictionaryConfig {
                enabled: true,
                terms: Vec::new(),
            },
            ..Config::default()
        };

        let learned = learn_from_corrections(
            &mut config,
            &[
                "OpenAI".to_string(),
                "FigJam".to_string(),
                "Studio Resonate".to_string(),
                "roadmap".to_string(),
            ],
        );

        assert_eq!(learned, vec!["OpenAI", "FigJam"]);
        assert_eq!(config.auto_dictionary.terms, vec!["OpenAI", "FigJam"]);
    }

    #[test]
    fn skips_disabled_duplicate_common_snippet_and_overlong_terms() {
        let mut config = Config {
            personal_dictionary: vec!["OpenAI".to_string()],
            auto_dictionary: AutoDictionaryConfig {
                enabled: true,
                terms: vec!["FigJam".to_string()],
            },
            snippets: vec![Snippet {
                trigger: "my signature".to_string(),
                expansion: "Best".to_string(),
            }],
            ..Config::default()
        };
        let overlong = "A".repeat(MAX_AUTO_TERM_CHARS + 1);

        let learned = learn_from_corrections(
            &mut config,
            &[
                "openai".to_string(),
                "FigJam".to_string(),
                "meeting".to_string(),
                "my signature".to_string(),
                overlong,
                "SiriusXM".to_string(),
            ],
        );

        assert_eq!(learned, vec!["SiriusXM"]);
    }

    #[test]
    fn disabled_auto_dictionary_does_not_learn() {
        let mut config = Config {
            auto_dictionary: AutoDictionaryConfig {
                enabled: false,
                terms: Vec::new(),
            },
            ..Config::default()
        };

        let learned = learn_from_corrections(&mut config, &["OpenAI".to_string()]);

        assert!(learned.is_empty());
        assert!(config.auto_dictionary.terms.is_empty());
    }
}
