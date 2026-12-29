//! Changing a workflow (W10): operations on the model, each checked by
//! the workflow's checks ([`super::check`]) before anything is stored,
//! each giving back what to tell the person ([`Told`]) or why it was
//! refused ([`Refused`]).
//!
//! The operations know nothing of a picture: the page "Workflow" calls
//! them with exit ids, circle numbers and keys as the model has them, and
//! a later form of the picture (BPMN, a cut-out, circles for the phase
//! only) calls the same ones.
//!
//! - an exit's event and key ([`Edit::SetEvent`]), or one combination in
//!   every exit that names it ([`Edit::RenameKey`]: a key and its
//!   modifiers, left and right apart as `key_sides` reads them; the
//!   commands from outside are exits with [`On::Command`] like any other);
//! - a box's key ([`Edit::ChangeKey`]): that press alone, with the hold time
//!   and the release that belong to it ([`key_of_box`]); and, in place of
//!   that, the combination everywhere it was ([`Edit::RenameInstead`]);
//! - an exit's steps with their values of their own ([`Edit::SetSteps`])
//!   and its rule for the pieces ([`Edit::SetPieces`]);
//! - its target ([`Edit::SetTarget`]);
//! - an exit added ([`Edit::AddExit`]), also into a new circle
//!   ([`Target::New`]), which may have no way back to rest yet, and one
//!   removed ([`Edit::RemoveExit`]), never refused, in any order, the last
//!   way out of a circle too ([`taken_away`]): a circle that loses its last
//!   way in goes with every exit that only it reached, and so does what can
//!   never happen any more ([`Told::RemovedWith`]), and undo
//!   ([`Edit::Replace`] with the workflow before) brings it back;
//! - the hold time ([`Edit::SetHoldMs`], [`HOLD_MS_MIN`] to
//!   [`HOLD_MS_MAX`]) and an exit's own ([`Edit::SetExitMs`]);
//! - the workflow's two defaults of its own (W11): whether earlier
//!   dictations go along ([`Edit::SetEarlierDictations`]) and the rule for
//!   the pieces ([`Edit::SetDefaultPieces`]); the other 44 defaults are the
//!   layer's values, which the page changes as every page does;
//! - the name of a circle ([`Edit::SetCircleName`]);
//! - a state of its own for some of the boxes that lead to one, and any other
//!   change at that one alone ([`Edit::OwnState`], [`own_state`]);
//! - what an exit does ([`Edit::SetStepsOfEnd`], [`Edit::SetPiecesOfEnd`]),
//!   of that one alone: it gets an end of its own where the others of its end
//!   do something else ([`of_end`]).
//!
//! A change is refused where it brings an error the workflow didn't have
//! (an error it had before stays the person's to mend, and a change that
//! mends it goes), and where an exit that starts, cuts or ends a recording
//! would stand for nothing the app can carry out ([`nameable`]): such an
//! exit stands for the entry of the lists it was made from, or for the one
//! of the exit it was added like ([`LIKE`]), whose rule for the pieces it
//! takes too; an exit at rest that starts a recording without either, or
//! like one whose entry has its key at rest already, starts under a binding
//! of its own (`decide::binding_of_exit`), and so do those a workflow
//! stored earlier notes one entry for. A changed workflow notes the entry each
//! exit stands for ([`STANDS_FOR`]), so it stays that entry whatever the
//! lists' numbering of their exits is later; undo ([`Edit::Replace`])
//! carries the entries a change took away from the lists
//! ([`ListEntry`]), which come back with it, and that a profile followed
//! the defaults' workflow, which it then follows again. An exit that ends a recording
//! has to say what the app carries out for its entry ([`carried_out`]):
//! whether the text is post-processed, inserted, typed after and which
//! keys follow, in that order; only the values its steps run with may
//! differ.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::checks::{check, CheckContext, Problem};
use super::complete::changing::{puts_back, InPlace};
use super::decide::{self, Unnamed};
use super::from_lists::{Made, Origin};
use super::model::{Action, Exit, Extra, On, PiecesOverride, Step, Workflow, REST};
use super::numbers::drawn;
use super::stored::NotedInProfiles;
use crate::end_keys::EndChoice;
use crate::key_sides::identical_press;

/// The shortest hold time the page takes.
pub const HOLD_MS_MIN: u64 = 50;
/// The longest hold time the page takes.
pub const HOLD_MS_MAX: u64 = 3000;
/// The longest name of a circle, in characters: the overlay and the tray
/// show it.
pub const CIRCLE_NAME_MAX: usize = 40;
/// The field of an exit added by a person that names the exit of the
/// lists whose entry it stands for (its end, its start, its instruction).
pub const LIKE: &str = "like";

/// A circle an exit leaves or reaches.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// A circle the workflow has.
    Circle(u32),
    /// A new circle: the next free number; within one [`Edit::Several`]
    /// the same `New(k)` is the same circle.
    New(u32),
}

/// One change of a workflow.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Edit {
    /// The exit's event and key (a hold time of its own goes where the
    /// event is no longer the time).
    SetEvent {
        exit: String,
        on: On,
        keys: Option<String>,
    },
    /// Every exit whose key is `from` gets `to`.
    RenameKey { from: String, to: String },
    /// The boxes `exits`, drawn as one, get the key `keys`, with the hold
    /// times and the releases that belong to their presses; every other box
    /// on their key stays on it ([`key_of_box`]).
    ChangeKey { exits: Vec<String>, keys: String },
    /// In place of what an [`Edit::ChangeKey`] just did, which `undo`
    /// ([`Edit::Replace`]) takes back: every exit whose key was `from` gets
    /// `to`.
    RenameInstead {
        undo: Box<Edit>,
        from: String,
        to: String,
    },
    /// The exit's steps, each with the values in which it differs from the
    /// workflow's defaults.
    SetSteps { exit: String, steps: Vec<Step> },
    /// Where the exit differs from the workflow's rule for the pieces.
    SetPieces {
        exit: String,
        pieces: Option<PiecesOverride>,
    },
    /// The circle the exit leads to.
    SetTarget { exit: String, to: Target },
    /// A new exit; `like` names an exit of the workflow whose entry of the
    /// lists it stands for, and whose rule for the pieces it has.
    AddExit {
        from: Target,
        on: On,
        keys: Option<String>,
        #[serde(default)]
        ms: Option<u64>,
        to: Target,
        #[serde(default)]
        steps: Vec<Step>,
        #[serde(default)]
        like: Option<String>,
    },
    /// The exit goes, and with it what only it reached.
    RemoveExit { exit: String },
    /// The workflow's hold time.
    SetHoldMs { ms: u64 },
    /// A time exit's own hold time; `None`: the workflow's.
    SetExitMs { exit: String, ms: Option<u64> },
    /// The steps of the exit, as [`Edit::SetSteps`]: of that one alone, which
    /// gets an end of its own where the others of its end do something else
    /// ([`of_end::untie`]).
    SetStepsOfEnd { exit: String, steps: Vec<Step> },
    /// Where the exit differs from the workflow's rule for the pieces, as
    /// [`Edit::SetPieces`], of that one alone as well.
    SetPiecesOfEnd {
        exit: String,
        pieces: Option<PiecesOverride>,
    },
    /// The workflow's default of whether earlier dictations go along with
    /// a post-processing ([`super::Defaults::earlier_dictations`]).
    SetEarlierDictations { value: bool },
    /// The workflow's default rule for the pieces
    /// ([`super::Defaults::pieces`]), as the file writes it.
    SetDefaultPieces { pieces: PiecesOverride },
    /// The name of a circle ([`Workflow::circle_name`]); `None`, an empty
    /// one or one of blanks takes the name away. Rest has no name of its
    /// own (`circle-name-of-rest`).
    SetCircleName {
        circle: Target,
        name: Option<String>,
    },
    /// The exits `ways`, which lead to one state as others do, get a state of
    /// their own that does the same, and `edit` is made at that one: the exits
    /// of the shared state it names are the copies there ([`own_state`]).
    OwnState {
        ways: Vec<String>,
        #[serde(default)]
        edit: Option<Box<Edit>>,
    },
    /// Several changes, checked as one.
    Several { edits: Vec<Edit> },
    /// The whole workflow (undo: the one before a change), with the
    /// entries of the lists the change took away, which come back first
    /// (`stored::edit_layer`).
    Replace {
        workflow: Value,
        #[serde(default)]
        entries: Vec<ListEntry>,
        /// In a profile: it followed the defaults' workflow before the
        /// change, and follows it again, as it is by now; `workflow` is the
        /// one it takes where it got lists of its own since.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        follows: bool,
        /// In the defaults: what the change noted as own in the profiles.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        noted: NotedInProfiles,
    },
}

/// An entry of one of the lists, as it stood: in list `list` at `index`,
/// with how the layers held it, so it comes back coupled as it was.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ListEntry {
    pub list: String,
    pub index: usize,
    pub entry: Value,
    /// In a profile: the entry was the defaults' and the profile followed
    /// it, rather than holding it as its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub followed: bool,
    /// The change left the entry in its list and gave it another
    /// combination: that one goes back, and what the entry got since stays.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renamed: bool,
    /// In the defaults: the profiles that had the entry switched off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off_in: Vec<String>,
}

/// The field of a stored workflow that names, by exit id, the entry of
/// the lists each exit stands for ([`origins_of`]).
pub const STANDS_FOR: &str = "stands_for";

/// What to tell the person after a change.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Told {
    /// The change is in.
    Changed,
    /// Nothing changed.
    Unchanged,
    /// The change is in, and with it went these circles, with the exits only
    /// they reached, if any, and the exits that can never happen any more (undo
    /// brings them back).
    RemovedWith {
        circles: Vec<u32>,
        exits: Vec<String>,
        /// Still in the workflow, but no key leads there any more, only a
        /// command from outside: the picture shows them no longer
        /// (`page::left_picture`).
        by_command: ByCommand,
    },
}

/// Circles and exits only a command from outside still leads to.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, specta::Type)]
pub struct ByCommand {
    pub circles: Vec<u32>,
    pub exits: Vec<String>,
}

/// Why a change was refused; nothing was stored. Its code names the
/// sentence the page says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub code: String,
}

impl Refused {
    /// A refusal of `code`.
    pub fn new(code: impl Into<String>) -> Self {
        Self { code: code.into() }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)
    }
}

/// A workflow after a change.
#[derive(Debug, Clone, PartialEq)]
pub struct Edited {
    pub workflow: Workflow,
    pub told: Told,
}

/// Where a change is checked: the checks' context and the workflow the
/// layer's lists make, whose entries the exits stand for.
pub struct EditContext<'a> {
    pub checks: CheckContext,
    pub lists: &'a Made,
}

/// What `edit` makes of `workflow`, checked; refused with its reason.
///
/// The workflow given and the one it gives back name the entry each exit
/// stands for ([`STANDS_FOR`], [`with_origins`]), so that it stays the
/// same entry whatever the lists' numbering of their exits is later.
///
/// A complete workflow is changed as it stands ([`InPlace`]), an older one once
/// it is complete: only the changed box gets or loses a circle that waits for a
/// release.
pub fn apply(workflow: &Workflow, edit: &Edit, context: &EditContext) -> Result<Edited, Refused> {
    let workflow = &with_origins(workflow, context.lists);
    if let Edit::RenameInstead { undo, from, to } = edit {
        return renamed_instead(workflow, undo, (from, to), context);
    }
    if let Edit::OwnState { ways, edit } = edit {
        return own_state::apply(workflow, ways, edit.as_deref(), context);
    }
    let edit = &key_of_box::by_its_presses(workflow, edit)?;
    let shown = drawn::beside_circles(workflow);
    // A box's key is changed with the releases that belong to it: given a state
    // of its own that waits, it would have one for each key. One on any other key
    // has no release yet.
    let on_a_key = |exits: &[String]| {
        key_of_box::key_of(workflow, exits).is_some_and(|keys| keys != super::model::OTHER_KEY)
    };
    let in_place = match edit {
        Edit::ChangeKey { exits, .. } if on_a_key(exits) => None,
        _ => InPlace::of(workflow, edit),
    };
    let edit = in_place.as_ref().map_or(edit, |in_place| &in_place.edit);
    let complete = in_place
        .as_ref()
        .map_or(workflow, |in_place| &in_place.workflow);
    let mut edited = applied(complete, edit, context, &shown, in_place.as_ref())?;
    if edited.told == Told::Unchanged {
        edited.workflow = workflow.clone();
    }
    // An undo brings back the numbers of its workflow with it.
    if edited.told != Told::Unchanged && !puts_back(edit) {
        drawn::keep_seen(workflow, &mut edited.workflow);
    }
    Ok(edited)
}

/// What `undo` brings back in place of `workflow`, with every exit on the key
/// `from` on `to`.
fn renamed_instead(
    workflow: &Workflow,
    undo: &Edit,
    (from, to): (&str, &str),
    context: &EditContext,
) -> Result<Edited, Refused> {
    let Edit::Replace { workflow: was, .. } = undo else {
        return Err(Refused::new("unreadable:undo"));
    };
    let was =
        Workflow::from_json(was).map_err(|reason| Refused::new(format!("unreadable:{reason}")))?;
    let rename = Edit::RenameKey {
        from: from.to_string(),
        to: to.to_string(),
    };
    let edited = apply(&super::complete::whole(&was), &rename, context)?;
    let told = match edited.told {
        _ if bare(&edited.workflow) == bare(workflow) => Told::Unchanged,
        Told::Unchanged => Told::Changed,
        told => told,
    };
    Ok(Edited { told, ..edited })
}

/// [`apply`] to `workflow` as it is; a new circle gets none of the numbers
/// `taken`. With `in_place` the changed box gets the circle that waits for the
/// keys it leaves down.
fn applied(
    workflow: &Workflow,
    edit: &Edit,
    context: &EditContext,
    taken: &[u32],
    in_place: Option<&InPlace>,
) -> Result<Edited, Refused> {
    let waits = in_place.map_or(&[][..], |in_place| &in_place.waits);
    let mut changed = workflow.clone();
    let mut news = News {
        made: HashMap::new(),
        taken,
    };
    change(&mut changed, edit, &mut news)?;
    if !puts_back(edit) {
        of_end::untie(workflow, &mut changed, context.lists);
    }
    times_in_range(&[workflow, &context.lists.workflow], &changed)?;
    let gets_its_circle = in_place.is_none_or(|one| one.give(workflow, &mut changed, taken));
    // Also a circle without an exit, which only the removed box led to; an undo
    // takes away what the change brought.
    let mut before_prune: BTreeSet<u32> = changed.circle_numbers().into_iter().collect();
    if !matches!(edit, Edit::Replace { .. }) {
        before_prune.extend(workflow.circle_numbers());
    }
    // Another key for a box takes nothing away, not even what can't come.
    let (mut pruned_exits, over) = match edit {
        Edit::ChangeKey { .. } => (Vec::new(), Vec::new()),
        _ => (
            prune(&mut changed),
            taken_away::never_again(workflow, &mut changed, edit, waits, &context.checks),
        ),
    };
    pruned_exits.extend(over);
    if let Some(in_place) = in_place {
        in_place.mark(workflow, &mut changed);
        pruned_exits = in_place.told(workflow, pruned_exits);
    }
    changed = with_origins(&changed, context.lists);
    keep_origins_of_its_exits(&mut changed);
    let back = matches!(edit, Edit::Replace { .. });
    super::stored::forget_changed(workflow, &mut changed, back);
    let after_prune: BTreeSet<u32> = changed.circle_numbers().into_iter().collect();
    let mut pruned_circles: Vec<u32> = before_prune.difference(&after_prune).copied().collect();
    pruned_circles.retain(|circle| !waits.contains(circle));

    // Rest with a key down is what an end by a press without its circle has.
    let before = in_place.map_or(workflow, |in_place| &in_place.older);
    if let Some(impossible) = super::impossible::brought(before, &changed, edit) {
        return Err(Refused::new(impossible));
    }
    taken_away::refused_by_the_checks(workflow, &changed, &context.checks)?;
    if !gets_its_circle {
        return Err(Refused::new(super::impossible::REST_WITH_KEY));
    }
    if !taken_away::only_removes(edit) {
        taken_away::refused_for_a_circle_that_waits(workflow, &changed, waits, &context.checks)?;
    }
    if let Err(unnamed) = nameable(&changed, context.lists) {
        if nameable(workflow, context.lists).is_ok() {
            return Err(Refused::new(format!("unnamed:{}", unnamed.exit)));
        }
    }
    if let Err(exit) = keys_taken(&changed, context.lists, context.checks.library) {
        if keys_taken(workflow, context.lists, context.checks.library).is_ok() {
            return Err(Refused::new(format!("key-not-taken:{exit}")));
        }
    }
    let never = context.checks.never_post_processes;
    if let Err(code) = carried_out(&changed, context.lists, never) {
        if carried_out(workflow, context.lists, never).is_ok() {
            let of_command = of_end::refused_for_a_command(workflow, &changed, &code);
            return Err(Refused::new(of_command.unwrap_or(code)));
        }
    }
    let told = if changed == *workflow {
        Told::Unchanged
    } else if pruned_exits.is_empty() && pruned_circles.is_empty() {
        Told::Changed
    } else {
        Told::RemovedWith {
            circles: pruned_circles,
            exits: pruned_exits,
            by_command: ByCommand::default(),
        }
    };
    Ok(Edited {
        workflow: changed,
        told,
    })
}

/// The entries `workflow` notes its exits stand for ([`STANDS_FOR`]), by
/// exit id; `None` where it notes none (it is the lists', or of a form
/// before the note). An entry of a kind this build doesn't know (a newer
/// build's) is left out, so its exit stands for nothing here and the
/// workflow doesn't run, while it stays as that build wrote it.
pub fn noted_origins(workflow: &Workflow) -> Option<HashMap<String, Origin>> {
    let Value::Object(noted) = workflow.extra.get(STANDS_FOR)? else {
        return None;
    };
    Some(
        noted
            .iter()
            .filter_map(|(id, origin)| {
                serde_json::from_value(origin.clone())
                    .ok()
                    .map(|origin| (id.clone(), origin))
            })
            .collect(),
    )
}

/// Whether `workflow` notes anything for exit `id`, or for the exit it
/// was added `like`, readable here or not.
fn noted_at_all(workflow: &Workflow, id: &str, like: Option<&str>) -> bool {
    let Some(Value::Object(noted)) = workflow.extra.get(STANDS_FOR) else {
        return false;
    };
    noted.contains_key(id) || like.is_some_and(|like| noted.contains_key(like))
}

/// `workflow` noting the entry each of its exits stands for: as it notes
/// already, else as [`origins_of`] finds it in `lists` by the exit's id
/// (a workflow the lists make now, before its first change).
pub fn with_origins(workflow: &Workflow, lists: &Made) -> Workflow {
    if noted_origins(workflow).is_some() {
        return workflow.clone();
    }
    let origins: std::collections::BTreeMap<String, Origin> =
        origins_of(workflow, lists).into_iter().collect();
    let mut noted = workflow.clone();
    noted.extra.insert(
        STANDS_FOR.to_string(),
        serde_json::to_value(origins).unwrap_or(Value::Null),
    );
    noted
}

/// Leaves in `workflow`'s note only the exits it has.
pub(super) fn keep_origins_of_its_exits(workflow: &mut Workflow) {
    let ids: BTreeSet<String> = workflow.exits.iter().map(|exit| exit.id.clone()).collect();
    if let Some(Value::Object(noted)) = workflow.extra.get_mut(STANDS_FOR) {
        noted.retain(|id, _| ids.contains(id));
    }
}

/// `workflow` without what it notes beside its exits: what it was made
/// from, the entries they stand for, what a choice changed in them and which
/// numbers their states had; to compare two workflows by what they do.
pub fn bare(workflow: &Workflow) -> Workflow {
    let mut workflow = workflow.clone();
    workflow.extra.remove(super::stored::FROM_LISTS);
    workflow.extra.remove(STANDS_FOR);
    workflow.extra.remove(super::stored::BESIDE_CHOICE);
    workflow.extra.remove(drawn::DRAWN);
    workflow
}

/// The entry of the lists each exit of `workflow` stands for. Where the
/// workflow notes them ([`STANDS_FOR`]), as noted, each only while the
/// lists still have it (an entry another way took away stands for
/// nothing, and the workflow doesn't run); else by the exit's id in
/// `lists`, or the one of the exit it was added like. An exit out of a
/// circle without a recording that starts one without either starts under a
/// binding of its own, and one that ends a recording like no other is an end
/// of its own ([`own_end`]).
pub fn origins_of(workflow: &Workflow, lists: &Made) -> HashMap<String, Origin> {
    let noted = noted_origins(workflow);
    let listed = |origin: &Origin| lists.origins.values().any(|other| other == origin);
    let mut origins = HashMap::new();
    let idle = super::without_recording(workflow);
    for exit in &workflow.exits {
        let like = exit.extra.get(LIKE).and_then(Value::as_str);
        let own_start = || {
            let starts = idle.contains(&exit.from)
                && matches!(
                    exit.steps.first().map(|step| &step.action),
                    Some(Action::StartRecording | Action::StartSecret | Action::StartInstruction)
                );
            starts.then(|| Origin::Starts {
                binding_id: decide::own_binding(exit),
            })
        };
        let own = || own_start().or_else(|| own_end::of(exit, &idle));
        // An exit's own note decides, readable here or not; the note of
        // the exit it is like only where it has none of its own.
        let own_noted = noted_at_all(workflow, &exit.id, None);
        let origin = match &noted {
            Some(noted) => match if own_noted {
                noted.get(&exit.id)
            } else {
                like.and_then(|like| noted.get(like))
            } {
                Some(origin) if listed(origin) || own().as_ref() == Some(origin) => {
                    Some(origin.clone())
                }
                Some(_) => None,
                // A note this build can't read (a newer build's kind)
                // stands for nothing, not for a start of its own.
                None if noted_at_all(workflow, &exit.id, like) => None,
                None => own(),
            },
            None => lists
                .origins
                .get(&exit.id)
                .or_else(|| like.and_then(|like| lists.origins.get(like)))
                .cloned()
                .or_else(own),
        };
        if let Some(origin) = origin {
            origins.insert(exit.id.clone(), origin);
        }
    }
    tell_starts_apart(workflow, &mut origins);
    origins
}

/// Gives every further start key of one entry of the lists a binding of its
/// own, as [`second_start`] does for one added now: a workflow stored
/// before that notes the entry for each of them, and its one binding would
/// go to the last. The entry stays with the key that is the lists' own,
/// else with the first one.
fn tell_starts_apart(workflow: &Workflow, origins: &mut HashMap<String, Origin>) {
    let presses = |added: bool| {
        workflow
            .exits_from(REST)
            .filter(move |exit| exit.on == On::Press && exit.extra.contains_key(LIKE) == added)
    };
    let mut bound: BTreeSet<String> = BTreeSet::new();
    for exit in presses(false).chain(presses(true)) {
        let Some(Origin::Starts { binding_id }) = origins.get(&exit.id) else {
            continue;
        };
        if !bound.insert(binding_id.clone()) && starts_openly(&exit.steps) {
            let binding_id = decide::binding_of_exit(&exit.id);
            origins.insert(exit.id.clone(), Origin::Starts { binding_id });
        }
    }
}

/// Whether `steps` start a recording that shows from the press on. Not a
/// secret start, which only a hold shortcut's binding has.
fn starts_openly(steps: &[Step]) -> bool {
    matches!(
        steps.first().map(|step| &step.action),
        Some(Action::StartRecording | Action::StartInstruction)
    )
}

/// `workflow` with the origins of its exits in `lists`, where the app can
/// carry out every exit; else the first exit it can't.
pub fn nameable(workflow: &Workflow, lists: &Made) -> Result<Made, Unnamed> {
    let made = Made {
        workflow: workflow.clone(),
        left_out: lists.left_out.clone(),
        origins: origins_of(workflow, lists),
    };
    let idle = super::without_recording(workflow);
    for exit in &made.workflow.exits {
        decide::of_exit_in(&made, exit, &|circle| idle.contains(&circle))?;
    }
    Ok(made)
}

/// Whether keyboard library `library` takes every key of `workflow` that
/// the workflow the lists make, `lists`, doesn't have: the backends
/// register the lists' keys at their start, each checked and reset where
/// the library can't take it (`shortcut::backend::reset_invalid` in the
/// app), and a pass after it moves a start or an end to the key its
/// workflow gives it (`registration::at_rest_of`,
/// `registration::recording_bindings_of`), which nothing checks then. A
/// key the library refuses would leave that start or end without any key,
/// so a change on the page never brings one. A stored workflow that has
/// one runs all the same, its key not registered: it was changed with
/// another library or on another computer (`stored::runs`).
/// Else the first exit with such a key.
pub fn keys_taken(
    workflow: &Workflow,
    lists: &Made,
    library: crate::settings::KeyboardImplementation,
) -> Result<(), String> {
    let listed = |keys: &str| {
        lists
            .workflow
            .exits
            .iter()
            .filter_map(|exit| exit.keys.as_deref())
            .any(|other| identical_press(other, keys))
    };
    for exit in &workflow.exits {
        if exit.on == On::Command {
            continue;
        }
        let Some(keys) = exit.keys.as_deref() else {
            continue;
        };
        if keys == super::model::OTHER_KEY || listed(keys) {
            continue;
        }
        if !super::registration::library_takes(keys, library) {
            return Err(exit.id.clone());
        }
    }
    Ok(())
}

/// Whether `action` takes the dictation's text where it goes once it is
/// recognized and post-processed (`end_run::plan`).
pub(super) fn delivers(action: &Action) -> bool {
    matches!(
        action,
        Action::Insert | Action::Clipboard | Action::TypeText | Action::SendKey
    )
}

/// Whether `action` sends the text to a language model.
pub(super) fn post_processes(action: &Action) -> bool {
    matches!(
        action,
        Action::PostProcess | Action::PostProcessWithInstruction
    )
}

/// The steps of `exit` the flow runs in its own order, whatever the exit
/// says (stop, recognize, History, …): each action, with the text and key
/// it names; neither post-processing nor what delivers.
fn frame_of(exit: &Exit) -> Vec<(Action, Option<&str>, Option<&str>)> {
    exit.steps
        .iter()
        // The check of the names may be added and taken away as
        // post-processing may: its place is the checks' (`check-names-place`).
        .filter(|step| {
            !delivers(&step.action)
                && !post_processes(&step.action)
                && step.action != Action::CheckNames
        })
        .map(|step| {
            (
                step.action.clone(),
                step.text.as_deref(),
                step.key.as_deref(),
            )
        })
        .collect()
}

/// Whether the app carries out what each exit of `workflow` that ends a
/// recording says, as a dictation's end runs it (`dictation_snapshot`,
/// `end_run`): the steps it runs in its own order (stop, recognize,
/// History) have to be those an exit the lists make for the same entry out
/// of a circle of the same phase has (one end does otherwise in a text
/// recording than after a spoken instruction); post-processing may be
/// added or taken away, as the post-processing of that phase
/// (`PostProcess` in a text recording, `PostProcessWithInstruction` after
/// a spoken instruction), once, right after the recognition, where the
/// lists put it, and never in a profile that never post-processes
/// (`never_post_processes`); what delivers the text (insert, onto the
/// clipboard, a text typed, a key) may be added, taken away and ordered
/// freely after the rest, as far as `end_run::plan` runs it. A step's
/// values may differ: they are read from the exit. Else the first refusal,
/// as a code with the exit's id:
///
/// - `steps-not-carried-out:<exit>`: the steps the flow runs in its own
///   order differ, something delivers before them, or what delivers doesn't
///   plan for another reason than the three below;
/// - `post-process-place:<exit>`: post-processing twice, of the other
///   phase, or elsewhere than right after the recognition;
/// - `post-process-never:<exit>`: post-processing in a profile that never
///   post-processes;
/// - `key-not-pressed:<exit>`: a key after the text this version can't press;
/// - `key-without-insert:<exit>`: a key where the text isn't inserted;
/// - `two-deliveries:<exit>`: the text inserted twice, or inserted and put on
///   the clipboard;
/// - `end-steps-differ:<exit>`: the exits that stand for one end out of
///   circles of one phase don't take the same steps and pieces where one
///   of them was changed ([`alike_within_ends`]).
pub fn carried_out(
    workflow: &Workflow,
    lists: &Made,
    never_post_processes: bool,
) -> Result<(), String> {
    let origins = origins_of(workflow, lists);
    let phases = super::checks::phases_of(workflow);
    let listed_phases = super::checks::phases_of(&lists.workflow);
    for exit in &workflow.exits {
        let Some(origin @ Origin::Ends(_)) = origins.get(&exit.id) else {
            continue;
        };
        let refused = |kind: &str| Err(format!("{kind}:{}", exit.id));
        let own = matches!(origin, Origin::Ends(EndChoice::OfBox(_)));
        let frame = frame_of(exit);
        let phase = phases.get(&exit.from);
        let listed = lists.workflow.exits.iter().any(|listed| {
            lists.origins.get(&listed.id) == Some(origin)
                && listed_phases.get(&listed.from) == phase
                && frame_of(listed) == frame
        });
        if !listed && !(own && own_end::is_framed(exit)) {
            return refused("steps-not-carried-out");
        }
        // What delivers comes after everything else.
        let first_delivery = exit.steps.iter().position(|step| delivers(&step.action));
        if let Some(first) = first_delivery {
            if exit.steps[first..]
                .iter()
                .any(|step| !delivers(&step.action))
            {
                return refused("steps-not-carried-out");
            }
        }
        let at: Vec<usize> = exit
            .steps
            .iter()
            .enumerate()
            .filter(|(_, step)| post_processes(&step.action))
            .map(|(index, _)| index)
            .collect();
        if let Some(&index) = at.first() {
            let kind = if phase == Some(&super::checks::Phase::Instruction) {
                Action::PostProcessWithInstruction
            } else {
                Action::PostProcess
            };
            let after_recognition = index > 0 && exit.steps[index - 1].action == Action::Recognize;
            if at.len() > 1 || exit.steps[index].action != kind || !after_recognition {
                return refused("post-process-place");
            }
            if never_post_processes {
                return refused("post-process-never");
            }
        }
        let delivery: Vec<_> = exit
            .steps
            .iter()
            .filter(|step| delivers(&step.action))
            .cloned()
            .collect();
        if let Err(why) = crate::end_run::plan(&delivery) {
            return refused(delivery_code(&why));
        }
    }
    alike_within_ends(workflow, lists, &origins, &phases, &listed_phases)
}

/// The code a delivery is refused with: each reason a person can do something
/// about has its own, so that the page never names another one's.
fn delivery_code(why: &crate::end_run::Refused) -> &'static str {
    use crate::end_run::Refused as Why;
    match why {
        Why::UnknownKey(_) => "key-not-pressed",
        Why::KeyWithoutInsert => "key-without-insert",
        Why::TwoDeliveries => "two-deliveries",
        Why::UnknownStep(_) | Why::TextWithoutDelivery => "steps-not-carried-out",
    }
}

/// The end a dictation reads an exit's steps by, which stands for `end`
/// out of a circle of `phase`, and whether it reads it after a spoken
/// instruction (`stored::end_steps`): out of a circle where the spoken
/// instruction is recorded, as `end` after an instruction key; out of any
/// other, a secret recording's among them, as `end` itself.
pub(super) fn read_as(
    end: &crate::end_keys::EndChoice,
    phase: Option<&super::checks::Phase>,
) -> (crate::end_keys::EndChoice, bool) {
    let spoken = phase == Some(&super::checks::Phase::Instruction);
    if spoken {
        (end.clone().with_instruction_key(), true)
    } else {
        (end.clone(), false)
    }
}

/// `steps` as an end carries them out: an exit out of a secret recording
/// shows the recording first, which the end needn't, since its recording
/// shows by then.
pub(super) fn as_carried_out(steps: &[Step]) -> &[Step] {
    match steps.first() {
        Some(step) if step.action == Action::RevealRecording => &steps[1..],
        _ => steps,
    }
}

/// Whether the exits a dictation's end reads by one end and phase
/// ([`read_as`]) take one set of steps and pieces wherever one of them
/// differs from the lists' ([`carried_out`]): the run doesn't hand the
/// dictation's end the exit it took, and an end reads the first changed
/// one of them (`stored::end_steps`), whichever was taken, also for a
/// command from outside, which ends a secret and a text recording through
/// one entry, and after an instruction key through the entry it ends a
/// spoken instruction's recording with. A secret recording's exit shows
/// the recording first and is otherwise alike ([`as_carried_out`]). A
/// workflow nobody changed there keeps the lists' exits, which may differ
/// among themselves, since the end reads its entry then. Else
/// `end-steps-differ:<exit>`, the first exit in the order of the circles
/// that differs from the first changed one.
fn alike_within_ends(
    workflow: &Workflow,
    lists: &Made,
    origins: &HashMap<String, Origin>,
    phases: &HashMap<u32, super::checks::Phase>,
    listed_phases: &HashMap<u32, super::checks::Phase>,
) -> Result<(), String> {
    let mut ends: Vec<(&Exit, (crate::end_keys::EndChoice, bool))> = workflow
        .exits
        .iter()
        .filter_map(|exit| match origins.get(&exit.id) {
            Some(Origin::Ends(end)) => Some((exit, read_as(end, phases.get(&exit.from)))),
            _ => None,
        })
        .collect();
    ends.sort_by_key(|(exit, _)| exit.from);
    let changed = |exit: &Exit| {
        !lists.workflow.exits.iter().any(|listed| {
            lists.origins.get(&listed.id) == origins.get(&exit.id)
                && listed_phases.get(&listed.from) == phases.get(&exit.from)
                && listed.steps == exit.steps
                && listed.pieces == exit.pieces
        })
    };
    for (first, read) in ends.iter().filter(|(exit, _)| changed(exit)) {
        if let Some((other, _)) = ends.iter().find(|(other, other_read)| {
            other_read == read
                && (as_carried_out(&other.steps) != as_carried_out(&first.steps)
                    || other.pieces != first.pieces)
        }) {
            return Err(format!("end-steps-differ:{}", other.id));
        }
    }
    Ok(())
}

/// The circles a change makes, by the names it gives them, and the numbers
/// they may not get.
struct News<'a> {
    made: HashMap<u32, u32>,
    taken: &'a [u32],
}

impl News<'_> {
    /// The next free number.
    fn free(&self, workflow: &Workflow) -> u32 {
        workflow
            .free_circles()
            .find(|nr| {
                let made = self.made.values().any(|new| new == nr);
                !made && !self.taken.contains(nr)
            })
            .unwrap_or(REST)
    }
}

/// Carries out `edit` on `workflow`, unchecked.
fn change(workflow: &mut Workflow, edit: &Edit, news: &mut News) -> Result<(), Refused> {
    match edit {
        Edit::SetEvent { exit, on, keys } => {
            let exit = exit_mut(workflow, exit)?;
            exit.on = on.clone();
            exit.keys = keys.as_ref().map(|keys| keys.trim().to_string());
            if exit.on != On::Time {
                exit.ms = None;
            }
        }
        Edit::RenameKey { from, to } => {
            let mut found = false;
            for exit in workflow.exits.iter_mut() {
                if exit.on == On::Command {
                    continue;
                }
                if exit
                    .keys
                    .as_deref()
                    .is_some_and(|keys| identical_press(keys, from))
                {
                    exit.keys = Some(to.trim().to_string());
                    found = true;
                }
            }
            if !found {
                return Err(Refused::new(format!("key-not-found:{from}")));
            }
            // The key a step hands on is the one that was pressed.
            for step in workflow.exits.iter_mut().flat_map(|exit| &mut exit.steps) {
                let named = step.key.as_deref();
                if step.action == Action::PassKey
                    && named.is_some_and(|key| identical_press(key, from))
                {
                    step.key = Some(to.trim().to_string());
                }
            }
        }
        Edit::ChangeKey { exits, keys } => {
            key_of_box::change(workflow, exits, keys)?;
        }
        // Carried out as a whole ([`renamed_instead`], [`own_state::apply`]),
        // never as a part.
        Edit::RenameInstead { .. } | Edit::OwnState { .. } => {
            return Err(Refused::new("unreadable:part"));
        }
        Edit::SetSteps { exit, steps } => exit_mut(workflow, exit)?.steps = steps.clone(),
        Edit::SetPieces { exit, pieces } => exit_mut(workflow, exit)?.pieces = pieces.clone(),
        Edit::SetTarget { exit, to } => {
            let to = circle(workflow, *to, news)?;
            exit_mut(workflow, exit)?.to = to;
        }
        Edit::AddExit {
            from,
            on,
            keys,
            ms,
            to,
            steps,
            like,
        } => {
            let from = circle(workflow, *from, news)?;
            let to = circle(workflow, *to, news)?;
            if let Some(ms) = ms {
                hold_ms_in_range(*ms)?;
            }
            let mut extra = Extra::new();
            if let Some(like) = like {
                let Some(liked) = workflow.exits.iter().find(|exit| &exit.id == like) else {
                    return Err(Refused::new(format!("exit-not-found:{like}")));
                };
                // An exit added like one added like another stands for
                // that other's entry; like one with an end of its own, it
                // gets one too.
                let its_own = !noted_at_all(workflow, like, None)
                    && own_end::of(liked, &super::without_recording(workflow)).is_some();
                let of = liked.extra.get(LIKE).cloned();
                if !its_own {
                    let of = of.unwrap_or_else(|| Value::String(like.clone()));
                    extra.insert(LIKE.to_string(), of);
                }
            }
            let id = fresh_id(workflow);
            // What becomes of the pieces is part of what it does.
            let pieces = like
                .as_ref()
                .and_then(|like| workflow.exits.iter().find(|exit| &exit.id == like))
                .and_then(|exit| exit.pieces.clone());
            // It stands for the entry the exit it is like stands for; a
            // second start key for one of its own.
            let own = second_start(workflow, from, on, steps, like.as_deref());
            if let (Some(like), Some(Value::Object(noted))) =
                (like, workflow.extra.get_mut(STANDS_FOR))
            {
                let origin = if own {
                    serde_json::to_value(Origin::Starts {
                        binding_id: decide::binding_of_exit(&id),
                    })
                    .ok()
                } else {
                    noted.get(like).cloned()
                };
                if let Some(origin) = origin {
                    noted.insert(id.clone(), origin);
                }
            }
            workflow.exits.push(Exit {
                id,
                from,
                on: on.clone(),
                keys: keys.as_ref().map(|keys| keys.trim().to_string()),
                ms: if *on == On::Time { *ms } else { None },
                to,
                steps: steps.clone(),
                pieces,
                extra,
            });
        }
        Edit::RemoveExit { exit } => {
            let before = workflow.exits.len();
            workflow.exits.retain(|other| &other.id != exit);
            if workflow.exits.len() == before {
                return Err(Refused::new(format!("exit-not-found:{exit}")));
            }
        }
        Edit::SetHoldMs { ms } => {
            hold_ms_in_range(*ms)?;
            workflow.hold_ms = *ms;
        }
        Edit::SetExitMs { exit, ms } => {
            if let Some(ms) = ms {
                hold_ms_in_range(*ms)?;
            }
            let exit = exit_mut(workflow, exit)?;
            if exit.on != On::Time {
                return Err(Refused::new(format!("ms-only-for-time:{}", exit.id)));
            }
            exit.ms = *ms;
        }
        Edit::SetStepsOfEnd { exit, steps } => exit_mut(workflow, exit)?.steps = steps.clone(),
        Edit::SetPiecesOfEnd { exit, pieces } => exit_mut(workflow, exit)?.pieces = pieces.clone(),
        Edit::SetEarlierDictations { value } => workflow.defaults.earlier_dictations = *value,
        Edit::SetDefaultPieces { pieces } => workflow.defaults.pieces = pieces.clone(),
        Edit::SetCircleName { circle: nr, name } => {
            let nr = circle(workflow, *nr, news)?;
            if nr == REST {
                return Err(Refused::new("circle-name-of-rest"));
            }
            let name = name.as_deref().unwrap_or_default().trim();
            if name.chars().count() > CIRCLE_NAME_MAX {
                return Err(Refused::new(format!(
                    "circle-name-too-long:{CIRCLE_NAME_MAX}"
                )));
            }
            if name.is_empty() {
                workflow.circle_names.remove(&nr);
            } else {
                workflow.circle_names.insert(nr, name.to_string());
            }
        }
        Edit::Several { edits } => {
            for edit in edits {
                change(workflow, edit, news)?;
            }
        }
        Edit::Replace {
            workflow: value, ..
        } => {
            let mut replaced = Workflow::from_json(value)
                .map_err(|reason| Refused::new(format!("unreadable:{reason}")))?;
            replaced.extra.remove(super::stored::FROM_LISTS);
            *workflow = replaced;
        }
    }
    Ok(())
}

/// Whether an exit out of circle `from` on a press, with `steps`, added
/// `like` another, starts a recording at rest as an entry of the lists for
/// which a press at rest stands already. An entry has one binding, and a
/// binding one combination: standing for that entry too, the new key would
/// take it from the key that is there. So it starts under a binding of its
/// own (`decide::binding_of_exit`), unless it starts secretly
/// ([`starts_openly`]).
fn second_start(
    workflow: &Workflow,
    from: u32,
    on: &On,
    steps: &[Step],
    like: Option<&str>,
) -> bool {
    if from != REST || *on != On::Press || !starts_openly(steps) {
        return false;
    }
    let noted = noted_origins(workflow).unwrap_or_default();
    let Some(origin @ Origin::Starts { .. }) = like.and_then(|like| noted.get(like)) else {
        return false;
    };
    workflow
        .exits_from(REST)
        .any(|exit| exit.on == On::Press && noted.get(&exit.id) == Some(origin))
}

/// Whether every hold time of `changed` is one the page takes, or one of
/// `before` has in the same place: the workflow before the change, and
/// the one the lists make, whose hold time the settings may hold outside
/// the page's range (undo, [`Edit::Replace`], brings such a one back).
fn times_in_range(before: &[&Workflow], changed: &Workflow) -> Result<(), Refused> {
    if !before
        .iter()
        .any(|before| before.hold_ms == changed.hold_ms)
    {
        hold_ms_in_range(changed.hold_ms)?;
    }
    for exit in &changed.exits {
        let Some(ms) = exit.ms else { continue };
        let had = before.iter().any(|before| {
            before
                .exits
                .iter()
                .any(|other| other.id == exit.id && other.ms == Some(ms))
        });
        if !had {
            hold_ms_in_range(ms)?;
        }
    }
    Ok(())
}

/// The hold time `ms` where the page takes it.
fn hold_ms_in_range(ms: u64) -> Result<(), Refused> {
    if (HOLD_MS_MIN..=HOLD_MS_MAX).contains(&ms) {
        Ok(())
    } else {
        Err(Refused::new(format!(
            "hold-time-out-of-range:{HOLD_MS_MIN}-{HOLD_MS_MAX}"
        )))
    }
}

fn exit_mut<'w>(workflow: &'w mut Workflow, id: &str) -> Result<&'w mut Exit, Refused> {
    workflow
        .exits
        .iter_mut()
        .find(|exit| exit.id == id)
        .ok_or_else(|| Refused::new(format!("exit-not-found:{id}")))
}

/// The number of `target` in `workflow`: a circle it has, or a new one.
fn circle(workflow: &Workflow, target: Target, news: &mut News) -> Result<u32, Refused> {
    match target {
        Target::Circle(nr) => {
            if workflow.circle_numbers().contains(&nr) || news.made.values().any(|new| *new == nr) {
                Ok(nr)
            } else {
                Err(Refused::new(format!("circle-not-found:{nr}")))
            }
        }
        Target::New(k) => {
            if let Some(nr) = news.made.get(&k) {
                return Ok(*nr);
            }
            let nr = news.free(workflow);
            news.made.insert(k, nr);
            Ok(nr)
        }
    }
}

/// An exit id no exit of `workflow` has.
pub(super) fn fresh_id(workflow: &Workflow) -> String {
    (1..)
        .map(|n| format!("w{n}"))
        .find(|id| workflow.exits.iter().all(|exit| &exit.id != id))
        .unwrap_or_default()
}

/// The circles the exits of `workflow` lead to from rest, but for those `without`.
pub(super) fn reached(workflow: &Workflow, without: &BTreeSet<String>) -> BTreeSet<u32> {
    let mut reached: BTreeSet<u32> = BTreeSet::from([REST]);
    loop {
        let more: Vec<u32> = workflow
            .exits
            .iter()
            .filter(|exit| reached.contains(&exit.from) && !reached.contains(&exit.to))
            .filter(|exit| !without.contains(&exit.id))
            .map(|exit| exit.to)
            .collect();
        if more.is_empty() {
            return reached;
        }
        reached.extend(more);
    }
}

/// Takes every exit out of a circle no way from rest reaches, and the
/// name of every circle that is gone; returns the exits' ids.
pub(super) fn prune(workflow: &mut Workflow) -> Vec<String> {
    let reached = reached(workflow, &BTreeSet::new());
    let mut gone = Vec::new();
    workflow.exits.retain(|exit| {
        let stays = reached.contains(&exit.from);
        if !stays {
            gone.push(exit.id.clone());
        }
        stays
    });
    // A name left behind would go to the next circle that gets the number.
    let circles = workflow.circle_numbers();
    workflow
        .circle_names
        .retain(|circle, _| circles.contains(circle));
    gone
}

pub(super) mod key_of_box;
pub mod of_end;
pub(crate) mod own_end;
mod own_state;
pub(super) mod taken_away;

#[cfg(test)]
mod tests;
