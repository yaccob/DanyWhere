//! DanyWhere: the run of the workflow inside the coordinator (W5): the
//! [`Position`] in the workflow of the profile whose keys apply now
//! ([`EffectRunner::workflow`](super::EffectRunner::workflow), kept since
//! the last change of the settings, never worked out at a press), moved by
//! [`run::step`] with every key the coordinator takes as it takes it: a
//! press once the debounce let it through, a release once its grace ran
//! out (an X11 repeat within it reaches neither), a command from outside,
//! an end or instruction shortcut, and the library's reports on a
//! tap-through press. What the coordinator decides outside the workflow
//! (`workflow.rs`, "Outside the workflow") puts the run at rest: a cancel,
//! a start or a cut that failed, an end of the overlay or a service; a
//! start of a service, and a press remembered while a dictation is at work,
//! leave it out of step until the coordinator is idle again.
//!
//! A profile that changes and changes back with no key or command between
//! puts the run back where it was (`before_switch`): the circle of the
//! other workflow may not hold all a circle meant (a key's hold time
//! running towards a hold), and the way there and back would lose it.
//!
//! An end the run decides in the workflow of another profile than the one
//! the recording began in is said in the ids of that one
//! (`end_keys::as_begun`), as is a command's end the app read in the
//! profile in use ([`Follow::end_as_begun`]): the dictation's end follows
//! the key into the profile it ends in by those ids
//! (`end_keys::followed`), and an id the other profile has on another key
//! never stands for it.
//!
//! A run that decided otherwise than the coordinator (see below) rules no
//! more until the coordinator is at rest: its own rules decide then, so a
//! key the run took another way never leaves a recording without an end.
//!
//! A secret start is the way of a tap-through press, which only handy-keys
//! on macOS reports. The same key comes as a plain press where the system's
//! shortcuts take it at once: while another app holds the keys (macOS
//! Secure Input), and where a changed workflow of another library or
//! computer runs. Then the recording shows from the press on
//! ([`Follow::shown_at_once`]): its start is a start, its reveal at the
//! hold time nothing more to do, and its release before that drops it, as
//! the workflow says; another key pressed before that does nothing.
//!
//! The other way round, an open start's key is held back where a workflow
//! changed on another system, or with another library, runs on macOS with
//! handy-keys ([`Follow::shown_late`]): only its hold time says that it is
//! no key typed, so its start is a secret one and shows then. Tapped, the
//! key went to the app in front, and the recording runs on only where the
//! workflow has no box that drops it ([`Follow::runs_on_tapped`]).
//!
//! After each step of the coordinator, what the exits the run took come to
//! ([`decide::decisions`]) is held against the effects the coordinator ran:
//! the same starts under the same binding, cuts, discards, reveals and
//! ends, an end with the same [`EndChoice`] unless the profile changed
//! during the recording (then the end follows its key, `end_keys::followed`,
//! after the coordinator), and both at rest or both recording. Where they
//! differ the log says so, with ids only. A workflow with an error never
//! runs here either.
//!
//! Where the run rules ([`Follow::ruling`]: a workflow that runs, followed
//! in step), the coordinator carries out what it decided: whether a press
//! at rest starts and under which binding ([`Follow::starts`]), a key's
//! press during a recording (`press_as_ruled`), the release of the key
//! that holds the recording once its grace ran out (`release_as_ruled`),
//! an end shortcut's end ([`Follow::ruled_end`]) and an instruction key's
//! cut and send ([`Follow::ruled_instruction`]); its own rules decide only
//! where the run doesn't rule, and for what lies outside the workflow. A
//! command from outside does what the circle the run is in has for it, and
//! nothing where it has none ([`Follow::command_drawn`],
//! [`super::external`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use log::info;

use super::external::External;
use super::standing::{same_workflow, Homes, Standing};
use super::Effect;
use crate::end_keys::EndChoice;
use crate::key_sides::same_press;
use crate::workflow::decide::{decisions, Decision};
use crate::workflow::run::{next_due, step, Event, Position};
use crate::workflow::{same_state, CircleChange, Drives, Kept, Origin, REST};

/// Before the first moment the run counts from, so that a key's stamp a
/// little before the first event still counts.
const BEFORE_FIRST: Duration = Duration::from_secs(3600);

/// One thing a step of the coordinator did, in the words both sides share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Done {
    Start(String),
    /// A recording started as the spoken instruction from its first
    /// moment (A8 at rest).
    StartInstruction(String),
    Secret(String),
    Reveal,
    Discard,
    Instruction(String),
    Stop(EndChoice),
}

mod ends;
mod remembered;
use remembered::RememberedIn;

/// The run and what it decided since the coordinator's last step.
#[derive(Debug, Clone, Default)]
pub(super) struct Follow {
    kept: Option<Arc<Kept>>,
    /// The one of the profile whose keys apply, where it has an error and so
    /// doesn't run: the lists' keys end a recording then.
    unrun: Option<Arc<Kept>>,
    position: Position,
    t0: Option<Instant>,
    /// The profile whose keys apply changed since the recording began.
    switched: bool,
    /// Where the run was before the profile changed, in the workflow it
    /// was in, as long as no key or command moved it since: a change back
    /// to that workflow, over any others, goes back there, so a meaning one workflow
    /// can't hold (a key's hold time running towards a hold, say, which
    /// the other's circle of the same keys down doesn't time) isn't lost
    /// on the way there and back.
    before_switch: Option<(Arc<Kept>, Position)>,
    /// The circle without a recording each workflow is in, the one whose
    /// keys apply too while its recording runs ([`super::standing`]).
    homes: Homes,
    /// The coordinator recorded at its last step.
    recorded: bool,
    /// The coordinator remembers a press while a dictation is at work: it
    /// counts in the circle it was pressed in.
    remembers: bool,
    /// Where that press was made.
    remembered_in: Option<RememberedIn>,
    /// The workflow of the profile whose keys apply as the recording a
    /// remembered press asked for begins, whose dictation it is, where the
    /// press was made in another one, that first: an end is said in the ids
    /// of the one it was made in, and handed on in those of the dictation's
    /// ([`Follow::in_the_dictations_ids`]).
    dictates_in: Option<(Arc<Kept>, Arc<Kept>)>,
    /// The keys pressed while a dictation was at work that are still down,
    /// also once a recording one of them asked for runs. They stay
    /// registered until they go up, in every workflow: the profile may
    /// change meanwhile to one that has no such key, and the recording then
    /// begins in that one, so the app's `app_profiles::HeldKey` keeps
    /// nothing for it. A key taken off while it is down never reports its
    /// release: a recording it holds would run on without it, and its next
    /// press would count as a repeat.
    pressed_at_work: Vec<String>,
    /// What a press while a dictation is at work means, where the run said
    /// it ([`Follow::at_work`]): the start it is, none for nothing.
    at_work: Option<Option<super::Press>>,
    /// The workflow the recording began in: an end the run decided in
    /// another one's ids is said in its ids, as the dictation's end takes
    /// it (`end_keys::as_begun`).
    began: Option<Arc<Kept>>,
    /// The layer (`default` or a profile's id) the workflow followed now
    /// is of, where the runner says: a changed workflow of the same layer
    /// waits for rest, so a dictation keeps the workflow it began with.
    layer: Option<String>,
    /// The coordinator went where the workflow doesn't follow; until idle.
    lost: bool,
    /// The coordinator decided this step outside the workflow.
    outside: bool,
    /// The release of the key an instruction came as, while it waits out
    /// its grace: its combination and when it went up.
    waiting: Option<(String, Instant)>,
    /// Whether the circle of the recording has an exit for the command that
    /// came last; `None` where the run doesn't know its circle.
    command_drawn: Option<bool>,
    /// The key the run takes comes as a tap-through press, held back from
    /// the app in front.
    held_back: bool,
    /// The recording that runs began by a secret start whose key came as a
    /// plain press: it shows already.
    shown_at_once: bool,
    /// The recording that runs began by an open start whose key is held
    /// back: it shows once the key is a hold.
    shown_late: bool,
    decided: Vec<Done>,
    done: Vec<Done>,
    /// Steps in which the two sides differed.
    pub(super) differed: u32,
    /// The last difference, for a test to show.
    pub(super) last_difference: Option<String>,
}

impl Follow {
    /// The run is in the workflow `kept` from now on: the one of the
    /// profile whose keys apply now. A recording goes on in the circle
    /// that means the same there (`workflow::same_state`); where there is
    /// none, the run is out of step until rest.
    #[cfg(test)]
    pub(super) fn offer(&mut self, kept: Option<Arc<Kept>>) {
        self.offer_at(kept, None);
    }

    /// `offer` at a key's edge at `at`: the coordinator hears of a
    /// change of the profile only there, so the hold times that passed by
    /// then pass in the workflow the recording began in first (a key held
    /// past its hold time is a hold there, whichever profile it is let go
    /// of in, A239, 4).
    #[cfg(test)]
    pub(super) fn offer_at(&mut self, kept: Option<Arc<Kept>>, at: Option<Instant>) {
        self.offer_in(kept, None, at);
    }

    /// `offer_at` with the layer the workflow is of (`default` or a
    /// profile's id; `None` where the runner doesn't say).
    pub(super) fn offer_in(
        &mut self,
        kept: Option<Arc<Kept>>,
        layer: Option<String>,
        at: Option<Instant>,
    ) {
        self.unrun = kept.clone().filter(|kept| !kept.runs);
        let kept = kept.filter(|kept| kept.runs);
        if let Some(kept) = &kept {
            // While its recording runs the workflow it began with stays;
            // the changed one is its layer's all the same.
            self.homes.follow(layer.as_ref(), kept);
        }
        let same = match (&self.kept, &kept) {
            (Some(old), Some(new)) => {
                Arc::ptr_eq(old, new) || old.made.workflow == new.made.workflow
            }
            (None, None) => true,
            _ => false,
        };
        // The workflow of the same layer changed (the settings were
        // changed) while a recording runs: the dictation keeps the one it
        // began with, and the changed one runs from the next rest on. A
        // change of the profile whose keys apply is followed as below, and
        // noted even where its workflow is the same, so that a change of
        // that profile's afterwards is kept too.
        if !same && self.in_a_recording() && layer.is_some() && layer == self.layer {
            return;
        }
        self.layer = layer;
        if same {
            // Drawn alike, the two may name their keys by other ids: where
            // no recording runs, those of the profile that applies count.
            if !self.in_a_recording() && !self.recorded {
                self.kept = kept;
            }
            return;
        }
        // Back to the workflow it was in before the last change, with no
        // key or command since: back where it was there, the hold times
        // that passed meanwhile passing there.
        let is_back = self.before_switch.as_ref().is_some_and(|(before, _)| {
            self.in_a_recording()
                && kept.as_ref().is_some_and(|new| {
                    Arc::ptr_eq(before, new) || before.made.workflow == new.made.workflow
                })
        });
        if let Some((before, position)) = self.before_switch.take_if(|_| is_back) {
            self.position = position;
            self.kept = Some(before);
            if let Some(at) = at {
                self.run(Event::Tick, at);
            }
            return;
        }
        if let (Some(at), true) = (at, self.in_a_recording()) {
            self.run(Event::Tick, at);
        }
        let recording = self.in_a_recording();
        if recording {
            self.switched = true;
            if let (None, Some(old)) = (&self.before_switch, &self.kept) {
                self.before_switch = Some((old.clone(), self.position.clone()));
            }
            let moved = match (&self.kept, &kept) {
                (Some(old), Some(new)) => {
                    same_state(&old.made.workflow, &self.position, &new.made.workflow)
                }
                _ => None,
            };
            match moved {
                Some(position) => self.position = position,
                None => self.lost = true,
            }
        } else {
            // Each workflow is in a circle without a recording of its own.
            let home = kept.as_ref().map(|new| match &self.remembered_in {
                Some(made) if same_workflow(&made.kept, new) => Position {
                    circle: made.circle,
                    ..self.homes.of(new)
                },
                _ => self.homes.back(new),
            });
            let home = home.unwrap_or_default();
            self.position.circle = home.circle;
            for held in home.held {
                let known = |down: &crate::workflow::run::Held| down.keys == held.keys;
                if !self.position.held.iter().any(known) {
                    self.position.held.push(held);
                }
            }
        }
        // A key no exit of the new workflow names isn't registered with
        // its keys: its release never comes, and its next press is a new
        // one, not a repeat. One a circle of the old workflow waits for
        // stays registered until it is up ([`Homes::standing`]), and its
        // release leads on there; so does one pressed while a dictation was
        // at work, whose release comes here.
        if let Some(new) = &kept {
            let workflow = &new.made.workflow;
            let at_work = &self.pressed_at_work;
            self.position.held.retain(|held| {
                crate::workflow::run::names_key(workflow, &held.keys)
                    || at_work.iter().any(|keys| same_press(keys, &held.keys))
            });
        }
        self.kept = kept;
        if let (Some(at), true) = (at, recording && !self.lost) {
            self.pass_what_passed(at);
        }
    }

    /// The hold times that passed before the workflow changed pass in the
    /// circle it is in now, where that one still waits for them: one without
    /// a box for letting go of a key held past its hold time has no circle
    /// that means the same, and there the release would be a tap's, which
    /// drops the dictation.
    fn pass_what_passed(&mut self, at: Instant) {
        let Some(kept) = &self.kept else { return };
        let workflow = &kept.made.workflow;
        let again = crate::workflow::run::wait_again(workflow, &mut self.position);
        if again {
            self.run(Event::Tick, at);
        }
    }

    /// The workflow a recording that runs follows, with its layer: `None`
    /// at rest, and where the runner names no layer or no workflow runs.
    pub(super) fn followed(&self) -> Option<crate::workflow::Followed> {
        if !self.in_a_recording() {
            return None;
        }
        Some(crate::workflow::Followed {
            layer: self.layer.clone()?,
            kept: self.kept.clone()?,
        })
    }

    /// Whether the run is in a circle of a recording: not at rest, nor in
    /// another circle without one.
    fn in_a_recording(&self) -> bool {
        self.position.circle != REST
            && self
                .kept
                .as_ref()
                .is_none_or(|kept| !kept.idle.contains(&self.position.circle))
    }

    /// Whether the workflow followed has another circle without a recording
    /// than rest: only then a key may switch, and only then what is
    /// remembered and what ends goes through the run in every case.
    pub(super) fn has_states(&self) -> bool {
        self.kept.as_ref().is_some_and(|kept| kept.has_states())
    }

    /// Whether this workflow or another profile's has circles between
    /// recordings: only then each key's release counts.
    pub(super) fn knows_states(&self) -> bool {
        self.has_states() || self.homes.any()
    }

    /// The run goes back to the circle the recording came from, or to the
    /// one the keys that went up since lead on to from there.
    fn go_home(&mut self) {
        let home = self.kept.as_ref().map(|kept| self.homes.back(kept));
        self.position.circle = home.map_or(REST, |home| home.circle);
    }

    /// What applies now, for whoever registers the keys.
    pub(super) fn standing(&self) -> Standing {
        let mut held: Vec<String> = if self.knows_states() {
            self.position
                .held
                .iter()
                .map(|held| held.keys.clone())
                .collect()
        } else {
            Vec::new()
        };
        for keys in &self.pressed_at_work {
            if !held.iter().any(|down| same_press(down, keys)) {
                held.push(keys.clone());
            }
        }
        self.homes.standing(held)
    }

    /// The run goes to rest from any circle without a recording; nothing
    /// while one runs.
    pub(super) fn back_to_rest(&mut self) {
        if self.in_a_recording() || self.recorded {
            return;
        }
        self.position.circle = REST;
        self.remembers(None);
        self.note_circle(CircleChange::ToRest);
    }

    /// The run took a box without a step from one circle without a
    /// recording to another: noted at once, before what follows it is told.
    fn note_circle(&mut self, why: CircleChange) {
        if self.in_a_recording() {
            return;
        }
        if let Some(kept) = self.kept.clone() {
            self.homes.note(&kept, &self.position, why, self.remembers);
        }
    }

    /// `event` while a dictation is at work, in a workflow with circles
    /// between recordings: a box that only leads from one to another is
    /// taken at once, since the dictation's end stands with the box that
    /// ended it. Anything else is left; what a press starts is kept for
    /// [`Self::press_at_work`]. Whether it was taken.
    pub(super) fn switches_at_work(&mut self, event: Event, at: Instant) -> bool {
        let Some(kept) = self.kept.clone().filter(|kept| kept.has_states()) else {
            return false;
        };
        self.at_work = Some(None);
        if self.in_a_recording() {
            return false;
        }
        let now = self.ms(at);
        if let Event::Release(keys) = event {
            self.pressed_at_work.retain(|down| !same_press(down, keys));
            self.let_homes_hear(keys, at);
        }
        let mut position = self.position.clone();
        if let Event::Press(keys) = event {
            crate::workflow::run::forget_unheard_release(&mut position, keys, false);
        }
        let ran = step(&kept.made.workflow, &position, event, now);
        if ran.refused.is_none() && ran.taken.iter().all(|exit| exit.steps.is_empty()) {
            self.position = ran.position;
            return true;
        }
        let starts = decisions(&kept.made, &ran.taken).ok().and_then(|decided| {
            decided
                .into_iter()
                .filter_map(done_of)
                .find_map(|done| match done {
                    Done::Start(id) | Done::Secret(id) => Some((id, false)),
                    Done::StartInstruction(id) => Some((id, true)),
                    _ => None,
                })
        });
        self.at_work = Some(starts.map(|(id, instructs)| {
            let press = self.press_of(&id);
            // How the key of an instruction at rest drives it no role says,
            // and a start of one leaves it to its release.
            let exit = ran.taken.first().filter(|_| instructs);
            let Some(exit) = exit.filter(|_| self.drives(&id).is_none()) else {
                return press;
            };
            super::Press {
                mode: mode_of(crate::workflow::drives(
                    &kept.made.workflow,
                    &kept.idle,
                    exit,
                )),
                ..press
            }
        }));
        false
    }

    /// What the press taken by [`Self::switches_at_work`] starts, once:
    /// `None` where the run didn't say.
    pub(super) fn press_at_work(&mut self) -> Option<Option<super::Press>> {
        self.at_work.take()
    }

    /// How the key of the start `binding_id` drives its recording, where
    /// the roles of the lists' keys don't say it (`Kept::starts`).
    fn drives(&self, binding_id: &str) -> Option<super::PressMode> {
        let drives = self.kept.as_ref()?.starts.get(binding_id)?;
        Some(mode_of(*drives))
    }

    /// The press a start under `binding_id` is.
    fn press_of(&self, binding_id: &str) -> super::Press {
        let roles = self
            .kept
            .as_ref()
            .and_then(|kept| kept.roles.get(binding_id));
        let mode = self.drives(binding_id).unwrap_or(match roles {
            Some(roles) if roles.hold.is_none() => super::PressMode::Tap,
            Some(roles) if roles.start.is_none() => super::PressMode::Hold,
            _ => super::PressMode::Auto,
        });
        super::Press {
            mode,
            hold_id: roles.and_then(|roles| roles.hold.clone()),
            by_key: true,
        }
    }

    /// The press of the start the run decided in this step, where the
    /// roles of the lists' keys don't say how its key drives the recording.
    pub(super) fn own_press(&self) -> Option<super::Press> {
        let binding_id = self
            .starts(false, "")
            .or_else(|| self.starts(true, ""))
            .or_else(|| self.starts_instruction())?;
        self.drawn_press(&binding_id)
    }

    /// The press a start under `binding_id` is, where the roles of the
    /// lists' keys don't say it.
    pub(super) fn drawn_press(&self, binding_id: &str) -> Option<super::Press> {
        self.drives(binding_id)?;
        Some(self.press_of(binding_id))
    }

    /// When the next hold time passes in a circle without a recording that
    /// waits for one: the run takes its box then. In a recording the run
    /// takes it with the next event, one that starts a recording waits while a
    /// dictation is `at_work`, and every one while a press is remembered,
    /// which nothing else is taken before.
    pub(super) fn hold_time_due(&self, at_work: bool) -> Option<Instant> {
        let kept = self.kept.as_ref().filter(|kept| kept.has_states())?;
        if self.in_a_recording() || self.recorded || self.remembers {
            return None;
        }
        let due = next_due(&kept.made.workflow, &self.position)?;
        if at_work {
            let ran = step(&kept.made.workflow, &self.position, Event::Tick, due);
            if ran.taken.iter().any(|exit| !exit.steps.is_empty()) {
                return None;
            }
        }
        Some(self.t0? + Duration::from_millis(due))
    }

    /// The key whose hold time passes next.
    pub(super) fn key_due(&self) -> Option<String> {
        let kept = self.kept.as_ref()?;
        let due = next_due(&kept.made.workflow, &self.position)?;
        let ran = step(&kept.made.workflow, &self.position, Event::Tick, due);
        ran.taken.first()?.keys.clone()
    }

    /// The run hears that time passed.
    pub(super) fn time_passed(&mut self, at: Instant) {
        self.run(Event::Tick, at);
    }

    /// The circle the run is in, while it is in step with the coordinator.
    #[cfg(test)]
    pub(super) fn circle(&self) -> Option<u32> {
        (!self.lost).then_some(self.position.circle)
    }

    fn ms(&mut self, at: Instant) -> u64 {
        let t0 = *self
            .t0
            .get_or_insert_with(|| at.checked_sub(BEFORE_FIRST).unwrap_or(at));
        at.saturating_duration_since(t0).as_millis() as u64
    }

    fn run(&mut self, event: Event, at: Instant) {
        let now = self.ms(at);
        let Some(kept) = self.kept.clone() else {
            return;
        };
        if event != Event::Tick {
            self.before_switch = None;
        }
        let ran = step(&kept.made.workflow, &self.position, event, now);
        if let Some(refused) = ran.refused {
            info!("The workflow's exit {} has a step unknown here", refused.id);
        }
        match decisions(&kept.made, &ran.taken) {
            Ok(decided) => {
                for done in decided.into_iter().filter_map(done_of) {
                    let done = match done {
                        Done::Secret(binding_id) if !self.held_back => {
                            self.shown_at_once = true;
                            Done::Start(binding_id)
                        }
                        Done::Start(binding_id) if self.held_back => {
                            self.shown_late = true;
                            Done::Secret(binding_id)
                        }
                        Done::Reveal if self.shown_at_once => continue,
                        done => done,
                    };
                    let done = self.as_begun(&kept, done);
                    if matches!(
                        done,
                        Done::Start(_) | Done::Secret(_) | Done::StartInstruction(_)
                    ) {
                        self.began = Some(kept.clone());
                    }
                    self.decided.push(done);
                }
            }
            Err(unnamed) => info!("The workflow's exit {} stands for no entry", unnamed.exit),
        }
        self.position = ran.position;
    }

    /// `end`, read in the workflow of the profile whose keys apply now (a
    /// command's from outside, `workflow::commands::command`), in the ids of
    /// the profile the recording began in, as [`Self::as_begun`] says the
    /// run's own; as it is where no end there follows into it.
    pub(super) fn end_as_begun(&self, end: EndChoice) -> EndChoice {
        match (&self.began, &self.kept) {
            (Some(began), Some(kept)) if !Arc::ptr_eq(began, kept) => {
                crate::end_keys::as_begun(&began.values, &kept.values, &end).unwrap_or(end)
            }
            _ => end,
        }
    }

    /// An end the run decided in `kept`, the workflow of the profile whose
    /// keys apply now, in the ids of the profile the recording began in,
    /// which the dictation's end follows into the profile it ends in
    /// (`end_keys::followed`, by `app_profiles::settle_at_end`): so that an
    /// id the other profile has on another key never stands for this one
    /// (A239, 4). Where no end there follows into it, the run rules no
    /// more until rest and the coordinator's own rules decide.
    fn as_begun(&mut self, kept: &Arc<Kept>, done: Done) -> Done {
        let (Done::Stop(end), Some(began)) = (&done, &self.began) else {
            return done;
        };
        if Arc::ptr_eq(began, kept) {
            return done;
        }
        match crate::end_keys::as_begun(&began.values, &kept.values, end) {
            Some(end) => Done::Stop(end),
            None => {
                info!("The workflow's end names no end of the profile the recording began in");
                self.lost = true;
                done
            }
        }
    }

    /// The end the workflow the recording began in, else the one followed
    /// now, draws for `binding_id`, a hold key of its own
    /// ([`crate::workflow::roles::own_hold_end`]), where the run doesn't rule.
    pub(super) fn own_hold_end(&self, binding_id: &str) -> Option<EndChoice> {
        let kept = self.began.as_ref().or(self.kept.as_ref())?;
        crate::workflow::roles::own_hold_end(&kept.made, binding_id)
    }

    /// Whether the recording `binding_id` starts runs on after its key was
    /// held and let go of ([`crate::workflow::roles::outlives_its_hold`]).
    pub(super) fn outlives_its_hold(&self, binding_id: &str) -> bool {
        self.kept.as_ref().is_some_and(|kept| {
            kept.roles.get(binding_id).is_some_and(|roles| {
                crate::workflow::roles::outlives_its_hold(&kept.made, roles, binding_id)
            })
        })
    }

    /// What the run decided in this step of the coordinator, where it is
    /// the one to decide: a workflow that runs, followed in step, nothing
    /// decided outside it so far.
    pub(super) fn ruling(&self) -> Option<&[Done]> {
        (self.kept.is_some() && !self.lost && !self.outside).then_some(self.decided.as_slice())
    }

    /// The end the run decided in this step: `Some(None)` where it rules
    /// and decided none, `None` where it doesn't rule.
    pub(super) fn ruled_end(&self) -> Option<Option<EndChoice>> {
        self.ruling().map(|ruled| {
            ruled.iter().find_map(|done| match done {
                Done::Stop(end) => Some(end.clone()),
                _ => None,
            })
        })
    }

    /// Whether the run would end the recording if `keys` went up at `at`,
    /// where it is the one to decide.
    pub(super) fn ends_going_up(&mut self, keys: &str, at: Instant) -> bool {
        let now = self.ms(at);
        let Some(kept) = self.kept.as_ref().filter(|_| !self.lost && !self.outside) else {
            return false;
        };
        let ran = step(
            &kept.made.workflow,
            &self.position,
            Event::Release(keys),
            now,
        );
        decisions(&kept.made, &ran.taken).is_ok_and(|decided| {
            decided
                .iter()
                .any(|decision| matches!(decision, Decision::Stop(_)))
        })
    }

    /// The instruction the run cut to in this step, as [`Self::ruled_end`].
    pub(super) fn ruled_instruction(&self) -> Option<Option<String>> {
        self.ruling().map(|ruled| {
            ruled.iter().find_map(|done| match done {
                Done::Instruction(id) => Some(id.clone()),
                _ => None,
            })
        })
    }

    /// Whether the hold time of a secret recording's key shows it: as the
    /// run decided it, and where that doesn't rule, always.
    pub(super) fn reveals(&self) -> bool {
        self.ruling()
            .is_none_or(|ruled| ruled.contains(&Done::Reveal))
    }

    /// The binding a press at rest starts under, secretly or not, as the
    /// run decided it; nothing where it decided no start. Where the run
    /// doesn't rule, `binding_id`, the coordinator's own rule.
    pub(super) fn starts(&self, secretly: bool, binding_id: &str) -> Option<String> {
        let Some(ruled) = self.ruling() else {
            return Some(binding_id.to_string());
        };
        ruled.iter().find_map(|done| match done {
            Done::Start(id) if !secretly => Some(id.clone()),
            Done::Secret(id) if secretly => Some(id.clone()),
            _ => None,
        })
    }

    /// The binding a press at rest starts the spoken instruction under, as
    /// the run decided it (A8 at rest); nothing where it decided none or
    /// doesn't rule.
    pub(super) fn starts_instruction(&self) -> Option<String> {
        self.ruling()?.iter().find_map(|done| match done {
            Done::StartInstruction(id) => Some(id.clone()),
            _ => None,
        })
    }

    /// Whether `binding_id` is one an exit out of a circle without a
    /// recording starts the spoken instruction under: a press of it
    /// remembered while a dictation was at work starts the instruction.
    pub(super) fn instruction_binding(&self, binding_id: &str) -> bool {
        let Some(kept) = self.kept.as_ref() else {
            return false;
        };
        let idle = |circle: u32| kept.idle.contains(&circle);
        kept.made
            .workflow
            .exits
            .iter()
            .filter(|exit| idle(exit.from))
            .filter_map(|exit| crate::workflow::decide::of_exit_in(&kept.made, exit, &idle).ok())
            .flatten()
            .any(|decision| {
                matches!(decision, Decision::StartInstruction { binding_id: of } if of == binding_id)
            })
    }

    /// A combination went down.
    pub(super) fn press(&mut self, keys: &str, at: Instant) {
        crate::workflow::run::forget_unheard_release(&mut self.position, keys, false);
        if self.in_a_recording() || self.recorded {
            self.let_home_hear_press(keys, at);
        }
        if self.shown_at_once {
            self.run(Event::Tick, at);
            if self.waits_to_show() {
                // The boxes there for another key say that the first one is
                // typed, which a key that shows its recording already isn't.
                let now = self.ms(at);
                crate::workflow::run::note_edge(&mut self.position, keys, true, now);
                self.before_switch = None;
                return;
            }
        }
        self.run(Event::Press(keys), at);
    }

    /// Whether the recording is in the circle of a secret start, whose hold
    /// time shows it.
    fn waits_to_show(&self) -> bool {
        let shows = |exit: &crate::workflow::Exit| {
            let mut steps = exit.steps.iter();
            exit.on == crate::workflow::On::Time
                && steps.any(|step| step.action == crate::workflow::Action::RevealRecording)
        };
        self.workflow()
            .is_some_and(|workflow| workflow.exits_from(self.position.circle).any(shows))
    }

    /// A combination went down whose press the keyboard library holds back
    /// from the app in front until it is a tap or a hold.
    pub(super) fn press_held_back(&mut self, keys: &str, at: Instant) {
        self.held_back = true;
        self.press(keys, at);
        self.held_back = false;
    }

    /// A combination went up.
    pub(super) fn release(&mut self, keys: &str, at: Instant) {
        self.pressed_at_work.retain(|down| !same_press(down, keys));
        self.let_homes_hear(keys, at);
        self.run(Event::Release(keys), at);
    }

    /// `keys` went up, also for the circles the run isn't in now.
    fn let_homes_hear(&mut self, keys: &str, at: Instant) {
        if !self.homes.any() {
            return;
        }
        let now = self.ms(at);
        let runs = self.in_a_recording() || self.recorded || self.remembers;
        let current = self.kept.clone().filter(|_| !runs);
        self.homes.released(keys, current.as_ref(), now);
    }

    /// `keys` went down, also for the circle the recording came from.
    fn let_home_hear_press(&mut self, keys: &str, at: Instant) {
        let now = self.ms(at);
        if let Some(began) = self.began.as_ref().or(self.kept.as_ref()) {
            self.homes.pressed(keys, began, now);
        }
    }

    /// A combination went down or up where the coordinator decides
    /// outside the workflow (a dictation is processed, a release it let go
    /// of in its grace): the run takes no exit for it, but knows which keys
    /// are down, so that a key let go of meanwhile starts what it starts at
    /// its next press once the coordinator is idle again, and one still
    /// down starts nothing with its repeats.
    pub(super) fn edge_outside(&mut self, keys: &str, pressed: bool, at: Instant) {
        self.pressed_at_work.retain(|down| !same_press(down, keys));
        if !pressed {
            self.let_homes_hear(keys, at);
        } else {
            self.pressed_at_work.push(keys.to_string());
            if self.remembers {
                self.let_home_hear_press(keys, at);
            }
        }
        let now = self.ms(at);
        crate::workflow::run::note_edge(&mut self.position, keys, pressed, now);
    }

    /// An end or instruction key went up that means nothing in the workflow
    /// whose keys apply: it may have gone down in another profile's, whose
    /// circles between recordings know the keys down in them.
    pub(super) fn up_elsewhere(&mut self, keys: &str, at: Instant) {
        if self.homes.any() {
            self.edge_outside(keys, false, at);
        }
    }

    /// A toggle from outside, by its name in the workflow.
    /// The app read what it starts and ends with in the profile in use
    /// (`signal_handle`), which isn't the run's where a held key keeps the
    /// keys in the profile it began in (`app_profiles::HeldKey`): then the
    /// coordinator decides it outside the run, which goes to rest where it
    /// ends a recording. A command the circle of a recording has no exit
    /// for changes nothing.
    pub(super) fn command(&mut self, binding_id: &str, from: &External, at: Instant) {
        self.command_drawn = None;
        let name = match from {
            External::Own(end) => {
                let name = self.toggle_of(binding_id, end);
                let starts = |name| self.leads_to_a_recording(name);
                if !self.in_a_recording() && !name.is_some_and(starts) {
                    // It is no command, so it starts its dictation all the
                    // same, outside the run, which stays in its circle.
                    self.lose();
                    return;
                }
                name
            }
            External::Command(command) => {
                let in_a_recording = self.in_a_recording();
                if in_a_recording && !self.lost {
                    self.command_drawn = self.has_exit_for(command.name, at);
                    if self.command_drawn == Some(false) {
                        info!("The circle of the recording has no box for the command");
                        return;
                    }
                }
                let read_here = self.kept.as_ref().is_some_and(|kept| {
                    crate::workflow::commands::read(&kept.made, command.name) == *command
                });
                // What the other profile doesn't say, only the run can.
                let unsaid = if in_a_recording {
                    command.end.is_none()
                } else {
                    self.position.circle != REST || command.binding_id.is_none()
                };
                (read_here || unsaid).then_some(command.name)
            }
        };
        match name {
            Some(name) => self.run(Event::Command(name), at),
            None if self.in_a_recording() => self.rest(),
            // In another circle than rest it does what is drawn there, and
            // nothing is.
            None if self.position.circle != REST => {
                info!(
                    "The command does nothing in circle {}",
                    self.position.circle
                )
            }
            None => self.lose(),
        }
    }

    /// Whether the circle the run is in at `at`, the hold times that passed
    /// by then taken, has an exit for the command `name`; `None` without a
    /// workflow.
    fn has_exit_for(&mut self, name: &str, at: Instant) -> Option<bool> {
        let now = self.ms(at);
        let kept = self.kept.as_ref()?;
        let workflow = &kept.made.workflow;
        let circle = step(workflow, &self.position, Event::Tick, now)
            .position
            .circle;
        Some(self.has_box_for(circle, name))
    }

    /// Whether `circle` has an exit for the command `name`.
    pub(super) fn has_box_for(&self, circle: u32, name: &str) -> bool {
        let is = |exit: &crate::workflow::Exit| crate::workflow::commands::is_for(exit, name);
        self.workflow()
            .is_some_and(|workflow| workflow.exits_from(circle).any(is))
    }

    /// The circle the command `name` leads to out of the one without a
    /// recording the run stands in.
    pub(super) fn leads_to(&self, name: &str) -> Option<u32> {
        let mut exits = self.workflow()?.exits_from(self.position.circle);
        let exit = exits.find(|exit| crate::workflow::commands::is_for(exit, name))?;
        (!self.in_a_recording()).then_some(exit.to)
    }

    fn leads_to_a_recording(&self, name: &str) -> bool {
        let idle = self.kept.as_ref().map(|kept| &kept.idle);
        self.leads_to(name)
            .is_some_and(|circle| idle.is_some_and(|idle| !idle.contains(&circle)))
    }

    /// Whether the circle of the recording has an exit for the command that
    /// came last; `None` where the run doesn't know its circle.
    pub(super) fn command_drawn(&self) -> Option<bool> {
        self.command_drawn
    }

    /// The workflow followed now.
    pub(super) fn workflow(&self) -> Option<&crate::workflow::Workflow> {
        self.kept.as_ref().map(|kept| &kept.made.workflow)
    }

    /// The workflow's name for `from`.
    pub(super) fn name_of(&self, binding_id: &str, from: &External) -> Option<&'static str> {
        match from {
            External::Command(command) => Some(command.name),
            External::Own(end) => self.toggle_of(binding_id, end),
        }
    }

    /// The command of the workflow that starts under `binding_id` and ends
    /// with `end` (`workflow::commands::toggle`).
    fn toggle_of(&self, binding_id: &str, end: &EndChoice) -> Option<&'static str> {
        let kept = self.kept.as_ref()?;
        [
            crate::workflow::TOGGLE,
            crate::workflow::TOGGLE_POST_PROCESS,
        ]
        .into_iter()
        .find(|name| {
            crate::workflow::commands::toggle(&kept.made, name)
                .is_some_and(|toggle| toggle.binding_id == binding_id && toggle.end == *end)
        })
    }

    /// The press of an end shortcut, or of an instruction shortcut's edge:
    /// `combo`, the combination it came as, where a box of a recording
    /// names it, for another key may stand for the same entry; else the
    /// combination its entry's exit presses, the one `combo` is without its
    /// side first. An end shortcut's release goes
    /// up with its press, unless the press went on to the instruction: that
    /// key's release comes ([`super::CoordinatorState::on_end_key_edge`]).
    pub(super) fn entry_key(&mut self, origin: &Origin, combo: &str, pressed: bool, at: Instant) {
        let Some(kept) = self.kept.clone() else {
            return;
        };
        let pressed_in_a_recording = || {
            let exits = kept.made.workflow.exits.iter();
            exits.filter(|exit| {
                !kept.idle.contains(&exit.from) && exit.on == crate::workflow::On::Press
            })
        };
        let named = pressed_in_a_recording().any(|exit| {
            let keys = exit.keys.as_deref();
            keys.is_some_and(|keys| crate::key_sides::identical_press(keys, combo))
        });
        let of_the_entry = || {
            pressed_in_a_recording()
                .filter(|exit| kept.made.origins.get(&exit.id) == Some(origin))
                .filter_map(|exit| exit.keys.clone())
        };
        let keys = if named {
            Some(combo.to_string())
        } else {
            // A key named with its side comes for either side where the
            // system knows none (`key_sides::same_press`).
            of_the_entry()
                .find(|keys| crate::key_sides::same_press(keys, combo))
                .or_else(|| of_the_entry().next())
        };
        let Some(keys) = keys else {
            // No exit stands for that entry: the coordinator decides it.
            self.outside = true;
            if !pressed {
                self.up_elsewhere(combo, at);
            }
            return;
        };
        if pressed {
            crate::workflow::run::forget_unheard_release(&mut self.position, &keys, true);
            self.press(&keys, at);
        }
        let cuts = matches!(self.ruled_instruction(), Some(Some(_)));
        if !pressed || matches!(origin, Origin::Ends(_)) && !cuts {
            self.release(&keys, at);
        }
        if !pressed && !crate::key_sides::same_press(&keys, combo) {
            // The entry has another key here than where it went down.
            self.up_elsewhere(combo, at);
        }
    }

    /// An end a press of `keys` stands for in any recording of the
    /// workflow: for a box's key no end shortcut stands for, or one that
    /// comes under the box's own binding, while the run doesn't rule, so that it still ends the recording.
    pub(super) fn any_end(&self, keys: &str) -> Option<EndChoice> {
        let kept = self.kept.as_ref()?;
        kept.made.workflow.exits.iter().find_map(|exit| {
            let pressed = exit.on == crate::workflow::On::Press
                && exit
                    .keys
                    .as_deref()
                    .is_some_and(|named| crate::key_sides::same_press(named, keys));
            match kept.made.origins.get(&exit.id) {
                Some(Origin::Ends(end)) if pressed => Some(end.clone()),
                _ => None,
            }
        })
    }

    /// The keyboard library reports the hold of a tap-through press: its
    /// hold time passed, by the library's clock.
    pub(super) fn held(&mut self, at: Instant) {
        let due = self
            .kept
            .as_ref()
            .and_then(|kept| next_due(&kept.made.workflow, &self.position));
        let now = self.ms(at);
        let at = match due {
            Some(due) if due > now => at + Duration::from_millis(due - now),
            _ => at,
        };
        if std::mem::take(&mut self.shown_late) {
            self.decided.push(Done::Reveal);
        }
        self.run(Event::Tick, at);
    }

    /// Whether the secret recording of the press held back of `keys`, which
    /// went up as a tap, runs on and shows now: its start is drawn open and
    /// nothing drops it there. Never where the key may have been typed. Where
    /// it goes though nothing is drawn to drop it, the run goes with it.
    pub(super) fn runs_on_tapped(&mut self, keys: &str) -> bool {
        let open = std::mem::take(&mut self.shown_late);
        if self.ruling().is_none() || !self.in_a_recording() {
            return false;
        }
        if open && !crate::key_combo::rules::may_be_typed_on_macos(keys) {
            self.decided.push(Done::Reveal);
            return true;
        }
        self.rest();
        false
    }

    /// The coordinator decided outside the workflow and records no more:
    /// the run is back in the circle the recording came from. The keys stay
    /// down.
    pub(super) fn rest(&mut self) {
        if self.in_a_recording() {
            self.go_home();
        }
        self.switched = false;
        self.before_switch = None;
        self.began = None;
        self.shown_at_once = false;
        self.shown_late = false;
        self.outside = true;
        self.waiting = None;
    }

    /// The coordinator went where the workflow doesn't follow.
    pub(super) fn lose(&mut self) {
        self.lost = true;
    }

    /// The coordinator ran `effect`.
    pub(super) fn saw(&mut self, effect: &Effect) {
        let done = match effect {
            Effect::Start { binding_id, .. } => Done::Start(binding_id.clone()),
            Effect::StartInstruction { binding_id, .. } => {
                Done::StartInstruction(binding_id.clone())
            }
            Effect::StartSecret { binding_id, .. } => Done::Secret(binding_id.clone()),
            Effect::Reveal { .. } => Done::Reveal,
            Effect::Discard { .. } | Effect::DiscardSecret { .. } => Done::Discard,
            Effect::BeginInstruction { instruction_id, .. } => {
                Done::Instruction(instruction_id.clone())
            }
            Effect::Stop { end, .. } => Done::Stop(end.clone()),
            Effect::Cancel(_) | Effect::TellStartHeld { .. } => return,
        };
        self.done.push(done);
    }

    /// After a step of the coordinator, whose state is `recording` or not:
    /// holds what the run decided against what the coordinator did, and
    /// says in the log where they differ.
    pub(super) fn settle(&mut self, recording: bool) {
        let decided = without_reveal_before_stop(std::mem::take(&mut self.decided));
        let done = without_reveal_before_stop(std::mem::take(&mut self.done));
        if self.kept.is_none() {
            return;
        }
        if !self.lost && !std::mem::take(&mut self.outside) {
            let alike = |a: &Done, b: &Done| match (a, b) {
                (Done::Stop(_), Done::Stop(_)) if self.switched => true,
                _ => a == b,
            };
            let same_things =
                decided.len() == done.len() && decided.iter().zip(&done).all(|(a, b)| alike(a, b));
            let at_rest = !self.in_a_recording();
            if !same_things || at_rest == recording {
                self.differed += 1;
                let difference = format!(
                    "coordinator {done:?} ({}), workflow {decided:?} (circle {})",
                    if recording { "recording" } else { "at rest" },
                    self.position.circle
                );
                info!("The workflow would have decided otherwise: {difference}");
                self.last_difference = Some(difference);
                // Out of step: the coordinator's own rules decide until
                // it is at rest again, so a key the run took otherwise
                // never leaves a recording without a way to end.
                self.lost = true;
            }
        }
        self.outside = false;
        self.at_work = None;
        let why = if std::mem::replace(&mut self.recorded, recording) || recording {
            CircleChange::Dictation
        } else {
            CircleChange::Switched
        };
        if !recording {
            self.lost = false;
            self.dictates_in = None;
            if self.in_a_recording() {
                self.go_home();
            } else if let Some(kept) = self.kept.as_ref().filter(|_| !self.remembers) {
                let began = self.began.as_ref().unwrap_or(kept);
                self.position.circle = self.homes.led_on(began, kept, self.position.circle);
            }
            self.note_circle(why);
            self.switched = false;
            self.before_switch = None;
            self.began = None;
            self.shown_at_once = false;
            self.shown_late = false;
            self.waiting = None;
        } else if !self.in_a_recording() {
            // A recording the run doesn't follow: no key leads it on from
            // the circle it stands in meanwhile.
            self.go_home();
            self.switched = false;
        }
    }
}

fn mode_of(drives: Drives) -> super::PressMode {
    match drives {
        Drives::Tapped => super::PressMode::Tap,
        Drives::Held => super::PressMode::Hold,
        Drives::Either => super::PressMode::Auto,
    }
}

/// A decision in the words both sides share; a key handed on is the
/// library's and the app's, not the coordinator's.
fn done_of(decision: Decision) -> Option<Done> {
    Some(match decision {
        Decision::Start { binding_id } => Done::Start(binding_id),
        Decision::StartSecret { binding_id } => Done::Secret(binding_id),
        Decision::Reveal => Done::Reveal,
        Decision::Discard => Done::Discard,
        Decision::Instruction { id } => Done::Instruction(id),
        Decision::Stop(end) => Done::Stop(end),
        Decision::StartInstruction { binding_id } => Done::StartInstruction(binding_id),
        Decision::PassKey(_) => return None,
    })
}

/// A stop of a secret recording shows it first in the workflow; the
/// coordinator's stop does both (`coordinator_effects`).
fn without_reveal_before_stop(decided: Vec<Done>) -> Vec<Done> {
    let mut kept: Vec<Done> = Vec::with_capacity(decided.len());
    for done in decided {
        if matches!(done, Done::Stop(_)) && kept.last() == Some(&Done::Reveal) {
            kept.pop();
        }
        kept.push(done);
    }
    kept
}

impl super::CoordinatorState {
    /// The run takes `input` as the coordinator takes it, once the grace
    /// and the debounce let it through (`on_input`).
    pub(super) fn follow_input(&mut self, input: &super::InputEvent, now: Instant) {
        if self.stage == super::Stage::Processing
            && self.pending_press.is_none()
            && self.switch_at_work(input, now)
        {
            return;
        }
        if self.stage == super::Stage::Processing {
            // A press remembered while a dictation is at work: decided
            // outside the workflow, but the keys down are noted.
            self.follow.lose();
            if input.external.is_none() {
                self.follow
                    .edge_outside(&input.hotkey_string, input.is_pressed, now);
            }
            return;
        }
        if let Some(from) = &input.external {
            self.follow.command(&input.binding_id, from, now);
        } else if input.is_pressed {
            self.follow.press(&input.hotkey_string, now);
        } else if self.instruction.as_ref().is_some_and(|press| {
            press.via.as_deref() == Some(input.binding_id.as_str())
                && !press.locked
                && press.released_at.is_none()
        }) {
            // It waits out its grace ([`super::InstructionPress::released_at`]).
            self.follow.waiting = Some((input.hotkey_string.clone(), now));
        } else {
            self.follow.release(&input.hotkey_string, now);
        }
    }

    /// `input` while a dictation is at work, where it only switches
    /// ([`Follow::switches_at_work`]).
    fn switch_at_work(&mut self, input: &super::InputEvent, now: Instant) -> bool {
        let keys = input.hotkey_string.as_str();
        let event = match &input.external {
            Some(from) => match self.follow.name_of(&input.binding_id, from) {
                Some(name) => Event::Command(name),
                None => return false,
            },
            None if input.is_pressed => Event::Press(keys),
            None => Event::Release(keys),
        };
        self.follow.switches_at_work(event, now)
    }

    /// A key's press during a recording, carried out as the workflow's run
    /// decided it ([`Follow::ruling`]): an end with the end its exit stands
    /// for, the cut to an instruction, or nothing. `None` where the run
    /// doesn't rule (no workflow that runs, out of step): the coordinator's
    /// own rules decide then. The way out of a key lock (`key_lock`) lies
    /// outside the workflow: where the run decided nothing, it still ends.
    pub(super) fn press_as_ruled(
        &mut self,
        input: &super::InputEvent,
        now: Instant,
    ) -> Option<Option<Effect>> {
        let (super::Stage::Recording(id) | super::Stage::Instruction(id)) = &self.stage else {
            return None;
        };
        if input.external.is_some() || !input.is_pressed {
            return None;
        }
        let id = id.clone();
        let in_instruction = matches!(self.stage, super::Stage::Instruction(_));
        let ruled = self.follow.ruling()?;
        let end = ruled.iter().find_map(|done| match done {
            Done::Stop(end) => Some(end.clone()),
            _ => None,
        });
        let instruction = ruled.iter().find_map(|done| match done {
            Done::Instruction(id) => Some(id.clone()),
            _ => None,
        });
        if let Some(end) = end {
            // A key-up still in its grace window belongs to this recording.
            self.let_pending_release_go();
            return Some(Some(self.begin_processing_with(
                id,
                input.hotkey_string.clone(),
                end,
            )));
        }
        if let (Some(instruction_id), false) = (instruction, in_instruction) {
            return Some(self.begin_instruction(
                &instruction_id,
                &input.hotkey_string,
                Some(input.binding_id.clone()),
                now,
                input.hold_threshold,
            ));
        }
        let held = id == input.binding_id && !self.is_locked();
        let instruction_key = input.roles.instruction.is_some();
        if input.roles.way_out && !held && !instruction_key {
            self.let_pending_release_go();
            self.follow.rest();
            return Some(Some(self.begin_processing_with(
                id,
                input.hotkey_string.clone(),
                EndChoice::InsertOnly,
            )));
        }
        Some(None)
    }

    /// The release of the key that holds the recording `binding_id`, once
    /// its grace ran out, carried out as the workflow's run decided it: an
    /// end with the end its exit stands for, the recording dropped (a hold
    /// shortcut alone released too soon), or nothing, and then the
    /// recording outlives its key. `None` where the run doesn't rule.
    pub(super) fn release_as_ruled(
        &mut self,
        binding_id: &str,
        hotkey_string: &str,
    ) -> Option<Option<Effect>> {
        let ruled = self.follow.ruling()?;
        let end = ruled.iter().find_map(|done| match done {
            Done::Stop(end) => Some(end.clone()),
            _ => None,
        });
        let discard = ruled.contains(&Done::Discard);
        if let Some(end) = end {
            return Some(Some(self.begin_processing_with(
                binding_id.to_string(),
                hotkey_string.to_string(),
                end,
            )));
        }
        if discard {
            return Some(Some(self.discard(binding_id.to_string())));
        }
        if let Some(hold) = &mut self.hold {
            hold.locked = true;
        }
        Some(None)
    }

    /// The release waiting out its grace is let go of without reaching
    /// anything (the recording ended or went otherwise meanwhile): its key
    /// is up all the same, for the run too.
    pub(super) fn let_pending_release_go(&mut self) {
        if let Some(pending) = self.pending_release.take() {
            self.follow
                .edge_outside(&pending.hotkey_string, false, pending.released_at);
        }
    }

    /// The release of the key an instruction came as was a repeat's: the
    /// key is still down.
    pub(super) fn follow_repeat(&mut self) {
        self.follow.waiting = None;
    }

    /// After a step: the run held against what the coordinator did.
    pub(super) fn settle_follow(&mut self) {
        let recording = matches!(
            self.stage,
            super::Stage::Recording(_) | super::Stage::Instruction(_)
        );
        let remembered = self.pending_press.as_ref();
        self.follow
            .remembers(remembered.map(|pending| pending.hotkey_string.as_str()));
        self.follow.settle(recording);
    }

    /// That release waited out its grace.
    pub(super) fn follow_waiting_release(&mut self) {
        if let Some((keys, at)) = self.follow.waiting.take() {
            self.follow.release(&keys, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::append_text::KeyPlatform;
    use crate::profiles::ProfileValues;
    use crate::settings::{get_default_settings_for, KeyboardImplementation, SystemFacts};

    fn factory() -> Arc<Kept> {
        let facts = SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        };
        let values = ProfileValues::from_settings(&get_default_settings_for(&facts));
        Arc::new(crate::workflow::make(
            &values,
            300,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        ))
    }

    fn factory_with_hold(hold_ms: u64) -> Arc<Kept> {
        let facts = SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        };
        let values = ProfileValues::from_settings(&get_default_settings_for(&facts));
        Arc::new(crate::workflow::make(
            &values,
            hold_ms,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        ))
    }

    #[test]
    fn a_recording_keeps_the_workflow_it_began_with_when_its_layer_s_changes() {
        // The settings change while a recording runs (the page changed the
        // workflow of the profile the keys come from): the recording goes
        // on in the workflow it began with, and the next one, from rest,
        // runs the changed one.
        let began = factory();
        let changed = factory_with_hold(900);
        assert_ne!(began.made.workflow, changed.made.workflow);
        let mut follow = Follow::default();
        let t0 = Instant::now();
        follow.offer_in(Some(began.clone()), Some("default".to_string()), Some(t0));
        follow.press("ctrl+space", t0);
        follow.saw(&start("start_key:start"));
        follow.settle(true);
        assert_ne!(follow.position.circle, REST);
        let later = t0 + Duration::from_millis(50);
        follow.offer_in(
            Some(changed.clone()),
            Some("default".to_string()),
            Some(later),
        );
        let kept = follow.kept.clone().expect("a workflow");
        assert!(
            Arc::ptr_eq(&kept, &began),
            "the recording changed its workflow"
        );
        assert!(!follow.switched);
    }

    #[test]
    fn a_changed_workflow_runs_from_the_next_rest_on() {
        let began = factory();
        let changed = factory_with_hold(900);
        let mut follow = Follow::default();
        let t0 = Instant::now();
        follow.offer_in(Some(began), Some("default".to_string()), Some(t0));
        follow.offer_in(Some(changed.clone()), Some("default".to_string()), Some(t0));
        let kept = follow.kept.clone().expect("a workflow");
        assert!(Arc::ptr_eq(&kept, &changed));
    }

    #[test]
    fn another_profile_s_workflow_is_still_followed_during_a_recording() {
        // A239, 4: the application in front changes the profile; the run
        // goes on in the circle of the same meaning there, as before.
        let began = factory();
        let other = factory_with_hold(900);
        let mut follow = Follow::default();
        let t0 = Instant::now();
        follow.offer_in(Some(began), Some("default".to_string()), Some(t0));
        follow.press("ctrl+space", t0);
        follow.saw(&start("start_key:start"));
        follow.settle(true);
        let later = t0 + Duration::from_millis(50);
        follow.offer_in(
            Some(other.clone()),
            Some("profile_1795300000001".to_string()),
            Some(later),
        );
        let kept = follow.kept.clone().expect("a workflow");
        assert!(Arc::ptr_eq(&kept, &other));
        assert!(follow.switched);
    }

    /// A recording begun in `layer` with `began`.
    fn recording_in(layer: &str, began: &Arc<Kept>) -> (Follow, Instant) {
        let mut follow = Follow::default();
        let t0 = Instant::now();
        follow.offer_in(Some(began.clone()), Some(layer.to_string()), Some(t0));
        follow.press("ctrl+space", t0);
        follow.saw(&start("start_key:start"));
        follow.settle(true);
        assert_ne!(follow.position.circle, REST);
        (follow, t0)
    }

    #[test]
    fn a_change_of_the_layer_switched_to_is_kept_also_where_both_profiles_had_one_workflow() {
        // Two profiles that both follow the defaults' workflow: the
        // application in front switches from one to the other during the
        // recording (the same workflow, nothing to follow), and then the
        // settings of the one switched to change: the recording keeps its
        // workflow, since that is a change of the layer whose keys apply.
        let began = factory();
        let same = factory();
        let changed = factory_with_hold(900);
        let (mut follow, t0) = recording_in("profile_1795300000001", &began);
        follow.offer_in(
            Some(same),
            Some("profile_1795300000002".to_string()),
            Some(t0 + Duration::from_millis(20)),
        );
        follow.offer_in(
            Some(changed),
            Some("profile_1795300000002".to_string()),
            Some(t0 + Duration::from_millis(40)),
        );
        let kept = follow.kept.clone().expect("a workflow");
        assert!(Arc::ptr_eq(&kept, &began), "the change was followed");
        assert_eq!(
            follow.followed().map(|followed| followed.layer),
            Some("profile_1795300000002".to_string())
        );
    }

    #[test]
    fn a_profile_switch_after_one_with_the_same_workflow_is_still_followed() {
        // P to Q with the same workflow, then to R with another: R's is
        // followed, as every change of the profile whose keys apply (A239).
        let began = factory();
        let other = factory_with_hold(900);
        let (mut follow, t0) = recording_in("profile_1795300000001", &began);
        follow.offer_in(
            Some(factory()),
            Some("profile_1795300000002".to_string()),
            Some(t0 + Duration::from_millis(20)),
        );
        follow.offer_in(
            Some(other.clone()),
            Some("profile_1795300000003".to_string()),
            Some(t0 + Duration::from_millis(40)),
        );
        let kept = follow.kept.clone().expect("a workflow");
        assert!(Arc::ptr_eq(&kept, &other));
        assert!(follow.switched);
    }

    #[test]
    fn the_workflow_followed_is_named_with_its_layer_while_recording_and_never_at_rest() {
        let began = factory();
        let mut follow = Follow::default();
        let t0 = Instant::now();
        follow.offer_in(Some(began.clone()), Some("default".to_string()), Some(t0));
        assert!(follow.followed().is_none(), "at rest");
        let (follow, _) = recording_in("default", &began);
        let followed = follow.followed().expect("named while recording");
        assert_eq!(followed.layer, "default");
        assert!(Arc::ptr_eq(&followed.kept, &began));
    }

    fn start(binding_id: &str) -> Effect {
        Effect::Start {
            binding_id: binding_id.to_string(),
            hotkey_string: "ctrl+space".to_string(),
        }
    }

    #[test]
    fn a_press_decided_alike_counts_no_difference_and_another_does() {
        let mut follow = Follow::default();
        follow.offer(Some(factory()));
        let t0 = Instant::now();
        follow.press("ctrl+space", t0);
        follow.saw(&start("start_key:start"));
        follow.settle(true);
        assert_eq!(follow.differed, 0, "{:?}", follow.last_difference);
        // The coordinator ends the recording at the release of a tap,
        // where the workflow locks it.
        follow.release("ctrl+space", t0 + Duration::from_millis(100));
        follow.saw(&Effect::Stop {
            binding_id: "start_key:start".to_string(),
            hotkey_string: "ctrl+space".to_string(),
            end: EndChoice::Key("press".to_string()),
        });
        follow.settle(false);
        assert_eq!(follow.differed, 1);
        let difference = follow.last_difference.clone().unwrap_or_default();
        assert!(difference.contains("Stop(Key(\"press\"))"), "{difference}");
        // Both at rest again: the next press is followed afresh.
        follow.press("ctrl+space", t0 + Duration::from_millis(900));
        follow.saw(&start("start_key:start"));
        follow.settle(true);
        assert_eq!(follow.differed, 1, "{:?}", follow.last_difference);
    }

    #[test]
    fn a_workflow_with_an_error_is_not_followed() {
        let mut kept = Arc::try_unwrap(factory()).unwrap();
        kept.runs = false;
        let mut follow = Follow::default();
        follow.offer(Some(Arc::new(kept)));
        follow.press("ctrl+space", Instant::now());
        follow.saw(&start("start_key:start"));
        follow.settle(true);
        assert_eq!(follow.differed, 0);
        assert!(follow.kept.is_none());
    }

    fn key(
        combo: &str,
        is_pressed: bool,
        at: Instant,
        roles: crate::start_keys::Roles,
    ) -> super::super::InputEvent {
        super::super::InputEvent {
            binding_id: "start_key:start".to_string(),
            hotkey_string: combo.to_string(),
            is_pressed,
            hold_threshold: Duration::from_millis(300),
            external: None,
            received_at: at,
            roles,
        }
    }

    /// One step of the coordinator as `handle_step` takes it: the run
    /// sees the effect, then is held against it.
    fn took(
        state: &mut super::super::CoordinatorState,
        effects: &mut Vec<Effect>,
        step: impl FnOnce(&mut super::super::CoordinatorState) -> Option<Effect>,
    ) {
        if let Some(effect) = step(state) {
            state.follow.saw(&effect);
            effects.push(effect);
        }
        state.settle_follow();
    }

    #[test]
    fn a_press_during_a_recording_ends_as_the_workflow_decided_not_as_its_roles_say() {
        // The coordinator carries out what the workflow's run decided for a
        // press during a recording: roles that name another end (a list
        // that says otherwise than the workflow) don't decide.
        let kept = factory();
        let values = ProfileValues::from_settings(&get_default_settings_for(&SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        }));
        let roles = crate::start_keys::roles_for(&values, "ctrl+space", true);
        let mut state = super::super::CoordinatorState::new();
        let t0 = Instant::now();
        let mut effects = Vec::new();
        state.follow.offer(Some(kept.clone()));
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", true, t0, roles.clone()), t0)
        });
        let up = t0 + Duration::from_millis(100);
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", false, up, Default::default()), up)
        });
        took(&mut state, &mut effects, |state| state.on_grace_expired());
        let mut other = roles.clone();
        other.end = Some("not_the_workflow_s".to_string());
        let again = t0 + Duration::from_millis(1000);
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", true, again, other), again)
        });
        let ends: Vec<_> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Stop { end, .. } => Some(end.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            ends,
            vec![EndChoice::Key("press".to_string())],
            "{effects:?}"
        );
        assert_eq!(
            state.follow.differed, 0,
            "{:?}",
            state.follow.last_difference
        );
    }

    #[test]
    fn a_hold_key_s_release_ends_as_the_workflow_decided_not_as_its_roles_say() {
        // Held past the hold time and let go: the end is the one the
        // workflow's exit for that release stands for, not the hold
        // shortcut the press's roles named.
        let values = ProfileValues::from_settings(&get_default_settings_for(&SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        }));
        let mut roles = crate::start_keys::roles_for(&values, "ctrl+space", true);
        assert!(roles.hold.is_some(), "{roles:?}");
        roles.hold = Some("not_the_workflow_s".to_string());
        let mut state = super::super::CoordinatorState::new();
        state.follow.offer(Some(factory()));
        let t0 = Instant::now();
        let mut effects = Vec::new();
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", true, t0, roles), t0)
        });
        let up = t0 + Duration::from_millis(900);
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", false, up, Default::default()), up)
        });
        took(&mut state, &mut effects, |state| state.on_grace_expired());
        let ends: Vec<_> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Stop { end, .. } => Some(end.clone()),
                _ => None,
            })
            .collect();
        let hold_id = crate::start_keys::roles_for(&values, "ctrl+space", true).hold;
        assert_eq!(
            ends,
            vec![EndChoice::Held(hold_id.unwrap_or_default())],
            "{effects:?}"
        );
        assert_eq!(
            state.follow.differed, 0,
            "{:?}",
            state.follow.last_difference
        );
    }

    #[test]
    fn a_press_at_rest_starts_only_where_the_workflow_starts() {
        // Roles that call a key a start shortcut (a list that says
        // otherwise than the workflow) start nothing where no exit of the
        // workflow starts on its press; a key the workflow starts on starts.
        let values = ProfileValues::from_settings(&get_default_settings_for(&SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        }));
        let roles = crate::start_keys::roles_for(&values, "ctrl+space", true);
        let mut state = super::super::CoordinatorState::new();
        state.follow.offer(Some(factory()));
        let t0 = Instant::now();
        let mut effects = Vec::new();
        took(&mut state, &mut effects, |state| {
            state.on_input(key("f20", true, t0, roles.clone()), t0)
        });
        assert!(effects.is_empty(), "{effects:?}");
        let up = t0 + Duration::from_millis(100);
        took(&mut state, &mut effects, |state| {
            state.on_input(key("f20", false, up, Default::default()), up)
        });
        took(&mut state, &mut effects, |state| state.on_grace_expired());
        assert!(effects.is_empty(), "{effects:?}");
        let again = t0 + Duration::from_millis(1000);
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", true, again, roles), again)
        });
        assert!(
            matches!(effects.as_slice(), [Effect::Start { binding_id, .. }] if binding_id == "start_key:start"),
            "{effects:?}"
        );
        assert_eq!(
            state.follow.differed, 0,
            "{:?}",
            state.follow.last_difference
        );
    }

    /// The factory's workflow in which the exit of an end shortcut's press
    /// from the circle a tapped recording is in stands for another end:
    /// the end shortcut's id, its combination and that workflow.
    fn with_end_standing_for_another() -> (String, Arc<Kept>) {
        let mut kept = Arc::try_unwrap(factory()).unwrap();
        let mut found = None;
        for exit in &kept.made.workflow.exits {
            let Some(Origin::Ends(EndChoice::Key(id))) = kept.made.origins.get(&exit.id) else {
                continue;
            };
            let elsewhere = kept.made.workflow.exits.iter().any(|other| {
                other.from != exit.from
                    && other.from != REST
                    && kept.made.origins.get(&other.id) == kept.made.origins.get(&exit.id)
            });
            if exit.from != REST && elsewhere {
                found = Some((
                    exit.id.clone(),
                    id.clone(),
                    exit.keys.clone().unwrap_or_default(),
                ));
                break;
            }
        }
        let (exit_id, end_id, keys) = found.expect("an end shortcut with exits from two circles");
        // Every exit on that key's press from the circle of `exit_id`.
        let from = kept
            .made
            .workflow
            .exits
            .iter()
            .find(|exit| exit.id == exit_id)
            .map(|exit| exit.from)
            .unwrap_or_default();
        let same: Vec<String> = kept
            .made
            .workflow
            .exits
            .iter()
            .filter(|exit| exit.from == from && exit.keys.as_deref() == Some(keys.as_str()))
            .map(|exit| exit.id.clone())
            .collect();
        for id in same {
            kept.made
                .origins
                .insert(id, Origin::Ends(EndChoice::Key("another_end".to_string())));
        }
        (end_id, Arc::new(kept))
    }

    #[test]
    fn an_end_shortcut_ends_as_the_workflow_s_exit_stands_for() {
        let (end_id, kept) = with_end_standing_for_another();
        let values = ProfileValues::from_settings(&get_default_settings_for(&SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        }));
        let roles = crate::start_keys::roles_for(&values, "ctrl+space", true);
        let mut state = super::super::CoordinatorState::new();
        state.follow.offer(Some(kept));
        let t0 = Instant::now();
        let mut effects = Vec::new();
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", true, t0, roles), t0)
        });
        let up = t0 + Duration::from_millis(100);
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", false, up, Default::default()), up)
        });
        took(&mut state, &mut effects, |state| state.on_grace_expired());
        took(&mut state, &mut effects, |state| state.on_end_key(&end_id));
        let ends: Vec<_> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Stop { end, .. } => Some(end.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            ends,
            vec![EndChoice::Key("another_end".to_string())],
            "{end_id}: {effects:?}"
        );
    }

    #[test]
    fn an_instruction_key_held_sends_as_the_workflow_s_exit_stands_for() {
        // The factory's workflow, in which the release of the instruction
        // key on Tab stands for another instruction's end.
        let mut kept = Arc::try_unwrap(factory()).unwrap();
        let cut = kept.made.workflow.exits.iter().find_map(|exit| {
            match kept.made.origins.get(&exit.id) {
                Some(Origin::Instructs { id }) if exit.keys.as_deref() == Some("tab") => {
                    Some(id.clone())
                }
                _ => None,
            }
        });
        let instruction_id = cut.expect("an instruction key on Tab");
        for origin in kept.made.origins.values_mut() {
            if *origin == Origin::Ends(EndChoice::Instruction(instruction_id.clone())) {
                *origin = Origin::Ends(EndChoice::Instruction("another".to_string()));
            }
        }
        let values = ProfileValues::from_settings(&get_default_settings_for(&SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        }));
        let roles = crate::start_keys::roles_for(&values, "ctrl+space", true);
        let mut state = super::super::CoordinatorState::new();
        state.follow.offer(Some(Arc::new(kept)));
        let t0 = Instant::now();
        let threshold = Duration::from_millis(300);
        let mut effects = Vec::new();
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", true, t0, roles), t0)
        });
        let up = t0 + Duration::from_millis(100);
        took(&mut state, &mut effects, |state| {
            state.on_input(key("ctrl+space", false, up, Default::default()), up)
        });
        took(&mut state, &mut effects, |state| state.on_grace_expired());
        let down = t0 + Duration::from_millis(1000);
        took(&mut state, &mut effects, |state| {
            state.on_instruction_key(&instruction_id, "tab", true, down, threshold)
        });
        let up = t0 + Duration::from_millis(1600);
        took(&mut state, &mut effects, |state| {
            state.on_instruction_key(&instruction_id, "tab", false, up, threshold)
        });
        let ends: Vec<_> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Stop { end, .. } => Some(end.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            ends,
            vec![EndChoice::Instruction("another".to_string())],
            "{effects:?}"
        );
    }

    #[test]
    fn without_a_workflow_that_runs_the_roles_decide() {
        let mut kept = Arc::try_unwrap(factory()).unwrap();
        kept.runs = false;
        let values = ProfileValues::from_settings(&get_default_settings_for(&SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        }));
        let roles = crate::start_keys::roles_for(&values, "ctrl+space", true);
        let mut state = super::super::CoordinatorState::new();
        state.follow.offer(Some(Arc::new(kept)));
        let t0 = Instant::now();
        let mut effects = Vec::new();
        effects.extend(state.on_input(key("ctrl+space", true, t0, roles.clone()), t0));
        let up = t0 + Duration::from_millis(100);
        effects.extend(state.on_input(key("ctrl+space", false, up, Default::default()), up));
        effects.extend(state.on_grace_expired());
        let mut other = roles;
        other.end = Some("from_the_lists".to_string());
        let again = t0 + Duration::from_millis(1000);
        effects.extend(state.on_input(key("ctrl+space", true, again, other), again));
        assert!(
            effects.iter().any(|effect| matches!(
                effect,
                Effect::Stop { end: EndChoice::Key(id), .. } if id == "from_the_lists"
            )),
            "{effects:?}"
        );
    }
}
