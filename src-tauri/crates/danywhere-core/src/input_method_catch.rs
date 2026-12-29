//! DanyWhere: an end shortcut whose own key goes through after the text,
//! without Accessibility (stage 2 of
//! `src-tauri/macos/input-method/PROTOCOL.md`; user, 2026-12-19: "dass man
//! die Endetaste durchlassen könnte").
//!
//! Without Accessibility DanyWhere can't press a key, so an end's "Append"
//! key presses went nowhere (`append_text::keys_after_paste`). Where its
//! input method inserts the text, though, it sees the person's own keys in
//! a text field: it can catch an end shortcut's press, hold it while the
//! dictation's text is made, insert the text and then let the very key
//! through. That is what an end whose "Append" key press is its own
//! combination asks for (↩ with `{Enter}`, ⇧↩ with `{Shift+Enter}`): the
//! setting is the one it has with Accessibility, and the key isn't pressed
//! twice, since nothing could press it a second time.
//!
//! This module says which ends that is and which key the input method
//! catches for each ([`caught_ends`], [`catch_key`]); the input method's
//! side is `insertion::InputMethod::catch_keys`, the registration of the
//! shortcuts leaves those keys to it while a text field has it
//! (`shortcut::profile_sync`). With Accessibility nothing changes: the
//! keys after the text are pressed as before.

use serde::Serialize;

use crate::accessibility_choice::AccessibilityChoice;
use crate::append_text::{self, AppendKey};
use crate::end_keys::{self, EndChoice};
use crate::end_run::{self, Goes};
use crate::key_combo::{Hotkey, Key, Modifiers};
use crate::settings::{AppSettings, ShortcutBinding};
use crate::workflow::Kept;

/// How long the input method holds a caught key at most while the text is
/// made, in milliseconds; past it the key is swallowed and the text goes in
/// on its own. The application in front waits for the input method
/// meanwhile, but not for ever: on the test stand (2026-12-19) TextEdit
/// handled a key held 3 s itself, its line break before the text, which
/// came after it; without that delay the key came after the text. 1.5 s
/// is a first choice below 3 s, to be measured on
/// the stand with [`TEST_HOLD_ENV`] and [`TEST_RELEASE_DELAY_ENV`]; the input
/// method itself takes up to 10 000 (`DWMaxHoldMs`).
pub const HOLD_MS: u64 = 1500;

/// NSEvent's device-independent modifier flags, which the input method
/// compares (`DWChordModifiers`): Shift, Control, Option, Command.
pub const SHIFT: u64 = 1 << 17;
pub const CONTROL: u64 = 1 << 18;
pub const OPTION: u64 = 1 << 19;
pub const COMMAND: u64 = 1 << 20;

/// macOS's virtual key codes of the keys an "Append" value can press.
const RETURN_CODE: u16 = 36;
const TAB_CODE: u16 = 48;

/// A key for the input method's `catch`: a virtual key code and the
/// device-independent modifier flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct CatchKey {
    pub code: u16,
    pub mods: u64,
}

/// An end shortcut the input method catches, by the binding id it is
/// registered under during a recording (`end_keys::binding_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaughtEnd {
    pub binding_id: String,
    /// The combination as stored, which the shortcut handler reads.
    pub combination: String,
    pub key: CatchKey,
}

/// The key the input method catches for `combination`: Return or Tab,
/// alone or with Shift and Option, either side (the input method can't
/// tell sides apart). `None` for anything else, Fn among it: such an end
/// stays a system shortcut as before. Command and Control too, until the
/// test stand shows that an application hands ⌘↩, ⌃↩ and ⌃⇥ to an input
/// method at all (Cocoa may take them as key equivalents first).
pub fn catch_key(combination: &str) -> Option<CatchKey> {
    let hotkey = combination.trim().parse::<Hotkey>().ok()?;
    if hotkey
        .modifiers
        .intersects(Modifiers::FN | Modifiers::CTRL | Modifiers::CMD)
    {
        return None;
    }
    let code = match hotkey.key? {
        Key::Return => RETURN_CODE,
        Key::Tab => TAB_CODE,
        _ => return None,
    };
    let mods = [(Modifiers::SHIFT, SHIFT), (Modifiers::OPT, OPTION)]
        .iter()
        .filter(|(group, _)| hotkey.modifiers.intersects(*group))
        .fold(0, |mods, (_, flag)| mods | flag);
    Some(CatchKey { code, mods })
}

/// The key the "Append" key press `key` is, as the input method sees it.
fn of_append(key: AppendKey) -> CatchKey {
    let (code, mods) = match key {
        AppendKey::Enter => (RETURN_CODE, 0),
        AppendKey::Tab => (TAB_CODE, 0),
        AppendKey::ShiftEnter => (RETURN_CODE, SHIFT),
        AppendKey::CmdEnter => (RETURN_CODE, COMMAND),
        AppendKey::CtrlEnter => (RETURN_CODE, CONTROL),
    };
    CatchKey { code, mods }
}

/// Whether `keys`, those that follow the text of an end pressed with
/// `combination`, are exactly that combination: then the input method lets
/// the person's own press through instead.
fn is_own_key(combination: &str, keys: &[AppendKey]) -> bool {
    match keys {
        [key] => catch_key(combination) == Some(of_append(*key)),
        _ => false,
    }
}

/// The keys that follow the text of a dictation which ends as `end` in the
/// workflow `kept`, after a spoken instruction where `spoken`: those of the
/// steps a person changed or drew (`workflow::stored::end_steps_in`), only
/// where the text goes in first and nothing but them follows it, else the
/// end shortcut's "Append" value in the values the workflow was made from.
fn keys_after_text(kept: &Kept, end: &EndChoice, spoken: bool) -> Vec<AppendKey> {
    let read = if spoken {
        end.clone().with_instruction_key()
    } else {
        end.clone()
    };
    if let Some(changed) = crate::workflow::stored::end_steps_in(kept, &read, spoken) {
        let plan = end_run::plan(&changed.steps).unwrap_or_default();
        return plan
            .one_part()
            .filter(|part| part.text == Some(Goes::Insert))
            .map(|part| part.keys.clone())
            .unwrap_or_default();
    }
    let EndChoice::Key(id) = end else {
        return Vec::new();
    };
    end_keys::find_end(&kept.values, id)
        .map(|end| append_text::for_value(&end.append_text).keys)
        .unwrap_or_default()
}

/// The ends the key of `binding`, an end's, makes of a recording that follows
/// `kept`, each with whether it comes after a spoken instruction: those of the
/// boxes on that key, whichever entry of the lists the binding is named after,
/// since each box says itself what follows its text. A workflow with an error
/// doesn't run, and the lists' entry it is.
fn ends_by(kept: &Kept, binding: &ShortcutBinding, id: &str) -> Vec<(EndChoice, bool)> {
    if kept.runs {
        crate::workflow::stored::ends_by_key(kept, &binding.current_binding)
    } else {
        vec![(EndChoice::Key(id.to_string()), false)]
    }
}

/// The ends whose own key the input method catches during a recording, with
/// `settings` those of the profile that applies now, `kept` the workflow the
/// recording follows and `registered` the shortcuts registered during it
/// (`shortcut::profile_sync`), which say each end's key: a person's changed
/// workflow may have moved it, and one another shortcut takes isn't there.
/// Only without Accessibility, only where the input method inserts the text
/// (`delivery::inserts_through_input_method`), and only keys that every box
/// which ends a recording by them lets through after its text, after a spoken
/// instruction too: the key is armed for the whole recording, so it would go
/// out where one of them says nothing of it. `input_method_added` is asked
/// only where an end would be caught.
pub fn caught_ends<'a>(
    settings: &AppSettings,
    kept: &Kept,
    registered: impl IntoIterator<Item = &'a ShortcutBinding>,
    input_method_added: impl FnOnce() -> bool,
) -> Vec<CaughtEnd> {
    if AccessibilityChoice::of(settings).can_simulate_input() {
        return Vec::new();
    }
    let caught: Vec<CaughtEnd> = registered
        .into_iter()
        .filter_map(|binding| {
            let id = end_keys::end_id_of(&binding.id)?;
            let combination = &binding.current_binding;
            let key = catch_key(combination)?;
            let ends = ends_by(kept, binding, id);
            let lets_it_through = |(end, spoken): &(EndChoice, bool)| {
                is_own_key(combination, &keys_after_text(kept, end, *spoken))
            };
            (!ends.is_empty() && ends.iter().all(lets_it_through)).then(|| CaughtEnd {
                binding_id: binding.id.clone(),
                combination: combination.clone(),
                key,
            })
        })
        .collect();
    if caught.is_empty()
        || !crate::delivery::inserts_through_input_method(settings, input_method_added())
    {
        return Vec::new();
    }
    caught
}

/// The test builds' switch (Dev and NoAX, as `test_audio`): how long, in
/// milliseconds, the text of a key the input method holds waits before it
/// goes in, so that the test stand sees what an application does with a key
/// held that long. The release and every other build never read it.
pub const TEST_RELEASE_DELAY_ENV: &str = "DANYWHERE_TEST_RELEASE_DELAY_MS";

/// The test builds' switch for the hold itself: how long, in milliseconds,
/// the input method holds a caught key in place of [`HOLD_MS`], so that the
/// test stand finds how long an application waits for it.
pub const TEST_HOLD_ENV: &str = "DANYWHERE_TEST_HOLD_MS";

/// The hold a build with `identifier` takes from [`TEST_HOLD_ENV`], read
/// only in a test build: whole milliseconds from 1 up to what the input
/// method takes (10 s); `None` for anything else, and the app's own then.
pub fn test_hold_ms(
    identifier: &str,
    read: impl FnOnce() -> Option<std::ffi::OsString>,
) -> Option<u64> {
    if !crate::test_audio::TEST_BUILD_IDENTIFIERS.contains(&identifier) {
        return None;
    }
    let ms = read()?.to_str()?.trim().parse::<u64>().ok()?;
    (ms > 0).then(|| ms.min(10_000))
}

/// The delay a build with `identifier` takes from the switch, which
/// `read` reads only in a test build (`test_audio::TEST_BUILD_IDENTIFIERS`):
/// whole milliseconds, at most what the input method holds (10 s); none
/// for anything else.
pub fn test_release_delay(
    identifier: &str,
    read: impl FnOnce() -> Option<std::ffi::OsString>,
) -> std::time::Duration {
    if !crate::test_audio::TEST_BUILD_IDENTIFIERS.contains(&identifier) {
        return std::time::Duration::ZERO;
    }
    let ms = read()
        .and_then(|value| value.to_str().and_then(|v| v.trim().parse::<u64>().ok()))
        .unwrap_or(0);
    std::time::Duration::from_millis(ms.min(10_000))
}

#[cfg(test)]
mod tests;
