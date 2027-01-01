//! What a change of the lists or of the choice when a dictation is
//! post-processed says of a workflow a person drew: only that change is put
//! into it ([`carried`]), and every state, name and box it doesn't name stays
//! as it is. The lists never make such a workflow anew.
//!
//! For each box the lists' workflow of before and that of now are asked what
//! they say for the same entry in the same phase of a recording; the box gets
//! the difference and nothing else:
//!
//! - what differs is one of three parts, each on its own: whether and how the
//!   text is post-processed (with the check of the names, which stands in its
//!   place), what takes the text where it goes, and the rule for the pieces.
//!   A part the person drew otherwise than the lists had it isn't
//!   overwritten: the change can't be said there;
//! - the choice when a dictation is post-processed: "Always" has every end do
//!   so, "Never" none, "On Request" those that ask for it. What the person
//!   drew at a box otherwise than the lists had it, a prompt of its own or no
//!   post-processing at all, is remembered beside the boxes ([`BESIDE_CHOICE`])
//!   and there again with the choice it was drawn beside, however many
//!   choices came between;
//! - an end shortcut that is new ends every recording the lists have an end
//!   for: it gets a box in each such state its key can be pressed in, one a
//!   person drew without any of the lists' ends too. The box is the lists' own
//!   for that phase, whatever a person made of the other ends' boxes, which
//!   stay as they are. The ends the lists had before get no box with it: one
//!   that isn't in a state may have been taken away there. A spoken
//!   instruction a person drew beside lists without a shortcut for one gets
//!   none: the lists say nothing of an end there. Where the key has a box of
//!   the person's own already, nobody says which of the two is meant; only in
//!   a recording of their own one that ends it stays without a question;
//! - one taken away loses its boxes where they are the lists' own or do what
//!   another end does in that phase, and with them goes what one no longer gets
//!   to from rest, as on the page; one with another key gets it at its boxes.
//!   A box with a key the person added loses the lists' alone, here and where
//!   that key goes up, and is an end of its own from then on;
//! - a start, hold or instruction shortcut that is new or gone, or has
//!   another key than one it shared it with, changes which states there are:
//!   only the person can say that, in the drawing.
//!
//! `None` where the change can't be said so; then it isn't made
//! ([`super::keep_changed`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{body, readers, Making, Reader};
use crate::end_keys::{EndChoice, EndKey};
use crate::end_steps::append_typed;
use crate::json_conversion::Serde;
use crate::key_sides::{identical_press, same_press};
use crate::profiles::ProfileValues;
use crate::settings::PostProcessMode;
use crate::workflow::change::{brings_a_fault, leave_reached};
use crate::workflow::checks::{phases_of, CheckContext, Phase, Phases};
use crate::workflow::complete::{changing::waits, led_through};
use crate::workflow::edit::of_end::{ended_as, stand_alone};
use crate::workflow::edit::{
    change_keys, delivers, fresh_id, is_on, keep_origins_of_its_exits, origins_of, post_processes,
    with_origins, EditContext, STANDS_FOR,
};
use crate::workflow::ends::new_end_appends_typed;
use crate::workflow::from_lists::{Made, Origin};
use crate::workflow::happening::happening;
use crate::workflow::keys::can_press;
use crate::workflow::model::{
    Action, Exit, On, PiecesOverride, Step, Trigger, Workflow, OTHER_KEY, REST,
};

/// The field of a stored workflow that says, by a box's id, what the person
/// drew there before the choice when a dictation is post-processed changed it
/// ([`Own`]). Only a change of that choice reads it: what runs, is checked and
/// is shown are the boxes alone. An older app keeps it as a field it doesn't
/// know.
pub(in crate::workflow) const BESIDE_CHOICE: &str = "beside_choice";

/// How a person drew a box to post-process, otherwise than the lists had it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Own {
    /// The choice it was drawn beside.
    choice: PostProcessMode,
    steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pieces: Option<PiecesOverride>,
    /// What the choices since made of it: once it is something else, the
    /// person changed the box again and this counts no more.
    left: Vec<Step>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    left_pieces: Option<PiecesOverride>,
}

type Remembered = BTreeMap<String, Own>;

fn remembered(workflow: &Workflow) -> Remembered {
    let noted = workflow.extra.get(BESIDE_CHOICE).cloned();
    noted
        .and_then(|noted| serde_json::from_value(noted).ok())
        .unwrap_or_default()
}

/// Whether `workflow` remembers more than its boxes say: the lists don't say
/// all of it then, even where the boxes are what they make.
pub(super) fn remembers(workflow: &Workflow) -> bool {
    !remembered(workflow).is_empty()
}

/// Forgets in `now`, `before` changed in the diagram, what was drawn beside
/// another choice at each box that is gone or ends otherwise: what stands
/// there is what the person drew last. A workflow put back whole (`back`)
/// brings its own memory.
pub(in crate::workflow) fn forget_changed(before: &Workflow, now: &mut Workflow, back: bool) {
    let mut own = remembered(now);
    if own.is_empty() {
        return;
    }
    let of = |workflow: &Workflow, id: &str| {
        let mut exits = workflow.exits.iter();
        let exit = exits.find(|exit| exit.id == id)?;
        Some((exit.steps.clone(), exit.pieces.clone(), exit.to))
    };
    own.retain(|id, _| {
        let is = of(now, id);
        is.is_some() && (back || is == of(before, id))
    });
    note(now, own);
}

/// Notes `own` in `workflow`.
fn note(workflow: &mut Workflow, own: Remembered) {
    workflow.extra.remove(BESIDE_CHOICE);
    if !own.is_empty() {
        let noted = serde_json::to_value(own).unwrap_or(Value::Null);
        workflow.extra.insert(BESIDE_CHOICE.to_string(), noted);
    }
}

/// The lists' workflow with the phase of a recording in each of its states.
struct Listed {
    made: Made,
    phases: Phases,
}

impl Listed {
    fn of(made: Made) -> Self {
        let phases = phases_of(&made.workflow);
        Self { made, phases }
    }

    fn has(&self, origin: &Origin) -> bool {
        self.made.origins.values().any(|other| other == origin)
    }

    /// Whether these lists have `origin` no more, which those of `was` had.
    fn lost(&self, origin: &Origin, was: &Self) -> bool {
        was.has(origin) && !self.has(origin)
    }

    /// The box for `origin` out of a state of `phase`: for a command from
    /// outside that command's, since two commands may end by one entry.
    fn exit(&self, origin: &Origin, phase: Option<&Phase>, like: &Exit) -> Option<&Exit> {
        let of_it = |exit: &&Exit| {
            self.made.origins.get(&exit.id) == Some(origin) && self.phases.get(&exit.from) == phase
        };
        let named = |exit: &Exit| exit.keys_as(str::to_string);
        let same = |exit: &&Exit| {
            exit.on == like.on && (exit.on != On::Command || named(exit) == named(like))
        };
        let exits = || self.made.workflow.exits.iter().filter(of_it);
        exits().find(same).or_else(|| exits().next())
    }

    /// The phase in which the box for `origin` does what `drawn` does.
    fn phase_like(&self, origin: &Origin, drawn: &Exit) -> Option<&Phase> {
        let mut exits = self.made.workflow.exits.iter();
        let like = exits.find(|exit| {
            self.made.origins.get(&exit.id) == Some(origin) && exit.steps == drawn.steps
        });
        self.phases.get(&like?.from)
    }

    /// The box out of a state of `phase` on a press of the key of `origin`.
    fn pressed(&self, origin: &Origin, phase: Option<&Phase>) -> Option<&Exit> {
        let mut exits = self.made.workflow.exits.iter();
        exits.find(|exit| {
            on_press(exit)
                && self.made.origins.get(&exit.id) == Some(origin)
                && self.phases.get(&exit.from) == phase
        })
    }
}

/// `workflow`, one a person drew beside the lists of `then`, with what those
/// of `now` say otherwise; `None` where that can't be said in it (module
/// comment). `making`: what the lists' workflows are made with. Only an end the
/// lists have new, or on another key, is led through its key's release, as
/// they draw it.
pub(super) fn carried(
    workflow: &Workflow,
    then: &ProfileValues,
    now: &ProfileValues,
    making: &Making<Serde>,
) -> Option<Workflow> {
    // The switch of the names' check is no part of the change.
    let then = &ProfileValues {
        word_list_llm_check: now.word_list_llm_check,
        ..then.clone()
    };
    if has_other_states(then, now) {
        return None;
    }
    let reader = readers(
        workflow,
        then,
        making.hold_ms,
        making.platform,
        making.library,
    );
    let Reader {
        platform, library, ..
    } = reader;
    let was = Listed::of(reader.made);
    let is = Listed::of(super::from_lists(now, making.hold_ms, platform, library));
    let choice = (then.post_process_mode != now.post_process_mode).then_some(now.post_process_mode);

    let mut own = remembered(workflow);
    let before = with_origins(&body(workflow), &was.made);
    let mut next = before.clone();
    // Where an end leads that leads to rest: there, or where its key goes up.
    let mut rests = waits(&next);
    rests.push(REST);
    let mut origins = origins_of(&next, &was.made);
    // A box a change gave an end of its own follows a choice as the end it was.
    for exit in &next.exits {
        let origin = origins.get_mut(&exit.id);
        if let (Some(origin @ Origin::Ends(EndChoice::OfBox(_))), Some(end)) =
            (origin, ended_as(exit))
        {
            *origin = Origin::Ends(end);
        }
    }
    let phases = phases_of(&next);
    let (mut left, mut led) = keys_moved(&mut next, &origins, &rests, then, now)?;
    let gone = keys_gone(&next, &origins, &phases, &rests, &was, &is)?;

    let new = new_boxes(&next, &origins, &phases, then, now, &is)?;
    for exit in &mut next.exits {
        let origin = origins.get(&exit.id);
        let Some(origin) = origin.filter(|origin| !is.lost(origin, &was)) else {
            continue;
        };
        if !matches!(origin, Origin::Ends(_)) {
            continue;
        }
        // Where nothing leads to its state, the lists' box that does the same
        // says which one it was drawn in.
        let phase = phases
            .get(&exit.from)
            .or_else(|| was.phase_like(origin, exit));
        // One the lists had no box for in this phase wasn't carried out.
        let Some(listed) = was.exit(origin, phase, exit) else {
            continue;
        };
        let says = is.exit(origin, phase, exit)?;
        // The choice is none for what follows a spoken instruction.
        let choice = choice.filter(|_| phase != Some(&Phase::Instruction));
        let (steps, pieces) = match choice.and_then(|choice| {
            let beside = (then.post_process_mode, choice);
            chosen(exit, listed, says, beside, &mut own)
        }) {
            Some(by_choice) => merged(&by_choice, says, says)?,
            None => merged(exit, listed, says)?,
        };
        (exit.steps, exit.pieces) = (steps, pieces);
    }
    left.extend(take(&mut next, &gone));
    let lost = origins.iter().filter(|(_, origin)| is.lost(origin, &was));
    lost.for_each(|(id, _)| stand_alone(&mut next, id));
    idle_again(&mut next, &left, &phases, &is);
    if !new.is_empty() {
        led.extend(add(&mut next, new, &is)?);
    }
    next = led_through(&next, &led);
    if !gone.is_empty() {
        leave_reached(&mut next);
    }
    keep_origins_of_its_exits(&mut next);
    own.retain(|id, _| next.exits.iter().any(|exit| exit.id == *id));
    note(&mut next, own);
    let beside = |lists, values: &ProfileValues| {
        let mut checks = CheckContext::new(making.platform, making.library);
        checks.never_post_processes = values.post_process_mode == PostProcessMode::Never;
        EditContext { checks, lists }
    };
    let (then, now) = (beside(&was.made, then), beside(&is.made, now));
    (!brings_a_fault((&before, &then), (&next, &now))).then_some(next)
}

/// Whether a start, hold or instruction shortcut is new in `now`, or on another
/// key (all that share a key and change it together were renamed before,
/// `beside_lists::with_renames`).
fn has_other_states(then: &ProfileValues, now: &ProfileValues) -> bool {
    fn of(values: &ProfileValues) -> impl Iterator<Item = (u8, &String, &String)> {
        let starts = values.start_keys.iter();
        let starts = starts.map(|key| (0, &key.id, &key.shortcut));
        let ends = values.hold_keys.iter().map(|key| (1, key));
        let ends = ends.chain(values.instruction_keys.iter().map(|key| (2, key)));
        starts.chain(ends.map(|(list, key)| (list, &key.id, &key.shortcut)))
    }
    of(now).any(|(list, id, is)| {
        let was = of(then).find(|(of, known, _)| (*of, *known) == (list, id));
        was.map_or(!is.trim().is_empty(), |(.., was)| !identical_press(is, was))
    })
}

/// Which key left which state, and which boxes lead to rest anew.
type Moved = (Vec<(u32, String)>, Vec<String>);

/// Gives the boxes of each end shortcut its other key, and says what that moved;
/// `None` where one can't have it.
fn keys_moved(
    workflow: &mut Workflow,
    origins: &HashMap<String, Origin>,
    rests: &[u32],
    then: &ProfileValues,
    now: &ProfileValues,
) -> Option<Moved> {
    let (mut left, mut led) = (Vec::new(), Vec::new());
    for EndKey { id, shortcut, .. } in &then.end_keys {
        let is = now.end_keys.iter().find(|end| end.id == *id);
        let is = is.map(|end| end.shortcut.trim());
        let Some(is) = is.filter(|is| !identical_press(shortcut, is)) else {
            continue;
        };
        let origin = Origin::Ends(EndChoice::Key(id.clone()));
        let its = |exit: &Exit| {
            on_press(exit) && origins.get(&exit.id) == Some(&origin) && is_on(exit, shortcut)
        };
        let from = workflow.exits.iter().filter(|exit| its(exit));
        let from: Vec<u32> = from.map(|exit| exit.from).collect();
        // Drawn on another key, the end keeps that one, and the lists would
        // say another.
        if from.is_empty() {
            return None;
        }
        for circle in from {
            make_room(workflow, origins, circle, is)?;
            left.push((circle, shortcut.trim().to_string()));
        }
        for exit in workflow.exits.iter_mut().filter(|exit| its(exit)) {
            exit.rename_keys(|keys| identical_press(keys, shortcut).then(|| is.to_string()));
            if rests.contains(&exit.to) {
                exit.to = REST;
                led.push(exit.id.clone());
            }
        }
    }
    Some((left, led))
}

/// The keys down in state `circle`: those it waits for to go up or to be held.
fn held_in(workflow: &Workflow, circle: u32) -> impl Iterator<Item = &str> {
    workflow
        .triggers_from(circle)
        .filter(|exit| matches!(exit.on, On::Release | On::Time))
        .filter_map(|exit| exit.keys)
}

/// Where an end went from a state (`left`), or to another key, whose key
/// starts or holds a recording too, that key does nothing there again, as the
/// lists of now draw it.
fn idle_again(workflow: &mut Workflow, left: &[(u32, String)], phases: &Phases, is: &Listed) {
    for (circle, keys) in left {
        let on = |exit: &Exit, from: u32| {
            exit.from == from && on_press(exit) && keys != OTHER_KEY && is_on(exit, keys)
        };
        let listed = is.made.workflow.exits.iter().any(|exit| {
            on(exit, exit.from)
                && exit.steps.is_empty()
                && exit.to == exit.from
                && is.phases.get(&exit.from) == phases.get(circle)
        });
        if !listed
            || !can_press(held_in(workflow, *circle), keys)
            || workflow.exits.iter().any(|exit| on(exit, *circle))
        {
            continue;
        }
        let id = fresh_id(workflow);
        let idle = Exit::new(id, *circle, On::Press, Some(keys.clone()), *circle);
        workflow.exits.push(idle);
    }
}

/// Takes the box for `keys` out of state `circle` that does nothing, as the
/// lists draw every key that means nothing there; `None` where the key does
/// something.
fn make_room(
    workflow: &mut Workflow,
    origins: &HashMap<String, Origin>,
    circle: u32,
    keys: &str,
) -> Option<()> {
    let there = |exit: &Exit| exit.from == circle && presses(exit, keys);
    let idles =
        |exit: &Exit| exit.to == circle && exit.steps.is_empty() && !origins.contains_key(&exit.id);
    if workflow
        .exits
        .iter()
        .any(|exit| there(exit) && !idles(exit))
    {
        return None;
    }
    workflow.exits.retain(|exit| !there(exit));
    Some(())
}

/// The keys of the end shortcuts the lists have no more, each at its boxes, by
/// their names ([`Trigger::name`]): a box with a key a person added beside it stays with that one. `None` where the
/// person drew a box otherwise that has no other key, or where another entry is
/// gone that a box stands for.
fn keys_gone(
    workflow: &Workflow,
    origins: &HashMap<String, Origin>,
    phases: &Phases,
    rests: &[u32],
    was: &Listed,
    is: &Listed,
) -> Option<HashSet<String>> {
    let to = |exit: &Exit| match rests.contains(&exit.to) {
        true => REST,
        false => exit.to,
    };
    let mut gone = HashSet::new();
    for exit in &workflow.exits {
        let origin = origins.get(&exit.id);
        let Some(origin) = origin.filter(|origin| is.lost(origin, was)) else {
            continue;
        };
        let Origin::Ends(EndChoice::Key(_)) = origin else {
            return None;
        };
        let listed = was.exit(origin, phases.get(&exit.from), exit)?;
        let its = |key: &Trigger| key.keys.is_some_and(|keys| is_on(listed, keys));
        let added = exit.triggers().any(|key| !its(&key));
        let as_listed = exit.on == listed.on
            && !added
            && exit.steps == listed.steps
            && exit.pieces == listed.pieces
            && to(exit) == REST;
        // What another end does in that phase too, as one the lists had new.
        let phase = phases.get(&exit.from);
        let as_another = workflow.exits.iter().any(|other| {
            let end = origins.get(&other.id);
            phases.get(&other.from) == phase
                && on_press(other)
                && matches!(end, Some(end @ Origin::Ends(EndChoice::Key(_))) if is.has(end))
                && (to(other), &other.steps, &other.pieces) == (to(exit), &exit.steps, &exit.pieces)
        });
        if !as_listed && !(on_press(exit) && (added || as_another)) {
            return None;
        }
        let its = exit.triggers().filter(its);
        gone.extend(its.map(|key| key.name().into_owned()));
    }
    Some(gone)
}

/// Takes the keys `gone`, by their names, from their boxes in `workflow`, and also
/// from those that wait for one to go up or to be held, where it can't be down
/// any more; which left which state. A state nothing leads to any more stays as
/// it is.
fn take(workflow: &mut Workflow, gone: &HashSet<String>) -> Vec<(u32, String)> {
    let goes = workflow.triggers();
    let goes = goes.filter(|key| gone.contains(&*key.name()));
    let left = goes.filter_map(|key| Some((key.from, key.keys?.to_string())));
    let left: Vec<(u32, String)> = left.collect();
    if left.is_empty() {
        return left;
    }
    let could = happening(workflow).unwrap_or_default();
    without(workflow, |key| gone.contains(&*key.name()));
    let never = &could - &happening(workflow).unwrap_or_else(|| could.clone());
    let reached = phases_of(workflow);
    without(workflow, |key| {
        let its = |keys| left.iter().any(|(_, its)| identical_press(its, keys));
        matches!(key.on, On::Release | On::Time)
            && key.keys.is_some_and(its)
            && never.contains(&*key.name())
            && reached.get(&key.from).is_some()
    });
    left
}

/// Takes each key of `workflow` that `goes` from its box, the box too where it
/// was the last.
fn without(workflow: &mut Workflow, goes: impl Fn(&Trigger) -> bool) {
    for exit in workflow.exits.clone() {
        let (went, stay): (Vec<Trigger>, Vec<Trigger>) = exit.triggers().partition(&goes);
        let keys = stay.iter().filter_map(|key| key.keys);
        let keys: Vec<String> = keys.map(str::to_string).collect();
        if stay.is_empty() {
            workflow.exits.retain(|other| other.id != exit.id);
        } else if !went.is_empty() {
            let _ = change_keys(workflow, &[exit.id], |exit| exit.set_keys(keys.clone()));
        }
    }
}

/// A box to add.
struct NewBox {
    origin: Origin,
    from: u32,
    keys: String,
    steps: Vec<Step>,
    pieces: Option<PiecesOverride>,
}

fn on_press(exit: &Exit) -> bool {
    exit.on == On::Press
}

/// Whether `exit` waits for a press of `keys`.
fn presses(exit: &Exit, keys: &str) -> bool {
    let its = |other: &str| other != OTHER_KEY && same_press(other, keys);
    on_press(exit) && exit.triggers().any(|key| key.keys.is_some_and(its))
}

/// Whether a person drew a box in state `circle` that ends the recording on a
/// press of `keys`.
fn ends_there(workflow: &Workflow, circle: u32, keys: &str) -> bool {
    workflow.exits_from(circle).any(|exit| {
        presses(exit, keys)
            && exit
                .steps
                .iter()
                .any(|step| step.action == Action::StopRecording)
    })
}

/// The boxes of the end shortcuts the lists have new, each as the lists have
/// it; `None` where one goes nowhere.
fn new_boxes(
    workflow: &Workflow,
    origins: &HashMap<String, Origin>,
    phases: &Phases,
    then: &ProfileValues,
    now: &ProfileValues,
    is: &Listed,
) -> Option<Vec<NewBox>> {
    let is_new = |id: &str| !then.end_keys.iter().any(|end| end.id == id);
    let mut new = Vec::new();
    for end in now.end_keys.iter().filter(|end| is_new(&end.id)) {
        let origin = Origin::Ends(EndChoice::Key(end.id.clone()));
        // One the lists themselves leave out has no box there either.
        if !is.has(&origin) {
            continue;
        }
        let keys = end.shortcut.trim();
        let of_a_key = |exit: &Exit| {
            on_press(exit) && matches!(origins.get(&exit.id), Some(Origin::Ends(EndChoice::Key(_))))
        };
        let mut any = false;
        for circle in workflow.circle_numbers() {
            let Some(listed) = is.pressed(&origin, phases.get(&circle)) else {
                continue;
            };
            let beside_others = workflow.exits_from(circle).any(of_a_key);
            if !can_press(held_in(workflow, circle), keys)
                || (!beside_others && ends_there(workflow, circle, keys))
            {
                continue;
            }
            any = true;
            new.push(NewBox {
                origin: origin.clone(),
                from: circle,
                keys: keys.to_string(),
                steps: listed.steps.clone(),
                pieces: listed.pieces.clone(),
            });
        }
        if !any {
            return None;
        }
    }
    Some(new)
}

/// Puts `new` into `workflow`, each noted with the entry it stands for; their
/// ids.
fn add(workflow: &mut Workflow, new: Vec<NewBox>, is: &Listed) -> Option<Vec<String>> {
    let mut ids = Vec::new();
    let appends = new_end_appends_typed(workflow);
    for mut one in new {
        if !appends {
            append_typed(&mut one.steps, false);
        }
        let origins = origins_of(workflow, &is.made);
        make_room(workflow, &origins, one.from, &one.keys)?;
        let id = fresh_id(workflow);
        if let Some(Value::Object(noted)) = workflow.extra.get_mut(STANDS_FOR) {
            noted.insert(id.clone(), serde_json::to_value(&one.origin).ok()?);
        }
        ids.push(id.clone());
        let mut exit = Exit::new(id, one.from, On::Press, Some(one.keys), REST);
        (exit.steps, exit.pieces) = (one.steps, one.pieces);
        workflow.exits.push(exit);
    }
    Some(ids)
}

/// Whether `step` post-processes or stands in the place of it.
fn is_middle(step: &Step) -> bool {
    post_processes(&step.action) || step.action == Action::CheckNames
}

fn part(steps: &[Step], of: impl Fn(&Step) -> bool) -> Vec<Step> {
    steps.iter().filter(|step| of(step)).cloned().collect()
}

fn any_post_processing(steps: &[Step]) -> bool {
    steps.iter().any(|step| post_processes(&step.action))
}

/// `steps`, a box's, with `middle` for how it post-processes; `None` where
/// nothing is recognized there.
fn with_middle(steps: &[Step], middle: Vec<Step>) -> Option<Vec<Step>> {
    let mut steps = steps.to_vec();
    if part(&steps, is_middle) != middle {
        steps.retain(|step| !is_middle(step));
        let at = steps
            .iter()
            .position(|step| step.action == Action::Recognize)?;
        steps.splice(at + 1..at + 1, middle);
    }
    Some(steps)
}

/// The box `drawn` once the choice when a dictation is post-processed went
/// from the first to the second of `choices`, where the person drew it
/// otherwise than the lists had it, `was`, now or beside an earlier choice
/// (`own`, kept up here); `None` where it is as they had it, and they say
/// what it does by `is`.
fn chosen(
    drawn: &Exit,
    was: &Exit,
    is: &Exit,
    choices: (PostProcessMode, PostProcessMode),
    own: &mut Remembered,
) -> Option<Exit> {
    let (before, now) = choices;
    let of = |exit: &Exit| part(&exit.steps, is_middle);
    let kept = own.remove(&drawn.id);
    let kept = kept.filter(|own| own.left == of(drawn) && own.left_pieces == drawn.pieces);
    let mut kept = kept.or_else(|| {
        (of(drawn) != of(was) || drawn.pieces != was.pieces).then(|| Own {
            choice: before,
            steps: of(drawn),
            pieces: drawn.pieces.clone(),
            left: Vec::new(),
            left_pieces: None,
        })
    })?;
    let mut next = drawn.clone();
    if now == kept.choice {
        next.steps = with_middle(&drawn.steps, kept.steps)?;
        next.pieces = kept.pieces;
        return Some(next);
    }
    let did = any_post_processing(&kept.steps);
    let says = of(is);
    let asks = match now {
        PostProcessMode::Never => false,
        PostProcessMode::Always => true,
        // Taken away where every dictation is post-processed, it isn't
        // asked for either.
        PostProcessMode::WithInstructionKey => {
            any_post_processing(&says) && (did || kept.choice == PostProcessMode::Never)
        }
    };
    let middle = match (asks, did) {
        (true, true) | (false, false) => kept.steps.clone(),
        _ if any_post_processing(&says) == asks => says,
        _ => Vec::new(),
    };
    next.pieces = match middle == kept.steps || kept.pieces != was.pieces {
        true => kept.pieces.clone(),
        false => is.pieces.clone(),
    };
    next.steps = with_middle(&drawn.steps, middle)?;
    (kept.left, kept.left_pieces) = (of(&next), next.pieces.clone());
    own.insert(drawn.id.clone(), kept);
    Some(next)
}

/// What the box `drawn` does once the lists say `is` where they said `was`;
/// `None` where the person drew otherwise what changes.
fn merged(drawn: &Exit, was: &Exit, is: &Exit) -> Option<(Vec<Step>, Option<PiecesOverride>)> {
    let of = |exit: &Exit| part(&exit.steps, is_middle);
    let (had, has) = (of(drawn), post_processing(&of(drawn), &of(was), &of(is))?);
    // Whether it appends what was typed, the person says, never the lists.
    let takes = |exit: &Exit| {
        let mut steps = part(&exit.steps, |step| delivers(&step.action));
        append_typed(&mut steps, false);
        steps
    };
    let (took, takes_now) = (
        takes(drawn),
        one_of(&takes(drawn), &takes(was), &takes(is))?,
    );
    let any = any_post_processing;
    let pieces = match one_of(&drawn.pieces, &was.pieces, &is.pieces) {
        Some(pieces) => pieces,
        // The person's own rule counts, whoever post-processes.
        None if any(&had) != any(&has) => drawn.pieces.clone(),
        None => return None,
    };
    let mut steps = with_middle(&drawn.steps, has)?;
    if took != takes_now {
        steps.retain(|step| !delivers(&step.action));
        steps.extend(takes_now);
        append_typed(&mut steps, drawn.appends_typed());
    }
    Some((steps, pieces))
}

/// `drawn` once `was` became `is`; `None` where it is neither.
fn one_of<T: PartialEq + Clone>(drawn: &T, was: &T, is: &T) -> Option<T> {
    if was == is || drawn == is {
        Some(drawn.clone())
    } else {
        (drawn == was).then(|| is.clone())
    }
}

/// How a box post-processes, or checks the names, that did so by `drawn`,
/// once the lists do by `is` what they did by `was`.
fn post_processing(drawn: &[Step], was: &[Step], is: &[Step]) -> Option<Vec<Step>> {
    let any = any_post_processing;
    // No prompt, no value: nothing but that it post-processes.
    let plain = |steps: &[Step]| matches!(steps, [step] if *step == Step::of(step.action.clone()));
    if let Some(one) = one_of(&drawn.to_vec(), &was.to_vec(), &is.to_vec()) {
        return Some(one);
    }
    match (any(was), any(is), any(drawn)) {
        // It does already, or doesn't, as the person drew it.
        (false, true, true) | (true, false, false) => Some(drawn.to_vec()),
        (true, false, true) if plain(drawn) => Some(is.to_vec()),
        (true, true, true) => {
            let ([drawn], [was], [is]) = (drawn, was, is) else {
                return None;
            };
            let mut step = drawn.clone();
            step.prompt_id = one_of(&drawn.prompt_id, &was.prompt_id, &is.prompt_id)?;
            let earlier = |step: &Step| step.earlier_dictations;
            step.earlier_dictations = one_of(&earlier(drawn), &earlier(was), &earlier(is))?;
            Some(vec![step])
        }
        _ => None,
    }
}
