//! The check of the word lists' names in the workflow of a layer: the step
//! "Check names" (`Action::CheckNames`) and the layer's switch
//! `word_list_llm_check`.
//!
//! - In a workflow the lists make, the switch puts the step into every end
//!   without post-processing (`end_steps::with_name_check`); the checksum of
//!   such a workflow names the switch ([`super::checksum`]).
//! - In a workflow a person changed, the steps alone say which end checks
//!   ([`at_end`]); the switch counts neither for the dictation nor for
//!   whether the workflow is current ([`super::changed_checksum`]), and no
//!   change of a step changes it. It stays what the lists last said, for
//!   an older app and for the day the lists make the workflow anew.
//! - A workflow changed before there was the step takes the switch, and a
//!   recognizing step's own one, as steps once ([`moved_in`]), and notes
//!   that (`FromLists::names_check`).
//! - Where the lists make a changed workflow anew, the switch stays on only
//!   where every end that could check did ([`every_end_checks`]): an end
//!   the person took the check from never gets it back that way.

use serde_json::Value;

use super::taken::TakenExit;
use super::{
    changed_checksum, from_lists_of, holds_the_lists, layer_values, lists_checksum, lists_own,
    lossless, runs, stored_form, switch_own, KeptLayer, Making, Source, FIELD, FROM_LISTS,
};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndChoice;
use crate::end_steps::{checks_names, with_name_check};
use crate::json_conversion::JsonConversion;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;
use crate::workflow::from_lists::{Made, Origin};
use crate::workflow::model::{Action, Exit, On, Stored, Workflow};

/// The switch's name among a layer's values.
pub(super) const CHECK_SWITCH: &str = "word_list_llm_check";

/// Whether `exit` could check the names: it ends a recording it recognizes
/// without post-processing it.
fn could_check(exit: &Exit) -> bool {
    checks_names(&exit.steps) || with_name_check(exit.steps.clone(), true).len() != exit.steps.len()
}

/// Whether every end of `workflow` that could check the names does: what
/// the switch says of a workflow the lists make.
pub(super) fn every_end_checks(workflow: &Workflow) -> bool {
    workflow
        .exits
        .iter()
        .all(|exit| !could_check(exit) || checks_names(&exit.steps))
}

/// Whether an end of `workflow` checks the names.
pub(super) fn some_end_checks(workflow: &Workflow) -> bool {
    workflow.exits.iter().any(|exit| checks_names(&exit.steps))
}

fn set_check(exit: &mut Exit, check: bool) {
    if !check {
        exit.steps.retain(|step| step.action != Action::CheckNames);
    } else if !checks_names(&exit.steps) {
        exit.steps = with_name_check(std::mem::take(&mut exit.steps), true);
    }
}

/// `stored`, a workflow's file form, with the note that its steps say who
/// checks, beside a switch that says `switch`.
fn noted(mut stored: Value, switch: bool) -> Value {
    if let Some(note) = stored.get_mut(FROM_LISTS).and_then(Value::as_object_mut) {
        note.insert("names_check".to_string(), Value::Bool(switch));
    }
    stored
}

/// The changed workflow `stored` with the check in every end that could
/// (`check`) or in none, whatever its steps said.
pub(super) fn in_every_end(stored: Value, check: bool) -> Value {
    let Stored::Known(mut workflow) = Stored::read(&stored) else {
        return stored;
    };
    for exit in &mut workflow.exits {
        for step in &mut exit.steps {
            step.values.remove(CHECK_SWITCH);
        }
        set_check(exit, check);
    }
    noted(workflow.to_json(), check)
}

/// `stored`, a layer's workflow beside its switch `switch`, with the check
/// of the names as its steps say it. One changed before there was the step
/// takes it here, once: in each end without post-processing where its
/// recognizing step's own value, else the switch, said so. A workflow that
/// notes it did keeps its steps and notes the switch as it is now
/// ([`after_an_older_app`] compares it); one the lists make has the step
/// from them, and one that doesn't read stays as it is.
pub(super) fn moved_in(stored: Value, switch: bool) -> Value {
    if lossless(&stored) {
        return stored;
    }
    match from_lists_of(&stored).and_then(|note| note.names_check) {
        Some(then) if then == switch => return stored,
        Some(_) => return noted(stored, switch),
        None => {}
    }
    let Stored::Known(mut workflow) = Stored::read(&stored) else {
        return stored;
    };
    for exit in &mut workflow.exits {
        let mut own = None;
        for step in &mut exit.steps {
            if let Some(value) = step.values.remove(CHECK_SWITCH) {
                if step.action == Action::Recognize {
                    own = value.as_bool();
                }
            }
        }
        set_check(exit, own.unwrap_or(switch));
    }
    noted(workflow.to_json(), switch)
}

/// `stored`, the workflow kept for a layer an older app wrote without one:
/// that app knows the switch alone, so where the person set it there
/// (`switch` isn't what the workflow notes), every end follows it.
pub(super) fn after_an_older_app(stored: Value, switch: bool) -> Value {
    match from_lists_of(&stored) {
        Some(note) if !note.lossless && note.names_check.is_some_and(|then| then != switch) => {
            in_every_end(stored, switch)
        }
        _ => stored,
    }
}

/// `stored`, a workflow of an earlier state, brought back beside a layer's
/// switch as it is now, `switch`: the person set that on another page, so
/// it stays, and where it was otherwise beside the workflow, every end
/// follows it.
pub(super) fn brought_back(stored: Value, switch: bool) -> Value {
    moved_in(after_an_older_app(stored, switch), switch)
}

/// Whether the lists that make the changed workflow `replaced` anew may
/// keep the switch, which says `switch`, on: only where every end that
/// could check did.
pub(crate) fn switch_after(replaced: &Value, switch: bool) -> bool {
    if !switch || lossless(replaced) {
        return switch;
    }
    match Stored::read(&moved_in(replaced.clone(), switch)) {
        Stored::Known(workflow) => every_end_checks(&workflow),
        _ => switch,
    }
}

/// The switch `word_list_llm_check` of a layer with `values` once the lists
/// make its workflow anew ([`switch_after`] of what that replaces).
pub(super) fn switch_for_anew(values: &ProfileValues, kept: Option<&KeptLayer>) -> bool {
    let switch = values.word_list_llm_check;
    match (&values.workflow, kept) {
        (Some(stored), _) => switch_after(stored, switch),
        (None, Some(kept)) => {
            let stored = after_an_older_app(kept.workflow.clone(), switch);
            switch_after(&stored, switch)
        }
        (None, None) => switch,
    }
}

/// Sets the switch of layer `id` to `switch`, as its lists make its
/// workflow anew, and leaves every other layer's check as it is: a profile
/// that follows the defaults' workflow follows the switch too, and one with
/// a workflow of its own keeps what it had, as its own.
pub(super) fn set_switch(settings: &mut AppSettings, id: &str, switch: bool) {
    if id != DEFAULT_PROFILE_ID {
        if let Some(profile) = settings.profiles.iter_mut().find(|p| p.id == id) {
            if profile.values.word_list_llm_check != switch {
                profile.values.word_list_llm_check = switch;
                profile.own.insert(CHECK_SWITCH.to_string());
            }
        }
    } else {
        let Some(defaults) = settings.default_values.as_mut() else {
            return;
        };
        if defaults.word_list_llm_check == switch {
            return;
        }
        defaults.word_list_llm_check = switch;
        for profile in settings.profiles.iter_mut() {
            if !profile.own.contains(FIELD) && !lists_own(profile) {
                profile.values.word_list_llm_check = switch;
            } else if profile.values.word_list_llm_check != switch {
                profile.own.insert(CHECK_SWITCH.to_string());
            }
        }
    }
    if let Some(in_use) = in_use(settings) {
        settings.word_list_llm_check = in_use;
    }
}

/// The switch of the layer in use, which the flat value is a copy of.
pub(super) fn in_use(settings: &AppSettings) -> Option<bool> {
    settings
        .profiles
        .iter()
        .find(|profile| profile.id == settings.active_profile_id)
        .map(|profile| &profile.values)
        .or(settings.default_values.as_ref())
        .map(|values| values.word_list_llm_check)
}

/// The profiles whose workflow is their own by their switch alone, which is
/// another than the defaults', `defaults`: their lists make it, not changed
/// by a person.
pub(super) fn own_by_the_switch(settings: &AppSettings, defaults: bool) -> Vec<String> {
    let mut own = Vec::new();
    for profile in &settings.profiles {
        if holds_the_lists(profile) && switch_own(profile, defaults) {
            own.push(profile.id.clone());
        }
    }
    own
}

/// Before the lists make layer `id`'s workflow anew at the person's word (a
/// template): the switch as [`switch_after`] leaves it.
pub(super) fn before_anew(settings: &mut AppSettings, id: &str) {
    let Ok(values) = layer_values(settings, id) else {
        return;
    };
    let switch = values.word_list_llm_check;
    if let Some(stored) = &values.workflow {
        set_switch(settings, id, switch_after(stored, switch));
    }
}

/// The workflow of a profile with `values` that followed the defaults'
/// changed one, `followed`, with another switch than theirs: that workflow
/// as its own, checking the names as the profile did.
pub(super) fn as_own(
    making: &Making<impl JsonConversion>,
    values: &ProfileValues,
    followed: &Value,
) -> Option<Value> {
    if lossless(followed) {
        return None;
    }
    let switch = values.word_list_llm_check;
    let moved = match from_lists_of(followed)?.names_check {
        Some(_) => in_every_end(followed.clone(), switch),
        None => moved_in(followed.clone(), switch),
    };
    let Stored::Known(workflow) = Stored::read(&moved) else {
        return None;
    };
    let mut stored = stored_form(&workflow, &making.changed_checksum(values), false);
    if let Some(note) = stored.get_mut(FROM_LISTS).and_then(Value::as_object_mut) {
        note.insert("lists".to_string(), Value::String(lists_checksum(values)));
    }
    Some(noted(stored, switch))
}

/// Puts the check into every end without post-processing of the workflow
/// the profile in use runs, where a person changed it and no end of it
/// checks: the setup's word that names are checked
/// (`word_list_check::switch_on`), which the switch alone can't give there.
/// A workflow some end of which checks says itself which.
pub(crate) fn switch_on(settings: &mut AppSettings) {
    fn put(slot: Option<&mut Value>) {
        let Some(stored) = slot.filter(|stored| !lossless(stored)) else {
            return;
        };
        if from_lists_of(stored).is_none_or(|note| note.names_check.is_none()) {
            return;
        }
        if let Stored::Known(workflow) = Stored::read(stored) {
            if !workflow.exits.iter().any(|exit| checks_names(&exit.steps)) {
                *stored = in_every_end(stored.take(), true);
            }
        }
    }
    let id = settings.active_profile_id.clone();
    let own = settings
        .profiles
        .iter_mut()
        .find(|profile| profile.id == id && profile.own.contains(FIELD));
    match own {
        Some(profile) => put(profile.values.workflow.as_mut()),
        None => put(settings
            .default_values
            .as_mut()
            .and_then(|defaults| defaults.workflow.as_mut())),
    }
}

/// An end as whoever asks about its check names it.
#[derive(Debug, Clone, Copy)]
pub enum End<'a> {
    /// The choice a dictation ended by.
    Choice(&'a EndChoice),
    /// The id its History entry keeps, or the one it is expected to take
    /// (`end_keys::find_end`).
    Id(&'a str),
}

impl End<'_> {
    /// `EndChoice::AsSpoken`, whose text no language model gets.
    fn is_as_spoken(&self) -> bool {
        match self {
            End::Choice(end) => **end == EndChoice::AsSpoken,
            End::Id(id) => *id == crate::end_keys::AS_SPOKEN_ID,
        }
    }
}

/// Whether a dictation that ends by `end`, after a spoken instruction where
/// `spoken`, checks the names in the workflow `values` hold (a profile that
/// follows the defaults with theirs, `super::followed`): `None` where that
/// workflow is the lists' or doesn't run, so the layer's switch says it
/// (`word_list_check::names_checked`); else what the steps of the exit that
/// stands for that end say, for an end no exit stands for those it takes
/// instead (`super::no_exit`). Where no exit does, it checks where the switch is on
/// and every end does, and never where no key's box is left that says it.
/// `taken`: the exit that dictation ended through, where it is known.
///
/// The end that inserts as spoken never does, in the lists' workflow neither.
pub fn at_end(
    values: &ProfileValues,
    end: End<'_>,
    spoken: bool,
    taken: Option<&TakenExit>,
    by: &MadeBy,
) -> Option<bool> {
    if end.is_as_spoken() {
        return Some(false);
    }
    let made = changed(values, by)?;
    Some(made_checks(&made, values, end, spoken, taken))
}

/// [`at_end`] in the workflow a recording kept until its end
/// (`super::end_steps_in`).
pub(crate) fn at_end_in(
    kept: &crate::workflow::Kept,
    end: &EndChoice,
    spoken: bool,
    taken: Option<&TakenExit>,
) -> Option<bool> {
    if End::Choice(end).is_as_spoken() {
        return Some(false);
    }
    if !kept.runs || !is_changed(kept.values.workflow.as_ref()) {
        return None;
    }
    Some(made_checks(
        &kept.made,
        &kept.values,
        End::Choice(end),
        spoken,
        taken,
    ))
}

/// Whether any end checks the names in the changed workflow `values` hold;
/// `None` as for [`at_end`].
pub fn at_any_end(values: &ProfileValues, by: &MadeBy) -> Option<bool> {
    let made = changed(values, by)?;
    let phases = crate::workflow::checks::phases_of(&made.workflow);
    Some(made.workflow.exits.iter().any(|exit| {
        let mut spoken = phases.spoken(exit.from).into_iter();
        spoken.any(|spoken| exit_checks(&made, values, exit, spoken))
    }))
}

/// Whether a dictation that ends through `exit` of `made`, after a `spoken`
/// instruction, checks the names: a command's exit as it is carried out, by the
/// box of a key (`super::no_exit`).
fn exit_checks(made: &Made, values: &ProfileValues, exit: &Exit, spoken: bool) -> bool {
    let instead = match made.origins.get(&exit.id) {
        Some(Origin::Ends(end)) if exit.on == On::Command => {
            super::no_exit::steps_for(made, values, end, spoken, None)
        }
        _ => None,
    };
    checks_names(&instead.map_or_else(|| exit.steps.clone(), |exit| exit.steps))
}

/// What a layer's workflow is made by beside its values.
#[derive(Debug, Clone, Copy)]
pub struct MadeBy {
    pub hold_ms: u64,
    pub platform: KeyPlatform,
    pub library: crate::settings::KeyboardImplementation,
}

impl MadeBy {
    /// Those of `settings` on this system.
    pub fn of(settings: &AppSettings) -> Self {
        Self {
            hold_ms: settings.hold_threshold_ms,
            platform: KeyPlatform::current(),
            library: settings.keyboard_implementation,
        }
    }
}

/// Whether `stored` is a workflow a person changed, by its note alone.
pub(crate) fn is_changed(stored: Option<&Value>) -> bool {
    stored
        .and_then(from_lists_of)
        .is_some_and(|note| !note.lossless)
}

/// The changed workflow `values` hold, where it runs.
fn changed(values: &ProfileValues, by: &MadeBy) -> Option<Made> {
    // Cheap first: only a stored workflow the lists can't say is looked at.
    if !is_changed(values.workflow.as_ref()) {
        return None;
    }
    let (made, source) = runs(values, by.hold_ms, by.platform, by.library);
    (source == Source::Stored).then_some(made)
}

fn made_checks(
    made: &Made,
    values: &ProfileValues,
    end: End<'_>,
    spoken: bool,
    taken: Option<&TakenExit>,
) -> bool {
    let without_exit = match end {
        End::Choice(end) => super::no_exit::steps_for(made, values, end, spoken, taken),
        End::Id(crate::end_keys::INSERT_ONLY_ID) => {
            super::no_exit::steps_for(made, values, &EndChoice::InsertOnly, spoken, None)
        }
        End::Id(_) => None,
    };
    if let Some(exit) = without_exit {
        return checks_names(&exit.steps);
    }
    let phases = crate::workflow::checks::phases_of(&made.workflow);
    let ends_as = |is: &dyn Fn(&EndChoice, bool) -> bool| -> Vec<&Exit> {
        made.workflow
            .exits
            .iter()
            .filter(|exit| match made.origins.get(&exit.id) {
                Some(Origin::Ends(choice)) => {
                    let mut spoken = phases.spoken(exit.from).into_iter();
                    spoken.any(|spoken| is(choice, spoken))
                }
                _ => false,
            })
            .collect()
    };
    let by_choice = |end: &EndChoice| {
        let spoken = spoken || matches!(end, EndChoice::Instruction(_));
        super::no_exit::standing_for(made, end, spoken, taken)
    };
    let exits = match end {
        End::Choice(end) => by_choice(end),
        End::Id(id) => {
            let exits = by_choice(&crate::end_keys::choice_of_id(values, id));
            if exits.is_empty() {
                // An end only a command or a start shortcut's own entry
                // stands for.
                ends_as(&|choice, there| {
                    there == spoken
                        && (spoken || !choice.after_instruction_key())
                        && crate::end_keys::resolve(values, choice, "").id == id
                })
            } else {
                exits
            }
        }
    };
    let checks = |exit: &Exit| {
        let mut spoken = phases.spoken(exit.from).into_iter();
        spoken.any(|spoken| exit_checks(made, values, exit, spoken))
    };
    if exits.is_empty() {
        // An entry's end no exit stands for: where no key's box is left that
        // says it, its text goes to nobody.
        if let End::Id(id) = end {
            let kept = crate::end_keys::choice_of_id(values, id);
            let by_no_key = EndChoice::ByNoKey(Box::new(kept));
            let taken = super::no_exit::steps_for(made, values, &by_no_key, spoken, None);
            if taken.is_some_and(|exit| super::no_exit::asks_nobody(&exit.steps)) {
                return false;
            }
        }
        // [`every_end_checks`], each command's end as it is carried out.
        let mut ends = made.workflow.exits.iter();
        return values.word_list_llm_check && ends.all(|exit| !could_check(exit) || checks(exit));
    }
    exits.into_iter().all(checks)
}

impl<J: JsonConversion> Making<J> {
    /// [`changed_checksum`] of `values` here.
    pub(super) fn changed_checksum(&self, values: &ProfileValues) -> String {
        changed_checksum(values, self.hold_ms, self.platform, self.library)
    }

    /// The checksum `stored` has to be noted with to be `values`'.
    pub(super) fn checksum_for(&self, stored: &Value, values: &ProfileValues) -> String {
        if lossless(stored) {
            self.checksum(values)
        } else {
            self.changed_checksum(values)
        }
    }
}

/// Workflows a person changed at the check of the names, for the tests of
/// what reads it.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::*;
    use crate::workflow::edit::Edit;

    /// Changes the workflow of layer `id` of `settings` on the page's way
    /// so that of its end shortcuts exactly `ends` check the names after a
    /// text, and brings every layer in line; the switch stays. Every end
    /// shortcut of the layer has to have an exit, as
    /// `end_keys::with_two_ends` gives them on every system: one without
    /// has no steps, and a test of it would say nothing.
    pub fn checking_at(settings: &mut AppSettings, id: &str, ends: &[&str]) {
        crate::profiles::ensure_profiles(settings);
        let platform = KeyPlatform::current();
        super::super::settle(settings, platform, None);
        let values = layer_values(settings, id).expect("the layer");
        let by = MadeBy::of(settings);
        let (made, _) = runs(&values, by.hold_ms, platform, by.library);
        for end in &values.end_keys {
            let exit = Origin::Ends(EndChoice::Key(end.id.clone()));
            assert!(
                made.origins.values().any(|origin| *origin == exit),
                "no exit stands for the end {}",
                end.id
            );
        }
        let mut done: Vec<String> = Vec::new();
        for exit in made.workflow.exits.iter().filter(|exit| could_check(exit)) {
            let Some(Origin::Ends(EndChoice::Key(end))) = made.origins.get(&exit.id) else {
                continue;
            };
            let check = ends.contains(&end.as_str());
            if done.contains(end) || checks_names(&exit.steps) == check {
                continue;
            }
            done.push(end.clone());
            let mut changed = exit.clone();
            set_check(&mut changed, check);
            let edit = Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps: changed.steps,
            };
            super::super::edit_layer(settings, id, &edit, platform).expect("the change");
        }
        super::super::settle(settings, platform, None);
        let in_use = settings.active_profile_id.clone();
        settings.workflow = super::super::of_layer(settings, &in_use).cloned();
    }
}
