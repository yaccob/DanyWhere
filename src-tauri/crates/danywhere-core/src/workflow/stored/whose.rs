//! Whose a layer's workflow is, for what "Previous State" offers
//! ([`super::previous`]): built by a person in that layer, or chosen there
//! ([`Whose`]), and whether DanyWhere made it anew since because something
//! elsewhere changed, such as the defaults a profile follows
//! ([`WhoseNow::made_anew`]).
//!
//! - A change is the layer's own where something of the layer itself is
//!   another by it ([`changed_in`]): one of a profile's own shortcuts, one it
//!   switched off, its own post-processing mode or switch of the names'
//!   check, its own workflow. What the lists make of a change elsewhere is
//!   DanyWhere's.
//! - A workflow drawn in the diagram, or changed there, is said nowhere else:
//!   no list makes it. So where the lists take its place, by whatever is
//!   changed or taken back, what they make counts as made anew until the
//!   person draws one again, applies a template or brings a state back
//!   (`previous::LayerChange::keep_here`).
//! - A state kept says whose it was (`StateBefore::whose`), the layer whose
//!   its workflow is now (`KeptLayer::whose_now`), with a digest of the
//!   workflow meant: 0.12.0 keeps both as they are while it changes the
//!   workflow, so a note about another workflow counts for nothing.
//! - Where nothing is noted, by 0.12.0 or before, the state tells, beside
//!   the ones behind it ([`Templates::tell`], asked by [`fill_in`] alone):
//!   one that differs from every template in anything was built, but for the
//!   starting picture of the defaults. One completed since
//!   ([`crate::workflow::complete`]) is told beside the templates' complete
//!   workflows, any other beside theirs as an older file has them: completing
//!   makes no built one a chosen one, nor the other way round.

use std::cell::OnceCell;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::check_names::{self, CHECK_SWITCH};
use super::{
    canonical, from_lists, holds_own, lossless, of_layer, previous, same_workflow, KeptLayer,
    Making, StateBefore, TemplateUndo, FIELD, FROM_LISTS, LISTS, STATES_KEPT,
};
use crate::append_text::KeyPlatform;
use crate::profile_layers::OwnEntries;
use crate::profiles::{Profile, ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, PostProcessMode};
use crate::workflow::checks::CheckContext;
use crate::workflow::complete::changing::older;
use crate::workflow::complete::{complete, is_marked};
use crate::workflow::edit::{apply, bare, EditContext};
use crate::workflow::model::{Defaults, Stored, Workflow};
use crate::workflow::numbers::same_but_for_numbers;
use crate::workflow::templates::Template;

const MODE: &str = "post_process_mode";

/// How a layer came to a workflow.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Whose {
    /// A person built it there: in the diagram, or by the layer's own
    /// shortcuts and choices.
    Built,
    /// A template, the starting picture, or the defaults' workflow.
    Chosen,
}

/// Whose a layer's workflow is now.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WhoseNow {
    pub whose: Whose,
    /// DanyWhere made it anew since, and the state the person left is among
    /// those kept: no further one is kept for a change elsewhere, and this
    /// one is offered only where it was what a state brought back replaced.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub made_anew: bool,
    /// [`digest`] of the workflow this is said of; empty for that of the
    /// defaults, which the profile follows.
    pub workflow: String,
}

/// The SHA-256, in hex, of `stored` without its note of what it was made
/// from, which moves while the workflow stays.
fn digest(stored: &Value) -> String {
    let mut stored = stored.clone();
    if let Some(fields) = stored.as_object_mut() {
        fields.remove(FROM_LISTS);
    }
    let digest = Sha256::digest(stored.to_string().as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `whose` noted of the workflow layer `id` of `settings` holds; of a profile
/// that follows the defaults', which nobody built there, only that it does
/// so in the place of one the person drew.
pub(super) fn noted(
    settings: &AppSettings,
    id: &str,
    whose: Whose,
    made_anew: bool,
) -> Option<WhoseNow> {
    let stored = of_layer(settings, id).filter(|_| holds_own(settings, id));
    match stored {
        Some(stored) => Some(WhoseNow {
            whose,
            made_anew,
            workflow: digest(stored),
        }),
        None => made_anew.then(|| WhoseNow {
            whose: Whose::Chosen,
            made_anew,
            workflow: String::new(),
        }),
    }
}

/// What is noted of the workflow `before` keeps, said of `now`, where that is
/// the same one with other numbers ([`crate::workflow::numbers`]).
pub(super) fn still(before: &KeptLayer, now: &Value) -> Option<WhoseNow> {
    let noted = before.whose_now.clone()?;
    if *now == before.workflow || noted.workflow != digest(&before.workflow) {
        return Some(noted);
    }
    let read = |stored: &Value| Workflow::from_json(stored).ok().map(|read| bare(&read));
    let same = read(&before.workflow)
        .zip(read(now))
        .is_some_and(|(was, is)| same_but_for_numbers(&was, &is));
    let workflow = if same { digest(now) } else { noted.workflow };
    Some(WhoseNow { workflow, ..noted })
}

/// Whose the workflow of layer `id` of `settings` is, and whether DanyWhere
/// made it anew since.
pub(super) fn of_now(
    settings: &AppSettings,
    layer: Option<&KeptLayer>,
    id: &str,
    templates: &Templates,
) -> (Whose, bool) {
    let noted = layer.and_then(|layer| layer.whose_now.as_ref());
    let Some(stored) = of_layer(settings, id).filter(|_| holds_own(settings, id)) else {
        let instead = noted.is_some_and(|noted| noted.made_anew && noted.workflow.is_empty());
        return (Whose::Chosen, instead);
    };
    match noted.filter(|noted| noted.workflow == digest(stored)) {
        Some(noted) => (noted.whose, noted.made_anew),
        None => {
            let state = TemplateUndo::of(settings, id).ok();
            let behind = layer.map_or(&[][..], |layer| &layer.before);
            templates.tell(Some(stored), state.as_ref(), behind)
        }
    }
}

/// Notes in `layer` whose each state is that 0.12.0 or before kept: the
/// oldest first, since one tells beside those behind it.
pub(super) fn fill_in(layer: &mut KeptLayer, templates: &Templates) {
    for at in (0..layer.before.len()).rev() {
        let (newer, behind) = layer.before.split_at_mut(at + 1);
        let kept = &mut newer[at];
        if kept.whose.is_none() {
            let (whose, made_anew) = match previous::read_state(&kept.state) {
                Some(state) => templates.tell(state.workflow.as_ref(), Some(&state), behind),
                None => (Whose::Chosen, false),
            };
            kept.whose = Some(whose);
            kept.made_anew = made_anew;
        }
    }
}

/// Whose the state `kept` was, in a layer that is filled in ([`fill_in`]).
pub(super) fn of_state(kept: &StateBefore) -> Whose {
    kept.whose.unwrap_or(Whose::Chosen)
}

/// Whether `kept` is a state a person made themselves: one DanyWhere made
/// anew never takes its place.
pub(super) fn is_built(kept: &StateBefore) -> bool {
    !kept.made_anew && of_state(kept) == Whose::Built
}

/// Whether the workflow of `kept` is one no list makes.
pub(super) fn is_drawn(kept: &StateBefore) -> bool {
    let state = previous::read_state(&kept.state);
    let workflow = state.and_then(|state| state.workflow);
    workflow.is_some_and(|workflow| !lossless(&workflow))
}

/// Whether what the lists make stands in the place of one the person drew,
/// where it came after `left`, which has `behind` it: `left` is that one, or
/// stood in its place too.
pub(super) fn in_place_of_drawn(left: &StateBefore, behind: &[StateBefore]) -> bool {
    let drew = |kept: &StateBefore| of_state(kept) == Whose::Built && is_drawn(kept);
    let since = || behind.iter().find(|kept| !kept.made_anew);
    drew(left) || (left.made_anew && since().is_some_and(drew))
}

/// What a template takes over from the workflow it replaces.
struct TakenOver {
    hold_ms: u64,
    defaults: Defaults,
    /// Every end that could check the names does.
    checks: bool,
}

/// `stored` without the check of the names where its ends are alike in it,
/// and what a template would take over from it; `None` where this build
/// can't read it.
fn taken_over(stored: &Value) -> Option<(Workflow, TakenOver)> {
    let read = |stored: &Value| match Stored::read(stored) {
        Stored::Known(workflow) => Some(workflow),
        _ => None,
    };
    let workflow = read(stored)?;
    let taken = TakenOver {
        hold_ms: workflow.hold_ms,
        defaults: workflow.defaults.clone(),
        checks: check_names::some_end_checks(&workflow),
    };
    match check_names::every_end_checks(&workflow) {
        true => Some((
            read(&check_names::in_every_end(stored.clone(), false))?,
            taken,
        )),
        false => Some((workflow, taken)),
    }
}

/// The templates' workflows, made once they are asked for.
pub(super) struct Templates<'a> {
    settings: &'a AppSettings,
    platform: KeyPlatform,
    /// Behind the templates' the starting picture of the defaults, which has
    /// nothing beside what the factory's lists make ([`Template::extra`]).
    made: OnceCell<Vec<Workflow>>,
    /// The same, complete.
    completed: OnceCell<Vec<Workflow>>,
}

impl<'a> Templates<'a> {
    pub(super) fn of(settings: &'a AppSettings, platform: KeyPlatform) -> Self {
        Self {
            settings,
            platform,
            made: OnceCell::new(),
            completed: OnceCell::new(),
        }
    }

    /// Whose the workflow `stored` is of which nothing is noted, with the
    /// state it belongs to and those `behind` it, newest first, and whether
    /// DanyWhere made it anew: built where anything of it is no template's, a
    /// name too, nor, in the defaults, the starting picture's, which a
    /// profile never holds itself. A template takes over the hold time, the other defaults and
    /// the names' check of the workflow it replaces, so these are the
    /// person's only where the state behind has others. What the lists make
    /// of a change elsewhere, which leaves all of the layer's own as it was
    /// ([`own_changed`]), and in the place of one the person drew
    /// ([`in_place_of_drawn`]) is made anew. `None`: that of a profile which
    /// followed the defaults.
    pub(super) fn tell(
        &self,
        stored: Option<&Value>,
        state: Option<&TemplateUndo>,
        behind: &[StateBefore],
    ) -> (Whose, bool) {
        let Some(stored) = stored else {
            return (Whose::Chosen, false);
        };
        let by_lists = lossless(stored);
        let left = behind
            .first()
            .and_then(|kept| Some((kept, previous::read_state(&kept.state)?)));
        let own = |given: bool| {
            let states = state.zip(left.as_ref());
            states.map(|(state, (_, left))| own_changed(left, state, given))
        };
        if let (true, Some((kept, _)), Some(false)) = (by_lists, &left, own(false)) {
            return match is_drawn(kept) {
                true => (Whose::Chosen, true),
                false => (of_state(kept), true),
            };
        }
        let Some((workflow, taken)) = taken_over(stored) else {
            return (Whose::Built, false);
        };
        let defaults = self.settings.default_values.as_ref();
        let then = left.as_ref().and_then(|(_, left)| {
            let followed = || defaults.and_then(|defaults| defaults.workflow.clone());
            taken_over(&left.workflow.clone().or_else(followed)?)
        });
        let switch = defaults.is_some_and(|defaults| defaults.word_list_llm_check);
        let is_one = |template: &Workflow| {
            let as_then = |same: &dyn Fn(&TakenOver) -> bool| {
                then.as_ref().is_some_and(|(_, then)| same(then))
            };
            canonical(template) == canonical(&workflow)
                && (by_lists
                    || taken.hold_ms == template.hold_ms
                    || as_then(&|then| then.hold_ms == taken.hold_ms))
                && (taken.defaults == template.defaults
                    || as_then(&|then| then.defaults == taken.defaults))
                && (!taken.checks || switch || as_then(&|then| then.checks))
        };
        let named = state.is_some_and(TemplateUndo::has_names);
        let of_defaults = state.is_some_and(|state| state.layer == DEFAULT_PROFILE_ID);
        let known = Template::ALL.len() + usize::from(of_defaults);
        let made = || self.beside(&workflow).iter().take(known);
        if !named && made().any(is_one) {
            return (Whose::Chosen, false);
        }
        let instead = |(left, behind)| in_place_of_drawn(left, behind);
        match by_lists && behind.split_first().is_some_and(instead) {
            true if own(true) != Some(true) => (Whose::Chosen, true),
            instead => (Whose::Built, instead),
        }
    }

    /// The templates' workflows as `workflow` is: complete, or as the lists
    /// make them.
    fn beside(&self, workflow: &Workflow) -> &[Workflow] {
        let made = self.made.get_or_init(|| self.make());
        match is_marked(workflow) {
            true => {
                let completed = || made.iter().map(complete).collect();
                self.completed.get_or_init(completed)
            }
            false => made,
        }
    }

    fn make(&self) -> Vec<Workflow> {
        let Some(defaults) = &self.settings.default_values else {
            return Vec::new();
        };
        let making = Making::of(self.settings, self.platform);
        let by_lists = |template: Template| {
            let lists = template.lists(self.platform);
            let values = ProfileValues {
                start_keys: lists.start_keys,
                hold_keys: lists.hold_keys,
                end_keys: lists.end_keys,
                instruction_keys: lists.instruction_keys,
                post_process_mode: PostProcessMode::default(),
                word_list_llm_check: false,
                workflow: None,
                ..defaults.clone()
            };
            from_lists(&values, making.hold_ms, self.platform, making.library)
        };
        let of = |template: Template| {
            let made = by_lists(template);
            let context = EditContext {
                checks: CheckContext::new(self.platform, making.library),
                lists: &made,
            };
            let more = template.extra(&made);
            let whole = more.and_then(|edit| apply(&made.workflow, &edit, &context).ok());
            // The change completes it; what the lists make isn't yet.
            let whole = whole.map(|edited| older(&edited.workflow));
            bare(&whole.unwrap_or_else(|| made.workflow.clone()))
        };
        let start = bare(&by_lists(Template::OneKeyTapPostProcesses).workflow);
        let templates = Template::ALL.into_iter().map(of);
        templates.chain([start]).collect()
    }
}

/// What a change made another by itself, before the workflows are brought in
/// line with the lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangedIn {
    /// The layers in which it did (module comment).
    pub layers: BTreeSet<String>,
    /// Those whose workflow it put there itself, or took away: the lists
    /// make every other one that is another afterwards.
    pub workflows: BTreeSet<String>,
    /// Those that got something of their own by it, which a value given up,
    /// for the defaults' again, isn't.
    pub gave: BTreeSet<String>,
}

/// What the change from `before` to `now`, in which nothing is settled yet,
/// made another by itself.
pub fn changed_in(before: &AppSettings, now: &AppSettings) -> ChangedIn {
    let mut changed = ChangedIn::default();
    let (Some(was), Some(is)) = (&before.default_values, &now.default_values) else {
        return changed;
    };
    let drawn = !same_stored(was.workflow.as_ref(), is.workflow.as_ref());
    if !super::same_lists(was, is) || was.word_list_llm_check != is.word_list_llm_check || drawn {
        changed.layers.insert(DEFAULT_PROFILE_ID.to_string());
        changed.gave.insert(DEFAULT_PROFILE_ID.to_string());
    }
    if drawn {
        changed.workflows.insert(DEFAULT_PROFILE_ID.to_string());
    }
    let entries = |values: &ProfileValues| {
        let entries = |list: Result<Value, serde_json::Error>| list.unwrap_or(Value::Null);
        [
            entries(serde_json::to_value(&values.start_keys)),
            entries(serde_json::to_value(&values.hold_keys)),
            entries(serde_json::to_value(&values.end_keys)),
            entries(serde_json::to_value(&values.instruction_keys)),
        ]
    };
    let defaults = OnceCell::new();
    for profile in &now.profiles {
        let Some(then) = before.profiles.iter().find(|then| then.id == profile.id) else {
            continue;
        };
        let own_changed = |given: bool| {
            let defaults = defaults.get_or_init(|| (entries(was), entries(is)));
            let (then_has, now_has) = (entries(&then.values), entries(&profile.values));
            LISTS.iter().enumerate().any(|(n, list)| {
                let in_both = |id: &str| {
                    entry(&defaults.0[n], id).is_some() && entry(&defaults.1[n], id).is_some()
                };
                let held = (then.own_entries.get(*list), profile.own_entries.get(*list));
                let has = (&then_has[n], &now_has[n]);
                own_entries_changed(held, has, &in_both, given)
            })
        };
        if own_workflow_changed(then, profile) {
            changed.workflows.insert(profile.id.clone());
        }
        if own_values_changed(then, profile, false) || own_changed(false) {
            changed.layers.insert(profile.id.clone());
            if own_values_changed(then, profile, true) || own_changed(true) {
                changed.gave.insert(profile.id.clone());
            }
        }
    }
    changed
}

fn same_stored(was: Option<&Value>, is: Option<&Value>) -> bool {
    match (was, is) {
        (Some(was), Some(is)) => same_workflow(was, is),
        (was, is) => was.is_none() && is.is_none(),
    }
}

/// Whether `is` has another workflow of its own than `was`.
fn own_workflow_changed(was: &Profile, is: &Profile) -> bool {
    let own = |profile: &Profile| profile.own.contains(FIELD);
    let stored = |profile: &Profile| profile.values.workflow.clone();
    own(was) != own(is) || (own(is) && !same_stored(stored(was).as_ref(), stored(is).as_ref()))
}

/// Whether `is` has another workflow, mode or switch of the names' check of
/// its own than `was`; with `given`, one it holds itself now.
fn own_values_changed(was: &Profile, is: &Profile, given: bool) -> bool {
    let (then, now) = (&was.values, &is.values);
    let own = |field: &str| in_own((&was.own, &is.own), field, given);
    ((!given || own(FIELD)) && own_workflow_changed(was, is))
        || (own(MODE) && then.post_process_mode != now.post_process_mode)
        || (own(CHECK_SWITCH) && then.word_list_llm_check != now.word_list_llm_check)
}

/// Whether a profile holds `field` as its own before or after; with `given`,
/// after.
fn in_own((was, is): (&BTreeSet<String>, &BTreeSet<String>), field: &str, given: bool) -> bool {
    is.contains(field) || (!given && was.contains(field))
}

/// Whether something of the profile's own is another in its state `now` than
/// in `then`, both settled, beside the workflow its lists make: else what
/// differs was changed elsewhere, such as in the defaults, in which all is
/// their own. With `given`, only what `now` holds itself counts.
fn own_changed(then: &TemplateUndo, now: &TemplateUndo, given: bool) -> bool {
    let own = |field: &str| in_own((&then.own, &now.own), field, given);
    let checks = then.names_check.zip(now.names_check);
    let entries_changed = |list: &&str| {
        let of = |state: &TemplateUndo| state.lists.get(*list).cloned().unwrap_or_default();
        let (had, has) = (of(then), of(now));
        // One switched off or on again is on in one of the two; one the
        // defaults lost or got back is in neither.
        let in_both = |id: &str| entry(&had, id).is_some() || entry(&has, id).is_some();
        let held = (then.own_entries.get(*list), now.own_entries.get(*list));
        own_entries_changed(held, (&had, &has), &in_both, given)
    };
    now.layer == DEFAULT_PROFILE_ID
        || (!given && then.own.contains(FIELD) != now.own.contains(FIELD))
        || (own(MODE) && then.lists.get(MODE) != now.lists.get(MODE))
        || (own(CHECK_SWITCH) && checks.is_some_and(|(then, now)| then != now))
        || LISTS.iter().any(entries_changed)
}

/// The entry `id` of the list `entries`.
fn entry<'a>(entries: &'a Value, id: &str) -> Option<&'a Value> {
    let mut entries = entries.as_array()?.iter();
    entries.find(|entry| entry.get("id").and_then(Value::as_str) == Some(id))
}

/// Whether one of the entries of a list, `then` and `now`, that the profile
/// holds as its own in `was` or `is` is another, or one is switched off in one
/// of the two alone that the defaults have before and after (`in_both`): one
/// they lose or get back is their change. With `given`, only what `is` holds
/// or switches off counts.
fn own_entries_changed(
    (was, is): (Option<&OwnEntries>, Option<&OwnEntries>),
    (then, now): (&Value, &Value),
    in_both: &dyn Fn(&str) -> bool,
    given: bool,
) -> bool {
    let nothing = OwnEntries::default();
    let (was, is) = (was.unwrap_or(&nothing), is.unwrap_or(&nothing));
    let mut own = was.own.union(&is.own);
    let mut off = was.off.symmetric_difference(&is.off);
    own.any(|id| (!given || is.own.contains(id)) && entry(then, id) != entry(now, id))
        || off.any(|id| (!given || is.off.contains(id)) && in_both(id))
}

/// What [`replaced_whole`] looks at of a state kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Seen {
    pub whose: Whose,
    pub made_anew: bool,
    /// Its workflow is one no list makes.
    pub drawn: bool,
    /// The profile followed the defaults.
    pub follows: bool,
    /// Whatever came after it, the change that did replaced it whole: an
    /// earlier state brought back, or the lists.
    pub whole: bool,
}

impl Seen {
    fn of(kept: &StateBefore) -> Self {
        let state = previous::read_state(&kept.state);
        Self {
            whose: of_state(kept),
            made_anew: kept.made_anew,
            drawn: is_drawn(kept),
            follows: state.is_some_and(|state| state.workflow.is_none()),
            whole: kept.by_restore || kept.replaced_whole,
        }
    }
}

impl Seen {
    /// Whether something replaced it as a whole, where `newer` came after it.
    /// The lists carry on what they made themselves.
    fn replaced_by(&self, (whose, made_anew): (Whose, bool)) -> bool {
        let lost = made_anew && (self.drawn || self.follows);
        self.whole || whose == Whose::Chosen || lost
    }
}

/// The place among `states`, newest first, of the newest one a person built
/// that something replaced as a whole: a template, the starting picture, the
/// defaults' workflow, the lists, or a state brought back. What the person
/// changed bit by bit after that, which the page's undo takes back, never
/// stands before it. Where there is none, the newest in which the profile
/// followed the defaults before such a change; also before a built one, where
/// the last change by hand made it follow no more. `now` is whose the layer's
/// workflow is, and whether it was made anew; only those that `may` count.
pub(super) fn replaced_whole(
    now: (Whose, bool),
    states: &[Seen],
    may: &dyn Fn(usize) -> bool,
) -> Option<usize> {
    // What the lists carried on counts for what the person left: whatever
    // replaced that replaced this.
    let replaced = |at: usize| {
        for at in (0..=at).rev() {
            let newer = at.checked_sub(1).map(|at| &states[at]);
            if states[at].replaced_by(newer.map_or(now, |newer| (newer.whose, newer.made_anew))) {
                return true;
            }
            if !newer.is_some_and(|newer| newer.made_anew) {
                return false;
            }
        }
        false
    };
    let newest = |of: &dyn Fn(&Seen) -> bool| {
        (0..states.len()).find(|at| {
            let state = &states[*at];
            !state.made_anew && of(state) && replaced(*at) && may(*at)
        })
    };
    let followed = states
        .first()
        .is_some_and(|state| state.follows && !state.made_anew);
    if followed && now == (Whose::Built, false) && may(0) {
        return Some(0);
    }
    newest(&|state| state.whose == Whose::Built).or_else(|| newest(&|state| state.follows))
}

/// Keeps `states`, newest first, at [`STATES_KEPT`]: of those behind the
/// newest the ones DanyWhere made anew go first, then the oldest, but never
/// the newest one a person built, nor the newest of those that no list
/// makes, nor the one offered ([`replaced_whole`]). What went is noted at the next older one
/// ([`StateBefore::after_a_gap`]).
pub(super) fn keep_few(states: &mut Vec<StateBefore>) {
    while states.len() > STATES_KEPT {
        let built = |state: &StateBefore| is_built(state);
        let seen: Vec<Seen> = states.iter().map(Seen::of).collect();
        // The first stays anyway, whatever replaced it.
        let whole = replaced_whole((Whose::Built, false), &seen, &|at| at > 0);
        let stay = [
            whole,
            Some(0),
            states.iter().position(built),
            states.iter().position(|s| built(s) && is_drawn(s)),
        ];
        let may_go = |at: &usize| !stay.contains(&Some(*at));
        let mut anew = (0..states.len()).filter(|at| states[*at].made_anew);
        let goes = anew
            .rfind(may_go)
            .or_else(|| (0..states.len()).rfind(may_go));
        // At most four stay whatever happens.
        let Some(goes) = goes else { return };
        states.remove(goes);
        if let Some(older) = states.get_mut(goes) {
            older.after_a_gap = true;
            let (newer, is_whole) = (&seen[goes], &seen[goes + 1]);
            older.replaced_whole = is_whole.replaced_by((newer.whose, newer.made_anew))
                || (newer.made_anew && newer.whole);
        }
    }
}
