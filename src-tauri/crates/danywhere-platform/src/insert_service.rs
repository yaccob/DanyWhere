//! "Insert Last Dictation": a macOS service that inserts the last dictation
//! without the Accessibility permission and without the general clipboard.
//!
//! The app the user types in calls the service through its shortcut, asks
//! DanyWhere for text, and inserts the reply itself. The text travels on a
//! pasteboard that macOS creates for this one request, so neither input
//! simulation nor the user's clipboard is involved. The service is declared
//! in `Info.plist` (`NSServices`); its shortcut lives in the system's services
//! settings (domain `pbs`, key `NSServicesStatus`), where System Settings →
//! Keyboard → Keyboard Shortcuts → Services writes it too.
//!
//! Called during a dictation, the service ends the recording and answers
//! once the text is ready, so one shortcut both ends and inserts a
//! dictation (user, 2026-11-12). The calling app waits meanwhile.
//!
//! Its shortcut is the one of "Paste Last Transcript" (user, 2026-11-14):
//! without Accessibility DanyWhere leaves that combination to the app in
//! front, so ⌃⇧V inserts with Accessibility and without.

use crate::platform_host::{Host, PlatformHost};
use danywhere_core::app_profiles::FrontmostApp;

/// The Objective-C message named by `NSMessage` in `Info.plist`; the
/// provider's method is `insertLastDictation:userData:error:`.
#[cfg(any(target_os = "macos", test))]
pub const SERVICE_MESSAGE: &str = "insertLastDictation";

/// ⌃⌥⌘V, in the notation of `NSServicesStatus` (`@` ⌘, `~` ⌥, `^` ⌃, `$` ⇧):
/// the service's shortcut up to 0.1.6, still given once where "Paste Last
/// Transcript" can't be the service's shortcut ([`insert_service_shortcut_plan`]).
#[cfg(any(target_os = "macos", test))]
pub const DEFAULT_KEY_EQUIVALENT: &str = "@~^v";

/// The services DanyWhere declares in `Info.plist`, all answered the same
/// way: during a dictation they end it and insert its text once it's ready,
/// otherwise they insert the last dictation.
///
/// The two "end dictation" services carry the dictation shortcuts (plain,
/// with post-processing) as their own (user, 2026-11-12; a third one for
/// the context shortcut from 2026-11-13 went with that shortcut on
/// 2026-11-15, context follows `send_context`): while a recording runs without
/// Accessibility, DanyWhere releases those shortcuts, so their second press
/// reaches the app being typed in and calls the service there (see
/// `dictation_key_inserts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceKind {
    /// "Insert Last Dictation", with the shortcut of "Paste Last Transcript"
    /// (⌃⇧V) since 2026-11-14, ⌃⌥⌘V before. Called only on macOS.
    #[cfg(any(target_os = "macos", test))]
    InsertLastDictation,
    /// The dictation shortcut's service.
    EndDictation,
    /// The post-process shortcut's service: ends a recording with
    /// post-processing, and with context while the profile's "Send Context"
    /// is on.
    EndDictationWithPostProcess,
}

impl ServiceKind {
    #[cfg(test)]
    pub const ALL: [ServiceKind; 3] = [
        ServiceKind::InsertLastDictation,
        ServiceKind::EndDictation,
        ServiceKind::EndDictationWithPostProcess,
    ];

    /// The Objective-C message `NSMessage` names in `Info.plist`.
    #[cfg(any(target_os = "macos", test))]
    pub fn message(self) -> &'static str {
        match self {
            ServiceKind::InsertLastDictation => SERVICE_MESSAGE,
            ServiceKind::EndDictation => "endDictationAndInsert",
            ServiceKind::EndDictationWithPostProcess => "endDictationWithPostProcessAndInsert",
        }
    }

    #[cfg(test)]
    pub fn from_message(message: &str) -> Option<ServiceKind> {
        ServiceKind::ALL
            .into_iter()
            .find(|kind| kind.message() == message)
    }

    /// Whether this is an "end dictation" service and, if so, whether it
    /// post-processes: it stands for the first hold shortcut with a
    /// combination of its own (else the first start shortcut,
    /// `start_keys::service_binding`), and ends as after an instruction
    /// shortcut without an instruction (variant b, 2026-11-26). Only so far
    /// that the mode without Accessibility (parked) still ends as before.
    pub fn post_processes(self) -> Option<bool> {
        match self {
            #[cfg(any(target_os = "macos", test))]
            ServiceKind::InsertLastDictation => None,
            ServiceKind::EndDictation => Some(false),
            ServiceKind::EndDictationWithPostProcess => Some(true),
        }
    }
}

/// The two "end dictation" services with the binding each stands for in
/// the profile that applies in `settings` with `front` in front
/// (`start_keys::service_binding`), if any.
pub fn service_bindings(
    settings: &danywhere_core::settings::AppSettings,
    front: &dyn FrontmostApp,
) -> Vec<(
    ServiceKind,
    Option<danywhere_core::settings::ShortcutBinding>,
)> {
    let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(settings, front);
    let (_, values) = danywhere_core::app_profiles::profile_now(settings, frontmost.as_deref());
    [
        ServiceKind::EndDictation,
        ServiceKind::EndDictationWithPostProcess,
    ]
    .into_iter()
    .map(|kind| {
        let post_process = kind == ServiceKind::EndDictationWithPostProcess;
        (
            kind,
            danywhere_core::start_keys::service_binding(&values, post_process),
        )
    })
    .collect()
}

/// What the service hands back to the app that called it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceReply {
    /// Insert this text.
    Insert(String),
    /// A dictation is still recording or transcribing; insert nothing rather
    /// than the one before it.
    NotReady,
    /// There is no dictation to insert.
    Nothing,
}

/// Decides the service's reply. `latest` is the most recent dictation's text
/// (as "Paste Last Transcript" would deliver it), `appended` the text of the
/// "Append" field (`append_text`), whose key presses the service can't send.
pub fn service_reply(
    dictation_in_progress: bool,
    latest: Option<&str>,
    appended: &str,
) -> ServiceReply {
    if dictation_in_progress {
        return ServiceReply::NotReady;
    }
    match latest {
        Some(text) if !text.trim().is_empty() => ServiceReply::Insert(format!("{text}{appended}")),
        _ => ServiceReply::Nothing,
    }
}

/// How a call of the service is answered, by the dictation's phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPlan {
    /// Answer right away with the last dictation (or nothing).
    AnswerNow,
    /// End the recording, then answer once its text is ready.
    StopAndWait,
    /// The dictation is being transcribed: answer once its text is ready.
    Wait,
}

/// Decides how to answer a call. `waits_for_service` is whether finished
/// dictations wait for this service (no Accessibility); otherwise a call
/// during a dictation keeps inserting nothing, as before.
pub fn plan_call(
    waits_for_service: bool,
    phase: danywhere_core::tray_state::TrayIconState,
) -> CallPlan {
    use danywhere_core::tray_state::TrayIconState;
    match (waits_for_service, phase) {
        (true, TrayIconState::Recording) => CallPlan::StopAndWait,
        (true, TrayIconState::Transcribing) => CallPlan::Wait,
        _ => CallPlan::AnswerNow,
    }
}

/// How an "end dictation" service answers. Unlike "Insert Last Dictation" it
/// never inserts an earlier dictation (user, 2026-11-12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndCallPlan {
    /// End the recording, then answer once its text is ready.
    StopAndWait,
    /// The dictation is being transcribed: answer once its text is ready.
    Wait,
    /// Nothing records: answer with nothing at once, then start a locked
    /// recording for the service's shortcut.
    StartRecording,
    /// Answer with nothing.
    Nothing,
}

/// Decides how an "end dictation" service answers a call.
pub fn plan_end_call(
    waits_for_service: bool,
    phase: danywhere_core::tray_state::TrayIconState,
    when_idle: danywhere_core::settings::DictationServiceWhenIdle,
) -> EndCallPlan {
    use danywhere_core::settings::DictationServiceWhenIdle;
    use danywhere_core::tray_state::TrayIconState;
    match (waits_for_service, phase, when_idle) {
        (true, TrayIconState::Recording, _) => EndCallPlan::StopAndWait,
        (true, TrayIconState::Transcribing, _) => EndCallPlan::Wait,
        (true, TrayIconState::Idle, DictationServiceWhenIdle::StartRecording) => {
            EndCallPlan::StartRecording
        }
        (true, TrayIconState::Idle, DictationServiceWhenIdle::DoNothing) | (false, _, _) => {
            EndCallPlan::Nothing
        }
    }
}

/// How long a call waits for the dictation it ended. The calling app waits
/// as long as `NSTimeout` in `Info.plist`, which must be longer.
pub const WAIT_FOR_DICTATION: std::time::Duration = std::time::Duration::from_secs(20);

#[derive(Debug)]
enum WaitState {
    Idle,
    Waiting,
    Delivered(String),
}

/// Hands a finished dictation's text to the service call waiting for it.
/// The dictation's pipeline delivers; the call takes the text or gives up.
/// The app keeps one: one call may wait for a dictation at a time.
#[derive(Debug)]
pub struct WaitSlot {
    state: std::sync::Mutex<WaitState>,
}

impl WaitSlot {
    pub const fn new() -> Self {
        Self {
            state: std::sync::Mutex::new(WaitState::Idle),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, WaitState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A call starts waiting. `false` when another call already waits.
    pub fn begin(&self) -> bool {
        let mut state = self.lock();
        match *state {
            WaitState::Idle => {
                *state = WaitState::Waiting;
                true
            }
            WaitState::Waiting | WaitState::Delivered(_) => false,
        }
    }

    /// The pipeline hands over a dictation's text. `true` when a call waits
    /// for it and will insert it, `false` when no call waits.
    pub fn deliver(&self, text: &str) -> bool {
        let mut state = self.lock();
        match *state {
            WaitState::Waiting => {
                *state = WaitState::Delivered(text.to_string());
                true
            }
            WaitState::Idle | WaitState::Delivered(_) => false,
        }
    }

    /// The delivered text, if it has arrived; the call keeps waiting if not.
    pub fn take(&self) -> Option<String> {
        let mut state = self.lock();
        match std::mem::replace(&mut *state, WaitState::Idle) {
            WaitState::Delivered(text) => Some(text),
            other => {
                *state = other;
                None
            }
        }
    }

    /// Whether a call waits for a text that hasn't arrived yet.
    pub fn is_waiting(&self) -> bool {
        matches!(*self.lock(), WaitState::Waiting)
    }

    /// The call stops waiting. Returns a text delivered at the last moment,
    /// so it is inserted rather than lost.
    pub fn give_up(&self) -> Option<String> {
        match std::mem::replace(&mut *self.lock(), WaitState::Idle) {
            WaitState::Delivered(text) => Some(text),
            WaitState::Idle | WaitState::Waiting => None,
        }
    }
}

impl Default for WaitSlot {
    fn default() -> Self {
        Self::new()
    }
}

/// What a waiting call does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitStep {
    KeepWaiting,
    /// The dictation's text arrived: insert it.
    Insert(String),
    /// The dictation ended without text (empty, cancelled or failed).
    EndedWithoutText,
    /// Waited too long: insert nothing; the dictation's text waits as usual.
    GaveUp,
}

/// One round of a waiting call: `dictation_in_progress` is whether the
/// dictation still records or transcribes, `deadline_passed` whether
/// [`WAIT_FOR_DICTATION`] is over.
pub fn next_wait_step(
    slot: &WaitSlot,
    dictation_in_progress: bool,
    deadline_passed: bool,
) -> WaitStep {
    if let Some(text) = slot.take() {
        return WaitStep::Insert(text);
    }
    if dictation_in_progress && !deadline_passed {
        return WaitStep::KeepWaiting;
    }
    match slot.give_up() {
        Some(text) => WaitStep::Insert(text),
        None if !dictation_in_progress => WaitStep::EndedWithoutText,
        None => WaitStep::GaveUp,
    }
}

/// Hands a finished dictation's text to a service call waiting for it in
/// `slot`, the app's one. `true` when the call takes it: the dictation is
/// then inserted, and the waiting sound and the "Ready" notice are not
/// needed (the done sound still plays, see `delivery::sound_after_dictation`).
pub fn deliver_to_waiting_call(slot: &WaitSlot, text: &str) -> bool {
    slot.deliver(text)
}

/// Whether a service call waits in `slot` for the dictation being
/// finished: its text goes into the application that called (`profile_redo`).
pub fn call_waiting(slot: &WaitSlot) -> bool {
    slot.is_waiting()
}

/// A service call starts waiting in `slot` for the dictation it ended or
/// found running. `false` when another call already waits.
pub fn begin_waiting_call(slot: &WaitSlot) -> bool {
    slot.begin()
}

/// One round of the call waiting in `slot` for its dictation
/// ([`next_wait_step`]).
pub fn next_waiting_call_step(
    slot: &WaitSlot,
    dictation_in_progress: bool,
    deadline_passed: bool,
) -> WaitStep {
    next_wait_step(slot, dictation_in_progress, deadline_passed)
}

/// When the "end dictation" services last got a shortcut, as DanyWhere keeps
/// it (`dictation_service_shortcuts_written_at`) after syncing them:
/// `wrote_shortcut` is whether this sync wrote one, `has_shortcuts` whether
/// any of them has one now. Settings from before this was kept get, once,
/// the time the services settings last changed (`services_file_modified`,
/// at most later than the real write, which errs on the safe side), or `now`.
#[cfg(any(target_os = "macos", test))]
pub fn shortcuts_written_at(
    stored: Option<u64>,
    wrote_shortcut: bool,
    has_shortcuts: bool,
    now: u64,
    services_file_modified: Option<u64>,
) -> Option<u64> {
    if wrote_shortcut {
        Some(now)
    } else if stored.is_some() || !has_shortcuts {
        stored
    } else {
        Some(services_file_modified.unwrap_or(now))
    }
}

/// The key under which `NSServicesStatus` keeps a service's settings.
pub fn status_key(bundle_id: &str, menu_title: &str, message: &str) -> String {
    format!("{bundle_id} - {menu_title} - {message}")
}

/// The menu title "Insert Last Dictation" ends with in every build.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const INSERT_TITLE_SUFFIX: &str = "Insert Last Dictation";

/// The menu title the retired context service (`send_context`) had after
/// the build's prefix.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const RETIRED_SERVICE_TITLE: &str = "End Dictation with Context and Insert";

/// The message of the macOS service that ended a dictation with context up
/// to 0.1.6 (its services entry: [`retired_service_status_key`]). Moved here
/// from `send_context` in strand W4b: only the services know it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const RETIRED_SERVICE_MESSAGE: &str = "endDictationWithContextAndInsert";

/// The `NSServicesStatus` key of the retired context service, from the
/// menu title of "Insert Last Dictation" (`insert_title`), which carries the
/// same prefix in every build ("DanyWhere: ", "DanyWhere Dev: "). Only macOS
/// has services.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn retired_service_status_key(bundle_id: &str, insert_title: &str) -> Option<String> {
    let prefix = insert_title.strip_suffix(INSERT_TITLE_SUFFIX)?;
    Some(status_key(
        bundle_id,
        &format!("{prefix}{RETIRED_SERVICE_TITLE}"),
        RETIRED_SERVICE_MESSAGE,
    ))
}

/// Shows a key equivalent from `NSServicesStatus` as DanyWhere writes key
/// combinations (`formatKeyCombination`): ⌥ first, then ⌃⇧⌘ as macOS menus
/// do (user, 2026-11-24), e.g. `@~^v` → `⌥⌃⌘V`. `None` when there is no
/// shortcut.
pub fn display_key_equivalent(key_equivalent: &str) -> Option<String> {
    const MODIFIERS: [(char, char); 4] = [('~', '⌥'), ('^', '⌃'), ('$', '⇧'), ('@', '⌘')];
    let is_modifier = |c: char| MODIFIERS.iter().any(|(code, _)| *code == c);
    let key: String = key_equivalent
        .chars()
        .filter(|c| !is_modifier(*c))
        .collect();
    if key.is_empty() {
        return None;
    }
    let mut shown: String = MODIFIERS
        .iter()
        .filter(|(code, _)| key_equivalent.contains(*code))
        .map(|(_, symbol)| *symbol)
        .collect();
    shown.push_str(&key.to_uppercase());
    Some(shown)
}

/// Whether DanyWhere should give the service its default shortcut now: only
/// once, and never over an entry the user (or System Settings) made.
#[cfg(any(target_os = "macos", test))]
pub fn should_set_default_shortcut(already_set_once: bool, entry_exists: bool) -> bool {
    !already_set_once && !entry_exists
}

/// Why a recorded combination can't be the service's shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// Only modifiers were pressed.
    NoKey,
    /// The key isn't a single letter, digit or punctuation character (e.g.
    /// Space or F5), or there is more than one.
    UnsupportedKey(String),
    /// Without ⌘ or ⌃ the combination would type a character instead.
    NeedsCommandOrControl,
    /// A character key with at most ⇧ would type the character in the app
    /// instead of reaching the service.
    TypesCharacter,
}

/// Turns a recorded combination such as `ctrl+option+command+v` into the
/// notation of `NSServicesStatus`, `@~^v`.
pub fn key_equivalent_from_binding(binding: &str) -> Result<String, ShortcutProblem> {
    let (modifiers, keys) = split_binding(binding);
    let key = match keys.as_slice() {
        [] => return Err(ShortcutProblem::NoKey),
        [key] if key.chars().count() == 1 => key.clone(),
        _ => return Err(ShortcutProblem::UnsupportedKey(keys.join("+"))),
    };
    if !modifiers.contains(&'@') && !modifiers.contains(&'^') {
        return Err(ShortcutProblem::NeedsCommandOrControl);
    }
    let mut key_equivalent: String = KEY_EQUIVALENT_ORDER
        .iter()
        .filter(|code| modifiers.contains(code))
        .collect();
    key_equivalent.push_str(&key);
    Ok(key_equivalent)
}

/// The modifier codes in the order macOS writes them (`@~^v` for ⌃⌥⌘V).
const KEY_EQUIVALENT_ORDER: [char; 4] = ['@', '~', '^', '$'];

/// Turns a dictation shortcut (e.g. `ctrl+space`) into the key equivalent
/// of its "end dictation" service. Unlike [`key_equivalent_from_binding`],
/// which guards the shortcut the user picks for "Insert Last Dictation", it
/// takes what a dictation shortcut can be: Space, and function keys (written
/// as AppKit's function-key characters, F1 = U+F704) with any modifiers. A
/// character key needs ⌘ or ⌃: with at most ⇧ it types the character, and
/// with ⌥ it types one too (⌥Space a no-break space), so the press never
/// reaches the service (⌥Space and ⌥⇧Space on the company Mac, 2026-11-13).
pub fn dictation_key_equivalent(binding: &str) -> Result<String, ShortcutProblem> {
    let (modifiers, keys) = split_binding(binding);
    let key = match keys.as_slice() {
        [] => return Err(ShortcutProblem::NoKey),
        [key] => key.clone(),
        _ => return Err(ShortcutProblem::UnsupportedKey(keys.join("+"))),
    };
    let (character, types) = if key == "space" {
        (" ".to_string(), true)
    } else if key.chars().count() == 1 {
        (key.clone(), true)
    } else if let Some(function_key) = function_key_character(&key) {
        (function_key.to_string(), false)
    } else {
        return Err(ShortcutProblem::UnsupportedKey(key));
    };
    if types && modifiers.iter().all(|code| *code == '$') {
        return Err(ShortcutProblem::TypesCharacter);
    }
    if types && modifiers.iter().all(|code| *code == '$' || *code == '~') {
        return Err(ShortcutProblem::NeedsCommandOrControl);
    }
    let mut key_equivalent: String = KEY_EQUIVALENT_ORDER
        .iter()
        .filter(|code| modifiers.contains(code))
        .collect();
    key_equivalent.push_str(&character);
    Ok(key_equivalent)
}

/// AppKit's character for a function key (`NSF1FunctionKey` = U+F704 …
/// `NSF35FunctionKey`), e.g. `f5` → U+F708.
fn function_key_character(key: &str) -> Option<char> {
    let number: u32 = key.strip_prefix('f')?.parse().ok()?;
    if !(1..=35).contains(&number) {
        return None;
    }
    char::from_u32(0xF704 + number - 1)
}

/// The key equivalents the two "end dictation" services should have: the
/// combinations of the keys they stand for (`services`, from
/// [`service_bindings`]) when `enabled` (the setting "Dictation shortcut
/// also inserts"), else none. A shortcut that can't be a key equivalent, or
/// isn't there, leaves its service without one.
#[cfg(any(target_os = "macos", test))]
pub fn dictation_service_shortcuts(
    services: &[(
        ServiceKind,
        Option<danywhere_core::settings::ShortcutBinding>,
    )],
    enabled: bool,
) -> Vec<(ServiceKind, Option<String>)> {
    services
        .iter()
        .map(|(kind, binding)| {
            let key_equivalent = binding
                .as_ref()
                .filter(|_| enabled)
                .and_then(|binding| dictation_key_equivalent(&binding.current_binding).ok());
            (*kind, key_equivalent)
        })
        .collect()
}

/// The id of "Paste Last Transcript".
pub const PASTE_LAST_BINDING: &str = "paste_last_transcript";

/// The error `change_binding` returns for a "Paste Last Transcript"
/// combination that can't be the service's shortcut; the settings translate
/// it.
pub const SERVICE_SHORTCUT_INVALID: &str = "service-shortcut-invalid";

/// Whether "Paste Last Transcript" is the shortcut of "Insert Last
/// Dictation" instead of DanyWhere's own (user, 2026-11-14). Without
/// Accessibility DanyWhere can't paste, so the press goes to the app in
/// front, where the service inserts the last dictation, or, during a
/// dictation, ends it and inserts it once it's ready: what the shortcut does
/// with Accessibility. A combination that can't be a service's shortcut
/// (e.g. ⌥⇧V, the macOS default up to 0.1.5) stays DanyWhere's and copies,
/// as before.
pub fn paste_last_is_service_shortcut(
    without_accessibility: bool,
    binding: &str,
    service_available: bool,
) -> bool {
    service_available && without_accessibility && key_equivalent_from_binding(binding).is_ok()
}

/// What DanyWhere does with the shortcut of "Insert Last Dictation".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertServiceShortcutPlan {
    /// Give it this key equivalent, the one of "Paste Last Transcript".
    Follow(String),
    /// "Paste Last Transcript" can't be a service's shortcut: give the
    /// service ⌃⌥⌘V once, as up to 0.1.6, and never touch it again.
    DefaultOnce,
    /// Leave it as it is: with Accessibility nothing uses it.
    Leave,
}

/// Decides [`InsertServiceShortcutPlan`] from the mode and the combination
/// of "Paste Last Transcript", if there is one.
pub fn insert_service_shortcut_plan(
    without_accessibility: bool,
    paste_last_binding: Option<&str>,
) -> InsertServiceShortcutPlan {
    if !without_accessibility {
        return InsertServiceShortcutPlan::Leave;
    }
    match paste_last_binding.map(key_equivalent_from_binding) {
        Some(Ok(key_equivalent)) => InsertServiceShortcutPlan::Follow(key_equivalent),
        _ => InsertServiceShortcutPlan::DefaultOnce,
    }
}

/// Checks a new combination for "Paste Last Transcript". While it is the
/// service's shortcut (without Accessibility) it must be one a service can
/// have, and no other DanyWhere shortcut may use it: DanyWhere would take
/// the press before the app could see it. Errors are
/// [`SERVICE_SHORTCUT_INVALID`] or `conflict:<binding id>`.
pub fn check_paste_last_binding(
    without_accessibility: bool,
    binding: &str,
    bindings: &std::collections::HashMap<String, danywhere_core::settings::ShortcutBinding>,
    service_available: bool,
) -> Result<(), String> {
    if !(service_available && without_accessibility) {
        return Ok(());
    }
    if key_equivalent_from_binding(binding).is_err() {
        return Err(SERVICE_SHORTCUT_INVALID.to_string());
    }
    let others: std::collections::HashMap<String, danywhere_core::settings::ShortcutBinding> =
        bindings
            .iter()
            .filter(|(id, _)| id.as_str() != PASTE_LAST_BINDING)
            .map(|(id, b)| (id.clone(), b.clone()))
            .collect();
    match conflicting_binding(binding, &others) {
        Some(id) => Err(format!("conflict:{id}")),
        None => Ok(()),
    }
}

/// [`check_paste_last_binding`] for a new combination `binding` of "Paste
/// Last Transcript" in `settings`, by DanyWhere's mode (`accessibility`).
pub fn check_paste_last_change(
    settings: &danywhere_core::settings::AppSettings,
    binding: &str,
    service_available: bool,
) -> Result<(), String> {
    check_paste_last_binding(
        crate::accessibility::state(settings).runs_without_accessibility(),
        binding,
        &settings.bindings,
        service_available,
    )
}

/// [`insert_service_shortcut_plan`] for `settings`: DanyWhere's mode
/// (`accessibility`) and the combination of "Paste Last Transcript".
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn insert_service_shortcut_plan_for(
    settings: &danywhere_core::settings::AppSettings,
) -> InsertServiceShortcutPlan {
    let paste_last = settings
        .bindings
        .get(PASTE_LAST_BINDING)
        .map(|binding| binding.current_binding.as_str());
    insert_service_shortcut_plan(
        crate::accessibility::state(settings).runs_without_accessibility(),
        paste_last,
    )
}

/// Whether the two "end dictation" services get the dictation shortcuts:
/// in the mode without Accessibility, while "Dictation shortcut also
/// inserts" is on.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn dictation_services_take_shortcuts(settings: &danywhere_core::settings::AppSettings) -> bool {
    crate::accessibility::state(settings).runs_without_accessibility()
        && settings.dictation_key_inserts
}

/// Whether "Insert Last Dictation" may still get [`DEFAULT_KEY_EQUIVALENT`]
/// once: only in the mode without Accessibility, and only until DanyWhere
/// gave it a shortcut once ([`should_set_default_shortcut`] decides the
/// rest).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn default_shortcut_due(settings: &danywhere_core::settings::AppSettings) -> bool {
    crate::accessibility::state(settings).runs_without_accessibility()
        && !settings.insert_service_shortcut_set
}

/// A recorded combination's modifiers as `NSServicesStatus` codes, and its
/// other keys, lowercased.
fn split_binding(binding: &str) -> (Vec<char>, Vec<String>) {
    let mut modifiers = Vec::new();
    let mut keys = Vec::new();
    for part in binding.split('+').map(|p| p.trim().to_lowercase()) {
        let code = match part.as_str() {
            "ctrl" | "control" => Some('^'),
            "option" | "alt" => Some('~'),
            "shift" => Some('$'),
            "command" | "cmd" | "meta" | "super" => Some('@'),
            _ => None,
        };
        match code {
            Some(code) if !modifiers.contains(&code) => modifiers.push(code),
            Some(_) => {}
            None if part.is_empty() => {}
            None => keys.push(part),
        }
    }
    (modifiers, keys)
}

/// The id of a DanyWhere shortcut that already uses `binding`: its global
/// shortcut would take the keypress before the app could see it.
pub fn conflicting_binding(
    binding: &str,
    bindings: &std::collections::HashMap<String, danywhere_core::settings::ShortcutBinding>,
) -> Option<String> {
    let normalized = |binding: &str| {
        let (mut modifiers, mut keys) = split_binding(binding);
        modifiers.sort_unstable();
        keys.sort();
        (modifiers, keys)
    };
    let wanted = normalized(binding);
    let mut ids: Vec<&String> = bindings
        .iter()
        .filter(|(_, b)| normalized(&b.current_binding) == wanted)
        .map(|(id, _)| id)
        .collect();
    ids.sort();
    ids.first().map(|id| id.to_string())
}

/// The `NSServicesStatus` entry for a shortcut, as System Settings stores it
/// for an enabled service. Characters outside printable ASCII, such as
/// AppKit's function-key characters, are written as `\UXXXX` escapes, the
/// way the old-style plist syntax `defaults` reads takes them; an empty key
/// equivalent means no shortcut.
#[cfg(any(target_os = "macos", test))]
pub fn status_entry_value(key_equivalent: &str) -> String {
    let escaped: String = key_equivalent
        .chars()
        .map(|c| match c {
            '"' | '\\' => format!("\\{c}"),
            ' '..='~' => c.to_string(),
            _ => format!("\\U{:04X}", c as u32),
        })
        .collect();
    format!("{{ \"key_equivalent\" = \"{escaped}\"; }}")
}

/// Whether to flash "Not ready yet" when the service is called during a
/// dictation: only if the overlay doesn't already show the session, whose
/// pill says as much and must not be covered.
pub fn shows_not_ready_notice(overlay_shows_session: bool) -> bool {
    !overlay_shows_session
}

/// Gives the two "end dictation" services the dictation shortcuts as their
/// own while DanyWhere runs without Accessibility and "Dictation shortcut
/// also inserts" is on, and takes them away otherwise; and gives "Insert
/// Last Dictation" the shortcut of "Paste Last Transcript"
/// ([`insert_service_shortcut_plan`]). Call at startup and whenever a
/// dictation shortcut, "Paste Last Transcript", the setting or the mode
/// changes. Apps that are already open learn a changed shortcut only after a
/// restart.
pub fn sync_dictation_service_shortcuts(host: &(impl PlatformHost + FrontmostApp)) {
    #[cfg(target_os = "macos")]
    macos::sync_dictation_service_shortcuts(host);
    #[cfg(not(target_os = "macos"))]
    let _ = host;
}

/// Offers the service to other apps. Call once on the main thread at startup.
pub fn register(host: Host) {
    #[cfg(target_os = "macos")]
    macos::register(host);
    #[cfg(not(target_os = "macos"))]
    let _ = host;
}

/// The service's current shortcut as macOS shows it (e.g. `⌃⌥⌘V`), or
/// `None` when it has none or the platform has no services.
pub fn current_shortcut(host: &dyn PlatformHost) -> Option<String> {
    #[cfg(target_os = "macos")]
    let key_equivalent = macos::current_key_equivalent(host);
    #[cfg(not(target_os = "macos"))]
    let key_equivalent: Option<String> = {
        let _ = host;
        None
    };
    key_equivalent.as_deref().and_then(display_key_equivalent)
}

#[cfg(target_os = "macos")]
mod macos {
    use crate::platform_host::{Host, PlatformHost};
    use danywhere_core::app_profiles::FrontmostApp;
    use log::{error, info, warn};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker};
    use objc2_app_kit::{
        NSApplication, NSPasteboard, NSPasteboardTypeString, NSUpdateDynamicServices,
    };
    use objc2_foundation::{
        NSBundle, NSDate, NSDefaultRunLoopMode, NSDictionary, NSObject, NSRunLoop, NSString,
        NSUserDefaults,
    };

    use super::{
        default_shortcut_due, dictation_service_shortcuts, dictation_services_take_shortcuts,
        insert_service_shortcut_plan_for, shortcuts_written_at, should_set_default_shortcut,
        status_entry_value, status_key, InsertServiceShortcutPlan, ServiceKind,
        DEFAULT_KEY_EQUIVALENT,
    };

    pub struct ProviderIvars {
        host: Host,
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements; the ivars are
        // plain Rust values.
        #[unsafe(super(NSObject))]
        #[name = "DanyWhereInsertServiceProvider"]
        #[ivars = ProviderIvars]
        pub struct InsertServiceProvider;

        impl InsertServiceProvider {
            // Named by NSMessage in Info.plist. AppKit calls them on the main
            // thread with a pasteboard made for this one request.
            #[unsafe(method(insertLastDictation:userData:error:))]
            fn insert_last_dictation(
                &self,
                pasteboard: &NSPasteboard,
                _user_data: Option<&NSString>,
                _error: *mut *mut NSString,
            ) {
                self.reply(pasteboard, ServiceKind::InsertLastDictation);
            }

            #[unsafe(method(endDictationAndInsert:userData:error:))]
            fn end_dictation_and_insert(
                &self,
                pasteboard: &NSPasteboard,
                _user_data: Option<&NSString>,
                _error: *mut *mut NSString,
            ) {
                self.reply(pasteboard, ServiceKind::EndDictation);
            }

            #[unsafe(method(endDictationWithPostProcessAndInsert:userData:error:))]
            fn end_dictation_with_post_process_and_insert(
                &self,
                pasteboard: &NSPasteboard,
                _user_data: Option<&NSString>,
                _error: *mut *mut NSString,
            ) {
                self.reply(pasteboard, ServiceKind::EndDictationWithPostProcess);
            }
        }
    );

    impl InsertServiceProvider {
        /// Answers a call of `kind` on the service's own pasteboard.
        fn reply(&self, pasteboard: &NSPasteboard, kind: ServiceKind) {
            let mut pump = pump_main_run_loop;
            let Some(text) = self.ivars().host.answer_service(kind, &mut pump) else {
                return;
            };
            // The service's own pasteboard, in the turn every access to a
            // pasteboard takes (`pasteboard_turn`).
            let written = crate::pasteboard_turn::in_turn("Answering the service", || {
                pasteboard.clearContents();
                // SAFETY: NSPasteboardTypeString is a read-only framework static.
                pasteboard.setString_forType(&NSString::from_str(&text), unsafe {
                    NSPasteboardTypeString
                })
            });
            match written {
                Ok(true) => {}
                Ok(false) => error!("{kind:?}: could not write to the service pasteboard."),
                Err(why) => error!("{kind:?}: {why}"),
            }
        }
    }

    /// Runs the main thread's run loop for a moment, so that work the
    /// dictation queues there keeps going while the service call waits.
    fn pump_main_run_loop() {
        // SAFETY: NSDefaultRunLoopMode is a read-only framework static.
        let mode = unsafe { NSDefaultRunLoopMode };
        let until = NSDate::dateWithTimeIntervalSinceNow(PUMP_INTERVAL_SECONDS);
        NSRunLoop::currentRunLoop().runMode_beforeDate(mode, &until);
    }

    /// How long one round of [`pump_main_run_loop`] runs at most.
    const PUMP_INTERVAL_SECONDS: f64 = 0.02;

    impl InsertServiceProvider {
        fn new(host: Host) -> Retained<Self> {
            let this = Self::alloc().set_ivars(ProviderIvars { host });
            unsafe { msg_send![super(this), init] }
        }
    }

    /// `(menu title, message)` of each service this bundle declares; empty
    /// when it declares none (e.g. a binary run outside its app bundle).
    fn declared_services() -> Vec<(String, String)> {
        let Some(services) = NSBundle::mainBundle()
            .objectForInfoDictionaryKey(&NSString::from_str("NSServices"))
            .and_then(|services| services.downcast::<objc2_foundation::NSArray>().ok())
        else {
            return Vec::new();
        };
        let string_for = |dict: &NSDictionary, key: &str| -> Option<String> {
            let key = NSString::from_str(key);
            let value = dict.objectForKey(&key)?.downcast::<NSString>().ok()?;
            Some(value.to_string())
        };
        services
            .iter()
            .filter_map(|service| {
                let service = service.downcast::<NSDictionary>().ok()?;
                let message = string_for(&service, "NSMessage")?;
                let menu_item = service
                    .objectForKey(&NSString::from_str("NSMenuItem"))?
                    .downcast::<NSDictionary>()
                    .ok()?;
                let title = string_for(&menu_item, "default")?;
                Some((title, message))
            })
            .collect()
    }

    /// The `NSServicesStatus` key of one of this app's services.
    fn status_key_for(host: &dyn PlatformHost, kind: ServiceKind) -> Option<String> {
        let (title, message) = declared_services()
            .into_iter()
            .find(|(_, message)| message == kind.message())?;
        Some(status_key(&host.app_identifier(), &title, &message))
    }

    /// The `NSServicesStatus` key of "Insert Last Dictation".
    fn this_status_key(host: &dyn PlatformHost) -> Option<String> {
        status_key_for(host, ServiceKind::InsertLastDictation)
    }

    /// The services settings of the current user (`defaults read pbs`).
    fn services_defaults() -> Option<Retained<NSUserDefaults>> {
        NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&NSString::from_str("pbs")))
    }

    /// This service's entry in `NSServicesStatus`, if there is one.
    fn status_entry(key: &str) -> Option<Retained<NSDictionary>> {
        let status =
            services_defaults()?.dictionaryForKey(&NSString::from_str("NSServicesStatus"))?;
        status
            .objectForKey(&NSString::from_str(key))?
            .downcast::<NSDictionary>()
            .ok()
    }

    pub fn current_key_equivalent(host: &dyn PlatformHost) -> Option<String> {
        key_equivalent_of(&this_status_key(host)?)
    }

    /// The key equivalent stored for a service, if any.
    fn key_equivalent_of(status_key: &str) -> Option<String> {
        let entry = status_entry(status_key)?;
        let key = NSString::from_str("key_equivalent");
        let value = entry.objectForKey(&key)?.downcast::<NSString>().ok()?;
        Some(value.to_string())
    }

    pub fn sync_dictation_service_shortcuts(host: &(impl PlatformHost + FrontmostApp)) {
        sync_insert_service_shortcut(host);
        clear_retired_context_service(host);
        let settings = danywhere_core::settings_access::read(host);
        let enabled = dictation_services_take_shortcuts(&settings);
        let mut wrote_shortcut = false;
        let mut has_shortcuts = false;
        for (kind, wanted) in
            dictation_service_shortcuts(&super::service_bindings(&settings, host), enabled)
        {
            let Some(key) = status_key_for(host, kind) else {
                continue;
            };
            has_shortcuts |= wanted.is_some();
            let current = key_equivalent_of(&key).filter(|k| !k.is_empty());
            if current == wanted {
                continue;
            }
            // No entry and none wanted: nothing to take away.
            if wanted.is_none() && status_entry(&key).is_none() {
                continue;
            }
            let key_equivalent = wanted.clone().unwrap_or_default();
            match write_key_equivalent(&key, &key_equivalent) {
                Ok(()) => {
                    info!("{kind:?}: shortcut set to {wanted:?}.");
                    wrote_shortcut |= wanted.is_some();
                }
                Err(err) => error!("{kind:?}: could not set the shortcut: {err}"),
            }
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or_default();
        let written_at = shortcuts_written_at(
            settings.dictation_service_shortcuts_written_at,
            wrote_shortcut,
            has_shortcuts,
            now,
            services_file_modified(),
        );
        if written_at != settings.dictation_service_shortcuts_written_at {
            info!("The services got their shortcuts at {written_at:?} (Unix time); apps launched before know them after a restart.");
            let _ = danywhere_core::settings_access::update(host, |settings| {
                settings.dictation_service_shortcuts_written_at = written_at;
                Ok(())
            });
        }
    }

    /// DanyWhere: takes the shortcut away from the context service that 0.1.5
    /// and 0.1.6 declared (gone since 2026-11-15, `send_context`), so its
    /// entry in the services settings holds no combination any more.
    fn clear_retired_context_service(host: &dyn PlatformHost) {
        let Some(insert_title) = declared_services()
            .into_iter()
            .find(|(_, message)| message == ServiceKind::InsertLastDictation.message())
            .map(|(title, _)| title)
        else {
            return;
        };
        let Some(key) = super::retired_service_status_key(&host.app_identifier(), &insert_title)
        else {
            return;
        };
        if key_equivalent_of(&key).is_some_and(|key_equivalent| !key_equivalent.is_empty()) {
            match write_key_equivalent(&key, "") {
                Ok(()) => info!("The retired context service lost its shortcut."),
                Err(err) => warn!("Could not take the retired context service's shortcut: {err}"),
            }
        }
    }

    /// When the services settings (`~/Library/Preferences/pbs.plist`) last
    /// changed, in seconds since the Unix epoch.
    fn services_file_modified() -> Option<u64> {
        let home = std::env::var_os("HOME")?;
        let path = std::path::Path::new(&home).join("Library/Preferences/pbs.plist");
        let modified = std::fs::metadata(path).ok()?.modified().ok()?;
        modified
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|elapsed| elapsed.as_secs())
    }

    pub fn register(host: Host) {
        let Some(mtm) = MainThreadMarker::new() else {
            warn!("Insert Last Dictation: not on the main thread; service not offered.");
            return;
        };
        let services = declared_services();
        if services.is_empty() {
            info!("Insert Last Dictation: no service in Info.plist (unbundled run).");
            return;
        }
        let titles: Vec<&str> = services.iter().map(|(title, _)| title.as_str()).collect();
        let provider = InsertServiceProvider::new(host);
        let provider_object: &AnyObject = &provider;
        // SAFETY: the provider implements the method Info.plist names, and it
        // is kept alive for the app's lifetime below.
        unsafe { NSApplication::sharedApplication(mtm).setServicesProvider(Some(provider_object)) };
        NSUpdateDynamicServices();
        // AppKit doesn't keep the provider; DanyWhere needs it until it quits.
        std::mem::forget(provider);
        info!("Offering the services {titles:?}.");
    }

    /// Gives "Insert Last Dictation" the shortcut of "Paste Last
    /// Transcript" without Accessibility (user, 2026-11-14), or ⌃⌥⌘V once
    /// where that one can't be a service's. Not counted as a write of the
    /// "end dictation" services' shortcuts: apps that know those keep
    /// inserting with the second press.
    fn sync_insert_service_shortcut(host: &dyn PlatformHost) {
        let settings = danywhere_core::settings_access::read(host);
        match insert_service_shortcut_plan_for(&settings) {
            InsertServiceShortcutPlan::Follow(wanted) => {
                let Some(key) = this_status_key(host) else {
                    return;
                };
                if key_equivalent_of(&key).as_deref() == Some(wanted.as_str()) {
                    return;
                }
                match write_key_equivalent(&key, &wanted) {
                    Ok(()) => info!("Insert Last Dictation: shortcut set to {wanted}, the one of Paste Last Transcript."),
                    Err(err) => error!("Insert Last Dictation: could not set the shortcut: {err}"),
                }
            }
            InsertServiceShortcutPlan::DefaultOnce => ensure_default_shortcut(host),
            InsertServiceShortcutPlan::Leave => {}
        }
    }

    fn ensure_default_shortcut(host: &dyn PlatformHost) {
        let settings = danywhere_core::settings_access::read(host);
        if !default_shortcut_due(&settings) {
            return;
        }
        let Some(key) = this_status_key(host) else {
            return;
        };
        let entry_exists = status_entry(&key).is_some();
        if should_set_default_shortcut(settings.insert_service_shortcut_set, entry_exists) {
            if let Err(err) = write_key_equivalent(&key, DEFAULT_KEY_EQUIVALENT) {
                error!("Insert Last Dictation: could not set the shortcut: {err}");
                return;
            }
            info!("Insert Last Dictation: set its shortcut to {DEFAULT_KEY_EQUIVALENT}.");
        } else {
            info!("Insert Last Dictation: keeping the shortcut found in the services settings.");
        }
        let _ = danywhere_core::settings_access::update(host, |settings| {
            settings.insert_service_shortcut_set = true;
            Ok(())
        });
    }

    /// Writes the entry the way System Settings → Keyboard → Keyboard
    /// Shortcuts → Services stores it for an enabled service, then has the
    /// services daemon reload it. Apps that are already running only pick a
    /// new shortcut up after a restart: neither `NSUpdateDynamicServices`,
    /// `pbs -flush`, a change in System Settings nor opening the app's
    /// Services menu by hand tells them (tried 2026-11-11/12, DanyWhere's
    /// sidecar, `qa/2026-11-11_2306_insert-service.md`).
    fn write_key_equivalent(key: &str, key_equivalent: &str) -> Result<(), String> {
        let entry = status_entry_value(key_equivalent);
        let status = std::process::Command::new("/usr/bin/defaults")
            .args(["write", "pbs", "NSServicesStatus", "-dict-add", key, &entry])
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("defaults exited with {status}"));
        }
        // Reloading takes a moment; nothing waits for it.
        std::thread::spawn(|| {
            match std::process::Command::new("/System/Library/CoreServices/pbs")
                .arg("-update")
                .status()
            {
                Ok(status) if status.success() => {}
                Ok(status) => warn!("pbs -update exited with {status}"),
                Err(err) => warn!("pbs -update failed: {err}"),
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wait_tests;
