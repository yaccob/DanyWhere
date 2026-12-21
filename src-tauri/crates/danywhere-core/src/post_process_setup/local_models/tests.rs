//! The local model's probe goes with the settings value it was handed to:
//! the readiness asks that value's probe, two values never answer for each
//! other, and every value `settings::load` reads carries the file's.

use std::sync::{Arc, Mutex};

use super::*;
use crate::post_process_setup::{post_process_ready, Readiness};
use crate::settings::{self, get_default_settings, AppSettings, SettingsFile};

/// A probe that says `on_disk` for every model and notes what it was asked.
struct Probe {
    on_disk: bool,
    asked: Mutex<Vec<String>>,
}

impl LocalModelProbe for Probe {
    fn model_on_disk(&self, model: &str) -> bool {
        self.asked.lock().unwrap().push(model.to_string());
        self.on_disk
    }
}

fn probe(on_disk: bool) -> Arc<Probe> {
    Arc::new(Probe {
        on_disk,
        asked: Mutex::new(Vec::new()),
    })
}

/// The default settings post-processing with DanyWhere's own `model`,
/// asking `probe` whether it is here.
fn with_local_model(model: &str, probe: &Arc<Probe>) -> AppSettings {
    let mut settings = get_default_settings();
    let local = settings::LOCAL_MODEL_PROVIDER_ID;
    settings.post_process_provider_id = local.to_string();
    if settings.active_post_process_provider().is_none() {
        let mut provider = settings.post_process_providers[0].clone();
        provider.id = local.to_string();
        settings.post_process_providers.push(provider);
    }
    settings
        .post_process_models
        .insert(local.to_string(), model.to_string());
    settings.local_models = LocalModels::asking(probe.clone());
    settings
}

#[test]
fn the_readiness_asks_the_probe_its_settings_carry_for_their_model() {
    let here = probe(true);
    let settings = with_local_model("gemma-4-12b", &here);
    assert_eq!(post_process_ready(&settings), Readiness::Ready);
    assert_eq!(*here.asked.lock().unwrap(), ["gemma-4-12b"]);
}

#[test]
fn two_settings_values_never_answer_for_each_other() {
    let (here, gone) = (probe(true), probe(false));
    let with_file = with_local_model("gemma-4-12b", &here);
    let without = with_local_model("gemma-4-12b", &gone);
    assert_eq!(post_process_ready(&with_file), Readiness::Ready);
    assert_eq!(post_process_ready(&without), Readiness::Model);
    // Asked again in the other order, each still answers for itself.
    assert_eq!(post_process_ready(&without), Readiness::Model);
    assert_eq!(post_process_ready(&with_file), Readiness::Ready);
    assert_eq!(here.asked.lock().unwrap().len(), 2);
    assert_eq!(gone.asked.lock().unwrap().len(), 2);
}

#[test]
fn a_value_without_a_probe_has_no_local_model() {
    let mut settings = with_local_model("gemma-4-12b", &probe(true));
    settings.local_models = LocalModels::default();
    assert_eq!(post_process_ready(&settings), Readiness::Model);
    let read: AppSettings =
        serde_json::from_value(serde_json::to_value(with_local_model("x", &probe(true))).unwrap())
            .unwrap();
    assert!(!read.local_models.on_disk("x"), "nothing of it is stored");
}

/// A settings file in memory that hands over `probe`.
struct File {
    stored: Mutex<Option<serde_json::Value>>,
    probe: Arc<Probe>,
}

impl SettingsFile for File {
    fn read(&self) -> Option<serde_json::Value> {
        self.stored.lock().unwrap().clone()
    }

    fn write(&self, value: serde_json::Value) {
        *self.stored.lock().unwrap() = Some(value);
    }

    fn local_models(&self) -> LocalModels {
        LocalModels::asking(self.probe.clone())
    }
}

#[test]
fn every_value_the_settings_file_gives_carries_its_probe() {
    let file = File {
        stored: Mutex::new(None),
        probe: probe(true),
    };
    let loaded = settings::load(&file);
    assert!(loaded.local_models.on_disk("gemma-4-12b"));
    // A layer of it, as the readiness of the defaults asks, keeps it.
    assert!(crate::post_process_setup::with_defaults(&loaded)
        .local_models
        .on_disk("gemma-4-12b"));
    let (before, after) = settings::update(&file, |settings| {
        settings.post_process_provider_id = settings::LOCAL_MODEL_PROVIDER_ID.to_string();
        Ok(())
    })
    .expect("the change is stored");
    assert!(before.local_models.on_disk("gemma-4-12b"));
    assert!(after.local_models.on_disk("gemma-4-12b"));
    let stored = file.read().expect("written");
    assert!(stored.get("local_models").is_none(), "{stored}");
}
