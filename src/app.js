import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  PhysicalPosition,
  currentMonitor,
  getCurrentWindow,
  monitorFromPoint,
  primaryMonitor,
} from "@tauri-apps/api/window";

const appState = {
  config: null,
  downloadController: null,
  unlistenStatus: null,
  unlistenMetrics: null,
  unlistenScratchpadOpen: null,
  unlistenScratchpadInsert: null,
  unlistenTransformDiff: null,
  unlistenFlowBarOpenMicrophone: null,
  scratchpadSaveTimer: null,
  scratchpadDictationActive: false,
  scratchpadShortcutRecording: false,
  historyRecords: [],
  usageStats: null,
  microphones: [],
  flowBarOpenPanel: null,
  flowBarPolishReadyUntil: 0,
  flowBarPolishProbeTimer: null,
  flowBarPolishReady: false,
  flowBarPolishWordCount: 0,
  flowBarDragging: false,
  flowNoticeTimer: null,
  flowNoticeRemainingMs: 0,
  flowNoticeStartedAt: 0,
  flowNoticeAction: "dismiss",
  focusModeDraft: null,
  focusModeRunningApps: [],
};

const SCRATCHPAD_IMAGE_TYPES = new Set([
  "image/webp",
  "image/png",
  "image/jpeg",
  "image/gif",
]);
const SCRATCHPAD_IMAGE_MAX_BYTES = 5 * 1024 * 1024;
const SCRATCHPAD_IMAGE_MAX_DIMENSION = 4096;
const SCRATCHPAD_IMAGE_MAX_PER_NOTE = 100;
const FLOWBAR_POLISH_READY_WINDOW_MS = 3 * 60 * 1000;
const FLOWBAR_POLISH_PROBE_INTERVAL_MS = 15 * 1000;
const FLOWBAR_DOCK_MARGIN = 14;
const FLOWBAR_DOCK_THRESHOLD = 90;
const FLOW_NOTICE_WIDTH = 360;
const FLOW_NOTICE_HEIGHT = 88;
const FLOW_NOTICE_AUTO_DISMISS_MS = 8000;
const FLOW_LANGUAGES = [
  ["en-US", "English - American", "English"],
  ["es", "Spanish", "Español"],
  ["zh-Hans", "Chinese - Simplified", "简体中文"],
  ["en-GB", "English - British", "English"],
  ["de-DE", "German", "Deutsch"],
  ["de-CH", "German - Swiss", "Schweizer Hochdeutsch"],
  ["fr", "French", "Français"],
  ["hi", "Hindi", "हिन्दी"],
  ["hi-Latn", "Hinglish", "Romanized Hindi"],
  ["zh-Hant", "Chinese - Traditional", "繁體中文"],
  ["yue", "Cantonese", "粵語"],
  ["af", "Afrikaans", "Afrikaans"],
  ["am", "Amharic", "አማርኛ"],
  ["ar", "Arabic", "العربية"],
  ["as", "Assamese", "অসমীয়া"],
  ["az", "Azerbaijani", "Azərbaycanca"],
  ["ba", "Bashkir", "Башҡортса"],
  ["be", "Belarusian", "Беларуская"],
  ["bg", "Bulgarian", "Български"],
  ["bn", "Bengali", "বাংলা"],
  ["bo", "Tibetan", "བོད་སྐད"],
  ["br", "Breton", "Brezhoneg"],
  ["bs", "Bosnian", "Bosanski"],
  ["ca", "Catalan", "Català"],
  ["cs", "Czech", "Čeština"],
  ["cy", "Welsh", "Cymraeg"],
  ["da", "Danish", "Dansk"],
  ["el", "Greek", "Ελληνικά"],
  ["et", "Estonian", "Eesti"],
  ["eu", "Basque", "Euskara"],
  ["fa", "Persian", "فارسی"],
  ["fi", "Finnish", "Suomi"],
  ["fo", "Faroese", "Føroyskt"],
  ["gl", "Galician", "Galego"],
  ["gu", "Gujarati", "ગુજરાતી"],
  ["ha", "Hausa", "Hausa"],
  ["haw", "Hawaiian", "ʻŌlelo Hawaiʻi"],
  ["he", "Hebrew", "עברית"],
  ["hr", "Croatian", "Hrvatski"],
  ["ht", "Haitian Creole", "Kreyòl Ayisyen"],
  ["hu", "Hungarian", "Magyar"],
  ["hy", "Armenian", "Հայերեն"],
  ["id", "Indonesian", "Bahasa Indonesia"],
  ["is", "Icelandic", "Íslenska"],
  ["it", "Italian", "Italiano"],
  ["ja", "Japanese", "日本語"],
  ["jv", "Javanese", "Basa Jawa"],
  ["ka", "Georgian", "ქართული"],
  ["kk", "Kazakh", "Қазақша"],
  ["km", "Khmer", "ខ្មែរ"],
  ["kn", "Kannada", "ಕನ್ನಡ"],
  ["ko", "Korean", "한국어"],
  ["la", "Latin", "Latina"],
  ["lb", "Luxembourgish", "Lëtzebuergesch"],
  ["ln", "Lingala", "Lingála"],
  ["lo", "Lao", "ລາວ"],
  ["lt", "Lithuanian", "Lietuvių"],
  ["lv", "Latvian", "Latviešu"],
  ["mg", "Malagasy", "Malagasy"],
  ["mi", "Māori", "Te Reo Māori"],
  ["mk", "Macedonian", "Македонски"],
  ["ml", "Malayalam", "മലയാളം"],
  ["mn", "Mongolian", "Монгол"],
  ["mr", "Marathi", "मराठी"],
  ["ms", "Malay", "Bahasa Melayu"],
  ["mt", "Maltese", "Malti"],
  ["my", "Burmese", "မြန်မာ"],
  ["ne", "Nepali", "नेपाली"],
  ["nl", "Dutch", "Nederlands"],
  ["nn", "Norwegian Nynorsk", "Nynorsk"],
  ["no", "Norwegian", "Norsk"],
  ["oc", "Occitan", "Occitan"],
  ["pa", "Punjabi", "ਪੰਜਾਬੀ"],
  ["pl", "Polish", "Polski"],
  ["ps", "Pashto", "پښتو"],
  ["pt", "Portuguese", "Português"],
  ["ro", "Romanian", "Română"],
  ["ru", "Russian", "Русский"],
  ["sa", "Sanskrit", "संस्कृतम्"],
  ["sd", "Sindhi", "سنڌي"],
  ["si", "Sinhala", "සිංහල"],
  ["sk", "Slovak", "Slovenčina"],
  ["sl", "Slovenian", "Slovenščina"],
  ["sn", "Shona", "ChiShona"],
  ["so", "Somali", "Soomaali"],
  ["sq", "Albanian", "Shqip"],
  ["sr", "Serbian", "Српски"],
  ["su", "Sundanese", "Basa Sunda"],
  ["sv", "Swedish", "Svenska"],
  ["sw", "Swahili", "Kiswahili"],
  ["ta", "Tamil", "தமிழ்"],
  ["te", "Telugu", "తెలుగు"],
  ["tg", "Tajik", "Тоҷикӣ"],
  ["th", "Thai", "ไทย"],
  ["tk", "Turkmen", "Türkmençe"],
  ["tl", "Tagalog", "Tagalog"],
  ["tr", "Turkish", "Türkçe"],
  ["tt", "Tatar", "Татарча"],
  ["uk", "Ukrainian", "Українська"],
  ["ur", "Urdu", "اردو"],
  ["uz", "Uzbek", "Oʻzbekcha"],
  ["vi", "Vietnamese", "Tiếng Việt"],
  ["yi", "Yiddish", "ייִדיש"],
  ["yo", "Yoruba", "Yorùbá"],
];
const LANGUAGE_VALUE_ALIASES = {
  en: "en-US",
  de: "de-DE",
  zh: "zh-Hans",
};
const LANGUAGE_EXCLUSIVE_GROUPS = [
  ["en-US", "en-GB"],
  ["de-DE", "de-CH"],
  ["hi", "hi-Latn"],
  ["zh-Hans", "zh-Hant"],
];

const statusEl = document.getElementById("status");
const accessibilityNotice = document.getElementById("accessibility-notice");
const requestedSurface =
  new URLSearchParams(window.location.search).get("surface") || "settings";
const surface = ["settings", "scratchpad", "flowbar", "flownotice"].includes(requestedSurface)
  ? requestedSurface
  : "settings";
const isScratchpadOverlay = surface === "scratchpad";
const isFlowBarSurface = surface === "flowbar";
const isFlowNoticeSurface = surface === "flownotice";
document.body.dataset.surface = surface;
document.getElementById("flowbar-surface")?.setAttribute("data-state", "idle");

async function loadConfig(state) {
  const config = await invoke("get_config");
  state.config = config;

  document.getElementById("whisper-engine").value = config.whisper_engine;
  document.getElementById("whisper-model").value = config.whisper_model_size;
  renderTranscriptionLanguages(
    config.transcription_languages || defaultTranscriptionLanguages(),
  );
  const privacyMode = config.privacy_mode || {};
  document.getElementById("privacy-mode-enabled").checked =
    privacyMode.enabled === true;
  document.getElementById("local-data-storage").value =
    config.local_data_storage || "store_locally";
  renderFocusMode(config.focus_mode || defaultFocusMode());
  document.getElementById("cleanup-level").value = config.cleanup_level || "light";
  document.getElementById("personal-dictionary").value = formatDictionary(
    config.personal_dictionary || [],
  );
  const autoDictionary = config.auto_dictionary || {};
  document.getElementById("starred-dictionary").value = formatDictionary(
    config.starred_dictionary || [],
  );
  document.getElementById("auto-dictionary-enabled").checked =
    autoDictionary.enabled !== false;
  document.getElementById("auto-dictionary-terms").value = formatDictionary(
    autoDictionary.terms || [],
  );
  renderAutoDictionaryTerms(autoDictionary.terms || []);
  document.getElementById("replacement-rules").value = formatReplacementRules(
    config.replacement_rules || [],
  );
  document.getElementById("snippets").value = formatSnippets(config.snippets || []);
  document.getElementById("press-enter-enabled").checked =
    config.press_enter_enabled !== false;
  const commandMode = config.command_mode || {};
  document.getElementById("command-mode-enabled").checked =
    commandMode.enabled !== false;
  const handsFree = config.hands_free || {};
  document.getElementById("hands-free-enabled").checked =
    handsFree.enabled !== false;
  const transforms = config.transforms || {};
  document.getElementById("transforms-enabled").checked =
    transforms.enabled !== false;
  document.getElementById("transform-rules").value = formatTransformRules(
    transforms.rules || [],
  );
  document.getElementById("auto-style-category").checked =
    config.auto_style_category !== false;
  const fileTagging = config.file_tagging || {};
  document.getElementById("file-tagging-enabled").checked =
    fileTagging.enabled !== false;
  document.getElementById("file-tagging-files").value = formatDictionary(
    fileTagging.files || [],
  );
  const variableRecognition = config.variable_recognition || {};
  document.getElementById("variable-recognition-enabled").checked =
    variableRecognition.enabled === true;
  document.getElementById("variable-recognition-symbols").value = formatDictionary(
    variableRecognition.symbols || [],
  );
  document.getElementById("style-category").value = config.style_category || "other";
  const styles = config.flow_styles || {};
  document.getElementById("style-personal").value = styles.personal || "formal";
  document.getElementById("style-work").value = styles.work || "formal";
  document.getElementById("style-email").value = styles.email || "formal";
  document.getElementById("style-other").value = styles.other || "formal";
  renderScratchpad(config.scratchpad || defaultScratchpad());
  document.getElementById("max-record-seconds").value =
    config.max_record_seconds || 1200;
  document.getElementById("groq-api-key").value = config.groq_api_key || "";
  renderFlowBarControls(config);
  if (isFlowBarSurface) {
    await applyFlowBarDock(config.flow_bar || defaultFlowBarConfig());
  }

  await loadMicrophones(state);
  await checkModelStatus();
  await loadUsageStats();
  await loadTranscriptHistory();
  await loadFocusModeStatus();
  await loadFocusModeRunningApps();
}

async function loadMicrophones(state) {
  const mics = await invoke("list_microphones");
  state.microphones = mics;
  const select = document.getElementById("mic-select");
  const fragment = document.createDocumentFragment();
  const defaultOption = document.createElement("option");
  defaultOption.value = "";
  defaultOption.textContent = "System Default";
  fragment.appendChild(defaultOption);

  for (const mic of mics) {
    const option = document.createElement("option");
    option.value = mic;
    option.textContent = mic;
    option.selected = state.config?.mic_device === mic;
    fragment.appendChild(option);
  }

  select.replaceChildren(fragment);
  renderFlowBarMicrophoneMenu(state.config);
}

async function checkModelStatus() {
  const size = document.getElementById("whisper-model").value;
  const statusText = document.getElementById("model-status-text");
  const downloadBtn = document.getElementById("download-model-btn");

  try {
    const downloaded = await invoke("is_model_downloaded", { size });
    statusText.textContent = downloaded ? "Model ready" : "Model not downloaded";
    statusText.className = downloaded ? "ready" : "error-text";
    downloadBtn.hidden = downloaded;
  } catch (error) {
    statusText.textContent = `Error: ${error}`;
    statusText.className = "error-text";
    downloadBtn.hidden = false;
  }
}

async function downloadModel() {
  const size = document.getElementById("whisper-model").value;
  const statusText = document.getElementById("model-status-text");
  const downloadBtn = document.getElementById("download-model-btn");

  appState.downloadController?.abort();
  const controller = new AbortController();
  appState.downloadController = controller;

  statusText.textContent = "Downloading...";
  statusText.className = "working";
  downloadBtn.hidden = true;

  try {
    await abortableInvoke("download_model", { size }, controller.signal);
    if (controller.signal.aborted) return;
    statusText.textContent = "Model ready";
    statusText.className = "ready";
  } catch (error) {
    if (controller.signal.aborted) return;
    statusText.textContent = `Download failed: ${error}`;
    statusText.className = "error-text";
    downloadBtn.hidden = false;
  } finally {
    if (appState.downloadController === controller) {
      appState.downloadController = null;
    }
  }
}

function abortableInvoke(command, args, signal) {
  if (signal.aborted) {
    return Promise.reject(new DOMException("Aborted", "AbortError"));
  }

  return Promise.race([
    invoke(command, args),
    new Promise((_, reject) => {
      signal.addEventListener(
        "abort",
        () => reject(new DOMException("Aborted", "AbortError")),
        { once: true },
      );
    }),
  ]);
}

function readSettingsConfig() {
  const micSelect = document.getElementById("mic-select");
  const maxRecordSeconds = Number.parseInt(
    document.getElementById("max-record-seconds").value,
    10,
  );
  const transcriptionLanguages = readTranscriptionLanguages();
  if (
    !transcriptionLanguages.auto_detect
    && !transcriptionLanguages.selected_languages.length
  ) {
    throw new Error("Select at least one language or turn on auto-detect.");
  }

  return {
    ...appState.config,
    mic_device: micSelect.value || null,
    whisper_engine: document.getElementById("whisper-engine").value,
    whisper_model_size: document.getElementById("whisper-model").value,
    transcription_languages: transcriptionLanguages,
    privacy_mode: {
      enabled: document.getElementById("privacy-mode-enabled").checked,
    },
    local_data_storage: document.getElementById("local-data-storage").value,
    focus_mode: readFocusModeConfig(),
    cleanup_level: document.getElementById("cleanup-level").value,
    personal_dictionary: parseDictionary(
      document.getElementById("personal-dictionary").value,
    ),
    starred_dictionary: parseDictionary(
      document.getElementById("starred-dictionary").value,
    ),
    auto_dictionary: {
      enabled: document.getElementById("auto-dictionary-enabled").checked,
      terms: parseDictionary(document.getElementById("auto-dictionary-terms").value),
    },
    replacement_rules: parseReplacementRules(
      document.getElementById("replacement-rules").value,
    ),
    snippets: parseSnippets(document.getElementById("snippets").value),
    press_enter_enabled: document.getElementById("press-enter-enabled").checked,
    command_mode: {
      enabled: document.getElementById("command-mode-enabled").checked,
    },
    hands_free: {
      enabled: document.getElementById("hands-free-enabled").checked,
    },
    transforms: {
      enabled: document.getElementById("transforms-enabled").checked,
      rules: parseTransformRules(
        document.getElementById("transform-rules").value,
        appState.config?.transforms?.rules || [],
      ),
    },
    auto_style_category: document.getElementById("auto-style-category").checked,
    file_tagging: {
      enabled: document.getElementById("file-tagging-enabled").checked,
      files: parseDictionary(document.getElementById("file-tagging-files").value),
    },
    variable_recognition: {
      enabled: document.getElementById("variable-recognition-enabled").checked,
      symbols: parseDictionary(
        document.getElementById("variable-recognition-symbols").value,
      ),
    },
    style_category: document.getElementById("style-category").value,
    flow_styles: {
      personal: document.getElementById("style-personal").value,
      work: document.getElementById("style-work").value,
      email: document.getElementById("style-email").value,
      other: document.getElementById("style-other").value,
    },
    max_record_seconds: Number.isFinite(maxRecordSeconds)
      ? Math.min(1200, Math.max(1, maxRecordSeconds))
      : 1200,
    groq_api_key: document.getElementById("groq-api-key").value || null,
  };
}

async function saveSettings() {
  let config;
  try {
    config = readSettingsConfig();
  } catch (error) {
    renderError(error.message || String(error));
    return;
  }

  try {
    await invoke("save_config_cmd", { config });
    appState.config = config;
    await loadUsageStats();
    await loadTranscriptHistory();
    const btn = document.getElementById("save-btn");
    btn.textContent = "Saved";
    setTimeout(() => {
      btn.textContent = "Save Settings";
    }, 1500);
  } catch (error) {
    renderError(`Failed to save: ${error}`);
  }
}

async function importDictionaryCsv() {
  const textarea = document.getElementById("dictionary-import-csv");
  const importState = document.getElementById("dictionary-import-state");
  const csv = textarea.value.trim();

  if (!csv) {
    importState.textContent = "Paste CSV rows before importing.";
    return;
  }

  try {
    const currentFormConfig = readSettingsConfig();
    await invoke("save_config_cmd", { config: currentFormConfig });
    appState.config = currentFormConfig;

    importState.textContent = "Importing...";
    const report = await invoke("import_dictionary_csv_cmd", { csv });
    textarea.value = "";
    await loadConfig(appState);
    importState.textContent = formatDictionaryImportReport(report);
  } catch (error) {
    renderError(`Dictionary import failed: ${error}`);
    importState.textContent = "Import failed.";
  }
}

async function installStatusListener(state) {
  state.unlistenStatus = await listen("typr://status", (event) => {
    applyStatus(event.payload);
    applyFlowNoticeStatus(event.payload);
  });
  state.unlistenMetrics = await listen("typr://metrics", () => {
    loadUsageStats().catch((error) => {
      renderError(`Could not refresh usage stats: ${error}`);
    });
  });
  state.unlistenScratchpadOpen = await listen("typr://open_scratchpad", (event) => {
    const payload = normalizeScratchpadOpenPayload(event.payload);
    if (payload.scratchpad?.notes) {
      renderScratchpad(payload.scratchpad);
    }
    if (payload.apply_open_last_pinned) {
      activateLastPinnedNoteIfConfigured();
    }
    openScratchpadSection();
  });
  state.unlistenScratchpadInsert = await listen(
    "typr://scratchpad_insert_text",
    (event) => {
      insertScratchpadDictationFromShortcut(event.payload);
    },
  );
  state.unlistenTransformDiff = await listen("typr://transform_diff", (event) => {
    toggleTransformDiff(event.payload);
  });
  state.unlistenFlowBarOpenMicrophone = await listen(
    "typr://flowbar_open_microphone_picker",
    () => {
      if (!isFlowBarSurface) return;
      void openFlowBarPanel("microphone");
    },
  );
}

function normalizeScratchpadOpenPayload(payload) {
  if (payload?.scratchpad || typeof payload?.apply_open_last_pinned === "boolean") {
    return {
      scratchpad: payload.scratchpad,
      apply_open_last_pinned: payload.apply_open_last_pinned === true,
    };
  }

  return {
    scratchpad: payload,
    apply_open_last_pinned: false,
  };
}

function applyStatus(status) {
  applyFlowBarStatus(status);

  if (typeof status === "string") {
    const label =
      status === "recording_truncated"
        ? "Limit Reached"
        : status === "recording_silent"
          ? "No Sound"
          : titleCase(status);
    statusEl.textContent = label;
    statusEl.className = `status ${status}`;
    return;
  }

  if (status?.error !== undefined) {
    statusEl.textContent = "Error";
    statusEl.className = "status error";
    const message = String(status.error);
    if (message.toLowerCase().includes("accessibility")) {
      accessibilityNotice.hidden = false;
      document.getElementById("accessibility-message").textContent = message;
    }
    return;
  }

  if (status?.notice !== undefined) {
    statusEl.textContent = String(status.notice);
    statusEl.className = "status notice";
  }
}

function applyFlowBarStatus(status) {
  const surfaceEl = document.getElementById("flowbar-surface");
  if (!surfaceEl) return;

  let state = "idle";
  let label = "Ready";
  let hint = "Click to dictate";

  if (typeof status === "string") {
    state = status;
    label =
      status === "recording_truncated"
        ? "Limit Reached"
        : status === "recording_silent"
          ? "Listening"
          : titleCase(status);
    hint =
      status === "recording"
        ? "Listening"
        : status === "recording_silent"
          ? "No sound detected"
        : status === "transcribing"
          ? "Cleaning up"
          : "Click to dictate";
  } else if (status?.error !== undefined) {
    state = "error";
    label = "Needs attention";
    hint = String(status.error);
  } else if (status?.notice !== undefined) {
    const notice = String(status.notice);
    if (notice.startsWith("Polishing ")) {
      state = "transcribing";
      label = "Polishing";
      hint = notice;
    } else if (notice.startsWith("Transforming:")) {
      state = "transcribing";
      label = "Transforming";
      hint = notice.replace(/^Transforming:\s*/, "");
    } else if (notice.startsWith("Polished!")) {
      state = "notice";
      label = "Polished!";
      hint = "See what's changed";
      setFlowBarPolishReady(false, 0);
    } else if (notice.startsWith("Transformed!")) {
      state = "notice";
      label = "Transformed!";
      hint = "See what's changed";
      setFlowBarPolishReady(false, 0);
    } else {
      state = "notice";
      label = "Notice";
      hint = notice;
    }
  }

  surfaceEl.dataset.state = state;
  document.getElementById("flowbar-status").textContent = label;
  document.getElementById("flowbar-hint").textContent = hint;

  if ((isRecordingFlowBarState(state) || state === "transcribing") && appState.flowBarOpenPanel) {
    void closeFlowBarPanels();
  }

  if (status === "done") {
    startFlowBarPolishReadinessWindow();
  } else if (isRecordingFlowBarState(state) || state === "transcribing" || state === "error") {
    setFlowBarPolishReady(false, 0);
  }
}

function applyFlowNoticeStatus(status) {
  if (!isFlowNoticeSurface) return;

  const notice = flowNoticeFromStatus(status);
  if (!notice) {
    if (
      status === "recording" ||
      status === "recording_silent" ||
      status === "transcribing" ||
      status === "idle"
    ) {
      hideFlowNotice();
    }
    return;
  }

  showFlowNotice(notice);
}

function flowNoticeFromStatus(status) {
  if (typeof status === "string") {
    if (status === "recording_truncated") {
      return {
        kind: "warning",
        title: "Limit reached",
        message: "Dictation stopped at the recording limit.",
        action: "dismiss",
        actionLabel: "Dismiss",
      };
    }
    return null;
  }

  if (status?.error !== undefined) {
    const message = String(status.error);
    if (message.includes("Retry or download audio from History")) {
      return {
        kind: "error",
        title: message.startsWith("We couldn't hear") ? "We couldn't hear you" : "Retry available",
        message,
        action: message.startsWith("We couldn't hear") ? "microphone_picker" : "settings",
        actionLabel: message.startsWith("We couldn't hear") ? "Select microphone" : "History",
      };
    }

    return {
      kind: "error",
      title: "Needs attention",
      message,
      action: message.toLowerCase().includes("accessibility")
        ? "accessibility_settings"
        : "settings",
      actionLabel: message.toLowerCase().includes("accessibility")
        ? "Open"
        : "Settings",
    };
  }

  if (status?.notice !== undefined) {
    const message = String(status.notice);
    if (message === "No microphone detected") {
      return {
        kind: "error",
        title: "No microphone detected",
        message: "Typr cannot find an input device.",
        action: "open_sound_settings",
        actionLabel: "Open Sound Settings",
        dismissMs: 60000,
      };
    }

    if (message === "Selected microphone is unavailable") {
      return {
        kind: "error",
        title: "Selected microphone unavailable",
        message: "Choose a different microphone to keep dictating.",
        action: "microphone_picker",
        actionLabel: "Choose Microphone",
        dismissMs: 60000,
      };
    }

    if (message === "Microphone unavailable" || message === "Microphone error") {
      return {
        kind: "error",
        title: message,
        message:
          message === "Microphone unavailable"
            ? "Another app may be using the mic, or the audio system needs a reset."
            : "Typr could not access the microphone.",
        action: "microphone_troubleshooting",
        actionLabel: "Troubleshoot",
        dismissMs: 60000,
      };
    }

    if (message === "No audio received") {
      return {
        kind: "warning",
        title: "No audio received",
        message: "Typr is listening, but the waveform is flat.",
        action: "dismiss",
        actionLabel: "Dismiss",
        dismissMs: 6000,
      };
    }

    if (message === "Microphone is not working") {
      return {
        kind: "warning",
        title: "Microphone is not working",
        message: "No audio has been detected.",
        action: "microphone_picker",
        actionLabel: "Select microphone",
        dismissMs: 60000,
      };
    }

    if (message === "Focus Mode on" || message === "Focus Mode off") {
      return {
        kind: "notice",
        title: message,
        message:
          message === "Focus Mode on"
            ? "Blocking configured apps and URLs."
            : "Blocking stopped.",
        action: "dismiss",
        actionLabel: "Dismiss",
        dismissMs: 3000,
      };
    }

    if (message.startsWith("Blocking ")) {
      return {
        kind: "warning",
        title: "You're in a Flow state",
        message,
        action: "dismiss",
        actionLabel: "Dismiss",
        dismissMs: 6000,
      };
    }

    if (message.startsWith("Polishing ") || message.startsWith("Transforming:")) {
      return null;
    }

    if (message.startsWith("Polished!") || message.startsWith("Transformed!")) {
      return {
        kind: "success",
        title: message.startsWith("Polished!") ? "Polished" : "Transformed",
        message: "See what's changed.",
        action: "transform_diff",
        actionLabel: "View",
      };
    }

    return {
      kind: "notice",
      title: "Typr",
      message,
      action: "dismiss",
      actionLabel: "Dismiss",
    };
  }

  return null;
}

async function showFlowNotice(notice) {
  const surface = document.getElementById("flow-notice-surface");
  if (!surface) return;

  clearTimeout(appState.flowNoticeTimer);
  appState.flowNoticeAction = notice.action || "dismiss";
  appState.flowNoticeRemainingMs = notice.dismissMs || FLOW_NOTICE_AUTO_DISMISS_MS;
  appState.flowNoticeStartedAt = Date.now();

  surface.dataset.kind = notice.kind || "notice";
  surface.hidden = false;
  document.getElementById("flow-notice-title").textContent = notice.title;
  document.getElementById("flow-notice-message").textContent = notice.message;
  document.getElementById("flow-notice-action-btn").textContent =
    notice.actionLabel || "Open";

  try {
    await positionFlowNotice(appState.config?.flow_bar || defaultFlowBarConfig());
    await getCurrentWindow().show();
    armFlowNoticeTimer(appState.flowNoticeRemainingMs);
  } catch (error) {
    renderError(`Could not show Flow notification: ${error}`);
  }
}

function armFlowNoticeTimer(delayMs) {
  clearTimeout(appState.flowNoticeTimer);
  appState.flowNoticeStartedAt = Date.now();
  appState.flowNoticeRemainingMs = delayMs;
  appState.flowNoticeTimer = setTimeout(() => {
    hideFlowNotice();
  }, delayMs);
}

function pauseFlowNoticeTimer() {
  if (!isFlowNoticeSurface || !appState.flowNoticeTimer) return;

  clearTimeout(appState.flowNoticeTimer);
  appState.flowNoticeTimer = null;
  appState.flowNoticeRemainingMs = Math.max(
    1500,
    appState.flowNoticeRemainingMs - (Date.now() - appState.flowNoticeStartedAt),
  );
}

function resumeFlowNoticeTimer() {
  if (!isFlowNoticeSurface || document.getElementById("flow-notice-surface").hidden) return;
  armFlowNoticeTimer(appState.flowNoticeRemainingMs);
}

async function hideFlowNotice() {
  if (!isFlowNoticeSurface) return;

  clearTimeout(appState.flowNoticeTimer);
  appState.flowNoticeTimer = null;
  document.getElementById("flow-notice-surface").hidden = true;
  try {
    await getCurrentWindow().hide();
  } catch (_error) {
    // The notification may already be hidden during shutdown.
  }
}

async function activateFlowNotice() {
  const action = appState.flowNoticeAction || "dismiss";
  await hideFlowNotice();

  if (action === "dismiss") return;

  try {
    await invoke("flow_notice_action", { action });
  } catch (error) {
    renderError(`Could not run notification action: ${error}`);
  }
}

async function positionFlowNotice(flowBarConfig = defaultFlowBarConfig()) {
  if (!isFlowNoticeSurface) return;

  const window = getCurrentWindow();
  const monitor =
    Number.isFinite(flowBarConfig?.x) && Number.isFinite(flowBarConfig?.y)
      ? (await monitorFromPoint(flowBarConfig.x, flowBarConfig.y)) || (await primaryMonitor())
      : (await currentMonitor()) || (await primaryMonitor());
  if (!monitor) return;

  const work = flowBarWorkArea(monitor);
  const dock = normalizeFlowBarDock(flowBarConfig?.dock);
  const savedX = Number.isFinite(flowBarConfig?.x) ? flowBarConfig.x : null;
  const savedY = Number.isFinite(flowBarConfig?.y) ? flowBarConfig.y : null;
  const centerX = work.x + Math.round((work.width - FLOW_NOTICE_WIDTH) / 2);

  let x = centerX;
  let y = work.y + work.height - FLOW_NOTICE_HEIGHT - 110;

  if (dock === "left") {
    x = work.x + 28;
    y = clamp(
      savedY ?? work.y + Math.round((work.height - FLOW_NOTICE_HEIGHT) / 2),
      work.y + FLOWBAR_DOCK_MARGIN,
      work.y + work.height - FLOW_NOTICE_HEIGHT - FLOWBAR_DOCK_MARGIN,
    );
  } else if (dock === "right") {
    x = work.x + work.width - FLOW_NOTICE_WIDTH - 28;
    y = clamp(
      savedY ?? work.y + Math.round((work.height - FLOW_NOTICE_HEIGHT) / 2),
      work.y + FLOWBAR_DOCK_MARGIN,
      work.y + work.height - FLOW_NOTICE_HEIGHT - FLOWBAR_DOCK_MARGIN,
    );
  } else if (dock === "top") {
    x = clamp(
      savedX ?? centerX,
      work.x + FLOWBAR_DOCK_MARGIN,
      work.x + work.width - FLOW_NOTICE_WIDTH - FLOWBAR_DOCK_MARGIN,
    );
    y = work.y + 98;
  } else if (dock === "floating") {
    x = clamp(
      savedX ?? centerX,
      work.x + FLOWBAR_DOCK_MARGIN,
      work.x + work.width - FLOW_NOTICE_WIDTH - FLOWBAR_DOCK_MARGIN,
    );
    y = clamp(
      (savedY ?? y) - FLOW_NOTICE_HEIGHT - 12,
      work.y + FLOWBAR_DOCK_MARGIN,
      work.y + work.height - FLOW_NOTICE_HEIGHT - FLOWBAR_DOCK_MARGIN,
    );
  } else {
    x = clamp(
      savedX ?? centerX,
      work.x + FLOWBAR_DOCK_MARGIN,
      work.x + work.width - FLOW_NOTICE_WIDTH - FLOWBAR_DOCK_MARGIN,
    );
    y = work.y + work.height - FLOW_NOTICE_HEIGHT - 110;
  }

  await window.setPosition(new PhysicalPosition(Math.round(x), Math.round(y)));
}

function startFlowBarPolishReadinessWindow() {
  if (!isFlowBarSurface || appState.config?.transforms?.enabled === false) return;

  appState.flowBarPolishReadyUntil = Date.now() + FLOWBAR_POLISH_READY_WINDOW_MS;
  setFlowBarPolishReady(false, 0);
  queueFlowBarPolishProbe(350);
}

function queueFlowBarPolishProbe(delay = 0) {
  clearTimeout(appState.flowBarPolishProbeTimer);
  if (!isFlowBarSurface) return;
  if (Date.now() > appState.flowBarPolishReadyUntil) return;
  if (flowBarIsBusy()) return;

  appState.flowBarPolishProbeTimer = setTimeout(() => {
    void probeFlowBarPolishAvailability();
  }, delay);
}

async function probeFlowBarPolishAvailability() {
  if (!isFlowBarSurface) return;
  if (Date.now() > appState.flowBarPolishReadyUntil) {
    setFlowBarPolishReady(false, 0);
    return;
  }
  if (flowBarIsBusy() || appState.config?.transforms?.enabled === false) return;

  try {
    const availability = await invoke("flow_bar_probe_polish_availability");
    setFlowBarPolishReady(availability.available === true, availability.word_count || 0);
  } catch (_error) {
    setFlowBarPolishReady(false, 0);
  }

  if (Date.now() <= appState.flowBarPolishReadyUntil) {
    queueFlowBarPolishProbe(FLOWBAR_POLISH_PROBE_INTERVAL_MS);
  }
}

function setFlowBarPolishReady(ready, wordCount) {
  appState.flowBarPolishReady = ready;
  appState.flowBarPolishWordCount = wordCount;

  const surfaceEl = document.getElementById("flowbar-surface");
  const polishBtn = document.getElementById("flowbar-polish-btn");
  if (!surfaceEl || !polishBtn) return;

  surfaceEl.dataset.polishReady = ready ? "true" : "false";
  const baseShortcut = primaryTransformShortcut(appState.config);
  setFlowBarTitle(
    polishBtn,
    ready
      ? `Polish ${wordCount} highlighted ${wordCount === 1 ? "word" : "words"}`
      : "Polish",
    baseShortcut,
  );
}

function titleCase(value) {
  return value
    .split("_")
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}

function renderError(message) {
  const errorEl = document.getElementById("error-message");
  errorEl.textContent = message;
  errorEl.hidden = false;
}

function toggleTransformDiff(diff) {
  const section = document.getElementById("transform-diff-section");
  if (!diff?.original_text && !diff?.transformed_text) return;

  if (!section.hidden) {
    section.hidden = true;
    return;
  }

  renderTransformDiff(diff);
  section.hidden = false;
  section.scrollIntoView({ block: "start", behavior: "smooth" });
}

function renderTransformDiff(diff) {
  document.getElementById("transform-diff-rule").textContent =
    diff.rule_name ? `Transform: ${diff.rule_name}` : "Transform";
  document.getElementById("transform-diff-before").textContent = diff.original_text || "";
  document.getElementById("transform-diff-after").textContent = diff.transformed_text || "";
}

function closeTransformDiff() {
  document.getElementById("transform-diff-section").hidden = true;
}

async function loadUsageStats() {
  const grid = document.getElementById("usage-grid");
  if (!grid) return;

  try {
    const stats = await invoke("get_usage_stats_cmd");
    appState.usageStats = stats;
    renderUsageStats(stats);
  } catch (error) {
    grid.replaceChildren();
    const item = document.createElement("p");
    item.className = "help-text";
    item.textContent = `Could not load usage: ${error}`;
    grid.appendChild(item);
  }
}

function renderUsageStats(stats) {
  const grid = document.getElementById("usage-grid");
  grid.replaceChildren(
    usageTile("Total Words", formatNumber(stats.total_words || 0)),
    usageTile("Words/Min", formatNumber(stats.average_wpm || 0)),
    usageTile("Streak", `${stats.current_streak_days || 0}d`),
    usageTile("Dictations", formatNumber(stats.dictation_count || 0)),
  );
  renderUsageCategories(stats.category_breakdown || []);
  renderVoiceProfileProgress(stats);
}

function usageTile(label, value) {
  const item = document.createElement("div");
  item.className = "usage-tile";
  const labelEl = document.createElement("span");
  labelEl.textContent = label;
  const valueEl = document.createElement("strong");
  valueEl.textContent = value;
  item.append(labelEl, valueEl);
  return item;
}

function renderUsageCategories(categories) {
  const container = document.getElementById("usage-categories");
  container.replaceChildren();

  if (!categories.length) {
    const empty = document.createElement("p");
    empty.className = "history-empty";
    empty.textContent = "No app category usage yet.";
    container.appendChild(empty);
    return;
  }

  const maxWords = Math.max(...categories.map((category) => category.word_count || 0), 1);
  for (const category of categories) {
    const row = document.createElement("div");
    row.className = "usage-category";
    const label = document.createElement("span");
    label.textContent = styleCategoryLabel(category.category);
    const bar = document.createElement("div");
    bar.className = "usage-bar";
    const fill = document.createElement("div");
    fill.className = "usage-bar-fill";
    fill.style.width = `${Math.max(6, ((category.word_count || 0) / maxWords) * 100)}%`;
    bar.appendChild(fill);
    const value = document.createElement("strong");
    value.textContent = `${formatNumber(category.word_count || 0)} words`;
    row.append(label, bar, value);
    container.appendChild(row);
  }
}

function renderVoiceProfileProgress(stats) {
  const profile = document.getElementById("usage-voice-profile");
  profile.replaceChildren();

  if (!stats.voice_profile_available) {
    const message = document.createElement("p");
    message.className = "help-text";
    message.textContent =
      "Voice Profile is unavailable while transcript history is not stored locally.";
    profile.appendChild(message);
    return;
  }

  if (!stats.voice_profile_unlocked || !stats.voice_profile) {
    const message = document.createElement("p");
    message.className = "help-text";
    message.textContent = `${formatNumber(
      stats.voice_profile_words_remaining || 0,
    )} locally stored words until Voice Profile unlock.`;
    profile.appendChild(message);
    return;
  }

  const voiceProfile = stats.voice_profile;
  const header = document.createElement("div");
  header.className = "voice-profile-header";
  const title = document.createElement("div");
  title.className = "voice-profile-title";
  const persona = document.createElement("strong");
  persona.textContent = voiceProfile.persona_label || "Voice Profile";
  const superlative = document.createElement("span");
  superlative.textContent = voiceProfile.superlative || "Profile ready";
  title.append(persona, superlative);

  const copyButton = document.createElement("button");
  copyButton.type = "button";
  copyButton.className = "secondary-btn";
  copyButton.textContent = "Copy Share Card";
  copyButton.addEventListener("click", () => copyVoiceProfileShareCard(voiceProfile.share_card));
  header.append(title, copyButton);

  const metrics = document.createElement("div");
  metrics.className = "voice-profile-metrics";
  metrics.append(
    usageTile("Peak Time", voiceProfile.peak_hour_label || "Gathering"),
    usageTile(
      "Catchphrase",
      voiceProfile.catch_phrases?.[0]?.value || "Gathering",
    ),
  );

  const lists = document.createElement("div");
  lists.className = "voice-profile-lists";
  lists.append(
    voiceProfileTermList("Top Words", voiceProfile.top_words || []),
    voiceProfileTermList("Catch Phrases", voiceProfile.catch_phrases || []),
    voiceProfileTermList("Corrected Terms", voiceProfile.corrected_terms || []),
  );

  const share = document.createElement("pre");
  share.className = "voice-profile-share";
  share.textContent = voiceProfile.share_card || "";

  profile.append(header, metrics, lists, share);
}

function voiceProfileTermList(label, terms) {
  const group = document.createElement("div");
  group.className = "voice-profile-list";
  const title = document.createElement("span");
  title.textContent = label;
  group.appendChild(title);

  const values = document.createElement("div");
  values.className = "voice-profile-pills";
  if (!terms.length) {
    const empty = document.createElement("em");
    empty.textContent = "Gathering";
    values.appendChild(empty);
  } else {
    for (const term of terms) {
      const pill = document.createElement("span");
      pill.className = "voice-profile-pill";
      pill.textContent = `${term.value} ${formatNumber(term.count || 0)}x`;
      values.appendChild(pill);
    }
  }

  group.appendChild(values);
  return group;
}

async function copyVoiceProfileShareCard(text) {
  try {
    await navigator.clipboard.writeText(text || "");
  } catch (error) {
    renderError(`Could not copy Voice Profile: ${error}`);
  }
}

function styleCategoryLabel(category) {
  const labels = {
    personal: "Personal Messages",
    work: "Work Messages",
    email: "Email",
    other: "Other Tasks",
  };
  return labels[category] || titleCase(String(category || "other"));
}

function formatNumber(value) {
  return new Intl.NumberFormat().format(Number(value || 0));
}

async function loadTranscriptHistory() {
  const list = document.getElementById("history-list");
  if (!list) return;

  try {
    const records = await invoke("get_transcript_history_cmd");
    appState.historyRecords = Array.isArray(records) ? records : [];
    renderTranscriptHistory(appState.historyRecords);
  } catch (error) {
    list.replaceChildren();
    const item = document.createElement("p");
    item.className = "help-text";
    item.textContent = `Could not load history: ${error}`;
    list.appendChild(item);
  }
}

function renderTranscriptHistory(records) {
  const list = document.getElementById("history-list");
  list.replaceChildren();

  if (!records.length) {
    const empty = document.createElement("p");
    empty.className = "history-empty";
    empty.textContent = "No saved transcripts.";
    list.appendChild(empty);
    return;
  }

  for (const record of records) {
    const item = document.createElement("article");
    item.className = "history-item";
    item.classList.toggle("recoverable", isHistoryRecordRecoverable(record));

    const meta = document.createElement("div");
    meta.className = "history-meta";
    const time = document.createElement("time");
    time.dateTime = new Date(record.created_at_ms || 0).toISOString();
    time.textContent = formatHistoryDate(record.created_at_ms);

    const actions = document.createElement("div");
    actions.className = "button-row";
    if (isHistoryRecordRecoverable(record)) {
      const recoverBtn = document.createElement("button");
      recoverBtn.className = "secondary-btn";
      recoverBtn.type = "button";
      recoverBtn.textContent = record.status === "failed" ? "Retry" : "Recover";
      recoverBtn.addEventListener("click", () => recoverHistoryItem(record.id));
      actions.appendChild(recoverBtn);
      const downloadBtn = document.createElement("button");
      downloadBtn.className = "secondary-btn";
      downloadBtn.type = "button";
      downloadBtn.textContent = "Download Audio";
      downloadBtn.addEventListener("click", () => downloadHistoryAudio(record.id));
      actions.appendChild(downloadBtn);
    } else if (record.status !== "dismissed" && record.status !== "failed") {
      const copyBtn = document.createElement("button");
      copyBtn.className = "secondary-btn";
      copyBtn.type = "button";
      copyBtn.textContent = "Copy";
      copyBtn.addEventListener("click", () => copyHistoryText(record.text || ""));
      actions.appendChild(copyBtn);
    }
    const deleteBtn = document.createElement("button");
    deleteBtn.className = "secondary-btn danger-btn";
    deleteBtn.type = "button";
    deleteBtn.textContent = "Delete";
    deleteBtn.addEventListener("click", () => deleteHistoryItem(record.id));
    actions.appendChild(deleteBtn);
    meta.append(time, actions);

    const text = document.createElement("p");
    text.className = "history-text";
    text.textContent = historyRecordText(record);

    item.append(meta, text);
    list.appendChild(item);
  }
}

function isHistoryRecordRecoverable(record) {
  return Boolean(
    record &&
      (record.status === "dismissed" || record.status === "failed") &&
      record.audio_path &&
      record.recoverable_until_ms,
  );
}

function historyRecordText(record) {
  if (record?.status === "failed") {
    return failedHistoryText(record);
  }
  if (record?.status === "dismissed") {
    return dismissedHistoryText(record);
  }
  return record?.text || "";
}

function dismissedHistoryText(record) {
  if (!isHistoryRecordRecoverable(record)) {
    return "This transcription was dismissed.";
  }
  const expiry = formatHistoryDate(record.recoverable_until_ms);
  return `This transcription was dismissed. Recover available until ${expiry}.`;
}

function failedHistoryText(record) {
  const reason = record.error_message || "The transcription failed.";
  if (!isHistoryRecordRecoverable(record)) {
    return `This transcription failed: ${reason}`;
  }
  const expiry = formatHistoryDate(record.recoverable_until_ms);
  return `This transcription failed: ${reason}. Retry available until ${expiry}.`;
}

function formatHistoryDate(timestampMs) {
  const timestamp = Number(timestampMs || 0);
  if (!Number.isFinite(timestamp) || timestamp <= 0) {
    return "Unknown time";
  }

  return new Date(timestamp).toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

async function copyHistoryText(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch (error) {
    renderError(`Could not copy transcript: ${error}`);
  }
}

async function deleteHistoryItem(id) {
  try {
    await invoke("delete_transcript_history_item_cmd", { id });
    await loadTranscriptHistory();
  } catch (error) {
    renderError(`Could not delete transcript: ${error}`);
  }
}

async function recoverHistoryItem(id) {
  try {
    await invoke("recover_transcript_history_item_cmd", { id });
    await loadTranscriptHistory();
    await loadUsageStats();
  } catch (error) {
    renderError(`Could not recover transcript: ${error}`);
  }
}

async function downloadHistoryAudio(id) {
  try {
    const path = await invoke("download_transcript_history_audio_cmd", { id });
    renderError(`Recovery audio downloaded to ${path}`);
  } catch (error) {
    renderError(`Could not download recovery audio: ${error}`);
  }
}

function defaultFocusMode() {
  return {
    enabled: false,
    shortcut: "Option+F",
    blocked_apps: [],
    blocked_urls: [],
  };
}

function normalizeFocusMode(focusMode = defaultFocusMode()) {
  return {
    enabled: focusMode.enabled === true,
    shortcut: normalizeOptionalShortcut(focusMode.shortcut || "Option+F"),
    blocked_apps: Array.isArray(focusMode.blocked_apps)
      ? focusMode.blocked_apps
          .map((app) => ({
            name: String(app?.name || "").trim(),
            bundle_id: normalizeOptionalShortcut(app?.bundle_id),
          }))
          .filter((app) => app.name)
      : [],
    blocked_urls: Array.isArray(focusMode.blocked_urls)
      ? focusMode.blocked_urls.map((url) => String(url || "").trim()).filter(Boolean)
      : [],
  };
}

function renderFocusMode(focusMode) {
  const normalized = normalizeFocusMode(focusMode);
  appState.focusModeDraft = normalized;
  document.getElementById("focus-mode-enabled").checked = normalized.enabled;
  document.getElementById("focus-mode-blocked-urls").value =
    normalized.blocked_urls.join("\n");
  renderFocusModeBlockedApps();
}

function readFocusModeConfig() {
  const draft = normalizeFocusMode(appState.focusModeDraft || defaultFocusMode());
  return {
    ...draft,
    enabled: document.getElementById("focus-mode-enabled").checked,
    blocked_urls: parseFocusBlockedUrls(
      document.getElementById("focus-mode-blocked-urls").value,
    ),
  };
}

function parseFocusBlockedUrls(value) {
  const urls = [];
  for (const line of String(value || "").split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    if (urls.includes(trimmed)) {
      throw new Error("URL already in blocked list.");
    }
    urls.push(trimmed);
  }
  return urls;
}

async function loadFocusModeStatus() {
  const stateEl = document.getElementById("focus-mode-state");
  try {
    const active = await invoke("get_focus_mode_active");
    stateEl.textContent = active
      ? "Focus Mode is on. Press Option+F to turn it off."
      : "Press Option+F to turn blocking on or off.";
  } catch (error) {
    stateEl.textContent = `Focus Mode status unavailable: ${error}`;
  }
}

async function loadFocusModeRunningApps() {
  const select = document.getElementById("focus-mode-running-apps");
  const stateEl = document.getElementById("focus-mode-state");
  try {
    const apps = await invoke("list_focus_mode_running_apps");
    appState.focusModeRunningApps = Array.isArray(apps) ? apps : [];
    renderFocusModeRunningApps();
  } catch (error) {
    appState.focusModeRunningApps = [];
    select.replaceChildren();
    const option = document.createElement("option");
    option.value = "";
    option.textContent = "Failed to load running apps";
    select.appendChild(option);
    stateEl.textContent = `Failed to load running apps: ${error}`;
  }
}

function renderFocusModeRunningApps() {
  const select = document.getElementById("focus-mode-running-apps");
  const blockedIds = new Set(
    (appState.focusModeDraft?.blocked_apps || []).map(focusAppIdentity),
  );
  const fragment = document.createDocumentFragment();
  for (const app of appState.focusModeRunningApps) {
    const normalized = normalizeFocusApp(app);
    if (!normalized.name) continue;
    const option = document.createElement("option");
    option.value = focusAppIdentity(normalized);
    option.textContent = normalized.bundle_id
      ? `${normalized.name} (${normalized.bundle_id})`
      : normalized.name;
    option.dataset.name = normalized.name;
    option.dataset.bundleId = normalized.bundle_id || "";
    if (blockedIds.has(option.value)) {
      option.textContent = `${option.textContent} - Added`;
      option.disabled = true;
    }
    fragment.appendChild(option);
  }
  if (!fragment.childNodes.length) {
    const option = document.createElement("option");
    option.value = "";
    option.textContent = "No running Dock apps found";
    fragment.appendChild(option);
  }
  select.replaceChildren(fragment);
}

function addSelectedFocusModeApp() {
  const select = document.getElementById("focus-mode-running-apps");
  const option = select.selectedOptions[0];
  if (!option?.value || option.disabled) return;
  const next = normalizeFocusMode(appState.focusModeDraft || defaultFocusMode());
  const app = normalizeFocusApp({
    name: option.dataset.name,
    bundle_id: option.dataset.bundleId || null,
  });
  if (!next.blocked_apps.some((blocked) => focusAppIdentity(blocked) === focusAppIdentity(app))) {
    next.blocked_apps.push(app);
  }
  appState.focusModeDraft = next;
  renderFocusModeBlockedApps();
  renderFocusModeRunningApps();
}

function removeFocusModeApp(identity) {
  const next = normalizeFocusMode(appState.focusModeDraft || defaultFocusMode());
  next.blocked_apps = next.blocked_apps.filter(
    (app) => focusAppIdentity(app) !== identity,
  );
  appState.focusModeDraft = next;
  renderFocusModeBlockedApps();
  renderFocusModeRunningApps();
}

function renderFocusModeBlockedApps() {
  const container = document.getElementById("focus-mode-blocked-apps");
  const apps = appState.focusModeDraft?.blocked_apps || [];
  if (!apps.length) {
    container.innerHTML = '<span class="help-text">No blocked apps yet.</span>';
    return;
  }
  const fragment = document.createDocumentFragment();
  for (const app of apps) {
    const normalized = normalizeFocusApp(app);
    const item = document.createElement("span");
    item.className = "focus-mode-app";
    const label = document.createElement("span");
    label.textContent = normalized.bundle_id
      ? `${normalized.name} (${normalized.bundle_id})`
      : normalized.name;
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = "Remove";
    remove.addEventListener("click", () => removeFocusModeApp(focusAppIdentity(normalized)));
    item.append(label, remove);
    fragment.appendChild(item);
  }
  container.replaceChildren(fragment);
}

async function toggleFocusModeNow() {
  try {
    const config = readSettingsConfig();
    await invoke("save_config_cmd", { config });
    appState.config = config;
    const active = await invoke("focus_mode_toggle");
    document.getElementById("focus-mode-state").textContent = active
      ? "Focus Mode is on. Press Option+F to turn it off."
      : "Focus Mode is off.";
  } catch (error) {
    renderError(`Focus Mode failed: ${error}`);
  }
}

function normalizeFocusApp(app) {
  return {
    name: String(app?.name || "").trim(),
    bundle_id: normalizeOptionalShortcut(app?.bundle_id),
  };
}

function focusAppIdentity(app) {
  return (app.bundle_id || app.name || "").trim().toLowerCase();
}

function defaultTranscriptionLanguages() {
  return {
    auto_detect: false,
    selected_languages: ["en-US"],
  };
}

function initializeLanguagePicker() {
  const select = document.getElementById("transcription-languages");
  const fragment = document.createDocumentFragment();

  for (const [value, englishName, nativeName] of FLOW_LANGUAGES) {
    const option = document.createElement("option");
    option.value = value;
    option.textContent =
      englishName === nativeName ? englishName : `${englishName} (${nativeName})`;
    option.dataset.search = `${englishName} ${nativeName} ${value}`.toLowerCase();
    fragment.appendChild(option);
  }

  select.replaceChildren(fragment);
}

function renderTranscriptionLanguages(languageConfig) {
  document.getElementById("language-auto-detect").checked =
    languageConfig.auto_detect === true;
  setSelectedOptions(
    document.getElementById("transcription-languages"),
    languageConfig.selected_languages || ["en"],
  );
  updateLanguageSelectState();
}

function readTranscriptionLanguages() {
  enforceLanguageExclusivity(document.getElementById("transcription-languages"));
  return {
    auto_detect: document.getElementById("language-auto-detect").checked,
    selected_languages: selectedOptions(document.getElementById("transcription-languages")),
  };
}

function selectedOptions(select) {
  return Array.from(select.selectedOptions).map((option) => option.value);
}

function setSelectedOptions(select, values) {
  const selected = new Set(
    (values || []).map((value) => LANGUAGE_VALUE_ALIASES[value] || value),
  );
  for (const option of select.options) {
    option.selected = selected.has(option.value);
  }
  enforceLanguageExclusivity(select);
}

function updateLanguageSelectState() {
  const autoDetect = document.getElementById("language-auto-detect").checked;
  document.getElementById("transcription-languages").disabled = autoDetect;
  document.getElementById("language-search").disabled = autoDetect;
  document.getElementById("language-search").placeholder = autoDetect
    ? "Auto-detect uses 100+ languages"
    : "Search 100+ languages";
}

function renderFlowBarControls(config = appState.config) {
  const surfaceEl = document.getElementById("flowbar-surface");
  const languageBtn = document.getElementById("flowbar-language-btn");
  const languageMenuBtn = document.getElementById("flowbar-language-menu-btn");
  const polishBtn = document.getElementById("flowbar-polish-btn");
  if (!surfaceEl || !languageBtn || !languageMenuBtn || !polishBtn || !config) return;

  const languageLabel = flowBarLanguageLabel(config);
  languageBtn.textContent = languageLabel;
  setFlowBarTitle(languageBtn, `Language: ${flowBarLanguageName(config)}`);
  setFlowBarTitle(languageMenuBtn, "Open language picker");
  polishBtn.hidden = config.transforms?.enabled === false;
  setFlowBarTitle(
    polishBtn,
    "Polish",
    primaryTransformShortcut(config),
  );
  setFlowBarTitle(
    document.getElementById("flowbar-start-btn"),
    "Start dictation",
    "Control+Option+Return",
  );
  setFlowBarTitle(
    document.getElementById("flowbar-stop-btn"),
    "Stop and paste",
    "Control+Option+Return",
  );
  setFlowBarTitle(document.getElementById("flowbar-cancel-btn"), "Cancel", "Esc");
  setFlowBarTitle(
    document.getElementById("flowbar-scratchpad-btn"),
    "Scratchpad",
    config.scratchpad?.shortcut,
  );
  surfaceEl.title = `Right-click to choose microphone: ${flowBarMicrophoneName(config)}`;
  setFlowBarPolishReady(appState.flowBarPolishReady, appState.flowBarPolishWordCount);
  renderFlowBarLanguageMenu(config);
  renderFlowBarMicrophoneMenu(config);
}

function setFlowBarTitle(element, label, shortcut = null) {
  if (!element) return;
  const title = shortcut ? `${label} (${shortcut})` : label;
  element.title = title;
  element.setAttribute("aria-label", title);
}

function primaryTransformShortcut(config = appState.config) {
  if (config?.transforms?.enabled === false) return null;
  return config?.transforms?.rules?.[0]?.shortcut || "Option+1";
}

function flowBarMicrophoneName(config = appState.config) {
  return config?.mic_device || "Auto-detect";
}

function flowBarLanguageLabel(config = appState.config) {
  const language = currentFlowBarLanguage(config);
  if (!language) return "Auto";

  return {
    "zh-Hans": "ZH-S",
    "zh-Hant": "ZH-T",
    "hi-Latn": "HING",
    "en-US": "EN-US",
    "en-GB": "EN-GB",
    "de-DE": "DE",
    "de-CH": "DE-CH",
  }[language] || language.toUpperCase();
}

function flowBarLanguageName(config = appState.config) {
  const language = currentFlowBarLanguage(config);
  if (!language) return "Auto-detect";

  const match = FLOW_LANGUAGES.find(([value]) => value === language);
  return match ? match[1] : language;
}

function currentFlowBarLanguage(config = appState.config) {
  const languageConfig = config?.transcription_languages || defaultTranscriptionLanguages();
  if (languageConfig.auto_detect) return null;

  const selected = languageConfig.selected_languages || [];
  return LANGUAGE_VALUE_ALIASES[selected[0]] || selected[0] || "en-US";
}

function nextFlowBarLanguageConfig(config = appState.config) {
  const languageConfig = config?.transcription_languages || defaultTranscriptionLanguages();
  const selected = languageConfig.selected_languages?.length
    ? languageConfig.selected_languages
    : ["en-US"];

  if (languageConfig.auto_detect) {
    const firstLanguage = LANGUAGE_VALUE_ALIASES[selected[0]] || selected[0] || "en-US";
    const knownLanguage = FLOW_LANGUAGES.some(([value]) => value === firstLanguage)
      ? firstLanguage
      : "en-US";

    return {
      auto_detect: false,
      selected_languages: [
        knownLanguage === FLOW_LANGUAGES[FLOW_LANGUAGES.length - 1][0]
          ? "en-US"
          : knownLanguage,
      ],
    };
  }

  const current = currentFlowBarLanguage(config);
  const currentIndex = FLOW_LANGUAGES.findIndex(([value]) => value === current);
  if (currentIndex < 0 || currentIndex >= FLOW_LANGUAGES.length - 1) {
    return {
      auto_detect: true,
      selected_languages: selected,
    };
  }

  return {
    auto_detect: false,
    selected_languages: [FLOW_LANGUAGES[currentIndex + 1][0]],
  };
}

function renderFlowBarLanguageMenu(config = appState.config) {
  const container = document.getElementById("flowbar-language-options");
  if (!container || !config) return;

  const query = document
    .getElementById("flowbar-language-filter")
    .value.trim()
    .toLowerCase();
  const current = currentFlowBarLanguage(config);
  const isAuto = (config.transcription_languages || {}).auto_detect === true;
  const fragment = document.createDocumentFragment();

  fragment.appendChild(
    flowBarOption({
      label: "Auto-detect",
      detail: "Use all supported languages",
      selected: isAuto,
      onClick: () => selectFlowBarLanguage(null),
    }),
  );

  for (const [value, englishName, nativeName] of FLOW_LANGUAGES) {
    const searchValue = `${value} ${englishName} ${nativeName}`.toLowerCase();
    if (query && !searchValue.includes(query)) continue;

    fragment.appendChild(
      flowBarOption({
        label: englishName,
        detail: nativeName === englishName ? value : `${nativeName} · ${value}`,
        selected: !isAuto && current === value,
        onClick: () => selectFlowBarLanguage(value),
      }),
    );
  }

  container.replaceChildren(fragment);
}

function renderFlowBarMicrophoneMenu(config = appState.config) {
  const container = document.getElementById("flowbar-mic-options");
  if (!container || !config) return;

  const fragment = document.createDocumentFragment();
  fragment.appendChild(
    flowBarOption({
      label: "Auto-detect",
      detail: "Use the system input",
      selected: !config.mic_device,
      onClick: () => selectFlowBarMicrophone(null),
    }),
  );

  if (!appState.microphones.length) {
    const empty = document.createElement("p");
    empty.className = "help-text";
    empty.textContent = "No microphones found.";
    fragment.appendChild(empty);
  }

  for (const mic of appState.microphones) {
    fragment.appendChild(
      flowBarOption({
        label: mic,
        detail: mic.toLowerCase().includes("airpods")
          ? "Bluetooth mic may start slowly"
          : "Input device",
        selected: config.mic_device === mic,
        onClick: () => selectFlowBarMicrophone(mic),
      }),
    );
  }

  container.replaceChildren(fragment);
}

function flowBarOption({ label, detail, selected, onClick }) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "flowbar-option";
  button.setAttribute("aria-selected", selected ? "true" : "false");

  const text = document.createElement("span");
  text.textContent = label;

  const meta = document.createElement("small");
  meta.textContent = detail;

  const check = document.createElement("span");
  check.className = "flowbar-option-check";
  check.textContent = selected ? "✓" : "";

  const copy = document.createElement("span");
  copy.append(text, meta);

  button.append(copy, check);
  button.addEventListener("click", onClick);
  return button;
}

async function toggleFlowBarPanel(panel) {
  if (appState.flowBarOpenPanel === panel) {
    await closeFlowBarPanels();
    return;
  }

  await openFlowBarPanel(panel);
}

async function openFlowBarPanel(panel) {
  if (!isFlowBarSurface) return;
  const state = flowBarState();
  if (flowBarIsBusy() && !(panel === "microphone" && state === "recording_silent")) {
    return;
  }

  if (panel === "microphone") {
    try {
      await loadMicrophones(appState);
    } catch (error) {
      renderError(`Could not refresh microphones: ${error}`);
    }
  }

  appState.flowBarOpenPanel = panel;
  document.getElementById("flowbar-surface").dataset.expanded = "true";
  document.getElementById("flowbar-language-menu").hidden = panel !== "language";
  document.getElementById("flowbar-mic-menu").hidden = panel !== "microphone";

  try {
    await invoke("flow_bar_set_expanded", { expanded: true });
    await applyFlowBarDock(appState.config?.flow_bar || defaultFlowBarConfig());
  } catch (error) {
    renderError(`Could not expand Flow Bar: ${error}`);
  }

  if (panel === "language") {
    renderFlowBarLanguageMenu();
    document.getElementById("flowbar-language-filter").focus();
  } else {
    renderFlowBarMicrophoneMenu();
  }
}

async function closeFlowBarPanels() {
  appState.flowBarOpenPanel = null;
  document.getElementById("flowbar-language-menu").hidden = true;
  document.getElementById("flowbar-mic-menu").hidden = true;
  document.getElementById("flowbar-surface").dataset.expanded = "false";
  document.getElementById("flowbar-language-filter").value = "";

  try {
    await invoke("flow_bar_set_expanded", { expanded: false });
    await applyFlowBarDock(appState.config?.flow_bar || defaultFlowBarConfig());
  } catch (error) {
    renderError(`Could not collapse Flow Bar: ${error}`);
  }
}

function flowBarIsBusy() {
  const state = flowBarState();
  return isRecordingFlowBarState(state) || state === "transcribing";
}

function flowBarState() {
  return document.getElementById("flowbar-surface")?.dataset.state;
}

function isRecordingFlowBarState(state) {
  return state === "recording" || state === "recording_silent";
}

async function selectFlowBarLanguage(language) {
  try {
    const currentLanguages =
      appState.config?.transcription_languages || defaultTranscriptionLanguages();
    const transcriptionLanguages = language
      ? {
          auto_detect: false,
          selected_languages: [language],
        }
      : {
          auto_detect: true,
          selected_languages: currentLanguages.selected_languages?.length
            ? currentLanguages.selected_languages
            : ["en-US"],
        };
    const config = await invoke("flow_bar_set_language", {
      transcriptionLanguages,
    });
    appState.config = config;
    renderTranscriptionLanguages(config.transcription_languages);
    renderFlowBarControls(config);
    applyFlowBarStatus({ notice: `Language: ${flowBarLanguageLabel(config)}` });
    await closeFlowBarPanels();
  } catch (error) {
    renderError(`Could not change language: ${error}`);
  }
}

async function selectFlowBarMicrophone(micDevice) {
  try {
    const config = await invoke("flow_bar_set_microphone", { micDevice });
    appState.config = config;
    document.getElementById("mic-select").value = config.mic_device || "";
    renderFlowBarControls(config);
    applyFlowBarStatus({ notice: `Microphone: ${flowBarMicrophoneName(config)}` });
    await closeFlowBarPanels();
  } catch (error) {
    renderError(`Could not change microphone: ${error}`);
  }
}

function filterLanguageOptions() {
  const select = document.getElementById("transcription-languages");
  const query = document.getElementById("language-search").value.trim().toLowerCase();

  for (const option of select.options) {
    const selected = option.selected;
    option.hidden = Boolean(query) && !selected && !option.dataset.search.includes(query);
  }
}

function enforceLanguageExclusivity(select) {
  for (const group of LANGUAGE_EXCLUSIVE_GROUPS) {
    const selectedInGroup = Array.from(select.selectedOptions)
      .map((option) => option.value)
      .filter((value) => group.includes(value));
    if (selectedInGroup.length <= 1) continue;

    const keep = selectedInGroup[selectedInGroup.length - 1];
    for (const value of group) {
      const option = select.querySelector(`option[value="${value}"]`);
      if (option) option.selected = value === keep;
    }
  }
}

function defaultFlowBarConfig() {
  return {
    dock: "bottom",
    x: null,
    y: null,
  };
}

async function dragFlowBar(event) {
  if (!isFlowBarSurface || appState.flowBarDragging || !isFlowBarDragEvent(event)) {
    return;
  }

  event.preventDefault();
  appState.flowBarDragging = true;
  const surfaceEl = document.getElementById("flowbar-surface");
  surfaceEl.dataset.dragging = "true";

  const window = getCurrentWindow();
  const pointerId = event.pointerId;
  const startScreenX = event.screenX;
  const startScreenY = event.screenY;
  let startPosition = null;
  let latestPosition = null;
  let movePending = false;
  let movePromise = Promise.resolve();
  let didMove = false;
  let lastMove = null;
  let cleanup = () => {};

  try {
    const applyPointerMove = ({ screenX, screenY }) => {
      if (!startPosition) return;

      didMove = true;
      latestPosition = {
        x: Math.round(startPosition.x + screenX - startScreenX),
        y: Math.round(startPosition.y + screenY - startScreenY),
      };

      if (movePending) return;
      movePending = true;
      movePromise = window
        .setPosition(new PhysicalPosition(latestPosition.x, latestPosition.y))
        .catch((error) => {
          renderError(`Could not move Flow Bar: ${error}`);
        })
        .finally(() => {
          movePending = false;
        });
    };

    const queueMove = (moveEvent) => {
      if (moveEvent.pointerId !== pointerId) return;
      moveEvent.preventDefault();
      lastMove = { screenX: moveEvent.screenX, screenY: moveEvent.screenY };
      applyPointerMove(lastMove);
    };

    let startPositionPromise = null;
    const dragFinished = new Promise((resolve, reject) => {
      const finishDrag = (finishEvent) => {
        if (finishEvent.pointerId !== pointerId) return;
        finishEvent.preventDefault();
        cleanup();

        (async () => {
          await startPositionPromise;
          if (lastMove) applyPointerMove(lastMove);
          await movePromise;
          if (latestPosition && didMove) {
            await window.setPosition(new PhysicalPosition(latestPosition.x, latestPosition.y));
            await snapFlowBarAfterDrag();
          }
        })()
          .then(resolve)
          .catch(reject);
      };

      cleanup = () => {
        document.removeEventListener("pointermove", queueMove, true);
        document.removeEventListener("pointerup", finishDrag, true);
        document.removeEventListener("pointercancel", finishDrag, true);
        try {
          surfaceEl.releasePointerCapture?.(pointerId);
        } catch (_error) {
          // The pointer may already be released when the drag ends outside the handle.
        }
      };

      document.addEventListener("pointermove", queueMove, true);
      document.addEventListener("pointerup", finishDrag, true);
      document.addEventListener("pointercancel", finishDrag, true);
    });

    startPositionPromise = window.outerPosition().then((position) => {
      startPosition = { x: position.x, y: position.y };
      latestPosition = { x: position.x, y: position.y };
      try {
        surfaceEl.setPointerCapture?.(pointerId);
      } catch (_error) {
        // Document-level listeners keep the drag working without pointer capture.
      }
      if (lastMove) applyPointerMove(lastMove);
    });

    await startPositionPromise;
    await dragFinished;
  } catch (error) {
    renderError(`Could not move Flow Bar: ${error}`);
  } finally {
    cleanup();
    appState.flowBarDragging = false;
    surfaceEl.dataset.dragging = "false";
  }
}

function isFlowBarDragEvent(event) {
  if (event.button !== 0 || appState.flowBarOpenPanel) return false;
  const target = event.target;
  if (!(target instanceof Element)) return false;
  return Boolean(
    target.closest("[data-flowbar-drag-handle], .flowbar-copy, .flowbar-activity") ||
      target === document.getElementById("flowbar-surface"),
  );
}

async function applyFlowBarDock(flowBarConfig = defaultFlowBarConfig()) {
  if (!isFlowBarSurface) return;

  const window = getCurrentWindow();
  const monitor = await currentMonitor().then((value) => value || primaryMonitor());
  if (!monitor) return;

  const size = await window.outerSize();
  const current = await window.outerPosition().catch(() => null);
  const position = dockedFlowBarPosition(
    normalizeFlowBarDock(flowBarConfig.dock),
    flowBarConfig,
    monitor,
    size,
    current,
  );
  await window.setPosition(new PhysicalPosition(position.x, position.y));
  renderFlowBarDockState(flowBarConfig.dock || "bottom");
}

async function snapFlowBarAfterDrag() {
  const window = getCurrentWindow();
  const size = await window.outerSize();
  const position = await window.outerPosition();
  const centerX = position.x + Math.round(size.width / 2);
  const centerY = position.y + Math.round(size.height / 2);
  const monitor = (await monitorFromPoint(centerX, centerY)) || (await currentMonitor());
  if (!monitor) return;

  const dock = nearestFlowBarDock(position, size, monitor);
  const nextFlowBar = {
    dock,
    x: Math.round(position.x),
    y: Math.round(position.y),
  };
  const nextPosition = dockedFlowBarPosition(dock, nextFlowBar, monitor, size, position);
  await window.setPosition(new PhysicalPosition(nextPosition.x, nextPosition.y));

  const config = await invoke("flow_bar_set_dock", {
    flowBar: {
      dock,
      x: Math.round(nextPosition.x),
      y: Math.round(nextPosition.y),
    },
  });
  appState.config = config;
  renderFlowBarDockState(dock);
}

function renderFlowBarDockState(dock) {
  const surface = document.getElementById("flowbar-surface");
  if (!surface) return;
  surface.dataset.dock = normalizeFlowBarDock(dock);
}

function normalizeFlowBarDock(dock) {
  return ["top", "bottom", "left", "right", "floating"].includes(dock)
    ? dock
    : "bottom";
}

function nearestFlowBarDock(position, size, monitor) {
  const work = flowBarWorkArea(monitor);
  const distances = [
    ["left", Math.abs(position.x - work.x)],
    ["right", Math.abs(work.x + work.width - (position.x + size.width))],
    ["top", Math.abs(position.y - work.y)],
    ["bottom", Math.abs(work.y + work.height - (position.y + size.height))],
  ];
  distances.sort((left, right) => left[1] - right[1]);

  return distances[0][1] <= FLOWBAR_DOCK_THRESHOLD ? distances[0][0] : "floating";
}

function dockedFlowBarPosition(dock, flowBarConfig, monitor, size, fallbackPosition) {
  const work = flowBarWorkArea(monitor);
  const savedX = Number.isFinite(flowBarConfig?.x) ? flowBarConfig.x : fallbackPosition?.x;
  const savedY = Number.isFinite(flowBarConfig?.y) ? flowBarConfig.y : fallbackPosition?.y;
  const centerX = work.x + Math.round((work.width - size.width) / 2);
  const centerY = work.y + Math.round((work.height - size.height) / 2);

  switch (dock) {
    case "left":
      return {
        x: work.x,
        y: clamp(savedY ?? centerY, work.y + FLOWBAR_DOCK_MARGIN, work.y + work.height - size.height - FLOWBAR_DOCK_MARGIN),
      };
    case "right":
      return {
        x: work.x + work.width - size.width,
        y: clamp(savedY ?? centerY, work.y + FLOWBAR_DOCK_MARGIN, work.y + work.height - size.height - FLOWBAR_DOCK_MARGIN),
      };
    case "top":
      return {
        x: clamp(savedX ?? centerX, work.x + FLOWBAR_DOCK_MARGIN, work.x + work.width - size.width - FLOWBAR_DOCK_MARGIN),
        y: work.y + FLOWBAR_DOCK_MARGIN,
      };
    case "floating":
      return {
        x: clamp(savedX ?? centerX, work.x + FLOWBAR_DOCK_MARGIN, work.x + work.width - size.width - FLOWBAR_DOCK_MARGIN),
        y: clamp(savedY ?? centerY, work.y + FLOWBAR_DOCK_MARGIN, work.y + work.height - size.height - FLOWBAR_DOCK_MARGIN),
      };
    case "bottom":
    default:
      return {
        x: clamp(savedX ?? centerX, work.x + FLOWBAR_DOCK_MARGIN, work.x + work.width - size.width - FLOWBAR_DOCK_MARGIN),
        y: work.y + work.height - size.height - FLOWBAR_DOCK_MARGIN,
      };
  }
}

function flowBarWorkArea(monitor) {
  const area = monitor.workArea || {
    position: monitor.position,
    size: monitor.size,
  };
  return {
    x: area.position.x,
    y: area.position.y,
    width: area.size.width,
    height: area.size.height,
  };
}

function clamp(value, min, max) {
  if (max < min) return min;
  return Math.min(Math.max(value, min), max);
}

function defaultScratchpad() {
  return {
    notes: [
      createEmptyScratchpadNote(0, "default", "Scratchpad"),
    ],
    tags: [],
    active_note_id: "default",
    read_mode: false,
    open_last_pinned_note: false,
    last_active_pinned_note_id: null,
    shortcut: null,
    last_shortcut: null,
    spotlight_indexing: true,
  };
}

function createEmptyScratchpadNote(timestamp = Date.now(), id = `note-${timestamp}`, title = "Untitled note") {
  return {
    id,
    title,
    body: "",
    bullet_tags: [],
    updated_at_ms: timestamp,
    archived: false,
    pinned: false,
  };
}

function normalizeScratchpadNote(note) {
  return {
    id: String(note?.id || `note-${Date.now()}`),
    title: String(note?.title || "Untitled note"),
    body: String(note?.body || ""),
    bullet_tags: normalizeScratchpadBulletTags(note?.bullet_tags, note?.body),
    updated_at_ms: Number(note?.updated_at_ms || 0),
    archived: Boolean(note?.archived),
    pinned: Boolean(note?.pinned),
  };
}

function normalizeScratchpadTags(tags) {
  const seen = new Set();
  return (Array.isArray(tags) ? tags : [])
    .map((tag) => ({
      id: String(tag?.id || "").trim(),
      name: normalizeScratchpadTagName(tag?.name),
    }))
    .filter((tag) => tag.id && tag.name)
    .filter((tag) => {
      const key = tag.id.toLowerCase();
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
}

function normalizeScratchpadTagName(name) {
  return String(name || "")
    .trim()
    .replace(/^#+/, "")
    .replace(/\s+/g, " ")
    .slice(0, 40);
}

function normalizeScratchpadBulletTags(bulletTags, body = "") {
  const lines = String(body || "").split(/\r?\n/);
  const maxLineIndex = lines.length - 1;
  const seen = new Set();
  return (Array.isArray(bulletTags) ? bulletTags : [])
    .map((item) => ({
      line_index: Number.parseInt(item?.line_index, 10),
      tag_ids: uniqueTagIds(item?.tag_ids),
    }))
    .filter((item) => Number.isInteger(item.line_index) && item.line_index >= 0)
    .filter((item) => item.line_index <= maxLineIndex && item.tag_ids.length)
    .filter((item) => isScratchpadBulletLine(lines[item.line_index] || ""))
    .filter((item) => {
      if (seen.has(item.line_index)) return false;
      seen.add(item.line_index);
      return true;
    });
}

function isScratchpadBulletLine(line) {
  return /^\s*[-*]\s+/.test(String(line || ""));
}

function uniqueTagIds(tagIds) {
  const seen = new Set();
  return (Array.isArray(tagIds) ? tagIds : [])
    .map((id) => String(id || "").trim())
    .filter(Boolean)
    .filter((id) => {
      const key = id.toLowerCase();
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
}

function sortScratchpadNotes(notes) {
  return [...notes].sort((left, right) => {
    if (left.pinned !== right.pinned) {
      return left.pinned ? -1 : 1;
    }
    return Number(right.updated_at_ms || 0) - Number(left.updated_at_ms || 0);
  });
}

function currentScratchpad() {
  const scratchpad = appState.config?.scratchpad || defaultScratchpad();
  const tags = normalizeScratchpadTags(scratchpad.tags);
  const validTagIds = new Set(tags.map((tag) => tag.id));
  const notes = (Array.isArray(scratchpad.notes) && scratchpad.notes.length
    ? scratchpad.notes
    : defaultScratchpad().notes
  )
    .map(normalizeScratchpadNote)
    .map((note) => ({
      ...note,
      bullet_tags: note.bullet_tags
        .map((entry) => ({
          ...entry,
          tag_ids: entry.tag_ids.filter((id) => validTagIds.has(id)),
        }))
        .filter((entry) => entry.tag_ids.length),
    }));
  const active =
    notes.find((note) => note.id === scratchpad.active_note_id && !note.archived) ||
    sortScratchpadNotes(notes.filter((note) => !note.archived))[0];

  if (!active) {
    const fallback = createEmptyScratchpadNote();
    notes.unshift(fallback);
    return {
      notes,
      tags,
      active_note_id: fallback.id,
      read_mode: false,
      open_last_pinned_note: Boolean(scratchpad.open_last_pinned_note),
      last_active_pinned_note_id: null,
      shortcut: normalizeOptionalShortcut(scratchpad.shortcut),
      last_shortcut: normalizeOptionalShortcut(scratchpad.last_shortcut),
      spotlight_indexing: scratchpadSpotlightIndexingEnabled(
        scratchpad.spotlight_indexing,
      ),
    };
  }

  return {
    notes,
    tags,
    active_note_id: active.id,
    read_mode: Boolean(scratchpad.read_mode),
    open_last_pinned_note: Boolean(scratchpad.open_last_pinned_note),
    last_active_pinned_note_id: scratchpad.last_active_pinned_note_id || null,
    shortcut: normalizeOptionalShortcut(scratchpad.shortcut),
    last_shortcut: normalizeOptionalShortcut(
      scratchpad.last_shortcut || scratchpad.shortcut,
    ),
    spotlight_indexing: scratchpadSpotlightIndexingEnabled(
      scratchpad.spotlight_indexing,
    ),
  };
}

function scratchpadSpotlightIndexingEnabled(value) {
  return value !== false;
}

function renderScratchpad(scratchpad) {
  if (!appState.config) return;

  appState.config.scratchpad = scratchpad;
  const normalized = currentScratchpad();
  appState.config.scratchpad = normalized;

  const select = document.getElementById("scratchpad-note-select");
  const fragment = document.createDocumentFragment();
  const notes = sortScratchpadNotes(normalized.notes);

  for (const note of notes) {
    if (note.archived) continue;
    const option = document.createElement("option");
    option.value = note.id;
    option.textContent = `${note.pinned ? "[Pinned] " : ""}${note.title || "Untitled note"}`;
    option.selected = note.id === normalized.active_note_id;
    fragment.appendChild(option);
  }
  select.replaceChildren(fragment);
  renderScratchpadArchive(normalized);

  const active = normalized.notes.find((note) => note.id === normalized.active_note_id);
  document.getElementById("scratchpad-title").value = active?.title || "";
  document.getElementById("scratchpad-body").value = active?.body || "";
  document.getElementById("scratchpad-open-last-pinned").checked =
    normalized.open_last_pinned_note;
  const spotlightToggle = document.getElementById("scratchpad-spotlight-indexing");
  spotlightToggle.checked = normalized.spotlight_indexing;
  spotlightToggle.disabled = appState.config?.privacy_mode?.enabled === true;
  renderScratchpadShortcut(normalized);
  renderScratchpadPinState(active);
  renderScratchpadTags(normalized, active);
  renderScratchpadMode();
}

function normalizeOptionalShortcut(value) {
  const shortcut = String(value || "").trim();
  return shortcut || null;
}

function renderScratchpadTags(scratchpad = currentScratchpad(), active = activeScratchpadNote()) {
  const selectedBullet = selectedScratchpadBullet();
  const selectedLabel = document.getElementById("scratchpad-selected-bullet");
  const tagList = document.getElementById("scratchpad-tag-list");
  const tagInput = document.getElementById("scratchpad-tag-input");
  const addButton = document.getElementById("scratchpad-add-tag-btn");
  if (!selectedLabel || !tagList || !tagInput || !addButton) return;

  selectedLabel.textContent = selectedBullet
    ? `Selected bullet: ${selectedBullet.text || "Untitled bullet"}`
    : "Place the cursor on a bullet to manage tags.";
  tagInput.disabled = !selectedBullet;
  addButton.disabled = !selectedBullet;
  tagList.replaceChildren();

  if (!scratchpad.tags.length) {
    const empty = document.createElement("p");
    empty.className = "history-empty";
    empty.textContent = "No tags yet.";
    tagList.appendChild(empty);
    return;
  }

  const assignedIds = selectedBullet && active
    ? new Set(tagIdsForBullet(active, selectedBullet.lineIndex))
    : new Set();
  const sortedTags = [...scratchpad.tags].sort((left, right) =>
    left.name.localeCompare(right.name, undefined, { sensitivity: "base" }),
  );

  for (const tag of sortedTags) {
    const wrapper = document.createElement("span");
    wrapper.className = "scratchpad-tag";

    const button = document.createElement("button");
    button.type = "button";
    button.className = "scratchpad-tag-button";
    button.classList.toggle("assigned", assignedIds.has(tag.id));
    button.disabled = !selectedBullet;
    button.addEventListener("click", () => toggleScratchpadTag(tag.id));

    const dot = document.createElement("span");
    dot.className = "scratchpad-tag-dot";
    dot.classList.toggle("used", scratchpadTagIsUsed(scratchpad, tag.id));
    button.appendChild(dot);
    button.append(document.createTextNode(tag.name));

    const deleteButton = document.createElement("button");
    deleteButton.type = "button";
    deleteButton.className = "scratchpad-tag-delete";
    deleteButton.textContent = "x";
    deleteButton.addEventListener("click", () => deleteScratchpadTag(tag.id));

    wrapper.append(button, deleteButton);
    tagList.appendChild(wrapper);
  }
}

function selectedScratchpadBullet() {
  const editor = document.getElementById("scratchpad-body");
  if (!editor || editor.hidden) return null;

  const value = editor.value || "";
  const cursor = Number.isFinite(editor.selectionStart)
    ? editor.selectionStart
    : value.length;
  const beforeCursor = value.slice(0, cursor);
  const lineIndex = beforeCursor.split(/\r?\n/).length - 1;
  const line = value.split(/\r?\n/)[lineIndex] || "";
  const match = line.match(/^\s*[-*]\s+(.*)$/);
  if (!match) return null;

  return {
    lineIndex,
    text: match[1].trim(),
  };
}

function tagIdsForBullet(note, lineIndex) {
  const entry = (note?.bullet_tags || []).find(
    (item) => Number(item.line_index) === Number(lineIndex),
  );
  return entry?.tag_ids || [];
}

function scratchpadTagIsUsed(scratchpad, tagId) {
  return scratchpad.notes.some((note) =>
    (note.bullet_tags || []).some((entry) => (entry.tag_ids || []).includes(tagId)),
  );
}

function createScratchpadTagId(name) {
  const slug = normalizeScratchpadTagName(name)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "")
    .slice(0, 32);
  return `tag-${slug || "tag"}-${Date.now()}`;
}

function findScratchpadTagByName(tags, name) {
  const normalized = normalizeScratchpadTagName(name).toLowerCase();
  return tags.find((tag) => tag.name.toLowerCase() === normalized) || null;
}

function addOrAssignScratchpadTag() {
  const selectedBullet = selectedScratchpadBullet();
  if (!selectedBullet) {
    renderError("Place the cursor on a Scratchpad bullet before assigning a tag.");
    return;
  }

  const input = document.getElementById("scratchpad-tag-input");
  const name = normalizeScratchpadTagName(input.value);
  if (!name) {
    renderError("Enter a tag name before assigning it.");
    return;
  }

  const scratchpad = currentScratchpad();
  const existing = findScratchpadTagByName(scratchpad.tags, name);
  const tag = existing || { id: createScratchpadTagId(name), name };
  const tags = existing ? scratchpad.tags : [...scratchpad.tags, tag];
  const notes = scratchpad.notes.map((note) => {
    if (note.id !== scratchpad.active_note_id) return note;
    return assignTagToScratchpadBullet(note, selectedBullet.lineIndex, tag.id);
  });
  const next = {
    ...scratchpad,
    tags,
    notes,
  };
  input.value = "";
  appState.config.scratchpad = next;
  refreshScratchpadTagViews(next);
  scheduleScratchpadSave();
}

function toggleScratchpadTag(tagId) {
  const selectedBullet = selectedScratchpadBullet();
  if (!selectedBullet) return;

  const scratchpad = currentScratchpad();
  const active = activeScratchpadNote();
  const assigned = active
    ? tagIdsForBullet(active, selectedBullet.lineIndex).includes(tagId)
    : false;
  const notes = scratchpad.notes.map((note) => {
    if (note.id !== scratchpad.active_note_id) return note;
    return assigned
      ? removeTagFromScratchpadBullet(note, selectedBullet.lineIndex, tagId)
      : assignTagToScratchpadBullet(note, selectedBullet.lineIndex, tagId);
  });
  const next = {
    ...scratchpad,
    notes,
  };
  appState.config.scratchpad = next;
  refreshScratchpadTagViews(next);
  scheduleScratchpadSave();
}

function deleteScratchpadTag(tagId) {
  const scratchpad = currentScratchpad();
  const next = {
    ...scratchpad,
    tags: scratchpad.tags.filter((tag) => tag.id !== tagId),
    notes: scratchpad.notes.map((note) => ({
      ...note,
      bullet_tags: (note.bullet_tags || [])
        .map((entry) => ({
          ...entry,
          tag_ids: (entry.tag_ids || []).filter((id) => id !== tagId),
        }))
        .filter((entry) => entry.tag_ids.length),
    })),
  };
  appState.config.scratchpad = next;
  refreshScratchpadTagViews(next);
  scheduleScratchpadSave();
}

function refreshScratchpadTagViews(scratchpad) {
  const active = scratchpad.notes.find((note) => note.id === scratchpad.active_note_id);
  renderScratchpadTags(scratchpad, active);
  if (scratchpad.read_mode) {
    renderScratchpadMode();
  }
}

function assignTagToScratchpadBullet(note, lineIndex, tagId) {
  const bulletTags = [...(note.bullet_tags || [])];
  const existing = bulletTags.find((entry) => Number(entry.line_index) === lineIndex);
  if (existing) {
    existing.tag_ids = uniqueTagIds([...existing.tag_ids, tagId]);
  } else {
    bulletTags.push({ line_index: lineIndex, tag_ids: [tagId] });
  }
  return {
    ...note,
    bullet_tags: normalizeScratchpadBulletTags(bulletTags, note.body),
    updated_at_ms: Date.now(),
  };
}

function removeTagFromScratchpadBullet(note, lineIndex, tagId) {
  return {
    ...note,
    bullet_tags: (note.bullet_tags || [])
      .map((entry) => {
        if (Number(entry.line_index) !== lineIndex) return entry;
        return {
          ...entry,
          tag_ids: (entry.tag_ids || []).filter((id) => id !== tagId),
        };
      })
      .filter((entry) => entry.tag_ids.length),
    updated_at_ms: Date.now(),
  };
}

function renderScratchpadShortcut(scratchpad) {
  const input = document.getElementById("scratchpad-shortcut");
  const recordButton = document.getElementById("scratchpad-record-shortcut-btn");
  const disableButton = document.getElementById("scratchpad-disable-shortcut-btn");
  const stateText = document.getElementById("scratchpad-shortcut-state");
  if (!input || !recordButton || !disableButton || !stateText) return;

  const shortcut = normalizeOptionalShortcut(scratchpad.shortcut);
  if (appState.scratchpadShortcutRecording) {
    input.value = "Press shortcut...";
    recordButton.textContent = "Recording";
    recordButton.classList.add("working");
    disableButton.disabled = true;
    stateText.textContent = "Recording shortcut.";
    return;
  }

  input.value = shortcut || "";
  recordButton.textContent = shortcut
    ? "Change Shortcut"
    : "Click to enable shortcut";
  recordButton.classList.toggle("working", Boolean(shortcut));
  disableButton.disabled = !shortcut;
  stateText.textContent = shortcut
    ? `Shortcut assigned: ${shortcut}`
    : "No global Scratchpad shortcut is assigned.";
}

function startOrRestoreScratchpadShortcut() {
  const scratchpad = currentScratchpad();
  if (!scratchpad.shortcut && scratchpad.last_shortcut) {
    const next = {
      ...scratchpad,
      shortcut: scratchpad.last_shortcut,
    };
    appState.config.scratchpad = next;
    renderScratchpad(next);
    scheduleScratchpadSave();
    return;
  }

  appState.scratchpadShortcutRecording = true;
  renderScratchpadShortcut(scratchpad);
  document.getElementById("scratchpad-shortcut").focus();
}

function disableScratchpadShortcut() {
  const scratchpad = currentScratchpad();
  const lastShortcut = scratchpad.shortcut || scratchpad.last_shortcut;
  const next = {
    ...scratchpad,
    shortcut: null,
    last_shortcut: lastShortcut || null,
  };
  appState.scratchpadShortcutRecording = false;
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function captureScratchpadShortcut(event) {
  if (!appState.scratchpadShortcutRecording) return;

  event.preventDefault();
  event.stopPropagation();

  if (event.key === "Escape") {
    appState.scratchpadShortcutRecording = false;
    renderScratchpadShortcut(currentScratchpad());
    return;
  }

  try {
    const shortcut = shortcutFromKeyEvent(event);
    if (!shortcut) return;

    const scratchpad = currentScratchpad();
    const next = {
      ...scratchpad,
      shortcut,
      last_shortcut: shortcut,
    };
    appState.scratchpadShortcutRecording = false;
    appState.config.scratchpad = next;
    renderScratchpad(next);
    scheduleScratchpadSave();
  } catch (error) {
    renderError(error.message || String(error));
  }
}

function shortcutFromKeyEvent(event) {
  const modifiers = [];
  if (event.metaKey) modifiers.push("Cmd");
  if (event.ctrlKey) modifiers.push("Control");
  if (event.altKey) modifiers.push("Option");
  if (event.shiftKey) modifiers.push("Shift");

  const key = shortcutKeyName(event.key, event.code);
  if (!key) return null;
  if (!modifiers.length) {
    throw new Error("Scratchpad shortcut must include a modifier key.");
  }
  if (modifiers.length + 1 > 3) {
    throw new Error("Scratchpad shortcut must use 3 keys or fewer.");
  }

  return [...modifiers, key].join("+");
}

function shortcutKeyName(key, code) {
  const modifierKeys = new Set([
    "Alt",
    "Control",
    "Meta",
    "Shift",
    "OS",
    "Fn",
    "FnLock",
  ]);
  if (modifierKeys.has(key)) return null;
  if (key === "CapsLock") {
    throw new Error("Scratchpad shortcut cannot use Caps Lock.");
  }
  if (key === " ") return "Space";
  if (key === "Escape") return "Escape";
  if (key === "Enter" || key === "Return") return "Enter";
  if (key === "Backspace") return "Backspace";
  if (key === "Delete") return "Delete";
  if (key === "Tab") return "Tab";
  if (key?.startsWith("Arrow")) return key;
  if (/^F\d{1,2}$/.test(key)) return key;
  if (/^[a-z]$/i.test(key)) return key.toUpperCase();
  if (/^\d$/.test(key)) return key;

  const codeMap = {
    Backquote: "`",
    Minus: "-",
    Equal: "=",
    BracketLeft: "[",
    BracketRight: "]",
    Backslash: "\\",
    Semicolon: ";",
    Quote: "'",
    Comma: ",",
    Period: ".",
    Slash: "/",
  };
  if (codeMap[code]) return codeMap[code];

  return null;
}

function renderScratchpadPinState(activeNote) {
  const button = document.getElementById("scratchpad-pin-btn");
  if (!button) return;

  button.textContent = activeNote?.pinned ? "Unpin" : "Pin";
  button.classList.toggle("working", Boolean(activeNote?.pinned));
}

function renderScratchpadArchive(scratchpad) {
  const select = document.getElementById("scratchpad-archive-select");
  const recoverButton = document.getElementById("scratchpad-recover-btn");
  const archivedNotes = sortScratchpadNotes(
    scratchpad.notes.filter((note) => note.archived),
  );
  const fragment = document.createDocumentFragment();

  if (!archivedNotes.length) {
    const option = document.createElement("option");
    option.value = "";
    option.textContent = "No archived notes";
    fragment.appendChild(option);
    select.disabled = true;
    recoverButton.disabled = true;
  } else {
    for (const note of archivedNotes) {
      const option = document.createElement("option");
      option.value = note.id;
      option.textContent = `${note.pinned ? "[Pinned] " : ""}${note.title || "Untitled note"}`;
      fragment.appendChild(option);
    }
    select.disabled = false;
    recoverButton.disabled = false;
  }

  select.replaceChildren(fragment);
}

function renderScratchpadMode() {
  const scratchpad = currentScratchpad();
  const editor = document.getElementById("scratchpad-body");
  const preview = document.getElementById("scratchpad-preview");
  const button = document.getElementById("scratchpad-mode-btn");

  editor.hidden = scratchpad.read_mode;
  preview.hidden = !scratchpad.read_mode;
  button.textContent = scratchpad.read_mode ? "Edit" : "Read";

  if (scratchpad.read_mode) {
    const active = activeScratchpadNote();
    renderMarkdownPreview(preview, active?.body || "", active, scratchpad.tags);
  }
}

async function toggleScratchpadDictation() {
  const button = document.getElementById("scratchpad-dictate-btn");
  button.disabled = true;

  try {
    if (appState.scratchpadDictationActive) {
      const text = await invoke("stop_recording");
      appState.scratchpadDictationActive = false;
      insertScratchpadTextAtCursor(text);
      await loadUsageStats();
      await loadTranscriptHistory();
    } else {
      ensureScratchpadEditMode();
      await invoke("start_recording");
      appState.scratchpadDictationActive = true;
      document.getElementById("scratchpad-save-state").textContent =
        "Recording into Scratchpad...";
    }
  } catch (error) {
    appState.scratchpadDictationActive = false;
    renderError(`Scratchpad dictation failed: ${error}`);
  } finally {
    button.disabled = false;
    renderScratchpadDictationState();
  }
}

function renderScratchpadDictationState() {
  const button = document.getElementById("scratchpad-dictate-btn");
  if (!button) return;

  button.textContent = appState.scratchpadDictationActive ? "Stop" : "Dictate";
  button.classList.toggle("working", appState.scratchpadDictationActive);
}

function ensureScratchpadEditMode() {
  const scratchpad = currentScratchpad();
  if (!scratchpad.read_mode) return;

  const next = {
    ...scratchpad,
    read_mode: false,
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function insertScratchpadTextAtCursor(text) {
  const insertion = String(text || "").trim();
  if (!insertion) return;

  insertScratchpadContentAtCursor(insertion);
}

function insertScratchpadDictationFromShortcut(payload) {
  const text = typeof payload === "string" ? payload : payload?.text;
  if (!String(text || "").trim()) return;

  ensureScratchpadEditMode();
  insertScratchpadContentAtCursor(String(text).trim(), { focus: false });
  loadUsageStats().catch((error) => {
    renderError(`Could not refresh usage stats: ${error}`);
  });
  loadTranscriptHistory().catch((error) => {
    renderError(`Could not refresh history: ${error}`);
  });
}

function insertScratchpadContentAtCursor(content, options = {}) {
  const insertion = String(content || "");
  if (!insertion) return;

  const shouldFocus = options.focus !== false;
  const editor = document.getElementById("scratchpad-body");
  const current = editor.value || "";
  const start = Number.isFinite(editor.selectionStart) ? editor.selectionStart : current.length;
  const end = Number.isFinite(editor.selectionEnd) ? editor.selectionEnd : start;
  const nextValue = `${current.slice(0, start)}${insertion}${current.slice(end)}`;
  const cursor = start + insertion.length;

  editor.value = nextValue;
  if (shouldFocus) editor.focus();
  editor.setSelectionRange(cursor, cursor);
  updateActiveScratchpadNote({ body: nextValue });
}

function insertScratchpadBlockAtCursor(block) {
  const editor = document.getElementById("scratchpad-body");
  const current = editor.value || "";
  const start = Number.isFinite(editor.selectionStart) ? editor.selectionStart : current.length;
  const end = Number.isFinite(editor.selectionEnd) ? editor.selectionEnd : start;
  const before = current.slice(0, start);
  const after = current.slice(end);
  let insertion = String(block || "");
  if (!insertion) return;

  if (before && !before.endsWith("\n")) insertion = `\n${insertion}`;
  if (after && !after.startsWith("\n")) insertion = `${insertion}\n`;

  const nextValue = `${before}${insertion}${after}`;
  const cursor = before.length + insertion.length;
  editor.value = nextValue;
  editor.focus();
  editor.setSelectionRange(cursor, cursor);
  updateActiveScratchpadNote({ body: nextValue });
}

async function handleScratchpadPaste(event) {
  const items = Array.from(event.clipboardData?.items || []);
  const imageFiles = items
    .filter((item) => item.kind === "file" && item.type.startsWith("image/"))
    .map((item) => item.getAsFile())
    .filter(Boolean);

  if (!imageFiles.length) return;

  event.preventDefault();
  try {
    await pasteImagesIntoScratchpad(imageFiles);
  } catch (error) {
    renderError(`Could not paste image into Scratchpad: ${error.message || error}`);
  }
}

async function pasteImagesIntoScratchpad(files) {
  const editor = document.getElementById("scratchpad-body");
  const current = editor.value || "";
  const existingCount = countScratchpadImages(current);
  const availableSlots = SCRATCHPAD_IMAGE_MAX_PER_NOTE - existingCount;

  if (availableSlots <= 0) {
    throw new Error("This note already has 100 images.");
  }

  const selectedFiles = files.slice(0, availableSlots);
  const markdownImages = [];
  for (const [index, file] of selectedFiles.entries()) {
    markdownImages.push(await scratchpadImageMarkdown(file, existingCount + index + 1));
  }

  if (files.length > selectedFiles.length) {
    renderError("Only the first 100 Scratchpad images were inserted.");
  }

  insertScratchpadBlockAtCursor(markdownImages.join("\n"));
}

async function scratchpadImageMarkdown(file, sequence) {
  if (!SCRATCHPAD_IMAGE_TYPES.has(file.type)) {
    throw new Error("Supported image formats are WebP, PNG, JPEG, and GIF.");
  }
  if (file.size > SCRATCHPAD_IMAGE_MAX_BYTES) {
    throw new Error("Each image must be under 5 MB.");
  }

  const dimensions = await imageDimensions(file);
  if (
    dimensions.width > SCRATCHPAD_IMAGE_MAX_DIMENSION ||
    dimensions.height > SCRATCHPAD_IMAGE_MAX_DIMENSION
  ) {
    throw new Error("Images must be no larger than 4096 by 4096 pixels.");
  }

  const dataUrl = await fileToDataUrl(file);
  return `![img${sequence}](${dataUrl})`;
}

function imageDimensions(file) {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(file);
    const image = new Image();
    image.onload = () => {
      URL.revokeObjectURL(url);
      resolve({ width: image.naturalWidth, height: image.naturalHeight });
    };
    image.onerror = () => {
      URL.revokeObjectURL(url);
      reject(new Error("Could not read image dimensions."));
    };
    image.src = url;
  });
}

function fileToDataUrl(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(new Error("Could not read image file."));
    reader.readAsDataURL(file);
  });
}

function countScratchpadImages(markdown) {
  return (
    String(markdown || "").match(
      /!\[[^\]]*\]\(data:image\/(?:webp|png|jpeg|gif);base64,[^)]+\)/gi,
    ) || []
  ).length;
}

function activeScratchpadNote() {
  const scratchpad = currentScratchpad();
  return scratchpad.notes.find((note) => note.id === scratchpad.active_note_id) || null;
}

function updateActiveScratchpadNote(updates) {
  const scratchpad = currentScratchpad();
  const notes = scratchpad.notes.map((note) => {
    if (note.id !== scratchpad.active_note_id) return note;
    const body = updates.body !== undefined ? String(updates.body || "") : note.body;
    return {
      ...note,
      ...updates,
      bullet_tags:
        updates.body !== undefined
          ? normalizeScratchpadBulletTags(note.bullet_tags, body)
          : note.bullet_tags,
      updated_at_ms: Date.now(),
    };
  });

  const next = {
    ...scratchpad,
    notes,
  };
  appState.config.scratchpad = next;
  const active = notes.find((note) => note.id === next.active_note_id);
  const lastActivePinnedNoteId = active?.pinned
    ? active.id
    : scratchpad.last_active_pinned_note_id;
  const selected = document.querySelector(
    `#scratchpad-note-select option[value="${next.active_note_id}"]`,
  );
  if (selected && active) {
    selected.textContent = `${active.pinned ? "[Pinned] " : ""}${active.title || "Untitled note"}`;
  }
  next.last_active_pinned_note_id = lastActivePinnedNoteId || null;
  if (next.read_mode) {
    renderMarkdownPreview(
      document.getElementById("scratchpad-preview"),
      active?.body || "",
      active,
      next.tags,
    );
  }
  renderScratchpadTags(next, active);
  scheduleScratchpadSave();
}

function createScratchpadNote() {
  const scratchpad = currentScratchpad();
  const now = Date.now();
  const note = createEmptyScratchpadNote(now);
  const next = {
    notes: [note, ...scratchpad.notes],
    tags: scratchpad.tags,
    active_note_id: note.id,
    read_mode: false,
    open_last_pinned_note: scratchpad.open_last_pinned_note,
    last_active_pinned_note_id: scratchpad.last_active_pinned_note_id,
    shortcut: scratchpad.shortcut,
    last_shortcut: scratchpad.last_shortcut,
    spotlight_indexing: scratchpad.spotlight_indexing,
  };

  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
  document.getElementById("scratchpad-title").focus();
}

function archiveActiveScratchpadNote() {
  const scratchpad = currentScratchpad();
  const activeId = scratchpad.active_note_id;
  const now = Date.now();
  let notes = scratchpad.notes.map((note) => {
    if (note.id !== activeId) return note;
    return {
      ...note,
      archived: true,
      pinned: false,
      updated_at_ms: now,
    };
  });
  let nextActive = sortScratchpadNotes(notes.filter((note) => !note.archived))[0];

  if (!nextActive) {
    nextActive = createEmptyScratchpadNote(now + 1);
    notes = [nextActive, ...notes];
  }

  const next = {
    notes,
    tags: scratchpad.tags,
    active_note_id: nextActive.id,
    read_mode: false,
    open_last_pinned_note: scratchpad.open_last_pinned_note,
    last_active_pinned_note_id: nextActive.pinned
      ? nextActive.id
      : firstPinnedNoteId(notes),
    shortcut: scratchpad.shortcut,
    last_shortcut: scratchpad.last_shortcut,
    spotlight_indexing: scratchpad.spotlight_indexing,
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function recoverArchivedScratchpadNote() {
  const noteId = document.getElementById("scratchpad-archive-select").value;
  if (!noteId) return;

  const scratchpad = currentScratchpad();
  const now = Date.now();
  const notes = scratchpad.notes.map((note) => {
    if (note.id !== noteId) return note;
    return {
      ...note,
      archived: false,
      updated_at_ms: now,
    };
  });
  const next = {
    notes,
    tags: scratchpad.tags,
    active_note_id: noteId,
    read_mode: false,
    open_last_pinned_note: scratchpad.open_last_pinned_note,
    last_active_pinned_note_id: scratchpad.last_active_pinned_note_id,
    shortcut: scratchpad.shortcut,
    last_shortcut: scratchpad.last_shortcut,
    spotlight_indexing: scratchpad.spotlight_indexing,
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function toggleScratchpadPin() {
  const scratchpad = currentScratchpad();
  const active = activeScratchpadNote();
  if (!active) return;

  const pinned = !active.pinned;
  const notes = scratchpad.notes.map((note) => {
    if (note.id !== scratchpad.active_note_id) return note;
    return {
      ...note,
      pinned,
      updated_at_ms: Date.now(),
    };
  });
  const next = {
    ...scratchpad,
    notes,
    last_active_pinned_note_id: pinned
      ? scratchpad.active_note_id
      : firstPinnedNoteId(notes),
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function firstPinnedNoteId(notes) {
  const firstPinned = sortScratchpadNotes(notes).find(
    (note) => note.pinned && !note.archived,
  );
  return firstPinned?.id || null;
}

function toggleOpenLastPinnedNote(event) {
  const scratchpad = currentScratchpad();
  const next = {
    ...scratchpad,
    open_last_pinned_note: event.target.checked,
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function toggleScratchpadSpotlightIndexing(event) {
  const scratchpad = currentScratchpad();
  const next = {
    ...scratchpad,
    spotlight_indexing: event.target.checked,
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function activateLastPinnedNoteIfConfigured() {
  const scratchpad = currentScratchpad();
  if (!scratchpad.open_last_pinned_note) return;

  const pinnedNotes = sortScratchpadNotes(
    scratchpad.notes.filter((note) => note.pinned && !note.archived),
  );
  const target =
    pinnedNotes.find((note) => note.id === scratchpad.last_active_pinned_note_id) ||
    pinnedNotes[0];
  if (!target) return;

  const next = {
    ...scratchpad,
    active_note_id: target.id,
    last_active_pinned_note_id: target.id,
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function switchScratchpadNote(noteId) {
  const scratchpad = currentScratchpad();
  const active = scratchpad.notes.find((note) => note.id === noteId);
  const next = {
    ...scratchpad,
    active_note_id: noteId,
    last_active_pinned_note_id: active?.pinned
      ? noteId
      : scratchpad.last_active_pinned_note_id,
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function toggleScratchpadMode() {
  const scratchpad = currentScratchpad();
  const next = {
    ...scratchpad,
    read_mode: !scratchpad.read_mode,
  };
  appState.config.scratchpad = next;
  renderScratchpad(next);
  scheduleScratchpadSave();
}

function scheduleScratchpadSave() {
  const saveState = document.getElementById("scratchpad-save-state");
  saveState.textContent = "Saving...";
  clearTimeout(appState.scratchpadSaveTimer);
  appState.scratchpadSaveTimer = setTimeout(saveScratchpad, 450);
}

async function saveScratchpad() {
  const scratchpad = currentScratchpad();
  try {
    await invoke("save_scratchpad_cmd", { scratchpad });
    appState.config.scratchpad = scratchpad;
    document.getElementById("scratchpad-save-state").textContent =
      scratchpad.spotlight_indexing && appState.config?.privacy_mode?.enabled !== true
        ? "Autosaved locally. Spotlight export updated."
        : "Autosaved locally.";
  } catch (error) {
    document.getElementById("scratchpad-save-state").textContent = "Autosave failed.";
    renderError(`Scratchpad autosave failed: ${error}`);
  }
}

function openScratchpadSection() {
  if (isScratchpadOverlay) return;

  const section = document.getElementById("scratchpad-section");
  section.scrollIntoView({ block: "start", behavior: "smooth" });
}

async function closeScratchpadOverlay() {
  if (!isScratchpadOverlay) return;

  try {
    await getCurrentWindow().hide();
  } catch (error) {
    renderError(`Could not close Scratchpad: ${error}`);
  }
}

async function startFlowBarDictation() {
  try {
    await invoke("flow_bar_start_dictation");
  } catch (error) {
    renderError(`Could not start dictation: ${error}`);
  }
}

async function stopFlowBarDictation() {
  try {
    await invoke("flow_bar_stop_dictation");
  } catch (error) {
    renderError(`Could not stop dictation: ${error}`);
  }
}

async function cancelFlowBarDictation() {
  try {
    await invoke("flow_bar_cancel_dictation");
  } catch (error) {
    renderError(`Could not cancel dictation: ${error}`);
  }
}

async function openFlowBarScratchpad() {
  try {
    await invoke("flow_bar_open_scratchpad");
  } catch (error) {
    renderError(`Could not open Scratchpad: ${error}`);
  }
}

async function polishFlowBarSelectedText() {
  try {
    setFlowBarPolishReady(false, 0);
    await invoke("flow_bar_polish_selected_text");
  } catch (error) {
    renderError(`Could not polish selected text: ${error}`);
  }
}

async function cycleFlowBarLanguage() {
  try {
    const transcriptionLanguages = nextFlowBarLanguageConfig(appState.config);
    const config = await invoke("flow_bar_set_language", {
      transcriptionLanguages,
    });
    appState.config = config;
    renderTranscriptionLanguages(config.transcription_languages);
    renderFlowBarControls(config);
    applyFlowBarStatus({ notice: `Language: ${flowBarLanguageLabel(config)}` });
  } catch (error) {
    renderError(`Could not change language: ${error}`);
  }
}

function renderMarkdownPreview(
  container,
  markdown,
  note = activeScratchpadNote(),
  tags = currentScratchpad().tags,
) {
  container.replaceChildren();
  const lines = markdown.split(/\r?\n/);
  let list = null;

  for (const [lineIndex, rawLine] of lines.entries()) {
    const line = rawLine.trimEnd();
    if (!line.trim()) {
      list = null;
      continue;
    }

    const imageMatch = line.match(
      /^!\[([^\]]*)\]\((data:image\/(?:webp|png|jpeg|gif);base64,[^)]+)\)$/i,
    );
    if (imageMatch) {
      list = null;
      const figure = document.createElement("figure");
      figure.className = "scratchpad-image";
      const image = document.createElement("img");
      image.src = imageMatch[2];
      image.alt = imageMatch[1] || "Scratchpad image";
      image.loading = "lazy";
      figure.appendChild(image);
      if (imageMatch[1]) {
        const caption = document.createElement("figcaption");
        caption.textContent = imageMatch[1];
        figure.appendChild(caption);
      }
      container.appendChild(figure);
      continue;
    }

    if (line.startsWith("# ")) {
      list = null;
      const heading = document.createElement("h3");
      heading.textContent = line.slice(2).trim();
      container.appendChild(heading);
      continue;
    }

    const bulletMatch = line.match(/^\s*[-*]\s+(.*)$/);
    if (bulletMatch) {
      if (!list) {
        list = document.createElement("ul");
        container.appendChild(list);
      }
      const item = document.createElement("li");
      item.appendChild(document.createTextNode(bulletMatch[1].trim()));
      const assignedTags = scratchpadTagsForBullet(note, lineIndex, tags);
      if (assignedTags.length) {
        item.appendChild(renderScratchpadPreviewTags(assignedTags));
      }
      list.appendChild(item);
      continue;
    }

    list = null;
    const paragraph = document.createElement("p");
    paragraph.textContent = line;
    container.appendChild(paragraph);
  }

  if (!container.childElementCount) {
    const empty = document.createElement("p");
    empty.textContent = "Nothing here yet.";
    container.appendChild(empty);
  }
}

function scratchpadTagsForBullet(note, lineIndex, tags) {
  const tagIds = new Set(tagIdsForBullet(note, lineIndex));
  return tags.filter((tag) => tagIds.has(tag.id));
}

function renderScratchpadPreviewTags(tags) {
  const container = document.createElement("span");
  container.className = "scratchpad-preview-tags";

  for (const tag of tags) {
    const item = document.createElement("span");
    item.className = "scratchpad-preview-tag";
    item.textContent = tag.name;
    container.appendChild(item);
  }

  return container;
}

function formatDictionary(entries) {
  return entries.map((entry) => String(entry).trim()).filter(Boolean).join("\n");
}

function parseDictionary(value) {
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

function renderAutoDictionaryTerms(entries) {
  const list = document.getElementById("auto-dictionary-list");
  list.replaceChildren();

  const terms = entries.map((entry) => String(entry).trim()).filter(Boolean);
  if (!terms.length) {
    return;
  }

  for (const term of terms) {
    const item = document.createElement("span");
    item.className = "auto-dictionary-chip";
    item.textContent = term;
    list.appendChild(item);
  }
}

function formatReplacementRules(rules) {
  return rules
    .map((rule) => {
      const from = String(rule.from || "").trim();
      const to = String(rule.to || "").trim();
      return from && to ? `${from} => ${to}` : "";
    })
    .filter(Boolean)
    .join("\n");
}

function parseReplacementRules(value) {
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      const separator = line.includes("=>") ? "=>" : "->";
      const [from, ...rest] = line.split(separator);
      return {
        from: String(from || "").trim(),
        to: rest.join(separator).trim(),
      };
    })
    .filter((rule) => rule.from && rule.to);
}

function formatSnippets(snippets) {
  return snippets
    .map((snippet) => {
      const trigger = String(snippet.trigger || "").trim();
      const expansion = String(snippet.expansion || "").trim();
      return trigger && expansion ? `${trigger} => ${expansion}` : "";
    })
    .filter(Boolean)
    .join("\n");
}

function parseSnippets(value) {
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      const separator = line.includes("=>") ? "=>" : "->";
      const [trigger, ...rest] = line.split(separator);
      return {
        trigger: String(trigger || "").trim(),
        expansion: rest.join(separator).trim(),
      };
    })
    .filter((snippet) => snippet.trigger && snippet.expansion);
}

function formatTransformRules(rules) {
  return rules
    .map((rule) => {
      const name = String(rule.name || "").trim();
      const prompt = String(rule.prompt || "").trim();
      return name && prompt ? `${name} => ${prompt}` : "";
    })
    .filter(Boolean)
    .join("\n");
}

function parseTransformRules(value, existingRules = []) {
  const existingByName = new Map(
    existingRules.map((rule) => [normalizeRuleName(rule.name), rule]),
  );

  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line, index) => {
      const separator = line.includes("=>") ? "=>" : "->";
      const [name, ...rest] = line.split(separator);
      const trimmedName = String(name || "").trim();
      const existing = existingByName.get(normalizeRuleName(trimmedName));

      return {
        name: trimmedName,
        prompt: rest.join(separator).trim(),
        shortcut: existing?.shortcut || defaultTransformShortcut(index),
        writing_samples: existing?.writing_samples || [],
        built_in: existing?.built_in || false,
      };
    })
    .filter((rule) => rule.name && rule.prompt);
}

function defaultTransformShortcut(index) {
  return index >= 0 && index < 9 ? `Option+${index + 1}` : null;
}

function normalizeRuleName(name) {
  return String(name || "").trim().toLowerCase();
}

function formatDictionaryImportReport(report) {
  const skipped = [
    report.skipped_duplicates
      ? `${report.skipped_duplicates} duplicate${plural(report.skipped_duplicates)}`
      : "",
    report.skipped_conflicts
      ? `${report.skipped_conflicts} snippet conflict${plural(report.skipped_conflicts)}`
      : "",
    report.skipped_invalid
      ? `${report.skipped_invalid} invalid row${plural(report.skipped_invalid)}`
      : "",
    report.skipped_limit
      ? `${report.skipped_limit} over the 1,000-row limit`
      : "",
  ].filter(Boolean);

  const skippedText = skipped.length ? ` Skipped ${skipped.join(", ")}.` : "";
  return `Imported ${report.imported_words || 0} word${plural(
    report.imported_words || 0,
  )} and ${report.imported_replacements || 0} correction${plural(
    report.imported_replacements || 0,
  )}.${skippedText}`;
}

function plural(count) {
  return count === 1 ? "" : "s";
}

document.getElementById("save-btn").addEventListener("click", saveSettings);
document.getElementById("download-model-btn").addEventListener("click", downloadModel);
document
  .getElementById("dictionary-import-btn")
  .addEventListener("click", importDictionaryCsv);
document.getElementById("usage-refresh-btn").addEventListener("click", loadUsageStats);
document.getElementById("history-refresh-btn").addEventListener("click", loadTranscriptHistory);
document.getElementById("transform-diff-close-btn").addEventListener("click", closeTransformDiff);
document.getElementById("focus-mode-toggle-btn").addEventListener("click", toggleFocusModeNow);
document
  .getElementById("focus-mode-add-app-btn")
  .addEventListener("click", addSelectedFocusModeApp);
document
  .getElementById("focus-mode-refresh-apps-btn")
  .addEventListener("click", loadFocusModeRunningApps);
document.getElementById("whisper-model").addEventListener("change", checkModelStatus);
document
  .getElementById("language-auto-detect")
  .addEventListener("change", () => {
    updateLanguageSelectState();
    filterLanguageOptions();
  });
document.getElementById("language-search").addEventListener("input", filterLanguageOptions);
document.getElementById("transcription-languages").addEventListener("change", (event) => {
  enforceLanguageExclusivity(event.target);
  filterLanguageOptions();
});
document.getElementById("auto-dictionary-terms").addEventListener("input", (event) => {
  renderAutoDictionaryTerms(parseDictionary(event.target.value));
});
document.getElementById("scratchpad-new-btn").addEventListener("click", createScratchpadNote);
document
  .getElementById("scratchpad-dictate-btn")
  .addEventListener("click", toggleScratchpadDictation);
document.getElementById("scratchpad-pin-btn").addEventListener("click", toggleScratchpadPin);
document
  .getElementById("scratchpad-archive-btn")
  .addEventListener("click", archiveActiveScratchpadNote);
document
  .getElementById("scratchpad-recover-btn")
  .addEventListener("click", recoverArchivedScratchpadNote);
document
  .getElementById("scratchpad-open-last-pinned")
  .addEventListener("change", toggleOpenLastPinnedNote);
document
  .getElementById("scratchpad-spotlight-indexing")
  .addEventListener("change", toggleScratchpadSpotlightIndexing);
document
  .getElementById("scratchpad-record-shortcut-btn")
  .addEventListener("click", startOrRestoreScratchpadShortcut);
document
  .getElementById("scratchpad-disable-shortcut-btn")
  .addEventListener("click", disableScratchpadShortcut);
document
  .getElementById("scratchpad-shortcut")
  .addEventListener("keydown", captureScratchpadShortcut);
document
  .getElementById("scratchpad-add-tag-btn")
  .addEventListener("click", addOrAssignScratchpadTag);
document.getElementById("scratchpad-tag-input").addEventListener("keydown", (event) => {
  if (event.key === "Enter") {
    event.preventDefault();
    addOrAssignScratchpadTag();
  }
});
document.getElementById("scratchpad-mode-btn").addEventListener("click", toggleScratchpadMode);
document
  .getElementById("scratchpad-close-btn")
  .addEventListener("click", closeScratchpadOverlay);
document.getElementById("scratchpad-note-select").addEventListener("change", (event) => {
  switchScratchpadNote(event.target.value);
});
document.getElementById("scratchpad-title").addEventListener("input", (event) => {
  updateActiveScratchpadNote({ title: event.target.value || "Untitled note" });
});
document.getElementById("scratchpad-body").addEventListener("input", (event) => {
  updateActiveScratchpadNote({ body: event.target.value });
});
document.getElementById("scratchpad-body").addEventListener("click", () => {
  renderScratchpadTags();
});
document.getElementById("scratchpad-body").addEventListener("keyup", () => {
  renderScratchpadTags();
});
document.getElementById("scratchpad-body").addEventListener("select", () => {
  renderScratchpadTags();
});
document.getElementById("scratchpad-body").addEventListener("paste", handleScratchpadPaste);
document.getElementById("open-accessibility-btn").addEventListener("click", () => {
  invoke("open_accessibility_settings").catch((error) => {
    renderError(`Could not open System Settings: ${error}`);
  });
});
document
  .getElementById("flowbar-start-btn")
  .addEventListener("click", startFlowBarDictation);
document
  .getElementById("flowbar-stop-btn")
  .addEventListener("click", stopFlowBarDictation);
document
  .getElementById("flowbar-cancel-btn")
  .addEventListener("click", cancelFlowBarDictation);
document
  .getElementById("flowbar-scratchpad-btn")
  .addEventListener("click", openFlowBarScratchpad);
document
  .getElementById("flowbar-polish-btn")
  .addEventListener("click", polishFlowBarSelectedText);
document
  .getElementById("flowbar-language-btn")
  .addEventListener("click", cycleFlowBarLanguage);
document
  .getElementById("flowbar-language-menu-btn")
  .addEventListener("click", () => toggleFlowBarPanel("language"));
document
  .getElementById("flowbar-language-close-btn")
  .addEventListener("click", closeFlowBarPanels);
document
  .getElementById("flowbar-language-filter")
  .addEventListener("input", () => renderFlowBarLanguageMenu());
document
  .getElementById("flowbar-mic-close-btn")
  .addEventListener("click", closeFlowBarPanels);
document.getElementById("flowbar-surface").addEventListener("contextmenu", (event) => {
  if (!isFlowBarSurface) return;
  event.preventDefault();
  toggleFlowBarPanel("microphone");
});
document.getElementById("flowbar-surface").addEventListener("pointerdown", (event) => {
  void dragFlowBar(event);
});
document.getElementById("flowbar-surface").addEventListener("mouseenter", () => {
  if (!isFlowBarSurface || Date.now() > appState.flowBarPolishReadyUntil) return;
  queueFlowBarPolishProbe(0);
});
document.getElementById("flow-notice-surface").addEventListener("click", (event) => {
  if (!isFlowNoticeSurface) return;
  if (event.target.closest("#flow-notice-close-btn")) return;
  void activateFlowNotice();
});
document.getElementById("flow-notice-surface").addEventListener("mouseenter", () => {
  pauseFlowNoticeTimer();
});
document.getElementById("flow-notice-surface").addEventListener("mouseleave", () => {
  resumeFlowNoticeTimer();
});
document.getElementById("flow-notice-close-btn").addEventListener("click", (event) => {
  event.stopPropagation();
  void hideFlowNotice();
});

window.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || event.defaultPrevented) return;

  if (isFlowBarSurface) {
    event.preventDefault();
    if (appState.flowBarOpenPanel) {
      closeFlowBarPanels();
      return;
    }
    if (isRecordingFlowBarState(document.getElementById("flowbar-surface")?.dataset.state)) {
      cancelFlowBarDictation();
    }
    return;
  }

  if (!isScratchpadOverlay) return;

  event.preventDefault();
  closeScratchpadOverlay();
});

window.addEventListener("beforeunload", () => {
  appState.downloadController?.abort();
  appState.unlistenStatus?.();
  appState.unlistenMetrics?.();
  appState.unlistenScratchpadOpen?.();
  appState.unlistenScratchpadInsert?.();
  appState.unlistenTransformDiff?.();
  appState.unlistenFlowBarOpenMicrophone?.();
  clearTimeout(appState.scratchpadSaveTimer);
  clearTimeout(appState.flowBarPolishProbeTimer);
  clearTimeout(appState.flowNoticeTimer);
});

initializeLanguagePicker();

installStatusListener(appState)
  .then(() => loadConfig(appState))
  .catch((error) => renderError(`Error loading settings: ${error}`));
