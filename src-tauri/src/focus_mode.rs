use crate::config::FocusBlockedApp;
use std::process::Command;

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct FocusApp {
    pub name: String,
    pub bundle_id: Option<String>,
}

impl FocusApp {
    pub fn identity(&self) -> String {
        focus_app_identity(&self.name, self.bundle_id.as_deref())
    }
}

pub fn focus_toggle_notice(active: bool) -> &'static str {
    if active {
        "Focus Mode on"
    } else {
        "Focus Mode off"
    }
}

pub fn focus_block_notice(target: &str) -> String {
    format!("Blocking {}", target)
}

#[cfg(test)]
pub fn add_blocked_url(urls: &mut Vec<String>, url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(());
    }

    if urls.iter().any(|existing| existing.trim() == trimmed) {
        return Err("URL already in blocked list.".to_string());
    }

    urls.push(trimmed.to_string());
    Ok(())
}

pub fn blocked_url_match<'a>(blocked_urls: &'a [String], url: &str) -> Option<&'a str> {
    let normalized_url = url.trim().to_lowercase();
    if normalized_url.is_empty() {
        return None;
    }

    blocked_urls
        .iter()
        .map(|blocked| blocked.trim())
        .filter(|blocked| !blocked.is_empty())
        .find(|blocked| normalized_url.contains(&blocked.to_lowercase()))
}

pub fn blocked_app_match<'a>(
    blocked_apps: &'a [FocusBlockedApp],
    app: &FocusApp,
    exempt_identities: &[String],
) -> Option<&'a FocusBlockedApp> {
    let app_identity = app.identity();
    if exempt_identities
        .iter()
        .any(|identity| identity.eq_ignore_ascii_case(&app_identity))
    {
        return None;
    }

    blocked_apps.iter().find(|blocked| {
        blocked
            .bundle_id
            .as_deref()
            .zip(app.bundle_id.as_deref())
            .map(|(blocked_bundle, app_bundle)| blocked_bundle.eq_ignore_ascii_case(app_bundle))
            .unwrap_or(false)
            || blocked.name.eq_ignore_ascii_case(&app.name)
    })
}

pub fn focus_app_identity(name: &str, bundle_id: Option<&str>) -> String {
    bundle_id
        .map(str::trim)
        .filter(|bundle| !bundle.is_empty())
        .unwrap_or_else(|| name.trim())
        .to_lowercase()
}

pub fn list_dock_apps() -> Result<Vec<FocusApp>, String> {
    let script = r#"
set rows to {}
tell application "System Events"
  repeat with proc in (application processes whose background only is false)
    set appName to name of proc
    set bundleId to ""
    try
      set bundleId to bundle identifier of proc
    end try
    set end of rows to appName & tab & bundleId
  end repeat
end tell
set AppleScript's text item delimiters to linefeed
return rows as text
"#;
    parse_focus_apps(&run_osascript(script)?)
}

pub fn frontmost_app() -> Result<Option<FocusApp>, String> {
    let script = r#"
tell application "System Events"
  set proc to first application process whose frontmost is true
  set appName to name of proc
  set bundleId to ""
  try
    set bundleId to bundle identifier of proc
  end try
  return appName & tab & bundleId
end tell
"#;
    let apps = parse_focus_apps(&run_osascript(script)?)?;
    Ok(apps.into_iter().next())
}

pub fn running_app_identities() -> Result<Vec<String>, String> {
    Ok(list_dock_apps()?
        .into_iter()
        .map(|app| app.identity())
        .collect())
}

pub fn current_browser_url(app: &FocusApp) -> Result<Option<String>, String> {
    let Some(application_name) = browser_script_application_name(app) else {
        return Ok(None);
    };
    let tab_accessor = if app.name.eq_ignore_ascii_case("Safari")
        || app.bundle_id.as_deref() == Some("com.apple.Safari")
    {
        "URL of current tab of front window"
    } else {
        "URL of active tab of front window"
    };
    let script = format!(
        r#"
tell application "{}"
  if not (exists front window) then return ""
  try
    return {}
  on error
    return ""
  end try
end tell
"#,
        escape_applescript_string(application_name),
        tab_accessor
    );
    let url = run_osascript(&script)?.trim().to_string();
    if url.is_empty() {
        Ok(None)
    } else {
        Ok(Some(url))
    }
}

pub fn blank_browser_tab(app: &FocusApp) -> Result<(), String> {
    let Some(application_name) = browser_script_application_name(app) else {
        return Ok(());
    };
    let tab_accessor = if app.name.eq_ignore_ascii_case("Safari")
        || app.bundle_id.as_deref() == Some("com.apple.Safari")
    {
        "current tab of front window"
    } else {
        "active tab of front window"
    };
    let script = format!(
        r#"
tell application "{}"
  if not (exists front window) then return
  try
    set URL of {} to "about:blank"
  end try
end tell
"#,
        escape_applescript_string(application_name),
        tab_accessor
    );
    run_osascript(&script).map(|_| ())
}

pub fn quit_focus_app(app: &FocusApp) -> Result<(), String> {
    let script = if let Some(bundle_id) = app.bundle_id.as_deref() {
        format!(
            r#"tell application id "{}" to quit"#,
            escape_applescript_string(bundle_id)
        )
    } else {
        format!(
            r#"tell application "{}" to quit"#,
            escape_applescript_string(&app.name)
        )
    };
    run_osascript(&script).map(|_| ())
}

pub fn activate_focus_app(app: &FocusApp) -> Result<(), String> {
    let script = if let Some(bundle_id) = app.bundle_id.as_deref() {
        format!(
            r#"tell application id "{}" to activate"#,
            escape_applescript_string(bundle_id)
        )
    } else {
        format!(
            r#"tell application "{}" to activate"#,
            escape_applescript_string(&app.name)
        )
    };
    run_osascript(&script).map(|_| ())
}

fn parse_focus_apps(output: &str) -> Result<Vec<FocusApp>, String> {
    Ok(output
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, '\t');
            let name = parts.next()?.trim();
            if name.is_empty() {
                return None;
            }
            let bundle_id = parts
                .next()
                .map(str::trim)
                .filter(|bundle| !bundle.is_empty())
                .map(str::to_string);
            Some(FocusApp {
                name: name.to_string(),
                bundle_id,
            })
        })
        .collect())
}

fn browser_script_application_name(app: &FocusApp) -> Option<&'static str> {
    match app.bundle_id.as_deref().unwrap_or_default() {
        "com.apple.Safari" => Some("Safari"),
        "com.google.Chrome" => Some("Google Chrome"),
        "company.thebrowser.Browser" => Some("Arc"),
        "com.brave.Browser" => Some("Brave Browser"),
        "com.microsoft.edgemac" => Some("Microsoft Edge"),
        "com.operasoftware.Opera" => Some("Opera"),
        "com.vivaldi.Vivaldi" => Some("Vivaldi"),
        "app.zen-browser.zen" => Some("Zen"),
        "ru.yandex.desktop.yandex-browser" => Some("Yandex"),
        "com.pushplaylabs.sidekick" => Some("Sidekick"),
        "com.tinyspeck.slackmacgap" => None,
        _ => {
            let name = app.name.as_str();
            if name.eq_ignore_ascii_case("Safari") {
                Some("Safari")
            } else if name.eq_ignore_ascii_case("Google Chrome") {
                Some("Google Chrome")
            } else if name.eq_ignore_ascii_case("Arc") {
                Some("Arc")
            } else if name.eq_ignore_ascii_case("Brave Browser") {
                Some("Brave Browser")
            } else if name.eq_ignore_ascii_case("Microsoft Edge") {
                Some("Microsoft Edge")
            } else if name.eq_ignore_ascii_case("Opera") {
                Some("Opera")
            } else if name.eq_ignore_ascii_case("Vivaldi") {
                Some("Vivaldi")
            } else {
                None
            }
        }
    }
}

fn escape_applescript_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn run_osascript(script: &str) -> Result<String, String> {
    let output = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .output()
        .map_err(|error| format!("Failed to run AppleScript: {}", error))?;

    if output.status.success() {
        String::from_utf8(output.stdout)
            .map(|text| text.trim().to_string())
            .map_err(|error| format!("AppleScript returned invalid text: {}", error))
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FocusBlockedApp;

    #[test]
    fn blocked_urls_match_by_substring_and_exact_duplicates_are_rejected() {
        let urls = vec!["slack.com".to_string()];

        assert!(blocked_url_match(&urls, "https://app.slack.com/client/T123").is_some());
        assert!(blocked_url_match(&urls, "https://docs.google.com/document").is_none());

        let mut editable = urls.clone();
        assert_eq!(
            add_blocked_url(&mut editable, "slack.com").unwrap_err(),
            "URL already in blocked list."
        );
        add_blocked_url(&mut editable, "app.slack.com").unwrap();
        assert_eq!(editable, vec!["slack.com", "app.slack.com"]);
    }

    #[test]
    fn blocked_apps_match_by_name_or_bundle_id_unless_exempt_for_session() {
        let blocked = vec![
            FocusBlockedApp {
                name: "Slack".to_string(),
                bundle_id: Some("com.tinyspeck.slackmacgap".to_string()),
            },
            FocusBlockedApp {
                name: "Discord".to_string(),
                bundle_id: None,
            },
        ];
        let running = FocusApp {
            name: "Slack".to_string(),
            bundle_id: Some("com.tinyspeck.slackmacgap".to_string()),
        };

        assert_eq!(
            blocked_app_match(&blocked, &running, &[]).map(|app| app.name.as_str()),
            Some("Slack")
        );
        assert!(blocked_app_match(
            &blocked,
            &running,
            &["com.tinyspeck.slackmacgap".to_string()]
        )
        .is_none());

        let by_name_only = FocusApp {
            name: "Discord".to_string(),
            bundle_id: Some("com.hnc.Discord".to_string()),
        };
        assert_eq!(
            blocked_app_match(&blocked, &by_name_only, &[]).map(|app| app.name.as_str()),
            Some("Discord")
        );
    }

    #[test]
    fn focus_mode_notice_copy_matches_flow() {
        assert_eq!(focus_toggle_notice(true), "Focus Mode on");
        assert_eq!(focus_toggle_notice(false), "Focus Mode off");
        assert_eq!(focus_block_notice("Slack"), "Blocking Slack");
    }
}
