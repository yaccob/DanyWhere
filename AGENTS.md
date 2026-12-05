# AGENTS.md

This file provides guidance to AI coding assistants working with code in this repository.

## Development Commands

**Prerequisites:**

- [Rust](https://rustup.rs/) (latest stable)
- [Bun](https://bun.sh/) package manager

**Core Development:**

```bash
# Install dependencies
bun install

# Run in development mode
bun run tauri dev
# If cmake error on macOS:
CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run tauri dev

# Build for production
bun run tauri build

# Frontend only development
bun run dev        # Start Vite dev server
bun run build      # Build frontend (TypeScript + Vite)
bun run preview    # Preview built frontend
```

**Linting and Formatting (run before committing):**

```bash
bun run lint              # ESLint for frontend
bun run lint:fix          # ESLint with auto-fix
bun run format            # Prettier + cargo fmt
bun run format:check      # Check formatting without changes
bun run format:frontend   # Prettier only
bun run format:backend    # cargo fmt only
```

**Model Setup (Required for Development):**

```bash
mkdir -p src-tauri/resources/models
curl -L -o src-tauri/resources/models/silero-vad-v6.2-F32.gguf https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/resolve/main/silero-vad-v6.2-F32.gguf
```

For detailed platform-specific build setup, see [BUILD.md](BUILD.md).

## Architecture Overview

DanyWhere is a cross-platform desktop speech-to-text application built with Tauri 2.x (Rust backend + React/TypeScript frontend). It began as a fork of [Handy](https://github.com/cjpais/Handy) and is an independent project now; a few internal names still carry Handy's name.

### Backend Layers (crates)

The Rust backend is split into crates by layer. Logic lives in the core and reaches the outside world only through ports (traits); adapters implement the ports for one kind of outside world; the app crate wires everything to Tauri. `bun run check:layers` (`scripts/check-layers.ts`, run by the `test` workflow) fails when a crate reaches past its layer.

| Crate                                                | Holds                                                                                                                                                                                                                                                                                                                                                   | May depend on                                                                                |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| app (`src-tauri/`, crate `danywhere`)                | all Tauri commands (`commands/<domain>.rs`), windows, tray, overlay, shortcut registration, wiring in `lib.rs`, the ports' app side (`AppSide`, `app_ports/`), settings file and events through Tauri, autostart, updater, license notices; for now also the LLM client, local models and sign-ins, until `danywhere-llm` follows the Sharplight engine | every crate below                                                                            |
| `danywhere-platform`                                 | Accessibility, input method, reading the selection, window titles, clipboard, pasting and key presses, Secure Input, primary selection, system languages and memory                                                                                                                                                                                     | core                                                                                         |
| `danywhere-audio`                                    | `audio_toolkit` (devices, resampling, VAD), the recorder, feedback sounds                                                                                                                                                                                                                                                                               | core                                                                                         |
| `danywhere-transcription`                            | models and downloads, the transcription manager and jobs, the engine supervisor, language detection                                                                                                                                                                                                                                                     | core, audio, storage                                                                         |
| `danywhere-storage`                                  | History in SQLite, the recording files and the settings file (`settings_disk`: atomic writes, backups, an unreadable file set aside)                                                                                                                                                                                                                    | core                                                                                         |
| `danywhere-core` (`src-tauri/crates/danywhere-core`) | the settings model and its migrations, profiles and layers, start, end and instruction shortcuts, prompts, word lists, History versions and search, the dictation flow and start, the coordinator, delivery logic, notices; the ports for everything outside                                                                                            | none of the above: no Tauri, no OS bindings, no network, audio, engine or database libraries |

**Rules for new code:**

1. New logic takes no `AppHandle`. It gets values (settings, paths) and ports passed in. An `AppHandle` exists only in commands, wiring and app-side adapters.
2. Settings are written only through `update_settings` (under its lock). New calls of `get_settings`/`write_settings` belong in commands and adapters only.
3. No new global state (`static` with a mutex, or thread-local) for domain data.
4. New events are typed, not `emit("name", json!(…))`.
5. A command holds no logic: get the state, call a core function, map the result.
6. Platform code sits behind a trait, not as a `cfg` block inside logic.
7. A file grown past 2000 lines is split by responsibility the next time it is worked on.

**Ports and `AppSide`:** a port is a trait in the core (`EventSink`, `Surface`, `SettingsAccess`, `SettingsFile`, `NoticeStoreHost`, `Machinery`, …). The app can't implement a core trait for Tauri's `AppHandle` (the orphan rule, E0117), so it implements them on `app_ports::AppSide(AppHandle)` and passes `&AppSide::of(&app)` where a port is expected. `EventSinkExt` and `SurfaceExt` keep `app.send(…)` and similar calls working on an `AppHandle`. Tests use the core's fakes instead of an app.

**Test helpers across crates:** `cfg(test)` doesn't cross crate boundaries, so each crate puts its fakes and test helpers behind a `test-support` feature (`#[cfg(any(test, feature = "test-support"))]`). The app enables it only as a dev-dependency, so release builds don't contain them.

**Where things go:** a new command goes into `commands/<domain>.rs` and is registered in `collect_commands!` in `lib.rs`; its logic goes into the core. A new top-level module in the app is wiring or an adapter; if it decides anything, the deciding part belongs in the core.

### Backend Structure (src-tauri/src/)

- `lib.rs` - Main entry point, Tauri setup, manager initialization
- `managers/` - Core business logic:
  - `audio.rs` - Audio recording and device management
  - `model.rs` - Model downloading and management
  - `transcription.rs` - Speech-to-text processing pipeline
  - `history.rs` - Transcription history storage
- `audio_toolkit/` - Low-level audio processing:
  - `audio/` - Recording sink (VAD, levels, live streaming feed), output devices, WAV I/O
  - `vad/` - Voice Activity Detection (Silero VAD)
- `commands/` - Tauri command handlers for frontend communication
- `cli.rs` - CLI argument definitions (clap derive)
- `shortcut.rs` - Global keyboard shortcut handling
- `settings_store.rs` - Opens the settings file (`danywhere-storage`'s `settings_disk`) and reports what it found (the settings model is `danywhere-core`'s `settings/`)
- `notices` - Background errors for the user live in `danywhere-core`'s `notices.rs` (see [Error notices](#error-notices))
- `overlay.rs` - Recording overlay window (platform-specific)
- `signal_handle.rs` - `send_transcription_input()` reusable function
- `utils.rs` - Platform detection helpers

### Frontend Structure (src/)

- `App.tsx` - Main component with onboarding flow
- `components/` - React UI components:
  - `settings/` - Settings UI
  - `model-selector/` - Model management interface
  - `onboarding/` - First-run experience
  - `overlay/` - Recording overlay UI
  - `update-checker/` - App update notifications
  - `shared/`, `ui/`, `icons/`, `footer/` - Shared components
- `hooks/useSettings.ts` - Settings state management hook
- `stores/settingsStore.ts` - Zustand store for settings
- `bindings.ts` - Auto-generated Tauri type bindings (via tauri-specta)
- `overlay/` - Recording overlay window entry point
- `lib/notices.ts` - Maps each notice code to its text
- `stores/noticeStore.ts` - The one place notices are handled: what's active and what's on screen
- `components/notices/NoticePanel.tsx` - The one place notices are drawn, as a toast or the full list
- `lib/types.ts` - Shared TypeScript type definitions
- `test/` - The component test environment (see [Component tests](#component-tests))

### Key Architecture Patterns

**Manager Pattern:** Core functionality organized into managers (Audio, Model, Transcription) initialized at startup and managed via Tauri state.

**Command-Event Architecture:** Frontend → Backend via Tauri commands; Backend → Frontend via events.

**Pipeline Processing:** Audio → VAD → Whisper/Parakeet → Text output → Clipboard/Paste

**State Flow:** Zustand → Tauri Command → Rust State → Persistence (`settings_store.json`, through `danywhere-storage`'s `settings_disk`)

### Technology Stack

**Core Libraries:**

- `transcribe-cpp` - Local speech recognition (Whisper, Parakeet, Moonshine, SenseVoice, etc.; GGML/GGUF) with GPU acceleration
- `handy-recorder` - Microphone capture: device selection, resampling to 16 kHz, failure detection
- `transcribe-cpp` (Silero VAD v6, CPU-only, in-process) / `earshot` - Voice Activity Detection
- `handy-keys` - Global keyboard shortcuts
- `rodio` - Audio playback for feedback sounds

### Application Flow

1. **Initialization:** App starts minimized to tray, loads settings, initializes managers
2. **Model Setup:** First-run downloads preferred Whisper model (Small/Medium/Turbo/Large)
3. **Recording:** Global shortcut triggers audio recording with VAD filtering
4. **Processing:** Audio sent to Whisper model for transcription
5. **Output:** Text pasted to active application via system clipboard

### Settings System

Settings are stored in `settings_store.json` in the app's data folder, written atomically, with backups in `settings-backups` beside it; a file that can't be read is set aside, never overwritten (`danywhere-storage`'s `settings_disk`). They hold:

- Keyboard shortcuts (configurable, supports push-to-talk)
- Audio devices (microphone/output selection)
- Model preferences (Small/Medium/Turbo/Large Whisper variants)
- Audio feedback and translation options

### Single Instance Architecture

The app enforces single instance behavior — launching when already running brings the settings window to front rather than creating a new process. Remote control flags (`--toggle-transcription`, etc.) work by launching a second instance that sends args to the running instance via `tauri_plugin_single_instance`, then exits.

## Error notices

`notices::raise` is the one way to report a failure that happens while the user isn't looking at the settings window. Don't add a new event, toast or overlay state for one. A new error should take a few lines and need no new UI.

**Adding a new error:**

1. Add a `NoticeCode` in `src-tauri/crates/danywhere-core/src/notices.rs`, with its level in `NoticeCode::level` and its title in `NoticeCode::tray_title`. **Error** means nothing came out, or DanyWhere can't do its job. **Warning** means the user got a result, but not the one they set up.
2. Add the title as `errors.<name>Title` in `src/i18n/locales/en/translation.json`, in Title Case and using the app's terms, then add the key to the other locales (`bun run check:translations` fails otherwise). The `Title` suffix is what makes `build.rs` give the tray `strings.<name>_title`. A dictation title has to fit the overlay pill, at most 215px of 12px text.
3. Map the code to its title and optional explanation in `NOTICE_DISPLAY` in `src/lib/notices.ts`. TypeScript won't compile until you do.
4. Call `notices::raise` where the failure happens, and regenerate `bindings.ts` by running the app in debug:

```rust
notices::raise(
    &AppSide::of(app),
    Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation),
);
```

**Rules:**

- Rust sends codes, never display strings. Use `with_detail` for what only Rust knows, such as a model name or a raw error.
- DanyWhere keeps one notice per `NoticeSource`, and a newer one replaces it. A notice ends when its source next succeeds or when the user dismisses it in the footer. When a source next succeeds, call `notices::clear` before raising anything about that session, or the clear wipes the session's own notice.
- A message from the frontend goes through `notify` in `stores/noticeStore.ts`, the app's only toast. Without a `key` it's a click's result and ends with its pop-up, such as a failed copy. With one it stays in the footer until dismissed or cleared, such as a file DanyWhere can't read. It's text the frontend already translated, so it needs no `NoticeCode`, and it doesn't show in the tray.
- A dictation notice replaces the overlay, so call `raise` instead of hiding the overlay. If a newer session owns the overlay by then, call `raise_without_overlay`.
- A raised notice pops up in the window as a toast. Its X dismisses the notice; otherwise the toast times out and the notice stays in the tray and footer, where the user can bring it back up. During onboarding it pops up below the top bar, and the footer lists it once onboarding ends. Only dictation notices show on the overlay.

## Internationalization (i18n)

All user-facing strings must use i18next translations. ESLint enforces this (no hardcoded strings in JSX).

**Adding new text:**

1. Add key to `src/i18n/locales/en/translation.json`
2. Use in component: `const { t } = useTranslation(); t('key.path')`

**File structure:**

```
src/i18n/
├── index.ts           # i18n setup
├── languages.ts       # Language metadata
└── locales/
    ├── en/translation.json  # English (source)
    ├── de/, es/, fr/, ja/, ru/, zh/, ...
    └── ...
```

For translation contribution guidelines, see [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Component tests

Settings pages and other components are tested in a DOM (happy-dom) with `@testing-library/react`, without the app or a window. Use them for what a user sees and clicks: texts, state lines, names instead of ids, which command a click sends, where a jump goes. Logic that needs no component stays a standalone `*.test.ts` script (run with `bun <file>`).

```bash
bun run test:components            # every *.test.tsx under src/
bun test ProfileOverview           # files whose path contains the filter
```

**Writing one:** name it `<Component>.test.tsx` next to the component and use `bun:test` (`describe`, `test`, `expect`). The preload `src/test/setup.ts` (from `bunfig.toml`) gives every file a DOM and resets everything after each test.

- `renderPage(ui, { settings, scope, acceptWrites })` (`src/test/render.tsx`) renders with settings in the store and as `get_app_settings` answers them; `scope` is `DEFAULTS_SCOPE` or `{ kind: "profile", id }`; `acceptWrites` lets `set_profile_value` change what the next refresh reads. `press(element)` and `pressKeys("ControlLeft", "KeyE")` click and type and let what they start finish inside `act`. `raisedNotices()` lists the toasts raised with `notify`.
- `settingsWith({ defaults, profiles, app })` (`src/test/fixtures.ts`) builds layered settings: the defaults' values, each profile with its own fields (`own`) and entries (`ownEntries`). Use realistic ids (`profile_1795300000001`, `end_1795307930035`) so a leaked id shows.
- `visibleText()`, `isVisible(element)` and `rawTextIn()` (`src/test/visible.ts`) read only what the markup shows (happy-dom applies no stylesheet, so `hidden`, `aria-hidden` and the `hidden` attribute count as hidden). `rawTextIn()` lists every readable text, tooltips and labels included, that holds an unfilled `{{placeholder}}`, a translation key or an internal id; expect it to be `[]`.
- The texts are the real English locale (`src/test/i18n.ts`); `switchTestLanguage("de")` switches for one test.

**How `bindings.ts` is replaced:** `src/test/bindings-mock.ts` stands in for it (`mock.module` in the preload). Every command of the real `bindings.ts` exists, records its call and answers with a default by its return type (`{ status: "ok", data: [] }` for a list, `false`, `null`, …). In a test, `mockCommand("setProfileValue", async () => err("end-key-last"))` sets an answer, `callsOf("resetProfileEntry")` gives the arguments of each call, `emitEvent("noticesChanged", payload)` sends an event. Tauri plugins stay real; their IPC goes to Tauri's `mockIPC` (`src/test/tauri-mock.ts`: `mockIpc("plugin:dialog|open", …)`, `ipcCalls()`), and `setOsType("linux")` changes what `@tauri-apps/plugin-os` reports (macOS by default). A module that needs Vite's `import.meta.glob` gets a stand-in in the preload, as `src/i18n/index.ts` and the release notes do.

## Code Style

**Rust:**

- Run `cargo fmt` and `cargo clippy` before committing
- Handle errors explicitly (avoid unwrap in production)
- Use descriptive names, add doc comments for public APIs

**TypeScript/React:**

- Strict TypeScript, avoid `any` types
- Functional components with hooks
- Tailwind CSS for styling
- Path aliases: `@/` → `./src/`

## CLI Parameters

DanyWhere supports command-line parameters on all platforms for integration with scripts, window managers, and autostart configurations.

**Implementation:** `cli.rs` (definitions), `main.rs` (parsing), `lib.rs` (applying), `signal_handle.rs` (shared logic)

| Flag                     | Description                                                |
| ------------------------ | ---------------------------------------------------------- |
| `--toggle-transcription` | Toggle recording on/off on a running instance              |
| `--toggle-post-process`  | Toggle recording with post-processing on/off               |
| `--cancel`               | Cancel the current operation on a running instance         |
| `--start-hidden`         | Launch without showing the main window (tray icon visible) |
| `--no-tray`              | Launch without system tray (closing window quits the app)  |
| `--debug`                | Enable debug mode with verbose (Trace) logging             |

**Key design decisions:**

- CLI flags are runtime-only overrides — they do NOT modify persisted settings
- Remote control flags work via `tauri_plugin_single_instance`: second instance sends args, then exits
- `send_transcription_input()` in `signal_handle.rs` is shared between signal handlers and CLI

## Debug Mode

Access debug features: `Cmd+Shift+D` (macOS) or `Ctrl+Shift+D` (Windows/Linux)

## Platform Notes

- **macOS**: Metal acceleration, accessibility permissions required for keyboard shortcuts
- **Windows**: Vulkan acceleration, code signing. Implicit Vulkan layers (overlays, capture hooks) are disabled for the DanyWhere process via `VK_LOADER_LAYERS_DISABLE=~implicit~` set in `main.rs`; opt out with `DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS=1` or by setting `VK_LOADER_LAYERS_DISABLE` yourself
- **Linux**: OpenBLAS + Vulkan, limited Wayland support, overlay uses GTK layer shell (disable with `DANYWHERE_NO_GTK_LAYER_SHELL=1`)
- **Nix/NixOS**: the Nix package sets `DANYWHERE_DISABLE_UPDATER=1` to force-disable the self-updater at runtime without touching the persisted setting (self-update can't work against an immutable `/nix/store`)
- **Test builds (Dev, NoAX)**: started with `DANYWHERE_TEST_AUDIO_FILE=<absolute path>` (e.g. `open -g --env DANYWHERE_TEST_AUDIO_FILE=/path/to/dictation.wav "DanyWhere Dev.app"`), every recording plays that file at real-time pace instead of opening the microphone, so scripted checks need neither the microphone nor a quiet room (`danywhere_core::test_audio`, `danywhere_audio::test_audio`). A file that can't be read makes every recording fail rather than fall back to the microphone. Only the test builds' bundle identifiers honour it; the release ignores it
- **Environment variables** are named `DANYWHERE_*`. Up to 0.6.2 they were `HANDY_*`; `utils::env_var_os` and `utils::env_flag_enabled` read the new name and fall back to the old one, and a test fails on code that reads a `HANDY_*` name directly

## Troubleshooting

For users, the manual's troubleshooting chapters (`docs/manual/src/content/docs/troubleshooting/`, linked from the app through `MANUAL_PAGES` in `src/lib/manual.ts`); for known limitations and technical workarounds, [docs/troubleshooting/README.md](docs/troubleshooting/README.md). Don't link Handy's documentation for DanyWhere questions: it describes a different app.

## GitHub workflow for AI coding assistants

This repository is DanyWhere, an independent project that began as a fork of [Handy](https://github.com/cjpais/Handy). Its contribution rules are its own; issues, pull requests and translations for DanyWhere go here, not to Handy.

- **Opening a PR or issue here:** read [`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md) or the matching template in [`.github/ISSUE_TEMPLATE/`](.github/ISSUE_TEMPLATE/) and fill in every section; tick the AI-assistance box when it applies.
- **Before a pull request:** see [CONTRIBUTING.md](CONTRIBUTING.md) for the checks to run.
- **Translations:** see [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

**Commits:** Use conventional commit prefixes (`feat:`, `fix:`, `docs:`, `refactor:`, `chore:`). Focus the message on _why_, not _what_.
