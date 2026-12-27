//! Makes one old settings file with the settings code of the version it is
//! compiled with: `make.sh` copies it, with `model.rs`, as an example into
//! a checkout of that version's danywhere-core and runs it there.
//!
//! It asks that version for its factory settings, gives every value a
//! made-up one that differs from the default (by the model's types, see
//! `model.rs`, and by the rules in `special` for values with a meaning),
//! adds two profiles that differ from each other and from the defaults,
//! a word list and an application tied to each profile, and stores all of
//! that through the version's own `settings::update` and `settings::load`,
//! as the app does when the person changes a setting and starts again.
//!
//! Output, into the folder given as the only argument:
//! `settings_store.json` (the file, as the app keeps it), `defaults.json`
//! (that version's factory settings, for the test that no value is left
//! at its default) and `model.txt` (that version's settings model).

#[path = "model.rs"]
mod model;
#[path = "skipped.rs"]
mod skipped;

use std::sync::Mutex;

use danywhere_core::profiles::ProfileValues;
use danywhere_core::settings::{self, AppSettings, SettingsFile};
use model::{Model, Repr, Ty};
use serde_json::{json, Map, Value};

/// The ids of the two profiles and of the word lists.
const PROFILE_A: &str = "profile_1795300000001";
const PROFILE_B: &str = "profile_1795300000002";
const WORD_LIST_DEFAULTS: &str = "word_list_1795300000101";
const WORD_LIST_A: &str = "word_list_1795300000102";
const PROMPT_OWN: &str = "prompt_1795300000201";
/// Speech models of the catalog, one per layer (defaults, A, B).
const MODELS: [&str; 3] = [
    "whisper-large-v3-turbo",
    "parakeet-tdt-0.6b-v3",
    "whisper-small",
];
const LANGUAGES: [&str; 3] = ["de", "fr", "es"];

#[derive(Default)]
struct Mem(Mutex<Option<Value>>);

impl SettingsFile for Mem {
    fn read(&self) -> Option<Value> {
        self.0.lock().unwrap().clone()
    }
    fn write(&self, value: Value) {
        *self.0.lock().unwrap() = Some(value);
    }
}

/// Gives values; `k` tells the layers apart (1 the defaults and the
/// application's values, 2 profile A, 3 profile B).
struct Maker<'a> {
    model: &'a Model,
    /// Shortcuts handed out so far, so that no two are the same.
    shortcuts: usize,
    keys: usize,
}

impl Maker<'_> {
    fn shortcut(&mut self) -> Value {
        const KEYS: &str = "abdefghijkmnopqrtuwxyz";
        let i = self.shortcuts;
        self.shortcuts += 1;
        let key = KEYS.as_bytes()[i % KEYS.len()] as char;
        let mods = ["ctrl+alt+shift", "ctrl+shift", "ctrl+alt"][(i / KEYS.len()) % 3];
        json!(format!("{mods}+{key}"))
    }

    fn key(&mut self) -> Value {
        self.keys += 1;
        json!(format!("test-key-{}", self.keys))
    }

    /// A value for `path` (fields only, `*` for an entry) whose meaning the
    /// types don't tell; `None`: by its type.
    fn special(&mut self, path: &str, default: Option<&Value>, k: usize) -> Option<Value> {
        // The defaults' values have the names of the flat ones.
        let path = path.strip_prefix("/default_values").unwrap_or(path);
        let field = path.rsplit('/').next().unwrap_or("");
        let v = match path {
            // Values the app keeps, which the person can't change.
            "/settings_schema_version" => default?.clone(),
            p if p.starts_with("/bindings/*/") && field != "current_binding" => default?.clone(),
            // The factory providers (the custom one's address: below).
            p if p.starts_with("/post_process_providers/*/") => default?.clone(),
            "/active_profile_id" => json!(PROFILE_A),
            "/selected_model" => json!(MODELS[k - 1]),
            // Each layer's model as the person chose it: the defaults' and
            // the two profiles'.
            "/speech_models_chosen_by_person" => json!({
                "default": MODELS[0],
                PROFILE_A: MODELS[1],
                PROFILE_B: MODELS[2],
            }),
            // The host of `sharplight_address` below, where the switch to
            // the server's model is done.
            "/signed_in_server" => json!("sharplight.example.invalid"),
            "/selected_language" => json!(LANGUAGES[k - 1]),
            "/spoken_languages" => json!([LANGUAGES[k - 1], "en"]),
            "/app_language" => json!("de"),
            "/whats_new_last_seen_version" => json!("0.7.4"),
            "/update_notice/version" => json!("0.12.0"),
            // Sizes a window can have (`window_zoom::SIZES`).
            "/window_zoom/last" => json!(125),
            "/window_zoom/windows" => json!({ "main": 115, "settings": 150 }),
            // The switch the app writes beside it for an older version is
            // off only for `never` (`settings::stored_value`).
            "/update_checks" => json!("never"),
            "/post_process_provider_id" => json!(["anthropic", "openrouter", "groq"][k - 1]),
            p if p.starts_with("/post_process_api_keys/") => self.key(),
            "/server_access_key" | "/sharplight_access_key" => self.key(),
            "/chatgpt_host_id" => json!("example-host-1"),
            "/server_address" => json!("wss://speech.example.invalid"),
            "/sharplight_address" => json!("https://sharplight.example.invalid/v1"),
            "/external_script_path" => json!("/opt/example/insert-text.sh"),
            "/selected_microphone" | "/clamshell_microphone" => {
                json!(format!("Example Microphone {k}"))
            }
            "/selected_output_device" => json!(format!("Example Speakers {k}")),
            "/selected_channel" => json!(k),
            "/active_word_list_id" => json!(if k == 2 {
                WORD_LIST_A
            } else {
                WORD_LIST_DEFAULTS
            }),
            "/word_lists" => {
                let mut lists = vec![json!({
                    "id": WORD_LIST_DEFAULTS,
                    "name": "Example Names",
                    "words": ["Example Person", "Exampleton"],
                })];
                if k == 2 {
                    lists.push(json!({
                        "id": WORD_LIST_A,
                        "name": "Example Terms",
                        "words": ["Examplify", "Testoria"],
                    }));
                }
                json!(lists)
            }
            "/custom_words" | "/profile_words" => {
                json!([format!("Examplewort{k}"), "Example Person"])
            }
            "/custom_filler_words" => json!([format!("ähm{k}"), "hmm"]),
            "/dictation_context/excluded_apps" | "/context_excluded_apps" => {
                let mut apps = default
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                apps.pop();
                apps.push(json!(format!("com.example.vault{k}")));
                json!(apps)
            }
            "/post_process_models/*" => json!(format!("example-model-{k}")),
            "/post_process_efforts" => json!({ "anthropic": (["low", "high", "medium"][k - 1]) }),
            "/post_process_selected_prompt_id" => json!(PROMPT_OWN),
            "/post_process_prompts" => {
                let mut prompts = default
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for p in prompts.iter_mut() {
                    if let Some(text) = p.get("prompt").and_then(Value::as_str) {
                        let text = format!("{text}\nExample addition {k}.");
                        p["prompt"] = json!(text);
                    }
                    if let Some(name) = p.get("name").and_then(Value::as_str) {
                        let name = format!("{name} (Example)");
                        p["name"] = json!(name);
                    }
                }
                prompts.push(json!({
                    "id": PROMPT_OWN,
                    "name": "Example Prompt",
                    "prompt": "Turn this into an example: ${output}",
                }));
                json!(prompts)
            }
            "/post_process_prompt_order" => {
                let ids: Vec<String> = default
                    .and_then(Value::as_array)
                    .map(|entries| {
                        entries
                            .iter()
                            .filter_map(|e| e.get("id").and_then(Value::as_str))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                let mut order = vec![json!({"id": PROMPT_OWN, "active": true})];
                for id in ids {
                    order.push(json!({"id": id, "active": true}));
                }
                json!(order)
            }
            p if p.ends_with("/prompt_id") => json!(PROMPT_OWN),
            p if field == "shortcut" || p.ends_with("/current_binding") => self.shortcut(),
            p if p.ends_with("/append_text") => json!(format!(" example{k}")),
            p if p.ends_with("/name") && !p.starts_with("/bindings") => {
                json!(format!("Example {k}"))
            }
            "/history_limit" => json!(25 * k),
            "/hold_threshold_ms" => json!(450),
            "/language_detection_window_secs" | "/context_age_limit_minutes" => json!(7 + k),
            "/dictation_context/age_limit_minutes" => json!(7 + k),
            "/dictation_service_shortcuts_written_at" => json!(1_795_300_000u64),
            "/audio_feedback_volume" => json!([0.5, 0.25, 0.75][k - 1]),
            _ => return None,
        };
        Some(v)
    }

    /// A value of type `ty` at `path` that differs from `default`.
    fn value(&mut self, ty: &Ty, default: Option<&Value>, path: &str, k: usize) -> Value {
        if let Some(v) = self.special(path, default, k) {
            return v;
        }
        let ty = self.model.resolve(ty).clone();
        match (&ty, default) {
            (Ty::Bool, Some(Value::Bool(b))) => json!(!b),
            (Ty::Bool, _) => json!(true),
            (Ty::Int(_), Some(Value::Number(n))) => {
                let n = n.as_u64().unwrap_or(0);
                json!(if n >= 100 {
                    n + 10 * k as u64
                } else {
                    n + k as u64
                })
            }
            (Ty::Int(_), _) => json!(k + 2),
            (Ty::Float, Some(Value::Number(n))) => {
                let n = n.as_f64().unwrap_or(0.0);
                json!(if n == 0.0 { 0.5 } else { n / (k as f64 + 1.0) })
            }
            (Ty::Float, _) => json!(0.5),
            (Ty::Str, _) => json!(format!("Example {} {k}", path.replace('/', " ").trim())),
            (Ty::Literal(_), Some(v)) => v.clone(),
            (Ty::Option(inner), Some(Value::Null) | None) => self.value(inner, None, path, k),
            (Ty::Option(inner), Some(v)) => self.value(inner, Some(v), path, k),
            (Ty::List(inner), d) => {
                let mut out: Vec<Value> = Vec::new();
                if let Some(Value::Array(items)) = d {
                    for item in items {
                        out.push(self.entry(inner, item, &format!("{path}/*"), k));
                    }
                }
                if out.is_empty() {
                    out.push(self.value(inner, None, &format!("{path}/*"), k));
                }
                json!(out)
            }
            (Ty::Map(_, inner), Some(Value::Object(items))) => {
                let mut out = Map::new();
                for (key, item) in items {
                    out.insert(
                        key.clone(),
                        self.value(inner, Some(item), &format!("{path}/*"), k),
                    );
                }
                Value::Object(out)
            }
            (Ty::Map(..), _) => json!({}),
            (Ty::Struct(fields), d) => {
                let mut out = Map::new();
                for (name, field_ty) in fields {
                    let fd = d.and_then(|d| d.get(name));
                    let v = self.value(field_ty, fd, &format!("{path}/{name}"), k);
                    out.insert(name.clone(), v);
                }
                Value::Object(out)
            }
            (Ty::Enum(repr, variants), d) => self.variant(repr, variants, d, path, k),
            (_, Some(v)) => v.clone(),
            (_, None) => Value::Null,
        }
    }

    /// An entry of a list: one with an id keeps it.
    fn entry(&mut self, ty: &Ty, item: &Value, path: &str, k: usize) -> Value {
        let mut v = self.value(ty, Some(item), path, k);
        if let (Some(id), Some(obj)) = (item.get("id"), v.as_object_mut()) {
            obj.insert("id".into(), id.clone());
        }
        v
    }

    fn variant(
        &mut self,
        repr: &Repr,
        variants: &[(String, Option<Box<Ty>>)],
        default: Option<&Value>,
        path: &str,
        k: usize,
    ) -> Value {
        let current = match (repr, default) {
            (_, Some(Value::String(s))) => Some(s.clone()),
            (Repr::Internal(tag) | Repr::Adjacent(tag, _), Some(Value::Object(o))) => {
                o.get(tag).and_then(Value::as_str).map(str::to_string)
            }
            (Repr::External, Some(Value::Object(o))) => o.keys().next().cloned(),
            _ => None,
        };
        let n = variants.len();
        let at = current
            .as_ref()
            .and_then(|c| variants.iter().position(|(name, _)| name == c));
        let mut i = at.map_or(k % n, |at| (at + k) % n);
        if Some(i) == at {
            i = (i + 1) % n;
        }
        let (name, inner) = &variants[i];
        let inner_value = inner
            .as_ref()
            .map(|ty| self.value(ty, None, &format!("{path}/{name}"), k));
        match (repr, inner_value) {
            (_, None) => match repr {
                Repr::Internal(tag) | Repr::Adjacent(tag, _) => json!({ tag.as_str(): name }),
                _ => json!(name),
            },
            (Repr::External, Some(v)) => json!({ name.as_str(): v }),
            (Repr::Internal(tag), Some(Value::Object(mut o))) => {
                o.insert(tag.clone(), json!(name));
                Value::Object(o)
            }
            (Repr::Adjacent(tag, content), Some(v)) => {
                json!({ tag.as_str(): name, content.as_str(): v })
            }
            (_, Some(v)) => v,
        }
    }
}

/// The fields of a struct type.
fn fields_of<'a>(model: &'a Model, name: &str) -> &'a [(String, Ty)] {
    match model.types.get(name).map(|t| model.resolve(t)) {
        Some(Ty::Struct(fields)) => fields,
        _ => &[],
    }
}

/// The fields of `ProfileValues` whose value is a list, which a profile
/// holds entry by entry rather than as its own.
fn is_list_field(model: &Model, ty: &Ty) -> bool {
    matches!(model.resolve(ty), Ty::List(_) | Ty::Map(..))
}

/// `made` as this version's settings. specta and serde spell a few
/// variants differently (`days_3`, `days3`): such a variant is replaced by
/// the one serde names in its error.
fn read_as_settings(mut made: Value) -> AppSettings {
    for _ in 0..100 {
        let error = match serde_json::from_value::<AppSettings>(made.clone()) {
            Ok(settings) => return settings,
            Err(error) => error.to_string(),
        };
        let quoted: Vec<&str> = error.split('`').skip(1).step_by(2).collect();
        let (Some(wrong), true) = (quoted.first(), error.starts_with("unknown variant")) else {
            panic!("the made settings don't read as this version's: {error}");
        };
        let plain = |s: &str| s.replace('_', "");
        let right = quoted[1..]
            .iter()
            .find(|c| plain(c) == plain(wrong))
            .unwrap_or_else(|| panic!("no variant for `{wrong}`: {error}"));
        replace_text(&mut made, wrong, right);
    }
    panic!("the made settings don't read as this version's");
}

fn replace_text(value: &mut Value, from: &str, to: &str) {
    match value {
        Value::String(s) if s == from => *s = to.to_string(),
        Value::Array(items) => items.iter_mut().for_each(|v| replace_text(v, from, to)),
        Value::Object(map) => map.values_mut().for_each(|v| replace_text(v, from, to)),
        _ => {}
    }
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("an output folder"));
    std::fs::create_dir_all(&out).unwrap();
    let model = Model::of_app_settings();

    // The factory settings, as a new installation stores them.
    let file = Mem::default();
    let _ = settings::load(&file);
    let defaults = file.read().expect("the factory settings");

    let mut maker = Maker {
        model: &model,
        shortcuts: 0,
        keys: 0,
    };
    let mut made = maker.value(&model.root, Some(&defaults), "", 1);
    if let Some(providers) = made["post_process_providers"].as_array_mut() {
        for provider in providers {
            if provider["id"] == "custom" {
                provider["base_url"] = json!("http://llm.example.invalid:11434/v1");
            }
        }
    }

    // The layers: the defaults' values (k = 1), profile A with every value
    // its own (k = 2), profile B with every second value its own (k = 3).
    let pv_fields = fields_of(&model, "ProfileValues").to_vec();
    if let Some(factory_values) = defaults.get("default_values").filter(|v| !v.is_null()) {
        let pv_ty = Ty::Named("ProfileValues".into());
        let layer_a = maker.value(&pv_ty, Some(factory_values), "", 2);
        let layer_b_full = maker.value(&pv_ty, Some(factory_values), "", 3);
        let layer_defaults = made["default_values"].clone();
        let mut layer_b = layer_defaults.clone();
        let mut own_b = Vec::new();
        let mut own_a = Vec::new();
        for (i, (name, ty)) in pv_fields.iter().enumerate() {
            if is_list_field(&model, ty) {
                continue;
            }
            own_a.push(name.clone());
            if i % 2 == 0 {
                layer_b[name] = layer_b_full[name].clone();
                own_b.push(name.clone());
            }
        }
        let profile_ty = Ty::Named("Profile".into());
        let mut a = maker.value(&profile_ty, None, "/profiles/*", 2);
        a["id"] = json!(PROFILE_A);
        a["name"] = json!("Example Writing");
        a["values"] = layer_a;
        a["apps"] = json!(["com.example.writer", "Example Writer"]);
        a["own"] = json!(own_a);
        a["own_entries"] = json!({"word_lists": {"own": [WORD_LIST_A], "off": []}});
        let mut b = maker.value(&profile_ty, None, "/profiles/*", 3);
        b["id"] = json!(PROFILE_B);
        b["name"] = json!("Example Mail");
        b["values"] = layer_b;
        b["apps"] = json!(["org.example.mail"]);
        b["own"] = json!(own_b);
        b["own_entries"] = json!({});
        made["profiles"] = json!([a, b]);
    }

    let mut built = read_as_settings(made);
    // What is in use reads as profile A's values, as after a switch to it.
    if let Some(a) = built.profiles.iter().find(|p| p.id == PROFILE_A) {
        let values: ProfileValues = a.values.clone();
        values.apply_to(&mut built);
    }
    settings::update(&file, move |s| {
        *s = built;
        Ok(())
    })
    .expect("the change is stored");
    // The next starts of that version, until it changes nothing more.
    for _ in 0..5 {
        let before = file.read();
        let _ = settings::load(&file);
        if file.read() == before {
            break;
        }
    }
    let stored = file.read().unwrap();

    let write = |name: &str, value: &Value| {
        let text = serde_json::to_string_pretty(&json!({ "settings": value })).unwrap();
        std::fs::write(out.join(name), text + "\n").unwrap();
    };
    write("settings_store.json", &stored);
    write("defaults.json", &defaults);
    std::fs::write(out.join("model.txt"), model.text()).unwrap();
    eprintln!("written to {}", out.display());
}
