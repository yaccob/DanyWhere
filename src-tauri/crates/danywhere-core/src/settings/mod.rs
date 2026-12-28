use log::{debug, warn};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::fmt;

use crate::append_text::KeyPlatform;

// The app's settings file and its access through the app's handle live in
// the app layer (`settings_store`).

// DanyWhere: the settings, split by responsibility (layer rework, strand
// I2). Every item keeps its path `crate::settings::<item>`.
mod defaults;
mod facts;
mod key_names;
mod log_line;
mod migrations;
pub mod reset;
mod salvage;
pub mod secrets;
mod unread_limits;
mod values;

pub use defaults::*;
#[cfg(any(test, feature = "test-support"))]
pub use facts::testing::on_system;
pub use facts::*;
pub use log_line::log_line;
pub use migrations::*;
pub use unread_limits::{delete_nothing_in, log_file_unread};
pub use values::*;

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
    /// DanyWhere: which windows show after DanyWhere starts, the main one
    /// with History or those that were open last (`start_page`).
    #[serde(default)]
    pub start_page: crate::start_page::StartPage,
    /// DanyWhere: the page of the settings window while it was open last, by
    /// the window's name for it, else History's; kept only while `start_page`
    /// asks for it.
    #[serde(default)]
    pub last_shown_page: Option<String>,
    /// DanyWhere: whether the manual window was open last; kept as
    /// `last_shown_page` is.
    #[serde(default)]
    pub last_shown_manual: bool,
    /// DanyWhere: whether the editor window was open last; kept as
    /// `last_shown_page` is.
    #[serde(default)]
    pub last_shown_editor: bool,
    /// DanyWhere: whether macOS's Dock shows DanyWhere while no window is
    /// open (`window_close`); no other system has the setting.
    #[serde(default)]
    pub show_in_dock: crate::window_close::ShowInDock,
    /// DanyWhere: how large each window of the app's own shows its page
    /// (`window_zoom`).
    #[serde(default)]
    pub window_zoom: crate::window_zoom::WindowZoom,
    #[serde(default = "default_autostart_enabled")]
    pub autostart_enabled: bool,
    /// DanyWhere: how often DanyWhere looks for an update (`updates::checks`).
    /// It replaced the switch `update_checks_enabled`: on is `daily`, off
    /// `never` (`migrations`).
    #[serde(default)]
    pub update_checks: crate::updates::UpdateChecks,
    /// DanyWhere: what is known of the newest version found: whether it was
    /// announced and how the person put it off (`updates::notice`).
    #[serde(default)]
    pub update_notice: crate::updates::UpdateNotice,
    /// DanyWhere: the news of the versions since the one whose news were
    /// seen show once after an update, for whoever didn't open them before
    /// it (`updates::after_update`). It replaced the switch
    /// `show_whats_new_on_update` and holds what it held: off, they don't
    /// show by themselves (`migrations`).
    #[serde(default = "default_news_after_update")]
    pub news_after_update: bool,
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
    /// guessed from the OS's languages on a new installation and picked
    /// during onboarding. Missing in a store from before it existed, which
    /// the migration fills in.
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
    /// DanyWhere: how long History keeps an entry (`history_keep`); for
    /// ever where the file doesn't say, so no update deletes an entry. A new
    /// installation gets 90 days at its first start
    /// (`history_keep::for_new_installation`).
    #[serde(default)]
    pub history_keep_for: crate::history_keep::HistoryKeepFor,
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
    /// DanyWhere: raise the input level of the microphone a dictation
    /// records from to 75 % while it records, and put it back afterwards
    /// (`danywhere_audio::recorder::input_level`); off out of the box, since
    /// every program shares that level.
    #[serde(default)]
    pub raise_microphone_level: bool,
    #[serde(default)]
    pub append_trailing_space: bool,
    #[serde(default = "default_app_language")]
    pub app_language: String,
    #[serde(default = "default_theme")]
    pub theme: Theme,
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
    /// DanyWhere: "Forward typed keys": keys typed while a dictation runs
    /// follow its text in the order typed (`typed_keys`). On out of the box,
    /// and switched on once in an installation from before (schema 5,
    /// `migrations`); it acts only where `typed_keys::availability` says it
    /// can. A store without the key reads as off: only a version from before
    /// 0.9.10 writes one, and that version, started again after this one,
    /// drops the person's choice, which isn't turned over by itself then.
    #[serde(default)]
    pub forward_typed_keys: bool,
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
    /// "Auto" or "CPU", for the speech helper. The particular card a build before 358 b stored
    /// beside it (`transcribe_gpu_device`) is no longer read or written.
    #[serde(default)]
    pub transcribe_accelerator: TranscribeAcceleratorSetting,
    /// DanyWhere: the address of the DanyWhere server that recognizes speech
    /// instead of this computer where it offers the models (`speech_server`):
    /// `ws://host:port` or `wss://host:port`. Empty, as it comes: no server,
    /// and nothing changes.
    #[serde(default)]
    pub server_address: String,
    /// DanyWhere: the app's access key for that server (`speech_server`).
    #[serde(default)]
    pub server_access_key: Secret,
    /// DanyWhere: whether the app uses that server (the switch "Use Server" of
    /// the page Server). On, as it comes; off, the address and the access key
    /// stay stored and this computer transcribes, as without a server.
    #[serde(default = "default_server_enabled")]
    pub server_enabled: bool,
    /// DanyWhere: which kind of server the app uses (`sharplight_server`):
    /// a DanyWhere server at `server_address`, as it comes, or a Sharplight
    /// server at `sharplight_address`. One at a time; the switch
    /// `server_enabled` holds for both.
    #[serde(default)]
    pub server_kind: crate::sharplight_server::ServerKind,
    /// DanyWhere: the base address of the Sharplight server
    /// (`sharplight_server::Endpoint`), DanyWhere's own as it comes.
    #[serde(default = "default_sharplight_address")]
    pub sharplight_address: String,
    /// DanyWhere: where an earlier build kept the app's key for that
    /// server. The key lives in the app's sign-in file now (212 a); the app
    /// moves one it finds here there at its start and empties this field,
    /// which stays only so that such settings still read.
    #[serde(default)]
    pub sharplight_access_key: Secret,
    /// DanyWhere: who post-processes when that server is set
    /// (`post_process_place`): each profile's provider from this computer,
    /// a model of the server's own, or each profile's provider asked by the
    /// server with the profile's key. Off, as it comes: from this computer,
    /// and nothing changes.
    #[serde(default)]
    pub server_post_processing: crate::post_process_place::ServerPostProcessing,
    /// DanyWhere: whether the person set `server_post_processing` by a
    /// click of theirs (`server_post_process_choice::set_by_person`). Until
    /// then the app fills it with a model of a Sharplight server's own
    /// (`server_post_process_choice`, the user's 253 a); a setting stored
    /// before 2026-12-11 reads as never set.
    #[serde(default)]
    pub server_post_processing_chosen: bool,
    /// DanyWhere: the person's choices of `server_post_processing`, each
    /// with the server it was made on
    /// (`server_post_process_choice::follow_server`): back on that server,
    /// its choice counts again. A setting stored before has none, and its
    /// `server_post_processing_chosen` is the choice for the server set
    /// then.
    #[serde(default)]
    pub server_post_processing_choices: Vec<crate::server_post_process_choice::ServerChoice>,
    /// DanyWhere: what follows when the server was to post-process a
    /// dictation and didn't (`post_process_place`, user, 2026-12-08). As it
    /// comes, the dictation's text goes out as dictated, with a notice;
    /// switched on, the profile's provider takes over from this computer,
    /// with a warning.
    #[serde(default)]
    pub server_post_processing_fallback: crate::post_process_place::ServerFallback,
    /// DanyWhere: whether the app is to put the person on the speech model
    /// a Sharplight server writes their languages with the next time its
    /// link is open, even over a model with files here
    /// (`server_model_choice::model_to_choose`; the user's 298 b, point 1).
    /// Set by every sign-in to that server, and in a store from before there
    /// was one, so an app that dictated on this computer although it was
    /// signed in moves over once. One for all layers: cleared once the model
    /// of each is one the server writes or one the person chose since
    /// (`server_model_choice::switch_settled`).
    #[serde(default = "default_server_model_switch_due")]
    pub server_model_switch_due: bool,
    /// DanyWhere: the speech model the person chose themselves (the page
    /// Models, the tray, the page Server) in each layer, by the id the app
    /// knows it under: the defaults under `profiles::DEFAULT_PROFILE_ID`,
    /// each profile under its id. Empty where nobody knows (a store from
    /// before there was one, or nothing chosen by hand yet). While the
    /// model in use is the one noted for the layer it comes from and a
    /// Sharplight server offers it, the app doesn't replace it, even where
    /// the server lacks one of the person's languages with it
    /// (`server_model_choice::model_to_choose`), nor does a switch still due
    /// replace one noted here: a sign-in forgets the models with files here.
    /// A model the app chose by itself never lands here.
    #[serde(default)]
    pub speech_models_chosen_by_person: std::collections::BTreeMap<String, String>,
    /// DanyWhere: the Sharplight server the person signed in to last, by
    /// its host, also after they signed out (`server_model_choice::signed_in`):
    /// signing in there again moves nothing, and signing in elsewhere no
    /// choice for this computer. "?" once they asked for the server anew
    /// (`server_model_choice::asked_anew`). Empty while nobody has signed
    /// in, and in a store from before this was noted
    /// (`server_model_choice::signed_in_before`).
    #[serde(default)]
    pub signed_in_server: String,
    /// DanyWhere: the speech models chosen say the place they are chosen for
    /// (`model_choice`). Not so in a store from before they did, whose
    /// choices get theirs once (`server_model_choice::places_from_before`).
    #[serde(default)]
    pub speech_model_places_known: bool,
    /// DanyWhere: whether the one-time offer to dictate on DanyWhere's
    /// server was shown (`server_offer`; the user's 298 b, point 2). A new
    /// installation has it shown, since its onboarding offers the server's
    /// way; a store from before reads as not shown, so an installation of
    /// 0.9.7 or older sees it once at its first start with it.
    #[serde(default)]
    pub server_offer_seen: bool,
    /// DanyWhere: whether the same offer was shown on a computer that runs
    /// no speech models (`speech_here`: an Intel Mac, x86_64 without AVX2;
    /// the user's 172 a), saying why. Such a computer sees it once more
    /// although it saw the first offer. A new installation has it shown, as
    /// its onboarding goes the server's way; a store from before reads as
    /// not shown.
    #[serde(default)]
    pub server_only_offer_seen: bool,
    /// DanyWhere: the person ticked the offer's box to delete the speech
    /// models downloaded here (298 b, point 4); they go once the person
    /// dictates with the server's model, and this is cleared then, or when
    /// the person chooses a model themselves.
    #[serde(default)]
    pub remove_models_on_server: bool,
    /// DanyWhere: this computer's id in every request to a language model
    /// (`llm_request`): six characters, a to z and 0 to 9, made at random
    /// the first time the settings are read and kept, so that the start of
    /// a request stays the same from one to the next and a server's cache
    /// keeps working. Empty until then; one that isn't such an id goes out
    /// as `llm_request::FALLBACK_ID`. Never in the log.
    #[serde(default)]
    pub post_process_request_id: String,
    /// DanyWhere: how often the overlay said that a hold shortcut alone was
    /// released too soon to dictate (`key_hints::tell_too_short`): the
    /// first three times, then never again.
    #[serde(default)]
    pub too_short_hold_told: u8,
    /// DanyWhere: whether a dictation said that post-processing isn't set
    /// up (`not_set_up_notice`): from then on a dictation that asks for it
    /// only through its end's box goes in as dictated without saying so
    /// again; one with an instruction still says it.
    #[serde(default)]
    pub not_set_up_told: bool,
    /// DanyWhere: the programs, by their file, of which the overlay said
    /// that DanyWhere can't hear the keys while they are in front, since
    /// they run as administrator (Windows; `key_hints::ElevatedFront`):
    /// once for each.
    #[serde(default)]
    pub elevated_programs_told: Vec<String>,
    /// DanyWhere: closing the window said once that DanyWhere keeps running
    /// (`window_close::tell_keeps_running`).
    #[serde(default)]
    pub keeps_running_told: bool,
    #[serde(default)]
    pub extra_recording_buffer_ms: u64,
    #[serde(default = "default_vad_enabled")]
    pub vad_enabled: bool,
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
    /// DanyWhere: with the live overlay, a streaming model of its own shows
    /// a dictation's words beside a model that doesn't stream
    /// (`live_preview`). On, as it comes, so every model shows words while
    /// it records; off, only a model that streams does.
    #[serde(default = "default_live_preview_beside_model")]
    pub live_preview_beside_model: bool,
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
    /// DanyWhere: the workflow of the keys in use, the flat copy of the
    /// layer's (`ProfileValues::workflow`, `workflow::stored`): its file
    /// form, kept as read. Never shown to the window, which knows it only
    /// through `get_workflow_view`.
    #[serde(default)]
    #[specta(skip)]
    pub workflow: Option<serde_json::Value>,
    /// DanyWhere: whether a model of DanyWhere's own is on this computer,
    /// asked through the port the settings' file hands every value it loads
    /// ([`SettingsFile::local_models`], [`load`]). Never stored and never
    /// shown to the window: a fact of this computer, not a setting.
    #[serde(skip)]
    #[specta(skip)]
    pub local_models: crate::post_process_setup::LocalModels,
    /// DanyWhere: what the providers refused and their model lists said
    /// about each model's effort while the program runs, handed every value
    /// [`load`] reads by the settings' file
    /// ([`SettingsFile::effort_memory`]); a clone or a layer of the value
    /// shares it. Never stored and never shown to the window.
    #[serde(skip)]
    #[specta(skip)]
    pub effort_memory: crate::post_process_effort::EffortMemory,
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
    /// Whether DanyWhere was here before this run: something an earlier one
    /// leaves lies beside the file, or the file itself couldn't be read.
    /// Then each limit of History that [`read`](Self::read) doesn't name
    /// deletes nothing ([`load`], `unread_limits`).
    fn earlier_run(&self) -> bool {
        false
    }
    /// The marks the window got for this file's secrets
    /// ([`secrets::WindowMarks`]): with them, [`update`] puts back the key
    /// each mark a change left stands for. `None`: no window reads it.
    fn window_marks(&self) -> Option<&secrets::WindowMarks> {
        None
    }
    /// The workflows kept beside the settings (`workflows.json`,
    /// `workflow::stored::Kept`), as JSON; `None` where none are kept or
    /// the file doesn't read.
    fn kept_workflows(&self) -> Option<serde_json::Value> {
        None
    }
    /// Keeps the workflows beside the settings, written for the user only;
    /// only [`load`] and [`update`] call it, under the lock, after the
    /// settings they belong to were written.
    fn keep_workflows(&self, _value: serde_json::Value) {}
    /// Whether a model of DanyWhere's own is on this computer, as every
    /// value [`load`] reads carries it (`AppSettings::local_models`).
    /// `LocalModels::default()`, no model, where nothing asks this computer.
    fn local_models(&self) -> crate::post_process_setup::LocalModels {
        crate::post_process_setup::LocalModels::default()
    }
    /// What the providers said about effort while the program runs, as
    /// every value [`load`] reads carries it (`AppSettings::effort_memory`).
    /// A new memory, which remembers nothing, where the file keeps none.
    fn effort_memory(&self) -> crate::post_process_effort::EffortMemory {
        crate::post_process_effort::EffortMemory::new()
    }
    /// A mark of what [`read`](Self::read) and
    /// [`kept_workflows`](Self::kept_workflows) give now, which every
    /// write of either changes: the generation of the settings and that of
    /// the workflows kept beside them. `None` where the file keeps none:
    /// then every [`load`] brings the workflows in line with the lists.
    fn generation(&self) -> Option<Generation> {
        None
    }
    /// The [`generation`](Self::generation) the last [`load`] found the
    /// settings settled at: completed, migrated and every workflow in line
    /// with its lists, so that a [`load`] at the same generation reads
    /// neither the kept workflows nor settles them again.
    fn settled_at(&self) -> Option<Generation> {
        None
    }
    /// Notes `generation` as settled; only [`load`] calls it.
    fn note_settled(&self, _generation: Generation) {}
    /// A change [`update`] stored, told once it let go of its lock, so
    /// whoever hears it may read and change the settings. The one place
    /// that tells of a change: the app has every window read the settings
    /// again, and looks at the tray's and the footer's line, so whoever
    /// changes a setting tells nobody. It returns at once, since a
    /// dictation changes settings too. Not told for a write-back of the
    /// migrations nor for a change that failed.
    fn changed(&self) {}
}

/// A [`SettingsFile`]'s generation: that of its settings and that of the
/// workflows it keeps beside them.
pub type Generation = (u64, u64);

/// Writes `settings` to `file`; only [`update`] calls it, under the lock. DanyWhere: a change of the flat values goes
/// where its value comes from: the defaults or the profile in use
/// (`profile_layers`).
///
/// DanyWhere: then every layer's workflow is brought in line with its
/// lists, which the change may have changed (`workflow::stored::settle`),
/// and kept beside the settings; one a person changed stays and takes what
/// the lists say otherwise than in `before`, the settings before the change
/// (`workflow::stored::keep_changed`; a change it can't take was refused
/// before, `workflow::stored::refusal`).
///
/// The workflows kept for the profiles the change deleted go with them; a
/// layer the settings lost otherwise (a file set aside) stays.
///
/// What was kept for a deleted profile that comes back is in `back`.
///
/// The state each layer had in `before`, or a profile that comes back when
/// it was deleted, is kept beside the settings too where the change gave it
/// another workflow (`workflow::stored::note_changes`): whatever changes the
/// settings comes through here, so nothing takes a workflow a person built
/// away without it.
fn store(
    file: &dyn SettingsFile,
    made: crate::workflow::stored::MadeBy,
    before: Option<&AppSettings>,
    back: Option<ProfileBack>,
    mut settings: AppSettings,
) {
    let _ = crate::profile_layers::route_flat(&mut settings);
    // Before the workflows are brought in line: what is another by the
    // change itself.
    let changed = before.map(|before| crate::workflow::stored::changed_in(before, &settings));
    let kept = kept_workflows(file);
    let mut left = kept.clone();
    if let Some(before) = before {
        crate::workflow::stored::keep_changed(before, &mut settings, system_platform());
        if let Some(left) = left.as_mut() {
            let has = |settings: &AppSettings, id: &String| {
                settings.profiles.iter().any(|profile| profile.id == *id)
            };
            left.layers
                .retain(|id, _| !has(before, id) || has(&settings, id));
        }
    }
    let before = before.map(|before| {
        let mut before = std::borrow::Cow::Borrowed(before);
        let gone = |back: &ProfileBack| {
            let mut there = before.profiles.iter();
            there.all(|profile| profile.id != back.profile.id)
        };
        if let Some(back) = back.filter(gone) {
            if let Some(layer) = back.kept {
                let layers = &mut left.get_or_insert_default().layers;
                layers.insert(back.profile.id.clone(), layer);
            }
            before.to_mut().profiles.push(back.profile);
        }
        before
    });
    let mut settled = crate::workflow::stored::settle_after_change(
        &mut settings,
        system_platform(),
        left.as_ref(),
    );
    if let (Some(before), Some(changed)) = (before, changed) {
        crate::workflow::stored::note_changes(
            made,
            &before,
            &settings,
            &changed,
            &mut settled.kept,
            system_platform(),
            chrono::Utc::now().timestamp_millis(),
        );
    }
    file.write(stored_value(&settings));
    keep_workflows(file, kept.as_ref(), &settled.kept);
}

/// A deleted profile that comes back.
pub struct ProfileBack {
    /// As it was when it was deleted.
    pub profile: crate::profiles::Profile,
    /// What was kept of its workflow beside the settings.
    pub kept: Option<crate::workflow::stored::KeptLayer>,
}

/// The workflows `file` keeps beside the settings.
pub fn kept_workflows(file: &dyn SettingsFile) -> Option<crate::workflow::stored::Kept> {
    file.kept_workflows()
        .and_then(|value| crate::workflow::stored::Kept::read(&value))
}

/// Keeps `now` beside the settings where it isn't what `before` was.
fn keep_workflows(
    file: &dyn SettingsFile,
    before: Option<&crate::workflow::stored::Kept>,
    now: &crate::workflow::stored::Kept,
) {
    if before != Some(now) {
        file.keep_workflows(now.to_json());
    }
}

/// `settings` as the file keeps them. DanyWhere: with the switches of
/// updates of before beside the settings that replaced them
/// (`update_checks_enabled`: off for `never`, else on;
/// `show_whats_new_on_update`: `news_after_update`), so that a version
/// before them, started in between, reads what the person chose; it writes
/// the file anew without the settings it doesn't know, and the next start
/// of this version reads the switches again (`migrations`). Nothing reads
/// them while the new settings are there.
fn stored_value(settings: &AppSettings) -> serde_json::Value {
    let mut value = serde_json::to_value(settings).unwrap();
    if let Some(map) = value.as_object_mut() {
        map.insert(
            "update_checks_enabled".into(),
            settings.update_checks.looks().into(),
        );
        map.insert(
            "show_whats_new_on_update".into(),
            settings.news_after_update.into(),
        );
    }
    value
}

/// DanyWhere: the lock of [`update`].
static SETTINGS_CHANGE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// DanyWhere (review of 2026-11-27, N7): reads the settings from `file`,
/// changes them with `change` and writes them, one such change at a time, so
/// that the writers in the background (OpenRouter's tier, a sign-in's
/// thread, an expired ChatGPT session) and the setup's commands don't
/// overwrite each other's change. Returns the settings before and after (for
/// `profile_effects::apply`); nothing is written when `change` fails, and
/// a stored change is told to `file` once the lock is let go
/// ([`SettingsFile::changed`]). Keep
/// `change` to changing the settings: a change of the settings from inside it
/// is refused ([`locked_update`]).
pub fn update(
    file: &dyn SettingsFile,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    update_made(file, crate::workflow::stored::MadeBy::Changed, change)
}

/// [`update`] by a change of a workflow that makes its lists anew, takes a
/// change back or brings an earlier state back (`made`), which decides what is kept of the state it
/// leaves (`workflow::stored::note_changes`).
pub fn update_made(
    file: &dyn SettingsFile,
    made: crate::workflow::stored::MadeBy,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    update_through(file, made, None, change)
}

/// [`update`] by a change that brings a deleted profile back: what was kept
/// of its workflow beside the settings is kept again, and so is the workflow
/// it was deleted with where it comes back with another.
pub fn update_with_back(
    file: &dyn SettingsFile,
    back: ProfileBack,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    let made = crate::workflow::stored::MadeBy::Changed;
    update_through(file, made, Some(back), change)
}

fn update_through(
    file: &dyn SettingsFile,
    made: crate::workflow::stored::MadeBy,
    back: Option<ProfileBack>,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<(AppSettings, AppSettings), String> {
    let before = std::cell::OnceCell::new();
    let changed = locked_update(
        &SETTINGS_CHANGE,
        || load(file),
        |settings| store(file, made, before.get(), back, settings),
        |settings| {
            let before = before.get_or_init(|| settings.clone());
            match file.window_marks() {
                Some(marks) => secrets::change_keeping_secrets(settings, marks, change)?,
                None => change(settings)?,
            }
            // A choice of the server's post-processing belongs to the server
            // it was made on.
            crate::server_post_process_choice::follow_server(before, settings);
            // What can't be said in a workflow the person drew isn't made:
            // the lists never make such a one anew.
            match crate::workflow::stored::refusal(before, settings, system_platform()) {
                Some(code) => Err(code),
                None => Ok(()),
            }
        },
    )?;
    // The lock is let go: whoever hears it may read and change them.
    file.changed();
    Ok(changed)
}

/// Runs `f` under the lock of [`update`], or at once when this thread holds
/// it already (a read inside a change, which `update` itself does).
fn with_change_lock<T>(f: impl FnOnce() -> T) -> T {
    let Some(_mine) = HeldLock::take(&SETTINGS_CHANGE) else {
        return f();
    };
    let _held = SETTINGS_CHANGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f()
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
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{Generation, SettingsFile};
    use std::sync::Mutex;

    /// Settings kept in memory: a [`SettingsFile`] for tests of what reads
    /// and changes the settings. Counts its writes.
    #[derive(Default)]
    pub struct MemoryFile {
        stored: Mutex<Option<serde_json::Value>>,
        writes: Mutex<usize>,
        told: Mutex<usize>,
        at_next_read: Mutex<Option<OtherChange>>,
        /// The workflows kept beside the settings (`workflows.json`).
        kept_workflows: Mutex<Option<serde_json::Value>>,
        /// How often the kept workflows were read.
        kept_reads: Mutex<usize>,
        /// The generation of the settings and of the kept workflows.
        generation: Mutex<Generation>,
        /// The generation a load found settled.
        settled_at: Mutex<Option<Generation>>,
        /// What every value read carries of the providers' word on effort,
        /// one for the file as the app keeps one for its run.
        effort_memory: crate::post_process_effort::EffortMemory,
    }

    /// A change another thread stores, as JSON.
    type OtherChange = Box<dyn FnOnce(&mut serde_json::Value) + Send>;

    impl MemoryFile {
        /// A file that holds `stored`, as an older version wrote it.
        pub fn holding(stored: serde_json::Value) -> Self {
            Self {
                stored: Mutex::new(Some(stored)),
                ..Self::default()
            }
        }

        pub fn stored(&self) -> Option<serde_json::Value> {
            self.stored.lock().unwrap().clone()
        }

        pub fn writes(&self) -> usize {
            *self.writes.lock().unwrap()
        }

        /// How often a stored change was told ([`SettingsFile::changed`]).
        pub fn told(&self) -> usize {
            *self.told.lock().unwrap()
        }

        /// The workflows kept beside the settings, as written last.
        pub fn kept(&self) -> Option<serde_json::Value> {
            self.kept_workflows.lock().unwrap().clone()
        }

        /// Puts `kept` beside the settings, as an earlier run left it.
        pub fn with_kept(self, kept: serde_json::Value) -> Self {
            *self.kept_workflows.lock().unwrap() = Some(kept);
            self
        }

        /// How often the kept workflows were read.
        pub fn kept_reads(&self) -> usize {
            *self.kept_reads.lock().unwrap()
        }

        /// `change`, stored by another thread at the moment of the next
        /// read: where that read is under the lock of [`super::update`],
        /// the other change waited for the lock and landed before; else it
        /// lands right after the read, as a change between a read and a
        /// change of the settings would.
        pub fn change_at_next_read(
            &self,
            change: impl FnOnce(&mut serde_json::Value) + Send + 'static,
        ) {
            *self.at_next_read.lock().unwrap() = Some(Box::new(change));
        }
    }

    /// Whether this thread holds the lock of [`super::update`].
    fn change_lock_held() -> bool {
        let address = &super::SETTINGS_CHANGE as *const std::sync::Mutex<()> as usize;
        super::HELD_LOCKS.with(|held| held.borrow().contains(&address))
    }

    impl SettingsFile for MemoryFile {
        fn effort_memory(&self) -> crate::post_process_effort::EffortMemory {
            self.effort_memory.clone()
        }

        fn read(&self) -> Option<serde_json::Value> {
            let Some(other) = self.at_next_read.lock().unwrap().take() else {
                return self.stored();
            };
            let mut stored = self.stored.lock().unwrap();
            let read = stored.clone();
            if let Some(value) = stored.as_mut() {
                other(value);
                self.generation.lock().unwrap().0 += 1;
            }
            if change_lock_held() {
                stored.clone()
            } else {
                read
            }
        }

        fn write(&self, value: serde_json::Value) {
            *self.stored.lock().unwrap() = Some(value);
            *self.writes.lock().unwrap() += 1;
            self.generation.lock().unwrap().0 += 1;
        }

        fn kept_workflows(&self) -> Option<serde_json::Value> {
            *self.kept_reads.lock().unwrap() += 1;
            self.kept()
        }

        fn keep_workflows(&self, value: serde_json::Value) {
            *self.kept_workflows.lock().unwrap() = Some(value);
            self.generation.lock().unwrap().1 += 1;
        }

        fn generation(&self) -> Option<Generation> {
            Some(*self.generation.lock().unwrap())
        }

        fn settled_at(&self) -> Option<Generation> {
            *self.settled_at.lock().unwrap()
        }

        fn note_settled(&self, generation: Generation) {
            *self.settled_at.lock().unwrap() = Some(generation);
        }

        fn changed(&self) {
            *self.told.lock().unwrap() += 1;
        }
    }
}

#[cfg(test)]
mod tests;
