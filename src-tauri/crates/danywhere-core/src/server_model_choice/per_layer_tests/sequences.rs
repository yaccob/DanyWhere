//! Random sequences of what a person does around a sign-in, against a
//! description of the rule of its own ([`Rule`]) that knows nothing of how
//! the settings note it: a sign-in makes the switch due for every layer; a
//! choice ends it for the layer it is made in; the open link ends it for
//! each layer still due and gives it a server's model; and all of that goes
//! along with a copy, into the defaults, and back with "Undo".

use super::*;

const LAYER_MODELS: [&str; 4] = [HERE, ALSO_HERE, SERVER, ALSO_SERVER];

/// A model a layer holds itself, and whether the switch is due for it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    model: &'static str,
    due: bool,
}

const fn chosen(model: &'static str) -> Held {
    Held { model, due: false }
}

#[derive(Debug, Clone)]
struct Rule {
    /// The server signed in to last: another sign-in there does nothing.
    server: Option<usize>,
    defaults: Held,
    /// Each profile with the model it holds itself; none follows.
    profiles: Vec<(String, Option<Held>)>,
}

impl Rule {
    fn of(&mut self, id: &str) -> &mut Option<Held> {
        let found = self.profiles.iter_mut().find(|(known, _)| known == id);
        &mut found.expect("the profile").1
    }

    fn has(&self, id: &str) -> bool {
        self.profiles.iter().any(|(known, _)| known == id)
    }

    fn model(&self, id: &str) -> &'static str {
        let own = self.profiles.iter().find(|(known, _)| known == id);
        own.and_then(|(_, own)| *own).unwrap_or(self.defaults).model
    }

    fn all(&mut self) -> impl Iterator<Item = &mut Held> {
        let own = self.profiles.iter_mut().filter_map(|(_, own)| own.as_mut());
        std::iter::once(&mut self.defaults).chain(own)
    }

    fn link_opens(&mut self) {
        for held in self.all().filter(|held| held.due) {
            held.due = false;
            if ![SERVER, ALSO_SERVER].contains(&held.model) {
                held.model = SERVER;
            }
        }
    }
}

/// What "Undo" can still take back: as the app has it, and by the rule.
enum Offer {
    Values {
        taken: TakenValues,
        id: String,
        own: Option<Held>,
        /// The defaults' before and the model the change left them.
        defaults: Option<(Held, &'static str)>,
    },
    Profile {
        deleted: Box<DeletedProfile>,
        id: String,
        own: Option<Held>,
    },
}

fn take_back(app: &FakeApp, rule: &mut Rule, offer: Offer) {
    match offer {
        Offer::Values {
            taken,
            id,
            own,
            defaults,
        } => {
            // Of a profile that is gone the window offers nothing here.
            if !rule.has(&id) {
                return;
            }
            undo(app, &taken);
            // Each value that is as the change left it comes back, the
            // profile's unless the defaults' was set anew since.
            let free = rule.of(&id).is_none();
            let mut comes = free;
            if let Some((before, left)) = defaults {
                let as_left = rule.defaults.model == left;
                let replaced = before.model != left;
                comes &= as_left || !replaced;
                if as_left && (replaced || free) {
                    rule.defaults = before;
                }
            }
            if comes {
                *rule.of(&id) = own;
            }
        }
        Offer::Profile { deleted, id, own } => {
            profiles::restore_stored(app, &deleted).expect("back");
            rule.profiles.push((id, own));
        }
    }
}

/// xorshift64*: the same numbers on every system and every run.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

fn run(seed: u64) {
    let mut random = Random(0x9E37_79B9_7F4A_7C15 ^ (seed + 1).wrapping_mul(0x0123_4567_89AB));
    let mut app = on_this_computer();
    let mut rule = Rule {
        server: None,
        defaults: chosen(HERE),
        profiles: vec![(WORK.to_string(), None), (HOME.to_string(), None)],
    };
    let mut offers: Vec<Offer> = Vec::new();
    let mut steps: Vec<String> = Vec::new();
    for step in 0..30 {
        let layers: Vec<String> = std::iter::once(DEFAULTS.to_string())
            .chain(rule.profiles.iter().map(|(id, _)| id.clone()))
            .collect();
        let id = layers[random.below(layers.len())].clone();
        let is_profile = id != DEFAULTS;
        let what = random.below(12);
        steps.push(format!("{what} {id}"));
        match what {
            // Let in at once or later: the link opens in a step of its own.
            0 => {
                let server = random.below(SERVERS.len());
                sign_in_to(&app, SERVERS[server]);
                if rule.server.replace(server) != Some(server) {
                    rule.all().for_each(|held| held.due = true);
                }
                // The ten seconds of an "Undo" are over by then.
                offers.clear();
            }
            1 | 2 => {
                let model = LAYER_MODELS[random.below(LAYER_MODELS.len())];
                steps.push(format!("  chooses {model}"));
                choose(&app, &id, model);
                match is_profile {
                    true => *rule.of(&id) = Some(chosen(model)),
                    false => rule.defaults = chosen(model),
                }
            }
            3 => put_in_use(&app, &id),
            4 if rule.profiles.len() < 6 => {
                let copy = duplicate(&app, &id, step);
                let own = match is_profile {
                    true => *rule.of(&id),
                    false => None,
                };
                rule.profiles.push((copy, own));
            }
            5 if is_profile && rule.of(&id).is_some() => {
                let own = *rule.of(&id);
                let model = own.expect("its own").model;
                let taken = adopt(&app, &id);
                offers.push(Offer::Values {
                    taken,
                    id: id.clone(),
                    own,
                    defaults: Some((rule.defaults, model)),
                });
                rule.defaults = chosen(model);
                *rule.of(&id) = None;
            }
            6 if is_profile => {
                hold(&app, &id);
                *rule.of(&id) = Some(chosen(rule.model(&id)));
            }
            7 if is_profile && rule.of(&id).is_some() => {
                let own = *rule.of(&id);
                let taken = reset(&app, &id);
                offers.push(Offer::Values {
                    taken,
                    id: id.clone(),
                    own,
                    defaults: None,
                });
                *rule.of(&id) = None;
            }
            8 => {
                if let Some(offer) = offers.pop() {
                    take_back(&app, &mut rule, offer);
                }
            }
            9 if is_profile && rule.profiles.len() > 1 => {
                let deleted = Box::new(delete(&app, &id));
                let own = *rule.of(&id);
                rule.profiles.retain(|(known, _)| *known != id);
                offers.push(Offer::Profile { deleted, id, own });
            }
            10 => app = FakeApp::with(&app.settings()),
            11 => {
                link_opens(&app);
                rule.link_opens();
                assert!(!app.settings().server_model_switch_due, "{steps:#?}");
            }
            _ => continue,
        }
        let ids: Vec<String> = rule.profiles.iter().map(|(id, _)| id.clone()).collect();
        let settings = app.settings();
        for id in ids.iter().map(String::as_str).chain([DEFAULTS]) {
            let values = profiles::values_of(&settings, id).expect("the layer");
            assert_eq!(
                values.selected_model,
                app_id(rule.model(id)),
                "seed {seed}, layer {id}: {steps:#?}"
            );
        }
    }
}

#[test]
fn every_sequence_ends_as_the_rule_says() {
    for seed in 0..40 {
        run(seed);
    }
}
