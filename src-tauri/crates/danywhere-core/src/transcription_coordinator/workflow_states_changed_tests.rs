//! The settings change under the keys: a workflow is made anew from a
//! template, loses boxes, gets states, starts over or comes back with "Undo"
//! and the profile changes, while a key is down, a recording runs or the
//! dictation before is at work, with commands from outside in between.
//! Whatever the order, a recording ends once and can be ended by a key or a
//! command, and nothing of it is left once all keys are up.

use super::*;
use crate::profile_layers::Scope;
use crate::profiles::Profile;
use crate::workflow::page;
use crate::workflow::templates::Template;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

/// What takes a change of the page back, as the page has it, with the layer
/// it was made in.
enum Undo {
    Edit(&'static str, serde_json::Value),
    Template(serde_json::Value),
}

fn scope_of(layer: &str) -> Scope {
    match layer {
        DEFAULT_PROFILE_ID => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

struct Played {
    desk: Desk,
    platform: KeyPlatform,
    settings: AppSettings,
    undos: Vec<Undo>,
    layer: Option<&'static str>,
    down: Vec<String>,
    steps: Vec<String>,
    all: Vec<String>,
    changed_while_recording: usize,
    undone: usize,
}

impl Played {
    fn new(settings: &AppSettings, platform: KeyPlatform) -> Self {
        let mut desk = Desk::new(settings, platform, settings.keyboard_implementation);
        desk.may_be_taken_off = true;
        Self {
            desk,
            platform,
            settings: settings.clone(),
            undos: Vec::new(),
            layer: None,
            down: Vec::new(),
            steps: Vec::new(),
            all: Vec::new(),
            changed_while_recording: 0,
            undone: 0,
        }
    }

    fn store(&mut self, mut settings: AppSettings, what: String) {
        stored::settle(&mut settings, self.platform, None);
        self.settings = settings.clone();
        self.changed_while_recording += usize::from(self.desk.records());
        self.desk.change(settings);
        self.steps.push(what);
    }

    fn edit(&mut self, layer: &'static str, edits: Vec<Edit>, what: &str) {
        let mut next = self.settings.clone();
        let edit = serde_json::to_value(Edit::Several { edits }).unwrap();
        if let Ok(done) = page::edit(&mut next, &scope_of(layer), &edit, self.platform) {
            self.undos
                .extend(done.undo.map(|undo| Undo::Edit(layer, undo)));
            self.store(next, format!("{what} in {layer}"));
        }
    }

    fn boxes(&self, layer: &str) -> Vec<Exit> {
        let of = |profile: &Profile| (profile.id == layer).then(|| profile.values.clone());
        let values = self.settings.profiles.iter().find_map(of);
        let mut settings = crate::app_profiles::with_values(&self.settings, values.as_ref());
        if values.is_none() {
            let defaults = settings.default_values.clone().unwrap();
            defaults.apply_to(&mut settings);
        }
        exits(&settings, self.platform)
    }

    fn change(&mut self, numbers: &mut Numbers) {
        let layer = [DEFAULT_PROFILE_ID, WORK][numbers.below(2)];
        match numbers.below(7) {
            0 => {
                let template = Template::ALL[numbers.below(3)];
                let mut next = self.settings.clone();
                let done =
                    page::apply_template(&mut next, &scope_of(layer), template, self.platform);
                if let Ok(undo) = done {
                    self.undos.push(Undo::Template(undo));
                    self.store(next, format!("{template:?} in {layer}"));
                }
            }
            of @ (1 | 2) => {
                // Never a press: each recording keeps an end key.
                let on = if of == 1 { On::Command } else { On::Release };
                let ends = |exit: &Exit| {
                    let stops = |step: &WorkflowStep| step.action == Action::StopRecording;
                    exit.on == on && exit.steps.iter().any(stops)
                };
                let boxes = self.boxes(layer).into_iter().filter(ends);
                let gone = boxes.map(|exit| Edit::RemoveExit { exit: exit.id });
                let gone: Vec<Edit> = gone.collect();
                if !gone.is_empty() {
                    self.edit(layer, gone, &format!("without {on:?}"));
                }
            }
            3 => {
                let key = exit(REST_, On::Press, SWITCH, TWO);
                let back = exit(TWO, On::Press, SWITCH, REST_);
                self.edit(layer, vec![key, back], "a state");
            }
            4 => {
                let mut next = self.settings.clone();
                if crate::profile_layers::reset_profile(&mut next, WORK).is_ok() {
                    self.store(next, "the profile follows".to_string());
                }
            }
            _ => {
                let mut next = self.settings.clone();
                let taken_back = match self.undos.pop() {
                    Some(Undo::Edit(layer, edit)) => {
                        page::edit(&mut next, &scope_of(layer), &edit, self.platform).is_ok()
                    }
                    Some(Undo::Template(undo)) => page::undo_template(&mut next, &undo).is_ok(),
                    None => false,
                };
                if taken_back {
                    self.undone += 1;
                    self.store(next, "UNDO".to_string());
                }
            }
        }
    }

    fn step(&mut self, numbers: &mut Numbers) {
        match numbers.below(12) {
            0..=2 if self.down.len() < 2 => {
                let keys = self.desk.keys();
                if keys.is_empty() {
                    return;
                }
                let key = keys[numbers.below(keys.len())].clone();
                if self.down.contains(&key) {
                    return;
                }
                self.desk.press(&key);
                self.steps.push(format!("press {key}"));
                self.down.push(key);
            }
            0..=4 if !self.down.is_empty() => {
                let key = self.down.remove(numbers.below(self.down.len()));
                self.steps.push(format!("release {key}"));
                self.desk.release(&key);
            }
            5 => {
                self.desk.until(self.desk.now + 2 * HOLD_MS);
                self.steps.push("long".to_string());
            }
            6 => {
                self.layer = self.layer.is_none().then_some(WORK);
                self.steps.push(format!("profile {:?}", self.layer));
                self.desk.profile(self.layer);
            }
            7 => {
                let name = [TOGGLE, TOGGLE_POST_PROCESS][numbers.below(2)];
                self.steps.push(format!("command {name}"));
                self.desk.commanded(name);
            }
            8 => {
                self.desk.busy = !self.desk.busy;
                self.steps.push(format!("busy {}", self.desk.busy));
                if !self.desk.busy && self.desk.is_at_work() {
                    self.desk.finish();
                }
            }
            9 | 10 => self.change(numbers),
            _ => {}
        }
        let did = self.desk.did();
        self.all.extend(did);
    }

    /// Whether a key let go of, pressed or a command ends what runs.
    fn can_end(&self) -> bool {
        let mut up = self.desk.clone();
        up.did();
        for key in &self.down {
            up.release(key);
        }
        if !up.records() {
            return true;
        }
        up.did();
        let by_a_key = |key: &String| {
            let mut desk = up.clone();
            desk.press(key);
            desk.release(key);
            let ends = |did: &String| did.starts_with("stop_recording");
            desk.did().iter().any(ends)
        };
        let by_a_command = |name: &&str| {
            let mut desk = up.clone();
            desk.commanded(name);
            !desk.records()
        };
        up.keys().iter().any(by_a_key) || [TOGGLE, TOGGLE_POST_PROCESS].iter().any(by_a_command)
    }

    /// What is wrong now.
    fn wrong(&self) -> Option<String> {
        let mut runs = false;
        for one in &self.all {
            let starts = one == STARTS || one == "start_secret" || one == "start_instruction";
            let begins = one == STARTS || one == "start_secret";
            let ends = one.starts_with("stop_recording")
                || one == "cancel the recording"
                || one == "discard_recording";
            if begins && runs || ends && !runs {
                return Some(format!("{one} in {:?}", self.all));
            }
            runs = (runs || starts) && !ends;
        }
        if runs != self.desk.records() {
            return Some(format!("records {}, {:?}", !runs, self.all));
        }
        (runs && !self.can_end()).then(|| "nothing ends it".to_string())
    }

    /// All keys up and what runs cancelled: at rest, and a key dictates.
    fn over(&mut self) -> Option<String> {
        for key in std::mem::take(&mut self.down) {
            self.desk.release(&key);
        }
        self.desk.until(self.desk.now + 2 * HOLD_MS);
        self.desk.busy = false;
        for _ in 0..2 {
            if self.desk.is_at_work() {
                self.desk.finish();
            }
            if self.desk.records() {
                self.desk.command(Command::Cancel);
            }
        }
        if self.desk.records() || self.desk.is_at_work() {
            return Some("still at it".to_string());
        }
        let held = self.desk.held();
        if !held.is_empty() {
            return Some(format!("still held: {held:?}"));
        }
        if self.desk.circle() != REST {
            self.desk.tap(SWITCH);
        }
        self.desk.did();
        let starts = |key: &String| {
            let mut desk = self.desk.clone();
            desk.tap(key);
            let did = desk.did();
            let ends = |did: &String| did.starts_with("stop_recording");
            did.iter().any(|did| did == STARTS) && (desk.records() || did.iter().any(ends))
        };
        let any = self.desk.keys().iter().any(starts);
        (!any).then(|| format!("no key dictates: {:?}", self.desk.keys()))
    }
}

fn play(seeds: std::ops::Range<u64>, steps: usize) {
    let wrong = std::cell::RefCell::new(Vec::new());
    let counts = std::cell::Cell::new((0, 0, 0));
    everywhere(|platform, library, name| {
        // "Undo" of a template is this system's.
        if library == KeyboardImplementation::None || platform != crate::settings::system_platform()
        {
            return;
        }
        let settings = factory(platform, library);
        for seed in seeds.clone() {
            let mut numbers = Numbers((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut played = Played::new(&settings, platform);
            let mut found = None;
            for _ in 0..steps {
                played.step(&mut numbers);
                found = played.wrong();
                if found.is_some() {
                    break;
                }
            }
            let found = found.or_else(|| played.over());
            if let Some(what) = found {
                let steps = played.steps.join("; ");
                let told = format!("{name}, seed {seed}: {what}\n  {steps}");
                wrong.borrow_mut().push((played.steps.len(), told));
            }
            let (sequences, changed, undone) = counts.get();
            counts.set((
                sequences + 1,
                changed + played.changed_while_recording,
                undone + played.undone,
            ));
        }
    });
    let mut wrong = wrong.into_inner();
    wrong.sort();
    let shown: Vec<&String> = wrong.iter().take(6).map(|(_, told)| told).collect();
    let (sequences, changed, undone) = counts.get();
    assert!(
        wrong.is_empty(),
        "{} of {sequences} wrong:\n{}",
        wrong.len(),
        shown
            .iter()
            .map(|told| told.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(changed > sequences / 4, "{changed} in {sequences}");
    assert!(undone > sequences / 4, "{undone} in {sequences}");
}

#[test]
fn a_recording_ends_whatever_changes_in_the_settings_meanwhile() {
    play(0..5, 24);
}

/// The same for longer, by hand: `cargo test … -- --ignored`.
#[test]
#[ignore = "takes minutes"]
fn a_recording_ends_whatever_changes_for_long() {
    play(1000..1400, 40);
}

/// The profile in front gets a workflow of its own: the one it shared until
/// then stays in its circle for whoever follows it still.
#[test]
#[ignore = "that one begins at rest as well"]
fn a_shared_workflow_keeps_its_circle_when_the_profile_in_front_gets_its_own() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.profile(Some(WORK));
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        desk.change(edited(&settings, WORK, own, platform));
        assert_eq!(desk.circle(), REST, "{name}: its own");
        desk.profile(None);
        assert_eq!(desk.circle(), two, "{name}: back");
    });
}
