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
//! - an end shortcut that is new gets a box wherever the others have one,
//!   leading where they lead and doing what they do there, with what its own
//!   entry says otherwise; where they differ among themselves nobody says
//!   which it is like;
//! - one taken away loses its boxes where they are the lists' own, and one
//!   with another key gets it at its boxes;
//! - a start, hold or instruction shortcut that is new or gone, or has
//!   another key than one it shared it with, changes which states there are:
//!   only the person can say that, in the drawing.
//!
//! `None` where the change can't be said so; then it isn't made
//! ([`super::keep_changed`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{body, readers, Making, Reader};
use crate::end_keys::EndChoice;
use crate::json_conversion::Serde;
use crate::key_sides::{identical_press, same_press};
use crate::profiles::ProfileValues;
use crate::settings::PostProcessMode;
use crate::workflow::checks::{check, errors, phases_of, CheckContext, Phase};
use crate::workflow::complete;
use crate::workflow::edit::{
    carried_out, delivers, fresh_id, keys_taken, nameable, origins_of, post_processes, prune,
    with_origins, STANDS_FOR,
};
use crate::workflow::from_lists::{Made, Origin};
use crate::workflow::keys::can_press;
use crate::workflow::model::{
    Action, Exit, Extra, On, PiecesOverride, Step, Workflow, OTHER_KEY, REST,
};

/// The field of a stored workflow that says, by a box's id, what the person
/// drew there before the choice when a dictation is post-processed changed it
/// ([`Own`]).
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

/// The lists' workflow with the phase of a recording in each of its states.
struct Listed {
    made: Made,
    phases: HashMap<u32, Phase>,
}

impl Listed {
    fn of(made: Made) -> Self {
        let phases = phases_of(&made.workflow);
        Self { made, phases }
    }

    fn has(&self, origin: &Origin) -> bool {
        self.made.origins.values().any(|other| other == origin)
    }

    /// The box for `origin` out of a state of `phase`: for a command from
    /// outside that command's, since two commands may end by one entry.
    fn exit(&self, origin: &Origin, phase: Option<&Phase>, like: &Exit) -> Option<&Exit> {
        let of_it = |exit: &&Exit| {
            self.made.origins.get(&exit.id) == Some(origin) && self.phases.get(&exit.from) == phase
        };
        let same =
            |exit: &&Exit| exit.on == like.on && (exit.on != On::Command || exit.keys == like.keys);
        let exits = || self.made.workflow.exits.iter().filter(of_it);
        exits().find(same).or_else(|| exits().next())
    }
}

/// `workflow`, one a person drew beside the lists of `then`, with what those
/// of `now` say otherwise; `None` where that can't be said in it (module
/// comment). `making`: what the lists' workflows are made with.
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
    let mut next = with_origins(&body(workflow), &was.made);
    let origins = origins_of(&next, &was.made);
    let phases = phases_of(&next);
    keys_moved(&mut next, &origins, then, now)?;
    let gone = boxes_gone(&next, &origins, &phases, &was, &is)?;
    let new = new_boxes(&next, &origins, &phases, then, now, &is)?;
    for exit in &mut next.exits {
        let Some(origin) = origins.get(&exit.id).filter(|_| !gone.contains(&exit.id)) else {
            continue;
        };
        if !matches!(origin, Origin::Ends(_)) {
            continue;
        }
        let phase = phases.get(&exit.from);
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
    next.exits.retain(|exit| !gone.contains(&exit.id));
    if !new.is_empty() {
        add(&mut next, new, &is)?;
    }
    own.retain(|id, _| next.exits.iter().any(|exit| exit.id == *id));
    next.extra.remove(BESIDE_CHOICE);
    if !own.is_empty() {
        let noted = serde_json::to_value(own).ok()?;
        next.extra.insert(BESIDE_CHOICE.to_string(), noted);
    }
    // Only a state DanyWhere made itself, to wait for a key's release, may
    // go with the boxes that led into it.
    let named: BTreeSet<u32> = next.circle_names.keys().copied().collect();
    let marked = next.extra.get(complete::COMPLETE);
    let marked = marked.and_then(complete::circles_of).unwrap_or_default();
    let from: HashMap<String, u32> = next
        .exits
        .iter()
        .map(|exit| (exit.id.clone(), exit.from))
        .collect();
    let pruned = prune(&mut next);
    let ours = |id: &String| {
        let circle = from.get(id);
        circle.is_some_and(|circle| marked.contains(circle) && !named.contains(circle))
    };
    if !pruned.iter().all(ours) || named.len() != next.circle_names.len() {
        return None;
    }
    let runs = |workflow: &Workflow, lists: &Made, values: &ProfileValues| {
        Runs::of(workflow, lists, values, making)
    };
    let before = runs(&with_origins(&body(workflow), &was.made), &was.made, then);
    runs(&next, &is.made, now)
        .is_no_worse_than(&before)
        .then_some(next)
}

/// What keeps a workflow from running, or a key of it from being taken.
struct Runs {
    errors: BTreeSet<String>,
    carried_out: bool,
    named: bool,
    taken: bool,
}

impl Runs {
    fn of(
        workflow: &Workflow,
        lists: &Made,
        values: &ProfileValues,
        making: &Making<Serde>,
    ) -> Self {
        let never = values.post_process_mode == PostProcessMode::Never;
        let mut context = CheckContext::new(making.platform, making.library);
        context.never_post_processes = never;
        let problems = check(workflow, &context);
        Self {
            errors: errors(&problems)
                .iter()
                .map(|problem| format!("{problem:?}"))
                .collect(),
            carried_out: carried_out(workflow, lists, never).is_ok(),
            named: nameable(workflow, lists).is_ok(),
            taken: keys_taken(workflow, lists, making.library).is_ok(),
        }
    }

    fn is_no_worse_than(&self, before: &Self) -> bool {
        self.errors.is_subset(&before.errors)
            && self.carried_out >= before.carried_out
            && self.named >= before.named
            && self.taken >= before.taken
    }
}

/// Gives the boxes of each end shortcut its other key; `None` where a start,
/// hold or instruction shortcut has another one (all that share a key and
/// change it together were renamed before, `beside_lists::with_renames`).
fn keys_moved(
    workflow: &mut Workflow,
    origins: &HashMap<String, Origin>,
    then: &ProfileValues,
    now: &ProfileValues,
) -> Option<()> {
    let start = |values: &ProfileValues| -> Vec<(String, String)> {
        let of = values.start_keys.iter();
        of.map(|key| (key.id.clone(), key.shortcut.clone()))
            .collect()
    };
    let same = |then: &[(String, String)], now: &[(String, String)]| {
        then.iter().all(|(id, was)| {
            let is = now.iter().find(|(other, _)| other == id);
            is.is_none_or(|(_, is)| is.trim() == was.trim() || identical_press(is, was))
        })
    };
    let ends = |keys: &[crate::end_keys::EndKey]| -> Vec<(String, String)> {
        let of = keys.iter();
        of.map(|key| (key.id.clone(), key.shortcut.clone()))
            .collect()
    };
    if !same(&start(then), &start(now))
        || !same(&ends(&then.hold_keys), &ends(&now.hold_keys))
        || !same(&ends(&then.instruction_keys), &ends(&now.instruction_keys))
    {
        return None;
    }
    for (id, was) in ends(&then.end_keys) {
        let is = now.end_keys.iter().find(|end| end.id == id);
        let Some(is) = is.map(|end| end.shortcut.trim()) else {
            continue;
        };
        if identical_press(&was, is) {
            continue;
        }
        let origin = Origin::Ends(EndChoice::Key(id));
        let its = |exit: &Exit| {
            exit.on == On::Press
                && origins.get(&exit.id) == Some(&origin)
                && exit
                    .keys
                    .as_deref()
                    .is_some_and(|keys| identical_press(keys, &was))
        };
        let from: Vec<u32> = workflow
            .exits
            .iter()
            .filter(|exit| its(exit))
            .map(|exit| exit.from)
            .collect();
        // Drawn on another key, the end keeps that one, and the lists would
        // say another.
        if from.is_empty() {
            return None;
        }
        for circle in from {
            make_room(workflow, origins, circle, is)?;
        }
        for exit in workflow.exits.iter_mut().filter(|exit| its(exit)) {
            exit.keys = Some(is.to_string());
        }
    }
    Some(())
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
    let there = |exit: &Exit| {
        exit.from == circle
            && exit.on == On::Press
            && exit
                .keys
                .as_deref()
                .is_some_and(|other| other != OTHER_KEY && same_press(other, keys))
    };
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

/// The boxes of the end shortcuts the lists have no more; `None` where the
/// person drew one of them otherwise, or where another entry is gone that a
/// box stands for.
fn boxes_gone(
    workflow: &Workflow,
    origins: &HashMap<String, Origin>,
    phases: &HashMap<u32, Phase>,
    was: &Listed,
    is: &Listed,
) -> Option<BTreeSet<String>> {
    let marked = workflow.extra.get(complete::COMPLETE);
    let marked = marked.and_then(complete::circles_of).unwrap_or_default();
    let mut gone = BTreeSet::new();
    for exit in &workflow.exits {
        let Some(origin) = origins.get(&exit.id) else {
            continue;
        };
        if is.has(origin) || !was.has(origin) {
            continue;
        }
        let Origin::Ends(EndChoice::Key(_)) = origin else {
            return None;
        };
        let listed = was.exit(origin, phases.get(&exit.from), exit)?;
        let same_key = exit.keys.as_deref().zip(listed.keys.as_deref());
        let as_listed = exit.on == listed.on
            && same_key.is_some_and(|(a, b)| identical_press(a, b))
            && exit.steps == listed.steps
            && exit.pieces == listed.pieces
            && (exit.to == REST || marked.contains(&exit.to));
        if !as_listed {
            return None;
        }
        gone.insert(exit.id.clone());
    }
    Some(gone)
}

/// A box to add.
struct NewBox {
    origin: Origin,
    from: u32,
    keys: String,
    to: u32,
    steps: Vec<Step>,
    pieces: Option<PiecesOverride>,
}

/// The boxes of the end shortcuts the lists have new; `None` where nobody
/// says where one goes, or where another entry is new.
fn new_boxes(
    workflow: &Workflow,
    origins: &HashMap<String, Origin>,
    phases: &HashMap<u32, Phase>,
    then: &ProfileValues,
    now: &ProfileValues,
    is: &Listed,
) -> Option<Vec<NewBox>> {
    let had = |list: &str, id: &str| match list {
        "start" => then.start_keys.iter().any(|key| key.id == id),
        "hold" => then.hold_keys.iter().any(|key| key.id == id),
        _ => then.instruction_keys.iter().any(|key| key.id == id),
    };
    let presses = |shortcut: &str| !shortcut.trim().is_empty();
    let start = now.start_keys.iter();
    let starts = start.map(|key| ("start", &key.id, &key.shortcut));
    let hold = now.hold_keys.iter();
    let holds = hold.map(|key| ("hold", &key.id, &key.shortcut));
    let instruction = now.instruction_keys.iter();
    let instructs = instruction.map(|key| ("instruction", &key.id, &key.shortcut));
    if starts
        .chain(holds)
        .chain(instructs)
        .any(|(list, id, shortcut)| presses(shortcut) && !had(list, id))
    {
        return None;
    }
    let is_new = |id: &str| !then.end_keys.iter().any(|end| end.id == id);
    let mut new = Vec::new();
    for end in now.end_keys.iter().filter(|end| is_new(&end.id)) {
        let origin = Origin::Ends(EndChoice::Key(end.id.clone()));
        // One the lists themselves leave out has no box there either.
        if !is.has(&origin) {
            continue;
        }
        let keys = end.shortcut.trim();
        let mut any = false;
        for circle in workflow.circle_numbers() {
            let held = workflow
                .exits_from(circle)
                .filter(|exit| matches!(exit.on, On::Release | On::Time))
                .filter_map(|exit| exit.keys.as_deref());
            if !can_press(held, keys) {
                continue;
            }
            let phase = phases.get(&circle);
            let others = workflow.exits_from(circle).filter(|exit| {
                exit.on == On::Press
                    && matches!(origins.get(&exit.id), Some(Origin::Ends(EndChoice::Key(_))))
            });
            let mut like: Option<(u32, Vec<Step>, Option<PiecesOverride>)> = None;
            for other in others {
                // One that goes with this change says nothing about it.
                let Some(listed) = is.exit(&origins[&other.id], phase, other) else {
                    continue;
                };
                let its = is.exit(&origin, phase, other)?;
                let (steps, pieces) = merged(other, listed, its)?;
                let one = (other.to, steps, pieces);
                if like.get_or_insert_with(|| one.clone()) != &one {
                    return None;
                }
            }
            if let Some((to, steps, pieces)) = like {
                any = true;
                new.push(NewBox {
                    origin: origin.clone(),
                    from: circle,
                    keys: keys.to_string(),
                    to,
                    steps,
                    pieces,
                });
            }
        }
        if !any {
            return None;
        }
    }
    Some(new)
}

/// Puts `new` into `workflow`, each noted with the entry it stands for.
fn add(workflow: &mut Workflow, new: Vec<NewBox>, is: &Listed) -> Option<()> {
    for one in new {
        let origins = origins_of(workflow, &is.made);
        make_room(workflow, &origins, one.from, &one.keys)?;
        let id = fresh_id(workflow);
        if let Some(Value::Object(noted)) = workflow.extra.get_mut(STANDS_FOR) {
            noted.insert(id.clone(), serde_json::to_value(&one.origin).ok()?);
        }
        workflow.exits.push(Exit {
            id,
            from: one.from,
            on: On::Press,
            keys: Some(one.keys),
            ms: None,
            to: one.to,
            steps: one.steps,
            pieces: one.pieces,
            extra: Extra::new(),
        });
    }
    Some(())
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
    let takes = |exit: &Exit| part(&exit.steps, |step| delivers(&step.action));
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
