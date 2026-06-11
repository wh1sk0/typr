mod app_context;
mod audio;
mod auto_dictionary;
mod code_context;
mod command_mode;
mod commands;
mod config;
mod dictionary_import;
mod focus_mode;
mod model_manager;
mod paste;
mod pipeline;
mod postprocess;
mod scratchpad_index;
mod transcribe;
mod transcript_history;
mod transforms;
mod usage_stats;
mod whisper;

use commands::{AppState, TransformDiff};
use std::fs::{self, OpenOptions};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Emitter, LogicalSize, Manager, RunEvent, Size, WebviewUrl, WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tracing::{error, info, warn};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

const HOTKEY_DEBOUNCE: Duration = Duration::from_millis(80);
const LOG_MAX_BYTES: u64 = 5 * 1024 * 1024;
const MAIN_THREAD_RESPONSE_TIMEOUT: Duration = Duration::from_secs(2);
const SCRATCHPAD_DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(450);
const SCRATCHPAD_HOLD_TO_DICTATE: Duration = Duration::from_millis(350);
const SCRATCHPAD_RECOVERY_TITLE: &str = "Recovered Dictation";
const SCRATCHPAD_INSERT_TEXT_EVENT: &str = "typr://scratchpad_insert_text";
const TRANSFORM_DIFF_EVENT: &str = "typr://transform_diff";
const FLOW_BAR_OPEN_MICROPHONE_EVENT: &str = "typr://flowbar_open_microphone_picker";
const MAIN_WINDOW_LABEL: &str = "main";
const SCRATCHPAD_WINDOW_LABEL: &str = "scratchpad";
const FLOW_BAR_WINDOW_LABEL: &str = "flowbar";
const FLOW_NOTICE_WINDOW_LABEL: &str = "flownotice";

#[derive(Clone, serde::Serialize)]
struct ScratchpadOpenEvent {
    scratchpad: Option<crate::config::ScratchpadConfig>,
    apply_open_last_pinned: bool,
}

#[derive(Clone, serde::Serialize)]
struct ScratchpadInsertTextEvent {
    text: String,
}

#[derive(Clone, serde::Serialize)]
struct FlowBarPolishAvailability {
    available: bool,
    word_count: usize,
}

#[derive(Default)]
struct ScratchpadShortcutState {
    runtime: Arc<Mutex<ScratchpadShortcutRuntime>>,
    registered_shortcut: Mutex<Option<String>>,
}

#[derive(Default)]
struct ScratchpadShortcutRuntime {
    pressed: bool,
    press_id: u64,
    hold_recording: bool,
    processing: bool,
    hands_free_recording: bool,
    last_tap_at: Option<Instant>,
}

enum ScratchpadShortcutRelease {
    Tap,
    StartHandsFree,
    StopRecording,
}

#[derive(Default)]
struct HotkeyRuntime {
    pressed: bool,
    processing: bool,
    cancelled: bool,
    last_event: Option<Instant>,
}

impl HotkeyRuntime {
    fn cancel_recording(&mut self) -> bool {
        if !self.pressed {
            return false;
        }

        self.cancelled = true;
        self.pressed = false;
        self.processing = false;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandsFreeAction {
    Start,
    Stop,
}

#[derive(Default)]
struct HandsFreeRuntime {
    recording: bool,
    processing: bool,
    last_event: Option<Instant>,
}

impl HandsFreeRuntime {
    fn accept_press(&mut self, now: Instant) -> Option<HandsFreeAction> {
        if self.processing || is_debounced_at(self.last_event, now) {
            return None;
        }

        self.last_event = Some(now);
        if self.recording {
            self.recording = false;
            self.processing = true;
            Some(HandsFreeAction::Stop)
        } else {
            self.recording = true;
            Some(HandsFreeAction::Start)
        }
    }

    fn cancel(&mut self) -> bool {
        let was_active = self.recording || self.processing;
        if was_active {
            self.recording = false;
            self.processing = false;
        }
        was_active
    }
}

#[derive(Default)]
struct CommandModeRuntime {
    pressed: bool,
    processing: bool,
    cancelled: bool,
    last_event: Option<Instant>,
    selected_text: Option<String>,
}

#[derive(Default)]
struct FocusModeState {
    active: Mutex<bool>,
    exempt_app_identities: Mutex<Vec<String>>,
    previous_allowed_app: Mutex<Option<focus_mode::FocusApp>>,
    last_block_notice: Mutex<Option<(String, Instant)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirectDictationTarget {
    Slack,
    Email,
    Calendar,
}

impl DirectDictationTarget {
    fn all() -> [Self; 3] {
        [Self::Slack, Self::Email, Self::Calendar]
    }

    fn shortcut_row_label(self) -> &'static str {
        match self {
            Self::Slack => "Dictate Slack Message",
            Self::Email => "Dictate Email",
            Self::Calendar => "Dictate Calendar Event",
        }
    }

    fn configured_shortcut(self, config: &crate::config::Config) -> Option<&str> {
        match self {
            Self::Slack => config.direct_dictation.slack_shortcut.as_deref(),
            Self::Email => config.direct_dictation.email_shortcut.as_deref(),
            Self::Calendar => config.direct_dictation.calendar_shortcut.as_deref(),
        }
        .map(str::trim)
        .filter(|shortcut| !shortcut.is_empty())
    }
}

fn main() {
    let _log_guard = init_logging();
    info!("starting typr");

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::save_config_cmd,
            commands::save_scratchpad_cmd,
            commands::import_dictionary_csv_cmd,
            commands::get_usage_stats_cmd,
            commands::get_transcript_history_cmd,
            commands::delete_transcript_history_item_cmd,
            commands::recover_transcript_history_item_cmd,
            commands::download_transcript_history_audio_cmd,
            commands::list_microphones,
            commands::start_recording,
            commands::stop_recording,
            commands::is_model_downloaded,
            commands::download_model,
            commands::open_accessibility_settings,
            commands::open_sound_settings,
            flow_bar_start_dictation,
            flow_bar_stop_dictation,
            flow_bar_cancel_dictation,
            flow_bar_open_scratchpad,
            flow_bar_polish_selected_text,
            flow_bar_probe_polish_availability,
            flow_bar_set_language,
            flow_bar_set_microphone,
            flow_bar_set_dock,
            flow_bar_set_expanded,
            flow_notice_action,
            list_focus_mode_running_apps,
            get_focus_mode_active,
            focus_mode_toggle,
        ])
        .setup(|app| {
            let app_handle = app.handle().clone();
            app.manage(ScratchpadShortcutState::default());
            app.manage(FocusModeState::default());
            app.manage(AppState::new(app_handle.clone()));
            start_focus_mode_monitor(app_handle.clone());
            preload_configured_model(&app_handle);

            let settings = MenuItem::with_id(app, "settings", "Settings...", true, None::<&str>)?;
            let flow_bar = MenuItem::with_id(app, "flow_bar", "Flow Bar", true, None::<&str>)?;
            let scratchpad =
                MenuItem::with_id(app, "scratchpad", "Scratchpad...", true, None::<&str>)?;
            let paste_last = MenuItem::with_id(
                app,
                "paste_last_transcript",
                "Paste Last Transcript",
                true,
                None::<&str>,
            )?;
            let copy_last = MenuItem::with_id(
                app,
                "copy_last_transcript",
                "Copy Last Transcript",
                true,
                None::<&str>,
            )?;
            let transform_selected = MenuItem::with_id(
                app,
                "transform_selected_text",
                "Polish Selected Text",
                true,
                None::<&str>,
            )?;
            let view_transform_diff_item = MenuItem::with_id(
                app,
                "view_transform_diff",
                "View Transform Diff",
                true,
                None::<&str>,
            )?;
            let quit = MenuItem::with_id(app, "quit", "Quit Typr", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &settings,
                    &flow_bar,
                    &scratchpad,
                    &transform_selected,
                    &view_transform_diff_item,
                    &paste_last,
                    &copy_last,
                    &quit,
                ],
            )?;

            let tray_icon_bytes = include_bytes!("../icons/tray-icon.png");
            let tray_icon_img =
                tauri::image::Image::from_bytes(tray_icon_bytes).expect("Failed to load tray icon");
            let _tray = TrayIconBuilder::new()
                .icon(tray_icon_img)
                .icon_as_template(true)
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => app.exit(0),
                    "settings" => {
                        if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "flow_bar" => toggle_flow_bar(app.clone()),
                    "scratchpad" => open_scratchpad(app.clone()),
                    "transform_selected_text" => transform_selected_text(app.clone(), 0),
                    "view_transform_diff" => view_transform_diff(app.clone()),
                    "paste_last_transcript" => paste_last_transcript(app.clone()),
                    "copy_last_transcript" => copy_last_transcript(app.clone()),
                    _ => {}
                })
                .build(app)?;

            WebviewWindowBuilder::new(
                app,
                SCRATCHPAD_WINDOW_LABEL,
                WebviewUrl::App("index.html?surface=scratchpad".into()),
            )
            .title("Typr Scratchpad")
            .inner_size(430.0, 520.0)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .build()?;

            WebviewWindowBuilder::new(
                app,
                FLOW_BAR_WINDOW_LABEL,
                WebviewUrl::App("index.html?surface=flowbar".into()),
            )
            .title("Typr Flow Bar")
            .inner_size(520.0, 74.0)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(true)
            .center()
            .build()?;

            WebviewWindowBuilder::new(
                app,
                FLOW_NOTICE_WINDOW_LABEL,
                WebviewUrl::App("index.html?surface=flownotice".into()),
            )
            .title("Typr Notification")
            .inner_size(360.0, 88.0)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .build()?;

            let hotkey = Arc::new(Mutex::new(HotkeyRuntime::default()));
            let mut registered_shortcuts = 0;

            for (label, shortcut) in hotkey_bindings() {
                let app_handle = app.handle().clone();
                let hotkey = Arc::clone(&hotkey);
                match app
                    .global_shortcut()
                    .on_shortcut(shortcut, move |_app, shortcut, event| {
                        info!(?shortcut, state = ?event.state, "hotkey event");
                        let handle = app_handle.clone();
                        let hotkey = Arc::clone(&hotkey);

                        match event.state {
                            ShortcutState::Pressed => handle_hotkey_pressed(handle, hotkey),
                            ShortcutState::Released => handle_hotkey_released(handle, hotkey),
                        }
                    }) {
                    Ok(()) => {
                        registered_shortcuts += 1;
                        info!(label, "registered global shortcut");
                    }
                    Err(error) => {
                        warn!(label, %error, "failed to register global shortcut");
                    }
                }
            }

            let command_mode = Arc::new(Mutex::new(CommandModeRuntime::default()));
            let hands_free = Arc::new(Mutex::new(HandsFreeRuntime::default()));
            let (label, shortcut) = command_mode_binding();
            let app_handle = app.handle().clone();
            let command_mode_runtime = Arc::clone(&command_mode);
            match app
                .global_shortcut()
                .on_shortcut(shortcut, move |_app, shortcut, event| {
                    info!(?shortcut, state = ?event.state, "command mode hotkey event");
                    let handle = app_handle.clone();
                    let command_mode_runtime = Arc::clone(&command_mode_runtime);

                    match event.state {
                        ShortcutState::Pressed => {
                            handle_command_mode_pressed(handle, command_mode_runtime)
                        }
                        ShortcutState::Released => {
                            handle_command_mode_released(handle, command_mode_runtime)
                        }
                    }
                }) {
                Ok(()) => {
                    info!(label, "registered global shortcut");
                }
                Err(error) => {
                    warn!(label, %error, "failed to register global shortcut");
                }
            }

            let (label, shortcut) = command_mode_cancel_binding();
            let app_handle = app.handle().clone();
            let command_mode_runtime = Arc::clone(&command_mode);
            let hands_free_runtime = Arc::clone(&hands_free);
            let hotkey_runtime = Arc::clone(&hotkey);
            match app
                .global_shortcut()
                .on_shortcut(shortcut, move |_app, shortcut, event| {
                    info!(?shortcut, state = ?event.state, "cancel hotkey event");
                    if matches!(event.state, ShortcutState::Pressed) {
                        let cancelled_command = cancel_command_mode(
                            app_handle.clone(),
                            Arc::clone(&command_mode_runtime),
                        );
                        if !cancelled_command {
                            let cancelled_hands_free =
                                cancel_hands_free(app_handle.clone(), Arc::clone(&hands_free_runtime));
                            if !cancelled_hands_free {
                                cancel_hotkey_recording(
                                    app_handle.clone(),
                                    Arc::clone(&hotkey_runtime),
                                );
                            }
                        }
                    }
                }) {
                Ok(()) => {
                    info!(label, "registered global shortcut");
                }
                Err(error) => {
                    warn!(label, %error, "failed to register global shortcut");
                }
            }

            for (label, slot, shortcut) in transform_selected_text_bindings() {
                let app_handle = app.handle().clone();
                match app
                    .global_shortcut()
                    .on_shortcut(shortcut, move |_app, shortcut, event| {
                        info!(?shortcut, state = ?event.state, slot, "transform selected text hotkey event");
                        if matches!(event.state, ShortcutState::Pressed) {
                            transform_selected_text(app_handle.clone(), slot);
                        }
                    }) {
                    Ok(()) => {
                        info!(label, "registered global shortcut");
                    }
                    Err(error) => {
                        warn!(label, %error, "failed to register global shortcut");
                    }
                }
            }

            let (label, shortcut) = view_transform_diff_binding();
            let app_handle = app.handle().clone();
            match app
                .global_shortcut()
                .on_shortcut(shortcut, move |_app, shortcut, event| {
                    info!(?shortcut, state = ?event.state, "view transform diff hotkey event");
                    if matches!(event.state, ShortcutState::Pressed) {
                        view_transform_diff(app_handle.clone());
                    }
                }) {
                Ok(()) => {
                    info!(label, "registered global shortcut");
                }
                Err(error) => {
                    warn!(label, %error, "failed to register global shortcut");
                }
            }

            let (label, shortcut) = paste_last_transcript_binding();
            let app_handle = app.handle().clone();
            match app
                .global_shortcut()
                .on_shortcut(shortcut, move |_app, shortcut, event| {
                    info!(?shortcut, state = ?event.state, "paste last transcript hotkey event");
                    if matches!(event.state, ShortcutState::Pressed) {
                        paste_last_transcript(app_handle.clone());
                    }
                }) {
                Ok(()) => {
                    info!(label, "registered global shortcut");
                }
                Err(error) => {
                    warn!(label, %error, "failed to register global shortcut");
                }
            }

            let (label, shortcut) = copy_last_transcript_binding();
            let app_handle = app.handle().clone();
            match app
                .global_shortcut()
                .on_shortcut(shortcut, move |_app, shortcut, event| {
                    info!(?shortcut, state = ?event.state, "copy last transcript hotkey event");
                    if matches!(event.state, ShortcutState::Pressed) {
                        copy_last_transcript(app_handle.clone());
                    }
                }) {
                Ok(()) => {
                    info!(label, "registered global shortcut");
                }
                Err(error) => {
                    warn!(label, %error, "failed to register global shortcut");
                }
            }

            let (label, shortcut) = hands_free_binding();
            let app_handle = app.handle().clone();
            let hands_free_runtime = Arc::clone(&hands_free);
            match app
                .global_shortcut()
                .on_shortcut(shortcut, move |_app, shortcut, event| {
                    info!(?shortcut, state = ?event.state, "hands-free hotkey event");
                    if matches!(event.state, ShortcutState::Pressed) {
                        handle_hands_free_pressed(
                            app_handle.clone(),
                            Arc::clone(&hands_free_runtime),
                        );
                    }
                }) {
                Ok(()) => {
                    registered_shortcuts += 1;
                    info!(label, "registered global shortcut");
                }
                Err(error) => {
                    warn!(label, %error, "failed to register global shortcut");
                }
            }

            let (label, shortcut) = focus_mode_binding();
            let app_handle = app.handle().clone();
            match app
                .global_shortcut()
                .on_shortcut(shortcut, move |_app, shortcut, event| {
                    info!(?shortcut, state = ?event.state, "focus mode hotkey event");
                    if matches!(event.state, ShortcutState::Pressed) {
                        if let Err(error) = toggle_focus_mode(app_handle.clone()) {
                            warn!(%error, "focus mode shortcut ignored");
                        }
                    }
                }) {
                Ok(()) => {
                    info!(label, "registered global shortcut");
                }
                Err(error) => {
                    warn!(label, %error, "failed to register global shortcut");
                }
            }

            let startup_config = {
                let state = app.state::<AppState>();
                state.config.lock().ok().map(|config| config.clone())
            };
            if let Some(config) = startup_config {
                let startup_handle = app.handle().clone();
                if let Err(error) = sync_configured_scratchpad_shortcut(&startup_handle, &config) {
                    warn!(%error, "failed to register configured scratchpad shortcut");
                }
            }

            if registered_shortcuts == 0 {
                return Err("Failed to register any global shortcuts".into());
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building typr");

    app.run(|app_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. }) {
            save_active_recording_for_shutdown_recovery(app_handle);
        }
    });
}

fn hotkey_bindings() -> [(&'static str, Shortcut); 2] {
    [
        (
            "Control+Option+Space",
            Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space),
        ),
        (
            "Cmd+Shift+9",
            Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Digit9),
        ),
    ]
}

fn paste_last_transcript_binding() -> (&'static str, Shortcut) {
    (
        "Control+Cmd+V",
        Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SUPER), Code::KeyV),
    )
}

fn copy_last_transcript_binding() -> (&'static str, Shortcut) {
    (
        "Control+Cmd+C",
        Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SUPER), Code::KeyC),
    )
}

fn view_transform_diff_binding() -> (&'static str, Shortcut) {
    ("Option+O", Shortcut::new(Some(Modifiers::ALT), Code::KeyO))
}

fn hands_free_binding() -> (&'static str, Shortcut) {
    (
        "Control+Option+Return",
        Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Enter),
    )
}

fn command_mode_binding() -> (&'static str, Shortcut) {
    (
        "Control+Cmd+M",
        Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SUPER), Code::KeyM),
    )
}

fn command_mode_cancel_binding() -> (&'static str, Shortcut) {
    ("Escape", Shortcut::new(None, Code::Escape))
}

fn focus_mode_binding() -> (&'static str, Shortcut) {
    ("Option+F", Shortcut::new(Some(Modifiers::ALT), Code::KeyF))
}

fn configured_direct_dictation_shortcuts(
    config: &crate::config::Config,
) -> Result<Vec<(DirectDictationTarget, String)>, String> {
    let mut bindings = Vec::new();
    for target in DirectDictationTarget::all() {
        let Some(shortcut) = target.configured_shortcut(config) else {
            continue;
        };
        let normalized = validate_direct_dictation_shortcut(shortcut)?;
        if bindings
            .iter()
            .any(|(_, existing): &(DirectDictationTarget, String)| existing == &normalized)
        {
            return Err("Direct dictation shortcut already belongs to another target.".to_string());
        }
        bindings.push((target, normalized));
    }
    Ok(bindings)
}

fn validate_direct_dictation_shortcut(shortcut: &str) -> Result<String, String> {
    let normalized = normalize_shortcut_label(shortcut);
    let tokens = normalized
        .split('+')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>();

    if tokens.len() > 3 {
        return Err("Direct dictation shortcut must use 3 keys or fewer.".to_string());
    }

    let parsed = normalized
        .parse::<Shortcut>()
        .map_err(|error| format!("Invalid direct dictation shortcut: {}", error))?;

    if parsed.mods.is_empty() {
        return Err("Direct dictation shortcut must include a modifier key.".to_string());
    }
    if tokens
        .iter()
        .any(|token| token.eq_ignore_ascii_case("capslock"))
    {
        return Err("Direct dictation shortcut cannot use Caps Lock.".to_string());
    }
    if conflicts_with_typr_shortcut(parsed) {
        return Err(
            "Direct dictation shortcut already belongs to another Typr action.".to_string(),
        );
    }
    if is_reserved_mac_shortcut(parsed) {
        return Err("Direct dictation shortcut is reserved by macOS or common apps.".to_string());
    }

    Ok(normalized)
}

fn direct_dictation_mailto_url(text: &str) -> String {
    format!("mailto:?body={}", percent_encode_url_component(text))
}

fn percent_encode_url_component(value: &str) -> String {
    value
        .bytes()
        .flat_map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                vec![byte as char]
            }
            _ => format!("%{byte:02X}").chars().collect(),
        })
        .collect()
}

#[cfg(test)]
fn transform_selected_text_binding() -> (&'static str, Shortcut) {
    let (label, _, shortcut) = transform_selected_text_bindings()[0];
    (label, shortcut)
}

fn transform_selected_text_bindings() -> [(&'static str, usize, Shortcut); 9] {
    [
        (
            "Option+1",
            0,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit1),
        ),
        (
            "Option+2",
            1,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit2),
        ),
        (
            "Option+3",
            2,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit3),
        ),
        (
            "Option+4",
            3,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit4),
        ),
        (
            "Option+5",
            4,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit5),
        ),
        (
            "Option+6",
            5,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit6),
        ),
        (
            "Option+7",
            6,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit7),
        ),
        (
            "Option+8",
            7,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit8),
        ),
        (
            "Option+9",
            8,
            Shortcut::new(Some(Modifiers::ALT), Code::Digit9),
        ),
    ]
}

pub fn sync_configured_scratchpad_shortcut(
    app: &tauri::AppHandle,
    config: &crate::config::Config,
) -> Result<(), String> {
    let next_shortcut = configured_scratchpad_shortcut(config)?;
    let state = app
        .try_state::<ScratchpadShortcutState>()
        .ok_or_else(|| "Scratchpad shortcut state is unavailable.".to_string())?;
    let mut registered = state
        .registered_shortcut
        .lock()
        .map_err(|e| format!("Scratchpad shortcut lock error: {}", e))?;

    if registered.as_deref() == next_shortcut.as_deref() {
        return Ok(());
    }

    if let Some(previous) = registered.take() {
        app.global_shortcut()
            .unregister(previous.as_str())
            .map_err(|error| {
                format!("Could not disable previous Scratchpad shortcut: {}", error)
            })?;
        info!(shortcut = %previous, "unregistered scratchpad shortcut");
    }

    let Some(shortcut_label) = next_shortcut else {
        clear_scratchpad_shortcut_runtime(&state.runtime);
        return Ok(());
    };

    let runtime = Arc::clone(&state.runtime);
    let handle = app.clone();
    let log_label = shortcut_label.clone();
    app.global_shortcut()
        .on_shortcut(shortcut_label.as_str(), move |_app, shortcut, event| {
            info!(?shortcut, state = ?event.state, "scratchpad shortcut event");
            match event.state {
                ShortcutState::Pressed => {
                    handle_scratchpad_shortcut_pressed(handle.clone(), Arc::clone(&runtime))
                }
                ShortcutState::Released => {
                    handle_scratchpad_shortcut_released(handle.clone(), Arc::clone(&runtime))
                }
            }
        })
        .map_err(|error| format!("Could not enable Scratchpad shortcut: {}", error))?;

    *registered = Some(shortcut_label);
    info!(shortcut = %log_label, "registered scratchpad shortcut");
    Ok(())
}

fn configured_scratchpad_shortcut(
    config: &crate::config::Config,
) -> Result<Option<String>, String> {
    let Some(shortcut) = config
        .scratchpad
        .shortcut
        .as_deref()
        .map(str::trim)
        .filter(|shortcut| !shortcut.is_empty())
    else {
        return Ok(None);
    };

    Ok(Some(validate_scratchpad_shortcut(shortcut)?))
}

fn validate_scratchpad_shortcut(shortcut: &str) -> Result<String, String> {
    let normalized = normalize_shortcut_label(shortcut);
    let tokens = normalized
        .split('+')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>();

    if tokens.len() > 3 {
        return Err("Scratchpad shortcut must use 3 keys or fewer.".to_string());
    }

    let parsed = normalized
        .parse::<Shortcut>()
        .map_err(|error| format!("Invalid Scratchpad shortcut: {}", error))?;

    if parsed.mods.is_empty() {
        return Err("Scratchpad shortcut must include a modifier key.".to_string());
    }
    if parsed.key == Code::CapsLock {
        return Err("Scratchpad shortcut cannot use Caps Lock.".to_string());
    }
    if conflicts_with_typr_shortcut(parsed) {
        return Err("Scratchpad shortcut already belongs to another Typr action.".to_string());
    }
    if is_reserved_mac_shortcut(parsed) {
        return Err("Scratchpad shortcut is reserved by macOS or common apps.".to_string());
    }

    Ok(normalized)
}

fn normalize_shortcut_label(shortcut: &str) -> String {
    shortcut
        .trim()
        .replace('⌘', "Cmd")
        .replace('⌃', "Control")
        .replace('⌥', "Option")
        .replace('⇧', "Shift")
        .replace("Return", "Enter")
        .split('+')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join("+")
}

fn conflicts_with_typr_shortcut(shortcut: Shortcut) -> bool {
    let existing = [
        Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Digit9),
        command_mode_binding().1,
        command_mode_cancel_binding().1,
        paste_last_transcript_binding().1,
        copy_last_transcript_binding().1,
        view_transform_diff_binding().1,
        hands_free_binding().1,
        Shortcut::new(Some(Modifiers::ALT), Code::Digit1),
        Shortcut::new(Some(Modifiers::ALT), Code::Digit2),
        Shortcut::new(Some(Modifiers::ALT), Code::Digit3),
        Shortcut::new(Some(Modifiers::ALT), Code::Digit4),
        Shortcut::new(Some(Modifiers::ALT), Code::Digit5),
        Shortcut::new(Some(Modifiers::ALT), Code::Digit6),
        Shortcut::new(Some(Modifiers::ALT), Code::Digit7),
        Shortcut::new(Some(Modifiers::ALT), Code::Digit8),
        Shortcut::new(Some(Modifiers::ALT), Code::Digit9),
    ];

    existing
        .iter()
        .any(|existing| existing.id() == shortcut.id())
}

fn is_reserved_mac_shortcut(shortcut: Shortcut) -> bool {
    let reserved = [
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyA),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyB),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyC),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyF),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyG),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyG),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyH),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyI),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyM),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyN),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyO),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyP),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyQ),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyR),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyS),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyT),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyU),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyV),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyW),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyX),
        Shortcut::new(Some(Modifiers::SUPER), Code::KeyZ),
        Shortcut::new(Some(Modifiers::SUPER), Code::Tab),
        Shortcut::new(Some(Modifiers::SUPER), Code::Equal),
        Shortcut::new(Some(Modifiers::SUPER), Code::Minus),
        Shortcut::new(Some(Modifiers::SUPER), Code::Backspace),
        Shortcut::new(Some(Modifiers::SUPER), Code::Delete),
        Shortcut::new(Some(Modifiers::SUPER), Code::ArrowUp),
        Shortcut::new(Some(Modifiers::SUPER), Code::ArrowDown),
        Shortcut::new(Some(Modifiers::SUPER), Code::ArrowLeft),
        Shortcut::new(Some(Modifiers::SUPER), Code::ArrowRight),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::CONTROL), Code::KeyF),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyF),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyZ),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyQ),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyT),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Backspace),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Delete),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::ArrowUp),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::ArrowDown),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::ArrowLeft),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::ArrowRight),
        Shortcut::new(Some(Modifiers::SUPER), Code::Comma),
        Shortcut::new(Some(Modifiers::SUPER), Code::Space),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::Space),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Digit3),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Digit4),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Digit5),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::Escape),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::KeyD),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::KeyF),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::KeyP),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::ArrowLeft),
        Shortcut::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::ArrowRight),
        Shortcut::new(Some(Modifiers::CONTROL), Code::ArrowUp),
        Shortcut::new(Some(Modifiers::CONTROL), Code::ArrowDown),
        Shortcut::new(Some(Modifiers::CONTROL), Code::ArrowLeft),
        Shortcut::new(Some(Modifiers::CONTROL), Code::ArrowRight),
        Shortcut::new(Some(Modifiers::CONTROL), Code::KeyA),
        Shortcut::new(Some(Modifiers::CONTROL), Code::KeyE),
        Shortcut::new(Some(Modifiers::CONTROL), Code::KeyK),
        Shortcut::new(Some(Modifiers::ALT), Code::Backspace),
        Shortcut::new(Some(Modifiers::ALT), Code::Delete),
    ];

    reserved
        .iter()
        .any(|reserved| reserved.id() == shortcut.id())
}

fn handle_scratchpad_shortcut_pressed(
    app: tauri::AppHandle,
    runtime: Arc<Mutex<ScratchpadShortcutRuntime>>,
) {
    let press_id = {
        let Ok(mut runtime) = runtime.lock() else {
            warn!("scratchpad shortcut runtime lock poisoned on press");
            return;
        };

        if runtime.pressed || runtime.processing {
            return;
        }

        runtime.pressed = true;
        runtime.hold_recording = false;
        runtime.press_id = runtime.press_id.saturating_add(1);
        runtime.press_id
    };

    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SCRATCHPAD_HOLD_TO_DICTATE).await;
        maybe_start_scratchpad_hold_recording(app, runtime, press_id);
    });
}

fn maybe_start_scratchpad_hold_recording(
    app: tauri::AppHandle,
    runtime: Arc<Mutex<ScratchpadShortcutRuntime>>,
    press_id: u64,
) {
    let should_start = {
        let Ok(mut runtime) = runtime.lock() else {
            warn!("scratchpad shortcut runtime lock poisoned before hold start");
            return;
        };

        if !runtime.pressed
            || runtime.press_id != press_id
            || runtime.processing
            || runtime.hands_free_recording
        {
            return;
        }

        runtime.hold_recording = true;
        true
    };

    if should_start && !start_recording_into_scratchpad(&app) {
        clear_scratchpad_shortcut_runtime(&runtime);
    }
}

fn handle_scratchpad_shortcut_released(
    app: tauri::AppHandle,
    runtime: Arc<Mutex<ScratchpadShortcutRuntime>>,
) {
    let action = {
        let Ok(mut runtime) = runtime.lock() else {
            warn!("scratchpad shortcut runtime lock poisoned on release");
            return;
        };

        if !runtime.pressed || runtime.processing {
            runtime.pressed = false;
            return;
        }

        runtime.pressed = false;
        if runtime.hold_recording || runtime.hands_free_recording {
            runtime.processing = true;
            ScratchpadShortcutRelease::StopRecording
        } else {
            let now = Instant::now();
            let double_tap = runtime
                .last_tap_at
                .and_then(|tap| now.checked_duration_since(tap))
                .map(|elapsed| elapsed <= SCRATCHPAD_DOUBLE_TAP_WINDOW)
                .unwrap_or(false);

            if double_tap {
                runtime.last_tap_at = None;
                runtime.processing = true;
                ScratchpadShortcutRelease::StartHandsFree
            } else {
                runtime.last_tap_at = Some(now);
                ScratchpadShortcutRelease::Tap
            }
        }
    };

    match action {
        ScratchpadShortcutRelease::Tap => toggle_scratchpad_window(app),
        ScratchpadShortcutRelease::StartHandsFree => {
            start_scratchpad_hands_free_recording(app, runtime)
        }
        ScratchpadShortcutRelease::StopRecording => {
            tauri::async_runtime::spawn(process_recording_into_scratchpad(app, runtime));
        }
    }
}

fn start_scratchpad_hands_free_recording(
    app: tauri::AppHandle,
    runtime: Arc<Mutex<ScratchpadShortcutRuntime>>,
) {
    tauri::async_runtime::spawn(async move {
        if start_recording_into_scratchpad(&app) {
            if let Ok(mut runtime) = runtime.lock() {
                runtime.hands_free_recording = true;
                runtime.processing = false;
            }
        } else {
            clear_scratchpad_shortcut_runtime(&runtime);
        }
    });
}

fn start_recording_into_scratchpad(app: &tauri::AppHandle) -> bool {
    let state = app.state::<AppState>();
    let config = match state.config.lock() {
        Ok(config) => config.clone(),
        Err(error) => {
            error!(%error, "config lock poisoned on scratchpad shortcut start");
            pipeline::emit_status(
                app,
                pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
            );
            return false;
        }
    };

    if state.pipeline.has_audio_to_process() {
        pipeline::emit_status(
            app,
            pipeline::PipelineStatus::Error("Dictation is already active.".to_string()),
        );
        return false;
    }

    open_scratchpad(app.clone());
    match state.pipeline.start_recording(&config) {
        Ok(()) => true,
        Err(error) => {
            warn!(%error, "failed to start scratchpad shortcut recording");
            pipeline::emit_status(app, pipeline::PipelineStatus::Error(error));
            false
        }
    }
}

async fn process_recording_into_scratchpad(
    app: tauri::AppHandle,
    runtime: Arc<Mutex<ScratchpadShortcutRuntime>>,
) {
    let state = app.state::<AppState>();
    for _ in 0..10 {
        if state.pipeline.has_audio_to_process() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    if !state.pipeline.has_audio_to_process() {
        state.pipeline.emit_idle();
        clear_scratchpad_shortcut_runtime(&runtime);
        return;
    }

    let config = match state.config.lock() {
        Ok(config) => config.clone(),
        Err(error) => {
            error!(%error, "config lock poisoned while processing scratchpad dictation");
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
            );
            state.pipeline.emit_idle();
            clear_scratchpad_shortcut_runtime(&runtime);
            return;
        }
    };

    match state
        .pipeline
        .stop_and_process(&config, &state.whisper, &state.http)
        .await
    {
        Ok(processed) => {
            let text = processed.text;
            let correction_terms = processed.correction_terms;
            let metrics = processed.metrics;
            if let Err(error) = state
                .transcripts
                .remember_with_policy(&text, config.local_data_storage)
            {
                warn!(%error, "failed to remember scratchpad shortcut transcript");
            }
            if let Err(error) = state.usage.record_with_corrections(
                &text,
                metrics.recording_ms,
                metrics.style_category,
                &correction_terms,
            ) {
                warn!(%error, "failed to record scratchpad shortcut usage stats");
            }
            learn_auto_dictionary_terms(
                &state,
                &text,
                &correction_terms,
                "scratchpad shortcut dictation",
            );
            pipeline::emit_metrics(&app, metrics);
            emit_scratchpad_insert_text(&app, text);
        }
        Err(error) => {
            warn!(%error, "scratchpad shortcut recording pipeline failed");
        }
    }

    state.pipeline.emit_idle();
    clear_scratchpad_shortcut_runtime(&runtime);
}

fn emit_scratchpad_insert_text(app: &tauri::AppHandle, text: String) {
    open_scratchpad(app.clone());
    let payload = ScratchpadInsertTextEvent { text };

    if let Some(window) = app.get_webview_window(SCRATCHPAD_WINDOW_LABEL) {
        if let Err(error) = window.emit(SCRATCHPAD_INSERT_TEXT_EVENT, payload) {
            warn!(%error, "failed to emit scratchpad text insertion");
        }
    } else if let Err(error) = app.emit(SCRATCHPAD_INSERT_TEXT_EVENT, payload) {
        warn!(%error, "failed to emit fallback scratchpad text insertion");
    }
}

fn toggle_scratchpad_window(app: tauri::AppHandle) {
    let Some(window) = app.get_webview_window(SCRATCHPAD_WINDOW_LABEL) else {
        open_scratchpad(app);
        return;
    };

    match window.is_visible() {
        Ok(true) => {
            let _ = window.hide();
        }
        _ => open_scratchpad(app),
    }
}

fn clear_scratchpad_shortcut_runtime(runtime: &Arc<Mutex<ScratchpadShortcutRuntime>>) {
    if let Ok(mut runtime) = runtime.lock() {
        runtime.pressed = false;
        runtime.hold_recording = false;
        runtime.processing = false;
        runtime.hands_free_recording = false;
    }
}

fn handle_hands_free_pressed(app: tauri::AppHandle, hands_free: Arc<Mutex<HandsFreeRuntime>>) {
    let action = {
        let Ok(mut runtime) = hands_free.lock() else {
            warn!("hands-free runtime lock poisoned on press");
            return;
        };

        runtime.accept_press(Instant::now())
    };

    match action {
        Some(HandsFreeAction::Start) => start_hands_free_recording(app, hands_free),
        Some(HandsFreeAction::Stop) => stop_hands_free_recording(app, hands_free),
        None => {}
    }
}

fn start_hands_free_recording(app: tauri::AppHandle, hands_free: Arc<Mutex<HandsFreeRuntime>>) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let config = match state.config.lock() {
            Ok(config) => config.clone(),
            Err(error) => {
                error!(%error, "config lock poisoned on hands-free start");
                pipeline::emit_status(
                    &app,
                    pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
                );
                clear_hands_free(&hands_free);
                return;
            }
        };

        if !config.hands_free.enabled {
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error("Hands-free dictation is toggled off.".to_string()),
            );
            clear_hands_free(&hands_free);
            return;
        }

        if state.pipeline.has_audio_to_process() {
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error("Dictation is already active.".to_string()),
            );
            clear_hands_free(&hands_free);
            return;
        }

        if let Err(error) = state.pipeline.start_recording(&config) {
            warn!(%error, "failed to start hands-free recording");
            pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
            clear_hands_free(&hands_free);
        }
    });
}

fn stop_hands_free_recording(app: tauri::AppHandle, hands_free: Arc<Mutex<HandsFreeRuntime>>) {
    tauri::async_runtime::spawn(async move {
        process_recording_and_paste(app).await;
        clear_hands_free(&hands_free);
    });
}

fn handle_command_mode_pressed(
    app: tauri::AppHandle,
    command_mode: Arc<Mutex<CommandModeRuntime>>,
) {
    let should_start = {
        let Ok(mut runtime) = command_mode.lock() else {
            warn!("command mode runtime lock poisoned on press");
            return;
        };

        if runtime.pressed || runtime.processing || is_debounced(runtime.last_event) {
            return;
        }

        runtime.pressed = true;
        runtime.cancelled = false;
        runtime.selected_text = None;
        runtime.last_event = Some(Instant::now());
        info!("command mode press accepted");
        true
    };

    if !should_start {
        return;
    }

    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let config = match state.config.lock() {
            Ok(config) => config.clone(),
            Err(error) => {
                error!(%error, "config lock poisoned on command mode press");
                pipeline::emit_status(
                    &app,
                    pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
                );
                clear_command_mode(&command_mode);
                return;
            }
        };

        if !config.command_mode.enabled {
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error("Command Mode is toggled off.".to_string()),
            );
            clear_command_mode(&command_mode);
            return;
        }

        if state.pipeline.has_audio_to_process() {
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error("Dictation is already active.".to_string()),
            );
            clear_command_mode(&command_mode);
            return;
        }

        let selected_text = match capture_selected_text_optional_on_main_thread(&app).await {
            Ok(text) => text,
            Err(error) => {
                warn!(%error, "command mode selected text capture failed");
                pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
                clear_command_mode(&command_mode);
                return;
            }
        };

        if let Ok(mut runtime) = command_mode.lock() {
            runtime.selected_text = selected_text;
        }

        if let Err(error) = state.pipeline.start_recording(&config) {
            warn!(%error, "failed to start command mode recording");
            pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
            clear_command_mode(&command_mode);
        }
    });
}

fn handle_command_mode_released(
    app: tauri::AppHandle,
    command_mode: Arc<Mutex<CommandModeRuntime>>,
) {
    let selected_text = {
        let Ok(mut runtime) = command_mode.lock() else {
            warn!("command mode runtime lock poisoned on release");
            return;
        };

        if !runtime.pressed || runtime.processing || is_debounced(runtime.last_event) {
            runtime.pressed = false;
            runtime.last_event = Some(Instant::now());
            return;
        }

        runtime.pressed = false;
        runtime.processing = true;
        runtime.last_event = Some(Instant::now());
        info!("command mode release accepted");
        runtime.selected_text.take()
    };

    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        for _ in 0..10 {
            if state.pipeline.has_audio_to_process() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        if !state.pipeline.has_audio_to_process() {
            clear_command_mode(&command_mode);
            return;
        }

        if command_mode_is_cancelled(&command_mode) {
            clear_command_mode(&command_mode);
            return;
        }

        let config = match state.config.lock() {
            Ok(config) => config.clone(),
            Err(error) => {
                error!(%error, "config lock poisoned on command mode release");
                pipeline::emit_status(
                    &app,
                    pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
                );
                clear_command_mode(&command_mode);
                return;
            }
        };

        if command_mode_is_cancelled(&command_mode) {
            clear_command_mode(&command_mode);
            return;
        }

        let command = match state
            .pipeline
            .stop_and_transcribe_raw(&config, &state.whisper, &state.http)
            .await
        {
            Ok(command) => command,
            Err(error) => {
                warn!(%error, "command mode transcription failed");
                pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
                clear_command_mode(&command_mode);
                return;
            }
        };

        if command_mode_is_cancelled(&command_mode) {
            clear_command_mode(&command_mode);
            return;
        }

        let generated = match crate::command_mode::run_command_mode(
            &command,
            selected_text.as_deref(),
            &config,
            &state.http,
        )
        .await
        {
            Ok(text) => text,
            Err(error) => {
                warn!(%error, "command mode processing failed");
                pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
                clear_command_mode(&command_mode);
                return;
            }
        };

        if command_mode_is_cancelled(&command_mode) {
            clear_command_mode(&command_mode);
            return;
        }

        if let Err(error) = state
            .transcripts
            .remember_with_policy(&generated, config.local_data_storage)
        {
            warn!(%error, "failed to remember command mode output");
        }

        match paste_replacement_on_main_thread(&app, generated.clone()).await {
            Ok(()) => pipeline::emit_status(&app, pipeline::PipelineStatus::Done),
            Err(error) => {
                warn!(%error, "command mode paste failed");
                match copy_text_to_clipboard_on_main_thread(&app, generated).await {
                    Ok(()) => pipeline::emit_status(
                        &app,
                        pipeline::PipelineStatus::Error(
                            crate::command_mode::paste_fallback_message().to_string(),
                        ),
                    ),
                    Err(copy_error) => pipeline::emit_status(
                        &app,
                        pipeline::PipelineStatus::Error(format!(
                            "{} Also failed to copy the result: {}",
                            error, copy_error
                        )),
                    ),
                }
            }
        }

        clear_command_mode(&command_mode);
    });
}

fn cancel_command_mode(
    app: tauri::AppHandle,
    command_mode: Arc<Mutex<CommandModeRuntime>>,
) -> bool {
    let should_cancel = {
        let Ok(mut runtime) = command_mode.lock() else {
            warn!("command mode runtime lock poisoned on cancel");
            return false;
        };

        if !runtime.pressed && !runtime.processing {
            return false;
        }

        runtime.cancelled = true;
        runtime.pressed = false;
        runtime.selected_text = None;
        if !runtime.processing {
            runtime.processing = false;
        }
        true
    };

    if !should_cancel {
        return false;
    }

    let state = app.state::<AppState>();
    if let Err(error) = state.pipeline.cancel_recording() {
        warn!(%error, "failed to cancel command mode recording");
    }
    pipeline::emit_status(
        &app,
        pipeline::PipelineStatus::Error(crate::command_mode::cancelled_message().to_string()),
    );
    true
}

fn cancel_hands_free(app: tauri::AppHandle, hands_free: Arc<Mutex<HandsFreeRuntime>>) -> bool {
    let should_cancel = {
        let Ok(mut runtime) = hands_free.lock() else {
            warn!("hands-free runtime lock poisoned on cancel");
            return false;
        };

        runtime.cancel()
    };

    if !should_cancel {
        return false;
    }

    let saved_for_recovery = cancel_pipeline_recording_for_recovery(&app, "hands-free");
    pipeline::emit_status(
        &app,
        pipeline::PipelineStatus::Error(cancelled_dictation_message(saved_for_recovery)),
    );
    true
}

fn command_mode_is_cancelled(command_mode: &Arc<Mutex<CommandModeRuntime>>) -> bool {
    command_mode
        .lock()
        .map(|runtime| runtime.cancelled)
        .unwrap_or(true)
}

fn handle_hotkey_pressed(app: tauri::AppHandle, hotkey: Arc<Mutex<HotkeyRuntime>>) {
    let should_start = {
        let Ok(mut runtime) = hotkey.lock() else {
            warn!("hotkey runtime lock poisoned on press");
            return;
        };

        if runtime.pressed || runtime.processing || is_debounced(runtime.last_event) {
            return;
        }

        runtime.pressed = true;
        runtime.cancelled = false;
        runtime.last_event = Some(Instant::now());
        info!("hotkey press accepted");
        true
    };

    if !should_start {
        return;
    }

    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let config = match state.config.lock() {
            Ok(config) => config.clone(),
            Err(error) => {
                error!(%error, "config lock poisoned on hotkey press");
                pipeline::emit_status(
                    &app,
                    pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
                );
                return;
            }
        };

        if state.pipeline.has_audio_to_process() {
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error("Dictation is already active.".to_string()),
            );
            clear_hotkey(&hotkey);
            return;
        }

        match state.pipeline.start_recording(&config) {
            Ok(()) => {
                if hotkey_is_cancelled(&hotkey) {
                    drop(state);
                    cancel_pipeline_recording_for_recovery(&app, "after hotkey start");
                }
            }
            Err(error) => {
                warn!(%error, "failed to start recording");
                pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
                clear_hotkey(&hotkey);
            }
        }
    });
}

fn cancel_hotkey_recording(app: tauri::AppHandle, hotkey: Arc<Mutex<HotkeyRuntime>>) -> bool {
    let should_cancel = {
        let Ok(mut runtime) = hotkey.lock() else {
            warn!("hotkey runtime lock poisoned on cancel");
            return false;
        };

        runtime.cancel_recording()
    };

    if !should_cancel {
        return false;
    }

    let saved_for_recovery = cancel_pipeline_recording_for_recovery(&app, "hotkey");
    pipeline::emit_status(
        &app,
        pipeline::PipelineStatus::Error(cancelled_dictation_message(saved_for_recovery)),
    );
    true
}

fn cancel_pipeline_recording_for_recovery(app: &tauri::AppHandle, context: &str) -> bool {
    let state = app.state::<AppState>();
    match state.pipeline.cancel_recording() {
        Ok(Some(recording)) => {
            let policy = match state.config.lock() {
                Ok(config) => config.local_data_storage,
                Err(error) => {
                    warn!(%error, "config lock poisoned while saving dismissed dictation");
                    return false;
                }
            };

            match state.transcripts.remember_dismissed_audio_with_policy(
                &recording.audio,
                recording.recording_ms,
                policy,
            ) {
                Ok(Some(_)) => true,
                Ok(None) => false,
                Err(error) => {
                    warn!(%error, context, "failed to save dismissed dictation");
                    false
                }
            }
        }
        Ok(None) => false,
        Err(error) => {
            warn!(%error, context, "failed to cancel recording");
            false
        }
    }
}

fn save_active_recording_for_shutdown_recovery(app: &tauri::AppHandle) {
    if !app
        .try_state::<AppState>()
        .map(|state| state.pipeline.has_audio_to_process())
        .unwrap_or(false)
    {
        return;
    }

    if cancel_pipeline_recording_for_recovery(app, "shutdown") {
        info!("saved in-progress dictation for History recovery before shutdown");
    }
}

fn cancelled_dictation_message(saved_for_recovery: bool) -> String {
    if saved_for_recovery {
        "Dictation cancelled. Recover it from History.".to_string()
    } else {
        "Dictation cancelled.".to_string()
    }
}

fn hotkey_is_cancelled(hotkey: &Arc<Mutex<HotkeyRuntime>>) -> bool {
    hotkey
        .lock()
        .map(|runtime| runtime.cancelled)
        .unwrap_or(true)
}

fn handle_hotkey_released(app: tauri::AppHandle, hotkey: Arc<Mutex<HotkeyRuntime>>) {
    let should_stop = {
        let Ok(mut runtime) = hotkey.lock() else {
            warn!("hotkey runtime lock poisoned on release");
            return;
        };

        if !runtime.pressed || runtime.processing || is_debounced(runtime.last_event) {
            runtime.pressed = false;
            runtime.last_event = Some(Instant::now());
            return;
        }

        runtime.pressed = false;
        runtime.processing = true;
        runtime.last_event = Some(Instant::now());
        info!("hotkey release accepted");
        true
    };

    if !should_stop {
        return;
    }

    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        for _ in 0..10 {
            if state.pipeline.has_audio_to_process() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        if !state.pipeline.has_audio_to_process() {
            clear_processing(&hotkey);
            return;
        }

        let config = match state.config.lock() {
            Ok(config) => config.clone(),
            Err(error) => {
                error!(%error, "config lock poisoned on hotkey release");
                pipeline::emit_status(
                    &app,
                    pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
                );
                clear_processing(&hotkey);
                return;
            }
        };

        let keep_notice = match state
            .pipeline
            .stop_and_process(&config, &state.whisper, &state.http)
            .await
        {
            Ok(processed) => {
                let paste_app = app.clone();
                let text = processed.text;
                let correction_terms = processed.correction_terms;
                let mut press_enter = processed.press_enter;
                let keep_notice = confirm_press_enter_if_needed(&state, &app, &mut press_enter);
                let mut metrics = processed.metrics;
                if let Err(error) = state
                    .transcripts
                    .remember_with_policy(&text, config.local_data_storage)
                {
                    warn!(%error, "failed to remember last transcript");
                }
                if let Err(error) = state.usage.record_with_corrections(
                    &text,
                    metrics.recording_ms,
                    metrics.style_category,
                    &correction_terms,
                ) {
                    warn!(%error, "failed to record usage stats");
                }
                learn_auto_dictionary_terms(&state, &text, &correction_terms, "push-to-talk");
                if let Err(error) = app.run_on_main_thread(move || {
                    let state = paste_app.state::<AppState>();
                    let paste_started = Instant::now();
                    let paste_result =
                        state
                            .paste
                            .paste_text_and_maybe_enter(&paste_app, &text, press_enter);
                    let paste_ok = paste_result.is_ok();
                    metrics.record_paste(pipeline::duration_ms(paste_started.elapsed()), paste_ok);
                    pipeline::emit_metrics(&paste_app, metrics);

                    if let Err(error) = paste_result {
                        warn!(%error, "paste did not complete");
                        recover_failed_dictation_paste(&paste_app, &state, &text, error);
                    }
                }) {
                    warn!(%error, "failed to schedule paste on main thread");
                    pipeline::emit_status(
                        &app,
                        pipeline::PipelineStatus::Error(
                            "Could not schedule paste on the main thread".to_string(),
                        ),
                    );
                }
                keep_notice
            }
            Err(error) => {
                warn!(%error, "recording pipeline failed");
                let saved_for_retry = save_failed_recording_for_history(&app, "push-to-talk");
                pipeline::emit_status(
                    &app,
                    pipeline::PipelineStatus::Error(failed_dictation_message(
                        &error,
                        saved_for_retry,
                    )),
                );
                saved_for_retry
            }
        };

        if !keep_notice {
            state.pipeline.emit_idle();
        }
        clear_processing(&hotkey);
    });
}

async fn process_recording_and_paste(app: tauri::AppHandle) {
    let state = app.state::<AppState>();
    for _ in 0..10 {
        if state.pipeline.has_audio_to_process() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    if !state.pipeline.has_audio_to_process() {
        state.pipeline.emit_idle();
        return;
    }

    let config = match state.config.lock() {
        Ok(config) => config.clone(),
        Err(error) => {
            error!(%error, "config lock poisoned while processing dictation");
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
            );
            state.pipeline.emit_idle();
            return;
        }
    };

    let keep_notice = match state
        .pipeline
        .stop_and_process(&config, &state.whisper, &state.http)
        .await
    {
        Ok(processed) => {
            let paste_app = app.clone();
            let text = processed.text;
            let correction_terms = processed.correction_terms;
            let mut press_enter = processed.press_enter;
            let keep_notice = confirm_press_enter_if_needed(&state, &app, &mut press_enter);
            let mut metrics = processed.metrics;
            if let Err(error) = state
                .transcripts
                .remember_with_policy(&text, config.local_data_storage)
            {
                warn!(%error, "failed to remember last transcript");
            }
            if let Err(error) = state.usage.record_with_corrections(
                &text,
                metrics.recording_ms,
                metrics.style_category,
                &correction_terms,
            ) {
                warn!(%error, "failed to record usage stats");
            }
            learn_auto_dictionary_terms(&state, &text, &correction_terms, "hands-free dictation");
            if let Err(error) = app.run_on_main_thread(move || {
                let state = paste_app.state::<AppState>();
                let paste_started = Instant::now();
                let paste_result =
                    state
                        .paste
                        .paste_text_and_maybe_enter(&paste_app, &text, press_enter);
                let paste_ok = paste_result.is_ok();
                metrics.record_paste(pipeline::duration_ms(paste_started.elapsed()), paste_ok);
                pipeline::emit_metrics(&paste_app, metrics);

                if let Err(error) = paste_result {
                    warn!(%error, "paste did not complete");
                    recover_failed_dictation_paste(&paste_app, &state, &text, error);
                }
            }) {
                warn!(%error, "failed to schedule paste on main thread");
                pipeline::emit_status(
                    &app,
                    pipeline::PipelineStatus::Error(
                        "Could not schedule paste on the main thread".to_string(),
                    ),
                );
            }
            keep_notice
        }
        Err(error) => {
            warn!(%error, "recording pipeline failed");
            let saved_for_retry = save_failed_recording_for_history(&app, "hands-free dictation");
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error(failed_dictation_message(&error, saved_for_retry)),
            );
            saved_for_retry
        }
    };

    if !keep_notice {
        state.pipeline.emit_idle();
    }
}

fn save_failed_recording_for_history(app: &tauri::AppHandle, context: &str) -> bool {
    let state = app.state::<AppState>();
    let failed = match state.pipeline.take_failed_recording() {
        Ok(Some(failed)) => failed,
        Ok(None) => return false,
        Err(error) => {
            warn!(%error, context, "failed to read failed recording");
            return false;
        }
    };

    let policy = match state.config.lock() {
        Ok(config) => config.local_data_storage,
        Err(error) => {
            warn!(%error, context, "config lock poisoned while saving failed recording");
            return false;
        }
    };

    match state.transcripts.remember_failed_audio_with_policy(
        &failed.audio,
        failed.recording_ms,
        &failed.error,
        policy,
    ) {
        Ok(Some(_)) => true,
        Ok(None) => false,
        Err(error) => {
            warn!(%error, context, "failed to save failed recording");
            false
        }
    }
}

fn failed_dictation_message(error: &str, saved_for_retry: bool) -> String {
    let base = if error.to_lowercase().contains("no speech detected") {
        "We couldn't hear you."
    } else {
        "Dictation failed."
    };

    if saved_for_retry {
        format!("{base} Retry or download audio from History.")
    } else {
        format!("{base} {error}")
    }
}

fn learn_auto_dictionary_terms(
    state: &AppState,
    text: &str,
    correction_terms: &[String],
    context: &str,
) {
    match auto_dictionary::learn_and_save(&state.config, text, correction_terms) {
        Ok(learned) => {
            if !learned.is_empty() {
                info!(?learned, context, "auto-learned dictionary terms");
            }
        }
        Err(error) => warn!(%error, context, "failed to auto-learn dictionary terms"),
    }
}

async fn capture_selected_text_optional_on_main_thread(
    app: &tauri::AppHandle,
) -> Result<Option<String>, String> {
    let capture_app = app.clone();
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let state = capture_app.state::<AppState>();
        let _ = sender.send(state.paste.capture_selected_text_optional());
    })
    .map_err(|error| format!("Could not schedule selected text capture: {}", error))?;

    match tokio::time::timeout(MAIN_THREAD_RESPONSE_TIMEOUT, receiver).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Selected text capture did not return a result.".to_string()),
        Err(_) => Err("Timed out while reading selected text.".to_string()),
    }
}

fn paste_last_transcript(app: tauri::AppHandle) {
    let paste_app = app.clone();
    if let Err(error) = app.run_on_main_thread(move || {
        let state = paste_app.state::<AppState>();
        match state.transcripts.latest() {
            Ok(text) => {
                if let Err(error) = state
                    .paste
                    .paste_text_and_maybe_enter(&paste_app, &text, false)
                {
                    warn!(%error, "paste last transcript did not complete");
                } else {
                    pipeline::emit_status(&paste_app, pipeline::PipelineStatus::Done);
                }
            }
            Err(error) => {
                warn!(%error, "paste last transcript unavailable");
                pipeline::emit_status(&paste_app, pipeline::PipelineStatus::Error(error));
            }
        }
    }) {
        warn!(%error, "failed to schedule paste last transcript on main thread");
        pipeline::emit_status(
            &app,
            pipeline::PipelineStatus::Error(
                "Could not schedule paste last transcript on the main thread".to_string(),
            ),
        );
    }
}

fn copy_last_transcript(app: tauri::AppHandle) {
    let copy_app = app.clone();
    if let Err(error) = app.run_on_main_thread(move || {
        let state = copy_app.state::<AppState>();
        match state.transcripts.latest() {
            Ok(text) => match state.paste.copy_text_to_clipboard(&text) {
                Ok(()) => pipeline::emit_status(&copy_app, pipeline::PipelineStatus::Done),
                Err(error) => {
                    warn!(%error, "copy last transcript did not complete");
                    pipeline::emit_status(&copy_app, pipeline::PipelineStatus::Error(error));
                }
            },
            Err(error) => {
                warn!(%error, "copy last transcript unavailable");
                pipeline::emit_status(&copy_app, pipeline::PipelineStatus::Error(error));
            }
        }
    }) {
        warn!(%error, "failed to schedule copy last transcript on main thread");
        pipeline::emit_status(
            &app,
            pipeline::PipelineStatus::Error(
                "Could not schedule copy last transcript on the main thread".to_string(),
            ),
        );
    }
}

#[tauri::command]
fn flow_bar_start_dictation(app: tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let config = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.clone()
    };

    if !config.hands_free.enabled {
        let error = "Hands-free dictation is toggled off.".to_string();
        pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error.clone()));
        return Err(error);
    }

    if state.pipeline.has_audio_to_process() {
        let error = "Dictation is already active.".to_string();
        pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error.clone()));
        return Err(error);
    }

    state.pipeline.start_recording(&config)
}

#[tauri::command]
async fn flow_bar_stop_dictation(app: tauri::AppHandle) -> Result<(), String> {
    process_recording_and_paste(app).await;
    Ok(())
}

#[tauri::command]
fn flow_bar_cancel_dictation(app: tauri::AppHandle) -> Result<(), String> {
    let has_audio = app
        .try_state::<AppState>()
        .map(|state| state.pipeline.has_audio_to_process())
        .unwrap_or(false);

    if !has_audio {
        pipeline::emit_status(&app, pipeline::PipelineStatus::Idle);
        return Ok(());
    }

    let saved_for_recovery = cancel_pipeline_recording_for_recovery(&app, "flow bar");
    pipeline::emit_status(
        &app,
        pipeline::PipelineStatus::Error(cancelled_dictation_message(saved_for_recovery)),
    );
    Ok(())
}

#[tauri::command]
fn flow_bar_open_scratchpad(app: tauri::AppHandle) -> Result<(), String> {
    open_scratchpad(app);
    Ok(())
}

#[tauri::command]
fn flow_bar_polish_selected_text(app: tauri::AppHandle) -> Result<(), String> {
    transform_selected_text(app, 0);
    Ok(())
}

#[tauri::command]
async fn flow_bar_probe_polish_availability(
    app: tauri::AppHandle,
) -> Result<FlowBarPolishAvailability, String> {
    let state = app.state::<AppState>();
    let config = {
        let config = state.config.lock().map_err(|e| e.to_string())?;
        config.clone()
    };

    if !config.transforms.enabled || transforms::transform_at_slot(&config.transforms, 0).is_none()
    {
        return Ok(FlowBarPolishAvailability {
            available: false,
            word_count: 0,
        });
    }

    match capture_selected_text_optional_on_main_thread(&app).await {
        Ok(Some(text)) => {
            let word_count = selection_word_count(&text);
            Ok(FlowBarPolishAvailability {
                available: word_count > 0,
                word_count,
            })
        }
        Ok(None) => Ok(FlowBarPolishAvailability {
            available: false,
            word_count: 0,
        }),
        Err(error) => {
            warn!(%error, "failed to probe Flow Bar Polish availability");
            Ok(FlowBarPolishAvailability {
                available: false,
                word_count: 0,
            })
        }
    }
}

#[tauri::command]
fn flow_bar_set_language(
    state: tauri::State<'_, AppState>,
    transcription_languages: crate::config::TranscriptionLanguageConfig,
) -> Result<crate::config::Config, String> {
    let next_config = {
        let current = state.config.lock().map_err(|e| e.to_string())?;
        let mut next_config = current.clone();
        next_config.transcription_languages = transcription_languages;
        next_config
    };

    crate::config::save_config(&next_config)?;

    let mut current = state.config.lock().map_err(|e| e.to_string())?;
    *current = next_config.clone();

    Ok(next_config)
}

#[tauri::command]
fn flow_bar_set_microphone(
    state: tauri::State<'_, AppState>,
    mic_device: Option<String>,
) -> Result<crate::config::Config, String> {
    let normalized_mic_device = mic_device.and_then(|device| {
        let trimmed = device.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    });

    let next_config = {
        let current = state.config.lock().map_err(|e| e.to_string())?;
        let mut next_config = current.clone();
        next_config.mic_device = normalized_mic_device;
        next_config
    };

    crate::config::save_config(&next_config)?;

    let mut current = state.config.lock().map_err(|e| e.to_string())?;
    *current = next_config.clone();

    Ok(next_config)
}

#[tauri::command]
fn flow_bar_set_dock(
    state: tauri::State<'_, AppState>,
    flow_bar: crate::config::FlowBarConfig,
) -> Result<crate::config::Config, String> {
    let next_config = {
        let current = state.config.lock().map_err(|e| e.to_string())?;
        let mut next_config = current.clone();
        next_config.flow_bar = flow_bar;
        next_config
    };

    crate::config::save_config(&next_config)?;

    let mut current = state.config.lock().map_err(|e| e.to_string())?;
    *current = next_config.clone();

    Ok(next_config)
}

#[tauri::command]
fn flow_bar_set_expanded(app: tauri::AppHandle, expanded: bool) -> Result<(), String> {
    let Some(window) = app.get_webview_window(FLOW_BAR_WINDOW_LABEL) else {
        return Ok(());
    };

    let height = if expanded { 246.0 } else { 74.0 };
    window
        .set_size(Size::Logical(LogicalSize {
            width: 520.0,
            height,
        }))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn flow_notice_action(app: tauri::AppHandle, action: String) -> Result<(), String> {
    match action.as_str() {
        "transform_diff" => {
            view_transform_diff(app);
            Ok(())
        }
        "scratchpad" => {
            open_scratchpad(app);
            Ok(())
        }
        "accessibility_settings" => commands::open_accessibility_settings(),
        "open_sound_settings" | "microphone_troubleshooting" => commands::open_sound_settings(),
        "microphone_picker" => {
            if let Some(window) = app.get_webview_window(FLOW_BAR_WINDOW_LABEL) {
                let _ = window.show();
                let _ = window.set_always_on_top(true);
                if let Err(error) = window.emit(FLOW_BAR_OPEN_MICROPHONE_EVENT, ()) {
                    warn!(%error, "failed to ask Flow Bar to open microphone picker");
                }
            }
            Ok(())
        }
        "settings" => {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                let _ = window.show();
                let _ = window.set_focus();
            }
            Ok(())
        }
        "dismiss" => Ok(()),
        _ => Err("Unknown notification action.".to_string()),
    }
}

#[tauri::command]
fn list_focus_mode_running_apps() -> Result<Vec<focus_mode::FocusApp>, String> {
    focus_mode::list_dock_apps()
}

#[tauri::command]
fn get_focus_mode_active(app: tauri::AppHandle) -> bool {
    focus_mode_is_active(&app)
}

#[tauri::command]
fn focus_mode_toggle(app: tauri::AppHandle) -> Result<bool, String> {
    toggle_focus_mode(app)
}

pub fn sync_focus_mode_after_config_save(
    app: &tauri::AppHandle,
    config: &crate::config::Config,
) -> Result<(), String> {
    if !config.focus_mode.enabled && focus_mode_is_active(app) {
        set_focus_mode_active(app, false)?;
    }

    Ok(())
}

fn toggle_focus_mode(app: tauri::AppHandle) -> Result<bool, String> {
    let enabled = {
        let state = app.state::<AppState>();
        let config = state.config.lock().map_err(|error| error.to_string())?;
        config.focus_mode.enabled
    };

    if !enabled {
        return Err("Focus Mode is toggled off.".to_string());
    }

    let next_active = !focus_mode_is_active(&app);
    set_focus_mode_active(&app, next_active)?;
    Ok(next_active)
}

fn focus_mode_is_active(app: &tauri::AppHandle) -> bool {
    app.try_state::<FocusModeState>()
        .and_then(|state| state.active.lock().ok().map(|active| *active))
        .unwrap_or(false)
}

fn set_focus_mode_active(app: &tauri::AppHandle, active: bool) -> Result<(), String> {
    let state = app
        .try_state::<FocusModeState>()
        .ok_or_else(|| "Focus Mode state is unavailable.".to_string())?;

    if active {
        let config = {
            let app_state = app.state::<AppState>();
            let config = app_state.config.lock().map_err(|error| error.to_string())?;
            config.clone()
        };
        let running_apps = focus_mode::list_dock_apps().unwrap_or_default();
        let exempt = running_apps
            .iter()
            .filter(|app| {
                focus_mode::blocked_app_match(&config.focus_mode.blocked_apps, app, &[]).is_some()
            })
            .map(focus_mode::FocusApp::identity)
            .collect::<Vec<_>>();
        if let Ok(mut exempt_ids) = state.exempt_app_identities.lock() {
            *exempt_ids = exempt;
        }
        if let Ok(mut previous) = state.previous_allowed_app.lock() {
            *previous = focus_mode::frontmost_app().ok().flatten();
        }
    } else {
        if let Ok(mut exempt_ids) = state.exempt_app_identities.lock() {
            exempt_ids.clear();
        }
        if let Ok(mut previous) = state.previous_allowed_app.lock() {
            *previous = None;
        }
    }

    {
        let mut current = state.active.lock().map_err(|error| error.to_string())?;
        *current = active;
    }

    pipeline::emit_status(
        app,
        pipeline::PipelineStatus::Notice(focus_mode::focus_toggle_notice(active).to_string()),
    );

    Ok(())
}

fn start_focus_mode_monitor(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(850)).await;
            if let Err(error) = monitor_focus_mode(&app) {
                warn!(%error, "focus mode monitor check failed");
            }
        }
    });
}

fn monitor_focus_mode(app: &tauri::AppHandle) -> Result<(), String> {
    if !focus_mode_is_active(app) {
        return Ok(());
    }

    let config = {
        let state = app.state::<AppState>();
        let config = state.config.lock().map_err(|error| error.to_string())?;
        config.clone()
    };

    if !config.focus_mode.enabled {
        set_focus_mode_active(app, false)?;
        return Ok(());
    }

    prune_focus_mode_exemptions(app);

    let Some(frontmost) = focus_mode::frontmost_app()? else {
        return Ok(());
    };

    if frontmost.name.eq_ignore_ascii_case("Typr") {
        return Ok(());
    }

    if let Some(url) = focus_mode::current_browser_url(&frontmost)? {
        if let Some(blocked_url) =
            focus_mode::blocked_url_match(&config.focus_mode.blocked_urls, &url)
        {
            let _ = focus_mode::blank_browser_tab(&frontmost);
            emit_focus_block_notice(app, blocked_url);
            restore_previous_focus_mode_app(app);
            return Ok(());
        }
    }

    let exempt = app
        .state::<FocusModeState>()
        .exempt_app_identities
        .lock()
        .map(|exempt| exempt.clone())
        .unwrap_or_default();

    if let Some(blocked_app) =
        focus_mode::blocked_app_match(&config.focus_mode.blocked_apps, &frontmost, &exempt)
    {
        let _ = focus_mode::quit_focus_app(&frontmost);
        emit_focus_block_notice(app, &blocked_app.name);
        restore_previous_focus_mode_app(app);
        return Ok(());
    }

    if let Ok(mut previous) = app.state::<FocusModeState>().previous_allowed_app.lock() {
        *previous = Some(frontmost);
    }

    Ok(())
}

fn prune_focus_mode_exemptions(app: &tauri::AppHandle) {
    let Ok(running) = focus_mode::running_app_identities() else {
        return;
    };
    if let Ok(mut exempt) = app.state::<FocusModeState>().exempt_app_identities.lock() {
        exempt.retain(|identity| {
            running
                .iter()
                .any(|running_identity| running_identity.eq_ignore_ascii_case(identity))
        });
    }
}

fn emit_focus_block_notice(app: &tauri::AppHandle, target: &str) {
    let should_emit = {
        let state = app.state::<FocusModeState>();
        let Ok(mut last_notice) = state.last_block_notice.lock() else {
            return;
        };
        let now = Instant::now();
        let duplicate = last_notice
            .as_ref()
            .map(|(last_target, at)| {
                last_target.eq_ignore_ascii_case(target)
                    && now.saturating_duration_since(*at) < Duration::from_secs(5)
            })
            .unwrap_or(false);
        if duplicate {
            false
        } else {
            *last_notice = Some((target.to_string(), now));
            true
        }
    };

    if should_emit {
        pipeline::emit_status(
            app,
            pipeline::PipelineStatus::Notice(focus_mode::focus_block_notice(target)),
        );
    }
}

fn restore_previous_focus_mode_app(app: &tauri::AppHandle) {
    let previous = app
        .state::<FocusModeState>()
        .previous_allowed_app
        .lock()
        .ok()
        .and_then(|previous| previous.clone());
    if let Some(previous) = previous {
        let _ = focus_mode::activate_focus_app(&previous);
    }
}

fn toggle_flow_bar(app: tauri::AppHandle) {
    let Some(window) = app.get_webview_window(FLOW_BAR_WINDOW_LABEL) else {
        return;
    };

    match window.is_visible() {
        Ok(true) => {
            let _ = window.hide();
        }
        _ => {
            let _ = window.show();
            let _ = window.set_always_on_top(true);
        }
    }
}

fn open_scratchpad(app: tauri::AppHandle) {
    let scratchpad = app.try_state::<AppState>().and_then(|state| {
        state
            .config
            .lock()
            .ok()
            .map(|config| config.scratchpad.clone())
    });
    show_scratchpad_window(&app, scratchpad, true);
}

fn show_scratchpad_window(
    app: &tauri::AppHandle,
    scratchpad: Option<crate::config::ScratchpadConfig>,
    apply_open_last_pinned: bool,
) {
    let target = app
        .get_webview_window(SCRATCHPAD_WINDOW_LABEL)
        .or_else(|| app.get_webview_window(MAIN_WINDOW_LABEL));

    if let Some(window) = target {
        let _ = window.show();
        if window.label() == SCRATCHPAD_WINDOW_LABEL {
            let _ = window.set_always_on_top(true);
        }
        let payload = ScratchpadOpenEvent {
            scratchpad,
            apply_open_last_pinned,
        };
        if let Err(error) = window.emit("typr://open_scratchpad", payload) {
            warn!(%error, "failed to emit scratchpad open event");
        }
    }
}

fn transform_selected_text(app: tauri::AppHandle, slot: usize) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let config = match state.config.lock() {
            Ok(config) => config.clone(),
            Err(error) => {
                error!(%error, "config lock poisoned before transform");
                pipeline::emit_status(
                    &app,
                    pipeline::PipelineStatus::Error("Configuration unavailable".to_string()),
                );
                return;
            }
        };

        let Some(rule) = transforms::transform_at_slot(&config.transforms, slot).cloned() else {
            pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Error(format!(
                    "No complete transform is configured for Option+{}.",
                    slot + 1
                )),
            );
            return;
        };

        let selected_text = match capture_selected_text_on_main_thread(&app).await {
            Ok(text) => text,
            Err(error) => {
                warn!(%error, "selected text capture failed");
                pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
                return;
            }
        };

        pipeline::emit_status(
            &app,
            pipeline::PipelineStatus::Notice(transform_progress_notice(&rule.name, &selected_text)),
        );
        let transformed =
            match transforms::transform_text(&selected_text, &rule, &config, &state.http).await {
                Ok(text) => text,
                Err(error) => {
                    warn!(%error, transform = %rule.name, "selected text transform failed");
                    pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
                    return;
                }
            };
        let _ = store_transform_diff(&state, &rule.name, &selected_text, &transformed);

        match paste_replacement_on_main_thread(&app, transformed).await {
            Ok(()) => pipeline::emit_status(
                &app,
                pipeline::PipelineStatus::Notice(transform_complete_notice(&rule.name)),
            ),
            Err(error) => {
                warn!(%error, "selected text replacement failed");
                pipeline::emit_status(&app, pipeline::PipelineStatus::Error(error));
            }
        }
    });
}

fn transform_progress_notice(rule_name: &str, selected_text: &str) -> String {
    if rule_name.eq_ignore_ascii_case("polish") {
        let words = selection_word_count(selected_text).max(1);
        format!("Polishing {} words...", words)
    } else {
        format!("Transforming: {}...", rule_name)
    }
}

fn transform_complete_notice(rule_name: &str) -> String {
    if rule_name.eq_ignore_ascii_case("polish") {
        "Polished! See what's changed".to_string()
    } else {
        "Transformed! See what's changed".to_string()
    }
}

fn selection_word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.chars().any(|character| character.is_alphanumeric()))
        .count()
}

fn store_transform_diff(
    state: &AppState,
    rule_name: &str,
    original_text: &str,
    transformed_text: &str,
) -> TransformDiff {
    let diff = build_transform_diff(rule_name, original_text, transformed_text);

    match state.last_transform_diff.lock() {
        Ok(mut last_diff) => {
            *last_diff = Some(diff.clone());
        }
        Err(error) => {
            warn!(%error, "transform diff lock poisoned");
        }
    }

    diff
}

fn build_transform_diff(
    rule_name: &str,
    original_text: &str,
    transformed_text: &str,
) -> TransformDiff {
    TransformDiff {
        rule_name: rule_name.to_string(),
        original_text: original_text.to_string(),
        transformed_text: transformed_text.to_string(),
    }
}

fn view_transform_diff(app: tauri::AppHandle) {
    let state = app.state::<AppState>();
    let diff = match state.last_transform_diff.lock() {
        Ok(last_diff) => last_diff.clone(),
        Err(error) => {
            warn!(%error, "transform diff lock poisoned");
            None
        }
    };

    let Some(diff) = diff else {
        pipeline::emit_status(
            &app,
            pipeline::PipelineStatus::Error("No transform diff available yet.".to_string()),
        );
        return;
    };

    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.show();
        emit_transform_diff(&app, &diff);
    }
}

fn emit_transform_diff(app: &tauri::AppHandle, diff: &TransformDiff) {
    if let Err(error) = app.emit(TRANSFORM_DIFF_EVENT, diff) {
        warn!(%error, "failed to emit transform diff event");
    }
}

async fn capture_selected_text_on_main_thread(app: &tauri::AppHandle) -> Result<String, String> {
    let capture_app = app.clone();
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let state = capture_app.state::<AppState>();
        let _ = sender.send(state.paste.capture_selected_text());
    })
    .map_err(|error| format!("Could not schedule selected text capture: {}", error))?;

    match tokio::time::timeout(MAIN_THREAD_RESPONSE_TIMEOUT, receiver).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Selected text capture did not return a result.".to_string()),
        Err(_) => Err("Timed out while reading selected text.".to_string()),
    }
}

async fn paste_replacement_on_main_thread(
    app: &tauri::AppHandle,
    text: String,
) -> Result<(), String> {
    let paste_app = app.clone();
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let state = paste_app.state::<AppState>();
        let result = state
            .paste
            .paste_text_and_maybe_enter(&paste_app, &text, false);
        let _ = sender.send(result);
    })
    .map_err(|error| format!("Could not schedule selected text replacement: {}", error))?;

    match tokio::time::timeout(MAIN_THREAD_RESPONSE_TIMEOUT, receiver).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Selected text replacement did not return a result.".to_string()),
        Err(_) => Err("Timed out while replacing selected text.".to_string()),
    }
}

async fn copy_text_to_clipboard_on_main_thread(
    app: &tauri::AppHandle,
    text: String,
) -> Result<(), String> {
    let copy_app = app.clone();
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let state = copy_app.state::<AppState>();
        let result = state.paste.copy_text_to_clipboard(&text);
        let _ = sender.send(result);
    })
    .map_err(|error| format!("Could not schedule clipboard copy: {}", error))?;

    match tokio::time::timeout(MAIN_THREAD_RESPONSE_TIMEOUT, receiver).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Clipboard copy did not return a result.".to_string()),
        Err(_) => Err("Timed out while copying text to the clipboard.".to_string()),
    }
}

fn dictation_paste_fallback_message() -> &'static str {
    "Transcript copied to clipboard and saved to Scratchpad. Paste manually with Cmd+V."
}

fn recover_failed_dictation_paste(
    app: &tauri::AppHandle,
    state: &AppState,
    text: &str,
    paste_error: String,
) {
    let copy_result = state.paste.copy_text_to_clipboard(text);
    let scratchpad_result = save_failed_paste_to_scratchpad(state, text);

    match (copy_result, scratchpad_result) {
        (Ok(()), Ok(scratchpad)) => {
            show_scratchpad_window(app, Some(scratchpad), false);
            pipeline::emit_status(
                app,
                pipeline::PipelineStatus::Error(dictation_paste_fallback_message().to_string()),
            );
        }
        (Ok(()), Err(scratchpad_error)) => {
            pipeline::emit_status(
                app,
                pipeline::PipelineStatus::Error(format!(
                    "Transcript copied to clipboard. Paste manually with Cmd+V. Scratchpad recovery failed: {}",
                    scratchpad_error
                )),
            );
        }
        (Err(copy_error), Ok(scratchpad)) => {
            show_scratchpad_window(app, Some(scratchpad), false);
            pipeline::emit_status(
                app,
                pipeline::PipelineStatus::Error(format!(
                    "{} Also failed to copy the transcript: {} Saved the transcript to Scratchpad.",
                    paste_error, copy_error
                )),
            );
        }
        (Err(copy_error), Err(scratchpad_error)) => {
            pipeline::emit_status(
                app,
                pipeline::PipelineStatus::Error(format!(
                    "{} Also failed to copy the transcript: {} Scratchpad recovery failed: {}",
                    paste_error, copy_error, scratchpad_error
                )),
            );
        }
    }
}

fn save_failed_paste_to_scratchpad(
    state: &AppState,
    text: &str,
) -> Result<crate::config::ScratchpadConfig, String> {
    let updated_config = {
        let current = state.config.lock().map_err(|e| e.to_string())?;
        let mut next_config = current.clone();
        if !add_failed_paste_to_scratchpad(&mut next_config, text, current_timestamp_ms()) {
            return Ok(next_config.scratchpad);
        }
        next_config
    };

    config::save_config(&updated_config)?;

    let scratchpad = updated_config.scratchpad.clone();
    let mut current = state.config.lock().map_err(|e| e.to_string())?;
    *current = updated_config;

    Ok(scratchpad)
}

fn add_failed_paste_to_scratchpad(
    config: &mut crate::config::Config,
    text: &str,
    updated_at_ms: u64,
) -> bool {
    let body = text.trim();
    if body.is_empty() {
        return false;
    }

    let id = format!("paste-recovery-{}", updated_at_ms);
    config
        .scratchpad
        .notes
        .retain(|note| note.id != id || note.body != body);
    config.scratchpad.notes.insert(
        0,
        crate::config::ScratchpadNote {
            id: id.clone(),
            title: SCRATCHPAD_RECOVERY_TITLE.to_string(),
            body: body.to_string(),
            bullet_tags: Vec::new(),
            updated_at_ms,
            archived: false,
            pinned: false,
        },
    );
    config.scratchpad.active_note_id = Some(id);
    config.scratchpad.read_mode = false;
    true
}

fn current_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn press_enter_confirmation_message() -> &'static str {
    "Press Enter command enabled. Say \"press enter\" again at the end of dictation to submit automatically."
}

fn confirm_press_enter_request(config: &mut crate::config::Config, press_enter: &mut bool) -> bool {
    if !*press_enter || config.press_enter_confirmed {
        return false;
    }

    config.press_enter_confirmed = true;
    *press_enter = false;
    true
}

fn confirm_press_enter_if_needed(
    state: &AppState,
    app: &tauri::AppHandle,
    press_enter: &mut bool,
) -> bool {
    let updated_config = match state.config.lock() {
        Ok(mut config) => {
            if confirm_press_enter_request(&mut config, press_enter) {
                Some(config.clone())
            } else {
                None
            }
        }
        Err(error) => {
            error!(%error, "config lock poisoned while confirming press enter");
            None
        }
    };

    if let Some(config) = updated_config {
        if let Err(error) = crate::config::save_config(&config) {
            warn!(%error, "failed to persist press enter confirmation");
        }
        pipeline::emit_status(
            app,
            pipeline::PipelineStatus::Notice(press_enter_confirmation_message().to_string()),
        );
        true
    } else {
        false
    }
}

fn clear_processing(hotkey: &Arc<Mutex<HotkeyRuntime>>) {
    if let Ok(mut runtime) = hotkey.lock() {
        runtime.processing = false;
        runtime.cancelled = false;
    }
}

fn clear_hotkey(hotkey: &Arc<Mutex<HotkeyRuntime>>) {
    if let Ok(mut runtime) = hotkey.lock() {
        runtime.pressed = false;
        runtime.processing = false;
        runtime.cancelled = false;
    }
}

fn clear_hands_free(hands_free: &Arc<Mutex<HandsFreeRuntime>>) {
    if let Ok(mut runtime) = hands_free.lock() {
        runtime.recording = false;
        runtime.processing = false;
    }
}

fn clear_command_mode(command_mode: &Arc<Mutex<CommandModeRuntime>>) {
    if let Ok(mut runtime) = command_mode.lock() {
        runtime.pressed = false;
        runtime.processing = false;
        runtime.cancelled = false;
        runtime.selected_text = None;
    }
}

fn is_debounced(last_event: Option<Instant>) -> bool {
    is_debounced_at(last_event, Instant::now())
}

fn is_debounced_at(last_event: Option<Instant>, now: Instant) -> bool {
    last_event
        .and_then(|instant| now.checked_duration_since(instant))
        .map(|elapsed| elapsed < HOTKEY_DEBOUNCE)
        .unwrap_or(false)
}

fn preload_configured_model(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let config = match state.config.lock() {
        Ok(config) => config.clone(),
        Err(error) => {
            error!(%error, "config lock poisoned during preload");
            return;
        }
    };

    if config.whisper_engine == config::EnginePreference::CloudOnly {
        return;
    }

    let whisper = state.whisper.clone();
    let model_size = config.whisper_model_size;
    tauri::async_runtime::spawn(async move {
        if let Err(error) = whisper.preload(model_size).await {
            warn!(%error, "initial whisper preload skipped");
        }
    });
}

fn init_logging() -> Option<WorkerGuard> {
    let log_dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typr");
    if fs::create_dir_all(&log_dir).is_err() {
        return None;
    }

    let log_path = log_dir.join("typr.log");
    rotate_log_if_needed(&log_path);

    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("typr=info"));
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(writer)
        .finish();

    if tracing::subscriber::set_global_default(subscriber).is_err() {
        return None;
    }

    Some(guard)
}

fn rotate_log_if_needed(log_path: &PathBuf) {
    let Ok(metadata) = fs::metadata(log_path) else {
        return;
    };
    if metadata.len() <= LOG_MAX_BYTES {
        return;
    }

    let rotated = log_path.with_extension("log.1");
    let _ = fs::remove_file(&rotated);
    let _ = fs::rename(log_path, rotated);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_free_press_toggles_from_recording_to_processing() {
        let mut runtime = HandsFreeRuntime::default();
        let now = Instant::now();

        assert_eq!(runtime.accept_press(now), Some(HandsFreeAction::Start));
        assert!(runtime.recording);
        assert!(!runtime.processing);

        assert_eq!(runtime.accept_press(now + Duration::from_millis(10)), None);
        assert!(runtime.recording);

        assert_eq!(
            runtime.accept_press(now + Duration::from_millis(100)),
            Some(HandsFreeAction::Stop)
        );
        assert!(!runtime.recording);
        assert!(runtime.processing);

        assert_eq!(runtime.accept_press(now + Duration::from_millis(200)), None);
    }

    #[test]
    fn hands_free_cancel_clears_active_recording() {
        let mut runtime = HandsFreeRuntime::default();

        assert_eq!(
            runtime.accept_press(Instant::now()),
            Some(HandsFreeAction::Start)
        );
        assert!(runtime.cancel());
        assert!(!runtime.recording);
        assert!(!runtime.processing);
        assert!(!runtime.cancel());
    }

    #[test]
    fn direct_dictation_targets_match_flow_shortcut_rows() {
        assert_eq!(
            DirectDictationTarget::Slack.shortcut_row_label(),
            "Dictate Slack Message"
        );
        assert_eq!(
            DirectDictationTarget::Email.shortcut_row_label(),
            "Dictate Email"
        );
        assert_eq!(
            DirectDictationTarget::Calendar.shortcut_row_label(),
            "Dictate Calendar Event"
        );
    }

    #[test]
    fn direct_dictation_email_body_uses_mailto_url() {
        assert_eq!(
            direct_dictation_mailto_url("meet at 3 & bring notes"),
            "mailto:?body=meet%20at%203%20%26%20bring%20notes"
        );
    }

    #[test]
    fn direct_dictation_shortcuts_have_no_default_binding() {
        let config = crate::config::Config::default();

        assert!(configured_direct_dictation_shortcuts(&config)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn hotkey_cancel_clears_active_push_to_talk_recording() {
        let mut runtime = HotkeyRuntime {
            pressed: true,
            processing: false,
            cancelled: false,
            last_event: None,
        };

        assert!(runtime.cancel_recording());
        assert!(!runtime.pressed);
        assert!(!runtime.processing);
        assert!(runtime.cancelled);
    }

    #[test]
    fn hotkey_cancel_ignores_idle_or_processing_runtime() {
        let mut idle = HotkeyRuntime::default();
        assert!(!idle.cancel_recording());

        let mut processing = HotkeyRuntime {
            pressed: false,
            processing: true,
            cancelled: false,
            last_event: None,
        };
        assert!(!processing.cancel_recording());
        assert!(processing.processing);
        assert!(!processing.cancelled);
    }

    #[test]
    fn copy_last_transcript_binding_uses_flow_mac_default() {
        let (label, _) = copy_last_transcript_binding();

        assert_eq!(label, "Control+Cmd+C");
    }

    #[test]
    fn transform_selected_text_binding_uses_flow_mac_default() {
        let (label, _) = transform_selected_text_binding();

        assert_eq!(label, "Option+1");
    }

    #[test]
    fn view_transform_diff_binding_uses_flow_mac_default() {
        let (label, _) = view_transform_diff_binding();

        assert_eq!(label, "Option+O");
    }

    #[test]
    fn scratchpad_shortcut_is_opt_in_by_default() {
        let config = crate::config::Config::default();

        assert_eq!(configured_scratchpad_shortcut(&config).unwrap(), None);
    }

    #[test]
    fn scratchpad_shortcut_accepts_flow_style_binding() {
        assert_eq!(
            validate_scratchpad_shortcut("Cmd+Shift+S").unwrap(),
            "Cmd+Shift+S"
        );
        assert_eq!(
            validate_scratchpad_shortcut("⌘+⇧+S").unwrap(),
            "Cmd+Shift+S"
        );
    }

    #[test]
    fn scratchpad_shortcut_requires_modifier() {
        assert_eq!(
            validate_scratchpad_shortcut("S").unwrap_err(),
            "Scratchpad shortcut must include a modifier key."
        );
    }

    #[test]
    fn scratchpad_shortcut_rejects_more_than_three_keys() {
        assert_eq!(
            validate_scratchpad_shortcut("Cmd+Shift+Option+S").unwrap_err(),
            "Scratchpad shortcut must use 3 keys or fewer."
        );
    }

    #[test]
    fn scratchpad_shortcut_rejects_existing_typr_binding() {
        assert_eq!(
            validate_scratchpad_shortcut("Control+Option+Space").unwrap_err(),
            "Scratchpad shortcut already belongs to another Typr action."
        );
    }

    #[test]
    fn scratchpad_shortcut_rejects_reserved_mac_binding() {
        assert_eq!(
            validate_scratchpad_shortcut("Cmd+V").unwrap_err(),
            "Scratchpad shortcut is reserved by macOS or common apps."
        );
    }

    #[test]
    fn transform_diff_preserves_rule_original_and_transformed_text() {
        let diff = build_transform_diff("Polish", "before text", "after text");

        assert_eq!(diff.rule_name, "Polish");
        assert_eq!(diff.original_text, "before text");
        assert_eq!(diff.transformed_text, "after text");
    }

    #[test]
    fn transform_progress_notice_matches_flow_polish_copy() {
        assert_eq!(
            transform_progress_notice("Polish", "fix these four words"),
            "Polishing 4 words..."
        );
        assert_eq!(
            transform_complete_notice("Polish"),
            "Polished! See what's changed"
        );
    }

    #[test]
    fn transform_progress_notice_names_non_polish_rules() {
        assert_eq!(
            transform_progress_notice("Prompt Engineer", "make this better"),
            "Transforming: Prompt Engineer..."
        );
        assert_eq!(
            transform_complete_notice("Prompt Engineer"),
            "Transformed! See what's changed"
        );
    }

    #[test]
    fn first_press_enter_request_is_confirmed_without_pressing_enter() {
        let mut config = crate::config::Config {
            press_enter_confirmed: false,
            ..crate::config::Config::default()
        };
        let mut press_enter = true;

        assert!(confirm_press_enter_request(&mut config, &mut press_enter));
        assert!(config.press_enter_confirmed);
        assert!(!press_enter);
    }

    #[test]
    fn confirmed_press_enter_request_is_not_suppressed() {
        let mut config = crate::config::Config {
            press_enter_confirmed: true,
            ..crate::config::Config::default()
        };
        let mut press_enter = true;

        assert!(!confirm_press_enter_request(&mut config, &mut press_enter));
        assert!(press_enter);
    }

    #[test]
    fn dictation_paste_fallback_message_mentions_manual_paste() {
        assert_eq!(
            dictation_paste_fallback_message(),
            "Transcript copied to clipboard and saved to Scratchpad. Paste manually with Cmd+V."
        );
    }

    #[test]
    fn failed_paste_recovery_creates_active_scratchpad_note() {
        let mut config = crate::config::Config::default();

        assert!(add_failed_paste_to_scratchpad(
            &mut config,
            "Recovered text",
            42
        ));

        assert_eq!(
            config.scratchpad.active_note_id.as_deref(),
            Some("paste-recovery-42")
        );
        assert!(!config.scratchpad.read_mode);
        assert_eq!(config.scratchpad.notes[0].id, "paste-recovery-42");
        assert_eq!(config.scratchpad.notes[0].title, "Recovered Dictation");
        assert_eq!(config.scratchpad.notes[0].body, "Recovered text");
        assert_eq!(config.scratchpad.notes[0].updated_at_ms, 42);
        assert!(!config.scratchpad.notes[0].archived);
    }

    #[test]
    fn failed_paste_recovery_ignores_blank_text() {
        let mut config = crate::config::Config::default();
        let original = config.scratchpad.clone();

        assert!(!add_failed_paste_to_scratchpad(&mut config, " \n\t ", 42));

        assert_eq!(config.scratchpad, original);
    }
}
