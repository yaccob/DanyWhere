//! DanyWhere: end shortcuts (idea 3; user, 2026-11-19, rethought
//! 2026-11-22 and 2026-11-26).
//!
//! A recording ends with one of the end shortcuts, a free list
//! (`ProfileValues::end_keys`) in which no entry is distinguished. Each has
//! a key combination of its own, which DanyWhere registers only while a
//! recording runs, like Escape (`shortcut::profile_sync`), and says what
//! follows: what is appended (the "Append" syntax of `append_text`),
//! whether a post-processing gets earlier dictations as context, and, with
//! its box "Post-process", that it asks for post-processing (user,
//! 2026-12-06; between variant b of 2026-11-26 and then only an instruction
//! shortcut asked). The profile's mode decides
//! (`dictation_snapshot::wants_post_processing`). Every entry keeps its
//! `id`, so the profiles can share entries one by one. Its name is free;
//! empty means it has none of its own and is shown by its combination.
//!
//! Start and hold shortcuts are lists of their own (`start_keys`). An end
//! may have exactly a start or hold shortcut's combination: pressing that
//! one during a recording is then a press of that end. A hold shortcut has
//! an end shortcut's form; releasing it ends with its own values
//! ([`EndChoice::Held`]).
//!
//! Out of the box (since 2026-12-16) every system has one end, on the
//! start combination, with the box "Post-process": tapped on and pressed
//! again a recording is post-processed, held it inserts at once
//! ([`factory_end_keys_on`]). Until then macOS had six ends, named by what
//! they do, and Windows and Linux `plain` (and Windows `post_process`)
//! ([`variant_b_end_keys_on`]); a store keeps what it has. The first read of
//! an older store carries over what it had ([`migrate`]).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{self, AppSettings, ShortcutBinding};
use crate::start_keys::{OldHold, LEGACY_START_BINDINGS};

/// The end with the start combination on Windows and Linux out of the box.
pub const PLAIN_ID: &str = "plain";
/// The end with the second factory combination (⇧) on Windows and Linux
/// out of the box; it post-processed until variant b, hence its id.
pub const POST_PROCESS_ID: &str = "post_process";
/// A new installation's one end (since 2026-12-16), on the start
/// combination: pressed again, the recording is post-processed.
pub const PRESS_ID: &str = "press";
/// The prefix of an end shortcut's binding id while it is registered.
pub const BINDING_PREFIX: &str = "end_key:";
/// The prefix of the id an end by holding took in History up to
/// 2026-11-26 (`held:<start binding>`).
const LEGACY_HELD_PREFIX: &str = "held:";

/// One end shortcut. A field a stored entry lacks takes its value from
/// [`EndKey::default`]: an entry from before the collected context's box
/// sends it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(default)]
pub struct EndKey {
    /// Stable, so profiles can share the entry.
    pub id: String,
    /// Its name of its own; empty: none, it is shown by its combination.
    pub name: String,
    /// The key combination that ends a recording this way; every end has one.
    pub shortcut: String,
    /// What is appended, in the "Append" syntax (`append_text`).
    pub append_text: String,
    /// Whether post-processing, when it runs, gets earlier dictations as
    /// context. (A stored box "Post-process" of before variant b is ignored.)
    pub send_context: bool,
    /// The box "Post-process" (user, 2026-12-06, question 1 (a) of sidecar
    /// qa 2026-12-06_0545): a dictation that ends with this end or hold
    /// shortcut post-processes where its profile's mode is "On Request"
    /// (`settings::PostProcessMode::WithInstructionKey`); "Never" and
    /// "Always" decide alone (`dictation_snapshot::wants_post_processing`).
    /// Off out of the box. An instruction shortcut needs none: it always
    /// asks. Deliberately not `post_process`: stores written before variant
    /// b (2026-11-26) and never rewritten still hold that box, some of it
    /// set, and it must not come back to life.
    pub post_processes: bool,
    /// The prompt of the library this end post-processes with, by its id;
    /// empty: the profile's prompts alone (user, 2026-12-11, questions
    /// 271 a and 272 a). It goes along with the box above: where the
    /// dictation post-processes, its text takes the place of a spoken
    /// instruction, beside the profile's prompts, and wins where they
    /// disagree (`end_steps::request_instruction`). A prompt deleted from
    /// the library since is skipped.
    pub prompt_id: String,
    /// Whether the collected context (`context_collection`) goes along
    /// with a dictation that ends with this end, hold or instruction
    /// shortcut, where it post-processes; independent of `send_context`,
    /// which says it of earlier dictations and the selection. On out of
    /// the box, also for an entry stored or exported before it.
    pub send_collected_context: bool,
}

impl Default for EndKey {
    /// Empty, the boxes off but the collected context's, which is on.
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            shortcut: String::new(),
            append_text: String::new(),
            send_context: false,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        }
    }
}

/// The two ends Windows and Linux start with, `plain` and `post_process`,
/// on combinations `keys`, with `append_text` and `send_context`.
pub fn builtin_for_keys(keys: (&str, &str), append_text: &str, send_context: bool) -> Vec<EndKey> {
    [(PLAIN_ID, keys.0), (POST_PROCESS_ID, keys.1)]
        .into_iter()
        .map(|(id, shortcut)| EndKey {
            id: id.to_string(),
            name: String::new(),
            shortcut: shortcut.to_string(),
            append_text: append_text.to_string(),
            send_context,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        })
        .collect()
}

/// This system's factory combinations.
fn factory_keys() -> (&'static str, &'static str) {
    crate::start_keys::factory_combinations_on(crate::settings::system_platform())
}

/// [`builtin_for_keys`] with this system's factory combinations (tests).
#[cfg(any(test, feature = "test-support"))]
pub fn builtin(append_text: &str, send_context: bool) -> Vec<EndKey> {
    builtin_for_keys(factory_keys(), append_text, send_context)
}

/// This system's two hold shortcuts of variant b (a new installation's
/// until 2026-12-16) with `append_text` and `send_context` (tests).
#[cfg(any(test, feature = "test-support"))]
pub fn builtin_hold_keys(append_text: &str, send_context: bool) -> Vec<EndKey> {
    crate::start_keys::variant_b_hold_keys_on(crate::settings::system_platform())
        .into_iter()
        .map(|hold| EndKey {
            append_text: append_text.to_string(),
            send_context,
            ..hold
        })
        .collect()
}

/// Test fixtures elsewhere: `settings` with the two built-in ends and hold
/// shortcuts without text or context, the factory ones before 2026-11-24
/// and still on Windows and Linux. The dictation tests are written against
/// them (two ends, `plain` and `post_process`), whatever this system's
/// factory ends are.
#[cfg(any(test, feature = "test-support"))]
pub fn with_builtin_ends(mut settings: AppSettings) -> AppSettings {
    settings.end_keys = builtin("", false);
    settings.hold_keys = builtin_hold_keys("", false);
    settings
}

/// [`with_builtin_ends`] with two ends that each have an exit in the
/// workflow on every system, for the tests that tell one end from the other
/// by it ([`with_two_ends_on`]).
#[cfg(any(test, feature = "test-support"))]
pub fn with_two_ends(settings: AppSettings) -> AppSettings {
    with_two_ends_on(settings, crate::settings::system_platform())
}

/// `settings` with the ends `plain` and `post_process` and the two hold
/// shortcuts on the factory combinations of `platform`, all without text or
/// context. The second end has a name, so it is an end of one's own, which
/// keeps its combination, and no instruction shortcut lies on it, as a read
/// of the settings leaves such a layer ([`linux_instruction_step`]).
/// Without a name it is the second of Linux' two factory ends of before:
/// the instruction shortcut has its combination there, so no press ends a
/// recording by it, and a read drops it.
#[cfg(any(test, feature = "test-support"))]
pub fn with_two_ends_on(mut settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let keys = crate::start_keys::factory_combinations_on(platform);
    settings.end_keys = builtin_for_keys(keys, "", false);
    settings.end_keys[1].name = "Second".to_string();
    settings.hold_keys = crate::start_keys::variant_b_hold_keys_on(platform)
        .into_iter()
        .map(|hold| EndKey {
            append_text: String::new(),
            send_context: false,
            ..hold
        })
        .collect();
    let ends = &settings.end_keys;
    settings.instruction_keys.retain(|key| {
        !ends
            .iter()
            .any(|end| crate::key_sides::same_press(&end.shortcut, &key.shortcut))
    });
    settings
}

/// `settings` with this system's end and hold shortcuts of variant b, as
/// an installation from before 2026-12-16 that never changed them holds
/// them, the ends named in its language (tests).
#[cfg(any(test, feature = "test-support"))]
pub fn with_variant_b_keys(mut settings: AppSettings) -> AppSettings {
    let platform = crate::settings::system_platform();
    settings.end_keys = variant_b_end_keys_on(
        platform,
        &FactoryEndNames::for_locale(&settings.app_language),
    );
    settings.hold_keys = crate::start_keys::variant_b_hold_keys_on(platform);
    settings
}

/// The hold ends of an older store without them, with `append_text` and
/// `send_context`.
fn builtin_holds(append_text: &str, send_context: bool) -> [OldHold; 2] {
    [(); 2].map(|()| OldHold {
        append_text: append_text.to_string(),
        send_context,
    })
}

/// A new installation's end shortcuts on this system.
pub fn default_end_keys() -> Vec<EndKey> {
    settings::get_default_settings().end_keys
}

/// What a store without end shortcuts (0.2.5 and before) reads as, the serde
/// default of the settings and of a stored profile: the two built-in ends
/// with a new installation's combinations, without text or context, as
/// before the factory ends of 2026-11-24. [`migrate`] then carries the
/// store's own values over; kept apart from the factory ends so that a store
/// with nothing to carry over still needs no write.
pub fn stored_before_end_keys() -> Vec<EndKey> {
    builtin_for_keys(factory_keys(), "", false)
}

/// The words the names of macOS's factory ends are, in one language, e.g.
/// "Absatz" (until variant b "{mode} · {effect}", e.g. "Nachbearbeitet ·
/// Absatz"). The source is `settings.endKeys.factoryNames` of the locale
/// files, which build.rs carries into the tray's strings
/// (`factory_end_name_*`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FactoryEndNames {
    pub space: String,
    pub no_space: String,
    pub paragraph: String,
    pub line: String,
    pub enter: String,
    pub shift_enter: String,
}

impl FactoryEndNames {
    /// The words in the language of `locale` (e.g. the system's `de-AT`),
    /// found as the tray finds its strings: the locale, its language, else
    /// English.
    pub fn for_locale(locale: &str) -> Self {
        let strings = crate::tray_i18n::get_tray_translations(Some(locale.to_string()));
        Self {
            space: strings.factory_end_name_space,
            no_space: strings.factory_end_name_no_space,
            paragraph: strings.factory_end_name_paragraph,
            line: strings.factory_end_name_line,
            enter: strings.factory_end_name_enter,
            shift_enter: strings.factory_end_name_shift_enter,
        }
    }
}

/// One factory end: named by what it does, with "Send Context" (it counts
/// only where the dictation post-processes; recommendation 3 i).
fn factory_end(id: &str, shortcut: &str, append_text: &str, name: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        name: name.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append_text.to_string(),
        send_context: true,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: true,
    }
}

/// macOS's factory ends of variant b, as (id, combination, Append): the six
/// direct ones of the user's twelve of 2026-11-24, with their ids, in their
/// order. Since the user's decision of 2026-11-26, 22:35, ↩ and ⇧↩ send at
/// once, without ⌥, and ⌥ keeps them from sending: ⌥↩ appends a paragraph,
/// ⌥⇧↩ a line.
const MACOS_SIX: [(&str, &str, &str); 6] = [
    ("direct_space", "ctrl+space", " "),
    ("direct_no_space", "ctrl+shift+space", ""),
    ("direct_paragraph", "option+return", r"\n\n"),
    ("direct_line", "option+shift+return", r"\n"),
    ("direct_enter", "return", "{Enter}"),
    ("direct_shift_enter", "shift+return", "{Shift+Enter}"),
];

/// The six direct ends of the twelve of 2026-11-24 as 0.5.0 shipped them,
/// as (id, combination): ↩ appended a paragraph, ⌃↩ sent. Their Append is
/// that of the end of the same id in [`MACOS_SIX`].
const MACOS_OLD_DIRECT: [(&str, &str); 6] = [
    ("direct_space", "ctrl+space"),
    ("direct_no_space", "ctrl+shift+space"),
    ("direct_paragraph", "return"),
    ("direct_line", "shift+return"),
    ("direct_enter", "ctrl+return"),
    ("direct_shift_enter", "ctrl+shift+return"),
];

/// The combinations the six had with ⌥ until variant b, which then
/// post-processed (the user's rule of 2026-11-23: "⌥ post-processes").
const MACOS_OLD_POST: [(&str, &str); 6] = [
    ("post_space", "ctrl+option+space"),
    ("post_no_space", "ctrl+option+shift+space"),
    ("post_paragraph", "option+return"),
    ("post_line", "option+shift+return"),
    ("post_enter", "ctrl+option+return"),
    ("post_shift_enter", "ctrl+option+shift+return"),
];

/// The name of the factory end `index` of [`MACOS_SIX`] in `names`.
fn six_name(names: &FactoryEndNames, index: usize) -> &str {
    [
        &names.space,
        &names.no_space,
        &names.paragraph,
        &names.line,
        &names.enter,
        &names.shift_enter,
    ][index]
}

/// A new installation's end shortcuts on `platform` (user, 2026-12-16:
/// proposal B of the simple workflows, with its roles swapped): one end on
/// the factory start combination, which post-processes, so that a
/// recording tapped on and pressed again is post-processed, while the hold
/// shortcut on the same combination inserts at once
/// ([`crate::start_keys::factory_hold_keys_on`]). What follows the text is
/// what that combination's end appended until then: a space on macOS,
/// nothing on Windows and Linux. Every other end of before is free; a store
/// keeps its own ([`variant_b_end_keys_on`] is what one that never changed
/// them holds).
pub fn factory_end_keys_on(platform: KeyPlatform) -> Vec<EndKey> {
    let (start, _) = crate::start_keys::factory_combinations_on(platform);
    let macos = platform == KeyPlatform::Macos;
    vec![EndKey {
        id: PRESS_ID.to_string(),
        name: String::new(),
        shortcut: start.to_string(),
        append_text: if macos { " " } else { "" }.to_string(),
        send_context: macos,
        post_processes: true,
        prompt_id: String::new(),
        send_collected_context: true,
    }]
}

/// The end shortcuts a new installation had on `platform` from variant b
/// (2026-11-26) until the simple workflow of 2026-12-16, which a store that
/// never changed them still holds, and to which the migrations before then
/// lead.
///
/// macOS (variant b, user, 2026-11-26; recommendation 2 i): the six ends
/// without post-processing of the user's twelve of 2026-11-24 (qa note
/// `2026-11-23_2135_endetasten-grundeinstellungen`): ⇧ picks the smaller
/// variant; ↩ sends at once, as it does when typing (⇧↩ with Shift), and ⌥
/// keeps it from sending, appending a paragraph (⌥⇧↩ a line) instead (user,
/// 2026-11-26, 22:35; until then ↩ appended a paragraph and ⌃↩ sent). Named
/// only by what they do, all with "Send Context". The post-processing ⌥
/// variants of the twelve went with the box "Post-process": an instruction
/// shortcut says it now. ⌃Space is the factory start shortcut, so its
/// second press ends with a space.
///
/// Windows keeps the two ends with the factory start and hold combinations
/// (Ctrl+Alt is AltGr there). Linux takes no end's own combination
/// (`shortcut::profile_sync`) and has its instruction shortcut on the
/// second factory combination (user, 2026-11-28), which an end may not
/// share: it keeps only the end on the start combination, which did what
/// the other does since variant b.
///
/// The macOS ends get names from `names` (user, 2026-11-24, "Variante 2"):
/// written once, in the language of a new installation, and from then on
/// names like typed ones, which follow neither a change of language nor a
/// changed end. Windows' and Linux' ends stay unnamed.
pub fn variant_b_end_keys_on(platform: KeyPlatform, names: &FactoryEndNames) -> Vec<EndKey> {
    if platform != KeyPlatform::Macos {
        let mut ends = builtin_for_keys(
            crate::start_keys::factory_combinations_on(platform),
            "",
            false,
        );
        if platform == KeyPlatform::Linux {
            ends.truncate(1);
        }
        return ends;
    }
    MACOS_SIX
        .iter()
        .enumerate()
        .map(|(index, (id, shortcut, append_text))| {
            factory_end(id, shortcut, append_text, six_name(names, index))
        })
        .collect()
}

/// macOS's twelve factory ends from 2026-11-24 until variant b, as 0.5.0's
/// stores hold them, without their names and their box "Post-process",
/// which a read drops: the six direct ones, without context, then the same
/// six with ⌥, with context.
fn old_macos_twelve() -> Vec<EndKey> {
    let append_texts = MACOS_SIX.iter().map(|(_, _, append_text)| *append_text);
    let direct =
        MACOS_OLD_DIRECT
            .iter()
            .zip(append_texts.clone())
            .map(|((id, shortcut), append_text)| EndKey {
                send_context: false,
                ..factory_end(id, shortcut, append_text, "")
            });
    let post = MACOS_OLD_POST
        .iter()
        .zip(append_texts)
        .map(|((id, shortcut), append_text)| factory_end(id, shortcut, append_text, ""));
    direct.chain(post).collect()
}

/// The step to variant b for one layer's end shortcuts on macOS: a list
/// that is still the twelve factory ends of before (but for their names)
/// becomes the six of [`variant_b_end_keys_on`], named in the language of
/// `names` (migration may stay cheap: a name of one's own goes with it); a
/// list of one's own keeps its ends, only without the box. Returns whether
/// it changed.
fn twelve_to_six(end_keys: &mut Vec<EndKey>, names: &FactoryEndNames) -> bool {
    let unnamed: Vec<EndKey> = end_keys
        .iter()
        .map(|end| EndKey {
            name: String::new(),
            ..end.clone()
        })
        .collect();
    if unnamed != old_macos_twelve() {
        return false;
    }
    log::info!("The twelve factory ends become the six of variant b");
    *end_keys = variant_b_end_keys_on(KeyPlatform::Macos, names);
    true
}

/// Without Accessibility DanyWhere can't press keys, so where its input
/// source isn't added the factory ends whose "Append" presses one go
/// ([`follow_input_method_on`]); the others stay in their order. A list that
/// isn't this system's factory list of variant b (a new installation's
/// since 2026-12-16 presses no key) is
/// the user's and stays as it is; the names don't count, as they are
/// written in the language of the first start and a name changes nothing an
/// end does. Returns whether any went.
pub fn drop_factory_key_presses(end_keys: &mut Vec<EndKey>) -> bool {
    follow_input_method_on(
        crate::settings::system_platform(),
        end_keys,
        false,
        &FactoryEndNames::default(),
    )
}

/// The end shortcuts of `settings` as they follow the input source
/// ([`follow_input_method_on`], named in the app's language); `None` where
/// they stay as they are. They stay too while a person's changed workflow
/// applies, or a profile not in use or the defaults hold one, which the
/// lists can't say (`workflow::stored`): a change of the lists, which the
/// other layers follow entry by entry, would put theirs in its place, and
/// its ends are the person's.
pub fn following_input_method(
    settings: &AppSettings,
    input_method_added: bool,
    platform: KeyPlatform,
) -> Option<Vec<EndKey>> {
    let changed = settings
        .workflow
        .iter()
        .chain(
            settings
                .default_values
                .iter()
                .flat_map(|values| &values.workflow),
        )
        .chain(
            settings
                .profiles
                .iter()
                .flat_map(|profile| &profile.values.workflow),
        )
        .any(|workflow| !crate::workflow::stored::lossless(workflow));
    if changed {
        return None;
    }
    let names = FactoryEndNames::for_locale(&settings.app_language);
    let mut ends = settings.end_keys.clone();
    follow_input_method_on(platform, &mut ends, input_method_added, &names).then_some(ends)
}

/// Without Accessibility, the factory ends that press a key follow
/// DanyWhere's input source: where it is added, its input method lets an
/// end's own key through after the text (`input_method_catch`), so ↩ with
/// `{Enter}` and ⇧↩ with `{Shift+Enter}` send as with Accessibility and
/// stay; where it isn't, they go ([`drop_factory_key_presses`]). The
/// source added later brings them back into their place, named in `names`
/// (the four that stayed keep their names), and removed again they go
/// again. Only `platform`'s factory list of variant b follows, whole or
/// without those ends; any other list is the user's. Returns whether the
/// list changed.
pub fn follow_input_method_on(
    platform: KeyPlatform,
    end_keys: &mut Vec<EndKey>,
    input_method_added: bool,
    names: &FactoryEndNames,
) -> bool {
    let presses_no_key = |end: &EndKey| {
        crate::append_text::for_value(&end.append_text)
            .keys
            .is_empty()
    };
    let unnamed = |ends: &[EndKey]| -> Vec<EndKey> {
        ends.iter()
            .map(|end| EndKey {
                name: String::new(),
                ..end.clone()
            })
            .collect()
    };
    let variant_b = variant_b_end_keys_on(platform, names);
    let without: Vec<EndKey> = variant_b
        .iter()
        .filter(|end| presses_no_key(end))
        .cloned()
        .collect();
    if without.len() == variant_b.len() {
        return false;
    }
    if !input_method_added {
        if unnamed(end_keys) != unnamed(&variant_b) {
            return false;
        }
        end_keys.retain(|end| presses_no_key(end));
        return true;
    }
    if unnamed(end_keys) != unnamed(&without) {
        return false;
    }
    let kept: Vec<(String, String)> = end_keys
        .iter()
        .map(|end| (end.id.clone(), end.name.clone()))
        .collect();
    *end_keys = variant_b
        .into_iter()
        .map(|mut end| {
            if let Some((_, name)) = kept.iter().find(|(id, _)| *id == end.id) {
                end.name = name.clone();
            }
            end
        })
        .collect();
    true
}

/// How a recording ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndChoice {
    /// With the end shortcut of this id: pressed, or a start or hold
    /// shortcut with exactly its combination was.
    Key(String),
    /// With the values of the hold shortcut of this id: it was held and
    /// released (in History `hold:<id>`).
    Held(String),
    /// As a press of the start shortcut of this id would: with the end
    /// shortcut of its combination, else the hold shortcut of its
    /// combination, else the profile's first end shortcut. For the
    /// services, remote control and Handy's `stop`, which must always end.
    Start(String),
    /// Inserting the text and nothing after it (user, 2026-12-15, questions
    /// 389 and 391): the way out while another app holds the keys, by a start
    /// shortcut's press (`key_lock::way_out`) or the overlay's button. A
    /// Return of the entry's own could send a message unasked. What happens
    /// to the text before it goes in is the first end shortcut's in a
    /// workflow a person changed, without a box of one a hold shortcut's
    /// (`workflow::stored::end_steps`); in one the lists make the profile's
    /// mode decides whether it is post-processed.
    InsertOnly,
    /// Inserting the text as it was spoken and nothing after it, whatever the
    /// profile and its workflow say (user, 2026-12-27): "Insert" while a
    /// recording runs in a circle no key leads out of with its text
    /// (`workflow::without_end`). No drawn end says that a language model is
    /// asked, so none is: neither to post-process nor to check the names. It
    /// is saved as every dictation, so History can post-process it.
    AsSpoken,
    /// With the values of the instruction shortcut of this id: it was held
    /// and released (in History `instruction:<id>`), after the recording
    /// went on to a spoken instruction (`instruction_keys`).
    Instruction(String),
    /// By the box a person drew in the workflow that says itself what its end
    /// does and is like no other: the exit of this id. No entry of the lists
    /// has its values, its steps say all of it
    /// (`workflow::stored::end_steps`); in History `box:<id>`.
    OfBox(String),
    /// As the inner choice, after an instruction shortcut was pressed
    /// without a spoken instruction: remote control's and the service's
    /// post-processing toggle (`start_keys::remote_toggle`). The dictation
    /// post-processes unless its profile never does.
    AfterInstructionKey(Box<EndChoice>),
    /// As the inner choice, [`EndChoice::Start`] or [`EndChoice::Held`],
    /// though no key ends it and no command from outside: "Copy Last
    /// Transcript" during a recording and the services that end one
    /// ([`EndChoice::by_no_key`]). Its entry is the inner one's; in a
    /// workflow a person changed no exit stands for it, so what happens to
    /// its text before it goes where it goes is what a key's exit says
    /// (`workflow::stored::end_steps`).
    ByNoKey(Box<EndChoice>),
}

impl EndChoice {
    /// Whether an instruction shortcut came before this end, so the
    /// dictation post-processes unless its profile never does
    /// (`dictation_snapshot::wants_post_processing`).
    pub fn after_instruction_key(&self) -> bool {
        matches!(self, Self::Instruction(_) | Self::AfterInstructionKey(_))
    }

    /// This end, after an instruction shortcut: unchanged when one came
    /// before it already.
    pub fn with_instruction_key(self) -> EndChoice {
        if self.after_instruction_key() {
            self
        } else {
            Self::AfterInstructionKey(Box::new(self))
        }
    }

    /// This end where neither a key nor a command from outside made it: a
    /// press or a release only said, as [`EndChoice::ByNoKey`]; one that
    /// says itself what it does (inserting only, with post-processing) stays
    /// as it is.
    pub fn by_no_key(self) -> EndChoice {
        match self {
            Self::Start(_) | Self::Held(_) => Self::ByNoKey(Box::new(self)),
            _ => self,
        }
    }
}

/// The id the end of [`EndChoice::InsertOnly`] takes in History.
pub const INSERT_ONLY_ID: &str = "insert_only";

/// The id the end of [`EndChoice::AsSpoken`] takes in History.
pub const AS_SPOKEN_ID: &str = "as_spoken";

/// The end that inserts the text as it was spoken.
fn as_spoken() -> EndKey {
    EndKey {
        id: AS_SPOKEN_ID.to_string(),
        ..Default::default()
    }
}

/// What the id of the end of [`EndChoice::OfBox`] begins with in History.
pub const OF_BOX_PREFIX: &str = "box:";

/// The end of the box `exit`, with its key where the workflow of `values`
/// has it: what the box doesn't say itself, nothing does.
fn of_box(values: &ProfileValues, exit: &str) -> EndKey {
    EndKey {
        id: format!("{OF_BOX_PREFIX}{exit}"),
        shortcut: crate::workflow::edit::own_end::key_of(values, exit).unwrap_or_default(),
        ..Default::default()
    }
}

/// The end that only inserts, in `values`: the collected context stays
/// behind where the profile's first end shortcut leaves it.
fn insert_only(values: &ProfileValues) -> EndKey {
    let first = values.end_keys.first();
    EndKey {
        id: INSERT_ONLY_ID.to_string(),
        send_collected_context: first.is_none_or(|end| end.send_collected_context),
        ..Default::default()
    }
}

/// The end shortcut `id` in `values`.
fn find<'a>(values: &'a ProfileValues, id: &str) -> Option<&'a EndKey> {
    values.end_keys.iter().find(|end| end.id == id)
}

/// The end of hold shortcut `hold_id` in `values`: its values, under its
/// History id (`hold:<id>`).
pub fn hold_end(values: &ProfileValues, hold_id: &str) -> Option<EndKey> {
    values
        .hold_keys
        .iter()
        .find(|hold| hold.id == hold_id)
        .map(|hold| EndKey {
            id: format!("{}{}", crate::start_keys::HOLD_END_PREFIX, hold.id),
            ..hold.clone()
        })
}

/// The profile's first end shortcut; a list never is empty (`validate`).
fn first_end(values: &ProfileValues) -> EndKey {
    values.end_keys.first().cloned().unwrap_or_else(|| {
        log::warn!("A profile without end shortcuts; ending without one");
        EndKey::default()
    })
}

/// The end shortcut with exactly combination `keys` in `values`
/// (`key_sides::identical_press`): one that fires on fewer or more presses
/// is another combination.
pub fn end_with_combination<'a>(values: &'a ProfileValues, keys: &str) -> Option<&'a EndKey> {
    if keys.trim().is_empty() {
        return None;
    }
    values
        .end_keys
        .iter()
        .find(|end| crate::key_sides::identical_press(&end.shortcut, keys))
}

/// [`EndChoice::Start`]: the end of the start shortcut's combination, else
/// the hold shortcut of its combination, else the first end.
fn as_start(values: &ProfileValues, start_id: &str) -> EndKey {
    let Some(key) = values.start_keys.iter().find(|key| key.id == start_id) else {
        // A start a person added on the page "Workflow" is no entry: it ends
        // as the first start shortcut, which its signs say too
        // ([`expected_end`]).
        if crate::workflow::decide::is_exit_binding(start_id) {
            return fallback_end(values);
        }
        return first_end(values);
    };
    end_with_combination(values, &key.shortcut)
        .cloned()
        .or_else(|| {
            values
                .hold_keys
                .iter()
                .find(|hold| crate::key_sides::identical_press(&hold.shortcut, &key.shortcut))
                .and_then(|hold| hold_end(values, &hold.id))
        })
        .unwrap_or_else(|| first_end(values))
}

/// How a recording registered as `binding_id` ends as a press of its key:
/// a start shortcut's as [`EndChoice::Start`], a hold shortcut's with its
/// values, anything else as [`fallback_end`].
fn as_press(values: &ProfileValues, binding_id: &str) -> EndKey {
    if let Some(id) = crate::start_keys::start_id_of(binding_id) {
        return as_start(values, id);
    }
    crate::start_keys::hold_id_of(binding_id)
        .and_then(|id| hold_end(values, id))
        .unwrap_or_else(|| fallback_end(values))
}

/// How letting go of the start shortcut registered as `binding_id` ends a
/// recording: with the hold shortcut of its combination.
fn as_release(values: &ProfileValues, binding_id: &str) -> Option<EndKey> {
    let id = crate::start_keys::start_id_of(binding_id)?;
    let keys = &values.start_keys.iter().find(|key| key.id == id)?.shortcut;
    let mut holds = values.hold_keys.iter();
    let hold = holds.find(|hold| crate::key_sides::identical_press(&hold.shortcut, keys))?;
    hold_end(values, &hold.id)
}

/// The end a dictation with `values`, started with `recording_binding`,
/// ends with by `choice`. A pressed end shortcut or a held instruction
/// shortcut the profile doesn't have (it changed meanwhile) ends as a press
/// of the recording's key, a hold shortcut it doesn't have as
/// letting go of that key does, else as [`fallback_end`].
pub fn resolve(values: &ProfileValues, choice: &EndChoice, recording_binding: &str) -> EndKey {
    match choice {
        EndChoice::Key(id) => find(values, id).cloned().unwrap_or_else(|| {
            log::warn!("End shortcut '{id}' not in the profile; ending as its key's press");
            as_press(values, recording_binding)
        }),
        EndChoice::Held(id) => hold_end(values, id).unwrap_or_else(|| {
            log::warn!("Hold shortcut '{id}' not in the profile; ending as its key let go of");
            as_release(values, recording_binding).unwrap_or_else(|| fallback_end(values))
        }),
        EndChoice::Start(id) => as_start(values, id),
        EndChoice::InsertOnly => insert_only(values),
        EndChoice::AsSpoken => as_spoken(),
        EndChoice::OfBox(exit) => of_box(values, exit),
        EndChoice::Instruction(id) => crate::instruction_keys::instruction_end(values, id)
            .unwrap_or_else(|| {
                log::warn!(
                    "Instruction shortcut '{id}' not in the profile; ending as its key's press"
                );
                as_press(values, recording_binding)
            }),
        EndChoice::AfterInstructionKey(inner) | EndChoice::ByNoKey(inner) => {
            resolve(values, inner, recording_binding)
        }
    }
}

/// The end of id `id` in `values`: an end shortcut, a hold shortcut's end
/// by its History id (`hold:<id>`), a held instruction shortcut's
/// (`instruction:<id>`), a box's of its own (`box:<id>`) where the workflow of
/// `values` has it, or an end that only inserts; one of before hold shortcuts (`held:transcribe`,
/// `held:transcribe_with_post_process`) is the first, or the second, hold
/// shortcut, where the start shortcuts' hold ends went
/// (`start_keys::from_old`). For redoing a dictation for another profile
/// (`profile_redo`).
pub fn find_end(values: &ProfileValues, id: &str) -> Option<EndKey> {
    if id == INSERT_ONLY_ID {
        return Some(insert_only(values));
    }
    if id == AS_SPOKEN_ID {
        return Some(as_spoken());
    }
    if let Some(exit) = id.strip_prefix(OF_BOX_PREFIX) {
        return crate::workflow::edit::own_end::is_in(values, exit).then(|| of_box(values, exit));
    }
    if let Some(hold) = id.strip_prefix(crate::start_keys::HOLD_END_PREFIX) {
        return hold_end(values, hold);
    }
    if let Some(key) = id.strip_prefix(crate::instruction_keys::END_PREFIX) {
        return crate::instruction_keys::instruction_end(values, key);
    }
    if let Some(binding) = id.strip_prefix(LEGACY_HELD_PREFIX) {
        let index = LEGACY_START_BINDINGS
            .iter()
            .position(|legacy| *legacy == binding)?;
        return values
            .hold_keys
            .get(index)
            .and_then(|hold| hold_end(values, &hold.id));
    }
    find(values, id).cloned()
}

/// The end a dictation took, as `values` have it now, on whatever key: that of
/// the id `id` ([`find_end`]), which an entry of the lists keeps for good. A box's
/// own has only a number, which another box may have in another profile or since
/// then: it is that one by `keys`, the key the dictation ended by, or by `taken`,
/// what it did (`workflow::edit::own_end::is`). That one is found only in `values`
/// that hold the workflow they follow (`workflow::stored::followed`). It names
/// `keys` where it still lies on them ([`pressed_as`]).
pub fn find_end_taken(
    values: &ProfileValues,
    id: &str,
    keys: &str,
    taken: Option<&crate::workflow::stored::TakenExit>,
) -> Option<EndKey> {
    let its = |exit| crate::workflow::edit::own_end::is(values, exit, keys, taken);
    let there = find_end(values, id);
    let there = there.filter(|_| id.strip_prefix(OF_BOX_PREFIX).is_none_or(its))?;
    Some(pressed_as(values, there, keys))
}

/// `end` of `values`, as in [`find_end_taken`], with `keys` for its combination where
/// they are among those the workflow has for it. Any other says nothing: a
/// command's name, or a key that was typed.
pub fn pressed_as(values: &ProfileValues, mut end: EndKey, keys: &str) -> EndKey {
    let choice = choice_of_id(values, &end.id);
    if crate::workflow::edit::own_end::is_on(values, &choice, keys) {
        end.shortcut = keys.to_string();
    }
    end
}

/// The choice a dictation whose History entry keeps the end `id`
/// ([`find_end`]) ended by, as far as the id says it: a start shortcut's
/// press or a command that ended it by that end reads as the end itself.
pub fn choice_of_id(values: &ProfileValues, id: &str) -> EndChoice {
    if id == INSERT_ONLY_ID {
        return EndChoice::InsertOnly;
    }
    if id == AS_SPOKEN_ID {
        return EndChoice::AsSpoken;
    }
    if let Some(exit) = id.strip_prefix(OF_BOX_PREFIX) {
        return EndChoice::OfBox(exit.to_string());
    }
    if let Some(hold) = id.strip_prefix(crate::start_keys::HOLD_END_PREFIX) {
        return EndChoice::Held(hold.to_string());
    }
    if let Some(key) = id.strip_prefix(crate::instruction_keys::END_PREFIX) {
        return EndChoice::Instruction(key.to_string());
    }
    if id.starts_with(LEGACY_HELD_PREFIX) {
        if let Some(end) = find_end(values, id) {
            return choice_of_id(values, &end.id);
        }
    }
    EndChoice::Key(id.to_string())
}

/// The end a text gets that no end chose ("Paste Last Transcript", "Insert
/// Last Dictation" and "Copy Last Transcript" outside a dictation, before
/// DanyWhere knows how the last one ended): as a press of the first start
/// shortcut; without one as the first hold shortcut; else the first end.
pub fn fallback_end(values: &ProfileValues) -> EndKey {
    if let Some(start) = values.start_keys.first() {
        return as_start(values, &start.id);
    }
    values
        .hold_keys
        .first()
        .and_then(|hold| hold_end(values, &hold.id))
        .unwrap_or_else(|| first_end(values))
}

/// The end a recording started with `binding_id` is expected to take, for
/// what shows and loads at its start: as a press of its key would end it
/// (a hold shortcut's own values).
pub fn expected_end(values: &ProfileValues, binding_id: &str) -> EndKey {
    as_press(values, binding_id)
}

/// The binding id end shortcut `end_id` is registered under.
pub fn binding_id(end_id: &str) -> String {
    format!("{BINDING_PREFIX}{end_id}")
}

/// What follows an end or instruction shortcut's binding id in the binding
/// of a box a person drew for it in the workflow on another key than its
/// own (`end_key:<id>#box:<exit>`). Ids never hold it.
pub(crate) const BOX_MARKER: &str = "#box:";

/// The binding id of the box `exit_id` a person drew for `end` on a key of
/// its own, beside the end shortcut's own binding
/// (`workflow::registration::recording_bindings_of`). An end no end shortcut
/// stands for (a hold shortcut's release) has no shortcut's id in it.
pub fn binding_id_of_box(end: &EndChoice, exit_id: &str) -> String {
    let end_id = match end {
        EndChoice::Key(end_id) => end_id.as_str(),
        _ => "",
    };
    format!("{BINDING_PREFIX}{end_id}{BOX_MARKER}{exit_id}")
}

/// The end shortcut a registered binding id stands for: its own binding
/// (`end_key:<id>`) or that of a box on another key
/// ([`binding_id_of_box`]), empty where no end shortcut stands for its end.
pub fn end_id_of(binding_id: &str) -> Option<&str> {
    let id = binding_id.strip_prefix(BINDING_PREFIX)?;
    Some(id.split_once(BOX_MARKER).map_or(id, |(id, _)| id))
}

/// The end shortcuts of `end_keys` that have a key combination, as bindings
/// to register while a recording runs.
pub fn bindings_to_register(end_keys: &[EndKey]) -> Vec<ShortcutBinding> {
    end_keys
        .iter()
        .filter(|end| !end.shortcut.trim().is_empty())
        .map(|end| ShortcutBinding {
            id: binding_id(&end.id),
            name: end.name.clone(),
            description: String::new(),
            default_binding: end.shortcut.trim().to_string(),
            current_binding: end.shortcut.trim().to_string(),
        })
        .collect()
}

/// Checks a list of end shortcuts: at least one, ids present and unique, a
/// key combination for every entry, none twice (two that one press fires
/// both count as the same, `key_sides::same_press`). A name is optional.
pub fn validate(end_keys: &[EndKey]) -> Result<(), String> {
    if end_keys.is_empty() {
        return Err("end-key-last".to_string());
    }
    let mut ids = std::collections::HashSet::new();
    let mut shortcuts: Vec<&str> = Vec::new();
    for end in end_keys {
        if end.id.trim().is_empty() {
            return Err("An end shortcut needs an id".to_string());
        }
        if !ids.insert(end.id.as_str()) {
            return Err(format!("End shortcut id '{}' twice", end.id));
        }
        let shortcut = end.shortcut.trim();
        if shortcut.is_empty() {
            return Err(format!("end-key-needs-shortcut:{}", end.id));
        }
        if shortcuts
            .iter()
            .any(|taken| crate::key_sides::same_press(taken, shortcut))
        {
            return Err(format!("end-key-shortcut-twice:{shortcut}"));
        }
        shortcuts.push(shortcut);
    }
    Ok(())
}

/// A layer that could always end a recording before a change must still
/// after it: it keeps an end shortcut. A layer that couldn't before isn't
/// held to it, so an older store never blocks a change. (Linux' rule, that
/// every start shortcut needs an end with its combination, is
/// `start_keys::still_starts`.)
pub fn still_ends(before: &ProfileValues, after: &ProfileValues) -> Result<(), String> {
    if !before.end_keys.is_empty() && after.end_keys.is_empty() {
        return Err("end-key-last".to_string());
    }
    Ok(())
}

/// [`still_ends`] for the defaults and every profile of `before` and
/// `after` (`profile_layers::commit`).
pub fn check_layers(before: &AppSettings, after: &AppSettings) -> Result<(), String> {
    still_ends(
        &crate::profiles::default_values(before),
        &crate::profiles::default_values(after),
    )?;
    for profile in &after.profiles {
        if let Some(old) = before.profiles.iter().find(|old| old.id == profile.id) {
            still_ends(&old.values, &profile.values)?;
        }
    }
    Ok(())
}

/// Run on every read of the store (`settings_value` is the stored JSON),
/// with this system's key names; see [`migrate_on`].
pub fn migrate(settings: &mut AppSettings, settings_value: &serde_json::Value) -> bool {
    migrate_on(settings, settings_value, crate::settings::system_platform())
}

/// For the settings, the defaults and every stored profile:
/// - once, a value without end shortcuts (0.2.5 and before) gets the two
///   built-in ones with the combinations of its start shortcuts, all with
///   the "Append" text (or Handy's trailing space and auto submit before
///   that) and the "Send Context" it had;
/// - once, a value with end shortcuts but no hold ends (Dev, 2026-11-19 to
///   2026-11-22) turns its default ends into hold ends ([`from_default_ends`]);
///   a profile's entry that then differs from the defaults becomes its own;
/// - a profile without shortcuts gets the flat ones (those it used);
/// - the retired shortcuts "Transcribe with Context" and "Send Context" go;
/// - once, a value from before start and hold shortcuts (2026-11-26) gets
///   them from its start shortcuts, their behavior and their hold ends
///   (`start_keys::migrate`);
/// - once, variant b (2026-11-26): the twelve factory ends of macOS become
///   the six, the factory hold shortcuts of before the new ones
///   ([`to_variant_b`]); every end's box "Post-process" went when the store
///   was read;
/// - an Append text of an end, hold or instruction shortcut with another
///   system's key names gets `platform`'s (`append_text::localize`), on
///   every read.
///
/// Returns whether anything changed, so a store with nothing to carry over
/// is never written.
pub fn migrate_on(
    settings: &mut AppSettings,
    settings_value: &serde_json::Value,
    platform: KeyPlatform,
) -> bool {
    let (auto_submit, key) = (settings.auto_submit, settings.auto_submit_key);
    // Whether the second start shortcut was taken, before anything changes.
    let reachable = crate::app_profiles::post_processing_reachable(settings);
    let mut changed = drop_retired_bindings(&mut settings.bindings);
    // The settings: the values in use.
    let (flat_changed, flat_holds) = migrate_layer(
        Some(settings_value),
        &mut settings.end_keys,
        &settings.bindings,
        settings.append_trailing_space,
        (auto_submit, key, platform),
    );
    changed |= flat_changed;
    // The defaults.
    let stored_defaults = settings_value.get("default_values");
    let mut default_holds = None;
    if let Some(defaults) = settings.default_values.as_mut() {
        changed |= drop_retired_bindings(&mut defaults.bindings);
        let (defaults_changed, holds) = migrate_layer(
            stored_defaults,
            &mut defaults.end_keys,
            &defaults.bindings,
            crate::append_text::stored_trailing_space(stored_defaults),
            (auto_submit, key, platform),
        );
        changed |= defaults_changed;
        default_holds = Some(holds);
    }

    let stored_profiles = settings_value
        .get("profiles")
        .and_then(|profiles| profiles.as_array());
    let flat_bindings = settings.bindings.clone();
    let defaults = settings.default_values.clone();
    for profile in settings.profiles.iter_mut() {
        let stored_values = stored_profiles
            .and_then(|profiles| {
                profiles.iter().find(|stored| {
                    stored.get("id").and_then(|id| id.as_str()) == Some(profile.id.as_str())
                })
            })
            .and_then(|stored| stored.get("values"));
        let lacks = |field: &str| stored_values.is_none_or(|values| values.get(field).is_none());
        // The shortcuts it used were the flat ones (contract V5); its end
        // shortcuts take their combinations.
        if lacks("bindings") && profile.values.bindings != flat_bindings {
            profile.values.bindings = flat_bindings.clone();
            changed = true;
        }
        changed |= drop_retired_bindings(&mut profile.values.bindings);
        let from_dev = !lacks("end_keys") && lacks("hold_ends") && lacks("start_keys");
        let values = &mut profile.values;
        let (profile_changed, _) = migrate_layer(
            stored_values,
            &mut values.end_keys,
            &values.bindings,
            crate::append_text::stored_trailing_space(stored_values),
            (auto_submit, key, platform),
        );
        changed |= profile_changed;
        // Its coupled entries now differ where its start shortcuts do: they
        // become its own, so the defaults don't overwrite them.
        if let (true, Some(defaults)) = (from_dev, defaults.as_ref()) {
            changed |= crate::profile_layers::own_where_different(profile, defaults, "end_keys");
        }
    }

    // DanyWhere: the start and hold shortcuts (2026-11-26).
    changed |= crate::start_keys::migrate(
        settings,
        settings_value,
        reachable,
        &flat_holds,
        default_holds.as_ref(),
    );

    // DanyWhere: variant b (2026-11-26).
    changed |= to_variant_b(settings, platform);

    // DanyWhere: Linux' instruction shortcut (2026-11-28).
    if platform == KeyPlatform::Linux {
        changed |= to_linux_instruction_key(settings, settings_value);
    }

    let ends = settings
        .end_keys
        .iter_mut()
        .chain(settings.hold_keys.iter_mut())
        .chain(settings.instruction_keys.iter_mut())
        .chain(settings.default_values.iter_mut().flat_map(|values| {
            values
                .end_keys
                .iter_mut()
                .chain(values.hold_keys.iter_mut())
                .chain(values.instruction_keys.iter_mut())
        }))
        .chain(settings.profiles.iter_mut().flat_map(|profile| {
            profile
                .values
                .end_keys
                .iter_mut()
                .chain(profile.values.hold_keys.iter_mut())
                .chain(profile.values.instruction_keys.iter_mut())
        }));
    for end in ends {
        changed |= localize_in_place(&mut end.append_text, platform);
    }
    changed
}

/// The step to variant b (user, 2026-11-26) for every layer: on macOS a
/// list of the twelve factory ends of before becomes the six, named in the
/// interface's language ([`twelve_to_six`]); factory hold shortcuts of
/// before become the new ones (`start_keys::replace_old_factory_holds`).
/// A profile whose list changed loses its own entries and switched-off ones
/// that are gone with it. Returns whether anything changed; a second run
/// changes nothing.
fn to_variant_b(settings: &mut AppSettings, platform: KeyPlatform) -> bool {
    let names = FactoryEndNames::for_locale(&settings.app_language);
    let step = |end_keys: &mut Vec<EndKey>, hold_keys: &mut Vec<EndKey>| {
        let ends = platform == KeyPlatform::Macos && twelve_to_six(end_keys, &names);
        let holds = crate::start_keys::replace_old_factory_holds(hold_keys, platform);
        (ends, holds)
    };
    let (ends, holds) = step(&mut settings.end_keys, &mut settings.hold_keys);
    let mut changed = ends || holds;
    if let Some(defaults) = settings.default_values.as_mut() {
        let (ends, holds) = step(&mut defaults.end_keys, &mut defaults.hold_keys);
        changed |= ends || holds;
    }
    let defaults = settings.default_values.clone();
    for profile in settings.profiles.iter_mut() {
        let (ends, holds) = step(&mut profile.values.end_keys, &mut profile.values.hold_keys);
        for (field, stepped) in [("end_keys", ends), ("hold_keys", holds)] {
            if stepped {
                changed = true;
                prune_own_entries(profile, defaults.as_ref(), field);
            }
        }
    }
    changed
}

/// The step to Linux' instruction shortcut (user, 2026-11-28; sidecar note
/// `2026-11-28_1405_auftrag-anweisungstaste-linux`) for every layer
/// ([`linux_instruction_step`]). A profile whose ends changed loses the own
/// entries gone with them; one that lost the factory instruction shortcut
/// to an end of its own while the defaults keep it switches it off, so the
/// defaults don't bring it back. Returns whether anything changed; a second
/// run changes nothing.
fn to_linux_instruction_key(settings: &mut AppSettings, stored: &serde_json::Value) -> bool {
    let (ends, keys) = linux_instruction_step(
        Some(stored),
        &mut settings.end_keys,
        &mut settings.instruction_keys,
    );
    let mut changed = ends || keys;
    let stored_defaults = stored.get("default_values").filter(|v| !v.is_null());
    if let Some(defaults) = settings.default_values.as_mut() {
        let (ends, keys) = linux_instruction_step(
            stored_defaults,
            &mut defaults.end_keys,
            &mut defaults.instruction_keys,
        );
        changed |= ends || keys;
    }
    let defaults = settings.default_values.clone();
    let stored_profiles = stored.get("profiles").and_then(|p| p.as_array());
    for profile in settings.profiles.iter_mut() {
        let stored_values = stored_profiles
            .and_then(|profiles| {
                profiles.iter().find(|stored| {
                    stored.get("id").and_then(|id| id.as_str()) == Some(profile.id.as_str())
                })
            })
            .and_then(|stored| stored.get("values"));
        let (ends, keys) = linux_instruction_step(
            stored_values,
            &mut profile.values.end_keys,
            &mut profile.values.instruction_keys,
        );
        if ends {
            prune_own_entries(profile, defaults.as_ref(), "end_keys");
        }
        let factory_id = crate::instruction_keys::LINUX_FACTORY_ID;
        let lost =
            |values: &ProfileValues| !values.instruction_keys.iter().any(|k| k.id == factory_id);
        if keys
            && lost(&profile.values)
            && defaults.as_ref().is_some_and(|defaults| !lost(defaults))
        {
            profile
                .own_entries
                .entry("instruction_keys".to_string())
                .or_default()
                .off
                .insert(factory_id.to_string());
        }
        changed |= ends || keys;
    }
    changed
}

/// One layer's step to Linux' instruction shortcut (`stored` its stored
/// values): a layer that stored no instruction shortcuts (0.5.1 had none)
/// gets the factory one; the factory end on the second factory combination
/// goes where it does what the end on the start combination does
/// ([`drop_linux_second_end`]), and a layer whose ends were those two and
/// that has no instruction shortcuts (Dev builds of main stored none on
/// Linux, whose card was hidden) gets the factory one, once; the factory
/// instruction shortcut goes from a layer with an end of its own on its
/// combination, which keeps it. Returns whether the ends and whether the
/// instruction shortcuts changed.
fn linux_instruction_step(
    stored: Option<&serde_json::Value>,
    end_keys: &mut Vec<EndKey>,
    instruction_keys: &mut Vec<EndKey>,
) -> (bool, bool) {
    let factory = crate::instruction_keys::factory_instruction_keys_on(KeyPlatform::Linux);
    let mut keys_changed = false;
    let unstored = stored.is_none_or(|values| values.get("instruction_keys").is_none());
    if unstored && *instruction_keys != factory {
        *instruction_keys = factory.clone();
        keys_changed = true;
    }
    let ends_changed = drop_linux_second_end(end_keys);
    if ends_changed && instruction_keys.is_empty() {
        *instruction_keys = factory.clone();
        keys_changed = true;
    }
    let before = instruction_keys.len();
    instruction_keys.retain(|key| {
        !(factory.contains(key)
            && end_keys
                .iter()
                .any(|end| crate::key_sides::same_press(end.shortcut.trim(), key.shortcut.trim())))
    });
    if instruction_keys.len() != before {
        log::info!("An end of one's own keeps the second factory combination: no instruction shortcut on it");
        keys_changed = true;
    }
    (ends_changed, keys_changed)
}

/// Linux' two factory ends of before its instruction shortcut, `plain` and
/// `post_process` on the two factory combinations, whose second (unnamed)
/// does what the first does: the second goes, as the instruction shortcut
/// takes its combination. Returns whether it went.
fn drop_linux_second_end(end_keys: &mut Vec<EndKey>) -> bool {
    let (first, second) = crate::start_keys::factory_combinations_on(KeyPlatform::Linux);
    let redundant = match end_keys.as_slice() {
        [a, b] => {
            a.id == PLAIN_ID
                && b.id == POST_PROCESS_ID
                && crate::key_sides::identical_press(a.shortcut.trim(), first)
                && crate::key_sides::identical_press(b.shortcut.trim(), second)
                && b.name.trim().is_empty()
                && a.append_text == b.append_text
                && a.send_context == b.send_context
        }
        _ => false,
    };
    if redundant {
        log::info!(
            "Linux' second factory end goes: the instruction shortcut takes its combination"
        );
        end_keys.truncate(1);
    }
    redundant
}

/// Drops the own entries of list `field` (`end_keys` or `hold_keys`) of
/// `profile` that its list no longer has, and the switched-off ones the
/// defaults no longer have.
fn prune_own_entries(
    profile: &mut crate::profiles::Profile,
    defaults: Option<&ProfileValues>,
    field: &str,
) {
    let ids = |values: &ProfileValues| -> Vec<String> {
        let list = if field == "end_keys" {
            &values.end_keys
        } else {
            &values.hold_keys
        };
        list.iter().map(|end| end.id.clone()).collect()
    };
    let mine = ids(&profile.values);
    let theirs = defaults.map(ids).unwrap_or_default();
    if let Some(entries) = profile.own_entries.get_mut(field) {
        entries.own.retain(|id| mine.contains(id));
        entries.off.retain(|id| theirs.contains(id));
        if entries.is_empty() {
            profile.own_entries.remove(field);
        }
    }
}

/// `text` with `platform`'s key names; whether it changed.
fn localize_in_place(text: &mut String, platform: KeyPlatform) -> bool {
    let local = crate::append_text::localize(text, platform);
    if *text == local {
        return false;
    }
    log::info!(
        "\"Append\" takes this system's key names: {:?} → {:?}",
        crate::redaction::redact_text(text),
        crate::redaction::redact_text(&local)
    );
    *text = local;
    true
}

/// One layer (the settings, the defaults or a profile's values, stored as
/// `stored`): see [`migrate_on`]. `legacy` is the global auto submit with
/// its key and this system, for a store from before the "Append" field.
/// Returns whether its end shortcuts changed, and its hold ends as a store
/// from before start and hold shortcuts had them (`start_keys::migrate`
/// reads them).
fn migrate_layer(
    stored: Option<&serde_json::Value>,
    end_keys: &mut Vec<EndKey>,
    bindings: &HashMap<String, ShortcutBinding>,
    trailing_space: bool,
    legacy: (bool, crate::settings::AutoSubmitKey, KeyPlatform),
) -> (bool, [OldHold; 2]) {
    let lacks = |field: &str| stored.is_none_or(|values| values.get(field).is_none());
    if lacks("end_keys") {
        let (auto_submit, key, platform) = legacy;
        let append =
            crate::append_text::stored_value(stored, trailing_space, auto_submit, key, platform);
        let send_context = stored
            .and_then(|values| values.get("send_context"))
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let (first, second) = crate::start_keys::legacy_combinations(bindings);
        let ends = builtin_for_keys((&first, &second), &append, send_context);
        let changed = *end_keys != ends;
        if changed {
            log::info!("End shortcuts take over \"Append\" and \"Send Context\"");
        }
        *end_keys = ends;
        return (changed, builtin_holds(&append, send_context));
    }
    if lacks("start_keys") && lacks("hold_ends") {
        let default_ends: HashMap<String, String> = stored
            .and_then(|values| values.get("default_ends"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        return from_default_ends(end_keys, bindings, &default_ends);
    }
    (false, stored_holds(stored))
}

/// The hold ends stored values from before start and hold shortcuts held
/// (`hold_ends`, by start shortcut); a missing one without text or context.
fn stored_holds(stored: Option<&serde_json::Value>) -> [OldHold; 2] {
    let holds: HashMap<String, OldHold> = stored
        .and_then(|values| values.get("hold_ends"))
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    [0, 1].map(|index| {
        holds
            .get(LEGACY_START_BINDINGS[index])
            .cloned()
            .unwrap_or_default()
    })
}

/// The end that has an old start shortcut's combination out of the box.
fn builtin_id(index: usize) -> &'static str {
    if index == 1 {
        POST_PROCESS_ID
    } else {
        PLAIN_ID
    }
}

/// The step from a start shortcut's default end (Dev, 2026-11-19 to
/// 2026-11-22) to start and end shortcuts apart:
/// - each start shortcut's hold end takes the values of its default end,
///   which its release used;
/// - that default end takes the start shortcut's combination, which its
///   second press used, unless it has one or another end has that one;
/// - the built-in ends then take their start shortcuts' combinations where
///   they are still free;
/// - an end left without a combination goes: it ended nothing any more.
///
/// Returns whether the end shortcuts changed, and the hold ends.
fn from_default_ends(
    end_keys: &mut Vec<EndKey>,
    bindings: &HashMap<String, ShortcutBinding>,
    default_ends: &HashMap<String, String>,
) -> (bool, [OldHold; 2]) {
    let before = end_keys.clone();
    let position = |ends: &[EndKey], id: &str| ends.iter().position(|end| end.id == id);
    let default_of = |ends: &[EndKey], index: usize| {
        default_ends
            .get(LEGACY_START_BINDINGS[index])
            .and_then(|id| position(ends, id))
            .or_else(|| position(ends, builtin_id(index)))
    };
    let holds = [0, 1].map(|index| match default_of(end_keys, index) {
        Some(at) => OldHold {
            append_text: end_keys[at].append_text.clone(),
            send_context: end_keys[at].send_context,
        },
        None => OldHold::default(),
    });
    let take = |ends: &mut Vec<EndKey>, index: Option<usize>, keys: &str| {
        let Some(index) = index else { return };
        let free = !ends
            .iter()
            .any(|end| crate::key_sides::same_press(&end.shortcut, keys));
        if ends[index].shortcut.trim().is_empty() && free {
            ends[index].shortcut = keys.to_string();
        }
    };
    let (first, second) = crate::start_keys::legacy_combinations(bindings);
    let keys = [first, second];
    for (index, combination) in keys.iter().enumerate() {
        let at = default_of(end_keys, index);
        take(end_keys, at, combination);
    }
    for (index, combination) in keys.iter().enumerate() {
        let at = position(end_keys, builtin_id(index));
        take(end_keys, at, combination);
    }
    end_keys.retain(|end| {
        let keep = !end.shortcut.trim().is_empty();
        if !keep {
            log::info!(
                "End shortcut '{}' had no combination and ended nothing any more; it goes",
                end.id
            );
        }
        keep
    });
    log::info!("Default ends became hold ends");
    (*end_keys != before, holds)
}

/// The shortcuts that are gone: "Transcribe with Context" (0.1.6) and the
/// switch "Send Context" (0.2.0 to 0.2.5). Returns whether one was there.
fn drop_retired_bindings(bindings: &mut HashMap<String, ShortcutBinding>) -> bool {
    let mut dropped = false;
    for id in [
        crate::send_context::RETIRED_BINDING,
        crate::send_context::RETIRED_TOGGLE_BINDING,
    ] {
        dropped |= bindings.remove(id).is_some();
    }
    dropped
}

/// For an import (`file_text` is the file as read), with this system's key
/// names; see [`prepare_import_on`].
pub fn prepare_import(file_text: &str, values: &mut ProfileValues) {
    prepare_import_on(file_text, values, crate::settings::system_platform());
}

/// For an import, as [`migrate_on`] for one layer: a profile file from
/// before end shortcuts gets them from its "Append" field (or trailing
/// space) and "Send Context", one from Dev its ends from its default ends;
/// a file without shortcuts takes the importing installation's (an empty
/// map, which `profiles::ensure_profiles` fills); the old start shortcuts
/// go: a file from before start and hold shortcuts takes the defaults'
/// (`profile_transfer::prepare_import_values` fills them in); on Linux the
/// step to its instruction shortcut ([`linux_instruction_step`]); Append
/// texts get `platform`'s key names.
pub fn prepare_import_on(file_text: &str, values: &mut ProfileValues, platform: KeyPlatform) {
    if let Ok(file) = serde_saphyr::from_str::<serde_json::Value>(file_text) {
        let stored = file
            .get("profile")
            .and_then(|profile| profile.get("values"));
        let lacks = |field: &str| stored.is_none_or(|values| values.get(field).is_none());
        let bindings = values.bindings.clone();
        // auto_submit was global, so the file holds no key press.
        migrate_layer(
            stored,
            &mut values.end_keys,
            &bindings,
            crate::append_text::stored_trailing_space(stored),
            (false, crate::settings::AutoSubmitKey::Enter, platform),
        );
        // Linux' instruction shortcut (2026-11-28), as a store's layer.
        if platform == KeyPlatform::Linux {
            linux_instruction_step(stored, &mut values.end_keys, &mut values.instruction_keys);
        }
        let own_start_values = !lacks("shortcut_activation")
            || !lacks("hold_ends")
            || LEGACY_START_BINDINGS
                .iter()
                .any(|id| bindings.contains_key(*id));
        if lacks("start_keys") && own_start_values {
            log::info!("The imported profile's start shortcuts give way to the defaults' start and hold shortcuts");
        }
        if lacks("bindings") {
            values.bindings.clear();
        }
    }
    drop_retired_bindings(&mut values.bindings);
    crate::start_keys::drop_legacy_bindings(&mut values.bindings);
    for end in values
        .end_keys
        .iter_mut()
        .chain(values.hold_keys.iter_mut())
        .chain(values.instruction_keys.iter_mut())
    {
        end.append_text = crate::append_text::localize(&end.append_text, platform);
    }
}

/// Checks a key combination of a shortcut against every other shortcut in
/// `bindings` (one press firing both counts, `key_sides::same_press`); the
/// error names the one it collides with, as `change_binding` does
/// (`conflict:<id>`).
pub fn check_against_bindings(
    shortcut: &str,
    bindings: &HashMap<String, ShortcutBinding>,
) -> Result<(), String> {
    let shortcut = shortcut.trim();
    let mut ids: Vec<&String> = bindings.keys().collect();
    ids.sort();
    match ids.into_iter().find(|id| {
        let keys = bindings[*id].current_binding.trim();
        !keys.is_empty() && crate::key_sides::same_press(keys, shortcut)
    }) {
        Some(id) => Err(format!("conflict:{id}")),
        None => Ok(()),
    }
}

/// Checks the end shortcuts of `values` as their change command does: the
/// list, and each combination valid for `implementation` and free
/// (`start_keys::check_combination`), "Append" in this system's key names.
pub fn check_end_keys(
    values: &mut ProfileValues,
    implementation: crate::settings::KeyboardImplementation,
) -> Result<(), String> {
    validate(&values.end_keys)?;
    for end in values.end_keys.iter_mut() {
        end.append_text =
            crate::append_text::localize(&end.append_text, crate::settings::system_platform());
    }
    for end in &values.end_keys {
        implementation.check_shortcut(&end.shortcut)?;
        crate::start_keys::check_combination(
            &end.shortcut,
            crate::start_keys::KeyList::End,
            values,
        )?;
    }
    Ok(())
}

/// The twelve ends macOS had out of the box until 2026-11-26, as a store
/// holds them, named in German.
#[cfg(any(test, feature = "test-support"))]
pub fn twelve_stored() -> serde_json::Value {
    let six = [
        (
            "space",
            "Leerzeichen",
            "ctrl+space",
            "ctrl+option+space",
            " ",
        ),
        (
            "no_space",
            "ohne Leerzeichen",
            "ctrl+shift+space",
            "ctrl+option+shift+space",
            "",
        ),
        ("paragraph", "Absatz", "return", "option+return", r"\n\n"),
        (
            "line",
            "Zeile",
            "shift+return",
            "option+shift+return",
            r"\n",
        ),
        (
            "enter",
            "Enter senden",
            "ctrl+return",
            "ctrl+option+return",
            "{Enter}",
        ),
        (
            "shift_enter",
            "Shift-Enter senden",
            "ctrl+shift+return",
            "ctrl+option+shift+return",
            "{Shift+Enter}",
        ),
    ];
    let mut ends = Vec::new();
    for post in [false, true] {
        for (id, effect, direct_keys, post_keys, append) in six {
            let (prefix, mode, keys) = if post {
                ("post", "Nachbearbeitet", post_keys)
            } else {
                ("direct", "Direkt", direct_keys)
            };
            ends.push(serde_json::json!({
                "id": format!("{prefix}_{id}"),
                "name": format!("{mode} · {effect}"),
                "shortcut": keys,
                "append_text": append,
                "post_process": post,
                "send_context": post,
            }));
        }
    }
    serde_json::Value::Array(ends)
}

/// The hold shortcuts macOS had out of the box from 2026-11-26 until
/// variant b, as a store holds them.
#[cfg(any(test, feature = "test-support"))]
pub fn r_holds_stored() -> serde_json::Value {
    serde_json::json!([
        { "id": "hold_direct", "name": "", "shortcut": "ctrl+space",
          "append_text": " ", "post_process": false, "send_context": false },
        { "id": "hold_post", "name": "", "shortcut": "ctrl+shift+space",
          "append_text": " ", "post_process": true, "send_context": true },
    ])
}

mod followed;
pub use followed::{as_begun, followed, instruction_means_something, means_something, Followed};

#[cfg(test)]
mod tests;
