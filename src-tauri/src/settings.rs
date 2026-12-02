use log::{debug, warn};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::fmt;

use crate::append_text::KeyPlatform;

// The app's settings file and its access through the app's handle live in
// the app layer (`settings_store`); they are passed on from here until the
// settings move into the core crate, where a facade of the app takes this
// over (layer rework, step S1).
pub use crate::settings_store::{get_settings, load_or_create_app_settings, update_settings};

pub const APPLE_INTELLIGENCE_PROVIDER_ID: &str = "apple_intelligence";
pub const APPLE_INTELLIGENCE_DEFAULT_MODEL_ID: &str = "Apple Intelligence";

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

// Custom deserializer to handle both old numeric format (1-5) and new string format ("trace", "debug", etc.)
impl<'de> Deserialize<'de> for LogLevel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct LogLevelVisitor;

        impl<'de> Visitor<'de> for LogLevelVisitor {
            type Value = LogLevel;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a string or integer representing log level")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<LogLevel, E> {
                match value.to_lowercase().as_str() {
                    "trace" => Ok(LogLevel::Trace),
                    "debug" => Ok(LogLevel::Debug),
                    "info" => Ok(LogLevel::Info),
                    "warn" => Ok(LogLevel::Warn),
                    "error" => Ok(LogLevel::Error),
                    _ => Err(E::unknown_variant(
                        value,
                        &["trace", "debug", "info", "warn", "error"],
                    )),
                }
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<LogLevel, E> {
                match value {
                    1 => Ok(LogLevel::Trace),
                    2 => Ok(LogLevel::Debug),
                    3 => Ok(LogLevel::Info),
                    4 => Ok(LogLevel::Warn),
                    5 => Ok(LogLevel::Error),
                    _ => Err(E::invalid_value(de::Unexpected::Unsigned(value), &"1-5")),
                }
            }
        }

        deserializer.deserialize_any(LogLevelVisitor)
    }
}

// DanyWhere: comparable, as a profile value (`ProfileValues::bindings`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ShortcutBinding {
    pub id: String,
    pub name: String,
    pub description: String,
    pub default_binding: String,
    pub current_binding: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct LLMPrompt {
    pub id: String,
    pub name: String,
    pub prompt: String,
}

/// Request format a post-processing endpoint speaks. Built-in providers have a
/// fixed format; only the custom provider lets the user change it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum PostProcessApiFormat {
    /// OpenAI-compatible Chat Completions (`/chat/completions`)
    #[default]
    OpenAi,
    /// Anthropic Messages (`/messages`)
    Anthropic,
    /// DanyWhere: OpenAI Responses (`/responses`, streamed), the way ChatGPT's
    /// plan is used (`post_process_setup`, sidecar note
    /// `2026-11-26_2250_nachbearbeitung-einstieg-umsetzung`, section 4.2).
    Responses,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct PostProcessProvider {
    pub id: String,
    pub label: String,
    pub base_url: String,
    #[serde(default)]
    pub allow_base_url_edit: bool,
    #[serde(default)]
    pub models_endpoint: Option<String>,
    #[serde(default)]
    pub supports_structured_output: bool,
    #[serde(default)]
    pub api_format: PostProcessApiFormat,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum OverlayPosition {
    Top,
    // `none` is retired: overlay visibility is owned by `OverlayStyle` now. The
    // alias keeps legacy stores (`"overlay_position": "none"`) deserializing
    // instead of failing the whole load; the one-time overlay migration reads the
    // raw stored string to recover the old "hidden" intent as `OverlayStyle::None`.
    #[serde(alias = "none")]
    Bottom,
}

/// Which recording overlay to display. `Minimal` and `Live` share one base
/// (the pill); `Live` grows into the panel that shows live transcription text.
/// `None` hides the overlay entirely. Decoupled from whether the model runs in
/// streaming mode (that is driven purely by model capability).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum OverlayStyle {
    None,
    Minimal,
    Live,
}

/// DanyWhere: when a profile's dictations are post-processed (user,
/// 2026-11-26, variant b of the sidecar note
/// `2026-11-26_1841_nachbearbeitung-nur-ueber-anweisungstaste`). The end
/// and hold shortcuts no longer say it; an instruction key
/// (`instruction_keys`) does, unless the profile says never or always.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum PostProcessMode {
    /// Never: no instruction key is taken and nothing goes to a provider.
    Never,
    /// When an instruction key was pressed during the recording (out of
    /// the box).
    #[default]
    WithInstructionKey,
    /// Every dictation; an instruction key adds its instruction.
    Always,
}

impl PostProcessMode {
    /// Whether anything of a dictation may go to a provider: not `Never`.
    /// The one question for what only makes sense where post-processing
    /// can run (the word list check, context capture, warming a model up,
    /// the key that travels with an export).
    pub fn allows(self) -> bool {
        self != Self::Never
    }

    /// Whether a dictation post-processes: after an instruction key
    /// (`instruction_key`) unless `Never`, and always with `Always`.
    pub fn post_processes(self, instruction_key: bool) -> bool {
        match self {
            Self::Never => false,
            Self::WithInstructionKey => instruction_key,
            Self::Always => true,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModelUnloadTimeout {
    Never,
    Immediately,
    Min2,
    #[default]
    Min5,
    Min10,
    Min15,
    Hour1,
    Sec15, // Debug mode only
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum PasteMethod {
    CtrlV,
    Direct,
    None,
    ShiftInsert,
    CtrlShiftV,
    ExternalScript,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardHandling {
    #[default]
    DontModify,
    CopyToClipboard,
}

/// DanyWhere: what an "end dictation" service does when it is called while
/// no dictation is recording (e.g. DanyWhere wasn't running and macOS
/// started it to answer the service). It never inserts an earlier dictation
/// (user, 2026-11-12).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum DictationServiceWhenIdle {
    /// Start a recording for the shortcut, so its next press ends and
    /// inserts it ("noch besser", the user's choice as the default).
    #[default]
    StartRecording,
    DoNothing,
}

/// Script applied to Mandarin and Cantonese output. Traditional carries its region
/// (Taiwan vs Hong Kong forms, e.g. 裡/裏) rather than guessing it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChineseScript {
    /// Keep whatever script the model produced.
    #[default]
    AsTranscribed,
    Simplified,
    /// Traditional, Taiwan forms. Also reads legacy `traditional` (migrated on load).
    #[serde(alias = "traditional")]
    TraditionalTw,
    /// Traditional, in Hong Kong's standard forms.
    TraditionalHk,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum AutoSubmitKey {
    #[default]
    Enter,
    CtrlEnter,
    CmdEnter,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum RecordingRetentionPeriod {
    Never,
    PreserveLimit,
    Days3,
    Weeks2,
    Months3,
}

/// How much space History's recordings may take. Over it, the oldest
/// recordings that are not starred are deleted; their transcripts stay.
/// Replaces [`RecordingRetentionPeriod`] and `history_limit`, which are kept
/// only so older stores still parse and migrate.
///
/// The names are spelled out because serde's and specta's `snake_case`
/// disagree on digits (`mb100` vs `mb_100`), and the frontend sends what
/// specta generates.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
pub enum RecordingStorageLimit {
    #[serde(rename = "mb_100")]
    Mb100,
    #[default]
    #[serde(rename = "mb_500")]
    Mb500,
    #[serde(rename = "gb_1")]
    Gb1,
    #[serde(rename = "gb_5")]
    Gb5,
    #[serde(rename = "unlimited")]
    Unlimited,
}

impl RecordingStorageLimit {
    /// The limit in bytes (decimal units, as Finder and Explorer count them);
    /// `None` when unlimited.
    pub fn bytes(self) -> Option<u64> {
        const MB: u64 = 1_000_000;
        match self {
            Self::Mb100 => Some(100 * MB),
            Self::Mb500 => Some(500 * MB),
            Self::Gb1 => Some(1_000 * MB),
            Self::Gb5 => Some(5_000 * MB),
            Self::Unlimited => None,
        }
    }

    /// The limit an upgrading user gets for the retention they had chosen:
    /// "never delete" stays unlimited, every other choice gets the default.
    pub fn for_retention(period: RecordingRetentionPeriod) -> Self {
        match period {
            RecordingRetentionPeriod::Never => Self::Unlimited,
            _ => Self::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardImplementation {
    Tauri,
    HandyKeys,
    /// No built-in global shortcuts; trigger Handy via CLI flags or signals
    /// (e.g. from a Wayland compositor keybinding).
    None,
}

impl KeyboardImplementation {
    /// Whether this implementation can register `raw`
    /// ([`crate::key_combo::rules`]); without built-in shortcuts every
    /// combination is fine.
    pub fn check_shortcut(self, raw: &str) -> Result<(), String> {
        match self {
            KeyboardImplementation::Tauri => crate::key_combo::rules::check_for_tauri(raw),
            KeyboardImplementation::HandyKeys => crate::key_combo::rules::check_for_handy_keys(raw),
            KeyboardImplementation::None => Ok(()),
        }
    }

    /// The factory choice on `platform`: Tauri's shortcuts on Linux, handy-keys
    /// elsewhere.
    pub fn factory_on(platform: KeyPlatform) -> Self {
        match platform {
            KeyPlatform::Linux => KeyboardImplementation::Tauri,
            KeyPlatform::Macos | KeyPlatform::Windows => KeyboardImplementation::HandyKeys,
        }
    }
}

impl Default for KeyboardImplementation {
    fn default() -> Self {
        Self::factory_on(system_facts().platform())
    }
}

impl PasteMethod {
    /// The factory choice on `platform`: CtrlV for macOS and Windows. On Linux,
    /// Shift+Insert pastes in terminals and GUI apps alike (Handy also puts the
    /// text on the primary selection, which terminals read), and unlike Direct
    /// typing it doesn't depend on the keyboard layout.
    pub fn factory_on(platform: KeyPlatform) -> Self {
        match platform {
            KeyPlatform::Linux => PasteMethod::ShiftInsert,
            KeyPlatform::Macos | KeyPlatform::Windows => PasteMethod::CtrlV,
        }
    }
}

impl Default for PasteMethod {
    fn default() -> Self {
        Self::factory_on(system_facts().platform())
    }
}

impl ModelUnloadTimeout {
    pub fn to_minutes(self) -> Option<u64> {
        match self {
            ModelUnloadTimeout::Never => None,
            ModelUnloadTimeout::Immediately => Some(0), // Special case for immediate unloading
            ModelUnloadTimeout::Min2 => Some(2),
            ModelUnloadTimeout::Min5 => Some(5),
            ModelUnloadTimeout::Min10 => Some(10),
            ModelUnloadTimeout::Min15 => Some(15),
            ModelUnloadTimeout::Hour1 => Some(60),
            ModelUnloadTimeout::Sec15 => Some(0), // Special case for debug - handled separately
        }
    }

    pub fn to_seconds(self) -> Option<u64> {
        match self {
            ModelUnloadTimeout::Never => None,
            ModelUnloadTimeout::Immediately => Some(0), // Special case for immediate unloading
            ModelUnloadTimeout::Sec15 => Some(15),
            _ => self.to_minutes().map(|m| m * 60),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum SoundTheme {
    Marimba,
    Pop,
    Custom,
}

// DanyWhere: which file a theme plays for which event is in
// `audio_feedback::bundled`, and the sound file (`sound_file`) can change it.

/// UI appearance mode. `System` follows the OS `prefers-color-scheme`; `Light`
/// and `Dark` force one of the two palettes Handy already ships.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum TypingTool {
    #[default]
    Auto,
    Wtype,
    Kwtype,
    Dotool,
    Ydotool,
    Xdotool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum TranscribeAcceleratorSetting {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum VadBackend {
    #[default]
    Silero,
    Earshot,
}

/// When Handy's spoken-language detector picks the language for Auto.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum LanguageDetectionMode {
    /// Only for models that can't detect the language themselves.
    #[default]
    WhenNeeded,
    /// For every model except streaming ones, restricted to the languages
    /// the person speaks.
    Always,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub(crate) struct SecretMap(HashMap<String, String>);

impl fmt::Debug for SecretMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted: HashMap<&String, &str> = self
            .0
            .iter()
            .map(|(k, v)| (k, if v.is_empty() { "" } else { "[REDACTED]" }))
            .collect();
        redacted.fmt(f)
    }
}

impl std::ops::Deref for SecretMap {
    type Target = HashMap<String, String>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SecretMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/* still handy for composing the initial JSON in the store ------------- */
/// The container-level `serde(default)` (backed by the `Default` impl below)
/// guarantees every field — including ones added in the future — falls back to
/// its `get_default_settings()` value when missing from a stored settings
/// object, so a partial store can never fail the whole load (#1619).
/// Field-level defaults below take precedence where present.
#[derive(Serialize, Deserialize, Debug, Clone, Type)]
#[serde(default)]
pub struct AppSettings {
    /// Internal settings schema marker for one-time migrations. Fresh installs
    /// start at the current version; existing stores missing this key are
    /// treated as version 0 and migrated forward.
    #[serde(default = "default_settings_schema_version")]
    pub settings_schema_version: u32,
    /// Defaults to empty on partial stores; the load path merges in the
    /// default bindings for any missing keys before the settings are used.
    #[serde(default)]
    pub bindings: HashMap<String, ShortcutBinding>,
    /// DanyWhere: for a combination that is a start and a hold shortcut
    /// (`start_keys`), a press held at least this long holds; a shorter one
    /// is a tap that locks recording on. For a hold shortcut alone, a
    /// shorter press discards the recording.
    #[serde(default = "default_hold_threshold_ms")]
    pub hold_threshold_ms: u64,
    #[serde(default)]
    pub audio_feedback: bool,
    #[serde(default = "default_audio_feedback_volume")]
    pub audio_feedback_volume: f32,
    #[serde(default = "default_sound_theme")]
    pub sound_theme: SoundTheme,
    /// DanyWhere: a sound once a dictation is completely done, post-processing
    /// included, however it was delivered (user, 2026-11-15). Plays only
    /// while `audio_feedback` is on. See `delivery::sound_after_dictation`.
    #[serde(default = "default_done_sound")]
    pub done_sound: bool,
    #[serde(default = "default_start_hidden")]
    pub start_hidden: bool,
    #[serde(default = "default_autostart_enabled")]
    pub autostart_enabled: bool,
    #[serde(default = "default_update_checks_enabled")]
    pub update_checks_enabled: bool,
    #[serde(default = "default_show_whats_new_on_update")]
    pub show_whats_new_on_update: bool,
    /// The app version whose What's New the user has already seen. Fresh installs
    /// default to the current version (nothing is "new" to them). Existing users
    /// upgrading from before this key existed are blanked by the migration so they
    /// see the current release's notes — see `apply_settings_migrations`.
    #[serde(default = "default_whats_new_last_seen_version")]
    pub whats_new_last_seen_version: String,
    #[serde(default = "default_model")]
    pub selected_model: String,
    #[serde(default)]
    pub onboarding_completed: bool,
    /// The user chose to run without the macOS Accessibility permission
    /// (e.g. it is blocked by device management). Startup then no longer
    /// sends them back to the permission screen. See
    /// `shortcut::apply_no_accessibility_mode`.
    #[serde(default)]
    pub accessibility_skipped: bool,
    /// DanyWhere gave the "Insert Last Dictation" service its default
    /// shortcut once (or found one set); it never sets it again, so a change
    /// in System Settings stays. See `insert_service`.
    #[serde(default)]
    pub insert_service_shortcut_set: bool,
    /// DanyWhere: without Accessibility, the dictation shortcut's second press
    /// ends the dictation and inserts it once it's ready, through the "end
    /// dictation" services (user, 2026-11-12). See `dictation_key_inserts`.
    #[serde(default = "default_dictation_key_inserts")]
    pub dictation_key_inserts: bool,
    /// DanyWhere: what the dictation shortcuts' services do when no dictation
    /// is recording. See `DictationServiceWhenIdle`.
    #[serde(default)]
    pub dictation_service_when_idle: DictationServiceWhenIdle,
    /// DanyWhere: when DanyWhere last gave the "end dictation" services a
    /// shortcut, in seconds since the Unix epoch. Apps launched before it
    /// don't know the shortcut until they restart. See `dictation_key_inserts`.
    #[serde(default)]
    pub dictation_service_shortcuts_written_at: Option<u64>,
    /// DanyWhere: the user has seen the guide to adding DanyWhere's input
    /// source (onboarding's step, or the guide shown once at the next start
    /// without Accessibility). Settings saved before it existed lack it, so
    /// those users see the guide once. See `input_method`.
    #[serde(default)]
    pub input_method_guide_seen: bool,
    #[serde(default = "default_always_on_microphone")]
    pub always_on_microphone: bool,
    #[serde(default)]
    pub selected_microphone: Option<String>,
    /// Which input channel to use on the selected microphone device.
    /// None means "average all channels" (original behavior).
    #[serde(default)]
    pub selected_channel: Option<u16>,
    #[serde(default)]
    pub clamshell_microphone: Option<String>,
    #[serde(default)]
    pub selected_output_device: Option<String>,
    #[serde(default = "default_translate_to_english")]
    pub translate_to_english: bool,
    #[serde(default = "default_selected_language")]
    pub selected_language: String,
    /// Every language the person dictates in (codes, e.g. ["en", "zh"]),
    /// picked during onboarding. Empty until then.
    #[serde(default)]
    pub spoken_languages: Vec<String>,
    #[serde(default = "default_overlay_position")]
    pub overlay_position: OverlayPosition,
    #[serde(default = "default_debug_mode")]
    pub debug_mode: bool,
    #[serde(default = "default_log_level")]
    pub log_level: LogLevel,
    /// The word list every dictation gets (see `word_lists`); a profile
    /// value (`profiles`), the same in every profile until one differs.
    #[serde(default)]
    pub custom_words: Vec<String>,
    /// Named lists that can be switched on in addition to the global one.
    #[serde(default)]
    pub word_lists: Vec<crate::word_lists::WordList>,
    /// The additional list in use; `None`: only the global list.
    #[serde(default)]
    pub active_word_list_id: Option<String>,
    /// DanyWhere: earlier dictations from the same window as context for
    /// post-processing (`dictation_context`).
    #[serde(default)]
    pub dictation_context: crate::dictation_context::DictationContextSettings,
    #[serde(default)]
    pub model_unload_timeout: ModelUnloadTimeout,
    #[serde(default = "default_history_limit")]
    pub history_limit: usize,
    #[serde(default = "default_recording_retention_period")]
    pub recording_retention_period: RecordingRetentionPeriod,
    /// Migrated from `recording_retention_period` in `apply_settings_migrations`.
    #[serde(default)]
    pub recording_storage_limit: RecordingStorageLimit,
    #[serde(default)]
    pub paste_method: PasteMethod,
    #[serde(default)]
    pub clipboard_handling: ClipboardHandling,
    #[serde(default = "default_auto_submit")]
    pub auto_submit: bool,
    #[serde(default)]
    pub auto_submit_key: AutoSubmitKey,
    /// DanyWhere: when dictations post-process ([`PostProcessMode`]); until
    /// 2026-11-26 the switch `post_process_enabled` (`post_process_mode`
    /// carries it over).
    #[serde(default)]
    pub post_process_mode: PostProcessMode,
    #[serde(default = "default_post_process_provider_id")]
    pub post_process_provider_id: String,
    #[serde(default = "default_post_process_providers")]
    pub post_process_providers: Vec<PostProcessProvider>,
    #[serde(default = "default_post_process_api_keys")]
    pub post_process_api_keys: SecretMap,
    #[serde(default = "default_post_process_models")]
    pub post_process_models: HashMap<String, String>,
    /// DanyWhere: the effort per provider (`post_process_effort`); none
    /// stored = the model's default.
    #[serde(default)]
    pub post_process_efforts: HashMap<String, String>,
    #[serde(default = "default_post_process_prompts")]
    pub post_process_prompts: Vec<LLMPrompt>,
    /// DanyWhere: unused since the prompt library (`prompt_library`), which
    /// reads it once to migrate and then clears it.
    #[serde(default)]
    pub post_process_selected_prompt_id: Option<String>,
    /// DanyWhere: which prompts of the library (`post_process_prompts`, shared
    /// by all profiles) the active profile runs, and the order of the whole
    /// list (`prompt_library`). A profile value.
    #[serde(default)]
    pub post_process_prompt_order: Vec<crate::prompt_library::PromptOrderEntry>,
    /// DanyWhere: time limit for the whole post-processing step, retries
    /// included, in seconds (Handy: a fixed 60 s; see `llm_timeouts`).
    #[serde(default = "crate::llm_timeouts::default_post_process_timeout_secs")]
    pub post_process_timeout_secs: u64,
    /// DanyWhere: time limit for a provider's model list, in seconds (Handy:
    /// a fixed 15 s).
    #[serde(default = "crate::llm_timeouts::default_model_list_timeout_secs")]
    pub model_list_timeout_secs: u64,
    #[serde(default)]
    pub mute_while_recording: bool,
    #[serde(default)]
    pub append_trailing_space: bool,
    #[serde(default = "default_app_language")]
    pub app_language: String,
    #[serde(default = "default_theme")]
    pub theme: Theme,
    #[serde(default)]
    pub experimental_enabled: bool,
    #[serde(default)]
    pub lazy_stream_close: bool,
    /// Experimental, macOS only: move a Bluetooth headset (AirPods) to this
    /// Mac while recording, so its microphone does not return silence while
    /// another Apple device is playing through it.
    #[serde(default)]
    pub airpods_mode: bool,
    #[serde(default)]
    pub keyboard_implementation: KeyboardImplementation,
    #[serde(default = "default_show_tray_icon")]
    pub show_tray_icon: bool,
    #[serde(default = "default_paste_delay_ms")]
    pub paste_delay_ms: u64,
    /// How long the "on the clipboard" notice stays visible, in milliseconds;
    /// 0 switches it off. Independent of the recording overlay style.
    #[serde(default = "default_clipboard_notice_ms")]
    pub clipboard_notice_ms: u64,
    #[serde(default = "default_paste_delay_after_ms")]
    pub paste_delay_after_ms: u64,
    /// Debug-gated ("beta") receipt-sequenced paste: restore the clipboard only
    /// after the target app actually reads the transcript, instead of after a
    /// fixed delay. See `paste_tx`. macOS and Windows only.
    #[serde(default)]
    pub reliable_paste: bool,
    #[serde(default = "default_typing_tool")]
    pub typing_tool: TypingTool,
    #[serde(default)]
    pub external_script_path: Option<String>,
    #[serde(default = "default_filler_word_removal_enabled")]
    pub filler_word_removal_enabled: bool,
    #[serde(default)]
    pub custom_filler_words: Option<Vec<String>>,
    /// DanyWhere: after a speech model that took no vocabulary, words that
    /// resemble a word list's term go to the post-processing provider in a
    /// small request, which decides from the sentence whether the term was
    /// meant; only confirmed ones are replaced (`word_list_check`). Off
    /// unless the user switches it on.
    #[serde(default)]
    pub word_list_llm_check: bool,
    /// Fresh installs default from the OS locale; existing stores are migrated
    /// in `apply_settings_migrations`.
    #[serde(default)]
    pub chinese_script: ChineseScript,
    #[serde(default)]
    pub transcribe_accelerator: TranscribeAcceleratorSetting,
    /// Stable transcribe.cpp device selector. This is derived from the backend's
    /// `device_id` when available (or its name for backends such as Metal),
    /// never from the process-local device registry index.
    #[serde(
        default = "default_transcribe_gpu_device",
        deserialize_with = "deserialize_transcribe_gpu_device"
    )]
    pub transcribe_gpu_device: Option<String>,
    #[serde(default)]
    pub extra_recording_buffer_ms: u64,
    #[serde(default = "default_vad_enabled")]
    pub vad_enabled: bool,
    /// Experimental detector implementation. Silero remains the stable default.
    #[serde(default)]
    pub vad_backend: VadBackend,
    /// Decode long audio in chunks cut at pauses, for models whose accuracy
    /// degrades on long audio. Independent of `vad_enabled`, which only
    /// decides whether silence is dropped from recordings.
    #[serde(default = "default_long_form_chunking")]
    pub long_form_chunking: bool,
    #[serde(default)]
    pub language_detection: LanguageDetectionMode,
    /// Seconds of speech the language detector hears (debug). Read through
    /// [`AppSettings::language_detection_window_samples`], which clamps it.
    #[serde(default = "default_language_detection_window_secs")]
    pub language_detection_window_secs: u32,
    /// Which recording overlay to show: None / Minimal / Live. Streaming mode is
    /// not gated on this — that follows model capability. Migrated from the old
    /// `overlay_position` (position `none` → style `None`).
    #[serde(default = "default_overlay_style")]
    pub overlay_style: OverlayStyle,
    /// DanyWhere: the profiles (`profiles`). The flat fields above hold the
    /// active profile's values.
    #[serde(default)]
    pub profiles: Vec<crate::profiles::Profile>,
    #[serde(default)]
    pub active_profile_id: String,
    /// DanyWhere: the defaults ("Grundeinstellungen"): the values every
    /// profile's coupled fields follow and that apply while no profile is in
    /// use (`profile_layers`). `None` only in a store from before them, which
    /// `profiles::ensure_profiles` migrates; read them through
    /// `profiles::default_values`.
    #[serde(default)]
    pub default_values: Option<crate::profiles::ProfileValues>,
    /// DanyWhere: the active profile's own word list, which always applies
    /// in it, before `custom_words`.
    #[serde(default)]
    pub profile_words: Vec<String>,
    /// DanyWhere: whether an application's profile is used for dictations
    /// into it. Not used yet.
    #[serde(default = "default_profile_auto_by_app")]
    pub profile_auto_by_app: bool,
    /// DanyWhere: the active profile's end shortcuts (`end_keys`).
    #[serde(default = "crate::end_keys::stored_before_end_keys")]
    pub end_keys: Vec<crate::end_keys::EndKey>,
    /// DanyWhere: the active profile's start shortcuts (`start_keys`).
    pub start_keys: Vec<crate::start_keys::StartKey>,
    /// DanyWhere: the active profile's hold shortcuts (the module
    /// `start_keys`, which has them with the start shortcuts).
    pub hold_keys: Vec<crate::end_keys::EndKey>,
    /// DanyWhere: the active profile's instruction shortcuts
    /// (`instruction_keys`); a store from before them gets the factory ones.
    #[serde(default = "crate::instruction_keys::default_instruction_keys")]
    pub instruction_keys: Vec<crate::end_keys::EndKey>,
    /// DanyWhere: the height in pixels a History text box may grow to before
    /// it scrolls, as dragged at its grip, for the newest entry and for the
    /// others; `None` = the default lines (`history_box`).
    #[serde(default)]
    pub history_box_height_newest: Option<u32>,
    #[serde(default)]
    pub history_box_height_other: Option<u32>,
    /// DanyWhere: the answers of the post-processing setup's questions and
    /// whether it was finished or put off (`post_process_setup`). For the
    /// app as a whole, not a profile value.
    #[serde(default)]
    pub post_process_setup: crate::post_process_stored::PostProcessSetupState,
    /// DanyWhere: whether a sign-in with ChatGPT, whose plan post-processes
    /// (provider `chatgpt`), is stored. The session itself, its tokens and
    /// account, stays out of the settings, which go to the webview: it is in
    /// `post_process_signin.json` (`post_process_signin::vault`).
    #[serde(default)]
    pub chatgpt_signed_in: bool,
    /// DanyWhere: this installation's id at ChatGPT's sign-in
    /// (`ext_agent_host_id`, made once), redacted in the debug output.
    #[serde(default)]
    pub chatgpt_host_id: Option<crate::post_process_stored::SecretText>,
    /// DanyWhere: what OpenRouter said about the key from its sign-in (free
    /// tier, limit, the free models to try); the key itself is the
    /// provider's API key (`post_process_api_keys["openrouter"]`).
    #[serde(default)]
    pub openrouter_connection: Option<crate::post_process_stored::OpenRouterConnection>,
}

fn default_profile_auto_by_app() -> bool {
    true
}

fn default_model() -> String {
    "".to_string()
}

const CURRENT_SETTINGS_SCHEMA_VERSION: u32 = 3;

fn default_settings_schema_version() -> u32 {
    CURRENT_SETTINGS_SCHEMA_VERSION
}

fn default_hold_threshold_ms() -> u64 {
    300
}

fn default_always_on_microphone() -> bool {
    false
}

fn default_dictation_key_inserts() -> bool {
    true
}

fn default_translate_to_english() -> bool {
    false
}

fn default_start_hidden() -> bool {
    false
}

fn default_autostart_enabled() -> bool {
    false
}

fn default_update_checks_enabled() -> bool {
    true
}

fn default_show_whats_new_on_update() -> bool {
    true
}

fn default_whats_new_last_seen_version() -> String {
    whats_new_version_from(system_facts())
}

/// The version a new installation has seen the "What's New" of: the app's.
fn whats_new_version_from(facts: &SystemFacts) -> String {
    facts
        .app_version
        .clone()
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

fn default_selected_language() -> String {
    "auto".to_string()
}

fn default_overlay_position() -> OverlayPosition {
    // Position only matters when the overlay is shown; whether it shows at all is
    // `overlay_style` (Linux defaults that to None). So a single default suffices.
    OverlayPosition::Bottom
}

fn default_overlay_style() -> OverlayStyle {
    overlay_style_on(system_facts().platform())
}

fn overlay_style_on(platform: KeyPlatform) -> OverlayStyle {
    // Linux hides the overlay by default; other platforms show the live overlay.
    // Position is independent and only selects top vs. bottom placement.
    match platform {
        KeyPlatform::Linux => OverlayStyle::None,
        KeyPlatform::Macos | KeyPlatform::Windows => OverlayStyle::Live,
    }
}

fn default_vad_enabled() -> bool {
    true
}

fn default_long_form_chunking() -> bool {
    true
}

fn default_language_detection_window_secs() -> u32 {
    5
}

fn default_filler_word_removal_enabled() -> bool {
    true
}

/// The Chinese script a new installation suggests from the OS's languages.
fn chinese_script_from(facts: &SystemFacts) -> ChineseScript {
    crate::language_guess::suggested_chinese_script(facts.languages.iter().map(String::as_str))
        .unwrap_or_default()
}

fn default_debug_mode() -> bool {
    false
}

fn default_log_level() -> LogLevel {
    LogLevel::Debug
}

fn default_paste_delay_ms() -> u64 {
    60
}

fn default_clipboard_notice_ms() -> u64 {
    2500
}

fn default_paste_delay_after_ms() -> u64 {
    paste_delay_after_ms_on(system_facts().platform())
}

fn paste_delay_after_ms_on(platform: KeyPlatform) -> u64 {
    // Linux apps fetch the pasted text from Handy only when they handle the
    // key, so restoring the old clipboard too soon pastes the old content
    // (#502). Only new installs get this; existing settings keep their value.
    match platform {
        KeyPlatform::Linux => 500,
        KeyPlatform::Macos | KeyPlatform::Windows => 60,
    }
}

fn default_auto_submit() -> bool {
    false
}

fn default_history_limit() -> usize {
    5
}

fn default_recording_retention_period() -> RecordingRetentionPeriod {
    RecordingRetentionPeriod::PreserveLimit
}

fn default_audio_feedback_volume() -> f32 {
    1.0
}

fn default_sound_theme() -> SoundTheme {
    SoundTheme::Marimba
}

fn default_done_sound() -> bool {
    true
}

fn default_theme() -> Theme {
    Theme::System
}

fn default_app_language() -> String {
    app_language_from(system_facts())
}

fn app_language_from(facts: &SystemFacts) -> String {
    facts
        .locale
        .as_deref()
        .map(|l| l.replace('_', "-"))
        .unwrap_or_else(|| "en".to_string())
}

/// What the settings' defaults take from the system and the app: its locale
/// (a new installation's app language and the names of its factory end
/// shortcuts), its preferred languages (the Chinese script, the spoken
/// languages guessed for an older installation), the platform (the defaults
/// that differ by system), which on-device post-processing it offers and the
/// app's version. The app works them out once at its start and hands them
/// over ([`set_system_facts`]), so that the settings ask no OS and know no
/// engine themselves (layer rework, steps 1a and S1). Unset, as in tests: no
/// locale (so English), no languages, this build's platform, no on-device
/// post-processing and this crate's version.
#[derive(Debug, Clone, Default)]
pub struct SystemFacts {
    /// The OS's locale, e.g. `de_AT` or `de-AT`.
    pub locale: Option<String>,
    /// The OS's preferred languages, most preferred first, as BCP-47 tags.
    pub languages: Vec<String>,
    /// The system DanyWhere runs on; `None`: this build's
    /// ([`KeyPlatform::current`]).
    pub platform: Option<KeyPlatform>,
    /// Whether Apple Intelligence is offered for post-processing (Macs with
    /// Apple silicon).
    pub apple_intelligence: bool,
    /// The model the setup suggests for DanyWhere's own model on this
    /// computer, when it is offered here (`local_llm`); `None`: not offered.
    pub local_model: Option<String>,
    /// The app's version, which a new installation has seen the "What's New"
    /// of; `None`: this crate's version.
    pub app_version: Option<String>,
}

impl SystemFacts {
    /// The platform whose defaults apply.
    pub fn platform(&self) -> KeyPlatform {
        self.platform.unwrap_or(KeyPlatform::current())
    }
}

static SYSTEM_FACTS: std::sync::OnceLock<SystemFacts> = std::sync::OnceLock::new();

/// Hands the [`SystemFacts`] to the settings, once, at the app's start
/// before the settings are first read.
pub fn set_system_facts(facts: SystemFacts) {
    if SYSTEM_FACTS.set(facts).is_err() {
        warn!("The system's facts were handed over twice; keeping the first");
    }
}

/// The system DanyWhere runs on, as the app's facts name it; without facts
/// (tests) this build's.
pub fn system_platform() -> KeyPlatform {
    system_facts().platform()
}

fn system_facts() -> &'static SystemFacts {
    static UNSET: SystemFacts = SystemFacts {
        locale: None,
        languages: Vec::new(),
        platform: None,
        apple_intelligence: false,
        local_model: None,
        app_version: None,
    };
    SYSTEM_FACTS.get().unwrap_or(&UNSET)
}

/// The provider id of DanyWhere's own model on this computer. The same as
/// `local_llm::PROVIDER_ID`, which a test of the app layer checks
/// (`settings_store`); kept here so that the settings know no engine.
pub const LOCAL_MODEL_PROVIDER_ID: &str = "local";

/// The base URL the local model's provider is stored with; its real port is
/// chosen when the engine starts. The same as `local_llm::BASE_URL`
/// (checked in `settings_store`).
pub const LOCAL_MODEL_BASE_URL: &str = "http://127.0.0.1:0/v1";

/// The base URL of ChatGPT's plan through its sign-in, over the Responses
/// API. The same as `post_process_signin::chatgpt::API_BASE` (checked in
/// `settings_store`).
pub const CHATGPT_API_BASE: &str = "https://api.openai.com/v1";

fn default_show_tray_icon() -> bool {
    true
}

fn default_post_process_provider_id() -> String {
    "openai".to_string()
}

pub(crate) fn default_post_process_providers() -> Vec<PostProcessProvider> {
    default_post_process_providers_for(system_facts())
}

/// The factory providers where `facts` hold.
pub(crate) fn default_post_process_providers_for(facts: &SystemFacts) -> Vec<PostProcessProvider> {
    let mut providers = vec![
        PostProcessProvider {
            id: "openai".to_string(),
            label: "OpenAI".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        },
        PostProcessProvider {
            id: "zai".to_string(),
            label: "Z.AI".to_string(),
            base_url: "https://api.z.ai/api/paas/v4".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        },
        PostProcessProvider {
            id: "openrouter".to_string(),
            label: "OpenRouter".to_string(),
            base_url: "https://openrouter.ai/api/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        },
        PostProcessProvider {
            id: "anthropic".to_string(),
            label: "Anthropic".to_string(),
            base_url: "https://api.anthropic.com/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: false,
            api_format: PostProcessApiFormat::Anthropic,
        },
        PostProcessProvider {
            id: "groq".to_string(),
            label: "Groq".to_string(),
            base_url: "https://api.groq.com/openai/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: false,
            api_format: PostProcessApiFormat::OpenAi,
        },
        PostProcessProvider {
            id: "cerebras".to_string(),
            label: "Cerebras".to_string(),
            base_url: "https://api.cerebras.ai/v1".to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        },
    ];

    // Note: We always include Apple Intelligence on macOS ARM64 without checking availability
    // at startup. The availability check is deferred to when the user actually tries to use it
    // (in actions.rs). This prevents crashes on macOS 26.x beta where accessing
    // SystemLanguageModel.default during early app initialization causes SIGABRT.
    if facts.apple_intelligence {
        providers.push(PostProcessProvider {
            id: APPLE_INTELLIGENCE_PROVIDER_ID.to_string(),
            label: "Apple Intelligence".to_string(),
            base_url: "apple-intelligence://local".to_string(),
            allow_base_url_edit: false,
            models_endpoint: None,
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        });
    }

    // AWS Bedrock via Mantle (OpenAI-compatible endpoint)
    // DanyWhere: its own model on this computer (`local_llm`), where the app
    // offers it ([`SystemFacts::local_model`]).
    if facts.local_model.is_some() {
        providers.push(PostProcessProvider {
            id: LOCAL_MODEL_PROVIDER_ID.to_string(),
            label: "DanyWhere (local)".to_string(),
            base_url: LOCAL_MODEL_BASE_URL.to_string(),
            allow_base_url_edit: false,
            models_endpoint: Some("/models".to_string()),
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        });
    }

    providers.push(PostProcessProvider {
        id: "bedrock_mantle".to_string(),
        label: "AWS Bedrock (Mantle)".to_string(),
        base_url: "https://bedrock-mantle.us-east-1.api.aws/v1".to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: true,
        api_format: PostProcessApiFormat::OpenAi,
    });

    // DanyWhere: the providers of the post-processing setup (sidecar note
    // `2026-11-26_2250_nachbearbeitung-einstieg-umsetzung`, section 4.3).
    // ChatGPT's plan through its sign-in, over the Responses API; structured
    // output through `text.format` (tried on 2026-11-26, note
    // `2026-11-26_1955_nachbearbeitung-versuche`, section 1).
    providers.push(PostProcessProvider {
        id: "chatgpt".to_string(),
        label: "ChatGPT (subscription)".to_string(),
        base_url: CHATGPT_API_BASE.to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: true,
        api_format: PostProcessApiFormat::Responses,
    });
    // https://ai.google.dev/gemini-api/docs/openai: "Gemini models can output
    // JSON objects in any structure you define" through `response_format`.
    providers.push(PostProcessProvider {
        id: "gemini".to_string(),
        label: "Google Gemini".to_string(),
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai".to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: true,
        api_format: PostProcessApiFormat::OpenAi,
    });
    // https://huggingface.co/docs/inference-providers: the router; structured
    // output depends on the provider that serves the model (its guide
    // "Structured Outputs" picks one), so it isn't asked for.
    providers.push(PostProcessProvider {
        id: "huggingface".to_string(),
        label: "Hugging Face".to_string(),
        base_url: "https://router.huggingface.co/v1".to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    });
    // https://docs.ollama.com/api/openai-compatibility (`https://ollama.com/v1`
    // with an API key); https://docs.ollama.com/cloud: "Cloud models currently
    // do not support structured outputs".
    providers.push(PostProcessProvider {
        id: "ollama_cloud".to_string(),
        label: "Ollama Cloud".to_string(),
        base_url: "https://ollama.com/v1".to_string(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    });

    // Custom provider always comes last
    providers.push(PostProcessProvider {
        id: "custom".to_string(),
        label: "Custom".to_string(),
        base_url: "http://localhost:11434/v1".to_string(),
        allow_base_url_edit: true,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    });

    providers
}

fn default_post_process_api_keys() -> SecretMap {
    default_post_process_api_keys_for(system_facts())
}

fn default_post_process_api_keys_for(facts: &SystemFacts) -> SecretMap {
    let mut map = HashMap::new();
    for provider in default_post_process_providers_for(facts) {
        map.insert(provider.id, String::new());
    }
    SecretMap(map)
}

pub(crate) fn default_model_for_provider(provider_id: &str) -> String {
    default_model_for_provider_with(system_facts(), provider_id)
}

fn default_model_for_provider_with(facts: &SystemFacts, provider_id: &str) -> String {
    match provider_id {
        APPLE_INTELLIGENCE_PROVIDER_ID => APPLE_INTELLIGENCE_DEFAULT_MODEL_ID.to_string(),
        // DanyWhere: the model the setup downloads (`local_llm::catalog`),
        // where the local model is offered.
        LOCAL_MODEL_PROVIDER_ID => facts.local_model.clone().unwrap_or_default(),
        // DanyWhere: through ChatGPT's plan it met every rule of the user's
        // long prompt, at 2.1 s in the median (sidecar note
        // `2026-11-26_1955_nachbearbeitung-versuche`, section 2).
        "chatgpt" => "gpt-6.2-sol".to_string(),
        // DanyWhere: "Our fastest, most cost-effective 3.5 model", stable
        // (https://ai.google.dev/gemini-api/docs/models, 2026-11-26).
        "gemini" => "gemini-3.5-flash-lite".to_string(),
        _ => String::new(),
    }
}

fn default_post_process_models() -> HashMap<String, String> {
    default_post_process_models_for(system_facts())
}

fn default_post_process_models_for(facts: &SystemFacts) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for provider in default_post_process_providers_for(facts) {
        map.insert(
            provider.id.clone(),
            default_model_for_provider_with(facts, &provider.id),
        );
    }
    map
}

fn default_post_process_prompts() -> Vec<LLMPrompt> {
    vec![LLMPrompt {
        id: "default_improve_transcriptions".to_string(),
        name: "Improve Transcriptions".to_string(),
        // DanyWhere: Handy's text without what the fixed frame says; Handy's
        // own versions are in `prompt_frame::HANDY_IMPROVE_TRANSCRIPTIONS`.
        prompt: crate::prompt_frame::IMPROVE_TRANSCRIPTIONS.to_string(),
    }]
}

fn default_transcribe_gpu_device() -> Option<String> {
    None // automatic device selection
}

/// Accept the 0.1-era integer registry index long enough for the schema
/// migration to clear it. Device indices are process-local in transcribe.cpp
/// 0.2 and must never be carried across launches.
fn deserialize_transcribe_gpu_device<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<serde_json::Value>::deserialize(deserializer)? {
        None => Ok(None),
        Some(serde_json::Value::String(value)) => Ok(Some(value)),
        Some(serde_json::Value::Number(_)) => Ok(None),
        Some(_) => Err(de::Error::custom(
            "transcribe GPU device must be a string, integer, or null",
        )),
    }
}

fn default_typing_tool() -> TypingTool {
    TypingTool::Auto
}

pub(crate) fn ensure_post_process_defaults(settings: &mut AppSettings) -> bool {
    let mut changed = false;
    for provider in default_post_process_providers() {
        // Use match to do a single lookup - either sync existing or add new
        match settings
            .post_process_providers
            .iter_mut()
            .find(|p| p.id == provider.id)
        {
            Some(existing) => {
                // Sync supports_structured_output field for existing providers (migration)
                if existing.supports_structured_output != provider.supports_structured_output {
                    debug!(
                        "Updating supports_structured_output for provider '{}' from {} to {}",
                        provider.id,
                        existing.supports_structured_output,
                        provider.supports_structured_output
                    );
                    existing.supports_structured_output = provider.supports_structured_output;
                    changed = true;
                }

                // Built-in providers have a fixed API format (migration); the
                // custom provider's format is a user choice and is left alone.
                if provider.id != "custom" && existing.api_format != provider.api_format {
                    debug!(
                        "Updating api_format for provider '{}' from {:?} to {:?}",
                        provider.id, existing.api_format, provider.api_format
                    );
                    existing.api_format = provider.api_format;
                    changed = true;
                }
            }
            None => {
                // Provider doesn't exist, add it; DanyWhere: before the
                // custom one, which stays last.
                let custom = settings
                    .post_process_providers
                    .iter()
                    .position(|p| p.id == "custom")
                    .filter(|_| provider.id != "custom");
                match custom {
                    Some(at) => settings.post_process_providers.insert(at, provider.clone()),
                    None => settings.post_process_providers.push(provider.clone()),
                }
                changed = true;
            }
        }

        if !settings.post_process_api_keys.contains_key(&provider.id) {
            settings
                .post_process_api_keys
                .insert(provider.id.clone(), String::new());
            changed = true;
        }

        let default_model = default_model_for_provider(&provider.id);
        match settings.post_process_models.get_mut(&provider.id) {
            Some(existing) => {
                if existing.is_empty() && !default_model.is_empty() {
                    *existing = default_model.clone();
                    changed = true;
                }
            }
            None => {
                settings
                    .post_process_models
                    .insert(provider.id.clone(), default_model);
                changed = true;
            }
        }
    }

    // DanyWhere: Handy's untouched default prompt becomes the one without
    // what the fixed frame says (`prompt_frame`).
    if crate::prompt_frame::replace_untouched_handy_default(&mut settings.post_process_prompts) {
        changed = true;
    }

    changed
}

/// DanyWhere: [`ensure_post_process_defaults`] for the flat values and
/// every profile, since the providers, their keys and models are profile
/// values: a provider a new version brings reaches every profile.
pub(crate) fn ensure_post_process_defaults_everywhere(settings: &mut AppSettings) -> bool {
    let flat = ensure_post_process_defaults(settings);
    let profiles = crate::profiles::ensure_in_every_profile(settings, ensure_post_process_defaults);
    flat || profiles
}

pub const SETTINGS_STORE_PATH: &str = "settings_store.json";

pub fn get_default_settings() -> AppSettings {
    get_default_settings_for(system_facts())
}

/// The factory bindings on `platform`.
fn default_bindings_on(platform: KeyPlatform) -> HashMap<String, ShortcutBinding> {
    // DanyWhere: the start and hold shortcuts are lists of their own
    // (`start_keys`, 2026-11-26), no bindings; ⌃ instead of ⌥ on macOS
    // there (user, 2026-11-13), and the others follow so all shortcuts stay
    // alike.
    let modifier = match platform {
        KeyPlatform::Macos => "ctrl",
        KeyPlatform::Windows | KeyPlatform::Linux => "alt",
    };
    let mut bindings = HashMap::new();
    let default_paste_last_shortcut = format!("{modifier}+shift+v");

    bindings.insert(
        "paste_last_transcript".to_string(),
        ShortcutBinding {
            id: "paste_last_transcript".to_string(),
            name: "Paste Last Transcript".to_string(),
            description: "Pastes the most recent transcript again.".to_string(),
            default_binding: default_paste_last_shortcut.to_string(),
            current_binding: default_paste_last_shortcut.to_string(),
        },
    );
    // DanyWhere: puts the last transcript on the clipboard; during a
    // dictation it ends it onto the clipboard (user, 2026-11-14: "⌃⇧V
    // fügt ein, ⌃⇧C kopiert", with Accessibility and without). C next to V,
    // with the same modifiers as paste last.
    let default_copy_last_shortcut = format!("{modifier}+shift+c");

    bindings.insert(
        "copy_last_transcript".to_string(),
        ShortcutBinding {
            id: "copy_last_transcript".to_string(),
            name: "Copy Last Transcript".to_string(),
            description: "Puts the most recent transcript on the clipboard.".to_string(),
            default_binding: default_copy_last_shortcut.to_string(),
            current_binding: default_copy_last_shortcut.to_string(),
        },
    );
    // DanyWhere: steps through the additional word lists. L for "list";
    // Control/Alt+Shift like the paste-last shortcut. Not W: on German Mac
    // keyboards Option+Shift+W types the opening quote „ (when it was ⌥).
    let default_cycle_word_list_shortcut = format!("{modifier}+shift+l");

    bindings.insert(
        "cycle_word_list".to_string(),
        ShortcutBinding {
            id: "cycle_word_list".to_string(),
            name: "Switch Word List".to_string(),
            description: "Switches on the next additional word list.".to_string(),
            default_binding: default_cycle_word_list_shortcut.to_string(),
            current_binding: default_cycle_word_list_shortcut.to_string(),
        },
    );
    // DanyWhere: turns choosing the profile by application on and off
    // (`app_profiles`). A for "application"; Control/Alt+Shift like the
    // word list shortcut. Registered only while applications are assigned.
    let default_toggle_profile_auto_shortcut = format!("{modifier}+shift+a");

    bindings.insert(
        crate::app_profiles::TOGGLE_BINDING.to_string(),
        ShortcutBinding {
            id: crate::app_profiles::TOGGLE_BINDING.to_string(),
            name: "Choose Profile by Application".to_string(),
            description: "Turns choosing the profile by application on or off.".to_string(),
            default_binding: default_toggle_profile_auto_shortcut.to_string(),
            current_binding: default_toggle_profile_auto_shortcut.to_string(),
        },
    );
    bindings.insert(
        "cancel".to_string(),
        ShortcutBinding {
            id: "cancel".to_string(),
            name: "Cancel".to_string(),
            description: "Cancels the current recording.".to_string(),
            default_binding: "escape".to_string(),
            current_binding: "escape".to_string(),
        },
    );
    bindings
}

/// The defaults where `facts` hold: a new installation's settings. The
/// settings' own defaults ([`get_default_settings`]) are these for the facts
/// the app handed over.
pub fn get_default_settings_for(facts: &SystemFacts) -> AppSettings {
    let platform = facts.platform();
    let bindings = default_bindings_on(platform);
    // DanyWhere: this system's factory ends (on macOS the six of variant b,
    // ↩ sending and ⌥↩ a paragraph, named in the new installation's
    // language; elsewhere the two unnamed ones with the factory start and
    // hold combinations).
    let app_language = app_language_from(facts);
    let end_keys = crate::end_keys::factory_end_keys_on(
        platform,
        &crate::end_keys::FactoryEndNames::for_locale(&app_language),
    );
    AppSettings {
        settings_schema_version: default_settings_schema_version(),
        bindings,
        hold_threshold_ms: default_hold_threshold_ms(),
        // DanyWhere: on in a new installation (user, 2026-11-27, "Töne ab
        // Werk an"); Handy's was off. A store without the key stays off.
        audio_feedback: true,
        audio_feedback_volume: default_audio_feedback_volume(),
        sound_theme: default_sound_theme(),
        done_sound: default_done_sound(),
        start_hidden: default_start_hidden(),
        autostart_enabled: default_autostart_enabled(),
        update_checks_enabled: default_update_checks_enabled(),
        show_whats_new_on_update: default_show_whats_new_on_update(),
        whats_new_last_seen_version: whats_new_version_from(facts),
        selected_model: "".to_string(),
        onboarding_completed: false,
        accessibility_skipped: false,
        insert_service_shortcut_set: false,
        dictation_key_inserts: default_dictation_key_inserts(),
        dictation_service_when_idle: DictationServiceWhenIdle::default(),
        dictation_service_shortcuts_written_at: None,
        input_method_guide_seen: false,
        always_on_microphone: false,
        spoken_languages: Vec::new(),
        selected_microphone: None,
        selected_channel: None,
        clamshell_microphone: None,
        selected_output_device: None,
        translate_to_english: false,
        selected_language: "auto".to_string(),
        overlay_position: default_overlay_position(),
        debug_mode: false,
        log_level: default_log_level(),
        custom_words: Vec::new(),
        word_lists: Vec::new(),
        active_word_list_id: None,
        dictation_context: Default::default(),
        model_unload_timeout: ModelUnloadTimeout::default(),
        history_limit: default_history_limit(),
        recording_retention_period: default_recording_retention_period(),
        recording_storage_limit: RecordingStorageLimit::default(),
        paste_method: PasteMethod::factory_on(platform),
        clipboard_handling: ClipboardHandling::default(),
        auto_submit: default_auto_submit(),
        auto_submit_key: AutoSubmitKey::default(),
        post_process_mode: PostProcessMode::default(),
        post_process_provider_id: default_post_process_provider_id(),
        post_process_providers: default_post_process_providers_for(facts),
        post_process_api_keys: default_post_process_api_keys_for(facts),
        post_process_models: default_post_process_models_for(facts),
        post_process_efforts: HashMap::new(),
        post_process_prompts: default_post_process_prompts(),
        post_process_selected_prompt_id: None,
        post_process_prompt_order: crate::prompt_library::default_order(
            &default_post_process_prompts(),
        ),
        post_process_timeout_secs: crate::llm_timeouts::default_post_process_timeout_secs(),
        model_list_timeout_secs: crate::llm_timeouts::default_model_list_timeout_secs(),
        mute_while_recording: false,
        append_trailing_space: false,
        app_language,
        theme: default_theme(),
        experimental_enabled: false,
        lazy_stream_close: false,
        airpods_mode: false,
        keyboard_implementation: KeyboardImplementation::factory_on(platform),
        show_tray_icon: default_show_tray_icon(),
        paste_delay_ms: default_paste_delay_ms(),
        clipboard_notice_ms: default_clipboard_notice_ms(),
        paste_delay_after_ms: paste_delay_after_ms_on(platform),
        reliable_paste: false,
        typing_tool: default_typing_tool(),
        external_script_path: None,
        filler_word_removal_enabled: default_filler_word_removal_enabled(),
        custom_filler_words: None,
        word_list_llm_check: false,
        chinese_script: chinese_script_from(facts),
        transcribe_accelerator: TranscribeAcceleratorSetting::default(),
        transcribe_gpu_device: default_transcribe_gpu_device(),
        extra_recording_buffer_ms: 0,
        vad_enabled: default_vad_enabled(),
        vad_backend: VadBackend::default(),
        long_form_chunking: default_long_form_chunking(),
        language_detection: LanguageDetectionMode::default(),
        language_detection_window_secs: default_language_detection_window_secs(),
        overlay_style: overlay_style_on(platform),
        profiles: Vec::new(),
        active_profile_id: String::new(),
        default_values: None,
        profile_words: Vec::new(),
        profile_auto_by_app: default_profile_auto_by_app(),
        end_keys,
        start_keys: crate::start_keys::factory_start_keys_on(platform),
        hold_keys: crate::start_keys::factory_hold_keys_on(platform),
        instruction_keys: crate::instruction_keys::factory_instruction_keys_on(platform),
        history_box_height_newest: None,
        history_box_height_other: None,
        post_process_setup: Default::default(),
        chatgpt_signed_in: false,
        chatgpt_host_id: None,
        openrouter_connection: None,
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        get_default_settings()
    }
}

/// The language detector's window bounds: below 2 s it guesses, and it only
/// scores the first 30 s of what it's given.
pub const LANGUAGE_DETECTION_WINDOW_SECS: std::ops::RangeInclusive<u32> = 2..=30;

impl AppSettings {
    /// Samples (16 kHz) of speech the language detector hears.
    pub fn language_detection_window_samples(&self) -> usize {
        let (min, max) = LANGUAGE_DETECTION_WINDOW_SECS.into_inner();
        self.language_detection_window_secs.clamp(min, max) as usize * 16_000
    }

    pub fn active_post_process_provider(&self) -> Option<&PostProcessProvider> {
        self.post_process_providers
            .iter()
            .find(|provider| provider.id == self.post_process_provider_id)
    }

    pub fn post_process_provider(&self, provider_id: &str) -> Option<&PostProcessProvider> {
        self.post_process_providers
            .iter()
            .find(|provider| provider.id == provider_id)
    }

    pub fn post_process_provider_mut(
        &mut self,
        provider_id: &str,
    ) -> Option<&mut PostProcessProvider> {
        self.post_process_providers
            .iter_mut()
            .find(|provider| provider.id == provider_id)
    }
}

/// Where the settings are kept: the app's store file (`settings_store::StoreFile`) or, in
/// tests, memory (`testing::MemoryFile`). A port of the core (layer rework,
/// step 1a): [`load`] and [`update`] are the only ways through it, so every
/// read completes and migrates the settings and every change takes the lock.
pub trait SettingsFile {
    /// The stored settings; `None` while nothing is stored.
    fn read(&self) -> Option<serde_json::Value>;
    fn write(&self, value: serde_json::Value);
}

/// Reads the settings from `file`. A read also completes and migrates them
/// and writes that back; the helpers are idempotent, so this converges after
/// the first read of an older store.
pub fn load(file: &dyn SettingsFile) -> AppSettings {
    let (settings, changed) = loaded(file.read());
    if changed {
        file.write(serde_json::to_value(&settings).unwrap());
    }
    settings
}

/// The settings in `stored`, completed and migrated, and whether that
/// changed them (the pure part of [`load`]).
fn loaded(stored: Option<serde_json::Value>) -> (AppSettings, bool) {
    loaded_with(system_facts(), stored)
}

/// [`loaded`] where `facts` hold.
fn loaded_with(facts: &SystemFacts, stored: Option<serde_json::Value>) -> (AppSettings, bool) {
    let (mut settings, mut changed) = match stored {
        Some(settings_value) => {
            let (mut settings, mut updated) =
                match serde_json::from_value::<AppSettings>(settings_value.clone()) {
                    Ok(settings) => (settings, false),
                    Err(e) => {
                        warn!("Failed to parse stored settings ({e}); salvaging valid fields");
                        (salvage_settings_with(facts, &settings_value), true)
                    }
                };

            if apply_settings_migrations_with(facts, &mut settings, &settings_value) {
                updated = true;
            }

            // Merge in any bindings added since this store was written.
            for (key, value) in default_bindings_on(facts.platform()) {
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    settings.bindings.entry(key)
                {
                    debug!("Adding missing binding: {}", entry.key());
                    entry.insert(value);
                    updated = true;
                }
            }
            (settings, updated)
        }
        None => (get_default_settings_for(facts), true),
    };

    if ensure_post_process_defaults_everywhere(&mut settings) {
        changed = true;
    }

    // DanyWhere: the defaults on a new installation or the switch from the
    // profile "Standard", and the latest flat values where they belong.
    if crate::profiles::ensure_profiles(&mut settings) {
        changed = true;
    }

    (settings, changed)
}

/// Rebuilds settings from a store value that failed to deserialize as a whole.
/// Every stored field that is individually valid is kept; only broken values
/// (e.g. an enum variant written by a newer or older version) fall back to
/// their default. This means one bad field can never reset the rest of the
/// user's configuration (#1619).
#[cfg(test)]
fn salvage_settings(stored: &serde_json::Value) -> AppSettings {
    salvage_settings_with(system_facts(), stored)
}

/// [`salvage_settings`] where `facts` hold.
fn salvage_settings_with(facts: &SystemFacts, stored: &serde_json::Value) -> AppSettings {
    let Some(stored_map) = stored.as_object() else {
        warn!("Stored settings are not a JSON object; falling back to defaults");
        return get_default_settings_for(facts);
    };

    let mut merged = serde_json::to_value(get_default_settings_for(facts))
        .expect("default settings serialize to a JSON object");

    for (key, value) in stored_map {
        let previous = merged
            .as_object_mut()
            .expect("merged settings stay an object")
            .insert(key.clone(), value.clone());
        if serde_json::from_value::<AppSettings>(merged.clone()).is_err() {
            // Log only the key: values may hold secrets (e.g. API keys).
            warn!("Dropping invalid settings field '{key}', keeping its default");
            let map = merged
                .as_object_mut()
                .expect("merged settings stay an object");
            match previous {
                Some(previous) => map.insert(key.clone(), previous),
                None => map.remove(key),
            };
        }
    }

    serde_json::from_value(merged).unwrap_or_else(|e| {
        warn!("Failed to reassemble salvaged settings ({e}); falling back to defaults");
        get_default_settings_for(facts)
    })
}

#[cfg(test)]
fn apply_settings_migrations(
    settings: &mut AppSettings,
    settings_value: &serde_json::Value,
) -> bool {
    apply_settings_migrations_with(system_facts(), settings, settings_value)
}

/// The migrations of a stored `settings_value`, where `facts` hold.
fn apply_settings_migrations_with(
    facts: &SystemFacts,
    settings: &mut AppSettings,
    settings_value: &serde_json::Value,
) -> bool {
    let mut updated = false;

    // One-time onboarding migration: users with an explicit selected model have
    // already made it through model selection. Users who merely have compatible
    // files on disk should still see onboarding.
    if settings_value.get("onboarding_completed").is_none() {
        settings.onboarding_completed = !settings.selected_model.is_empty();
        updated = true;
    }

    // One-time What's New migration: migrations only run on an existing store
    // (fresh installs stamp the current version via get_default_settings). A
    // missing key here means a user upgrading from before it existed — blank it
    // so they see the current release's What's New, mirroring the onboarding
    // migration's explicit first-run-vs-upgrade decision.
    if settings_value.get("whats_new_last_seen_version").is_none() {
        settings.whats_new_last_seen_version = String::new();
        updated = true;
    }

    // DanyWhere: Handy's `push_to_talk` and its successor
    // `shortcut_activation` are read once by the step to start and hold
    // shortcuts (`start_keys::OldActivation`, from `end_keys::migrate`).

    // One-time storage limit migration (only while the new key is absent):
    // the count and age options gave way to a size limit for recordings.
    if settings_value.get("recording_storage_limit").is_none() {
        settings.recording_storage_limit =
            RecordingStorageLimit::for_retention(settings.recording_retention_period);
        updated = true;
    }

    // One-time spoken languages backfill for users onboarded before it was asked.
    // The guess always includes English, so it never decides a transcription
    // (`effective_language` only uses a lone language). Must run before the
    // Chinese script migrations: it reads `zh-Hans`/`zh-Hant`, and they read it.
    if settings.onboarding_completed && settings.spoken_languages.is_empty() {
        settings.spoken_languages = guessed_spoken_languages(settings, settings_value);
        updated = true;
    }

    // One-time Chinese script migration: the script used to be chosen through
    // `zh-Hans`/`zh-Hant` language intents. Split those into the recognition
    // language and the script setting; every other upgrading user keeps the
    // unconverted output they had. Only fresh installs get the locale default.
    if settings_value.get("chinese_script").is_none() {
        settings.chinese_script = match settings.selected_language.as_str() {
            "zh-Hans" => ChineseScript::Simplified,
            "zh-Hant" => ChineseScript::TraditionalTw,
            _ => ChineseScript::AsTranscribed,
        };
        if settings.chinese_script != ChineseScript::AsTranscribed {
            settings.selected_language = "zh".to_string();
        }
        updated = true;
    }

    // One-time Traditional split: `traditional` took its regional forms from
    // what was spoken (Hong Kong's for Cantonese, Taiwan's for Mandarin).
    // Keep Hong Kong's for people who speak Cantonese or whose OS's first
    // Traditional Chinese language is Hong Kong's or Macau's. People who
    // dictated both now get one region's forms for both.
    if settings_value
        .get("chinese_script")
        .and_then(|v| v.as_str())
        == Some("traditional")
    {
        let hong_kong = settings.spoken_languages.iter().any(|l| l == "yue")
            || os_languages().iter().find_map(|tag| {
                match crate::chinese_script::chinese_script_for_locale(tag) {
                    Some(s @ (ChineseScript::TraditionalTw | ChineseScript::TraditionalHk)) => {
                        Some(s)
                    }
                    _ => None,
                }
            }) == Some(ChineseScript::TraditionalHk);
        settings.chinese_script = if hong_kong {
            ChineseScript::TraditionalHk
        } else {
            ChineseScript::TraditionalTw
        };
        updated = true;
    }

    let stored_schema_version = settings_value
        .get("settings_schema_version")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    if stored_schema_version < 1 {
        // Before schema 1 this was a UI ordinal. Preserve the original safety
        // migration: a positive selection was ambiguous even in 0.1.
        let had_positive_legacy_selection = settings_value
            .get("transcribe_gpu_device")
            .and_then(|value| value.as_i64())
            .is_some_and(|value| value > 0);
        if had_positive_legacy_selection {
            settings.transcribe_accelerator = TranscribeAcceleratorSetting::Auto;
        }
    }
    if stored_schema_version < 2 {
        // transcribe.cpp 0.2 replaced integer registry indices with opaque
        // process-local handles. Clear every old index once.
        settings.transcribe_gpu_device = default_transcribe_gpu_device();
        settings.settings_schema_version = CURRENT_SETTINGS_SCHEMA_VERSION;
        updated = true;
    }
    if stored_schema_version < 3 {
        // Linux's default clipboard restore delay went from 60ms to 500ms.
        // Someone not pasting through the clipboard has never used the delay,
        // so give them the new default for when they switch to Shift+Insert.
        // People already pasting through the clipboard keep their value.
        if facts.platform() == KeyPlatform::Linux
            && settings.paste_delay_after_ms == 60
            && !matches!(
                settings.paste_method,
                PasteMethod::CtrlV | PasteMethod::CtrlShiftV | PasteMethod::ShiftInsert
            )
        {
            settings.paste_delay_after_ms = paste_delay_after_ms_on(KeyPlatform::Linux);
        }
        settings.settings_schema_version = CURRENT_SETTINGS_SCHEMA_VERSION;
        updated = true;
    }

    // The generic GPU choice was removed in favor of Auto or an exact device.
    // Normalize settings created by builds that exposed that short-lived option.
    if settings.transcribe_accelerator == TranscribeAcceleratorSetting::Gpu
        && settings.transcribe_gpu_device.is_none()
    {
        settings.transcribe_accelerator = TranscribeAcceleratorSetting::Auto;
        updated = true;
    }

    // One-time overlay migration (only while the new key is absent): the retired
    // overlay_position `none` meant "hide the overlay" → OverlayStyle::None; any
    // other position had it visible → Live. The position enum no longer has a
    // `none` variant (legacy "none" deserializes to Bottom via a serde alias), so
    // read the raw stored string to recover the old intent.
    if settings_value.get("overlay_style").is_none() {
        let was_hidden = settings_value
            .get("overlay_position")
            .and_then(|v| v.as_str())
            == Some("none");
        settings.overlay_style = if was_hidden {
            OverlayStyle::None
        } else {
            OverlayStyle::Live
        };
        updated = true;
    }

    // DanyWhere: the switch "Post Processing" becomes the mode
    // (`post_process_mode`, 2026-11-26), first in the flat values, which
    // the filling below gives the layers that lack it.
    if crate::post_process_mode::migrate_flat(settings, settings_value) {
        updated = true;
    }

    // DanyWhere: a stored profile without a profile value gets the flat
    // value it had (contract V5), after the migrations of the flat values
    // above and before those of a profile's own below, which win.
    if crate::profiles::fill_missing_values_from_flat(settings, settings_value) {
        updated = true;
    }
    // DanyWhere: the same for the defaults (`profile_layers`).
    if crate::profile_layers::fill_missing_defaults_from_flat(settings, settings_value) {
        updated = true;
    }
    // DanyWhere: the defaults' and every profile's own switch, before the
    // end shortcuts' steps, which read whether post-processing was reachable.
    if crate::post_process_mode::migrate_layers(settings, settings_value) {
        updated = true;
    }

    // DanyWhere: the end shortcuts take over "Append" (and before it the
    // trailing space and auto submit) and "Send Context", for the settings
    // and every stored profile; the retired shortcuts go. After the filling
    // above, as it reads what a profile had stored.
    if crate::end_keys::migrate(settings, settings_value) {
        updated = true;
    }

    // DanyWhere: one-time prompt library migration: the profiles' own copies
    // of their prompts become one library for all.
    if crate::prompt_library::migrate(settings, settings_value) {
        updated = true;
    }

    // DanyWhere: key combinations recorded with one side of a modifier
    // (`ctrl_left+space`) fire with either side; on every read, as it also
    // covers profiles imported since.
    if crate::key_sides::migrate_on(settings, facts.platform()) {
        updated = true;
    }

    updated
}

/// Likely spoken languages from existing settings and the OS; always includes English.
fn guessed_spoken_languages(
    settings: &AppSettings,
    settings_value: &serde_json::Value,
) -> Vec<String> {
    // Read the stored value: a missing key may hold the locale default, not a choice.
    let picked_script = settings_value
        .get("chinese_script")
        .and_then(|v| v.as_str())
        .is_some_and(|script| script != "as_transcribed");
    let intent = settings.selected_language.as_str();
    // A script says Chinese, unless the language they picked already does.
    let picked_chinese = crate::chinese_script::chinese_script_for_locale(intent).is_some();
    let tags = [
        (intent != "auto").then_some(intent),
        (picked_script && !picked_chinese).then_some("zh"),
        Some(settings.app_language.as_str()),
    ]
    .into_iter()
    .flatten()
    .chain(os_languages().iter().map(String::as_str));
    crate::language_guess::suggested_languages(tags)
}

/// The OS's languages ([`SystemFacts`]; none in tests, so migrations are
/// deterministic).
fn os_languages() -> &'static [String] {
    &system_facts().languages
}

/// Writes `settings` to `file`; only [`update`] calls it, under the lock. DanyWhere: a change of the flat values goes
/// where its value comes from: the defaults or the profile in use
/// (`profile_layers`).
fn store(file: &dyn SettingsFile, mut settings: AppSettings) {
    let _ = crate::profile_layers::route_flat(&mut settings);
    file.write(serde_json::to_value(&settings).unwrap());
}

/// DanyWhere: the lock of [`update`].
static SETTINGS_CHANGE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// DanyWhere (review of 2026-11-27, N7): reads the settings from `file`,
/// changes them with `change` and writes them, one such change at a time, so
/// that the writers in the background (OpenRouter's tier, a sign-in's
/// thread, an expired ChatGPT session) and the setup's commands don't
/// overwrite each other's change. Returns the settings before and after (for
/// `profile_effects::apply`); nothing is written when `change` fails. Keep
/// `change` to changing the settings: a change of the settings from inside it
/// is refused ([`locked_update`]).
pub fn update(
    file: &dyn SettingsFile,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    locked_update(
        &SETTINGS_CHANGE,
        || load(file),
        |settings| store(file, settings),
        change,
    )
}

thread_local! {
    /// The locks of [`locked_update`] this thread holds, by address.
    static HELD_LOCKS: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Marks a lock as held by this thread until dropped.
struct HeldLock(usize);

impl HeldLock {
    /// `None` when this thread holds the lock already.
    fn take(lock: &std::sync::Mutex<()>) -> Option<Self> {
        let address = lock as *const std::sync::Mutex<()> as usize;
        HELD_LOCKS.with(|held| {
            let mut held = held.borrow_mut();
            if held.contains(&address) {
                return None;
            }
            held.push(address);
            Some(Self(address))
        })
    }
}

impl Drop for HeldLock {
    fn drop(&mut self) {
        HELD_LOCKS.with(|held| held.borrow_mut().retain(|&address| address != self.0));
    }
}

/// The rule of [`update_settings`] for any store: `read`, `change` and
/// `write` under `lock`. A change made from inside a change of the same
/// store would wait for its own lock for ever; it is refused instead (the
/// outer change still lands), and logged, as it is a fault of its caller.
pub fn locked_update<S: Clone>(
    lock: &std::sync::Mutex<()>,
    read: impl FnOnce() -> S,
    write: impl FnOnce(S),
    change: impl FnOnce(&mut S) -> Result<(), String>,
) -> Result<(S, S), String> {
    let Some(_mine) = HeldLock::take(lock) else {
        log::error!("A settings change was started from inside another one; refused");
        return Err("settings change inside a settings change".to_string());
    };
    let _held = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let before = read();
    let mut after = before.clone();
    change(&mut after)?;
    write(after.clone());
    Ok((before, after))
}

pub fn get_stored_binding(settings: &AppSettings, id: &str) -> Result<ShortcutBinding, String> {
    settings
        .bindings
        .get(id)
        .cloned()
        .ok_or_else(|| format!("Binding with id '{}' not found", id))
}

/// Fakes of this module's ports, for tests here and elsewhere.
#[cfg(test)]
pub mod testing {
    use super::SettingsFile;
    use std::sync::Mutex;

    /// Settings kept in memory: a [`SettingsFile`] for tests of what reads
    /// and changes the settings. Counts its writes.
    #[derive(Default)]
    pub struct MemoryFile {
        stored: Mutex<Option<serde_json::Value>>,
        writes: Mutex<usize>,
    }

    impl MemoryFile {
        /// A file that holds `stored`, as an older version wrote it.
        pub fn holding(stored: serde_json::Value) -> Self {
            Self {
                stored: Mutex::new(Some(stored)),
                writes: Mutex::new(0),
            }
        }

        pub fn stored(&self) -> Option<serde_json::Value> {
            self.stored.lock().unwrap().clone()
        }

        pub fn writes(&self) -> usize {
            *self.writes.lock().unwrap()
        }
    }

    impl SettingsFile for MemoryFile {
        fn read(&self) -> Option<serde_json::Value> {
            self.stored()
        }

        fn write(&self, value: serde_json::Value) {
            *self.stored.lock().unwrap() = Some(value);
            *self.writes.lock().unwrap() += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::MemoryFile;
    use super::*;

    fn facts_on(platform: KeyPlatform) -> SystemFacts {
        SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        }
    }

    /// Layer rework S1: the defaults that differ by system come from the
    /// facts the app hands over, so every system's are checked here.
    #[test]
    fn the_platform_defaults_follow_the_facts_on_every_system() {
        for (platform, paste, keyboard, overlay, delay_after, modifier) in [
            (
                KeyPlatform::Macos,
                PasteMethod::CtrlV,
                KeyboardImplementation::HandyKeys,
                OverlayStyle::Live,
                60,
                "ctrl",
            ),
            (
                KeyPlatform::Windows,
                PasteMethod::CtrlV,
                KeyboardImplementation::HandyKeys,
                OverlayStyle::Live,
                60,
                "alt",
            ),
            (
                KeyPlatform::Linux,
                PasteMethod::ShiftInsert,
                KeyboardImplementation::Tauri,
                OverlayStyle::None,
                500,
                "alt",
            ),
        ] {
            let at = format!("{platform:?}");
            let settings = get_default_settings_for(&facts_on(platform));
            assert_eq!(settings.paste_method, paste, "{at}");
            assert_eq!(settings.keyboard_implementation, keyboard, "{at}");
            assert_eq!(settings.overlay_style, overlay, "{at}");
            assert_eq!(settings.paste_delay_after_ms, delay_after, "{at}");
            for (binding, key) in [
                ("paste_last_transcript", "v"),
                ("copy_last_transcript", "c"),
                ("cycle_word_list", "l"),
                (crate::app_profiles::TOGGLE_BINDING, "a"),
            ] {
                let expected = format!("{modifier}+shift+{key}");
                assert_eq!(
                    settings.bindings[binding].default_binding, expected,
                    "{at} {binding}"
                );
                assert_eq!(
                    settings.bindings[binding].current_binding, expected,
                    "{at} {binding}"
                );
            }
            assert_eq!(
                settings.start_keys,
                crate::start_keys::factory_start_keys_on(platform),
                "{at}"
            );
            assert_eq!(
                settings.hold_keys,
                crate::start_keys::factory_hold_keys_on(platform),
                "{at}"
            );
            assert_eq!(
                settings.instruction_keys,
                crate::instruction_keys::factory_instruction_keys_on(platform),
                "{at}"
            );
            assert_eq!(
                settings.end_keys,
                crate::end_keys::factory_end_keys_on(
                    platform,
                    &crate::end_keys::FactoryEndNames::for_locale("en")
                ),
                "{at}"
            );
        }
    }

    #[test]
    fn apple_intelligence_and_the_local_model_are_offered_as_the_facts_say() {
        let offered = SystemFacts {
            apple_intelligence: true,
            local_model: Some("gemma-4-12b".to_string()),
            ..facts_on(KeyPlatform::Macos)
        };
        let settings = get_default_settings_for(&offered);
        let ids: Vec<&str> = settings
            .post_process_providers
            .iter()
            .map(|provider| provider.id.as_str())
            .collect();
        let at = |id: &str| {
            ids.iter()
                .position(|known| *known == id)
                .unwrap_or_else(|| panic!("{id} in {ids:?}"))
        };
        assert!(at(APPLE_INTELLIGENCE_PROVIDER_ID) < at(LOCAL_MODEL_PROVIDER_ID));
        assert!(at(LOCAL_MODEL_PROVIDER_ID) < at("bedrock_mantle"));
        let local = settings
            .post_process_provider(LOCAL_MODEL_PROVIDER_ID)
            .expect("the local model's provider");
        assert_eq!(local.label, "DanyWhere (local)");
        assert_eq!(local.base_url, LOCAL_MODEL_BASE_URL);
        assert!(!local.allow_base_url_edit);
        assert!(local.supports_structured_output);
        assert_eq!(local.api_format, PostProcessApiFormat::OpenAi);
        assert_eq!(
            settings.post_process_models[LOCAL_MODEL_PROVIDER_ID],
            "gemma-4-12b"
        );
        assert_eq!(
            settings.post_process_models[APPLE_INTELLIGENCE_PROVIDER_ID],
            APPLE_INTELLIGENCE_DEFAULT_MODEL_ID
        );
        assert!(settings
            .post_process_api_keys
            .0
            .contains_key(LOCAL_MODEL_PROVIDER_ID));
        assert_eq!(
            default_model_for_provider_with(&offered, LOCAL_MODEL_PROVIDER_ID),
            "gemma-4-12b"
        );

        let without = SystemFacts {
            local_model: None,
            ..facts_on(KeyPlatform::Macos)
        };
        let settings = get_default_settings_for(&without);
        for id in [APPLE_INTELLIGENCE_PROVIDER_ID, LOCAL_MODEL_PROVIDER_ID] {
            assert!(settings.post_process_provider(id).is_none(), "{id}");
            assert!(!settings.post_process_models.contains_key(id), "{id}");
        }
        assert_eq!(
            default_model_for_provider_with(&without, LOCAL_MODEL_PROVIDER_ID),
            ""
        );
        assert_eq!(
            settings.post_process_provider("chatgpt").unwrap().base_url,
            CHATGPT_API_BASE
        );
    }

    #[test]
    fn the_linux_paste_delay_migration_follows_the_platform_facts() {
        let mut stored = default_settings_json();
        stored["settings_schema_version"] = serde_json::json!(2);
        stored["paste_method"] = serde_json::json!("direct");
        stored["paste_delay_after_ms"] = serde_json::json!(60);
        let (linux, _) = loaded_with(&facts_on(KeyPlatform::Linux), Some(stored.clone()));
        assert_eq!(linux.paste_delay_after_ms, 500);
        let (mac, _) = loaded_with(&facts_on(KeyPlatform::Macos), Some(stored));
        assert_eq!(mac.paste_delay_after_ms, 60);
    }

    #[test]
    fn a_new_installation_takes_language_and_version_from_the_facts() {
        let facts = SystemFacts {
            locale: Some("de_AT".to_string()),
            app_version: Some("9.8.7".to_string()),
            ..SystemFacts::default()
        };
        let settings = get_default_settings_for(&facts);
        assert_eq!(settings.app_language, "de-AT");
        assert_eq!(settings.whats_new_last_seen_version, "9.8.7");
        let unset = get_default_settings_for(&SystemFacts::default());
        assert_eq!(unset.app_language, "en");
        assert_eq!(unset.whats_new_last_seen_version, env!("CARGO_PKG_VERSION"));
    }

    /// DanyWhere: the start shortcuts are a list of their own since
    /// 2026-11-26 (`start_keys`), no bindings.
    #[test]
    fn the_start_shortcuts_are_no_bindings_any_more() {
        let settings = get_default_settings();
        for legacy in crate::start_keys::LEGACY_START_BINDINGS {
            assert!(!settings.bindings.contains_key(legacy), "{legacy}");
        }
        assert!(!settings.start_keys.is_empty());
    }

    #[test]
    fn copy_last_transcript_has_a_shortcut_next_to_paste_last() {
        // User, 2026-11-14: ⌃⇧V pastes and ⌃⇧C copies, with Accessibility
        // or without; Alt+Shift elsewhere, like paste last.
        for (platform, expected) in [
            (KeyPlatform::Macos, "ctrl+shift+c"),
            (KeyPlatform::Windows, "alt+shift+c"),
            (KeyPlatform::Linux, "alt+shift+c"),
        ] {
            let defaults = get_default_settings_for(&facts_on(platform));
            let copy = defaults.bindings.get("copy_last_transcript");
            assert_eq!(copy.map(|b| b.default_binding.as_str()), Some(expected));
            assert_eq!(copy.map(|b| b.current_binding.as_str()), Some(expected));
            assert_eq!(copy.map(|b| b.name.as_str()), Some("Copy Last Transcript"));
            let others = defaults
                .bindings
                .values()
                .filter(|b| b.id != "copy_last_transcript" && b.default_binding == expected)
                .count();
            assert_eq!(others, 0, "{expected} is taken");
        }
    }

    #[test]
    fn stored_binding_returns_the_requested_binding() {
        let settings = get_default_settings();

        let result = get_stored_binding(&settings, "cycle_word_list");

        assert_eq!(result.unwrap().id, "cycle_word_list");
    }

    #[test]
    fn unknown_stored_binding_returns_an_error() {
        let settings = get_default_settings();

        let result = get_stored_binding(&settings, "unknown");

        assert_eq!(result.unwrap_err(), "Binding with id 'unknown' not found");
    }

    fn default_settings_json() -> serde_json::Value {
        serde_json::to_value(get_default_settings()).unwrap()
    }

    /// DanyWhere: the input method's guide is unseen on a new install and
    /// in settings saved before it existed (those users see it once).
    #[test]
    fn the_input_method_guide_starts_unseen() {
        assert!(!get_default_settings().input_method_guide_seen);
        let mut stored = default_settings_json();
        stored
            .as_object_mut()
            .unwrap()
            .remove("input_method_guide_seen");
        let settings: AppSettings = serde_json::from_value(stored).expect("old settings parse");
        assert!(!settings.input_method_guide_seen);

        let mut stored = default_settings_json();
        stored["input_method_guide_seen"] = serde_json::json!(true);
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        assert!(settings.input_method_guide_seen);
    }

    /// DanyWhere (user, 2026-11-27: "Töne ab Werk an auf alle Fälle"): a new
    /// installation plays the sounds, which the introduction video for
    /// beginners explains. A stored installation keeps its own choice
    /// (`empty_store_parses_with_defaults`: a store without the key stays
    /// silent, as Handy's always was).
    #[test]
    fn a_new_installation_plays_the_sounds() {
        let settings = get_default_settings();
        assert!(settings.audio_feedback);
        assert!(settings.done_sound);
    }

    /// Every field must survive a partial store: a missing key must never fail
    /// the whole-settings parse (#1619). `json!({})` is the extreme case.
    #[test]
    fn empty_store_parses_with_defaults() {
        let settings: AppSettings = serde_json::from_value(serde_json::json!({}))
            .expect("all AppSettings fields need serde defaults");
        assert_eq!(settings.start_keys, crate::start_keys::default_start_keys());
        assert_eq!(settings.hold_keys, crate::start_keys::default_hold_keys());
        assert_eq!(settings.hold_threshold_ms, default_hold_threshold_ms());
        assert!(!settings.audio_feedback);
        assert!(settings.filler_word_removal_enabled);
        // Bindings default to empty; the load path merges the real defaults in.
        assert!(settings.bindings.is_empty());
    }

    /// DanyWhere: the word list check costs a request to the provider, so
    /// it is off for new installations and for stores from before it.
    #[test]
    fn the_word_list_check_is_off_until_switched_on() {
        assert!(!get_default_settings().word_list_llm_check);
        let stored: AppSettings = serde_json::from_value(serde_json::json!({}))
            .expect("all AppSettings fields need serde defaults");
        assert!(!stored.word_list_llm_check);
        let on: AppSettings =
            serde_json::from_value(serde_json::json!({ "word_list_llm_check": true }))
                .expect("parses");
        assert!(on.word_list_llm_check);
    }

    /// DanyWhere: the done sound is on for new installations and for every
    /// store written before it existed.
    #[test]
    fn a_store_without_the_done_sound_turns_it_on() {
        let settings: AppSettings = serde_json::from_value(serde_json::json!({}))
            .expect("all AppSettings fields need serde defaults");
        assert!(settings.done_sound);
        assert!(get_default_settings().done_sound);
    }

    /// Frozen snapshot of a real v0.9.0-era settings store, as written to
    /// disk. This pins backwards compatibility: it must always parse strictly
    /// (no salvage). Schema migrations may then rewrite fields whose native
    /// meaning changed.
    ///
    /// If a schema change breaks this test, do NOT just update the fixture —
    /// it stands in for the stores on users' machines. Add a
    /// `#[serde(alias)]`/`#[serde(other)]` or a one-time migration in
    /// `apply_settings_migrations` so old values keep loading, and only extend
    /// the fixture alongside that.
    #[test]
    fn frozen_v0_9_store_parses_strictly_then_migrates_device_index() {
        // Note "log_level": 2 — the legacy numeric format, kept deliberately.
        let stored: serde_json::Value = serde_json::from_str(
            r##"{
            "settings_schema_version": 1,
            "bindings": {
                "transcribe": {
                    "id": "transcribe",
                    "name": "Transcribe",
                    "description": "Converts your speech into text.",
                    "default_binding": "option+space",
                    "current_binding": "f13"
                },
                "transcribe_with_post_process": {
                    "id": "transcribe_with_post_process",
                    "name": "Transcribe with Post-Processing",
                    "description": "Converts your speech into text and applies AI post-processing.",
                    "default_binding": "option+shift+space",
                    "current_binding": "option+shift+space"
                },
                "cancel": {
                    "id": "cancel",
                    "name": "Cancel",
                    "description": "Cancels the current recording.",
                    "default_binding": "escape",
                    "current_binding": "escape"
                }
            },
            "push_to_talk": false,
            "audio_feedback": true,
            "audio_feedback_volume": 0.8,
            "sound_theme": "pop",
            "start_hidden": false,
            "autostart_enabled": true,
            "update_checks_enabled": true,
            "show_whats_new_on_update": true,
            "whats_new_last_seen_version": "0.9.0",
            "selected_model": "whisper-large-v3-turbo",
            "onboarding_completed": true,
            "always_on_microphone": false,
            "selected_microphone": "MacBook Pro Microphone",
            "clamshell_microphone": null,
            "selected_output_device": null,
            "translate_to_english": false,
            "selected_language": "en",
            "overlay_position": "bottom",
            "debug_mode": false,
            "log_level": 2,
            "custom_words": ["Handy", "cjpais"],
            "model_unload_timeout": "min5",
            "word_correction_threshold": 0.18,
            "history_limit": 5,
            "recording_retention_period": "preserve_limit",
            "paste_method": "ctrl_v",
            "clipboard_handling": "dont_modify",
            "auto_submit": false,
            "auto_submit_key": "enter",
            "post_process_enabled": false,
            "post_process_provider_id": "openai",
            "post_process_providers": [
                {
                    "id": "openai",
                    "label": "OpenAI",
                    "base_url": "https://api.openai.com/v1",
                    "allow_base_url_edit": false,
                    "models_endpoint": null,
                    "supports_structured_output": true
                }
            ],
            "post_process_api_keys": { "openai": "" },
            "post_process_models": { "openai": "gpt-4o-mini" },
            "post_process_prompts": [
                { "id": "default", "name": "Default", "prompt": "Clean up the transcript." }
            ],
            "post_process_selected_prompt_id": null,
            "mute_while_recording": false,
            "append_trailing_space": false,
            "app_language": "en",
            "experimental_enabled": false,
            "lazy_stream_close": false,
            "keyboard_implementation": "handy_keys",
            "show_tray_icon": true,
            "paste_delay_ms": 60,
            "typing_tool": "auto",
            "external_script_path": null,
            "custom_filler_words": null,
            "transcribe_accelerator": "gpu",
            "ort_accelerator": "auto",
            "transcribe_gpu_device": 0,
            "extra_recording_buffer_ms": 0,
            "vad_enabled": true,
            "overlay_style": "live"
        }"##,
        )
        .expect("fixture is valid JSON");

        let mut settings: AppSettings = serde_json::from_value(stored.clone())
            .expect("a stored v0.9.0 settings object must keep parsing strictly");

        assert_eq!(settings.selected_model, "whisper-large-v3-turbo");
        assert!(!settings.accessibility_skipped);
        // DanyWhere: no effort stored yet = every model's default.
        assert!(settings.post_process_efforts.is_empty());
        assert_eq!(settings.clipboard_notice_ms, 2500);
        assert_eq!(settings.bindings["transcribe"].current_binding, "f13");
        assert_eq!(settings.log_level, LogLevel::Debug);
        assert_eq!(settings.sound_theme, SoundTheme::Pop);
        assert!(settings.filler_word_removal_enabled);
        assert_eq!(settings.vad_backend, VadBackend::Silero);
        assert!(
            settings.long_form_chunking,
            "chunking is on for settings saved before it existed"
        );

        // The 0.1 integer device index is cleared once for transcribe.cpp 0.2.
        // Without an exact device, the retired generic GPU choice becomes Auto.
        assert!(apply_settings_migrations(&mut settings, &stored));
        assert_eq!(
            settings.settings_schema_version,
            CURRENT_SETTINGS_SCHEMA_VERSION
        );
        assert_eq!(
            settings.transcribe_accelerator,
            TranscribeAcceleratorSetting::Auto
        );
        // The retired push_to_talk bool (false in this fixture) is Handy's
        // "Toggle": start shortcuts only, the first with its own f13
        // (DanyWhere, `start_keys`, 2026-11-26).
        assert_eq!(settings.start_keys[0].shortcut, "f13");
        assert!(settings.hold_keys.is_empty());
        assert!(!settings.bindings.contains_key("transcribe"));
        assert_eq!(settings.transcribe_gpu_device, None);
    }

    /// A store of DanyWhere 0.5.0 on macOS as it came: the twelve ends,
    /// "Automatic" with the two start shortcuts and their hold ends, the
    /// switch "Post Processing" on in the defaults and off in a profile
    /// "work" of its own.
    fn store_of_0_5_0() -> serde_json::Value {
        let binding = |id: &str, keys: &str| {
            serde_json::json!({ "id": id, "name": "", "description": "",
                "default_binding": keys, "current_binding": keys })
        };
        let mut values = serde_json::to_value(crate::profiles::ProfileValues::default()).unwrap();
        {
            let map = values.as_object_mut().unwrap();
            for field in [
                "post_process_mode",
                "instruction_keys",
                "start_keys",
                "hold_keys",
            ] {
                map.remove(field);
            }
            map.insert("post_process_enabled".into(), serde_json::json!(true));
            map.insert("end_keys".into(), crate::end_keys::twelve_stored());
            map.insert(
                "shortcut_activation".into(),
                serde_json::json!("hold_or_toggle"),
            );
            map.insert(
                "hold_ends".into(),
                serde_json::json!({
                    "transcribe": { "append_text": " ", "post_process": false, "send_context": false },
                    "transcribe_with_post_process": { "append_text": " ", "post_process": true, "send_context": true }
                }),
            );
            let bindings = map["bindings"].as_object_mut().unwrap();
            bindings.insert("transcribe".into(), binding("transcribe", "ctrl+space"));
            bindings.insert(
                "transcribe_with_post_process".into(),
                binding("transcribe_with_post_process", "ctrl+shift+space"),
            );
        }
        let mut work = values.clone();
        work["post_process_enabled"] = serde_json::json!(false);
        let mut stored = serde_json::to_value(get_default_settings()).unwrap();
        let map = stored.as_object_mut().unwrap();
        if let serde_json::Value::Object(flat) = values.clone() {
            map.extend(flat);
        }
        for field in [
            "post_process_mode",
            "instruction_keys",
            "start_keys",
            "hold_keys",
        ] {
            map.remove(field);
        }
        map.insert("default_values".into(), values);
        map.insert("active_profile_id".into(), serde_json::json!("default"));
        map.insert(
            "profiles".into(),
            serde_json::json!([{
                "id": "work", "name": "Arbeit", "apps": [], "values": work,
                "own": ["post_process_enabled"], "own_entries": {}
            }]),
        );
        stored
    }

    #[test]
    fn a_store_of_0_5_0_takes_variant_b_in_every_layer() {
        // The end shortcuts' migration (`end_keys::migrate`) follows this
        // build's platform; the store is one of macOS.
        if KeyPlatform::current() != KeyPlatform::Macos {
            return;
        }
        let stored = store_of_0_5_0();
        let mut settings: AppSettings = serde_json::from_value(stored.clone()).unwrap();
        assert!(apply_settings_migrations(&mut settings, &stored));
        let mac = crate::append_text::KeyPlatform::Macos;
        let defaults = settings.default_values.clone().unwrap();
        for (layer, values) in [
            (
                "flat",
                crate::profiles::ProfileValues::from_settings(&settings),
            ),
            ("defaults", defaults),
        ] {
            assert_eq!(
                values.post_process_mode,
                PostProcessMode::WithInstructionKey,
                "{layer}"
            );
            assert_eq!(values.end_keys.len(), 6, "{layer}");
            // The six of now (user, 2026-11-26, 22:35): ↩ sends, ⌥↩ doesn't.
            assert_eq!(
                values
                    .end_keys
                    .iter()
                    .map(|end| (end.shortcut.as_str(), end.append_text.as_str()))
                    .collect::<Vec<_>>(),
                [
                    ("ctrl+space", " "),
                    ("ctrl+shift+space", ""),
                    ("option+return", r"\n\n"),
                    ("option+shift+return", r"\n"),
                    ("return", "{Enter}"),
                    ("shift+return", "{Shift+Enter}"),
                ],
                "{layer}"
            );
            assert!(
                values.end_keys.iter().all(|end| !end.name.contains('·')),
                "{layer}: {:?}",
                values.end_keys
            );
            assert_eq!(
                values.hold_keys,
                crate::start_keys::factory_hold_keys_on(mac),
                "{layer}"
            );
            assert_eq!(
                values.instruction_keys,
                crate::instruction_keys::factory_instruction_keys_on(mac),
                "{layer}"
            );
        }
        let work = &settings.profiles[0];
        assert_eq!(work.values.post_process_mode, PostProcessMode::Never);
        assert!(work.own.contains("post_process_mode"), "{:?}", work.own);
        assert_eq!(work.values.end_keys.len(), 6);
        // A second read writes nothing.
        let written = serde_json::to_value(&settings).unwrap();
        let mut again: AppSettings = serde_json::from_value(written.clone()).unwrap();
        assert!(!apply_settings_migrations(&mut again, &written));
    }

    #[test]
    fn salvage_preserves_valid_fields_when_one_value_is_invalid() {
        let mut stored = default_settings_json();
        let map = stored.as_object_mut().unwrap();
        map.insert(
            "selected_model".into(),
            serde_json::json!("parakeet-tdt-0.6b-v3"),
        );
        map.insert("onboarding_completed".into(), serde_json::json!(true));
        // An enum variant this build doesn't know, e.g. written by a newer
        // version before a downgrade.
        map.insert("sound_theme".into(), serde_json::json!("theremin"));
        stored["bindings"]["cycle_word_list"]["current_binding"] = serde_json::json!("f13");

        // Precondition: this is exactly the whole-store parse failure from
        // #1619 that used to reset everything to defaults.
        assert!(serde_json::from_value::<AppSettings>(stored.clone()).is_err());

        let salvaged = salvage_settings(&stored);
        assert_eq!(salvaged.selected_model, "parakeet-tdt-0.6b-v3");
        assert!(salvaged.onboarding_completed);
        assert_eq!(salvaged.bindings["cycle_word_list"].current_binding, "f13");
        assert_eq!(salvaged.sound_theme, default_sound_theme());
    }

    #[test]
    fn salvage_drops_only_wrong_typed_fields() {
        let mut stored = default_settings_json();
        let map = stored.as_object_mut().unwrap();
        map.insert("paste_delay_ms".into(), serde_json::json!("sixty"));
        map.insert("sound_theme".into(), serde_json::json!(42));
        map.insert("custom_words".into(), serde_json::json!(["handy"]));

        assert!(serde_json::from_value::<AppSettings>(stored.clone()).is_err());

        let salvaged = salvage_settings(&stored);
        assert_eq!(salvaged.paste_delay_ms, default_paste_delay_ms());
        assert_eq!(salvaged.sound_theme, default_sound_theme());
        assert_eq!(salvaged.custom_words, vec!["handy".to_string()]);
    }

    #[test]
    fn default_shortcuts_do_not_conflict_with_ibus_input_method_switch() {
        let defaults = get_default_settings_for(&facts_on(KeyPlatform::Linux));
        assert_eq!(defaults.start_keys[0].shortcut, "ctrl+alt+space");
        assert_eq!(defaults.hold_keys[1].shortcut, "ctrl+alt+shift+space");
    }

    #[test]
    fn salvage_of_poisoned_bindings_keeps_other_fields() {
        let mut stored = default_settings_json();
        let map = stored.as_object_mut().unwrap();
        // One malformed entry poisons the whole bindings map, but must not
        // take the rest of the settings down with it.
        map.insert(
            "bindings".into(),
            serde_json::json!({ "transcribe": { "id": 42 } }),
        );
        map.insert("selected_model".into(), serde_json::json!("whisper-small"));

        assert!(serde_json::from_value::<AppSettings>(stored.clone()).is_err());

        let salvaged = salvage_settings(&stored);
        assert_eq!(salvaged.selected_model, "whisper-small");
        let defaults = get_default_settings();
        assert_eq!(
            salvaged.bindings["cycle_word_list"].current_binding,
            defaults.bindings["cycle_word_list"].current_binding
        );
    }

    #[test]
    fn salvage_tolerates_unknown_keys() {
        let mut stored = default_settings_json();
        let map = stored.as_object_mut().unwrap();
        map.insert(
            "field_from_the_future".into(),
            serde_json::json!({ "nested": true }),
        );
        map.insert("selected_model".into(), serde_json::json!("kept"));
        map.insert("sound_theme".into(), serde_json::json!("theremin"));

        let salvaged = salvage_settings(&stored);
        assert_eq!(salvaged.selected_model, "kept");
        assert_eq!(salvaged.sound_theme, default_sound_theme());
    }

    #[test]
    fn the_word_correction_threshold_is_no_setting_any_more() {
        // DanyWhere: the fuzzy replacement it tuned no longer runs. An older
        // store's value is read past (see the v0.9 fixture) and not written
        // again.
        assert!(default_settings_json()
            .get("word_correction_threshold")
            .is_none());
    }

    #[test]
    fn salvage_of_non_object_store_falls_back_to_defaults() {
        for stored in [
            serde_json::json!("corrupt"),
            serde_json::json!(null),
            serde_json::json!([1, 2, 3]),
        ] {
            let salvaged = salvage_settings(&stored);
            assert_eq!(
                serde_json::to_value(&salvaged).unwrap(),
                default_settings_json()
            );
        }
    }

    #[test]
    fn default_settings_disable_auto_submit() {
        let settings = get_default_settings();
        assert!(!settings.auto_submit);
        assert_eq!(settings.auto_submit_key, AutoSubmitKey::Enter);
        assert_eq!(
            settings.settings_schema_version,
            CURRENT_SETTINGS_SCHEMA_VERSION
        );
    }

    #[test]
    fn default_overlay_style_is_live_when_overlay_defaults_on() {
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
            let settings = get_default_settings_for(&facts_on(platform));
            assert_eq!(settings.overlay_style, OverlayStyle::Live, "{platform:?}");
        }
    }

    #[test]
    fn overlay_migration_keeps_disabled_overlay_off() {
        let mut settings = get_default_settings();

        // Legacy store: overlay was hidden via the retired position "none".
        let raw = serde_json::json!({
            "selected_model": "",
            "overlay_position": "none"
        });

        assert!(apply_settings_migrations(&mut settings, &raw));
        assert_eq!(settings.overlay_style, OverlayStyle::None);
    }

    /// DanyWhere: the trailing space and auto submit become the end
    /// shortcuts' "Append" text when the store is read (`end_keys::migrate`).
    #[test]
    fn append_migration_runs_when_the_store_is_read() {
        let raw = serde_json::json!({
            "append_trailing_space": true,
            "auto_submit": true,
            "auto_submit_key": "ctrl_enter"
        });
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
        assert!(apply_settings_migrations(&mut settings, &raw));
        assert_eq!(settings.end_keys[0].append_text, r"\s{Ctrl+Enter}");
        // The defaults are made from the migrated flat values: every end
        // (on Linux one, whose second end did the same, 2026-11-28).
        crate::profiles::ensure_profiles(&mut settings);
        let defaults = crate::profiles::default_values(&settings);
        assert!(!defaults.end_keys.is_empty());
        for end in &defaults.end_keys {
            assert_eq!(end.append_text, r"\s{Ctrl+Enter}", "{}", end.id);
        }
    }

    /// DanyWhere: a combination recorded with one side (`ctrl_left+space`)
    /// loses it when the store is read, in the flat values, the defaults and
    /// every profile (`key_sides::migrate_on`); modifiers alone keep theirs, and
    /// the defaults and the profiles stay coupled.
    #[test]
    fn reading_the_store_takes_the_sides_off_key_combinations() {
        let mut settings = get_default_settings();
        settings.start_keys[0].shortcut = "ctrl_left+space".to_string();
        settings.hold_keys[0].shortcut = "ctrl_left+space".to_string();
        settings
            .bindings
            .get_mut("copy_last_transcript")
            .unwrap()
            .current_binding = "option_right".to_string();
        // The ends with the start and hold combinations, as 0.2.5's got them.
        let (_, post) =
            crate::start_keys::factory_combinations_on(crate::append_text::KeyPlatform::current());
        settings.end_keys = crate::end_keys::builtin_for_keys(("ctrl_left+space", post), "", false);
        crate::profiles::ensure_profiles(&mut settings);
        let work = crate::profiles::profile_for_test(&settings, "work", "Work", |_| {});
        settings.profiles.push(work);
        let raw = serde_json::to_value(&settings).expect("serializes");
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
        assert!(apply_settings_migrations(&mut settings, &raw));
        let defaults = settings.default_values.clone().expect("defaults");
        for bindings in [
            &settings.bindings,
            &defaults.bindings,
            &settings.profiles[0].values.bindings,
        ] {
            assert_eq!(
                bindings["copy_last_transcript"].current_binding,
                "option_right"
            );
        }
        for starts in [
            &settings.start_keys,
            &defaults.start_keys,
            &settings.profiles[0].values.start_keys,
        ] {
            assert_eq!(starts[0].shortcut, "ctrl+space");
        }
        for ends in [
            &settings.end_keys,
            &defaults.end_keys,
            &settings.profiles[0].values.end_keys,
        ] {
            assert_eq!(ends[0].shortcut, "ctrl+space", "with its start shortcut");
        }
        assert!(
            !crate::profiles::ensure_profiles(&mut settings),
            "nothing to route"
        );
        let raw = serde_json::to_value(&settings).expect("serializes");
        assert!(!apply_settings_migrations(&mut settings, &raw), "once");
    }

    /// DanyWhere: a store written on another system (or by hand) gets this
    /// system's key names in "Append" when it is read, in the flat value and
    /// in every profile, so none of them turns invalid by moving.
    #[test]
    fn reading_the_store_gives_append_the_systems_key_names() {
        use crate::append_text::{localize, parse, Append, AppendKey, KeyPlatform};
        // Every system's name of the key, so at least two are foreign here.
        let written = "{Cmd+Enter}{Win+Enter}{Super+Enter}{Return}";
        let mut settings = get_default_settings();
        settings.end_keys[0].append_text = written.to_string();
        crate::profiles::ensure_profiles(&mut settings);
        let work = crate::profiles::profile_for_test(&settings, "work", "Work", |_| {});
        settings.profiles.push(work);
        let raw = serde_json::to_value(&settings).expect("serializes");
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
        assert!(apply_settings_migrations(&mut settings, &raw));
        let defaults = settings.default_values.clone().expect("defaults");
        for value in [
            &settings.end_keys[0].append_text,
            &settings.profiles[0].values.end_keys[0].append_text,
            &defaults.end_keys[0].append_text,
        ] {
            // Only this system's names are left.
            assert_eq!(&localize(value, KeyPlatform::current()), value);
            assert_eq!(
                Append::from_parts(&parse(value)).keys,
                vec![
                    AppendKey::CmdEnter,
                    AppendKey::CmdEnter,
                    AppendKey::CmdEnter,
                    AppendKey::Enter
                ],
                "{value}"
            );
        }

        // Once stored, the next read changes nothing.
        let raw = serde_json::to_value(&settings).expect("serializes");
        let mut again: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
        assert!(!apply_settings_migrations(&mut again, &raw));
    }

    #[test]
    fn legacy_none_overlay_position_deserializes_to_bottom() {
        // A persisted "none" must not fail the whole settings load; the serde
        // alias folds it onto Bottom (visibility is owned by overlay_style).
        let raw = serde_json::json!({ "overlay_position": "none" });
        let position: OverlayPosition =
            serde_json::from_value(raw.get("overlay_position").unwrap().clone())
                .expect("legacy \"none\" should deserialize, not error");
        assert_eq!(position, OverlayPosition::Bottom);
    }

    #[test]
    fn overlay_migration_promotes_enabled_overlay_to_live() {
        let mut settings = get_default_settings();
        settings.overlay_position = OverlayPosition::Top;
        settings.overlay_style = OverlayStyle::Minimal;

        let raw = serde_json::json!({
            "selected_model": "",
            "overlay_position": "top"
        });

        assert!(apply_settings_migrations(&mut settings, &raw));
        assert_eq!(settings.overlay_style, OverlayStyle::Live);
        assert_eq!(settings.overlay_position, OverlayPosition::Top);
    }

    #[test]
    fn chinese_script_migration_only_carries_over_legacy_intents() {
        for (intent, language, script) in [
            ("zh-Hans", "zh", ChineseScript::Simplified),
            ("zh-Hant", "zh", ChineseScript::TraditionalTw),
            ("auto", "auto", ChineseScript::AsTranscribed),
        ] {
            let mut settings = get_default_settings();
            settings.selected_language = intent.to_string();
            settings.chinese_script = ChineseScript::TraditionalTw;
            let raw = serde_json::json!({ "selected_language": intent });

            assert!(apply_settings_migrations(&mut settings, &raw));
            assert_eq!(settings.selected_language, language);
            assert_eq!(settings.chinese_script, script);
        }
    }

    /// Spoken languages backfilled for an onboarded upgrader with these stored
    /// settings (merged over the defaults, as a stored file deserializes).
    fn backfilled(stored: serde_json::Value) -> AppSettings {
        let mut raw = serde_json::json!({
            "onboarding_completed": true,
            "selected_language": "auto",
            "app_language": "en"
        });
        raw.as_object_mut()
            .unwrap()
            .extend(stored.as_object().unwrap().clone());
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();
        apply_settings_migrations(&mut settings, &raw);
        settings
    }

    #[test]
    fn fresh_installs_have_only_the_global_word_list() {
        let defaults = get_default_settings();
        assert!(defaults.word_lists.is_empty());
        assert_eq!(defaults.active_word_list_id, None);
    }

    #[test]
    fn an_older_store_keeps_its_words_as_the_global_list() {
        let settings = backfilled(serde_json::json!({
            "custom_words": ["Sayuri", "DanyWhere"]
        }));
        assert_eq!(settings.custom_words, vec!["Sayuri", "DanyWhere"]);
        assert!(settings.word_lists.is_empty());
        assert_eq!(settings.active_word_list_id, None);
    }

    #[test]
    fn word_lists_round_trip_through_the_store() {
        let settings = backfilled(serde_json::json!({
            "custom_words": ["Sayuri"],
            "word_lists": [{ "id": "w1", "name": "Work", "words": ["Jira"] }],
            "active_word_list_id": "w1"
        }));
        assert_eq!(settings.word_lists.len(), 1);
        assert_eq!(settings.word_lists[0].name, "Work");
        assert_eq!(settings.active_word_list_id.as_deref(), Some("w1"));
    }

    #[test]
    fn recording_storage_limits_in_bytes() {
        assert_eq!(RecordingStorageLimit::Mb100.bytes(), Some(100_000_000));
        assert_eq!(RecordingStorageLimit::Mb500.bytes(), Some(500_000_000));
        assert_eq!(RecordingStorageLimit::Gb1.bytes(), Some(1_000_000_000));
        assert_eq!(RecordingStorageLimit::Gb5.bytes(), Some(5_000_000_000));
        assert_eq!(RecordingStorageLimit::Unlimited.bytes(), None);
    }

    #[test]
    fn fresh_installs_keep_500_mb_of_recordings() {
        assert_eq!(
            get_default_settings().recording_storage_limit,
            RecordingStorageLimit::Mb500
        );
        let parsed: AppSettings = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(parsed.recording_storage_limit, RecordingStorageLimit::Mb500);
    }

    #[test]
    fn retention_migrates_to_a_storage_limit() {
        for (period, limit) in [
            ("never", RecordingStorageLimit::Unlimited),
            ("preserve_limit", RecordingStorageLimit::Mb500),
            ("days3", RecordingStorageLimit::Mb500),
            ("weeks2", RecordingStorageLimit::Mb500),
            ("months3", RecordingStorageLimit::Mb500),
        ] {
            let settings = backfilled(serde_json::json!({
                "recording_retention_period": period
            }));
            assert_eq!(settings.recording_storage_limit, limit, "{period}");
        }
        // A store from before either key existed had the count limit.
        assert_eq!(
            backfilled(serde_json::json!({})).recording_storage_limit,
            RecordingStorageLimit::Mb500
        );
    }

    #[test]
    fn a_chosen_storage_limit_is_kept() {
        let settings = backfilled(serde_json::json!({
            "recording_retention_period": "never",
            "recording_storage_limit": "gb_1"
        }));
        assert_eq!(settings.recording_storage_limit, RecordingStorageLimit::Gb1);
    }

    /// The frontend sends the names specta generates in bindings.ts.
    #[test]
    fn storage_limits_use_the_names_the_frontend_sends() {
        for (limit, name) in [
            (RecordingStorageLimit::Mb100, "mb_100"),
            (RecordingStorageLimit::Mb500, "mb_500"),
            (RecordingStorageLimit::Gb1, "gb_1"),
            (RecordingStorageLimit::Gb5, "gb_5"),
            (RecordingStorageLimit::Unlimited, "unlimited"),
        ] {
            assert_eq!(serde_json::to_value(limit).unwrap(), name);
            assert_eq!(
                serde_json::from_value::<RecordingStorageLimit>(name.into()).unwrap(),
                limit
            );
        }
    }

    #[test]
    fn spoken_languages_backfill_guesses_with_english_included() {
        for (stored, spoken) in [
            (
                serde_json::json!({ "selected_language": "de" }),
                vec!["de", "en"],
            ),
            (serde_json::json!({ "selected_language": "en" }), vec!["en"]),
            (
                serde_json::json!({ "selected_language": "zh-Hant" }),
                vec!["zh", "en"],
            ),
            (
                serde_json::json!({ "chinese_script": "traditional" }),
                vec!["zh", "en"],
            ),
            (
                serde_json::json!({ "chinese_script": "as_transcribed" }),
                vec!["en"],
            ),
            // A picked language leads, the app's follows.
            (
                serde_json::json!({ "selected_language": "fr", "app_language": "de" }),
                vec!["fr", "de", "en"],
            ),
        ] {
            assert_eq!(
                backfilled(stored.clone()).spoken_languages,
                spoken,
                "{stored}"
            );
        }
    }

    #[test]
    fn spoken_languages_backfill_keeps_cantonese_on_hong_kong_forms() {
        let settings = backfilled(serde_json::json!({
            "selected_language": "yue",
            "chinese_script": "traditional"
        }));

        assert_eq!(settings.spoken_languages, vec!["yue", "en"]);
        assert_eq!(settings.chinese_script, ChineseScript::TraditionalHk);
    }

    #[test]
    fn spoken_languages_backfill_leaves_chosen_and_unasked_alone() {
        let chosen = backfilled(serde_json::json!({
            "selected_language": "de",
            "spoken_languages": ["ja"]
        }));
        assert_eq!(chosen.spoken_languages, vec!["ja"]);

        let unasked = backfilled(serde_json::json!({
            "onboarding_completed": false,
            "selected_language": "de"
        }));
        assert!(unasked.spoken_languages.is_empty());
    }

    /// DanyWhere: Handy's `push_to_talk` and its successor
    /// `shortcut_activation` become start and hold shortcuts once
    /// (`start_keys::OldActivation`, 2026-11-26): "Hold" holds only,
    /// "Toggle" starts only, "Auto" does both.
    fn migrated_from(raw: serde_json::Value) -> AppSettings {
        let mut settings = get_default_settings();
        assert!(apply_settings_migrations(&mut settings, &raw));
        settings
    }

    #[test]
    fn shortcut_activation_migration_maps_push_to_talk_true() {
        let settings = migrated_from(serde_json::json!({
            "selected_model": "",
            "push_to_talk": true
        }));
        assert!(settings.start_keys.is_empty());
        assert!(!settings.hold_keys.is_empty());
    }

    #[test]
    fn shortcut_activation_migration_maps_push_to_talk_false() {
        let settings = migrated_from(serde_json::json!({
            "selected_model": "",
            "push_to_talk": false
        }));
        assert!(!settings.start_keys.is_empty());
        assert!(settings.hold_keys.is_empty());
    }

    #[test]
    fn shortcut_activation_migration_respects_explicit_new_key() {
        let settings = migrated_from(serde_json::json!({
            "selected_model": "",
            "push_to_talk": true,
            "shortcut_activation": "hold_or_toggle"
        }));
        assert!(!settings.start_keys.is_empty());
        assert!(!settings.hold_keys.is_empty());
    }

    #[test]
    fn shortcut_activation_defaults_to_hold_or_toggle_without_legacy_key() {
        let settings = migrated_from(serde_json::json!({ "selected_model": "" }));
        assert!(!settings.start_keys.is_empty());
        assert!(!settings.hold_keys.is_empty());
    }

    #[test]
    fn gpu_device_migration_resets_legacy_positive_selection_to_auto() {
        let mut settings = get_default_settings();
        settings.transcribe_accelerator = TranscribeAcceleratorSetting::Gpu;

        let raw = serde_json::json!({
            "transcribe_accelerator": "gpu",
            "transcribe_gpu_device": 2
        });

        assert!(apply_settings_migrations(&mut settings, &raw));
        assert_eq!(
            settings.transcribe_accelerator,
            TranscribeAcceleratorSetting::Auto
        );
        assert_eq!(settings.transcribe_gpu_device, None);
        assert_eq!(
            settings.settings_schema_version,
            CURRENT_SETTINGS_SCHEMA_VERSION
        );
    }

    #[test]
    fn gpu_device_migration_maps_v1_automatic_gpu_to_auto() {
        let raw = serde_json::json!({
            "settings_schema_version": 1,
            "transcribe_accelerator": "gpu",
            "transcribe_gpu_device": 2
        });
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();

        assert!(apply_settings_migrations(&mut settings, &raw));
        assert_eq!(
            settings.transcribe_accelerator,
            TranscribeAcceleratorSetting::Auto
        );
        assert_eq!(settings.transcribe_gpu_device, None);
    }

    #[test]
    fn gpu_device_migration_maps_current_automatic_gpu_to_auto() {
        let raw = serde_json::json!({
            "settings_schema_version": CURRENT_SETTINGS_SCHEMA_VERSION,
            "onboarding_completed": false,
            "whats_new_last_seen_version": default_whats_new_last_seen_version(),
            "overlay_style": "live",
            "transcribe_accelerator": "gpu",
            "transcribe_gpu_device": null
        });
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();

        assert!(apply_settings_migrations(&mut settings, &raw));
        assert_eq!(
            settings.transcribe_accelerator,
            TranscribeAcceleratorSetting::Auto
        );
        assert_eq!(settings.transcribe_gpu_device, None);
    }

    #[test]
    fn gpu_device_migration_keeps_current_stable_selection() {
        let mut settings = get_default_settings();
        settings.transcribe_accelerator = TranscribeAcceleratorSetting::Gpu;
        settings.transcribe_gpu_device = Some("[\"vulkan\",\"id\",\"0000:01:00.0\"]".into());

        let raw = serde_json::json!({
            "settings_schema_version": CURRENT_SETTINGS_SCHEMA_VERSION,
            "onboarding_completed": false,
            "whats_new_last_seen_version": default_whats_new_last_seen_version(),
            "overlay_style": "live",
            "chinese_script": "as_transcribed",
            "recording_storage_limit": "mb_500",
            "transcribe_accelerator": "gpu",
            "transcribe_gpu_device": settings.transcribe_gpu_device,
            // DanyWhere: the prompt library is there already.
            "post_process_prompt_order": [],
            // DanyWhere: and the end, start and hold shortcuts and the
            // mode of post-processing.
            "end_keys": settings.end_keys,
            "start_keys": settings.start_keys,
            "hold_keys": settings.hold_keys,
            "post_process_mode": settings.post_process_mode
        });

        assert!(!apply_settings_migrations(&mut settings, &raw));
        assert_eq!(
            settings.transcribe_gpu_device.as_deref(),
            Some("[\"vulkan\",\"id\",\"0000:01:00.0\"]")
        );
    }

    #[test]
    fn post_process_defaults_sync_builtin_api_format_but_keep_custom() {
        let mut settings = get_default_settings();
        for provider in settings.post_process_providers.iter_mut() {
            match provider.id.as_str() {
                // Settings saved before the built-in provider moved to Messages
                "anthropic" => provider.api_format = PostProcessApiFormat::OpenAi,
                "custom" => provider.api_format = PostProcessApiFormat::Anthropic,
                _ => {}
            }
        }

        assert!(ensure_post_process_defaults(&mut settings));

        let format_of = |id: &str| settings.post_process_provider(id).unwrap().api_format;
        assert_eq!(format_of("anthropic"), PostProcessApiFormat::Anthropic);
        assert_eq!(format_of("custom"), PostProcessApiFormat::Anthropic);
    }

    /// DanyWhere: the fixed prompt frame (`prompt_frame`).
    #[test]
    fn handys_untouched_default_prompt_is_replaced_when_settings_load() {
        let mut settings = get_default_settings();
        settings.post_process_prompts[0].prompt =
            crate::prompt_frame::HANDY_IMPROVE_TRANSCRIPTIONS[2].to_string();

        assert!(ensure_post_process_defaults(&mut settings));
        assert_eq!(
            settings.post_process_prompts[0].prompt,
            crate::prompt_frame::IMPROVE_TRANSCRIPTIONS
        );
        assert!(!ensure_post_process_defaults(&mut settings));
    }

    /// DanyWhere: the prompt library (`prompt_library`) is made on the first
    /// read of settings from before it.
    #[test]
    fn the_prompt_library_is_made_when_older_settings_load() {
        let raw = serde_json::json!({
            "post_process_prompts": [
                {"id": "p1", "name": "Diktat", "prompt": "Clean it up."},
                {"id": "p2", "name": "Mail", "prompt": "Make an email."}
            ],
            "post_process_selected_prompt_id": "p2"
        });
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();
        apply_settings_migrations(&mut settings, &raw);
        assert_eq!(
            settings.post_process_prompt_order,
            vec![
                crate::prompt_library::PromptOrderEntry::new("p1", false),
                crate::prompt_library::PromptOrderEntry::new("p2", true),
            ]
        );
    }

    #[test]
    fn debug_output_redacts_api_keys() {
        let mut settings = get_default_settings();
        settings
            .post_process_api_keys
            .insert("openai".to_string(), "sk-proj-secret-key-12345".to_string());
        settings.post_process_api_keys.insert(
            "anthropic".to_string(),
            "sk-ant-secret-key-67890".to_string(),
        );
        settings
            .post_process_api_keys
            .insert("empty_provider".to_string(), "".to_string());

        let debug_output = format!("{:?}", settings);

        assert!(!debug_output.contains("sk-proj-secret-key-12345"));
        assert!(!debug_output.contains("sk-ant-secret-key-67890"));
        assert!(debug_output.contains("[REDACTED]"));
    }

    // ---- DanyWhere: profile values (P6) -----------------------------------

    /// A store from before the newer profile values: flat ones for them, a
    /// second profile without them, which still has Handy's trailing space.
    fn stored_before_new_profile_values() -> serde_json::Value {
        serde_json::json!({
            "selected_microphone": "USB Mic",
            "overlay_position": "top",
            "overlay_style": "minimal",
            "custom_words": ["Sayuri"],
            "append_text": "{Enter}",
            "active_profile_id": "default",
            "profiles": [
                { "id": "default", "name": "", "values": { "append_text": "{Enter}" } },
                { "id": "old", "name": "Old",
                  "values": { "selected_language": "fr", "append_trailing_space": true } }
            ]
        })
    }

    #[test]
    fn a_stored_profile_gets_the_flat_values_it_lacks_when_loaded() {
        let raw = stored_before_new_profile_values();
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
        assert!(apply_settings_migrations(&mut settings, &raw));
        let old = serde_json::to_value(&settings.profiles[1].values).expect("serializes");
        assert_eq!(old["selected_microphone"], "USB Mic");
        assert_eq!(old["overlay_position"], "top");
        assert_eq!(old["overlay_style"], "minimal");
        assert_eq!(old["custom_words"], serde_json::json!(["Sayuri"]));
        assert_eq!(old["selected_language"], "fr");
        // A migration of its own still wins over the flat value: the
        // profile's trailing space, not the flat "Append" text, in its end
        // shortcuts (`end_keys::migrate`).
        assert_eq!(old["end_keys"][0]["append_text"], r"\s");
        assert_eq!(settings.end_keys[0].append_text, "{Enter}");
    }

    #[test]
    fn a_new_built_in_provider_reaches_every_profile() {
        let mut settings = get_default_settings();
        crate::profiles::ensure_profiles(&mut settings);
        let mut other = crate::profiles::profile_for_test(&settings, "other", "Other", |_| {});
        other.values = crate::profiles::testing::values_with(
            &other.values,
            serde_json::json!({
                "post_process_providers": [{
                    "id": "openai",
                    "label": "OpenAI",
                    "base_url": "https://api.openai.com/v1",
                }],
                "post_process_api_keys": { "openai": "sk-other" },
            }),
        );
        settings.profiles.push(other);
        assert!(ensure_post_process_defaults_everywhere(&mut settings));
        let values = serde_json::to_value(&settings.profiles[0].values).expect("serializes");
        let ids: Vec<&str> = values["post_process_providers"]
            .as_array()
            .expect("providers")
            .iter()
            .filter_map(|provider| provider["id"].as_str())
            .collect();
        for provider in default_post_process_providers() {
            assert!(ids.contains(&provider.id.as_str()), "{}", provider.id);
        }
        assert_eq!(values["post_process_api_keys"]["openai"], "sk-other");
        assert_eq!(values["post_process_api_keys"]["anthropic"], "");
        assert!(!ensure_post_process_defaults_everywhere(&mut settings));
    }

    #[test]
    fn secret_map_debug_redacts_values() {
        let map = SecretMap(HashMap::from([("key".into(), "secret".into())]));
        let out = format!("{:?}", map);
        assert!(!out.contains("secret"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn a_profiles_api_key_stays_out_of_the_settings_dump() {
        // DanyWhere: load_or_create_app_settings logs the whole settings at
        // debug level. Besides the defaults' keys (debug_output_redacts_api_keys)
        // every profile holds keys of its own; they must stay out too.
        let mut settings = get_default_settings();
        settings
            .post_process_api_keys
            .insert("anthropic".into(), "sk-ant-defaults-secret".into());
        let mut values = crate::profiles::ProfileValues::from_settings(&settings);
        values
            .post_process_api_keys
            .insert("openai".into(), "sk-profile-secret".into());
        settings.profiles.push(crate::profiles::Profile::new(
            "profile_1795300000001",
            "Work",
            values,
        ));
        let dump = format!("{:?}", settings);
        assert!(!dump.contains("defaults-secret"), "the defaults' key");
        assert!(!dump.contains("profile-secret"), "a profile's key");
        assert!(dump.contains("[REDACTED]"), "the keys are named as hidden");
    }

    /// Review of 2026-11-27, N7: two changes at once (OpenRouter's tier in
    /// the background, the user in the window) both land.
    #[test]
    fn two_changes_of_the_settings_at_once_both_land() {
        let lock = std::sync::Arc::new(std::sync::Mutex::new(()));
        let stored = std::sync::Arc::new(std::sync::Mutex::new(Vec::<&str>::new()));
        let start = std::sync::Arc::new(std::sync::Barrier::new(2));
        let writers: Vec<_> = ["tier", "user"]
            .into_iter()
            .map(|who| {
                let (lock, stored, start) = (lock.clone(), stored.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    locked_update(
                        &lock,
                        || {
                            let read = stored.lock().unwrap().clone();
                            // Reading and writing the store takes a moment.
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            read
                        },
                        |changed| *stored.lock().unwrap() = changed,
                        |changes| {
                            changes.push(who);
                            Ok(())
                        },
                    )
                    .expect("changes")
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let mut landed = stored.lock().unwrap().clone();
        landed.sort_unstable();
        assert_eq!(landed, vec!["tier", "user"]);
    }

    #[test]
    fn a_change_that_fails_writes_nothing() {
        let lock = std::sync::Mutex::new(());
        let written = std::cell::Cell::new(false);
        let result = locked_update(
            &lock,
            || 1,
            |_| written.set(true),
            |_| Err("refused".to_string()),
        );
        assert_eq!(result, Err("refused".to_string()));
        assert!(!written.get());
    }

    /// Step 1a of the layer rework: every write goes through the lock, so a
    /// change that itself changes the settings would wait for its own lock
    /// for ever. It is refused instead, and the outer change still lands.
    #[test]
    fn a_change_inside_a_change_is_refused_instead_of_hanging() {
        let lock = std::sync::Arc::new(std::sync::Mutex::new(()));
        let (done, result) = std::sync::mpsc::channel();
        let held = lock.clone();
        std::thread::spawn(move || {
            let inner = std::cell::RefCell::new(None);
            let outer = locked_update(
                &held,
                || 0,
                |_| {},
                |outer| {
                    let nested = locked_update(
                        &held,
                        || 0,
                        |_| {},
                        |inner| {
                            *inner += 10;
                            Ok(())
                        },
                    );
                    *inner.borrow_mut() = Some(nested.map(|(_, after)| after));
                    *outer += 1;
                    Ok(())
                },
            );
            let _ = done.send((outer.map(|(_, after)| after), inner.into_inner()));
        });
        let (outer, inner) = result
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("a change inside a change hangs on the lock");
        assert!(matches!(inner, Some(Err(_))), "{inner:?}");
        assert_eq!(outer, Ok(1));
    }

    /// A new installation's file gets the factory settings, written once.
    #[test]
    fn loading_an_empty_file_stores_the_factory_settings() {
        let file = MemoryFile::default();
        let settings = load(&file);
        assert_eq!(file.writes(), 1);
        assert_eq!(
            file.stored(),
            Some(serde_json::to_value(&settings).unwrap())
        );
        load(&file);
        assert_eq!(file.writes(), 1, "the factory settings need no migration");
    }

    /// An older store is migrated on its first read and written back; the
    /// next read finds nothing to change and writes nothing.
    #[test]
    fn loading_migrates_an_older_store_once() {
        let file = MemoryFile::holding(serde_json::json!({
            "selected_model": "parakeet-tdt-0.6b-v3",
            "app_language": "en"
        }));
        let first = load(&file);
        assert!(
            first.onboarding_completed,
            "migrated: a chosen model means onboarded"
        );
        assert_eq!(file.writes(), 1);
        let stored = file.stored().unwrap();
        assert_eq!(stored["onboarding_completed"], serde_json::json!(true));

        let second = load(&file);
        assert_eq!(file.writes(), 1, "a converged store is not written again");
        assert_eq!(
            serde_json::to_value(&second).unwrap(),
            serde_json::to_value(&first).unwrap()
        );
    }

    /// `update` writes the change and returns the settings before and after
    /// it; a refused change writes nothing.
    #[test]
    fn updating_writes_the_change_or_nothing() {
        let file = MemoryFile::default();
        load(&file);
        let writes = file.writes();

        let (before, after) = update(&file, |settings| {
            settings.history_limit = 42;
            Ok(())
        })
        .expect("the change lands");
        assert_ne!(before.history_limit, 42);
        assert_eq!(after.history_limit, 42);
        assert_eq!(load(&file).history_limit, 42);
        assert_eq!(file.writes(), writes + 1);

        let refused = update(&file, |settings| {
            settings.history_limit = 7;
            Err("no".to_string())
        });
        assert_eq!(refused.map(|_| ()), Err("no".to_string()));
        assert_eq!(load(&file).history_limit, 42);
        assert_eq!(file.writes(), writes + 1);
    }

    /// Two different locks don't exclude each other: a change of one store
    /// inside a change of another is fine.
    #[test]
    fn a_change_of_another_store_inside_a_change_lands() {
        let first = std::sync::Mutex::new(());
        let second = std::sync::Mutex::new(());
        let result = locked_update(
            &first,
            || 0,
            |_| {},
            |outer| {
                let (_, inner) = locked_update(
                    &second,
                    || 0,
                    |_| {},
                    |inner| {
                        *inner += 10;
                        Ok(())
                    },
                )?;
                *outer += inner;
                Ok(())
            },
        );
        assert_eq!(result.map(|(_, after)| after), Ok(10));
    }
}
