use crate::config::{Config, ScratchpadConfig};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn sync_scratchpad_index_for_config(config: &Config) -> Result<Option<PathBuf>, String> {
    let dir = scratchpad_index_dir();
    let written = sync_scratchpad_index_to_dir_for_config(config, &dir)?;
    if written.is_empty() {
        Ok(None)
    } else {
        Ok(Some(dir))
    }
}

fn scratchpad_index_dir() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::data_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Typr Scratchpad")
}

fn clear_scratchpad_index(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }

    fs::remove_dir_all(dir).map_err(|error| {
        format!(
            "Failed to remove Scratchpad Spotlight export {}: {}",
            dir.display(),
            error
        )
    })
}

pub fn sync_scratchpad_index_to_dir(
    scratchpad: &ScratchpadConfig,
    dir: &Path,
) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(dir).map_err(|error| {
        format!(
            "Failed to create Scratchpad Spotlight export {}: {}",
            dir.display(),
            error
        )
    })?;

    let entries = index_entries(scratchpad);
    let expected_names = entries
        .iter()
        .map(|entry| entry.file_name.clone())
        .collect::<HashSet<_>>();

    for stale in existing_markdown_files(dir)? {
        let Some(file_name) = stale.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !expected_names.contains(file_name) {
            fs::remove_file(&stale).map_err(|error| {
                format!(
                    "Failed to remove stale Scratchpad export {}: {}",
                    stale.display(),
                    error
                )
            })?;
        }
    }

    let mut written = Vec::new();
    for entry in entries {
        let path = dir.join(&entry.file_name);
        fs::write(&path, entry.contents).map_err(|error| {
            format!(
                "Failed to write Scratchpad export {}: {}",
                path.display(),
                error
            )
        })?;
        written.push(path);
    }

    Ok(written)
}

pub fn sync_scratchpad_index_to_dir_for_config(
    config: &Config,
    dir: &Path,
) -> Result<Vec<PathBuf>, String> {
    if config.privacy_mode.enabled || !config.scratchpad.spotlight_indexing {
        clear_scratchpad_index(dir)?;
        return Ok(Vec::new());
    }

    sync_scratchpad_index_to_dir(&config.scratchpad, dir)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScratchpadIndexEntry {
    file_name: String,
    contents: String,
}

fn index_entries(scratchpad: &ScratchpadConfig) -> Vec<ScratchpadIndexEntry> {
    scratchpad
        .notes
        .iter()
        .filter(|note| !note.archived)
        .filter(|note| !note.title.trim().is_empty() || !note.body.trim().is_empty())
        .map(|note| {
            let title = if note.title.trim().is_empty() {
                "Untitled note"
            } else {
                note.title.trim()
            };
            ScratchpadIndexEntry {
                file_name: format!(
                    "{}-{}.md",
                    sanitize_path_component(title),
                    sanitize_path_component(&note.id)
                ),
                contents: format!(
                    "# {}\n\nPinned: {}\nUpdated: {}\n\n{}\n",
                    title,
                    if note.pinned { "yes" } else { "no" },
                    note.updated_at_ms,
                    strip_embedded_data_images(&note.body)
                ),
            }
        })
        .collect()
}

fn existing_markdown_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(|error| {
        format!(
            "Failed to read Scratchpad Spotlight export {}: {}",
            dir.display(),
            error
        )
    })? {
        let entry = entry.map_err(|error| {
            format!(
                "Failed to read Scratchpad Spotlight export entry in {}: {}",
                dir.display(),
                error
            )
        })?;
        let path = entry.path();
        let is_markdown = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.eq_ignore_ascii_case("md"))
            .unwrap_or(false);
        if is_markdown {
            files.push(path);
        }
    }

    Ok(files)
}

fn sanitize_path_component(value: &str) -> String {
    let sanitized = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == ' ' {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim()
        .to_string();

    if sanitized.is_empty() {
        "note".to_string()
    } else {
        sanitized.chars().take(80).collect()
    }
}

fn strip_embedded_data_images(markdown: &str) -> String {
    let mut output = String::new();
    let mut rest = markdown;

    while let Some(start) = rest.find("![") {
        output.push_str(&rest[..start]);
        let candidate = &rest[start..];
        let Some(label_end_rel) = candidate[2..].find("](") else {
            output.push_str("![");
            rest = &candidate[2..];
            continue;
        };
        let label_end = 2 + label_end_rel;
        let target_start = label_end + 2;
        let target = &candidate[target_start..];

        if !target.starts_with("data:image/") {
            output.push_str("![");
            rest = &candidate[2..];
            continue;
        }

        let Some(target_end) = target.find(')') else {
            output.push_str("![");
            rest = &candidate[2..];
            continue;
        };

        let label = candidate[2..label_end].trim();
        output.push('[');
        output.push_str(if label.is_empty() { "image" } else { label });
        output.push(']');
        rest = &target[target_end + 1..];
    }

    output.push_str(rest);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ScratchpadConfig, ScratchpadNote};
    use std::fs;

    #[test]
    fn exported_scratchpad_notes_are_searchable_markdown_and_skip_archived_notes() {
        let dir =
            std::env::temp_dir().join(format!("typr-scratchpad-index-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("test index directory");
        fs::write(dir.join("stale.md"), "old note").expect("stale note");

        let mut scratchpad = ScratchpadConfig::default();
        scratchpad.notes = vec![
            ScratchpadNote {
                id: "note:1".to_string(),
                title: "Weekly Plan".to_string(),
                body: "First line\n![img1](data:image/png;base64,AAA)\nSecond line".to_string(),
                bullet_tags: Vec::new(),
                updated_at_ms: 42,
                archived: false,
                pinned: true,
            },
            ScratchpadNote {
                id: "archived".to_string(),
                title: "Archived Secret".to_string(),
                body: "Do not export".to_string(),
                bullet_tags: Vec::new(),
                updated_at_ms: 43,
                archived: true,
                pinned: false,
            },
        ];

        let written = sync_scratchpad_index_to_dir(&scratchpad, &dir).expect("sync index");

        assert_eq!(written.len(), 1);
        assert_eq!(written[0].file_name().unwrap(), "Weekly Plan-note_1.md");
        let contents = fs::read_to_string(&written[0]).expect("exported note");
        assert!(contents.contains("# Weekly Plan"));
        assert!(contents.contains("Pinned: yes"));
        assert!(contents.contains("First line"));
        assert!(contents.contains("[img1]"));
        assert!(!contents.contains("data:image/png;base64"));
        assert!(!dir.join("stale.md").exists());
        assert!(!dir.join("Archived Secret-archived.md").exists());

        fs::remove_dir_all(&dir).expect("cleanup index directory");
    }

    #[test]
    fn privacy_mode_clears_scratchpad_spotlight_exports() {
        let dir = std::env::temp_dir().join(format!(
            "typr-scratchpad-private-index-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("test index directory");
        fs::write(dir.join("stale.md"), "old note").expect("stale note");

        let config = crate::config::Config {
            privacy_mode: crate::config::PrivacyModeConfig { enabled: true },
            scratchpad: ScratchpadConfig {
                notes: vec![ScratchpadNote {
                    id: "note-1".to_string(),
                    title: "Private Note".to_string(),
                    body: "Do not index".to_string(),
                    bullet_tags: Vec::new(),
                    updated_at_ms: 42,
                    archived: false,
                    pinned: false,
                }],
                ..ScratchpadConfig::default()
            },
            ..crate::config::Config::default()
        };

        let written = sync_scratchpad_index_to_dir_for_config(&config, &dir)
            .expect("privacy-mode sync should clear index");

        assert!(written.is_empty());
        assert!(!dir.exists());
    }
}
