//! The settings' value types: the choices a setting can take, the
//! shortcut bindings, prompts and providers, and the map that keeps API
//! keys out of logs.

use super::*;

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
    /// "On Request" (out of the box): when an instruction key was pressed
    /// during the recording, or it ends with an end or hold shortcut that
    /// has the box "Post-process" (since 2026-12-06; until then "With
    /// Instruction Shortcut", hence the name, which the store keeps).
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

    /// Whether a dictation post-processes: when it asks (`asked`: an
    /// instruction key was pressed, or it ends with a shortcut that has the
    /// box "Post-process", `dictation_snapshot::wants_post_processing`)
    /// unless `Never`, and always with `Always`.
    pub fn post_processes(self, asked: bool) -> bool {
        match self {
            Self::Never => false,
            Self::WithInstructionKey => asked,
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

/// "Hardware Acceleration" on the Debug page: the speech models compute
/// where the engine chooses, or on the CPU. Since the user's 358 b a
/// particular graphics card can no longer be chosen; a store that held
/// one (`"gpu"` with a card) reads as `Auto`.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum TranscribeAcceleratorSetting {
    #[default]
    #[serde(alias = "gpu")]
    Auto,
    Cpu,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum VadBackend {
    /// Through transcribe.cpp; the way back until it leaves the package.
    Silero,
    /// In pure Rust; the factory's since stage 3a of replacing transcribe.cpp.
    #[default]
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

/// DanyWhere: one secret among the settings, such as the access key of a
/// DanyWhere server. Stored and sent to the frontend as the string it is;
/// whatever prints the settings shows only whether it is set.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    /// The secret itself, for whoever sends it where it belongs.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            "".fmt(f)
        } else {
            "[REDACTED]".fmt(f)
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct SecretMap(pub(super) HashMap<String, String>);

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
