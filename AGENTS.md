# AGENTS.md

This file provides guidance to AI coding assistants working with code in this repository.

It holds what every change needs; what each module does, and why, stands in one file per area under `docs/architecture/`.

## Where to Read First

Before you change code in an area, read its file; where two fit, read both. For a name you know, `grep -l "<name>" docs/architecture/*.md` says which file describes it. Each file has one item per source file or folder, on one line that may be thousands of characters long.

- `docs/architecture/keys.md` - before you touch what a key press does: start, hold, end and instruction shortcuts, the whole app's shortcuts, their registration (`src-tauri/src/shortcut/`), the main key's release, Secure Input, the fields that record a combination; also the overlay's and the tray's code in `src-tauri/src/` and the word lists' check
- `docs/architecture/keys-sent.md` - the keys DanyWhere sends itself after a text (`own_keys`) and the keys typed during a dictation, held back and let out (`typed_keys`)
- `docs/architecture/workflow.md` - a profile's workflow in the core: the run, checks, circles without a recording, storing
- `docs/architecture/workflow-page.md` - the page "Workflow" (`src/components/settings/workflow/`): what it shows and changes, templates, its keyboard, "Find"
- `docs/architecture/workflow-page-core.md` - what the program does for that page (`workflow/edit*`, `workflow/page*`): changing one box, what goes along, "Undo", the templates
- `docs/architecture/workflow-diagram.md` - the drawer of workflow diagrams (`src/lib/workflowDiagram/`): layout, worker, elkjs
- `docs/architecture/dictation.md` - the coordinator, the dictation flow, the steps at a dictation's end, spoken instructions, the recorder (`danywhere-audio`), sounds, the live overlay and whose turn the overlay is, delivery
- `docs/architecture/collected-context.md` - pieces: "Add to Text", "Add to Context", the selection read on request, their sign on the overlay, their files and tables
- `docs/architecture/language-model.md` - post-processing (`danywhere-llm`): the request's form, the answer's check, prompts, providers, OpenRouter, the local model (`src-tauri/src/local_llm/`), sign-ins with a provider
- `docs/architecture/words-and-names.md` - which terms and names a request or a recognition gets, the first setup's names
- `docs/architecture/speech-recognition.md` - `danywhere-transcription` and the speech helper: models, downloads, language detection, failures, History's background jobs
- `docs/architecture/servers.md` - DanyWhere and Sharplight servers (`danywhere-server`, the links to them, the sign-in), the pages Server and Models, and what tells where speech and text go: the tray's line, the footer, the overlay's cloud and ➤
- `docs/architecture/history.md` - History: database (`danywhere-storage`), search, clearing, recordings, what was sent to whom, the page
- `docs/architecture/settings.md` - a new or changed setting, migrations, the settings file, profiles, "Reset All Settings"
- `docs/architecture/notices.md` - a new or changed error or warning for the user
- `docs/architecture/windows.md` - the main, the settings, the manual and the editor window, ways between pages, closing, Quit, the tray's menu, macOS's menu bar
- `docs/architecture/updates.md` - updates, release notes in the app, a package replaced while DanyWhere runs, restarts
- `docs/architecture/platform.md` - `danywhere-platform`: clipboard, pasting and typing, input method, Accessibility, what the system says
- `docs/architecture/app.md` - start and wiring, command line, headless runs, signals, log, "Report a Problem", and the notes on macOS, Windows, Linux, Nix and the test builds
- `docs/architecture/frontend.md` - `src/`: shared fields, stores, hooks, onboarding, the Content-Security-Policy, component tests
- `docs/architecture/layers.md` - crates and their dependencies, the lists of `check:layers`, Rust test helpers, the libraries

**Keeping this up:** a change to a module changes its item in the area's file; only a rule that holds beyond its module comes here, in a sentence. `bun run check:docs` fails when this file grows past 40,000 bytes or an area's file past 60,000, when a file under `docs/architecture/` has no line above or a line no file, and on what assistants would load by themselves: an `AGENTS.md`, `CLAUDE.md` or the like in a subfolder, or an `@` reference to a file in this one. The most important comes first here, since some assistants cut a long file off.

## Development Commands

**Prerequisites:**

- [Rust](https://rustup.rs/) (latest stable)
- [Bun](https://bun.sh/) package manager
- Only for the local post-processing model: the [.NET SDK](https://dotnet.microsoft.com/download) named in `src-llm-host/global.json`, to build the helper `src-llm-host/` (see [BUILD.md](BUILD.md#the-local-model-helper-src-llm-host))
- For speech recognition on this computer: the same .NET SDK (`src-live-host/global.json`) and the Sharplight packages that `src-live-host/sharplight.lock` pins, to build the speech helper `src-live-host/` (see [BUILD.md](BUILD.md#the-speech-helper-src-live-host)); without it the app dictates through a server only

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

**Tests and checks (run before committing):**

```bash
(cd src-tauri && cargo test --workspace)   # every crate; plain `cargo test --lib` tests only the app crate
bun run check:layers        # no crate reaches past its layer
bun run check:translations  # every locale has every key
bun run check:language-names  # the tray's language names are the window's, for every locale
bun run check:cjk-font      # the font for language names and samples (Windows, Linux) has every character of them
bun run check:docs          # every path AGENTS.md, CONTRIBUTING.md and BUILD.md name exists
bun run check:version       # every place names the version src-tauri/tauri.conf.json names
bun run check:workflows     # the workflows keep secrets away, pin Bun and keep to the lockfiles
bun run test:components     # component tests (see Component tests)
scripts/check-windows/check.sh check -p <crate> --all-targets  # Linux only: compiles, doesn't test, the code for Windows (BUILD.md, "Compile for Windows on Linux")
```

**Models:** nothing to download for development. The voice activity detector, Earshot, carries its model in its crate. Speech models are not part of the repository: the app downloads the one the user picks (see [Application Flow](#application-flow)).

For detailed platform-specific build setup, see [BUILD.md](BUILD.md).

## Architecture Overview

DanyWhere is a cross-platform desktop speech-to-text application built with Tauri 2.x (Rust backend + React/TypeScript frontend). It began as a fork of [Handy](https://github.com/cjpais/Handy) and is an independent project now; a few internal names still carry Handy's name.

### Backend Layers (crates)

The Rust backend is split into crates by layer. Logic lives in the core and reaches the outside world only through ports (traits); adapters implement the ports for one kind of outside world; the app crate wires everything to Tauri. `bun run check:layers` (`scripts/check-layers.ts`, run by the `test` workflow) fails when a crate reaches past its layer.

- **app** (`src-tauri/`, crate `danywhere`): Tauri commands, windows, tray, overlay, shortcut registration, wiring, the ports' app side. May depend on every crate below.
- **`danywhere-server`**: the server program, without a window. Core, transcription, audio, storage, `danywhere-llm`; no Tauri.
- **`danywhere-llm`** (post-processing, the providers' client, the local model's start), **`danywhere-platform`** (everything asked of the operating system), **`danywhere-audio`** (devices, recorder, sounds), **`danywhere-storage`** (History, recordings, settings file): core only.
- **`danywhere-transcription`** (models, recognition, the links to servers): core and audio.
- **`danywhere-core`** (settings, profiles, the dictation's flow and decisions, the ports): none of the above; no Tauri, no OS bindings, no network, audio, engine or database libraries.

**Rules for new code:**

1. New logic takes no `AppHandle`. It gets values (settings, paths) and ports passed in. An `AppHandle` exists only in commands, wiring and app-side adapters.
2. Settings are written only through `update_settings` (under its lock). `get_settings` and `update_settings` are in `src-tauri/src/settings_store.rs`; new calls of them belong in commands and adapters only. `SettingsFile::write` is called by `settings::update` only, and by the migrations' write-back when they load the file (`src-tauri/crates/danywhere-core/src/settings/migrations.rs`), under the same lock.
3. No new global state (`static` with a mutex, or thread-local) for domain data.
4. Every event between the backend and the windows is typed (`tauri_specta::Event`, in `src-tauri/src/app_events.rs` and registered in `collect_events!` in `src-tauri/src/lib.rs`): never `emit("name", …)` or `listen("name", …)` with a name typed by hand. The windows listen through `events.<name>` of `src/bindings.ts`, and component tests send them with `emitEvent` (`src/test/bindings-mock.ts`).
5. A command holds no logic: get the state, call a core function, map the result.
6. Platform code sits behind a trait, not as a `cfg` block inside logic.
7. A file grown past 2000 lines is split by responsibility the next time it is worked on.
8. Nothing is told, no port called back and no other thread waited for while a lock is held that a listener may want (the tray, a notice or Tauri's shortcut plugin may wait for the main thread), and a wait for another thread of ours has a time limit and names in the log what it gave up on; the shortcuts are registered and let go of on one thread of their own, in the order asked for (`src-tauri/src/shortcut/work.rs`), never waited for on the main thread, and the tests that hold two threads at the two ends are `src-tauri/src/shortcut/work/tests.rs`, `src-tauri/crates/danywhere-platform/src/secure_input/main_thread_tests.rs`, and in `src-tauri/crates/danywhere-storage/src/settings_disk/tests.rs`, `src-tauri/crates/danywhere-storage/src/history_open.rs` and `src-tauri/crates/danywhere-transcription/src/sharplight_client/tests.rs` the tests named after a lock let go of, a try that tells and the map read while the link changes.

**What `bun run check:layers` refuses:** a dependency past these layers and any new direct dependency of the core that isn't on its list; a second kind of outside world in an adapter; in the core a process, file or socket API or a platform `cfg` outside tests; `test-support` in a release build; an `AppHandle` under `crates/` or in an app file that isn't listed as wiring or adapter (rule 1); an event sent or listened to by a name typed by hand, or missing from `collect_events!` (rule 4); one more global state or a file longer than its ceiling (rules 3 and 7). Its lists, each entry with its reason, are in `scripts/check-layers/rules.ts`. Rules 2, 5 and 6 no script can check: a reviewer has to.

**Ports and `AppSide`:** a port is a trait in the core (`EventSink`, `Surface`, `SettingsAccess`, `SettingsFile`, `JobHistory`, `NoticeStoreHost`, `Machinery`, …). The app can't implement a core trait for Tauri's `AppHandle` (the orphan rule, E0117), so it implements them on `app_ports::AppSide(AppHandle)` and passes `&AppSide::of(&app)` where a port is expected. `EventSinkExt` and `SurfaceExt` keep `app.send(…)` and similar calls working on an `AppHandle`. Tests use the core's fakes instead of an app.

**Rust tests:** fakes and helpers sit behind each crate's `test-support` feature (`#[cfg(any(test, feature = "test-support"))]`), which the app enables only as a dev-dependency. Tests run beside each other, so use the shared helpers (`docs/architecture/layers.md` says why):

- a program a test writes and starts: `test_program::write`, never `std::fs::write`
- an address where nobody listens: `test_ports::refused_address()`, never a port bound and let go of
- a provider or another HTTP server on this computer: `llm_test_server::llm_server` or `http_server`, which answer only below a path of their own
- a dictation's end: `FakePorts::expect_finished`; a real History in a dictation test: `HistoryManager::open_without_flushes`

**Where things go:** a new command goes into `commands/<domain>.rs` and is registered in `collect_commands!` in `src-tauri/src/lib.rs`; its logic goes into the core. A new top-level module in the app is wiring or an adapter; if it decides anything, the deciding part belongs in the core.

### Rules That Reach Beyond Their Module

The file of `docs/architecture/` named behind each explains it.

- **Settings:** a new setting is sorted into what "Reset All Settings" does with it (`src-tauri/crates/danywhere-core/src/settings/reset.rs`), and a change of the settings model needs the settings file of the version it ships in (`src-tauri/crates/danywhere-storage/settings-files/README.md`); a test fails for either (`settings.md`). Its row is found by the search in the settings: a setting of the app needs its entry in `src/lib/settingsIndex.ts`, or a test names it (`windows.md`).
- **Older versions** still open the database: a new table or column of History comes without raising `user_version` (`history.md`, `collected-context.md`).
- **Stored keys** never reach a window: a command or event that carries settings or a profile hands them through `settings_store::settings_for_window` or `profile_for_window` (`settings.md`; `scripts/window-secrets.test.ts`).
- **`SettingsChanged`** is sent from one place, after each stored change; nobody else sends it (`settings.md`).
- **The log** holds no text a person dictated, collected or typed and no words of an answer from outside: say its length and code with `danywhere_core::log_without_words` (`app.md`; `scripts/log-words.test.ts`). `Debug` output and errors hold none of the pieces' texts or window titles either (`collected-context.md`), and a key typed as such leaves no line at all (`keys.md`; `scripts/tapped-key-log.test.ts`).
- **A dictation's text never waits for the database:** what reads or writes History before the text goes in is a job of the port `History::for_history` or has a short limit (`dictation.md`). Every write to History runs in `HistoryManager::write` (a clearing's long one in `step_on`), never on the main thread (`history.md`).
- **The clipboard:** every access to a macOS pasteboard takes its turn (`pasteboard_turn::in_turn`), and a copy made for the person goes through `Copies`, in a window through `copyText` of `src/lib/clipboard.ts` (`platform.md`).
- **A new part of a request to a language model** also belongs into `src-tauri/crates/danywhere-core/src/prompt_along.rs` and its two tests, which name what goes along (`language-model.md`); a value a DanyWhere server must not leave out is named under the job's `requires` (`servers.md`); a request to OpenRouter gets its fields from `openrouter_way.rs` alone (`language-model.md`).
- **Showing a page:** the backend asks with `places::open`, a window with `openLocation` (`src/stores/navigationRequestStore.ts`) or, inside the settings, `goTo` (`src/SettingsWindow.tsx`), so that the field being left is stored first; a new command such a field saves with is wrapped in `saving` (`src/lib/fieldSaves.ts`; `windows.md`).
- **Three windows:** every event reaches each of them, so a window shows what the backend holds. One that opens later listens first and then asks what is under way; what is to be read once is said by the window the backend names (`windows.md`).
- **Text a person typed and hasn't saved** belongs to the profile it was typed for and holds up a restart: `useDraft` for a field stored when it is left, `useScopedDraft` for what waits for an Enter or a button, never a plain `useState` (`frontend.md`); `data-saves-on-blur`, `data-not-a-draft` and `data-saved-text` mark the other fields (`updates.md`).
- **A field for a key or a password** whose text can be shown carries `data-secret`, so that "Add to Text" and "Add to Context" never take it; every new text field is sorted in `src/lib/ownSelection.test.tsx` (`collected-context.md`).
- **The four lists of keys, `post_process_mode` and `word_list_llm_check`:** a command that changes them goes through `guardWorkflows` (`src/stores/workflowGuardStore.ts`), since a workflow the person changed takes only what the change says, or can't take it at all, and a reset may take the last thing from a profile that made its workflow its own (`workflow-page.md`). The lists never make a workflow a person changed anew (`workflow.md`).
- **What can happen in a workflow** stands in `src-tauri/crates/danywhere-core/src/workflow/workflow-rules.json`, and only `workflow/evaluator.rs` carries it out: whoever needs to know which event a key can have, what is possible in a state or when it is at rest asks there and has no rule of its own (`workflow.md`).
- **A picture of a workflow,** for a proposal too, is drawn only with `bun scripts/workflow-draw.ts <model.json>`, never by hand or by a drawer of its own (`workflow-diagram.md`).
- **A rule that stands in Rust and in the window** is held to one table of cases both sides' tests read, such as `src-tauri/crates/danywhere-core/src/key_sides_cases.json` (`keys.md`).
- **What a window may load** is the Content-Security-Policy: a new source needs its reason in `scripts/webview-policy.ts`, then `bun run build` and `bun scripts/check-csp-in-browser.ts` (`frontend.md`).
- **What leaves the Windows package** goes onto the list in `src-tauri/nsis/old-files.nsh`, or an update leaves it in the program's folder (`app.md`).
- **A key shown to the person** is written by `formatKeyCombination`, which calls it what this keyboard has printed on it, or, where it goes by the letter (a window's own keys, the paste's), by `formatWindowKeys`; the stored name is never shown by itself (`keys.md`).
- **The names of the pieces:** what the code calls collected context is "Pieces" in every text for the user, "Bausteine" in German (`collected-context.md`; `check:translations`).

### Application Flow

A shortcut starts the recorder; voice activity detection leaves out the silence; the selected model turns the speech into text, in the speech helper on this computer or on a server; a language model reworks it where the profile says so; the text goes to History and into the application in front. The app downloads its models itself, when the user asks for one. Each step is in `docs/architecture/dictation.md`.

## Error notices

`notices::raise` is the one way to report a failure that happens while the user isn't looking at the settings window: no new event, toast or overlay state for one. `docs/architecture/notices.md` has each step and rule in full; read it before you add one.

1. Add a `NoticeCode` in `src-tauri/crates/danywhere-core/src/notices.rs` with its level (**Error**: nothing came out, or DanyWhere can't do its job; **Warning**: the user got a result, but not the one they set up), its title in `NoticeCode::tray_title` and its cause (`Person` where the person can put it right, `App` where it is DanyWhere's fault).
2. Add its title as `errors.<name>Title` in every locale (`src/i18n/locales/`), in Title Case, at most 215px of 12px text for a dictation's notice.
3. Map the code in `NOTICE_DISPLAY` in `src/lib/notices.ts`.
4. Call `notices::raise(&AppSide::of(app), Notice::new(code, source))` where the failure happens, and regenerate `src/bindings.ts` by running the app in debug.

Rust sends codes, never display strings; `with_detail` is for what only Rust knows. When a source next succeeds, call `notices::clear` before raising anything about that session. A dictation's notice replaces the overlay, so raise instead of hiding it (`raise_without_overlay` where a newer session owns it). A message that begins in the window goes through `notify` in `src/stores/noticeStore.ts`, the app's only toast.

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

**A provider's name in a sentence** stands in the quotation marks of the language (user, 2026-12-22), so a provider of one's own doesn't read as part of the sentence; a name that stands alone (a list's entry, a heading of its own, a field) stays bare. A text whose placeholder is always a post-processing provider carries the marks itself; one whose placeholder may also be a server, a host or DanyWhere's server, or carries the name with its model or country, gets the name quoted by the code through `tray.providerInSentence` (`providerInSentence` in `src/lib/displayNames.ts`; the tray's line by `LineRecipient::Provider` in `src-tauri/src/tray/place_line.rs`). `src/i18n/providerQuotes.test.ts` holds each locale's marks and which texts go which way.

For translation contribution guidelines, see [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Component tests

Pages and components are tested in a DOM (happy-dom) with `@testing-library/react`, as `<Component>.test.tsx` beside the component, with `bun:test`; logic that needs no component is a standalone `*.test.ts` script (`bun <file>`). `docs/architecture/frontend.md` describes the helpers in `src/test/`; read it before you write one.

```bash
bun run test:components            # every *.test.tsx under src/
bun test ProfileOverview           # files whose path contains the filter
```

- Render with `renderPage` and `settingsWith`, answer commands with `mockCommand`, read them with `callsOf`, send events with `emitEvent`. The texts are the real English ones.
- **Never hand an element to `expect`:** a failure prints the whole window, over a gigabyte of log. Compare with `expectSame`, `expectNotSame` and `expectSameList` (`src/test/same.ts`).
- Expect `rawTextIn()` to be `[]`: no unfilled placeholder, translation key or internal id on the page.
- All files run in one process in no fixed order: no test may count on another having run before it.
- happy-dom lays nothing out. After a change to the sidebar, History's head, the footer, the bar over the models, the pages Workflow or Post Process, or their texts, run `bun run build` and `bun scripts/check-window-fit-in-browser.ts`. After a change to any page or dialog run `bun scripts/check-window-sizes-in-browser.ts`: at 200 % (⌘+) the smallest window has 360 × 300 pixels, and everything has to hold there (`narrow`, `low` and `max-stage` in `src/App.css`). After a change to what stands above History's list run `bun scripts/check-history-undo-in-browser.ts`: the list must not move under the mouse. After a change to where the form and the diagram of the page Workflow lie, or to what stands above them, run `bun scripts/check-workflow-still-in-browser.ts`: neither may move as a box is added, deleted or brought back, and `bun scripts/check-workflow-undo-in-browser.ts`: a transition brought back by Undo lies in sight, not under the open form.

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

## Platform Notes

The notes for each system and for the test builds are in `docs/architecture/app.md`, and so are the command line's flags.

- **Environment variables** are named `DANYWHERE_*`. Up to 0.6.2 they were `HANDY_*`; `utils::env_var_os` and `utils::env_flag_enabled` read the new name and fall back to the old one, and a test fails on code that reads a `HANDY_*` name directly. `DANYWHERE_LLM_HOST` and `DANYWHERE_LIVE_HOST` each name a program to try before the one inside the app (the local model's helper, the speech helper), only in a debug build and in the test builds Dev and NoAX; an installed release starts its own helpers alone and logs that the variable doesn't count (`danywhere_core::named_helper`, [BUILD.md](BUILD.md))

## Troubleshooting

For users, the manual's troubleshooting chapters (`docs/manual/src/content/docs/troubleshooting/`, linked from the app through `MANUAL_PAGES` in `src/lib/manual.ts`); for known limitations and technical workarounds, [docs/troubleshooting/README.md](docs/troubleshooting/README.md). Don't link Handy's documentation for DanyWhere questions: it describes a different app.

## GitHub workflow for AI coding assistants

This repository is DanyWhere, an independent project that began as a fork of [Handy](https://github.com/cjpais/Handy). Its contribution rules are its own; issues, pull requests and translations for DanyWhere go here, not to Handy.

- **Opening a PR or issue here:** read [`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md) or the matching template in [`.github/ISSUE_TEMPLATE/`](.github/ISSUE_TEMPLATE/) and fill in every section; tick the AI-assistance box when it applies.
- **Before a pull request:** see [CONTRIBUTING.md](CONTRIBUTING.md) for the checks to run.
- **Translations:** see [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

**Commits:** Use conventional commit prefixes (`feat:`, `fix:`, `docs:`, `refactor:`, `chore:`). Focus the message on _why_, not _what_.
