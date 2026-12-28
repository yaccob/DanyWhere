//! The sequences of [`super`] with what else takes a workflow's place: the
//! profile's own shortcuts and post-processing mode, set and given up, the
//! hold time and the keyboard library of the whole app, names, and a profile
//! deleted and brought back after other changes.

use super::*;
use crate::settings::{KeyboardImplementation, ProfileBack};

/// The model of [`super`], and what a deleted profile comes back with.
struct Wider {
    model: Model,
    /// The deleted profile, and whether it ran what was built last.
    gone: Option<(&'static str, ProfileBack, bool)>,
}

impl Wider {
    fn new() -> Self {
        Self {
            model: Model::new(),
            gone: None,
        }
    }

    fn there(&self, id: &str) -> bool {
        self.gone.as_ref().is_none_or(|(gone, ..)| *gone != id)
    }

    fn drawn(&self, id: &str) -> bool {
        let now = self.model.now(id);
        now["follows"] == json!(false) && !lossless(&now["workflow"])
    }

    /// `change`, in profile `own` or elsewhere. A workflow it only carries
    /// along stays the person's; where the lists take its place it is the one
    /// built last all the same.
    fn change(
        &mut self,
        own: Option<&'static str>,
        change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
    ) {
        let there: Vec<&'static str> = PROFILES.into_iter().filter(|id| self.there(id)).collect();
        let was: Vec<(&'static str, bool, bool, Value)> = there
            .into_iter()
            .map(|id| {
                (
                    id,
                    self.model.runs_built(id),
                    self.drawn(id),
                    self.model.now(id),
                )
            })
            .collect();
        match crate::settings::update(&self.model.memory, change) {
            // Not said in what the person drew, so nothing is changed.
            Err(code) if code.starts_with(crate::workflow::stored::STAYS) => return,
            made => drop(made.unwrap()),
        }
        for (id, ran, drawn, before) in was {
            let now = self.model.now(id);
            if alike(&before, &now) {
                continue;
            }
            self.model.changed(id);
            let instead = self.model.known[id].instead;
            if ran && drawn == self.drawn(id) && !instead {
                match own == Some(id) {
                    true => self.model.builds(id),
                    false => self.model.carries(id),
                }
            } else if ran && drawn {
                self.model.knows(id).instead = true;
                self.model.count("drawn ones the lists replaced");
            } else if own == Some(id) && !instead {
                // The person's own lists make it, in no drawn one's place.
                self.model.builds(id);
            }
        }
    }

    fn of_the_profile(&mut self, random: &mut Random, id: &'static str) -> String {
        let scope = scope_of(id);
        let settings = crate::settings::load(&self.model.memory);
        let ends = values_of(&settings, &scope).unwrap().end_keys;
        let own: Vec<_> = ends
            .iter()
            .filter(|e| e.id.starts_with("end_own"))
            .collect();
        self.model.count("changes of a profile's lists");
        match random.below(5) {
            0 | 1 if own.is_empty() => {
                let mut end = serde_json::to_value(&ends[0]).unwrap();
                let key = random.of(&["f5", "f7"]);
                end["id"] = json!("end_own");
                end["name"] = json!("");
                end["shortcut"] = json!(key);
                self.change(Some(id), |s| {
                    crate::profile_layers::set_entry(s, &scope, "end_keys", "end_own", end)
                });
                format!("an end of its own on {key} in {id}")
            }
            0..=2 => {
                let mode = serde_json::to_value(random.of(&MODES)).unwrap();
                let step = format!("the mode {mode} in {id}");
                self.change(Some(id), |s| {
                    crate::profile_layers::set_value(s, &scope, "post_process_mode", mode)
                });
                step
            }
            _ => {
                let fields = ["start_keys", "hold_keys", "end_keys", "post_process_mode"];
                let fields: Vec<String> = match random.below(2) {
                    0 => fields.map(String::from).to_vec(),
                    _ => vec![random.of(&fields).to_string()],
                };
                // What stays own of the lists in a drawn one's place is no
                // new one of the person's.
                let before = self.model.now(id);
                self.change(None, |s| {
                    crate::profile_layers::reset_values(s, id, &fields)
                });
                // Else it may count as one: they changed the lists.
                let now = self.model.now(id);
                let known = self.model.knows(id);
                let by_hand = !known.instead && now["follows"] == json!(false);
                if by_hand && !alike(&before, &now) {
                    if let Some(built) = &mut known.built {
                        built.now = now;
                    }
                }
                format!("{fields:?} reset in {id}")
            }
        }
    }

    fn of_the_app(&mut self, random: &mut Random) -> String {
        self.model.count("changes of the whole app");
        match random.below(3) {
            0 => {
                let ms = random.of(&[250, 300, 500]);
                self.change(None, |s| {
                    s.hold_threshold_ms = ms;
                    Ok(())
                });
                format!("the app's hold time {ms}")
            }
            1 => {
                let to = random.of(&[
                    KeyboardImplementation::Tauri,
                    KeyboardImplementation::HandyKeys,
                    KeyboardImplementation::None,
                ]);
                self.change(None, |s| {
                    s.keyboard_implementation = to;
                    Ok(())
                });
                format!("{to:?}")
            }
            _ => {
                let name = random.of(&["One", "Two", "Three"]);
                self.change(None, |s| {
                    let mut end = crate::profiles::default_values(s).end_keys[0].clone();
                    end.name = name.to_string();
                    let (id, end) = (end.id.clone(), serde_json::to_value(&end).unwrap());
                    crate::profile_layers::set_entry(s, &Scope::Defaults, "end_keys", &id, end)
                });
                format!("the defaults' end named {name}")
            }
        }
    }

    fn gone_or_back(&mut self, id: &'static str) -> String {
        let memory = &self.model.memory;
        if let Some((id, back, ran)) = self.gone.take() {
            let profile = back.profile.clone();
            crate::settings::update_with_back(memory, back, |settings| {
                let deleted = crate::profiles::deleted::DeletedProfile {
                    profile,
                    ..DELETED.with(|deleted| deleted.borrow_mut().take()).unwrap()
                };
                crate::profiles::deleted::restore(settings, &deleted, false);
                Ok(())
            })
            .unwrap();
            self.model.count("profiles back");
            if ran && !self.model.runs_built(id) {
                self.model.knows(id).instead = true;
            }
            let brought = self.model.known[id].pressed.as_ref().map(|p| &p.brought);
            if brought.is_some_and(|brought| !alike(brought, &self.model.now(id))) {
                self.model.changed(id);
            }
            return format!("{id} back");
        }
        let ran = self.model.runs_built(id);
        let kept = crate::settings::kept_workflows(memory);
        let kept = kept.and_then(|mut kept| kept.layers.remove(id));
        let mut profile = None;
        crate::settings::update(memory, |settings| {
            let deleted = crate::profiles::deleted::delete_to_undo(settings, id, false, &[])?;
            profile = Some(deleted.profile.clone());
            DELETED.with(|slot| *slot.borrow_mut() = Some(deleted));
            Ok(())
        })
        .unwrap();
        let profile = profile.unwrap();
        self.gone = Some((id, ProfileBack { profile, kept }, ran));
        self.model.undos.remove(id);
        format!("{id} deleted")
    }

    fn step(&mut self, random: &mut Random, id: &'static str) -> Result<String, String> {
        let what = random.below(16);
        if !self.there(id) && !matches!(what, 8..=10 | 13..) {
            return Ok(self.gone_or_back(id));
        }
        Ok(match what {
            0..=2 => self.model.build(random, id),
            3 | 4 => self.model.template(random, id),
            5 => self.model.undo(id)?,
            6 => self.model.previous(id)?,
            7 => self.model.start_over(id),
            8..=10 => self.of_the_app(random),
            11 | 12 => self.of_the_profile(random, id),
            13 => self.gone_or_back(id),
            14 => {
                self.model.memory = restarted(&self.model.memory);
                "a restart".to_string()
            }
            _ => {
                let key = random.of(&KEYS);
                let id = format!("end_17953080{}", &key[1..]);
                let ends =
                    crate::profiles::default_values(&crate::settings::load(&self.model.memory));
                let there = ends.end_keys.iter().any(|end| end.id == id);
                let mut end = serde_json::to_value(&ends.end_keys[0]).unwrap();
                end["id"] = json!(id);
                end["name"] = json!("");
                end["shortcut"] = json!(key);
                self.change(None, |s| match there {
                    true => {
                        crate::profile_layers::remove_entry(s, &Scope::Defaults, "end_keys", &id)
                    }
                    false => {
                        crate::profile_layers::set_entry(s, &Scope::Defaults, "end_keys", &id, end)
                    }
                });
                format!("the defaults' end on {key} there before: {there}")
            }
        })
    }

    /// As [`Model::check`] in each profile there; the codes a press was
    /// refused with.
    fn asks(&self) -> Result<Vec<String>, String> {
        let there = PROFILES.into_iter().filter(|id| self.there(id));
        let refused: Result<Vec<_>, _> = there
            .filter(|id| self.model.to_ask(id))
            .map(|id| self.model.check(id))
            .collect();
        Ok(refused?.into_iter().flatten().collect())
    }
}

thread_local! {
    static DELETED: std::cell::RefCell<Option<crate::profiles::deleted::DeletedProfile>> =
        const { std::cell::RefCell::new(None) };
}

fn look_wider(seeds: std::ops::RangeInclusive<u64>, at_least: usize) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let mut lost = Vec::new();
    for seed in seeds {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (mut wider, mut steps) = (Wider::new(), Vec::new());
        for _ in 0..24 {
            let id = random.of(&PROFILES);
            steps.push((id, random.0));
            match wider.step(&mut random, id).and_then(|_| wider.asks()) {
                Ok(codes) => {
                    for code in codes {
                        *refused.entry(code).or_default() += 1;
                    }
                }
                Err(_) => {
                    let shortest = shortest(steps, &|steps| {
                        let mut wider = Wider::new();
                        play(steps, &mut |random, id| {
                            let step = wider.step(random, id);
                            step.and_then(|step| match wider.asks() {
                                Ok(_) => Ok(step),
                                Err(why) => Err(format!("{why}, by {step}")),
                            })
                        })
                    });
                    lost.push(format!("seed {seed} {shortest}"));
                    break;
                }
            }
        }
        for (what, count) in wider.model.counts {
            *counts.entry(what).or_default() += count;
        }
    }
    println!("{counts:?}, refused {refused:?}");
    assert!(lost.is_empty(), "{} lost\n{}", lost.len(), lost.join("\n"));
    for (what, count) in counts {
        assert!(count >= at_least, "only {count} {what}");
    }
}

#[test]
fn what_was_built_last_stays_one_press_away_whatever_else_changes() {
    look_wider(1..=4, 1);
}

#[test]
#[ignore = "takes minutes"]
fn what_was_built_last_stays_one_press_away_whatever_else_changes_in_many_more() {
    look_wider(5..=120, 10);
}
