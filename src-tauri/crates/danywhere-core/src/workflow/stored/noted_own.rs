//! What a change of the defaults notes as a profile's own, so that undoing
//! the change takes exactly that back.
//!
//! A profile with a workflow of its own keeps what it has when the defaults
//! change: its switch of the names' check becomes its own where theirs goes
//! another way ([`check_names::set_switch`]), and its workflow is stored as
//! one a person changed where nothing beside it is its own any more
//! ([`super::keep_own`]). Once the defaults are back, both would go on
//! saying that the person had set something there: the switch would no
//! longer follow the defaults', and the window would ask before it replaces
//! a workflow nobody changed. So what undoes a change of the defaults
//! ([`super::TemplateUndo`], `Edit::Replace`) says what each such profile
//! held before the change and what the change left ([`NotedOwn::by`]), a
//! workflow its lists make among it where the defaults' switch went another
//! way than its own in a profile that followed them, and
//! [`NotedOwn::take_back`] gives back what is still as the change left it.
//! What the person set in the profile since stays.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::beside_lists::once_stored;
use super::{
    check_names, couple, from_lists, holds_own, holds_the_lists, lists_own, lossless,
    same_workflow, stored_form, switch_own, Making, FIELD,
};
use crate::append_text::KeyPlatform;
use crate::profiles::Profile;
use crate::settings::AppSettings;

/// A profile's switch of the names' check.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
struct Switch {
    value: bool,
    own: bool,
}

/// Where a profile's workflow came from before a change that made it its
/// own, or one a person changed.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum CameFrom {
    /// It followed the defaults'.
    Defaults,
    /// Its lists, or its switch, made it its own.
    Lists,
}

/// One value before a change and as the change left it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Change<Was, Left = Was> {
    was: Was,
    left: Left,
}

/// What a change of the defaults noted as own in one profile.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct NotedOwn {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    switch: Option<Change<Switch>>,
    /// Beside `switch`: a person had taken the names' check from an end of
    /// the profile's workflow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    end_unchecked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workflow: Option<Change<CameFrom, Value>>,
}

/// [`NotedOwn`] of each profile the change noted something in, by its id;
/// an empty one of an imported profile that was there already, so that what
/// was noted in the one it came from isn't taken for its own
/// ([`noted_for`]).
pub type NotedInProfiles = BTreeMap<String, NotedOwn>;

fn switch_of(profile: &Profile) -> Switch {
    Switch {
        value: profile.values.word_list_llm_check,
        own: profile.own.contains(check_names::CHECK_SWITCH),
    }
}

/// The workflow `profile` holds as its own.
fn own_of(profile: &Profile) -> Option<&Value> {
    let own = profile.values.workflow.as_ref();
    own.filter(|_| profile.own.contains(FIELD))
}

/// The workflow a person changed that `profile` holds as its own.
fn changed_of(profile: &Profile) -> Option<&Value> {
    own_of(profile).filter(|stored| !lossless(stored))
}

/// What `noted` says of `profile`: one imported since the change has what
/// the change noted in the one it was exported from.
pub(super) fn noted_for<'a>(noted: &'a NotedInProfiles, profile: &Profile) -> Option<&'a NotedOwn> {
    let ids = std::iter::once(&profile.id).chain(&profile.came_from);
    ids.into_iter().find_map(|id| noted.get(id))
}

impl NotedOwn {
    /// What the change of the defaults from `before` to `after`, both
    /// settled, noted in the profiles. One that follows the defaults'
    /// workflow in both has nothing noted: it goes along by itself.
    pub(crate) fn by(before: &AppSettings, after: &AppSettings) -> NotedInProfiles {
        let of = |was: &Profile| {
            let is = after.profiles.iter().find(|is| is.id == was.id)?;
            if !holds_own(before, &was.id) && !holds_own(after, &is.id) {
                let imported = !was.came_from.is_empty();
                return imported.then(|| (was.id.clone(), Self::default()));
            }
            let (switch, left) = (switch_of(was), switch_of(is));
            let (came_from, now) = match holds_own(before, &was.id) {
                true => (CameFrom::Lists, changed_of(is)),
                false => (CameFrom::Defaults, own_of(is)),
            };
            let end_unchecked = |stored| !check_names::switch_after(stored, true);
            let noted = Self {
                switch: (switch != left).then_some(Change { was: switch, left }),
                end_unchecked: switch != left && changed_of(was).is_some_and(end_unchecked),
                workflow: now
                    .filter(|_| changed_of(was).is_none())
                    .map(|left| Change {
                        was: came_from,
                        left: left.clone(),
                    }),
            };
            let says = noted != Self::default() || !was.came_from.is_empty();
            says.then(|| (was.id.clone(), noted))
        };
        before.profiles.iter().filter_map(of).collect()
    }

    /// Whether the change left the profile a workflow noted as its own.
    pub(super) fn left_a_workflow(&self) -> bool {
        self.workflow.is_some()
    }

    /// Whether `profile` still holds the workflow the change noted as its
    /// own there, which nobody changed.
    pub(super) fn is_left(&self, profile: &Profile) -> bool {
        let left = self.workflow.as_ref().map(|change| &change.left);
        left.zip(own_of(profile))
            .is_some_and(|(left, stored)| same_workflow(stored, left))
    }

    /// [`by`](Self::by) of a change that isn't stored yet: `next` is
    /// `before` as the change leaves it.
    pub(super) fn by_unsettled(
        before: &AppSettings,
        next: &AppSettings,
        platform: KeyPlatform,
    ) -> NotedInProfiles {
        if before.profiles.is_empty() {
            return NotedInProfiles::new();
        }
        Self::by(before, &once_stored(before, next, platform))
    }

    /// Takes back in `next`, whose defaults are as they were before the
    /// change again, what it noted in the profiles, wherever that is still
    /// so in `now`, the settings before the undo.
    pub(crate) fn take_back(
        noted: &NotedInProfiles,
        now: &AppSettings,
        next: &mut AppSettings,
        platform: KeyPlatform,
    ) {
        let Some(defaults) = next.default_values.as_ref() else {
            return;
        };
        let theirs = defaults.word_list_llm_check;
        let (making_now, making) = (Making::of(now, platform), Making::of(next, platform));
        for profile in &mut next.profiles {
            let Some(noted) = noted_for(noted, profile) else {
                continue;
            };
            let Some(is) = now.profiles.iter().find(|is| is.id == profile.id) else {
                continue;
            };
            if let Some(Change { was, left }) = noted.switch {
                // An end a person took the check from doesn't get it back
                // by the lists that made the workflow anew since.
                let asks_again = noted.end_unchecked
                    && (was.value && !left.value)
                    && own_of(is).is_some_and(lossless);
                // One that isn't its own is the defaults'.
                let can_be = was.own || was.value == theirs;
                if switch_of(is) == left && can_be && !asks_again {
                    profile.values.word_list_llm_check = was.value;
                    match was.own {
                        true => profile.own.insert(check_names::CHECK_SWITCH.to_string()),
                        false => profile.own.remove(check_names::CHECK_SWITCH),
                    };
                }
            }
            let Some(Change { was, left }) = &noted.workflow else {
                continue;
            };
            // Also one its lists make by now, a key renamed in both since:
            // it goes on doing what it does. One that would follow the
            // defaults' again may say otherwise, so there only the very one
            // the change left counts: the person may have set it to what
            // the lists say.
            let as_left = |stored: &Value| {
                let sha256 = making_now.checksum(&is.values);
                lossless(stored) == lossless(left)
                    && (same_workflow(stored, left)
                        || *was == CameFrom::Lists
                            && same_workflow(stored, &making_now.made(&is.values, &sha256)))
            };
            if !own_of(is).is_some_and(as_left) {
                continue;
            }
            let own = lists_own(profile) || switch_own(profile, theirs);
            match was {
                CameFrom::Lists if own => {
                    let (values, hold_ms) = (&profile.values, making.hold_ms);
                    let made = from_lists(values, hold_ms, platform, making.library);
                    let stored = stored_form(&made.workflow, &making.checksum(values), true);
                    profile.values.workflow = Some(stored);
                    profile.own.insert(FIELD.to_string());
                }
                CameFrom::Defaults if !own => couple(profile),
                _ => {}
            }
        }
        if let Some(in_use) = check_names::in_use(next) {
            next.word_list_llm_check = in_use;
        }
    }
}

/// Whether `profile` holds the defaults' changed workflow as its own, but for
/// its switch of the names' check, as it does by another switch than theirs
/// alone ([`check_names::as_own`]): nothing that would be lost with it.
pub(crate) fn copies_theirs(settings: &AppSettings, profile: &Profile) -> bool {
    let (Some(defaults), Some(stored)) = (&settings.default_values, own_of(profile)) else {
        return false;
    };
    let Some(theirs) = &defaults.workflow else {
        return false;
    };
    // The system is only in the note, which isn't compared.
    let making = Making::of(settings, crate::settings::system_platform());
    check_names::as_own(&making, &profile.values, theirs)
        .is_some_and(|copy| same_workflow(stored, &copy))
}

/// Couples the workflow of each profile that held one in `now` by its switch
/// of the names' check alone, its lists' or the defaults'
/// ([`copies_theirs`]), where the defaults of `next`, which got back what
/// they had ("Undo"), have the same switch: beside them it followed theirs,
/// and [`super::keep_own`] would take it for one that is to stay.
/// `holding`: the profiles that had one of their own before the change.
pub(crate) fn follow_with_their_switch(
    now: &AppSettings,
    next: &mut AppSettings,
    holding: &[String],
) {
    let Some(defaults) = &next.default_values else {
        return;
    };
    let switch = defaults.word_list_llm_check;
    for profile in &mut next.profiles {
        if switch_own(profile, switch) || lists_own(profile) {
            continue;
        }
        let was = now.profiles.iter().find(|was| was.id == profile.id);
        // One it held before may be the same as theirs by its own.
        let copied = !holding.contains(&profile.id)
            && was.is_some_and(|was| {
                let theirs = now.default_values.as_ref();
                theirs.is_some_and(|theirs| switch_own(was, theirs.word_list_llm_check))
                    && copies_theirs(now, was)
                    && was.values.workflow == profile.values.workflow
            });
        if copied || holds_the_lists(profile) {
            couple(profile);
        }
    }
}
