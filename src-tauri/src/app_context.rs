use crate::config::StyleCategory;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppContext {
    pub app_name: String,
    pub window_title: Option<String>,
    pub bundle_id: Option<String>,
}

pub fn detect_style_category(context: &AppContext) -> StyleCategory {
    let identity = normalize(&[
        context.app_name.as_str(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);
    let searchable = normalize(&[
        context.app_name.as_str(),
        context.window_title.as_deref().unwrap_or_default(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);

    if contains_any(&identity, PERSONAL_APP_MARKERS) || contains_any(&searchable, PERSONAL_MARKERS)
    {
        return StyleCategory::Personal;
    }

    if contains_any(&identity, EMAIL_APP_MARKERS) || contains_any(&searchable, EMAIL_MARKERS) {
        return StyleCategory::Email;
    }

    if contains_any(&identity, WORK_APP_MARKERS) || contains_any(&searchable, WORK_MARKERS) {
        return StyleCategory::Work;
    }

    StyleCategory::Other
}

pub fn supports_file_tagging(context: &AppContext) -> bool {
    let identity = normalize(&[
        context.app_name.as_str(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);
    let searchable = normalize(&[
        context.app_name.as_str(),
        context.window_title.as_deref().unwrap_or_default(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);

    contains_any(&identity, VIBE_CODING_APP_MARKERS)
        && !contains_any(&identity, VSCODE_APP_MARKERS)
        && !contains_any(&searchable, TERMINAL_MARKERS)
}

pub fn supports_variable_recognition(context: &AppContext) -> bool {
    let identity = normalize(&[
        context.app_name.as_str(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);
    let searchable = normalize(&[
        context.app_name.as_str(),
        context.window_title.as_deref().unwrap_or_default(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);

    contains_any(&identity, VARIABLE_RECOGNITION_APP_MARKERS)
        && !contains_any(&identity, VSCODE_INSIDERS_MARKERS)
        && !contains_any(&searchable, TERMINAL_MARKERS)
}

pub fn is_developer_context(context: &AppContext) -> bool {
    let identity = normalize(&[
        context.app_name.as_str(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);
    let searchable = normalize(&[
        context.app_name.as_str(),
        context.window_title.as_deref().unwrap_or_default(),
        context.bundle_id.as_deref().unwrap_or_default(),
    ]);

    contains_any(&identity, DEVELOPER_APP_MARKERS) || contains_any(&searchable, TERMINAL_MARKERS)
}

#[cfg(target_os = "macos")]
pub fn current_app_context() -> Option<AppContext> {
    let script = r#"
tell application "System Events"
  set frontProcess to first application process whose frontmost is true
  set frontApp to name of frontProcess
  set frontBundle to ""
  try
    set frontBundle to bundle identifier of frontProcess
  end try
  set winTitle to ""
  try
    set winTitle to name of front window of frontProcess
  end try
  return frontApp & linefeed & frontBundle & linefeed & winTitle
end tell
"#;

    let output = Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    parse_osascript_output(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(target_os = "macos"))]
pub fn current_app_context() -> Option<AppContext> {
    None
}

fn parse_osascript_output(output: &str) -> Option<AppContext> {
    let mut lines = output.lines();
    let app_name = lines.next()?.trim();
    if app_name.is_empty() {
        return None;
    }

    let bundle_id = optional_line(lines.next());
    let window_title = optional_line(lines.next());

    Some(AppContext {
        app_name: app_name.to_string(),
        window_title,
        bundle_id,
    })
}

fn optional_line(line: Option<&str>) -> Option<String> {
    line.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn normalize(parts: &[&str]) -> String {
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

const PERSONAL_APP_MARKERS: &[&str] = &[
    "messages",
    "com.apple.mobilesms",
    "whatsapp",
    "telegram",
    "signal",
    "messenger",
    "discord",
    "com.hnc.discord",
];

const PERSONAL_MARKERS: &[&str] = &[
    "whatsapp",
    "telegram",
    "signal",
    "messenger",
    "discord",
    "web.whatsapp.com",
];

const EMAIL_APP_MARKERS: &[&str] = &[
    "mail",
    "com.apple.mail",
    "microsoft outlook",
    "com.microsoft.outlook",
    "superhuman",
    "proton mail",
    "protonmail",
];

const EMAIL_MARKERS: &[&str] = &[
    "gmail",
    "mail.google.com",
    "outlook",
    "outlook.office.com",
    "proton mail",
    "protonmail",
    "superhuman",
];

const WORK_APP_MARKERS: &[&str] = &[
    "slack",
    "com.tinyspeck.slackmacgap",
    "microsoft teams",
    "com.microsoft.teams",
    "zoom",
    "us.zoom.xos",
    "linkedin",
    "notion",
    "notion.id",
    "jira",
];

const WORK_MARKERS: &[&str] = &[
    "slack",
    "teams",
    "zoom",
    "linkedin",
    "notion",
    "jira",
    "atlassian",
    "google docs",
    "docs.google.com",
];

const VIBE_CODING_APP_MARKERS: &[&str] = &[
    "cursor",
    "com.todesktop.230313mzl4w4u92",
    "windsurf",
    "com.exafunction.windsurf",
    "codeium",
];

const VSCODE_APP_MARKERS: &[&str] = &["visual studio code", "com.microsoft.vscode", "vscode"];

const VARIABLE_RECOGNITION_APP_MARKERS: &[&str] = &[
    "cursor",
    "com.todesktop.230313mzl4w4u92",
    "windsurf",
    "com.exafunction.windsurf",
    "visual studio code",
    "com.microsoft.vscode",
    "vscode",
];

const VSCODE_INSIDERS_MARKERS: &[&str] = &["insiders", "vscodeinsiders"];

const DEVELOPER_APP_MARKERS: &[&str] = &[
    "cursor",
    "com.todesktop.230313mzl4w4u92",
    "windsurf",
    "com.exafunction.windsurf",
    "visual studio code",
    "com.microsoft.vscode",
    "vscode",
    "xcode",
    "com.apple.dt.xcode",
    "intellij",
    "pycharm",
    "webstorm",
    "terminal",
    "com.apple.terminal",
    "iterm",
    "com.googlecode.iterm2",
    "warp",
    "dev.warp.warp-stable",
];

const TERMINAL_MARKERS: &[&str] = &[
    "terminal",
    "integrated terminal",
    "zsh",
    "bash",
    "fish",
    "powershell",
    "cmd.exe",
    "wsl",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn context(app_name: &str, window_title: Option<&str>, bundle_id: Option<&str>) -> AppContext {
        AppContext {
            app_name: app_name.to_string(),
            window_title: window_title.map(str::to_string),
            bundle_id: bundle_id.map(str::to_string),
        }
    }

    #[test]
    fn detects_personal_messaging_apps() {
        assert_eq!(
            detect_style_category(&context("Messages", None, Some("com.apple.MobileSMS"))),
            StyleCategory::Personal
        );
        assert_eq!(
            detect_style_category(&context("WhatsApp", None, Some("net.whatsapp.WhatsApp"))),
            StyleCategory::Personal
        );
    }

    #[test]
    fn detects_email_clients_and_webmail() {
        assert_eq!(
            detect_style_category(&context("Mail", None, Some("com.apple.mail"))),
            StyleCategory::Email
        );
        assert_eq!(
            detect_style_category(&context(
                "Google Chrome",
                Some("Inbox - nick@example.com - Gmail"),
                Some("com.google.Chrome"),
            )),
            StyleCategory::Email
        );
    }

    #[test]
    fn detects_work_messaging_and_workspace_apps() {
        assert_eq!(
            detect_style_category(&context("Slack", None, Some("com.tinyspeck.slackmacgap"))),
            StyleCategory::Work
        );
        assert_eq!(
            detect_style_category(&context("Notion", None, Some("notion.id"))),
            StyleCategory::Work
        );
        assert_eq!(
            detect_style_category(&context(
                "Safari",
                Some("Creative brief - Google Docs"),
                Some("com.apple.Safari"),
            )),
            StyleCategory::Work
        );
    }

    #[test]
    fn personal_precedence_beats_email_and_work() {
        assert_eq!(
            detect_style_category(&context(
                "Discord",
                Some("Gmail - Slack updates"),
                Some("com.hnc.Discord"),
            )),
            StyleCategory::Personal
        );
    }

    #[test]
    fn email_precedence_beats_work_for_web_apps() {
        assert_eq!(
            detect_style_category(&context(
                "Google Chrome",
                Some("Outlook - Jira status"),
                Some("com.google.Chrome"),
            )),
            StyleCategory::Email
        );
    }

    #[test]
    fn unknown_apps_are_other() {
        assert_eq!(
            detect_style_category(&context("Preview", Some("document.pdf"), None)),
            StyleCategory::Other
        );
    }

    #[test]
    fn parses_frontmost_app_context_from_osascript_output() {
        assert_eq!(
            parse_osascript_output("Google Chrome\ncom.google.Chrome\nInbox - Gmail\n"),
            Some(context(
                "Google Chrome",
                Some("Inbox - Gmail"),
                Some("com.google.Chrome"),
            ))
        );
    }

    #[test]
    fn supports_file_tagging_in_cursor_and_windsurf() {
        assert!(supports_file_tagging(&context(
            "Cursor",
            Some("typr - Cursor"),
            Some("com.todesktop.230313mzl4w4u92"),
        )));
        assert!(supports_file_tagging(&context(
            "Windsurf",
            Some("typr - Windsurf"),
            Some("com.exafunction.windsurf"),
        )));
    }

    #[test]
    fn rejects_file_tagging_in_vscode_and_terminals() {
        assert!(!supports_file_tagging(&context(
            "Visual Studio Code",
            Some("typr - Visual Studio Code"),
            Some("com.microsoft.VSCode"),
        )));
        assert!(!supports_file_tagging(&context(
            "Cursor",
            Some("Terminal - zsh - Cursor"),
            Some("com.todesktop.230313mzl4w4u92"),
        )));
    }

    #[test]
    fn supports_variable_recognition_in_supported_ide_editors() {
        assert!(supports_variable_recognition(&context(
            "Cursor",
            Some("postprocess.rs - Cursor"),
            Some("com.todesktop.230313mzl4w4u92"),
        )));
        assert!(supports_variable_recognition(&context(
            "Windsurf",
            Some("main.py - Windsurf"),
            Some("com.exafunction.windsurf"),
        )));
        assert!(supports_variable_recognition(&context(
            "Visual Studio Code",
            Some("config.ts - Visual Studio Code"),
            Some("com.microsoft.VSCode"),
        )));
    }

    #[test]
    fn detects_developer_contexts_for_language_formatting_guards() {
        assert!(is_developer_context(&context(
            "Cursor",
            Some("main.rs"),
            Some("com.todesktop.230313mzl4w4u92")
        )));
        assert!(is_developer_context(&context(
            "Safari",
            Some("Terminal output"),
            Some("com.apple.Safari")
        )));
        assert!(!is_developer_context(&context(
            "Mail",
            Some("Draft"),
            Some("com.apple.mail")
        )));
    }

    #[test]
    fn rejects_variable_recognition_in_terminals_and_vscode_insiders() {
        assert!(!supports_variable_recognition(&context(
            "Cursor",
            Some("Terminal - zsh - Cursor"),
            Some("com.todesktop.230313mzl4w4u92"),
        )));
        assert!(!supports_variable_recognition(&context(
            "Visual Studio Code - Insiders",
            Some("config.ts - Visual Studio Code - Insiders"),
            Some("com.microsoft.VSCodeInsiders"),
        )));
    }
}
