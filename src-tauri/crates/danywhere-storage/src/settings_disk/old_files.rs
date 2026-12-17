//! The settings files older versions wrote (`settings-files/`, one per
//! settings model since 0.8.0, each made by its version's own code; its
//! README says how), opened as the app opens its file at the start: the
//! file through [`SettingsDisk`], the settings through the core's
//! `settings::load`, on Linux, as they were made.
//!
//! Every value of an old file must be where it was, with the value it had,
//! unless the file's `today.json` says otherwise: `moved` (old path → the
//! path it has today), `changed` (the value it has today, and why) or
//! `gone` (why it has no place any more). A path names an entry of a list
//! by its id (`/profiles/[profile_1795300000001]/name`) and the order of
//! such a list as `#order`; `*` stands for any one step.
//!
//! Beside that: no value of a file is its version's default, except those
//! `kept-defaults.json` names with the reason; no file holds a real key,
//! address or home folder; what the app writes after opening a file reads
//! the same again, and nothing is set aside or salvaged; and the settings
//! model is the newest file's (`model.txt`, see `model.rs`).

mod model;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Once;

use danywhere_core::append_text::KeyPlatform;
use danywhere_core::settings::testing::MemoryFile;
use danywhere_core::settings::{self, AppSettings, SettingsFile, SystemFacts};
use serde_json::Value;
use tempfile::TempDir;

use super::{Opened, SettingsDisk};

const FILE_NAME: &str = "settings_store.json";

/// The folder of the old files.
fn files_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("settings-files")
}

/// The settings as the files were made: on Linux, without a locale.
fn on_linux() {
    static FACTS: Once = Once::new();
    FACTS.call_once(|| {
        settings::set_system_facts(SystemFacts {
            platform: Some(KeyPlatform::Linux),
            ..SystemFacts::default()
        })
    });
    assert_eq!(
        settings::system_platform(),
        KeyPlatform::Linux,
        "another test handed the settings other facts first"
    );
}

/// One old file: the version that made it and its folder.
struct OldFile {
    version: String,
    dir: PathBuf,
}

impl OldFile {
    fn json(&self, name: &str) -> Value {
        read_json(&self.dir.join(name))
    }

    /// The stored settings, without the file's key around them.
    fn settings(&self) -> Value {
        self.json(FILE_NAME)["settings"].clone()
    }

    fn today(&self) -> Expected {
        Expected::read(&self.dir.join("today.json"))
    }

    /// The file in a folder of its own, as the app finds it.
    fn copied(&self) -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::copy(self.dir.join(FILE_NAME), &path).unwrap();
        (dir, path)
    }
}

fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{} can't be read: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{} isn't JSON: {e}", path.display()))
}

fn version_key(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Every old file, the oldest first.
fn old_files() -> Vec<OldFile> {
    let mut files: Vec<OldFile> = std::fs::read_dir(files_dir())
        .unwrap()
        .filter_map(|entry| {
            let dir = entry.ok()?.path();
            let version = dir.file_name()?.to_str()?.to_string();
            dir.join(FILE_NAME)
                .is_file()
                .then_some(OldFile { version, dir })
        })
        .collect();
    files.sort_by_key(|file| version_key(&file.version));
    assert!(
        files.first().is_some_and(|f| f.version == "0.8.0"),
        "the files start with 0.8.0"
    );
    files
}

/// Every value of `value` by its path. A list of entries with ids is
/// named by the ids, plus its order; any other list of objects by index;
/// a list of plain values is one value.
fn leaves(value: &Value) -> BTreeMap<String, Value> {
    fn walk(value: &Value, path: String, out: &mut BTreeMap<String, Value>) {
        match value {
            Value::Object(map) if !map.is_empty() => {
                for (key, v) in map {
                    walk(v, format!("{path}/{key}"), out);
                }
            }
            Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => {
                let ids: Option<Vec<&str>> = items
                    .iter()
                    .map(|item| item.get("id").and_then(Value::as_str))
                    .collect();
                match ids {
                    Some(ids) => {
                        out.insert(format!("{path}/#order"), Value::from(ids.clone()));
                        for (id, item) in ids.iter().zip(items) {
                            let mut item = item.clone();
                            item.as_object_mut().unwrap().remove("id");
                            walk(&item, format!("{path}/[{id}]"), out);
                        }
                    }
                    None => {
                        for (i, item) in items.iter().enumerate() {
                            walk(item, format!("{path}/{i}"), out);
                        }
                    }
                }
            }
            other => {
                out.insert(path, other.clone());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(value, String::new(), &mut out);
    out
}

/// Where a profile's value has its default: the defaults' value.
fn default_path(path: &str) -> String {
    match path.strip_prefix("/profiles/[") {
        Some(rest) => match rest.split_once("]/values/") {
            Some((_, field)) => format!("/default_values/{field}"),
            None => path.to_string(),
        },
        None => path.to_string(),
    }
}

/// Whether `pattern` names `path` or a path above it (`*`: any one step);
/// the rest of `path` below it.
fn below<'a>(pattern: &str, path: &'a str) -> Option<&'a str> {
    let mut rest = path;
    for step in pattern.split('/').skip(1) {
        let after = rest.strip_prefix('/')?;
        let (head, tail) = after.split_at(after.find('/').unwrap_or(after.len()));
        if step != "*" && step != head {
            return None;
        }
        rest = tail;
    }
    Some(rest)
}

/// A file's `today.json`.
#[derive(Default)]
struct Expected {
    moved: BTreeMap<String, String>,
    changed: BTreeMap<String, (Value, String)>,
    gone: BTreeMap<String, String>,
    salvaged: Option<String>,
}

impl Expected {
    fn read(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        let json = read_json(path);
        let texts = |key: &str| -> BTreeMap<String, String> {
            json.get(key)
                .and_then(Value::as_object)
                .map(|map| {
                    map.iter()
                        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
                        .collect()
                })
                .unwrap_or_default()
        };
        let changed = json
            .get("changed")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(k, v)| {
                        let why = v["why"].as_str().unwrap_or_default().to_string();
                        assert!(!why.is_empty(), "{}: {k} says no why", path.display());
                        (k.clone(), (v["now"].clone(), why))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected = Self {
            moved: texts("moved"),
            changed,
            gone: texts("gone"),
            salvaged: json["salvaged"].as_str().map(str::to_string),
        };
        for (p, why) in &expected.gone {
            assert!(!why.is_empty(), "{}: {p} says no why", path.display());
        }
        expected
    }
}

/// The settings a new installation stores today.
fn todays_defaults() -> BTreeMap<String, Value> {
    let file = MemoryFile::default();
    let _ = settings::load(&file);
    leaves(&file.stored().unwrap())
}

/// Opens `path` as the app does at its start: the settings it reads, and
/// what is stored afterwards.
fn open(path: &Path) -> (SettingsDisk, AppSettings) {
    let disk = SettingsDisk::open(path);
    let settings = settings::load(&disk);
    (disk, settings)
}

/// What differs between what `file` held and what is stored after the
/// app opened it, against its `today.json`.
fn differences(file: &OldFile, defaults: &BTreeMap<String, Value>) -> Vec<String> {
    let version = &file.version;
    let expected = file.today();
    let old = file.settings();
    let mut found = Vec::new();

    if let Err(error) = serde_json::from_value::<AppSettings>(old.clone()) {
        if expected.salvaged.is_none() {
            found.push(format!(
                "{version}: the file doesn't read as today's settings, so the salvage takes it apart: {error}"
            ));
        }
    }

    let (_dir, path) = file.copied();
    let (disk, _) = open(&path);
    assert_eq!(disk.opened(), &Opened::Read, "{version}: the file was read");
    let now = leaves(&disk.read().unwrap());

    let mut used = BTreeSet::new();
    let show = |v: Option<&Value>| v.map_or("nothing".to_string(), |v| v.to_string());
    for (path, was) in leaves(&old) {
        if let Some(pattern) = expected.gone.keys().find(|p| below(p, &path).is_some()) {
            used.insert(pattern.clone());
            continue;
        }
        let target = match expected
            .moved
            .iter()
            .find_map(|(from, to)| below(from, &path).map(|rest| (from, to, rest)))
        {
            Some((from, to, rest)) => {
                used.insert(from.clone());
                format!("{to}{rest}")
            }
            None => path.clone(),
        };
        let (want, why) = match expected
            .changed
            .iter()
            .find(|(pattern, _)| below(pattern, &path) == Some(""))
        {
            Some((pattern, (value, why))) => {
                used.insert(pattern.clone());
                (value.clone(), Some(why))
            }
            None => (was.clone(), None),
        };
        let is = now.get(&target);
        if is == Some(&want) {
            continue;
        }
        let mut line = format!("{version}: {path} was {was}, ");
        if target != path {
            line += &format!("at {target} ");
        }
        line += &format!("is now {}", show(is));
        if let Some(why) = why {
            line += &format!(", should be {want} ({why})");
        }
        if is.is_some() && is == defaults.get(&default_path(&target)) {
            line += " = today's default";
        }
        found.push(line);
    }
    let listed = expected
        .moved
        .keys()
        .chain(expected.changed.keys())
        .chain(expected.gone.keys());
    for pattern in listed {
        if !used.contains(pattern) {
            found.push(format!(
                "{version}: today.json names {pattern}, which names no value of the file"
            ));
        }
    }
    found
}

#[test]
fn every_value_of_an_old_file_is_where_today_json_says() {
    on_linux();
    let defaults = todays_defaults();
    let found: Vec<String> = old_files()
        .iter()
        .flat_map(|file| differences(file, &defaults))
        .collect();
    assert!(
        found.is_empty(),
        "{} values of the old settings files are not where they should be:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The values the old files leave at their defaults, each with the reason
/// (`settings-files/kept-defaults.json`).
fn kept_defaults() -> BTreeMap<String, String> {
    let json = read_json(&files_dir().join("kept-defaults.json"));
    json.as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
        .collect()
}

#[test]
fn no_value_of_an_old_file_is_its_default() {
    let kept = kept_defaults();
    let mut used = BTreeSet::new();
    let mut found = Vec::new();
    for file in old_files() {
        let defaults = leaves(&file.json("defaults.json")["settings"]);
        for (path, value) in leaves(&file.settings()) {
            if path.ends_with("/#order") {
                continue;
            }
            if defaults.get(&default_path(&path)) != Some(&value) {
                continue;
            }
            match kept.keys().find(|p| below(p, &path) == Some("")) {
                Some(pattern) => {
                    used.insert(pattern.clone());
                }
                None => found.push(format!("{}: {path} = {value}", file.version)),
            }
        }
    }
    for (pattern, why) in &kept {
        assert!(!why.is_empty(), "kept-defaults.json: {pattern} says no why");
        if !used.contains(pattern) {
            found.push(format!(
                "kept-defaults.json names {pattern}, which no file leaves at its default"
            ));
        }
    }
    assert!(
        found.is_empty(),
        "{} values of the old settings files are their version's defaults:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// What a made-up value may look like where it is a key, an address or a
/// path; `None`: what the file holds there is real.
fn made_up(path: &str, text: &str) -> Option<()> {
    let secret = path
        .split('/')
        .any(|step| step.ends_with("_access_key") || step == "post_process_api_keys");
    if secret && !text.is_empty() && !text.starts_with("test-key-") {
        return None;
    }
    if let Some((_, rest)) = text.split_once("://") {
        let host = rest.split(['/', ':']).next().unwrap_or_default();
        if !host.ends_with(".invalid") {
            return None;
        }
    }
    let looks_like_path = text.starts_with('/') || text.starts_with('~') || text.contains(":\\");
    if looks_like_path && !text.starts_with("/opt/example/") {
        return None;
    }
    Some(())
}

#[test]
fn no_old_file_holds_anything_real() {
    let mut found = Vec::new();
    for file in old_files() {
        let text = std::fs::read_to_string(file.dir.join(FILE_NAME)).unwrap();
        for home in ["/home/", "/Users/", "\\Users\\"] {
            if text.contains(home) {
                found.push(format!("{}: names a home folder ({home})", file.version));
            }
        }
        // The factory's own values (a provider's address) are the app's.
        let defaults = leaves(&file.json("defaults.json")["settings"]);
        for (path, value) in leaves(&file.settings()) {
            if defaults.get(&default_path(&path)) == Some(&value) {
                continue;
            }
            let texts: Vec<&str> = match &value {
                Value::String(s) => vec![s.as_str()],
                Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            for text in texts {
                if made_up(&path, text).is_none() {
                    found.push(format!("{}: {path} = {text:?}", file.version));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "values that look real (a key not `test-key-…`, an address not under \
         `.invalid`, a path not under `/opt/example/`):\n{}",
        found.join("\n")
    );
}

#[test]
fn what_the_app_writes_after_an_old_file_reads_the_same_again() {
    on_linux();
    for file in old_files() {
        let version = &file.version;
        let (dir, path) = file.copied();
        let (first, _) = open(&path);
        first.finish().unwrap();
        let written = first.read().unwrap();
        drop(first);

        let again = SettingsDisk::open(&path);
        assert_eq!(again.opened(), &Opened::Read, "{version}: read again");
        let stored = again.read().unwrap();
        assert_eq!(
            stored, written,
            "{version}: the file holds what was written"
        );
        if let Err(error) = serde_json::from_value::<AppSettings>(stored.clone()) {
            panic!("{version}: what the app wrote is salvaged when read again: {error}");
        }
        let _ = settings::load(&again);
        let after = again.read().unwrap();
        let changed: Vec<String> = {
            let (a, b) = (leaves(&stored), leaves(&after));
            a.keys()
                .chain(b.keys())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter(|k| a.get(*k) != b.get(*k))
                .cloned()
                .collect()
        };
        assert!(
            changed.is_empty(),
            "{version}: opened again, the settings change at {changed:?}"
        );
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|name| name != FILE_NAME && name != "settings-backups")
            .collect();
        assert!(names.is_empty(), "{version}: set aside: {names:?}");
    }
}

/// An older version opens what this one writes: every value it wrote that
/// this one writes again has the kind of JSON value it had (a `null` stands
/// for any), so that the older version's types read it; a value this one
/// no longer writes reads as that version's default there, and one this
/// one added is unknown to it, which serde passes over.
#[test]
fn an_older_version_reads_what_this_one_writes() {
    on_linux();
    let kind = |value: &Value| match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    for file in old_files() {
        let version = &file.version;
        let old = file.settings();
        let (_dir, path) = file.copied();
        let (disk, _) = open(&path);
        disk.finish().unwrap();
        let written = disk.read().unwrap();
        let mut differ = Vec::new();
        for (key, was) in old.as_object().unwrap() {
            let Some(now) = written.get(key) else {
                continue;
            };
            if !was.is_null() && !now.is_null() && kind(was) != kind(now) {
                differ.push(format!("{key}: {} is now {}", kind(was), kind(now)));
            }
        }
        assert!(differ.is_empty(), "{version}: {differ:?}");
    }
}

/// The shortcut lists of a layer of `settings` (the flat values, the
/// defaults' or a profile's), by their JSON.
const KEY_LISTS: [&str; 4] = ["start_keys", "hold_keys", "end_keys", "instruction_keys"];

/// Every layer's shortcut lists in `settings`, by the layer's path, each
/// entry with only the fields of the entry at the same place in `like`
/// (a field a later version added isn't the installation's).
fn key_lists(settings: &Value, like: &Value) -> BTreeMap<String, Value> {
    let mut layers = vec![(String::new(), settings, like)];
    if !settings["default_values"].is_null() {
        layers.push((
            "/default_values".to_string(),
            &settings["default_values"],
            &like["default_values"],
        ));
    }
    if let Some(profiles) = settings["profiles"].as_array() {
        for (i, profile) in profiles.iter().enumerate() {
            layers.push((
                format!("/profiles/{i}/values"),
                &profile["values"],
                &like["profiles"][i]["values"],
            ));
        }
    }
    let mut out = BTreeMap::new();
    for (layer, values, like) in layers {
        for list in KEY_LISTS {
            let entries: Vec<Value> = values[list]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, entry)| match like[list][i].as_object() {
                    Some(fields) => Value::Object(
                        entry
                            .as_object()
                            .unwrap()
                            .iter()
                            .filter(|(field, _)| fields.contains_key(*field))
                            .map(|(field, value)| (field.clone(), value.clone()))
                            .collect(),
                    ),
                    None => entry,
                })
                .collect();
            out.insert(format!("{layer}/{list}"), Value::from(entries));
        }
    }
    out
}

/// An installation of every version that never changed its shortcuts (the
/// version's `defaults.json`) keeps its start, hold, end and instruction
/// shortcuts as they were, in every layer, after a new installation got a
/// simpler workflow (user, 2026-12-16); so does one that changed them (the
/// version's file).
#[test]
fn an_older_installation_keeps_its_shortcuts() {
    on_linux();
    for file in old_files() {
        for name in ["defaults.json", FILE_NAME] {
            let at = format!("{} {name}", file.version);
            let old = file.json(name)["settings"].clone();
            let dir = TempDir::new().unwrap();
            let path = dir.path().join(FILE_NAME);
            std::fs::copy(file.dir.join(name), &path).unwrap();
            let (disk, _) = open(&path);
            disk.finish().unwrap();
            let opened = disk.read().unwrap();
            assert_eq!(
                key_lists(&opened, &old),
                key_lists(&old, &old),
                "{at}: its shortcuts changed"
            );
        }
    }
}

#[test]
fn the_settings_model_is_the_newest_files() {
    let files = old_files();
    let newest = files.last().unwrap();
    let stored = std::fs::read_to_string(newest.dir.join("model.txt")).unwrap();
    let today = model::Model::of_app_settings().text();
    // By lines, so that a checkout with CRLF line ends reads the same.
    if stored.lines().eq(today.lines()) {
        return;
    }
    let lines = |text: &str| text.lines().map(str::to_string).collect::<BTreeSet<_>>();
    let (before, now) = (lines(&stored), lines(&today));
    let mut diff = String::new();
    for line in before.difference(&now) {
        diff += &format!("- {line}\n");
    }
    for line in now.difference(&before) {
        diff += &format!("+ {line}\n");
    }
    panic!(
        "The settings model changed since the newest old settings file ({}):\n{diff}\n\
         Make a file for the version this change ships in, so that the next \
         migration is tested against it: commit the change, run \
         `src-tauri/crates/danywhere-storage/settings-files/make.sh HEAD <version>` \
         and write the folder's today.json (see the README there).",
        newest.version
    );
}
