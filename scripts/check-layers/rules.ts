// scripts/check-layers/rules.ts — The lists that scripts/check-layers.ts
// checks the backend against
//
// Everything here that allows or excuses something says why. A list only
// shrinks by itself: an entry that no longer matches anything fails the
// check, so it has to go when the code it excused is gone.
//
// The rules are numbered as in the check's messages (R1 to R9) and written
// in AGENTS.md, "Backend Layers (crates)".

export type DepKind = "normal" | "build" | "dev";

/** Where the rules are written, for the messages. */
export const RULES_FILE = "scripts/check-layers/rules.ts";
export const LAYERS_SECTION = 'AGENTS.md "Backend Layers (crates)"';

export const CORE = "danywhere-core";

/** The app crate (`src-tauri/`). */
export const APP = "danywhere";

/** Workspace crates an adapter crate may name besides the core. */
export const ALLOWED_ADAPTER_EDGES: Record<string, string[]> = {
  "danywhere-transcription": ["danywhere-audio", "danywhere-storage"],
  // The server holds its models in the transcription's helper process, and
  // gets the transcription's own two edges with it. It post-processes with
  // danywhere-llm, as the app does.
  "danywhere-server": [
    "danywhere-transcription",
    "danywhere-audio",
    "danywhere-storage",
    "danywhere-llm",
  ],
};

/** Crates the core must not reach at any depth of its normal dependencies. */
export const CORE_FORBIDDEN_ANYWHERE = [
  /^tauri/,
  /^objc2/,
  /^reqwest$/,
  /^cpal$/,
  /^transcribe/,
  /^enigo$/,
  /^arboard$/,
  /^rusqlite/,
  /^rdev$/,
  /^handy-keys$/,
  /^rodio$/,
  /^hf-hub$/,
];

/** OS bindings the core must not name itself. */
export const CORE_FORBIDDEN_DIRECT = [
  /^windows$/,
  /^windows-/,
  /^winreg$/,
  /^libc$/,
  /^core-foundation/,
  /^core-graphics/,
  /^block2$/,
  /^gtk/,
];

/** Crates no crate under crates/ may reach at any depth, in any kind of
 *  dependency (R2). */
export const ADAPTER_FORBIDDEN_ANYWHERE = [/^tauri/];

/** R1: the core's direct dependencies, each with what it is there for.
 *  Anything else fails, whatever its name, and so does an entry the core no
 *  longer names. */
export const CORE_DEPENDENCIES: Record<DepKind, Record<string, string>> = {
  normal: {
    anyhow: "errors with context",
    argon2: "deriving the key of the encrypted vault from a password",
    base64: "encoding keys and binary values as text",
    bitflags: "the modifier flags of the copied handy-keys types",
    chacha20poly1305: "encrypting the vault's secrets",
    chrono: "dates and times of History and the sign-ins",
    "ferrous-opencc": "converting between Chinese scripts",
    getrandom: "random bytes for keys and nonces",
    isolang: "ISO 639 names of the transcription languages",
    log: "log lines through the app's logger",
    natural: "word similarity for the word lists",
    once_cell: "lazily built constant tables",
    regex: "text rules of the post-processing and the word lists",
    serde: "the settings and every value on the wire",
    "serde-saphyr": "profiles exported and imported as YAML",
    serde_json: "the bundled catalog.json and JSON values",
    specta: "the derive for the types bindings.ts gets, without Tauri",
    strsim: "string distances for the word lists",
    tokio:
      "the async runtime, its timers and channels (and, as a known breach, the transcription hook's process)",
    toml: "the bundled model_selection.toml and local-models.toml",
    zeroize: "wiping secrets from memory",
  },
  build: {
    serde_json: "build.rs reads the tray's texts from the locales",
  },
  dev: {
    tempfile: "temporary folders in tests",
    tokio: "the async tests' runtime",
  },
};

/** R3: the kinds of outside world, each as the libraries that reach it. */
export const WORLDS: Record<string, RegExp[]> = {
  network: [
    /^reqwest/,
    /^hf-hub$/,
    /^hyper/,
    /^ureq$/,
    /^tokio-tungstenite$/,
    /^tungstenite$/,
    /^async-tungstenite$/,
    /^isahc$/,
    /^curl/,
    /^attohttpc$/,
    /^surf$/,
    /^h2$/,
    /^h3/,
    /^quinn/,
    /^websocket$/,
    /^awc$/,
    /^tiny_http$/,
    /^axum$/,
    /^warp$/,
    /^actix-web$/,
  ],
  database: [
    /^rusqlite/,
    /^libsqlite3-sys$/,
    /^sqlx/,
    /^diesel/,
    /^sled$/,
    /^redb$/,
    /^rocksdb$/,
    /^postgres$/,
    /^tokio-postgres$/,
    /^mysql/,
    /^sea-orm/,
    /^duckdb$/,
    /^lmdb/,
    /^heed$/,
  ],
  "audio devices": [
    /^cpal$/,
    /^rodio$/,
    /^handy-recorder$/,
    /^objc2-core-audio/,
    /^coreaudio/,
    /^alsa/,
    /^libpulse/,
    /^pulse/,
    /^jack$/,
    /^portaudio/,
    /^wasapi$/,
    /^oboe$/,
    /^pipewire/,
  ],
  "keys and clipboard": [
    /^enigo$/,
    /^arboard$/,
    /^rdev$/,
    /^handy-keys$/,
    /^clipboard/,
    /^copypasta/,
    /^device_query$/,
    /^inputbot$/,
    /^global-hotkey$/,
    /^x11-clipboard$/,
    /^wl-clipboard/,
    /^livesplit-hotkey$/,
  ],
  "window toolkits": [
    /^gtk/,
    /^gdk/,
    /^webkit2gtk/,
    /^objc2-app-kit$/,
    /^cocoa$/,
    /^winit$/,
    /^tao$/,
    /^wry$/,
    /^webview2/,
    /^fltk/,
    /^egui/,
    /^iced/,
    /^slint/,
  ],
};

/** R3: the kinds of outside world each crate under crates/ may not name as
 *  a direct dependency (any kind, any target). A new crate needs an entry
 *  here; the core has its own allowlist (R1) instead. */
export const ADAPTER_WORLDS: Record<string, string[]> = {
  "danywhere-storage": [
    "network",
    "audio devices",
    "keys and clipboard",
    "window toolkits",
  ],
  "danywhere-audio": [
    "network",
    "database",
    "keys and clipboard",
    "window toolkits",
  ],
  "danywhere-platform": ["network", "database", "audio devices"],
  "danywhere-llm": [
    "database",
    "audio devices",
    "keys and clipboard",
    "window toolkits",
  ],
  "danywhere-transcription": [
    "database",
    "audio devices",
    "keys and clipboard",
    "window toolkits",
  ],
  "danywhere-server": [
    "database",
    "audio devices",
    "keys and clipboard",
    "window toolkits",
  ],
};

/** R4: the value types of `std::net` the core may name. */
export const CORE_NET_VALUE_TYPES = [
  "IpAddr",
  "Ipv4Addr",
  "Ipv6Addr",
  "SocketAddr",
  "SocketAddrV4",
  "SocketAddrV6",
  "AddrParseError",
];

/** R4: the modules the core may not name outside test code. */
export const CORE_IO_MODULES = [
  "std::process",
  "std::fs",
  "std::net",
  "tokio::process",
  "tokio::fs",
  "tokio::net",
];

/** R4: methods of `Path` that look at the disk when called without
 *  arguments. */
export const CORE_DISK_METHODS = [
  "exists",
  "try_exists",
  "is_file",
  "is_dir",
  "metadata",
  "symlink_metadata",
  "canonicalize",
  "read_dir",
  "read_link",
];

/** R5: what a `cfg` in the core's logic may not ask for. */
export const PLATFORM_CFG_WORDS = [
  "target_os",
  "target_family",
  "target_arch",
  "windows",
  "unix",
];

export type KnownBreach = {
  rule: "R4";
  file: string;
  /** What the file names: a module (`std::fs`) or a method (`.is_file()`).
   *  Only these are excused. */
  names: string[];
  /** Why it is there and what would end it. */
  why: string;
};

/** Code that breaks a rule today, named in the open: every run prints these.
 *  An entry covers only what it names, and one without a breach fails. */
export const KNOWN_BREACHES: KnownBreach[] = [
  {
    rule: "R4",
    file: "src-tauri/crates/danywhere-core/src/transcription_hook.rs",
    names: ["std::process", "tokio::process", ".is_file()"],
    why: "the user's transcription hook is started as a process and looked for on disk from the core; a port for running the hook, implemented in the app, would end it",
  },
  {
    rule: "R4",
    file: "src-tauri/crates/danywhere-core/src/profile_transfer.rs",
    names: ["std::fs"],
    why: "read_file reads a profile file to import and checks its size; a port for reading the file, or handing the core its text from the command, would end it",
  },
];

/** R7: the folders and files of the app (`src-tauri/src/`) that may name
 *  `AppHandle` without an entry. */
export const APP_HANDLE_PLACES = [
  "src-tauri/src/commands/",
  "src-tauri/src/app_ports/",
  "src-tauri/src/lib.rs",
];

/** R7: every other file of the app that names `AppHandle` outside comments
 *  and test code, with what it is: wiring (sets the app up and connects its
 *  parts) or an adapter (the app's side of something the core decides). */
export const APP_HANDLE_FILES: Record<string, "wiring" | "adapter"> = {
  "src-tauri/src/actions.rs": "adapter",
  "src-tauri/src/app_delivery.rs": "adapter",
  "src-tauri/src/app_dictation_keys.rs": "adapter",
  "src-tauri/src/app_events.rs": "adapter",
  "src-tauri/src/app_managers.rs": "wiring",
  "src-tauri/src/app_surface.rs": "adapter",
  "src-tauri/src/autostart.rs": "adapter",
  "src-tauri/src/chosen_server.rs": "adapter",
  "src-tauri/src/coordinator_effects.rs": "adapter",
  "src-tauri/src/dictation_place.rs": "adapter",
  "src-tauri/src/headless.rs": "wiring",
  "src-tauri/src/last_dictation.rs": "adapter",
  "src-tauri/src/license_notices.rs": "adapter",
  "src-tauri/src/overlay.rs": "adapter",
  "src-tauri/src/portable.rs": "wiring",
  "src-tauri/src/post_process_signin/commands.rs": "adapter",
  "src-tauri/src/post_process_signin/openrouter_tier.rs": "adapter",
  "src-tauri/src/post_process_signin/vault.rs": "adapter",
  "src-tauri/src/server_model_choice.rs": "adapter",
  "src-tauri/src/server_post_process_choice.rs": "adapter",
  "src-tauri/src/server_signin/app.rs": "adapter",
  "src-tauri/src/settings_store.rs": "adapter",
  "src-tauri/src/shortcut/backend.rs": "adapter",
  "src-tauri/src/shortcut/handler.rs": "adapter",
  "src-tauri/src/shortcut/handy_keys.rs": "adapter",
  "src-tauri/src/shortcut/lifecycle.rs": "wiring",
  "src-tauri/src/shortcut/mod.rs": "wiring",
  "src-tauri/src/shortcut/profile_sync.rs": "adapter",
  "src-tauri/src/shortcut/tauri_impl.rs": "adapter",
  "src-tauri/src/shortcut/typed_keys.rs": "adapter",
  "src-tauri/src/signal_handle.rs": "wiring",
  "src-tauri/src/theme_file.rs": "adapter",
  "src-tauri/src/tray.rs": "adapter",
};

export type Ceiling = {
  /** How many the file may have at most. */
  max: number;
  /** Why it is there. */
  why: string;
};

/** R8: global state (a `static` with a `Mutex`, `RwLock` or `RefCell` in its
 *  type, a `static mut`, each `static` of a `thread_local!`) outside test
 *  code, per file. AGENTS.md rule 3 forbids new ones. */
export const GLOBAL_STATE_CEILINGS: Record<string, Ceiling> = {
  "src-tauri/crates/danywhere-core/src/settings/mod.rs": {
    max: 2,
    why: "the lock of settings::update, and the locks this thread holds of it, which tells a nested update from a deadlock",
  },
  "src-tauri/crates/danywhere-core/src/post_process_effort.rs": {
    max: 2,
    why: "the efforts a provider refused and the model lists' entries, remembered for the process",
  },
  "src-tauri/crates/danywhere-platform/src/window_capture.rs": {
    max: 3,
    why: "the apps that answered, the consent asks and the reasons logged, on macOS, for the process",
  },
  "src-tauri/crates/danywhere-platform/src/paste_tx/windows.rs": {
    max: 1,
    why: "the paste that holds the clipboard, settled by the next one",
  },
  "src-tauri/crates/danywhere-platform/src/paste_tx/macos.rs": {
    max: 1,
    why: "the paste that holds the clipboard, settled by the next one",
  },
  "src-tauri/crates/danywhere-platform/src/primary_selection.rs": {
    max: 1,
    why: "arboard serves X11 selections only while one Clipboard lives, so one is kept for the process",
  },
  "src-tauri/crates/danywhere-platform/src/clipboard.rs": {
    max: 1,
    why: "one clipboard access at a time, across threads",
  },
  "src-tauri/crates/danywhere-platform/src/clipboard_probe.rs": {
    max: 1,
    why: 'a test lock in a #[cfg(all(test, windows))] module, which is test code the check doesn\'t know as such (only cfg(test) and cfg(any(test, feature = "test-support")) count)',
  },
  "src-tauri/src/post_process_signin/session.rs": {
    max: 2,
    why: "one renewal of the ChatGPT session at a time, and the session store installed at the start",
  },
  "src-tauri/src/shortcut/profile_sync.rs": {
    max: 1,
    why: "the shortcuts that follow the profile in front",
  },
  "src-tauri/src/shortcut/mod.rs": {
    max: 1,
    why: "whether the cancel shortcut is registered; it also serializes the passes",
  },
  "src-tauri/src/app_dictation_keys.rs": {
    max: 2,
    why: "the dictation shortcuts released while a recording runs, and the lock that orders their release",
  },
};

/** R8: untyped events (`.emit(name, payload)`, `.emit_to(…)`,
 *  `.emit_filter(…)`) outside test code, per file. AGENTS.md rule 4 forbids
 *  new ones. */
export const UNTYPED_EVENT_CEILINGS: Record<string, Ceiling> = {
  "src-tauri/crates/danywhere-transcription/src/transcription_jobs.rs": {
    max: 6,
    why: "the job queue's own method emit(entry_id, status), which sends the typed CoreEvent::TranscriptionJob; counted because the check can't tell it from Tauri's emit",
  },
  "src-tauri/src/overlay.rs": {
    max: 12,
    why: "the recording overlay's events by name, from before typed events",
  },
  "src-tauri/src/app_events.rs": {
    max: 1,
    why: "the EventSink adapter: every typed CoreEvent goes onto Tauri's bus here, under its name",
  },
  "src-tauri/src/commands/app_settings.rs": {
    max: 2,
    why: "theme-changed and check-for-updates by name",
  },
  "src-tauri/src/lib.rs": {
    max: 1,
    why: "check-for-updates by name, from the tray",
  },
  "src-tauri/src/theme_file.rs": {
    max: 1,
    why: "the theme file's change by name",
  },
  "src-tauri/src/shortcut/handy_keys.rs": {
    max: 1,
    why: "handy-keys-event by name, for the shortcut recorder",
  },
};

/** R9: the most lines a `.rs` file under src-tauri/ may have without an
 *  entry in FILE_SIZE_CEILINGS. */
export const MAX_FILE_LINES = 2000;

/** R9: the files longer than MAX_FILE_LINES today, each with its length
 *  rounded up to the next full 100. Each is split by responsibility the next
 *  time it is worked on (AGENTS.md rule 7); until then it may not grow past
 *  its ceiling. */
export const FILE_SIZE_CEILINGS: Record<string, number> = {
  "src-tauri/src/actions.rs": 4100,
  "src-tauri/src/dictation_tests/flow.rs": 3800,
  "src-tauri/src/post_process_signin/commands.rs": 3400,
  "src-tauri/crates/danywhere-storage/src/history.rs": 3000,
  "src-tauri/crates/danywhere-core/src/transcription_coordinator/tests.rs": 2900,
  "src-tauri/crates/danywhere-core/src/dictation_context.rs": 2700,
  "src-tauri/crates/danywhere-core/src/profile_layers.rs": 2600,
  "src-tauri/crates/danywhere-core/src/delivery.rs": 2600,
  "src-tauri/crates/danywhere-platform/src/selected_text/reader.rs": 2600,
  "src-tauri/crates/danywhere-platform/src/window_capture.rs": 2500,
  "src-tauri/crates/danywhere-transcription/src/sharplight_client.rs": 2400,
  "src-tauri/crates/danywhere-core/src/history_versions.rs": 2300,
  "src-tauri/crates/danywhere-platform/src/insert_service.rs": 2300,
  "src-tauri/crates/danywhere-transcription/src/speech_host.rs": 2200,
  "src-tauri/crates/danywhere-core/src/start_keys.rs": 2200,
  "src-tauri/crates/danywhere-core/src/post_process_setup.rs": 2100,
  "src-tauri/crates/danywhere-platform/src/input_method/platform/app.rs": 2100,
};

/** Everything the check reads its lists from; tests hand in their own. */
export type Rules = {
  adapterEdges: Record<string, string[]>;
  coreForbiddenAnywhere: RegExp[];
  coreForbiddenDirect: RegExp[];
  adapterForbiddenAnywhere: RegExp[];
  coreDependencies: Record<DepKind, Record<string, string>>;
  worlds: Record<string, RegExp[]>;
  adapterWorlds: Record<string, string[]>;
  knownBreaches: KnownBreach[];
  appHandlePlaces: string[];
  appHandleFiles: Record<string, "wiring" | "adapter">;
  globalStateCeilings: Record<string, Ceiling>;
  untypedEventCeilings: Record<string, Ceiling>;
  maxFileLines: number;
  fileSizeCeilings: Record<string, number>;
};

export const RULES: Rules = {
  adapterEdges: ALLOWED_ADAPTER_EDGES,
  coreForbiddenAnywhere: CORE_FORBIDDEN_ANYWHERE,
  coreForbiddenDirect: CORE_FORBIDDEN_DIRECT,
  adapterForbiddenAnywhere: ADAPTER_FORBIDDEN_ANYWHERE,
  coreDependencies: CORE_DEPENDENCIES,
  worlds: WORLDS,
  adapterWorlds: ADAPTER_WORLDS,
  knownBreaches: KNOWN_BREACHES,
  appHandlePlaces: APP_HANDLE_PLACES,
  appHandleFiles: APP_HANDLE_FILES,
  globalStateCeilings: GLOBAL_STATE_CEILINGS,
  untypedEventCeilings: UNTYPED_EVENT_CEILINGS,
  maxFileLines: MAX_FILE_LINES,
  fileSizeCeilings: FILE_SIZE_CEILINGS,
};
