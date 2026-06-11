# Typr

Mac-only local-first dictation app. Hold a global hotkey, speak, and Typr transcribes the audio with Whisper before pasting cleaned text into the focused app.

## Features

- System-wide hold-to-talk hotkey
- Escape cancel for active push-to-talk dictation
- Hands-free dictation with a start/stop shortcut
- Local Whisper transcription via whisper.cpp
- Groq cloud Whisper as fallback
- Searchable 100+ language picker with optional Whisper auto-detect, Flow-style regional variants, and French typographic spacing
- Privacy Mode to keep dictation content on-device
- Persistent Whisper context so models are loaded once per session
- Flow-style 20-minute recording cap with a 19-minute warning
- Bounded audio capture with inline downsampling
- Personal dictionary to improve names, brands, acronyms, and Studio Resonate terms
- Auto-learned dictionary terms from corrected proper nouns, with separate review and priority star lists
- CSV dictionary import for vocabulary and wrong phrase/right phrase corrections
- Replacement rules for common transcription mistakes
- Voice snippets for spoken shortcuts that expand into saved text
- "Press enter" voice command for chat and prompt submission
- Paste last transcript recovery with Control+Cmd+V
- Copy last transcript recovery with Control+Cmd+C
- Scratchpad recovery note when automatic paste fails
- Local transcript history with storage, 24-hour auto-delete, never-store, recoverable dismissed dictations, and retry/download for failed recordings
- Selected-text transforms with Flow-style Option+1 through Option+9 slots
- Transform diff viewer with Flow-style Option+O toggle
- Command Mode with Control+Cmd+M for spoken AI edits and inline answers
- Flow Styles for tone presets by detected personal, work, email, and other app categories
- Vibe Coding file tagging for active and configured Cursor/Windsurf filenames
- Long-prompt chunking for Claude Code and Codex terminal dictation
- Variable Recognition for active-editor and configured code symbols in supported IDE editor tabs
- Smart Formatting and Backtrack for punctuation commands, line breaks, lists, and self-corrections
- Local Scratchpad notes with autosave, edit/read modes, image paste, pinning, tags, archiving, recovery, direct dictation, Spotlight-friendly Markdown export, and an opt-in global shortcut
- Local Usage insights for total words, words per minute, streak, app-category breakdown, Voice Profile progress, profile cards, and share cards
- Local Focus Mode with Option+F activation, blocked app and URL lists, running-app picker, session exemptions for already-open apps, and Flow-style blocking notices
- Desktop Flow Bar overlay with draggable docking, persisted position, start, stop, cancel, status, startup microphone failure notices, silence-aware waveform, microphone alerts, dock-aware notification toasts, chevron language picker, right-click microphone picker, Polish readiness/progress, shortcut-aware hover titles, and Scratchpad controls
- Cleanup levels: raw, light local cleanup, or polished Groq cleanup
- Event-driven settings UI
- Menu bar app
- Clipboard preservation during paste

## Prerequisites

- Rust via rustup
- Node.js LTS
- cmake for whisper-rs builds
- macOS with Xcode Command Line Tools

### Optional

- Groq API key for cloud transcription fallback and polished cleanup: https://console.groq.com

## Setup

1. Install dependencies:

   ```sh
   npm install
   ```

2. Run in development:

   ```sh
   npm run tauri dev
   ```

3. Download a Whisper model from Settings on first launch.

4. Build for production:

   ```sh
   npm run tauri build
   ```

The macOS app bundle is generated at:

```sh
src-tauri/target/release/bundle/macos/Typr.app
```

For internal testing without Apple Developer ID, create an ad hoc DMG from the built `.app`. The app is not notarized, so testers may need to right-click Open and grant Microphone plus Accessibility permissions.

## Usage

1. Launch Typr from Applications. It appears in the menu bar.
2. Hold Control+Option+Space, speak, then release. Press Escape while dictating to cancel without transcribing or pasting.
3. For hands-free dictation, press Control+Option+Return once to start recording and press it again to stop, clean up, and paste.
4. Or click Start on the Flow Bar, speak normally, then click Stop to clean up and paste into the focused app.
5. Typr transcribes, cleans up, and pastes the text into the focused app.
6. If paste fails or the target app misses it, press Control+Cmd+V or choose Paste Last Transcript from the menu bar icon to paste the last cleaned transcript again.
7. Press Control+Cmd+C or choose Copy Last Transcript from the menu bar icon to copy the last cleaned transcript.
8. To polish existing text, select it and press Option+1 or choose Polish Selected Text from the menu bar icon.
9. To run Command Mode, optionally select text, hold Control+Cmd+M, speak a command like `make this more concise`, then release.
10. Choose Scratchpad from the menu bar icon or click Notes on the Flow Bar to open the local notes overlay, or assign a Scratchpad shortcut in the Scratchpad section.

Cmd+Shift+9 is also registered as a legacy fallback shortcut.

## Hands-Free Dictation

Typr supports Wispr Flow-style hands-free dictation. Enable it in Settings, place the cursor in a text field, press Control+Option+Return to start recording, then press Control+Option+Return again to stop and paste. Press Escape to cancel without pasting. The same cleanup, snippets, file tagging, Flow Styles, and `press enter` command path runs after hands-free dictation.

Wispr Flow defaults to Fn+Space for hands-free mode on Mac. Typr uses Control+Option+Return for now because the current Tauri global-hotkey layer requires a non-Fn key code.

## Flow Bar

Typr includes a desktop Flow Bar overlay that stays above other windows and mirrors Wispr Flow's central dictation control. Drag the bar to dock it to the top, bottom, left, or right edge of the active display; Typr snaps to the macOS work area, keeps side-docked bars flush with the usable edge, and restores the last dock on launch. Dock-aware notification toasts appear near the bar, sit farther inward when the bar is docked left or right, can be dismissed, pause their auto-dismiss countdown on hover, and route click actions to Settings, Accessibility, Scratchpad, macOS Sound Settings, the microphone picker, or Transform Diff when relevant. Click Start to begin hands-free dictation, watch the moving bars while Typr listens or transcribes, click Stop to clean up and paste, click Cancel to dismiss and save recoverable audio when local storage allows it, click the language chip to cycle transcription language or auto-detect, hover to reveal the chevron language picker, right-click the bar to choose a microphone or Auto-detect, click Polish to run the primary selected-text transform, or click Notes to open the Scratchpad overlay. If Typr cannot start recording, it now mirrors Flow-style microphone failure notices: `No microphone detected` opens macOS Sound Settings, `Selected microphone is unavailable` opens the Flow Bar microphone picker, and `Microphone unavailable` or `Microphone error` routes to microphone troubleshooting. If the active microphone stays silent for 5 seconds, the Flow Bar waveform goes flat and Typr shows a `No audio received` notice. If silence reaches 15 seconds, Typr escalates to a `Microphone is not working` notification with a Select microphone action that opens the Flow Bar microphone picker. If audio recovers, the waveform resumes and silence notifications clear. For three minutes after a dictation completes, Typr probes for highlighted text and gives the Polish button a ready state when a transform can run. Polish and other transforms show Flow-style progress and completion copy in the bar. Flow Bar hover titles reflect the active shortcut when one is configured. Choose Flow Bar from the menu bar icon to hide or show it.

Typr does not yet include Flow's meeting/link buttons.

## Recording Limit

Typr defaults to Wispr Flow's desktop recording limit: dictation can run for up to 20 minutes and shows a warning notice at 19 minutes. If you set a shorter custom limit in Settings, Typr warns one minute before the configured stop time when the limit is at least two minutes.

## Text Cleanup

- `None`: paste raw transcription and leave spoken formatting phrases literal.
- `Light`: fast local cleanup for filler words, duplicate words, whitespace, casing, dictionary terms, replacement rules, spoken punctuation, line and paragraph breaks, simple numbered lists, and Backtrack self-corrections such as `actually` and `scratch that`.
- `Polished`: Groq-powered cleanup for stronger grammar and wording fixes, with local light cleanup fallback.

## Languages

Typr supports Wispr Flow-style language narrowing for transcription. In Settings, turn off auto-detect and select one language to force local Whisper and Groq to transcribe in that language. Select multiple languages or turn on auto-detect to let Whisper choose at the start of the dictation session.

The language picker exposes a Flow-style searchable 100+ language list with English and native names. English - American, Spanish, and Chinese - Simplified appear first, and searches match names, native names, and language codes. Older saved configs that used base `en`, `de`, or `zh` are mapped to Flow's regional defaults in the picker.

Typr mirrors Flow's regional variant behavior where the open-source engines allow it: English - American and English - British both transcribe as `en`; German and German - Swiss both transcribe as `de`; Hindi and Hinglish both transcribe as `hi`; Chinese - Simplified, Chinese - Traditional, and Cantonese transcribe as `zh`. The picker enforces Flow's mutually exclusive variant pairs for English, German, Hindi/Hinglish, and Simplified/Traditional Chinese. Like Flow, selecting 2-3 languages usually gives more reliable detection than broad auto-detect.

When French is selected, Typr adds Flow-style narrow non-breaking spaces before `;`, `:`, `?`, `!`, and `»`, and after `«`. Typr suppresses that spacing in developer and terminal contexts so dictated code, URLs, and command prompts are not unexpectedly reformatted.

## Data & Privacy

Typr includes a local-first version of Wispr Flow's Privacy Mode. When enabled, Privacy Mode forces transcription through local Whisper, skips Groq polished cleanup in favor of local light cleanup, and blocks cloud-backed Command Mode and transforms before they can call Groq.

The Local Data Storage setting controls transcript history and recovery audio on this Mac:

- `Store locally`: keep local transcript history until deleted.
- `Auto-delete every 24 hours`: keep only transcripts and recoverable dismissed recordings from the last 24 hours.
- `Never store locally`: keep the last transcript in memory for recovery, but do not persist history or recovery audio to disk.

When you cancel a normal push-to-talk or hands-free dictation, Typr saves a dismissed History item. When transcription or cleanup fails after audio was captured, Typr saves a failed History item with the failure reason. Dictations with at least 0.5 seconds of captured audio also store local recovery audio. Click Recover on a dismissed item or Retry on a failed item to re-transcribe the same audio and update the original history item, rather than creating a duplicate. Click Download Audio to export the recovery audio as a WAV file under Downloads/Typr for troubleshooting. Recovery audio expires after 14 days and is deleted when the item is recovered, deleted, expired, or local storage is disabled.

Typr also saves active recording audio when you manually quit or restart the app mid-dictation, so the next launch shows a dismissed History item with Recover when enough audio was captured. This does not cover crashes, force-kills, or system-terminated exits.

Typr does not yet include Flow's enterprise locking, HIPAA BAA locking, or cross-device privacy sync.

## Focus Mode

Typr includes a local macOS approximation of Wispr Flow's Focus Mode. Enable Focus Mode in Settings, add distracting running apps from the picker, add blocked URL substrings such as `slack.com` or `x.com`, then press Option+F to turn blocking on or off. Toggling on shows `Focus Mode on`; toggling off shows `Focus Mode off`.

When Focus Mode is active, Typr polls the frontmost app. If a blocked app is launched after Focus Mode starts, Typr asks macOS to quit it, restores the previous allowed app when possible, and shows a `You're in a Flow state` notice with `Blocking [app]`. Apps already running when Focus Mode starts stay exempt for that session until they quit, matching Flow's documented behavior. If a supported AppleScript-controllable browser loads a blocked URL substring, Typr redirects the active tab to `about:blank`, restores the previous allowed app when possible, and shows the same blocking notice.

This is local-only and does not sync across devices. Browser URL blocking currently depends on macOS AppleScript access for Safari and Chromium-family browsers, so it is a practical approximation rather than Flow's helper-process implementation.

## Usage Insights

Typr includes a local version of Wispr Flow's Usage view. Settings shows total dictated words, average words per minute, current streak, dictation count, and an app-category breakdown for Personal, Work, Email, and Other. Stats are stored locally at:

```sh
~/Library/Application Support/typr/usage-stats.json
```

Voice Profile progress uses Flow's first 2,000-word milestone. It is available only when Local Data Storage is set to `Store locally`, matching Flow's requirement that Voice Profile relies on locally stored dictation data. After unlock, Typr generates a local Voice Profile card with a persona label, superlative, peak UTC dictation hour, repeated catch phrases, top words, most-used correction terms, and a copyable share card. Typr does not yet include Flow enterprise leaderboards or cloud-synced cross-device profile aggregation.

## Dictionary Import

Typr supports Wispr Flow-style dictionary controls. Add one term per row to the Personal Dictionary, put high-priority terms in the Starred Dictionary, or keep Auto-add corrected proper nouns enabled so corrected names, brands, acronyms, and uncommon proper nouns are saved locally into Auto-learned Dictionary.

Starred terms are sent first to Whisper and cleanup. Manual, starred, and auto-learned terms are deduplicated case-insensitively before Typr builds the transcription prompt. Typr sends up to 200 prioritized dictionary terms to the transcription/cleanup path, matching Flow's documented prompt limit.

Bulk import accepts pasted CSV in Settings. Add one term per row to extend the personal dictionary, or add two columns for `wrong phrase,right phrase` corrections:

```csv
Manvi
"Whisper Flow","Wispr Flow"
"hello, world"
```

Each import accepts up to 1,000 valid rows, skips duplicate entries case-insensitively, skips malformed or overlong rows, and refuses entries that conflict with snippet triggers. Correction targets are also added to the personal dictionary when they fit the vocabulary length limit.

## Snippets

Add snippets in Settings with one line per shortcut:

```text
meeting link => Join the meeting: https://zoom.us/j/example
my signature => Best, Nick
```

When dictation contains the spoken trigger, Typr replaces it with the saved expansion after cleanup so the expansion keeps its original casing.

## Press Enter Command

When enabled in Settings, end a dictation with `press enter` to paste the cleaned text and send Return. The first detection shows a confirmation notice and does not press Return; later detections press Return. Saying only `press enter` sends Return without inserting text after the confirmation has been accepted.

## Transcript Recovery

Typr remembers the last non-empty cleaned transcript. Press Control+Cmd+V to paste it again, or Control+Cmd+C to copy it to the clipboard for manual paste. Settings also includes a local History panel for stored transcripts with copy, delete, dismissed-dictation recovery, failed-dictation Retry, and recovery-audio Download controls. If normal dictation cannot paste into the focused app but clipboard access is available, Typr leaves the transcript on the clipboard, opens the Scratchpad overlay with a `Recovered Dictation` note, and prompts you to paste manually with Cmd+V.

## Scratchpad

Typr includes a local version of Wispr Flow's Scratchpad for quick thoughts, drafts, and reminders. Choose Scratchpad from the menu bar icon to open a dedicated always-on-top Scratchpad overlay instead of the full Settings window. The overlay opens without explicitly focusing Typr, hides with Escape or Close, and stays separate from Settings, where the full Scratchpad configuration remains available. Create notes, switch between notes, paste supported images into notes, pin important notes, archive and recover notes, dictate directly into the active note with the Dictate button, and toggle between edit mode and a simple Markdown read mode. Scratchpad dictation inserts cleaned text at the cursor position. Notes autosave into Typr's local config. Pasted WebP, PNG, JPEG, and GIF images render in read mode when they are under 5 MB, no larger than 4096 by 4096 pixels, and the note has fewer than 100 images. Pinned notes sort above unpinned notes, with newest modified notes first inside each group. Tags are managed from the Scratchpad panel: place the cursor on a bullet, create or assign tags from the picker, see hollow dots for tags that are not assigned to any bullet, and delete tags from the picker. Assigned tags render beside bullets in read mode. Spotlight indexing is enabled by default: on every Scratchpad save, Typr writes non-archived notes as searchable Markdown files in `~/Documents/Typr Scratchpad`, strips embedded base64 image payloads down to image labels, and removes stale exports for archived or deleted notes. Disable Index notes in Spotlight, or turn on Privacy Mode, to remove that export folder. The optional Open last pinned note setting routes Scratchpad opens from the menu bar back to the last pinned note you used. Like Flow, the Scratchpad shortcut is opt-in with no default assignment: tap it to open or close Scratchpad, hold past 350 ms to dictate into the active note, and double-tap to start hands-free Scratchpad dictation. Disabling keeps the last-used shortcut available for re-enabling.

Tauri and macOS may still focus the overlay once you click into the editor. Spotlight indexing is a local Markdown export approximation rather than Flow's account-backed iOS Spotlight integration. This does not yet include Flow account sync or cloud image sync.

## Transforms

Typr supports Wispr Flow-style transforms for selected text. The default transform is `Polish`, which fixes grammar, spelling, and clarity while keeping the original tone and meaning. Select text in any editable app, then press Option+1 or choose Polish Selected Text from the menu bar icon. Typr copies the selection, sends it through the configured transform prompt, and replaces the selected text while restoring the previous clipboard contents.

Settings accepts one transform per line:

```text
Polish => Fix grammar and spelling, improve clarity, and keep the original tone and meaning.
Prompt Engineer => Rewrite this as a clearer, more specific AI prompt.
```

Transform slots run from Option+1 through Option+9. The built-in defaults are Polish on Option+1 and Prompt Engineer on Option+2; additional configured rules fill later slots in order. After a transform runs, press Option+O or choose View Transform Diff from the menu bar icon to open or close the before/after diff. Transform prompts preserve URLs, hyperlinks, Markdown links, and HTML anchors, and support writing samples in config for future UI expansion. A Groq API key is required for transforms.

## Command Mode

Typr supports Wispr Flow-style Command Mode. Hold Control+Cmd+M, speak an instruction, then release. If text is highlighted, Typr uses the spoken instruction to replace the selection. If no text is highlighted, Typr generates the requested answer or content and inserts it at the cursor. Press Escape while recording or processing Command Mode to cancel.

Selections over 1,000 words are rejected. If the generated result is unchanged from the selected text, Typr shows `Your text looks good.` instead of replacing it. If Typr cannot paste the generated result, it leaves the result on the clipboard so you can paste manually with Cmd+V. A Groq API key is required for Command Mode.

## Flow Styles

Typr supports Wispr Flow-style tone presets for Personal, Work, Email, and Other categories. Desktop defaults are Formal for every category. Very Casual is limited to Personal messages, and Excited is available for Work, Email, and Other.

When automatic category detection is enabled, Typr checks the focused app at the start of dictation and applies the matching style for supported messaging apps, work apps, and email clients, including common browser-based Gmail, Outlook, Proton Mail, Google Docs, Notion, Jira, Slack, Teams, Zoom, LinkedIn, WhatsApp, Telegram, Signal, Messenger, and Discord contexts. If macOS does not return app context, Typr uses the configured fallback category. Styles currently apply to `Polished` cleanup.

## Vibe Coding

Typr supports a local version of Wispr Flow-style file tagging. Add filenames in Settings, one per line, then dictate phrases like:

```text
Can you fix index dot ts please
Can you explain this code, tag my python script
Look at cursor formatting for the styles
```

Typr converts matching phrases to `@index.ts`, `@my_python_script.py`, or `@cursorFormatting.ts` before paste. File tagging is on by default and can be disabled in Settings. If a replacement rule changes the transcript, Typr skips file tagging for that dictation, matching Flow's documented behavior.

When Typr detects Claude Code or Codex in Terminal, iTerm, Warp, Cursor, Windsurf, or VS Code, it automatically pastes long dictations in smaller chunks: Claude Code above 800 characters or 3+ newlines, and Codex above 1,000 characters.

At dictation start, Typr reads visible code context from the frontmost Cursor, Windsurf, or standard VS Code editor accessibility tree. It extracts likely function, class, type, and variable names from JavaScript, TypeScript, Python, Java, Swift, C, C++, Rust, and Go-shaped code, skips identifiers longer than 50 characters, and merges those symbols with configured Settings symbols. In Cursor, Windsurf, and standard VS Code editor tabs, Typr matches exact symbols and natural speech variants such as `clear pasteboard` -> `clearPasteboard`, then wraps the code symbol in backticks. Configured symbols remain available as a manual fallback.

Typr also extracts visible filenames from Cursor and Windsurf tabs, sidebars, and window titles, caches recently seen filenames across dictation sessions, and merges them with configured Settings files. File tagging still requires an extension, prefers longer filename matches, and remains disabled in terminal windows and when a replacement rule changed the transcript.

## Permissions

- Microphone permission is required for recording.
- Accessibility permission is required for paste keystroke injection.

## Configuration

All settings are accessible from the tray icon. Config is stored at:

```sh
~/Library/Application Support/typr/config.json
```

Logs are written to:

```sh
~/Library/Application Support/typr/typr.log
```
