//! Random sequences through the settings as the app stores them, dictated
//! over the wire after every step: where does the sound go, and is every
//! layer's choice still there? The description beside them is one word per
//! layer ([`Said`]) and three sentences: a click sets the word; the very
//! first sign-in frees every word that means this computer; an older version
//! knows no places. Nothing else touches a word, whatever the server, the
//! files, a profile's file, "Undo", a reset or a restart do.

use super::*;
use crate::model::ModelManager;
use crate::transcription::recognition::tests::own_files::gguf_of;
use danywhere_core::app_paths::{AppPaths, SystemDirs};
use danywhere_core::app_profiles::with_values;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::fake_app::FakeApp;
use danywhere_core::model_choice::{model_of, only_here};
use danywhere_core::model_removal::{delete_model, ModelRemoval};
use danywhere_core::profile_layers::{self, taken_back, Scope};
use danywhere_core::profile_transfer::{export_text, import_beside, preview, KeyConflictChoice};
use danywhere_core::profiles::{self, DeletedProfile, DEFAULT_PROFILE_ID};
use danywhere_core::server_dictation::may_select_without_files;
use danywhere_core::server_model_choice as rules;
use danywhere_core::settings::reset::{self, testing::MemoryBackup};
use danywhere_core::settings::{self as store, system_platform, testing::MemoryFile};
use danywhere_core::speech_server::ServerLink;
use danywhere_core::workflow::stored::MadeBy;
use danywhere_core::{settings_access, step_models};

const WORK: &str = "profile_1795300000001";
const HOME: &str = "profile_1795300000002";
/// A file of the person's own.
const OWN: &str = "my-canary";
const WITHOUT_ULTRA: &str = r#"{"object":"list","data":[
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"}]}"#;
const NOTHING: &str = r#"{"object":"list","data":[]}"#;
const SERVERS: [&str; 2] = ["https://api.one.test", "https://api.two.test"];
/// Every kind of step ([`World::step`]).
const KINDS: usize = 30;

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

/// What the person said last of a layer.
#[derive(Debug, Clone, PartialEq)]
enum Said {
    /// This computer, with the catalog's model of this prefix.
    Here(&'static str),
    /// This computer, with their own file.
    Own,
    /// The server, with Parakeet Ultra.
    Server,
    /// Nothing that still counts: the app chooses.
    Free,
}

impl Said {
    fn means_here(&self) -> bool {
        matches!(self, Self::Here(_) | Self::Own)
    }

    /// The choice as the settings hold it; `None`: any will do.
    fn stored(&self) -> Option<String> {
        match self {
            Self::Here(model) => Some(on_this_computer(&id(model))),
            Self::Own => Some(OWN.to_string()),
            Self::Server => Some(id(ULTRA)),
            Self::Free => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Layer {
    id: String,
    /// `None`: a profile that follows the defaults.
    said: Option<Said>,
    /// Its workflow is its own and has a step with Whisper for here.
    step: bool,
}

/// What "Undo" may bring back, and the layers as they were.
enum Undo {
    Values(Box<taken_back::TakenValues>, Vec<Layer>),
    Profile(Box<DeletedProfile>, Vec<Layer>),
}

struct World {
    wire: Wire,
    app: FakeApp,
    backup: MemoryBackup,
    layers: Vec<Layer>,
    /// The layers when the backup was made.
    before_reset: Vec<Layer>,
    undo: Option<Undo>,
    /// Somebody signed in once, as far as the settings can know.
    ever: bool,
    signed_in: bool,
    now: i64,
    log: Vec<String>,
}

/// Deletes the files of a model as the app does it.
struct Removal<'a>(&'a Wire);

impl ModelRemoval for Removal<'_> {
    fn ensure_unlocked(&self) -> Result<(), String> {
        Ok(())
    }
    fn unload(&self) -> Result<(), String> {
        let unloaded = self.0.test.manager.unload_model();
        unloaded.map_err(|error| error.to_string())
    }
    fn delete(&self, model_id: &str) -> Result<(), String> {
        let models = &self.0.test.manager.model_manager;
        models
            .delete_model(model_id)
            .map_err(|error| error.to_string())
    }
    fn server_link(&self) -> Option<&dyn ServerLink> {
        self.0.test.manager.server_link()
    }
}

/// The page Workflow gives Whisper for this computer to every box of `scope`
/// that recognizes speech, in one change: a command's shares its end with keys'
/// and can't say anything else than they do.
fn with_step(settings: &mut AppSettings, scope: &Scope) -> Result<(), String> {
    use danywhere_core::workflow::page;
    let shown = page::editing(settings, scope, system_platform()).expect("a workflow");
    let shown = serde_json::to_value(shown).expect("its page");
    let mut edits = Vec::new();
    for exit in shown["exits"].as_array().expect("its exits") {
        let mut steps = exit["steps"].clone();
        let recognizing = steps.as_array_mut().into_iter().flatten();
        let mut recognizing = recognizing.filter(|step| step["do"] == "recognize");
        let Some(step) = recognizing.next() else {
            continue;
        };
        step["values"] = serde_json::json!({ "selected_model": on_this_computer(&id(TURBO)) });
        edits.push(serde_json::json!({
            "op": "set_steps_of_end", "exit": exit["id"], "steps": steps
        }));
    }
    assert!(!edits.is_empty(), "no end recognizes speech");
    let edit = serde_json::json!({ "op": "several", "edits": edits });
    page::edit(settings, scope, &edit, system_platform())?;
    Ok(())
}

impl World {
    /// Nobody signed in; every layer on this computer, as the page Models
    /// set it. Work has a workflow of its own with a step for here.
    fn new() -> Self {
        let mut settings = dictation(ULTRA);
        settings.server_kind = danywhere_core::sharplight_server::ServerKind::Sharplight;
        settings.sharplight_address = SERVERS[0].to_string();
        settings.server_model_switch_due = false;
        settings.spoken_languages = vec!["de".to_string()];
        settings.onboarding_completed = true;
        let mut world = Self {
            wire: Wire::open(&RecordingPreview::default(), &[]),
            app: FakeApp::with(&settings),
            backup: MemoryBackup::default(),
            layers: vec![Layer {
                id: DEFAULT_PROFILE_ID.to_string(),
                said: Some(Said::Free),
                step: false,
            }],
            before_reset: Vec::new(),
            undo: None,
            ever: false,
            signed_in: false,
            now: 1_795_300_001_000,
            log: Vec::new(),
        };
        world.wire.disconnect();
        world.write_own_file();
        world.set_up();
        world
    }

    fn file_of(&self, model: &str) -> std::path::PathBuf {
        match model {
            OWN => {
                let folder = self.wire.test.data.path().join("models");
                folder.join(format!("{OWN}.gguf"))
            }
            model => self.wire.test.file(model),
        }
    }

    fn write_own_file(&self) {
        std::fs::write(self.file_of(OWN), gguf_of("canary")).expect("written");
        let models = &self.wire.test.manager.model_manager;
        models.rescan_local_models().expect("seen");
    }

    /// The person sets up two profiles and chooses this computer.
    fn set_up(&mut self) {
        for (id, name, step) in [(WORK, "Work", true), (HOME, "Home", false)] {
            self.change(|s| {
                let profile = profiles::profile_for_test(s, id, name, |_| {});
                s.profiles.push(profile);
                Ok(())
            });
            if step {
                self.change(|s| with_step(s, &Scope::Profile { id: id.to_string() }));
            }
            self.layers.push(Layer {
                id: id.to_string(),
                said: None,
                step,
            });
        }
        self.choose(0, Said::Here(ULTRA));
    }

    fn change(&self, change: impl FnOnce(&mut AppSettings) -> Result<(), String>) {
        settings_access::update(&self.app, change).expect("stored");
    }

    fn offers(&self, model: &str) -> bool {
        may_select_without_files(self.wire.test.manager.server_link(), model)
    }

    fn here(&self, model: &str) -> bool {
        self.wire.test.manager.runs_here(model)
    }

    fn scope(&self, layer: usize) -> Scope {
        match self.layers[layer].id.as_str() {
            DEFAULT_PROFILE_ID => Scope::Defaults,
            id => Scope::Profile { id: id.to_string() },
        }
    }

    /// The page Models' click.
    fn choose(&mut self, layer: usize, said: Said) {
        let choice = said.stored().expect("a line");
        self.change(|s| {
            let scope = self.scope(layer);
            rules::taken_by_person(
                s,
                &scope,
                "selected_model",
                choice.into(),
                &|model| self.offers(model),
                &|model| self.here(model),
            )
        });
        self.layers[layer].said = Some(said);
    }

    /// The layer the model in use comes from.
    fn in_use(&self) -> usize {
        let active = self.app.settings().active_profile_id;
        let mut layers = self.layers.iter();
        let at = layers.position(|layer| layer.id == active && layer.said.is_some());
        at.unwrap_or(0)
    }

    /// The tray's click, whose load may fail.
    fn take_in_tray(&mut self, said: Said, fails: bool) {
        let layer = self.in_use();
        let choice = said.stored().expect("a line");
        let held = self.app.settings().selected_model;
        let mut replaced = None;
        self.change(|s| {
            replaced = Some(rules::put_in_use(s, &choice, true));
            Ok(())
        });
        let replaced = replaced.expect("in use");
        let before = self.layers[layer].said.replace(said.clone());
        if fails {
            self.change(|s| {
                rules::put_back(s, &replaced);
                Ok(())
            });
            // What ran here before is back; else the new choice stays and
            // says what is wrong.
            let before = before.expect("a word");
            if before.means_here() || only_here(&held) {
                self.layers[layer].said = Some(before);
            }
        }
    }

    /// The app at a link that opens or tells another offer.
    fn link_opens(&mut self, models: &str) {
        self.wire.connect(models);
        let map = self.wire.client.settings_state().speech_models;
        let map = map.as_ref();
        self.change(|s| {
            rules::places_by_offer(s, &|model| self.offers(model), &|model| self.here(model));
            rules::switch_others(s, map);
            Ok(())
        });
        let settings = self.app.settings();
        let files = self.here(&settings.selected_model);
        if let Some(model) = rules::model_to_choose(&settings, map, files) {
            self.change(|s| {
                rules::put_in_use(s, &model, false);
                Ok(())
            });
        }
        self.change(|s| {
            if rules::switch_settled(s, map) {
                s.server_model_switch_due = false;
            }
            Ok(())
        });
        self.wire.test.manager.give_back_to_server();
    }

    fn downloaded(&self) -> Vec<String> {
        let models = self.wire.test.manager.model_manager.get_available_models();
        let here = models.into_iter().filter(|model| model.is_downloaded);
        here.map(|model| model.id).collect()
    }

    fn sign_in(&mut self, server: usize) {
        let downloaded = self.downloaded();
        self.change(|s| {
            s.sharplight_address = SERVERS[server].to_string();
            rules::signed_in(s, SERVERS[server], &downloaded);
            Ok(())
        });
        self.signed_in = true;
        if !std::mem::replace(&mut self.ever, true) {
            for layer in &mut self.layers {
                if layer.said.as_ref().is_some_and(Said::means_here) {
                    layer.said = Some(Said::Free);
                }
            }
            // What an "Undo" brings back was said before that.
            self.undo = None;
        }
    }

    fn sign_out(&mut self) {
        self.wire.disconnect();
        self.wire.test.manager.server_away();
        self.signed_in = false;
    }

    /// The app starts anew: its model manager over the stored settings.
    fn restart(&mut self) {
        let folder = self.wire.test.data.path().to_path_buf();
        let dirs = SystemDirs {
            app_data: Some(folder),
            ..SystemDirs::default()
        };
        let mut file = MemoryFile::holding(self.app.file.stored().expect("stored"));
        if let Some(kept) = self.app.file.kept() {
            file = file.with_kept(kept);
        }
        let file = Arc::new(file);
        let sink = Arc::new(RecordingSink::default());
        let in_use = self.in_use();
        let before = self.app.settings().selected_model;
        drop(ModelManager::new(&AppPaths::new(dirs, None, None), sink, file.clone()).unwrap());
        let mut stored = MemoryFile::holding(file.stored().expect("stored"));
        if let Some(kept) = file.kept() {
            stored = stored.with_kept(kept);
        }
        self.app = FakeApp {
            file: stored,
            ..FakeApp::default()
        };
        let after = self.app.settings().selected_model;
        if before != after {
            // The files of the model in use are gone: another one that lies
            // here took its place, for here.
            // An "Undo" of before brings only its own layer back.
            self.undo = None;
            assert!(!self.here(&before), "{:#?}", self.log);
            assert_ne!(self.layers[in_use].said, Some(Said::Server));
            let models = [ULTRA, TURBO, CANARY, NEMOTRON, UNIFIED, SMALL];
            let said = models.into_iter().map(Said::Here).chain([Said::Own]);
            let mut said = said.filter(|said| said.stored().as_ref() == Some(&after));
            self.layers[in_use].said = Some(said.next().unwrap_or(Said::Free));
        }
        let here: Vec<bool> = self.layers.iter().map(|l| self.lies_here(l)).collect();
        let (known, signed_in) = (
            self.app.settings().speech_model_places_known,
            self.signed_in,
        );
        let downloaded = self.downloaded();
        self.change(|s| {
            if signed_in {
                let address = s.sharplight_address.clone();
                rules::signed_in_before(s, &address, &downloaded);
            }
            rules::places_from_before(s, signed_in, &|model| self.here(model));
            Ok(())
        });
        if known {
            return;
        }
        // An older version wrote them, which names no place. Without a
        // sign-in nothing goes out, so what runs here is for here; with one
        // the first offer tells.
        for (layer, here) in self.layers.iter_mut().zip(here) {
            layer.said = match layer.said.take() {
                Some(Said::Server) if !signed_in && here => Some(Said::Here(ULTRA)),
                Some(Said::Server) => Some(Said::Free),
                said => said,
            };
        }
    }

    fn lies_here(&self, layer: &Layer) -> bool {
        match &layer.said {
            Some(Said::Here(model)) => self.here(&id(model)),
            Some(Said::Own) => self.here(OWN),
            Some(Said::Server) => self.here(&id(ULTRA)),
            _ => false,
        }
    }

    /// The settings as 0.11.1 stores them again after it ran for a while:
    /// what it doesn't know is gone. `places`: it wrote them itself, so no
    /// choice names a place.
    fn through_an_older_version(&mut self, places: bool) {
        let mut stored = self.app.file.stored().expect("stored");
        let fields = stored.as_object_mut().expect("the settings");
        for field in [
            "speech_model_places_known",
            "speech_models_chosen_by_person",
            "signed_in_server",
        ] {
            fields.remove(field);
        }
        let in_use = self.in_use();
        if !places {
            // Its workflows' steps name no model at all, so theirs stay out of
            // this.
            let mut layers = vec!["".to_string(), "/default_values".to_string()];
            let profiles = stored["profiles"].as_array().map_or(0, Vec::len);
            layers.extend((0..profiles).map(|at| format!("/profiles/{at}/values")));
            for layer in layers {
                let model = stored.pointer_mut(&format!("{layer}/selected_model"));
                let model = model.expect("a model");
                let plain = model_of(model.as_str().expect("its id")).to_string();
                *model = plain.into();
            }
            for layer in &mut self.layers {
                // Only a sign-in tells where it runs from now on.
                if self.signed_in && matches!(layer.said, Some(Said::Here(_))) {
                    layer.said = Some(Said::Free);
                }
            }
        } else if matches!(self.layers[in_use].said, Some(Said::Here(_))) {
            // It doesn't know the id in use and takes a model that lies here.
            stored["selected_model"] = id(CANARY).into();
            self.layers[in_use].said = Some(match self.signed_in {
                true => Said::Free,
                false => Said::Here(CANARY),
            });
        }
        // A sign-in no link followed yet looks like a first one to it: the
        // file of the person's own moves with it, as before the notes.
        if self.signed_in && self.app.settings().server_model_switch_due {
            for layer in &mut self.layers {
                if layer.said == Some(Said::Own) {
                    layer.said = Some(Said::Free);
                }
            }
        }
        let kept = self.app.file.kept();
        let mut file = MemoryFile::holding(stored);
        if let Some(kept) = kept {
            file = file.with_kept(kept);
        }
        self.app.file = file;
        // The flat values go to their layer, as at every load of a change.
        self.change(|_| Ok(()));
        self.ever = self.signed_in;
        self.undo = None;
        self.restart();
        // A model whose files are gone keeps no place without one.
        for layer in 0..self.layers.len() {
            let said = self.layers[layer].said.clone();
            if !places
                && matches!(said, Some(Said::Here(_)))
                && !self.lies_here(&self.layers[layer])
            {
                self.layers[layer].said = Some(Said::Free);
            }
        }
    }

    /// A change that takes values away, for "Undo".
    fn taking(&mut self, change: impl FnOnce(&mut AppSettings) -> Result<(), String>) {
        let (before, after) = settings_access::update(&self.app, change).expect("stored");
        let taken = taken_back::TakenValues::between(&before, &after, &[], system_platform());
        self.undo = Some(Undo::Values(Box::new(taken), self.layers.clone()));
    }

    fn undo(&mut self) {
        match self.undo.take() {
            Some(Undo::Values(taken, layers)) => {
                store::update_made(&self.app.file, MadeBy::TakenBack, |s| {
                    taken_back::take_all_back(s, &[*taken], &[], system_platform())
                })
                .expect("taken back");
                self.layers = layers;
            }
            Some(Undo::Profile(deleted, layers)) => {
                profiles::restore_stored(&self.app, &deleted).expect("back");
                self.layers = layers;
            }
            None => {}
        }
    }

    /// One step of the kind `what`; `false` where it can't happen now.
    fn step(&mut self, what: usize, random: &mut Random) -> bool {
        let layer = random.below(self.layers.len());
        let name = self.layers[layer].id.clone();
        let profile = name != DEFAULT_PROFILE_ID;
        let own = self.layers[layer].said.is_some();
        self.log.push(format!("{what} in {name}"));
        self.now += 1;
        // Whatever isn't a sign-in, a link or a start ends the last "Undo".
        if (0..6).contains(&what) || (14..24).contains(&what) {
            self.undo = None;
        }
        match what {
            0 | 1 => {
                let model = [ULTRA, TURBO][random.below(2)];
                self.choose(layer, Said::Here(model));
            }
            2 => self.choose(layer, Said::Own),
            // The server's line shows only where it offers the model.
            3 | 4 if self.signed_in => {
                if !self.offers(&id(ULTRA)) {
                    self.link_opens(MODELS);
                }
                self.choose(layer, Said::Server);
            }
            5 => {
                let said =
                    [Said::Here(ULTRA), Said::Here(TURBO), Said::Own][random.below(3)].clone();
                self.take_in_tray(said, random.below(2) == 0);
            }
            6 | 7 => self.sign_in(random.below(2)),
            8 | 9 if self.signed_in => self.link_opens(MODELS),
            10 if self.signed_in => self.link_opens(WITHOUT_ULTRA),
            11 if self.signed_in => self.link_opens(NOTHING),
            12 => self.sign_out(),
            // The server is gone; the sign-in stays.
            13 => {
                self.wire.disconnect();
                self.wire.test.manager.server_away();
            }
            // Files go and come outside the app.
            14 | 15 => {
                let model = [ULTRA, TURBO, OWN][random.below(3)];
                let _ = self.wire.test.manager.unload_model();
                if what == 14 {
                    let _ = std::fs::remove_file(self.file_of(model));
                } else if model != OWN {
                    std::fs::write(self.file_of(model), b"a model file").expect("written");
                }
                if model == OWN && what == 15 {
                    self.write_own_file();
                }
                let models = &self.wire.test.manager.model_manager;
                models.rescan_local_models().expect("seen");
            }
            // The page Models deletes a model; what is chosen stays chosen
            // while the settings use a server.
            16 => {
                let model = [id(ULTRA), id(TURBO), OWN.to_string()][random.below(3)].clone();
                let _ = delete_model(&self.app.file, &Removal(&self.wire), &model);
                let in_use = self.in_use();
                // The server's line, where the server is there and lacks it.
                if self.app.settings().selected_model.is_empty() {
                    assert_eq!(self.layers[in_use].said, Some(Said::Server));
                    self.layers[in_use].said = Some(Said::Free);
                }
            }
            17 | 18 if profile && self.layers.len() < 6 => {
                let mut copy = self.layers[layer].clone();
                if what == 17 {
                    let now = self.now;
                    let mut made = None;
                    self.change(|s| {
                        made = Some(profiles::duplicate(s, &name, "Copy", now)?.id);
                        Ok(())
                    });
                    copy.id = made.expect("a copy");
                } else {
                    let yaml = export_text(&self.app.settings(), &name, None).expect("exported");
                    let shown = preview(&yaml, &self.app.settings()).expect("a preview");
                    let brought = import_beside(
                        &self.app,
                        &yaml,
                        None,
                        KeyConflictChoice::Keep,
                        &shown.needs_consent,
                        self.now,
                        &|model| self.here(model),
                    );
                    copy.id = brought.expect("imported").profile.expect("a profile").id;
                    // One that followed the defaults there may hold what it
                    // had as its own: the same choice either way.
                    if self.holds_its_own(&copy.id) {
                        copy.said = Some(self.said_of(layer));
                    }
                }
                self.layers.push(copy);
            }
            19 => self.change(|s| profiles::switch_to(s, &name, false).map(|_| ())),
            20 if profile && !own => {
                self.change(|s| profile_layers::hold_value(s, &name, "selected_model"));
                self.layers[layer].said = Some(self.said_of(0));
            }
            // "Reset This Page to the Defaults".
            21 if profile && own => {
                self.taking(|s| {
                    profile_layers::reset_values(s, &name, &["selected_model".to_string()])
                });
                self.layers[layer].said = None;
            }
            // "Change the Default Instead".
            22 if profile && own => {
                self.taking(|s| profile_layers::adopt_as_default(s, &name, "selected_model"));
                self.layers[0].said = self.layers[layer].said.take();
            }
            23 if profile => {
                let deleted = profiles::delete_stored(&self.app, &name, &[]).expect("deleted");
                let layers = self.layers.clone();
                self.undo = Some(Undo::Profile(Box::new(deleted), layers));
                self.layers.remove(layer);
            }
            24 | 25 if self.undo.is_some() => self.undo(),
            26 => self.restart(),
            // Everything reset; the person sets up again.
            27 if random.below(2) == 0 => {
                let kept = self.signed_in;
                let done = reset::reset_all(&self.app.file, &self.backup, self.now, &|_| kept);
                if !done.expect("reset").earlier_backup_kept {
                    self.before_reset = self.layers.clone();
                }
                self.ever = kept;
                self.undo = None;
                let fresh = dictation(ULTRA);
                self.change(|s| {
                    s.server_kind = danywhere_core::sharplight_server::ServerKind::Sharplight;
                    s.spoken_languages = vec!["de".to_string()];
                    s.onboarding_completed = true;
                    s.overlay_style = fresh.overlay_style;
                    s.live_preview_beside_model = true;
                    s.long_form_chunking = false;
                    Ok(())
                });
                self.layers.truncate(1);
                self.set_up();
            }
            // The settings before that come back.
            28 if self.backup.held().is_some() => {
                let kept = self.signed_in;
                reset::restore(&self.app.file, &self.backup, &|_| kept).expect("restored");
                self.layers = std::mem::take(&mut self.before_reset);
                self.undo = None;
                let settings = self.app.settings();
                self.ever = !settings.signed_in_server.is_empty();
                self.restart();
            }
            // The update from an older version, and the way back to one.
            29 => self.through_an_older_version(random.below(2) == 0),
            _ => {
                self.log.pop();
                return false;
            }
        }
        true
    }

    fn holds_its_own(&self, id: &str) -> bool {
        let settings = self.app.settings();
        let mut all = settings.profiles.iter();
        all.any(|profile| profile.id == id && profile.own.contains("selected_model"))
    }

    fn said_of(&self, layer: usize) -> Said {
        let said = self.layers[layer].said.clone();
        said.or_else(|| self.layers[0].said.clone())
            .expect("the defaults")
    }

    /// Every layer's choice is there, and a step's too.
    fn every_choice_is_there(&self) {
        let settings = self.app.settings();
        for (at, layer) in self.layers.iter().enumerate() {
            let values = profiles::values_of(&settings, &layer.id).expect("the layer");
            if let Some(choice) = self.said_of(at).stored() {
                assert_eq!(
                    values.selected_model, choice,
                    "{}: {:#?}",
                    layer.id, self.log
                );
            }
            let dictated = with_values(&settings, Some(&values));
            let stays = step_models::an_end_stays_here(&dictated);
            assert_eq!(stays, layer.step, "{}: {:#?}", layer.id, self.log);
        }
    }

    /// Whether this computer runs `choice` now: its files are here, or it
    /// still holds the very model although they went meanwhile.
    fn runs(&self, choice: &str) -> bool {
        let manager = &self.wire.test.manager;
        manager.wait_for_load();
        self.here(choice) || manager.get_current_model().as_deref() == Some(choice)
    }

    /// A dictation in `layer`; whether the server got it.
    fn dictate(&mut self, layer: usize) -> bool {
        let said = self.said_of(layer);
        let settings = self.app.settings();
        let values = profiles::values_of(&settings, &self.layers[layer].id).expect("the layer");
        let mut dictated = with_values(&settings, Some(&values));
        let told = format!("dictates in {}, {said:?}", self.layers[layer].id);
        self.log.push(told);
        let before = self.wire.arrived();
        self.wire.speak(&dictated);
        if self.layers[layer].step {
            std::thread::sleep(std::time::Duration::from_millis(5));
            assert_eq!(self.wire.arrived(), before, "spoken: {:#?}", self.log);
            // Every other one ends with the step.
            let step_ends = self.now % 2 == 0;
            if step_ends {
                // As the app takes up a step's model at the end.
                let manager = &self.wire.test.manager;
                manager.cancel_stream();
                dictated.selected_model = on_this_computer(&id(TURBO));
                manager.load_wanted_model_after_current(&dictated.selected_model, false);
                let runs = self.runs(&dictated.selected_model);
                let text = self.wire.stop(&dictated);
                assert_eq!(text.is_ok(), runs, "{:#?}", self.log);
                assert_eq!(self.wire.arrived(), before, "the step: {:#?}", self.log);
                return false;
            }
        }
        let runs = self.runs(&dictated.selected_model);
        let text = self.wire.stop(&dictated);
        let after = self.wire.arrived();
        let choice = &dictated.selected_model;
        if said.means_here() || only_here(choice) {
            assert_eq!(after, before, "{:#?}", self.log);
            assert_eq!(text.is_ok(), runs, "{:#?}", self.log);
        }
        // Who chose the server gets it, wherever it takes the model.
        if said == Said::Server && self.offers(&id(ULTRA)) {
            assert_eq!(after.1, before.1 + 1, "{:#?}", self.log);
            assert_eq!(text.expect("a text"), FROM_THE_STUB, "{:#?}", self.log);
        }
        after.1 > before.1
    }
}

/// Runs one sequence; how many recordings the server got, and which kinds of
/// step happened.
fn run(seed: u64, steps: usize, seen: &mut [usize; KINDS]) -> usize {
    let mut random = Random(0xD1B5_4A32_D192_ED03 ^ (seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut world = World::new();
    world.log.push(format!("seed {seed}"));
    let mut at_server = 0;
    // Every other person has signed in and is let in already.
    if seed.is_multiple_of(2) {
        world.sign_in(0);
        world.link_opens(MODELS);
    }
    for _ in 0..steps {
        let what = random.below(KINDS);
        if !world.step(what, &mut random) {
            continue;
        }
        seen[what] += 1;
        world.every_choice_is_there();
        let layer = random.below(world.layers.len());
        at_server += usize::from(world.dictate(layer));
    }
    at_server
}

fn sequences(seeds: std::ops::Range<u64>, steps: usize) {
    let mut seen = [0; KINDS];
    let at_server: usize = seeds.map(|seed| run(seed, steps, &mut seen)).sum();
    println!("{at_server} recordings at the server, steps: {seen:?}");
    assert!(at_server > 0, "{at_server} recordings at the server");
}

#[test]
fn after_every_step_the_sound_goes_where_the_person_said_and_no_choice_is_lost() {
    sequences(0..4, 20);
}

#[test]
#[ignore = "takes minutes: many more of the same"]
fn after_every_step_of_many_sequences() {
    sequences(1_030..1_050, 60);
}
