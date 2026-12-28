//! Random sequences of what happens around a dictation, against the one
//! sentence of the user's 680 a: is "this computer" chosen, no byte of audio
//! arrives at the server. What is chosen is kept beside the settings, in the
//! test's own words: a place per layer, which a click sets and the very
//! first sign-in alone takes.

use super::*;
use danywhere_core::app_profiles::with_values;
use danywhere_core::profile_layers::Scope;
use danywhere_core::profiles::{self, DEFAULT_PROFILE_ID};
use danywhere_core::server_model_choice as rules;

const WORK: &str = "profile_1795300000001";
const LAYERS: [&str; 2] = [DEFAULT_PROFILE_ID, WORK];
const WITHOUT_ULTRA: &str = r#"{"object":"list","data":[
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"}]}"#;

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

struct World {
    wire: Wire,
    settings: AppSettings,
    /// Each layer: is this computer chosen?
    here: [bool; 2],
    /// Parakeet Ultra's file is on this computer.
    file: bool,
    signed_in: bool,
}

impl World {
    fn new() -> Self {
        let mut settings = dictation(ULTRA);
        settings.server_kind = danywhere_core::sharplight_server::ServerKind::Sharplight;
        settings.sharplight_address = "https://api.one.test".to_string();
        settings.server_model_switch_due = false;
        settings.spoken_languages = vec!["de".to_string()];
        profiles::ensure_profiles(&mut settings);
        settings
            .profiles
            .push(profiles::profile_for_test(&settings, WORK, "Work", |_| {}));
        let mut world = Self {
            wire: Wire::open(&RecordingPreview::default(), &[]),
            settings,
            here: [false; 2],
            file: true,
            signed_in: false,
        };
        world.wire.disconnect();
        for layer in 0..2 {
            world.choose(layer, ULTRA, true);
        }
        world
    }

    fn choose(&mut self, layer: usize, model: &str, here: bool) {
        let choice = match here {
            true => on_this_computer(&id(model)),
            false => id(model),
        };
        let scope = match layer {
            0 => Scope::Defaults,
            _ => Scope::Profile { id: WORK.into() },
        };
        rules::set_by_person(&mut self.settings, &scope, "selected_model", choice.into())
            .expect("chosen");
        self.here[layer] = here;
    }

    /// The layer in use takes `model` for this computer, whose load fails.
    fn fails_to_load(&mut self, model: &str) {
        let runs = &self.wire.test.runs;
        for _ in 0..8 {
            runs.answer_load(Err(LoadError::new(Failure::Refused, "broken")));
        }
        let choice = on_this_computer(&id(model));
        let replaced = rules::put_in_use(&mut self.settings, &choice, true);
        let _ = self.wire.test.manager.load_model(&choice);
        rules::put_back(&mut self.settings, &replaced);
        danywhere_core::profile_layers::route_flat(&mut self.settings);
        // Either way nothing of the server's is chosen now: what ran here
        // before is back, or the new choice stays.
        let own = self.settings.profiles.iter().any(|profile| {
            profile.id == self.settings.active_profile_id && profile.own.contains("selected_model")
        });
        self.here[usize::from(own && self.settings.active_profile_id == WORK)] = true;
        // The next loads work again.
        self.restart();
    }

    /// Every setting reset while the sign-in stays: the person chooses for
    /// this computer again in both layers.
    fn reset(&mut self) {
        use danywhere_core::settings::{self, reset, testing::MemoryFile};
        let file = MemoryFile::holding(serde_json::to_value(&self.settings).expect("stored"));
        let kept = self.signed_in;
        let backup = reset::testing::MemoryBackup::default();
        reset::reset_all(&file, &backup, 1, &|_| kept).expect("reset");
        let fresh = settings::load(&file);
        let mut settings = dictation(ULTRA);
        settings.server_kind = fresh.server_kind;
        settings.sharplight_address = fresh.sharplight_address;
        settings.signed_in_server = fresh.signed_in_server;
        settings.server_model_switch_due = fresh.server_model_switch_due;
        settings.spoken_languages = vec!["de".to_string()];
        profiles::ensure_profiles(&mut settings);
        settings
            .profiles
            .push(profiles::profile_for_test(&settings, WORK, "Work", |_| {}));
        self.settings = settings;
        for layer in 0..2 {
            self.choose(layer, ULTRA, true);
        }
    }

    /// What the app does whenever the link opens.
    fn link_opens(&mut self) {
        let map = self.wire.client.settings_state().speech_models;
        let map = map.as_ref();
        rules::switch_others(&mut self.settings, map);
        if let Some(model) = rules::model_to_choose(&self.settings, map, self.file) {
            rules::put_in_use(&mut self.settings, &model, false);
            danywhere_core::profile_layers::route_flat(&mut self.settings);
        }
        if rules::switch_settled(&self.settings, map) {
            self.settings.server_model_switch_due = false;
        }
        self.wire.test.manager.give_back_to_server();
    }

    fn move_file(&mut self, there: bool) {
        let path = self.wire.test.file(ULTRA);
        match there {
            true => std::fs::write(&path, b"a model file").expect("downloaded"),
            false => {
                let _ = std::fs::remove_file(&path);
            }
        }
        let manager = &self.wire.test.manager;
        manager.unload_model().expect("unloaded");
        manager.model_manager.rescan_local_models().expect("seen");
        self.file = there;
    }

    fn restart(&mut self) {
        let stored = serde_json::to_value(&self.settings).expect("stored");
        self.settings = serde_json::from_value(stored).expect("read");
        self.wire.test = manager_of(
            &self.wire.client,
            &self.wire.own,
            if self.file { &[] } else { &[ULTRA] },
        );
    }

    /// A dictation in `layer`, as its settings are; `Some`: how it ended.
    fn dictate(&self, layer: usize) -> (bool, usize, usize) {
        let values = profiles::values_of(&self.settings, LAYERS[layer]).expect("the layer");
        let settings = with_values(&self.settings, Some(&values));
        assert_eq!(stays_here(&settings.selected_model), self.here[layer]);
        let before = self.wire.arrived();
        self.wire.speak(&settings);
        let text = self.wire.stop(&settings);
        let after = self.wire.arrived();
        (text.is_ok(), after.0 - before.0, after.1 - before.1)
    }
}

/// Runs one sequence; how many recordings the server got, all with its own
/// line chosen.
fn run(seed: u64) -> usize {
    let mut random = Random(0x9E37_79B9_7F4A_7C15 ^ (seed + 1).wrapping_mul(0x0123_4567_89AB));
    let mut world = World::new();
    let mut steps: Vec<String> = Vec::new();
    let mut at_server = 0;
    for _ in 0..14 {
        let layer = random.below(2);
        let what = random.below(14);
        steps.push(format!("{what} in {layer}"));
        match what {
            0 | 1 => world.choose(layer, [ULTRA, TURBO][random.below(2)], true),
            2 if world.wire.connected() => world.choose(layer, ULTRA, false),
            // Signs in; let in at once or in a step of its own.
            3 => {
                // To the server the settings name, or to another one.
                let address = ["https://api.one.test", "https://api.two.test"][random.below(2)];
                world.settings.sharplight_address = address.to_string();
                rules::signed_in(&mut world.settings, address, &[id(ULTRA), id(TURBO)]);
                if !std::mem::replace(&mut world.signed_in, true) {
                    world.here = [false; 2];
                }
            }
            4 if world.signed_in => {
                world.wire.connect(MODELS);
                world.link_opens();
            }
            // Signed out, or the server is gone.
            5 => {
                world.wire.disconnect();
                world.wire.test.manager.server_away();
            }
            // It no longer offers the model.
            6 if world.signed_in => {
                world.wire.connect(WITHOUT_ULTRA);
                world.link_opens();
            }
            7 => world.move_file(false),
            8 => world.move_file(true),
            9 => world.restart(),
            10 => {
                profiles::switch_to(&mut world.settings, LAYERS[layer], false).expect("in use");
            }
            11 => world.fails_to_load([ULTRA, TURBO][random.below(2)]),
            12 => world.reset(),
            _ => {}
        }
        let layer = random.below(2);
        let here = world.here[layer];
        steps.push(format!("  dictates in {layer}, here: {here}"));
        let (text, streamed, posted) = world.dictate(layer);
        if here {
            assert_eq!((streamed, posted), (0, 0), "seed {seed}: {steps:#?}");
            let ultra = profiles::values_of(&world.settings, LAYERS[layer])
                .is_some_and(|values| values.selected_model.contains(ULTRA));
            assert_eq!(text, world.file || !ultra, "seed {seed}: {steps:#?}");
        } else {
            at_server += posted;
        }
    }
    at_server
}

#[test]
fn whatever_happens_no_byte_goes_out_while_this_computer_is_chosen() {
    let at_server: usize = (0..24).map(run).sum();
    // The sequences do reach the server, wherever its line is chosen.
    assert!(at_server > 10, "{at_server} recordings at the server");
}
