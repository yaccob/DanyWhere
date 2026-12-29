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
  "danywhere-transcription": ["danywhere-audio"],
  // The server holds its models in the transcription's helper process, and
  // gets the transcription's own edge with it. It reads the lists of common
  // words with danywhere-storage and post-processes with danywhere-llm, as
  // the app does.
  "danywhere-server": [
    "danywhere-transcription",
    "danywhere-audio",
    "danywhere-storage",
    "danywhere-llm",
  ],
};

/** Workspace crates only an adapter's tests may name, as a dev dependency,
 *  each with the reason. An entry its crate no longer has fails. */
export const ALLOWED_DEV_EDGES: Record<string, Record<string, string>> = {
  "danywhere-transcription": {
    "danywhere-storage":
      "the background jobs' tests run over a real History and its recordings, whose code reaches them through the core's port JobHistory only",
  },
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
    sha2: "the checksum of the lists a stored workflow came from",
    specta: "the derive for the types bindings.ts gets, without Tauri",
    strsim: "string distances for the word lists",
    tokio: "the async runtime, its timers and channels",
    toml: "the bundled model_selection.toml and local-models.toml",
    url: "reading an address as a request reads it, to tell where it lies",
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
export const KNOWN_BREACHES: KnownBreach[] = [];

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
  "src-tauri/src/menu_bar.rs": "adapter",
  "src-tauri/src/overlay.rs": "adapter",
  "src-tauri/src/overlay/follow.rs": "adapter",
  "src-tauri/src/overlay/lent.rs": "adapter",
  "src-tauri/src/overlay/needed.rs": "adapter",
  "src-tauri/src/overlay/screen.rs": "adapter",
  "src-tauri/src/portable.rs": "wiring",
  "src-tauri/src/post_process_signin/app_side.rs": "adapter",
  "src-tauri/src/post_process_signin/openrouter_tier.rs": "adapter",
  "src-tauri/src/post_process_signin/vault.rs": "adapter",
  "src-tauri/src/server_model_choice.rs": "adapter",
  "src-tauri/src/server_post_process_choice.rs": "adapter",
  "src-tauri/src/server_signin/app.rs": "adapter",
  "src-tauri/src/settings_store.rs": "adapter",
  "src-tauri/src/shortcut/backend.rs": "adapter",
  "src-tauri/src/shortcut/door.rs": "adapter",
  "src-tauri/src/shortcut/handler.rs": "adapter",
  "src-tauri/src/shortcut/handy_keys.rs": "adapter",
  "src-tauri/src/shortcut/input_method_keys.rs": "adapter",
  "src-tauri/src/shortcut/lease.rs": "adapter",
  "src-tauri/src/shortcut/lifecycle.rs": "wiring",
  "src-tauri/src/shortcut/mod.rs": "wiring",
  "src-tauri/src/shortcut/profile_sync.rs": "adapter",
  "src-tauri/src/shortcut/profile_sync/step_aside.rs": "adapter",
  "src-tauri/src/shortcut/tauri_impl.rs": "adapter",
  "src-tauri/src/shortcut/typed_keys.rs": "adapter",
  "src-tauri/src/shortcut/work.rs": "wiring",
  "src-tauri/src/signal_handle.rs": "wiring",
  "src-tauri/src/theme_file.rs": "adapter",
  "src-tauri/src/tray.rs": "adapter",
  "src-tauri/src/tray/collected_menu.rs": "adapter",
  "src-tauri/src/tray/menu.rs": "adapter",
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
  "src-tauri/crates/danywhere-core/src/tapped_key_log.rs": {
    max: 1,
    why: "the log lines a thread holds while a press may be a key typed as such: a logger is asked about a line with nothing but the line, so only the thread can say whether it is held; no domain data",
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
  "src-tauri/crates/danywhere-platform/src/pasteboard_turn.rs": {
    max: 2,
    why: "the one turn of the process at NSPasteboard, which crashes when several threads use it at once, and whether this thread holds it: AppKit calls the paste's provider with the pasteboard alone, and the clipboard plugin and the tests take the same turn; no domain data",
  },
  "src-tauri/crates/danywhere-platform/src/selected_text/uia.rs": {
    max: 1,
    why: "UI Automation's one client for the process, never let go of: clients made and let go of on overlapping threads failed their first calls with E_FAIL",
  },
  "src-tauri/src/shortcut/profile_sync.rs": {
    max: 1,
    why: "the shortcuts that follow the profile in front",
  },
  "src-tauri/src/app_dictation_keys.rs": {
    max: 2,
    why: "the dictation shortcuts released while a recording runs, and the lock that orders their release",
  },
};

/** R8: the events the windows may listen to by name: those Tauri and its
 *  plugins send, which have no type of DanyWhere's. Every event between the
 *  backend and the windows is typed (`tauri_specta::Event`, AGENTS.md rule
 *  4), and no list excuses an untyped one. */
export const TAURI_OWN_EVENTS: Record<string, string> = {
  "log://log":
    "tauri-plugin-log's own event, each log line for the Debug page's live log",
  "tauri://drag-drop":
    "Tauri's own event for files dropped on a window, which its onDragDropEvent listens to; the tests of the window's keys send it as Tauri does",
};

/** R9: the most lines a `.rs` file under src-tauri/ may have without an
 *  entry in FILE_SIZE_CEILINGS. */
export const MAX_FILE_LINES = 2000;

/** R9: the files longer than MAX_FILE_LINES today, each with its length
 *  rounded up to the next full 100. Each is split by responsibility the next
 *  time it is worked on (AGENTS.md rule 7); until then it may not grow past
 *  its ceiling. */
export const FILE_SIZE_CEILINGS: Record<string, number> = {};

/** Everything the check reads its lists from; tests hand in their own. */
export type Rules = {
  adapterEdges: Record<string, string[]>;
  adapterDevEdges: Record<string, Record<string, string>>;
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
  tauriOwnEvents: Record<string, string>;
  maxFileLines: number;
  fileSizeCeilings: Record<string, number>;
};

export const RULES: Rules = {
  adapterEdges: ALLOWED_ADAPTER_EDGES,
  adapterDevEdges: ALLOWED_DEV_EDGES,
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
  tauriOwnEvents: TAURI_OWN_EVENTS,
  maxFileLines: MAX_FILE_LINES,
  fileSizeCeilings: FILE_SIZE_CEILINGS,
};
