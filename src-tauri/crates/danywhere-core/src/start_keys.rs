//! DanyWhere: start and hold shortcuts of one's own choosing (user,
//! 2026-11-26; sidecar notes `2026-11-26_1713_start-und-haltetasten-frei-waehlbar`
//! and `2026-11-26_1810_tasten-und-anweisung-umsetzung`).
//!
//! Every layer (the defaults and each profile) has three independent lists
//! of key combinations:
//! - **start shortcuts** (`ProfileValues::start_keys`, a [`StartKey`] each,
//!   only a combination): a tap starts a recording that runs until an end
//!   shortcut ends it;
//! - **hold shortcuts** (`ProfileValues::hold_keys`, an [`EndKey`] each): a
//!   press starts a recording, and its release from the hold threshold on
//!   ends it with the hold shortcut's own values (what is appended, whether
//!   earlier dictations go along when it post-processes); a shorter press
//!   discards it, as a cancel would;
//! - **end shortcuts** (`end_keys`);
//! - **instruction shortcuts** (`instruction_keys`), during a recording
//!   only.
//!
//! What a combination does follows from the lists it is in ([`Roles`],
//! resolved on the coordinator's thread from the profile that applies
//! now): only start shortcuts: a tap locks the recording; only hold
//! shortcuts: holding records; both: short locks, long holds (Handy's
//! "Auto"). During a recording a press of a start or hold shortcut ends it
//! only as the end shortcut with exactly its combination.
//!
//! Start and hold shortcuts are taken always, each combination once with
//! the system: as `start_key:<id>` when a start shortcut has it, else as
//! `hold_key:<id>` ([`bindings_to_register`]). Since variant b (user,
//! 2026-11-26) no hold shortcut post-processes of its own; an instruction
//! shortcut, or the profile's mode, says it (`settings::PostProcessMode`).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::append_text::KeyPlatform;
use crate::end_keys::{EndChoice, EndKey};
use crate::key_sides::identical_press;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, ShortcutBinding};

mod practice;
pub use practice::{practice_change, practice_choice, practice_keys_asked};

/// The prefix of a start shortcut's binding id while it is registered.
pub const START_BINDING_PREFIX: &str = "start_key:";
/// The prefix of a hold shortcut's binding id while it is registered.
pub const HOLD_BINDING_PREFIX: &str = "hold_key:";
/// The prefix of the id an end by holding takes in History (`hold:<id>`).
pub const HOLD_END_PREFIX: &str = "hold:";
/// A new installation's start shortcut.
pub const FACTORY_START_ID: &str = "start";
/// The first hold shortcut an older store's start shortcuts become
/// ([`from_old`]), out of the box from 2026-11-26 until variant b.
pub const HOLD_DIRECT_ID: &str = "hold_direct";
/// The second one, which post-processed until variant b.
pub const HOLD_POST_ID: &str = "hold_post";
/// A new installation's hold shortcut that appends a space (on macOS).
pub const HOLD_SPACE_ID: &str = "hold_space";
/// A new installation's hold shortcut that appends nothing.
pub const HOLD_NO_SPACE_ID: &str = "hold_no_space";
/// The start shortcut an older store's second start shortcut becomes.
pub const SECOND_START_ID: &str = "start_second";
/// The start shortcuts up to 2026-11-26, bindings of their own: the plain
/// one and Handy's post-processing one ("Second Start Shortcut").
pub const LEGACY_START_BINDINGS: [&str; 2] = ["transcribe", "transcribe_with_post_process"];

/// One start shortcut: only a key combination; a start shortcut has no
/// values, since how a recording ends is up to the end shortcuts.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type, Default)]
#[serde(default)]
pub struct StartKey {
    /// Stable, so profiles can share the entry.
    pub id: String,
    pub shortcut: String,
}

/// The two factory combinations on `platform`: the start one and the one
/// with ⇧ (until variant b: the one that held with post-processing).
pub fn factory_combinations_on(platform: KeyPlatform) -> (&'static str, &'static str) {
    match platform {
        KeyPlatform::Linux => ("ctrl+alt+space", "ctrl+alt+shift+space"),
        KeyPlatform::Macos | KeyPlatform::Windows => ("ctrl+space", "ctrl+shift+space"),
    }
}

/// A new installation's start shortcuts on `platform` (question 6 a).
pub fn factory_start_keys_on(platform: KeyPlatform) -> Vec<StartKey> {
    let (start, _) = factory_combinations_on(platform);
    vec![StartKey {
        id: FACTORY_START_ID.to_string(),
        shortcut: start.to_string(),
    }]
}

/// A new installation's hold shortcuts on `platform` (user, 2026-12-16):
/// the first of [`variant_b_hold_keys_on`], on the start combination, which
/// inserts at once, as that hold shortcut did; the end on the same
/// combination post-processes (`end_keys::factory_end_keys_on`). Linux
/// keeps the second as well: its combination is the instruction
/// shortcut's, which reaches DanyWhere there only as a start or hold
/// shortcut's (`instruction_keys::taken`).
pub fn factory_hold_keys_on(platform: KeyPlatform) -> Vec<EndKey> {
    let mut holds = variant_b_hold_keys_on(platform);
    if platform != KeyPlatform::Linux {
        holds.truncate(1);
    }
    holds
}

/// The hold shortcuts a new installation had on `platform` from variant b
/// until 2026-12-16, which a store that never changed them still holds
/// (recommendation 2 i of
/// the sidecar note `2026-11-26_1841`), both unnamed (they follow their
/// combination): on macOS ⌃Space appends a space and ⌃⇧Space nothing ("⇧
/// picks the smaller variant"), both with "Send Context" (recommendation 3
/// i); elsewhere neither appends anything nor sends context, as before.
pub fn variant_b_hold_keys_on(platform: KeyPlatform) -> Vec<EndKey> {
    let (first, second) = factory_combinations_on(platform);
    let macos = platform == KeyPlatform::Macos;
    let hold = |id: &str, shortcut: &str, append_text: &str| EndKey {
        id: id.to_string(),
        name: String::new(),
        shortcut: shortcut.to_string(),
        append_text: if macos { append_text } else { "" }.to_string(),
        send_context: macos,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: true,
    };
    vec![
        hold(HOLD_SPACE_ID, first, " "),
        hold(HOLD_NO_SPACE_ID, second, ""),
    ]
}

/// The hold shortcuts a new installation had on `platform` from 2026-11-26
/// until variant b, without their box "Post-process": an unchanged list of
/// them becomes the new factory one ([`replace_old_factory_holds`]).
fn old_factory_hold_keys_on(platform: KeyPlatform) -> Vec<EndKey> {
    let (direct, post) = factory_combinations_on(platform);
    let macos = platform == KeyPlatform::Macos;
    let hold = |id: &str, shortcut: &str, send_context: bool| EndKey {
        id: id.to_string(),
        name: String::new(),
        shortcut: shortcut.to_string(),
        append_text: if macos { " " } else { "" }.to_string(),
        send_context,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: true,
    };
    vec![
        hold(HOLD_DIRECT_ID, direct, false),
        hold(HOLD_POST_ID, post, macos),
    ]
}

/// A layer's hold shortcuts that are still the factory ones of before
/// variant b on `platform` become the new factory ones; a list of one's own
/// stays. Returns whether they changed.
pub fn replace_old_factory_holds(hold_keys: &mut Vec<EndKey>, platform: KeyPlatform) -> bool {
    if *hold_keys != old_factory_hold_keys_on(platform) {
        return false;
    }
    log::info!("The factory hold shortcuts take variant b's: ⇧ appends nothing");
    *hold_keys = variant_b_hold_keys_on(platform);
    true
}

/// A new installation's start shortcuts on this system.
pub fn default_start_keys() -> Vec<StartKey> {
    factory_start_keys_on(crate::settings::system_platform())
}

/// A new installation's hold shortcuts on this system.
pub fn default_hold_keys() -> Vec<EndKey> {
    factory_hold_keys_on(crate::settings::system_platform())
}

/// The binding id start shortcut `id` is registered under.
pub fn start_binding_id(id: &str) -> String {
    format!("{START_BINDING_PREFIX}{id}")
}

/// The binding id hold shortcut `id` is registered under.
pub fn hold_binding_id(id: &str) -> String {
    format!("{HOLD_BINDING_PREFIX}{id}")
}

/// The start shortcut a registered binding id stands for.
pub fn start_id_of(binding_id: &str) -> Option<&str> {
    binding_id.strip_prefix(START_BINDING_PREFIX)
}

/// The hold shortcut a registered binding id stands for.
pub fn hold_id_of(binding_id: &str) -> Option<&str> {
    binding_id.strip_prefix(HOLD_BINDING_PREFIX)
}

/// Whether `binding_id` is a start or hold shortcut's, which the
/// transcription coordinator handles.
pub fn is_dictation_binding(binding_id: &str) -> bool {
    start_id_of(binding_id).is_some() || hold_id_of(binding_id).is_some()
}

/// A start or hold shortcut as a binding to register.
fn registered(id: String, shortcut: &str) -> ShortcutBinding {
    ShortcutBinding {
        id,
        name: String::new(),
        description: String::new(),
        default_binding: shortcut.to_string(),
        current_binding: shortcut.to_string(),
    }
}

/// The start and hold shortcuts to register, each combination once: under
/// `start_key:<id>` when a start shortcut has it, else under
/// `hold_key:<id>`.
pub fn bindings_to_register(start_keys: &[StartKey], hold_keys: &[EndKey]) -> Vec<ShortcutBinding> {
    let mut wanted: Vec<ShortcutBinding> = Vec::new();
    let starts = start_keys
        .iter()
        .map(|key| (start_binding_id(&key.id), key.shortcut.as_str()));
    let holds = hold_keys
        .iter()
        .map(|hold| (hold_binding_id(&hold.id), hold.shortcut.as_str()));
    for (id, shortcut) in starts.chain(holds) {
        let shortcut = shortcut.trim();
        let taken = wanted
            .iter()
            .any(|binding| identical_press(&binding.current_binding, shortcut));
        if !shortcut.is_empty() && !taken {
            wanted.push(registered(id, shortcut));
        }
    }
    wanted
}

/// What a pressed combination is in the profile that applies now: the
/// start shortcut, the hold shortcut, the end shortcut and the instruction
/// shortcut with exactly its combination, if any. Filled in on the
/// coordinator's thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roles {
    pub start: Option<String>,
    pub hold: Option<String>,
    pub end: Option<String>,
    /// The instruction shortcut with exactly its combination, while
    /// instruction shortcuts are taken (`instruction_keys::taken`).
    pub instruction: Option<String>,
    /// An end shortcut doesn't get through now and this is a start
    /// shortcut's press: without an end of its own it ends a recording all
    /// the same, inserting only (`key_lock::way_out`). The app fills it in.
    pub way_out: bool,
}

/// The combination of the start or hold shortcut a registered binding id
/// stands for, in `values`.
fn combination_of<'a>(values: &'a ProfileValues, binding_id: &str) -> Option<&'a str> {
    if let Some(id) = start_id_of(binding_id) {
        return values
            .start_keys
            .iter()
            .find(|key| key.id == id)
            .map(|key| key.shortcut.as_str());
    }
    let id = hold_id_of(binding_id)?;
    values
        .hold_keys
        .iter()
        .find(|key| key.id == id)
        .map(|key| key.shortcut.as_str())
}

/// The [`Roles`] of the combination registered as `binding_id`, in `values`
/// (`instruction_taken`: whether instruction shortcuts are taken now,
/// `instruction_keys::taken`). None when `values` no longer has that start
/// or hold shortcut.
pub fn roles_of(values: &ProfileValues, binding_id: &str, instruction_taken: bool) -> Roles {
    match combination_of(values, binding_id)
        .map(str::trim)
        .filter(|keys| !keys.is_empty())
    {
        Some(keys) => roles_for(values, keys, instruction_taken),
        None => Roles::default(),
    }
}

/// The [`Roles`] of combination `keys` in `values`.
pub fn roles_for(values: &ProfileValues, keys: &str, instruction_taken: bool) -> Roles {
    let same = |shortcut: &str| identical_press(shortcut, keys);
    Roles {
        start: values
            .start_keys
            .iter()
            .find(|key| same(&key.shortcut))
            .map(|key| key.id.clone()),
        hold: values
            .hold_keys
            .iter()
            .find(|key| same(&key.shortcut))
            .map(|key| key.id.clone()),
        end: values
            .end_keys
            .iter()
            .find(|end| same(&end.shortcut))
            .map(|end| end.id.clone()),
        instruction: values
            .instruction_keys
            .iter()
            .find(|key| instruction_taken && same(&key.shortcut))
            .map(|key| key.id.clone()),
        way_out: false,
    }
}

/// [`roles_of`] in the profile that applies now (`app_profiles::profile_now`)
/// with `frontmost_app` in front (`None` when the profile isn't chosen by
/// application).
pub fn roles_now(settings: &AppSettings, frontmost_app: Option<&str>, binding_id: &str) -> Roles {
    roles_in(
        &crate::app_profiles::settings_now(settings, frontmost_app),
        binding_id,
    )
}

/// What `binding_id` is in the settings the keys follow now, `now`
/// (`app_profiles::HeldKey::keys_settings`).
pub fn roles_in(now: &AppSettings, binding_id: &str) -> Roles {
    roles_of(
        &ProfileValues::from_settings(now),
        binding_id,
        crate::instruction_keys::taken(now),
    )
}

/// What remote control toggles (`--toggle-transcription` and SIGUSR2, or
/// with `post_process` `--toggle-post-process` and SIGUSR1): the binding a
/// recording it starts runs under, and how its second toggle ends it: as a
/// tap of the first start shortcut (without one: of the first hold
/// shortcut, locked). With `post_process` it ends as after an instruction
/// shortcut without an instruction (variant b, user, 2026-11-26): the
/// profile's prompts, unless it never post-processes.
///
/// Without `post_process`, where a press of that start shortcut ends with
/// post-processing and a hold shortcut on the same combination ends
/// without, as in a new installation (user, 2026-12-16), it ends as letting
/// go of that hold does: a command can't be held, and this is its way to
/// the plain text. An installation from before ends there without
/// post-processing anyway, and its toggles stay as they were.
pub fn remote_toggle(values: &ProfileValues, post_process: bool) -> Option<(String, EndChoice)> {
    let as_hold = |hold: &EndKey| (hold_binding_id(&hold.id), EndChoice::Held(hold.id.clone()));
    let (binding_id, end) = match values.start_keys.first() {
        Some(start) => {
            let binding_id = start_binding_id(&start.id);
            let plain_hold = (!post_process
                && crate::end_keys::expected_end(values, &binding_id).post_processes)
                .then(|| {
                    values.hold_keys.iter().find(|hold| {
                        !hold.post_processes && identical_press(&start.shortcut, &hold.shortcut)
                    })
                })
                .flatten();
            let end = match plain_hold {
                Some(hold) => EndChoice::Held(hold.id.clone()),
                None => EndChoice::Start(start.id.clone()),
            };
            (binding_id, end)
        }
        None => values.hold_keys.first().map(as_hold)?,
    };
    Some((binding_id, after_instruction_key_if(end, post_process)))
}

/// `end`, as after an instruction shortcut when `post_process`.
fn after_instruction_key_if(end: EndChoice, post_process: bool) -> EndChoice {
    if post_process {
        end.with_instruction_key()
    } else {
        end
    }
}

/// The hold shortcut the post-processing service stands for: the first one
/// whose combination no start shortcut has, as the post-processing hold
/// shortcut was out of the box until variant b (later for NoAX).
fn post_service_hold(values: &ProfileValues) -> Option<&EndKey> {
    values.hold_keys.iter().find(|hold| {
        !values
            .start_keys
            .iter()
            .any(|start| identical_press(&start.shortcut, &hold.shortcut))
    })
}

/// The combination of the key a service stands for: the first start
/// shortcut, or with `post_process` [`post_service_hold`].
fn service_key(values: &ProfileValues, post_process: bool) -> Option<&str> {
    if post_process {
        post_service_hold(values).map(|hold| hold.shortcut.as_str())
    } else {
        values.start_keys.first().map(|key| key.shortcut.as_str())
    }
}

/// The binding one of the two "end dictation" services stands for (macOS
/// without Accessibility, `insert_service`): the first start shortcut's for
/// the plain one, [`post_service_hold`]'s with `post_process`; as
/// registered ([`bindings_to_register`]), so releasing it releases what
/// DanyWhere took.
pub fn service_binding(values: &ProfileValues, post_process: bool) -> Option<ShortcutBinding> {
    let keys = service_key(values, post_process)?;
    bindings_to_register(&values.start_keys, &values.hold_keys)
        .into_iter()
        .find(|binding| identical_press(&binding.current_binding, keys))
}

/// How a service ends a recording: as a press of the first start shortcut
/// (without one, as the first hold shortcut held), with `post_process` as
/// after an instruction shortcut without an instruction.
pub fn service_end(values: &ProfileValues, post_process: bool) -> Option<EndChoice> {
    let end = match values.start_keys.first() {
        Some(key) => EndChoice::Start(key.id.clone()),
        None => EndChoice::Held(values.hold_keys.first()?.id.clone()),
    };
    Some(after_instruction_key_if(end, post_process))
}

/// The binding a recording a service starts runs under: the first start
/// shortcut's, or with `post_process` [`post_service_hold`]'s.
pub fn service_start_binding(values: &ProfileValues, post_process: bool) -> Option<String> {
    if post_process {
        post_service_hold(values).map(|hold| hold_binding_id(&hold.id))
    } else {
        values
            .start_keys
            .first()
            .map(|key| start_binding_id(&key.id))
    }
}

/// How a recording started with `binding_id` ends "as a press of its key":
/// a start shortcut's as [`EndChoice::Start`], a hold shortcut's as
/// [`EndChoice::Held`].
pub fn end_as_press(binding_id: &str) -> Option<EndChoice> {
    if let Some(id) = start_id_of(binding_id) {
        return Some(EndChoice::Start(id.to_string()));
    }
    hold_id_of(binding_id).map(|id| EndChoice::Held(id.to_string()))
}

/// Which list a key combination is in, for [`check_combination`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyList {
    Start,
    Hold,
    End,
    Instruction,
}

impl KeyList {
    /// The prefix of its entries' binding ids, as conflicts name them.
    fn prefix(self) -> &'static str {
        match self {
            Self::Start => START_BINDING_PREFIX,
            Self::Hold => HOLD_BINDING_PREFIX,
            Self::End => crate::end_keys::BINDING_PREFIX,
            Self::Instruction => crate::instruction_keys::BINDING_PREFIX,
        }
    }
}

/// The shared check of a list: `what` is `start`, `hold` or `instruction`
/// (`instruction_keys`).
pub fn validate_list<'a>(
    entries: impl Iterator<Item = (&'a str, &'a str)>,
    what: &str,
) -> Result<(), String> {
    let mut ids = std::collections::HashSet::new();
    let mut taken: Vec<&str> = Vec::new();
    for (id, shortcut) in entries {
        if id.trim().is_empty() {
            return Err(format!("A {what} shortcut needs an id"));
        }
        if !ids.insert(id) {
            return Err(format!("The {what} shortcut id '{id}' is there twice"));
        }
        let shortcut = shortcut.trim();
        if shortcut.is_empty() {
            return Err(format!("{what}-key-needs-shortcut:{id}"));
        }
        if taken
            .iter()
            .any(|other| crate::key_sides::same_press(other, shortcut))
        {
            return Err(format!("{what}-key-shortcut-twice:{shortcut}"));
        }
        taken.push(shortcut);
    }
    Ok(())
}

/// Checks a list of start shortcuts: ids present and unique, a combination
/// for every entry (`start-key-needs-shortcut:<id>`), none twice
/// (`start-key-shortcut-twice:<combination>`, `key_sides::same_press`). An
/// empty list is fine while the layer has a hold shortcut ([`still_starts`]).
pub fn validate_start_keys(start_keys: &[StartKey]) -> Result<(), String> {
    validate_list(
        start_keys
            .iter()
            .map(|key| (key.id.as_str(), key.shortcut.as_str())),
        "start",
    )
}

/// [`validate_start_keys`] for hold shortcuts (`hold-key-…`).
pub fn validate_hold_keys(hold_keys: &[EndKey]) -> Result<(), String> {
    validate_list(
        hold_keys
            .iter()
            .map(|key| (key.id.as_str(), key.shortcut.as_str())),
        "hold",
    )
}

/// Checks `shortcut` of an entry of `list` against the rest of `values`:
/// another shortcut's combination (paste, copy, …, cancel; one press firing
/// both, `key_sides::same_press`) is `conflict:<binding id>`; a start, hold,
/// end or instruction shortcut of another list may have exactly the same
/// combination (`key_sides::identical_press`), but one that overlaps it
/// only partly (`ctrl+space` against `ctrl_left+space`) is
/// `conflict:start_key:<id>`, `conflict:hold_key:<id>`,
/// `conflict:end_key:<id>` or `conflict:instruction_key:<id>`. Instruction
/// and end shortcuts are both taken only during a recording, so between
/// them even exactly the same combination is a conflict.
pub fn check_combination(
    shortcut: &str,
    list: KeyList,
    values: &ProfileValues,
) -> Result<(), String> {
    let shortcut = shortcut.trim();
    crate::end_keys::check_against_bindings(shortcut, &values.bindings)?;
    let starts = values
        .start_keys
        .iter()
        .map(|key| (KeyList::Start, key.id.as_str(), key.shortcut.as_str()));
    let holds = values
        .hold_keys
        .iter()
        .map(|key| (KeyList::Hold, key.id.as_str(), key.shortcut.as_str()));
    let ends = values
        .end_keys
        .iter()
        .map(|end| (KeyList::End, end.id.as_str(), end.shortcut.as_str()));
    let instructions = values
        .instruction_keys
        .iter()
        .map(|key| (KeyList::Instruction, key.id.as_str(), key.shortcut.as_str()));
    let during_a_recording = |a: KeyList, b: KeyList| {
        matches!(
            (a, b),
            (KeyList::End, KeyList::Instruction) | (KeyList::Instruction, KeyList::End)
        )
    };
    for (other, id, keys) in starts.chain(holds).chain(ends).chain(instructions) {
        if other == list || !crate::key_sides::same_press(keys, shortcut) {
            continue;
        }
        if during_a_recording(list, other) || !identical_press(keys, shortcut) {
            return Err(format!("conflict:{}{id}", other.prefix()));
        }
    }
    Ok(())
}

/// Checks another shortcut's combination (`bindings`) against the start
/// and hold shortcuts of `values`, which are always taken, and its
/// instruction shortcuts, taken during a recording, where the other
/// shortcut would take their press (review finding 8, 2026-11-26):
/// `conflict:start_key:<id>`, `conflict:hold_key:<id>` or
/// `conflict:instruction_key:<id>`, also for a combination that overlaps
/// one only partly. End shortcuts aren't checked here (yet).
pub fn check_binding_against_keys(shortcut: &str, values: &ProfileValues) -> Result<(), String> {
    let shortcut = shortcut.trim();
    let starts = values
        .start_keys
        .iter()
        .map(|key| (KeyList::Start, key.id.as_str(), key.shortcut.as_str()));
    let holds = values
        .hold_keys
        .iter()
        .map(|key| (KeyList::Hold, key.id.as_str(), key.shortcut.as_str()));
    let instructions = values
        .instruction_keys
        .iter()
        .map(|key| (KeyList::Instruction, key.id.as_str(), key.shortcut.as_str()));
    for (list, id, keys) in starts.chain(holds).chain(instructions) {
        if crate::key_sides::same_press(keys, shortcut) {
            return Err(format!("conflict:{}{id}", list.prefix()));
        }
    }
    Ok(())
}

/// Checks the start shortcuts of `values` as their change command does:
/// the list, and each combination valid for `implementation` and free.
pub fn check_start_keys(
    values: &ProfileValues,
    implementation: crate::settings::KeyboardImplementation,
) -> Result<(), String> {
    validate_start_keys(&values.start_keys)?;
    for key in &values.start_keys {
        implementation.check_shortcut(&key.shortcut)?;
        check_combination(&key.shortcut, KeyList::Start, values)?;
    }
    Ok(())
}

/// [`check_start_keys`] for the hold shortcuts, whose "Append" texts take
/// this system's key names.
pub fn check_hold_keys(
    values: &mut ProfileValues,
    implementation: crate::settings::KeyboardImplementation,
) -> Result<(), String> {
    validate_hold_keys(&values.hold_keys)?;
    for hold in values.hold_keys.iter_mut() {
        hold.append_text =
            crate::append_text::localize(&hold.append_text, crate::settings::system_platform());
    }
    for hold in &values.hold_keys {
        implementation.check_shortcut(&hold.shortcut)?;
        check_combination(&hold.shortcut, KeyList::Hold, values)?;
    }
    Ok(())
}

/// Whether a locked recording started with `key` can end where the end
/// shortcuts' own combinations aren't taken (Linux): an end shortcut has
/// exactly its combination.
fn can_end(values: &ProfileValues, key: &StartKey) -> bool {
    values
        .end_keys
        .iter()
        .any(|end| identical_press(&end.shortcut, &key.shortcut))
}

/// A layer that could always start a recording before a change must still
/// after it: it keeps a start or a hold shortcut (`start-key-last`). On
/// Linux (`linux`), where the end shortcuts' own combinations aren't taken,
/// every start shortcut needs an end shortcut with exactly its combination,
/// or a locked recording could never end (`start-key-cannot-end:<id>`); a
/// start shortcut that couldn't end before isn't held to it.
pub fn still_starts(
    before: &ProfileValues,
    after: &ProfileValues,
    linux: bool,
) -> Result<(), String> {
    let starts =
        |values: &ProfileValues| !values.start_keys.is_empty() || !values.hold_keys.is_empty();
    if starts(before) && !starts(after) {
        return Err("start-key-last".to_string());
    }
    if linux {
        for key in &after.start_keys {
            if can_end(after, key) {
                continue;
            }
            let held_to_it = before
                .start_keys
                .iter()
                .find(|old| old.id == key.id)
                .is_none_or(|old| can_end(before, old));
            if held_to_it {
                return Err(format!("start-key-cannot-end:{}", key.id));
            }
        }
    }
    Ok(())
}

/// [`still_starts`] for the defaults and every profile (`profile_layers::commit`).
pub fn check_layers(before: &AppSettings, after: &AppSettings) -> Result<(), String> {
    let linux = crate::settings::system_platform() == KeyPlatform::Linux;
    still_starts(
        &crate::profiles::default_values(before),
        &crate::profiles::default_values(after),
        linux,
    )?;
    for profile in &after.profiles {
        if let Some(old) = before.profiles.iter().find(|old| old.id == profile.id) {
            still_starts(&old.values, &profile.values, linux)?;
        }
    }
    Ok(())
}

/// Start or hold shortcut `binding_id` of the flat values of `settings`
/// back to the factory one with its id, when `valid` takes that one (a
/// switch of the shortcut backend). Returns the combination it got.
///
/// Nothing is reset where that would reach a workflow a person changed
/// (`workflow::stored::leaves_changed`): the key is its box's, isn't
/// registered while `valid` refuses it, and is there again with a keyboard
/// library that takes it.
pub fn reset_to_factory(
    settings: &mut AppSettings,
    binding_id: &str,
    valid: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut next = settings.clone();
    let keys = back_to_factory(&mut next, binding_id, valid)?;
    let platform = crate::settings::system_platform();
    if !crate::workflow::stored::leaves_changed(settings, &next, platform) {
        log::info!("'{binding_id}' keeps its keys beside a workflow the person changed");
        return None;
    }
    *settings = next;
    Some(keys)
}

/// [`reset_to_factory`] whatever workflow stands beside the lists.
fn back_to_factory(
    settings: &mut AppSettings,
    binding_id: &str,
    valid: impl Fn(&str) -> bool,
) -> Option<String> {
    if let Some(id) = start_id_of(binding_id) {
        let factory = default_start_keys().into_iter().find(|key| key.id == id)?;
        let key = settings.start_keys.iter_mut().find(|key| key.id == id)?;
        valid(&factory.shortcut).then(|| {
            key.shortcut = factory.shortcut.clone();
            factory.shortcut
        })
    } else {
        let id = hold_id_of(binding_id)?;
        // A hold shortcut of variant b's a new installation no longer has
        // keeps its factory combination too.
        let factory = default_hold_keys()
            .into_iter()
            .chain(variant_b_hold_keys_on(crate::settings::system_platform()))
            .find(|key| key.id == id)?;
        let key = settings.hold_keys.iter_mut().find(|key| key.id == id)?;
        valid(&factory.shortcut).then(|| {
            key.shortcut = factory.shortcut.clone();
            factory.shortcut
        })
    }
}

/// The key combination `settings` hold for the shortcut registered as
/// `binding_id`: a start or hold shortcut's, else the stored binding's.
fn stored_keys<'a>(settings: &'a AppSettings, binding_id: &str) -> Option<&'a str> {
    if let Some(id) = start_id_of(binding_id) {
        return settings
            .start_keys
            .iter()
            .find(|key| key.id == id)
            .map(|key| key.shortcut.as_str());
    }
    if let Some(id) = hold_id_of(binding_id) {
        return settings
            .hold_keys
            .iter()
            .find(|key| key.id == id)
            .map(|key| key.shortcut.as_str());
    }
    settings
        .bindings
        .get(binding_id)
        .map(|binding| binding.current_binding.as_str())
}

/// DanyWhere (review of 2026-12-05, no. 33): carries the resets of the
/// shortcuts `reset`, planned on the settings `read` and found in
/// `planned`, into `stored`, the settings as they are when the reset is
/// stored (inside `update_settings`). Only those shortcuts change, and each
/// only while `stored` still holds what `read` held; a combination changed
/// meanwhile stays, and so does everything else another writer stored.
/// Returns the ids carried over.
pub fn keep_planned_resets(
    stored: &mut AppSettings,
    read: &AppSettings,
    planned: &AppSettings,
    reset: &[String],
) -> Vec<String> {
    let mut carried = Vec::new();
    for binding_id in reset {
        if stored_keys(stored, binding_id) != stored_keys(read, binding_id) {
            continue;
        }
        let Some(keys) = stored_keys(planned, binding_id).map(str::to_string) else {
            continue;
        };
        let target = if let Some(id) = start_id_of(binding_id) {
            stored
                .start_keys
                .iter_mut()
                .find(|key| key.id == id)
                .map(|key| &mut key.shortcut)
        } else if let Some(id) = hold_id_of(binding_id) {
            stored
                .hold_keys
                .iter_mut()
                .find(|key| key.id == id)
                .map(|key| &mut key.shortcut)
        } else {
            if let Some(binding) = planned.bindings.get(binding_id) {
                stored.bindings.insert(binding_id.clone(), binding.clone());
                carried.push(binding_id.clone());
            }
            continue;
        };
        if let Some(shortcut) = target {
            *shortcut = keys;
            carried.push(binding_id.clone());
        }
    }
    carried
}

/// Every start and hold shortcut of the flat values of `settings` that
/// `valid` refuses, back to its factory combination where there is one it
/// takes ([`reset_to_factory`]). Returns the binding ids reset.
pub fn reset_invalid_keys(settings: &mut AppSettings, valid: impl Fn(&str) -> bool) -> Vec<String> {
    let refused: Vec<String> = settings
        .start_keys
        .iter()
        .filter(|key| !valid(&key.shortcut))
        .map(|key| start_binding_id(&key.id))
        .chain(
            settings
                .hold_keys
                .iter()
                .filter(|key| !valid(&key.shortcut))
                .map(|key| hold_binding_id(&key.id)),
        )
        .collect();
    refused
        .into_iter()
        .filter(|id| reset_to_factory(settings, id, &valid).is_some())
        .collect()
}

/// The active profile's start shortcuts replaced by `start_keys` (the whole
/// list, as the editor holds it), if they are valid and a recording can
/// still start on `platform` ([`still_starts`]).
pub fn set_start_keys(
    settings: &mut AppSettings,
    start_keys: Vec<StartKey>,
    platform: KeyPlatform,
) -> Result<(), String> {
    let before = crate::app_keys::values_to_check(settings);
    let mut after = before.clone();
    after.start_keys = start_keys;
    check_start_keys(&after, settings.keyboard_implementation)?;
    still_starts(&before, &after, platform == KeyPlatform::Linux)?;
    settings.start_keys = after.start_keys;
    Ok(())
}

/// [`set_start_keys`] for the hold shortcuts.
pub fn set_hold_keys(
    settings: &mut AppSettings,
    hold_keys: Vec<EndKey>,
    platform: KeyPlatform,
) -> Result<(), String> {
    let before = crate::app_keys::values_to_check(settings);
    let mut after = before.clone();
    after.hold_keys = hold_keys;
    check_hold_keys(&mut after, settings.keyboard_implementation)?;
    still_starts(&before, &after, platform == KeyPlatform::Linux)?;
    settings.hold_keys = after.hold_keys;
    Ok(())
}

// ---- The step from a store before 2026-11-26 ------------------------------

/// How a layer's start shortcuts drove a recording up to 2026-11-26
/// (`shortcut_activation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldActivation {
    /// "Tap".
    Toggle,
    /// "Hold".
    PushToTalk,
    /// "Auto".
    HoldOrToggle,
}

impl OldActivation {
    /// As `stored` (a layer's stored values) held it: `shortcut_activation`,
    /// else Handy's `push_to_talk` switch, else "Auto".
    pub fn stored_in(stored: Option<&serde_json::Value>) -> Self {
        let field = |name: &str| stored.and_then(|values| values.get(name));
        match field("shortcut_activation").and_then(|value| value.as_str()) {
            Some("toggle") => Self::Toggle,
            Some("push_to_talk") => Self::PushToTalk,
            Some(_) => Self::HoldOrToggle,
            None => match field("push_to_talk").and_then(|value| value.as_bool()) {
                Some(true) => Self::PushToTalk,
                Some(false) => Self::Toggle,
                None => Self::HoldOrToggle,
            },
        }
    }
}

/// A start shortcut's end when held, up to 2026-11-26 (`hold_ends`); its
/// box "Post-process" goes with variant b.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct OldHold {
    pub append_text: String,
    pub send_context: bool,
}

/// The combinations of the two start shortcuts in an older store's
/// `bindings`, else a new installation's.
pub fn legacy_combinations(bindings: &HashMap<String, ShortcutBinding>) -> (String, String) {
    let (first, second) = factory_combinations_on(crate::settings::system_platform());
    let of = |id: &str, factory: &str| {
        bindings
            .get(id)
            .map(|binding| binding.current_binding.trim().to_string())
            .filter(|keys| !keys.is_empty())
            .unwrap_or_else(|| factory.to_string())
    };
    (
        of(LEGACY_START_BINDINGS[0], first),
        of(LEGACY_START_BINDINGS[1], second),
    )
}

/// The start and hold shortcuts a layer of an older store gets (the table
/// of the implementation note): its start shortcuts K1 and K2 (`bindings`)
/// with their hold ends H1 and H2 (`holds`), by `activation`:
///
/// | before | start shortcuts | hold shortcuts |
/// |---|---|---|
/// | Auto | K1, K2 | K1 with H1, K2 with H2 |
/// | Hold | none | K1 with H1, K2 with H2 |
/// | Tap | K1, K2 | none |
///
/// K2 becomes a start shortcut only where it was taken (`second_taken`:
/// post-processing was reachable, Handy's rule), so the update takes
/// nobody a combination they had.
pub fn from_old(
    bindings: &HashMap<String, ShortcutBinding>,
    activation: OldActivation,
    holds: &[OldHold; 2],
    second_taken: bool,
) -> (Vec<StartKey>, Vec<EndKey>) {
    let (first, second) = legacy_combinations(bindings);
    let has_second = !second.is_empty() && !crate::key_sides::same_press(&first, &second);
    let mut start_keys = Vec::new();
    if activation != OldActivation::PushToTalk {
        start_keys.push(StartKey {
            id: FACTORY_START_ID.to_string(),
            shortcut: first.clone(),
        });
        if has_second && second_taken {
            start_keys.push(StartKey {
                id: SECOND_START_ID.to_string(),
                shortcut: second.clone(),
            });
        }
    }
    let mut hold_keys = Vec::new();
    if activation != OldActivation::Toggle {
        let hold = |id: &str, shortcut: &str, old: &OldHold| EndKey {
            id: id.to_string(),
            name: String::new(),
            shortcut: shortcut.to_string(),
            append_text: old.append_text.clone(),
            send_context: old.send_context,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        };
        hold_keys.push(hold(HOLD_DIRECT_ID, &first, &holds[0]));
        if has_second {
            hold_keys.push(hold(HOLD_POST_ID, &second, &holds[1]));
        }
    }
    (start_keys, hold_keys)
}

/// Whether stored values (a layer's) are from before start shortcuts.
fn lacks_start_keys(stored: Option<&serde_json::Value>) -> bool {
    stored.is_none_or(|values| values.get("start_keys").is_none())
}

/// The step to start and hold shortcuts (2026-11-26) for a store from
/// before them (`stored` is its JSON), after the end shortcuts' steps
/// (`end_keys::migrate_on`), which give each layer's hold ends
/// (`flat_holds`, `default_holds`):
/// - the flat values and the defaults get theirs by [`from_old`];
/// - every profile from before them follows the defaults: what it had of
///   its own there goes (user, 2026-11-26: migration may stay cheap), with
///   a log line;
/// - the old start bindings go everywhere, also from a profile's own
///   entries, and a profile's own names of fields that are gone.
///
/// `reachable` is whether post-processing was reachable before. Returns
/// whether anything changed; a second run changes nothing.
pub fn migrate(
    settings: &mut AppSettings,
    stored: &serde_json::Value,
    reachable: bool,
    flat_holds: &[OldHold; 2],
    default_holds: Option<&[OldHold; 2]>,
) -> bool {
    let mut changed = false;
    let flat_before = lacks_start_keys(Some(stored));
    if flat_before {
        let (start_keys, hold_keys) = from_old(
            &settings.bindings,
            OldActivation::stored_in(Some(stored)),
            flat_holds,
            reachable,
        );
        settings.start_keys = start_keys;
        settings.hold_keys = hold_keys;
        log::info!("Start and hold shortcuts take over the start shortcuts and their hold ends");
        changed = true;
    }
    let stored_defaults = stored
        .get("default_values")
        .filter(|values| !values.is_null());
    if let (Some(defaults), Some(holds)) = (settings.default_values.as_mut(), default_holds) {
        if lacks_start_keys(stored_defaults) {
            let (start_keys, hold_keys) = from_old(
                &defaults.bindings,
                OldActivation::stored_in(stored_defaults),
                holds,
                reachable,
            );
            defaults.start_keys = start_keys;
            defaults.hold_keys = hold_keys;
            changed = true;
        }
    }
    // The profiles follow the defaults (without them, the flat values).
    let (start_keys, hold_keys) = match &settings.default_values {
        Some(defaults) => (defaults.start_keys.clone(), defaults.hold_keys.clone()),
        None => (settings.start_keys.clone(), settings.hold_keys.clone()),
    };
    let stored_profiles = stored
        .get("profiles")
        .and_then(|profiles| profiles.as_array());
    for profile in settings.profiles.iter_mut() {
        let stored_values = stored_profiles
            .and_then(|profiles| {
                profiles.iter().find(|stored| {
                    stored.get("id").and_then(|id| id.as_str()) == Some(profile.id.as_str())
                })
            })
            .and_then(|stored| stored.get("values"));
        if !lacks_start_keys(stored_values) {
            continue;
        }
        let legacy_entry = profile.own_entries.get("bindings").is_some_and(|entries| {
            LEGACY_START_BINDINGS
                .iter()
                .any(|id| entries.own.contains(*id) || entries.off.contains(*id))
        });
        if legacy_entry
            || profile.own.contains("shortcut_activation")
            || profile.own.contains("hold_ends")
        {
            log::info!(
                "Profile '{}' had start shortcuts of its own; it follows the defaults' start and hold shortcuts now",
                profile.id
            );
        }
        profile.values.start_keys = start_keys.clone();
        profile.values.hold_keys = hold_keys.clone();
        profile.own_entries.remove("start_keys");
        profile.own_entries.remove("hold_keys");
        changed = true;
    }
    // With defaults, the flat values are what is in use: the defaults', or
    // a profile's, which follows them.
    if flat_before && settings.default_values.is_some() {
        settings.start_keys = start_keys;
        settings.hold_keys = hold_keys;
    }
    changed |= drop_legacy(settings);
    changed
}

/// The old start bindings out of `bindings`; whether one was there.
pub fn drop_legacy_bindings(bindings: &mut HashMap<String, ShortcutBinding>) -> bool {
    let mut dropped = false;
    for id in LEGACY_START_BINDINGS {
        dropped |= bindings.remove(id).is_some();
    }
    dropped
}

/// The old start bindings out of every layer and every profile's own
/// entries, and a profile's own names of fields that are gone
/// (`shortcut_activation`, `hold_ends`). Returns whether anything changed.
fn drop_legacy(settings: &mut AppSettings) -> bool {
    let mut changed = drop_legacy_bindings(&mut settings.bindings);
    if let Some(defaults) = settings.default_values.as_mut() {
        changed |= drop_legacy_bindings(&mut defaults.bindings);
    }
    let known = crate::profiles::value_names();
    for profile in settings.profiles.iter_mut() {
        changed |= drop_legacy_bindings(&mut profile.values.bindings);
        if let Some(entries) = profile.own_entries.get_mut("bindings") {
            for id in LEGACY_START_BINDINGS {
                changed |= entries.own.remove(id);
                changed |= entries.off.remove(id);
            }
            if entries.is_empty() {
                profile.own_entries.remove("bindings");
            }
        }
        let before = profile.own.len();
        profile.own.retain(|field| known.contains(field));
        changed |= profile.own.len() != before;
    }
    changed
}

#[cfg(test)]
mod tests;
