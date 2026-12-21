//! The settings files older versions wrote (`settings-files/`, one per
//! settings model since 0.8.0, each made by its version's own code; its
//! README says how), opened as the app opens its file at the start: the
//! file through [`SettingsDisk`], the settings through the core's
//! `settings::load`, on Linux as they were made, in each of three sessions
//! (X11, KDE's and GNOME's Wayland, [`Session`]) in a process of its own,
//! whichever system the tests run on.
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
mod older_app;
mod removed_pages;
mod skipped;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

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

/// A Linux session the files are started in, as the app's start finds it
/// (`setup` in `src-tauri/src/lib.rs`): the files were made on Linux, and
/// what a start does with their keys depends on whether the session lets
/// a request read the primary selection (`context_keys::migrate`), and the
/// factory overlay on the layer shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Session {
    /// X11: reads the primary selection, no layer shell.
    X11,
    /// KDE on Wayland: reads it through data-control, with the layer shell.
    KdeWayland,
    /// GNOME on Wayland: offers no primary selection to a program in the
    /// background (`primary_selection::offered` is false), no layer shell.
    GnomeWayland,
}

impl Session {
    const ALL: [Session; 3] = [Session::X11, Session::KdeWayland, Session::GnomeWayland];

    /// Its name in `today.json`'s `on` and in the messages.
    fn name(self) -> &'static str {
        match self {
            Session::X11 => "x11",
            Session::KdeWayland => "kde-wayland",
            Session::GnomeWayland => "gnome-wayland",
        }
    }

    fn named(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|session| session.name() == name)
            .unwrap_or_else(|| panic!("{SESSION_VAR} names no session: {name}"))
    }

    /// The facts the app's start hands the settings there, without a
    /// locale or languages.
    fn facts(self) -> SystemFacts {
        SystemFacts {
            platform: Some(KeyPlatform::Linux),
            overlay_layer_shell: self == Session::KdeWayland,
            selection_on_request: Some(self != Session::GnomeWayland),
            ..SystemFacts::default()
        }
    }
}

/// The variable that tells a test run as a child which session it plays.
const SESSION_VAR: &str = "DANYWHERE_OLD_FILES_SESSION";

/// Runs `body` as a start in each [`Session`]. The settings take the
/// system's facts once per process, so each session runs `test` (this
/// module's test of that name) again in a process of its own, this test
/// binary started with [`SESSION_VAR`]; the child runs `body`, and a child
/// that fails fails the test with its output.
fn in_each_session(test: &str, body: impl FnOnce(Session)) {
    if let Ok(name) = std::env::var(SESSION_VAR) {
        let session = Session::named(&name);
        settings::set_system_facts(session.facts());
        assert_eq!(
            settings::system_platform(),
            KeyPlatform::Linux,
            "another test handed the settings other facts first"
        );
        body(session);
        return;
    }
    // The module's path without the crate's name, as the test harness
    // names a test.
    let module = module_path!().split_once("::").unwrap().1;
    let exact = format!("{module}::{test}");
    let mut failed = Vec::new();
    for session in Session::ALL {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact.as_str(), "--exact", "--nocapture", "--test-threads=1"])
            .env(SESSION_VAR, session.name())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() {
            failed.push(format!(
                "as a start on Linux in {}:\n{stdout}{}",
                session.name(),
                String::from_utf8_lossy(&output.stderr)
            ));
        } else {
            assert!(
                stdout.contains("1 passed"),
                "{}: the child ran no test {exact}:\n{stdout}",
                session.name()
            );
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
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

    fn today(&self, session: Session) -> Expected {
        Expected::read(&self.dir.join("today.json"), session)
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

/// A file's `today.json`, for the start in one [`Session`].
#[derive(Default)]
struct Expected {
    moved: BTreeMap<String, String>,
    /// The value today and why, of the entries for this session (`on`
    /// names the sessions an entry holds in; without it, all of them).
    changed: BTreeMap<String, (Value, String)>,
    gone: BTreeMap<String, String>,
    salvaged: Option<String>,
    /// What a start makes of the keys of the whole app's shortcuts of the
    /// version's factory installation (`defaults.json`), as `changed` says
    /// it, also for a shortcut the version didn't have yet.
    factory: BTreeMap<String, (Value, String)>,
}

impl Expected {
    fn read(path: &Path, session: Session) -> Self {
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
        // An entry is `{now, why, on}`, or a list of them for a value that
        // differs by session; `on` names the sessions it holds in (without
        // it, all of them).
        let holds_here = |k: &str, variant: &Value| -> bool {
            let Some(on) = variant.get("on") else {
                return true;
            };
            on.as_array()
                .unwrap_or_else(|| panic!("{}: {k}'s on is no list", path.display()))
                .iter()
                .any(|name| Session::named(name.as_str().unwrap_or_default()) == session)
        };
        let values = |key: &str| -> BTreeMap<String, (Value, String)> {
            let Some(map) = json.get(key).and_then(Value::as_object) else {
                return BTreeMap::new();
            };
            let mut out = BTreeMap::new();
            for (k, v) in map {
                let variants = match v.as_array() {
                    Some(list) => list.clone(),
                    None => vec![v.clone()],
                };
                let mut here = variants.iter().filter(|variant| holds_here(k, variant));
                let Some(variant) = here.next() else {
                    continue;
                };
                assert!(
                    here.next().is_none(),
                    "{}: {k} names {} twice",
                    path.display(),
                    session.name()
                );
                let why = variant["why"].as_str().unwrap_or_default().to_string();
                assert!(!why.is_empty(), "{}: {k} says no why", path.display());
                out.insert(k.clone(), (variant["now"].clone(), why));
            }
            out
        };
        let expected = Self {
            moved: texts("moved"),
            changed: values("changed"),
            gone: texts("gone"),
            salvaged: json["salvaged"].as_str().map(str::to_string),
            factory: values("factory"),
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
fn differences(
    file: &OldFile,
    defaults: &BTreeMap<String, Value>,
    session: Session,
) -> Vec<String> {
    let version = &file.version;
    let expected = file.today(session);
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
    in_each_session(
        "every_value_of_an_old_file_is_where_today_json_says",
        |session| {
            let defaults = todays_defaults();
            let found: Vec<String> = old_files()
                .iter()
                .flat_map(|file| differences(file, &defaults, session))
                .collect();
            assert!(
                found.is_empty(),
                "{} values of the old settings files are not where they should be:\n{}",
                found.len(),
                found.join("\n")
            );
        },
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
    in_each_session(
        "what_the_app_writes_after_an_old_file_reads_the_same_again",
        |_session| {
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
        },
    );
}

/// An older version opens what this one writes: every value it wrote that
/// this one writes again has the kind of JSON value it had (a `null` stands
/// for any), so that the older version's types read it; a value this one
/// no longer writes reads as that version's default there, and one this
/// one added is unknown to it, which serde passes over.
#[test]
fn an_older_version_reads_what_this_one_writes() {
    in_each_session("an_older_version_reads_what_this_one_writes", |_session| {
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
    });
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
    in_each_session("an_older_installation_keeps_its_shortcuts", |_session| {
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
    });
}

/// The keys of the whole app's shortcuts (`bindings`, the flat values) of
/// `settings`, by their paths.
fn app_keys(settings: &Value) -> BTreeMap<String, Value> {
    leaves(settings)
        .into_iter()
        .filter(|(path, _)| path.starts_with("/bindings/") && path.ends_with("/current_binding"))
        .collect()
}

/// An installation of every version keeps the keys of the whole app's
/// shortcuts ("Paste Last Transcript", "Add to Context", …), the factory's
/// (the version's `defaults.json`) and its own (the version's file), unless
/// the folder's `today.json` moves the shortcut, says why it is gone or
/// names what the start in this session makes of it: `factory` for the
/// factory installation's keys, `changed` for the file's. A later
/// version's factory keys, which differ by system and session, take no
/// key's place that `today.json` doesn't name; and what `factory` names
/// is so, also for a shortcut the version didn't have.
#[test]
fn an_older_installation_keeps_its_app_keys() {
    in_each_session("an_older_installation_keeps_its_app_keys", |session| {
        let mut found = Vec::new();
        for file in old_files() {
            let expected = file.today(session);
            for name in ["defaults.json", FILE_NAME] {
                let at = format!("{} {name}", file.version);
                let named = if name == FILE_NAME {
                    &expected.changed
                } else {
                    &expected.factory
                };
                let old = app_keys(&file.json(name)["settings"]);
                assert!(!old.is_empty(), "{at}: holds no app keys");
                let dir = TempDir::new().unwrap();
                let path = dir.path().join(FILE_NAME);
                std::fs::copy(file.dir.join(name), &path).unwrap();
                let (disk, _) = open(&path);
                disk.finish().unwrap();
                let now = app_keys(&disk.read().unwrap());
                for (path, was) in old {
                    if expected.gone.keys().any(|p| below(p, &path).is_some()) {
                        continue;
                    }
                    let target = expected
                        .moved
                        .iter()
                        .find_map(|(from, to)| below(from, &path).map(|rest| format!("{to}{rest}")))
                        .unwrap_or_else(|| path.clone());
                    if named.contains_key(&target) {
                        continue;
                    }
                    let is = now.get(&target);
                    if is != Some(&was) {
                        found.push(format!("{at}: {target} was {was}, is now {is:?}"));
                    }
                }
                for (target, (want, why)) in named {
                    if !target.starts_with("/bindings/") || !target.ends_with("/current_binding") {
                        continue;
                    }
                    let is = now.get(target);
                    if is != Some(want) {
                        found.push(format!(
                            "{at}: {target} is now {is:?}, should be {want} ({why})"
                        ));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "{} app keys of older installations are not as today.json says:\n{}",
            found.len(),
            found.join("\n")
        );
    });
}

/// The file `settings` stored at `path`, wrapped as the app keeps it.
fn store(path: &Path, settings: &Value) {
    let text = serde_json::to_string_pretty(&serde_json::json!({ "settings": settings })).unwrap();
    std::fs::write(path, text).unwrap();
}

/// "Forward typed keys" (`forward_typed_keys`): an installation of every
/// version before it was on out of the box, the version's factory one
/// (`defaults.json`) and the person's (the file), from before 0.9.10 without
/// the key too, is switched on once at its first start of this version, and
/// the note (schema 5) goes in the same write. Switched off afterwards it
/// stays off at every later start, also after the version it came from was
/// started in between and wrote the file again with only the fields it
/// knows. A file of this version keeps what it holds.
#[test]
fn an_older_installation_gets_forward_typed_keys_once_and_keeps_its_choice_after() {
    in_each_session(
        "an_older_installation_gets_forward_typed_keys_once_and_keeps_its_choice_after",
        |_session| {
            let mut found = Vec::new();
            for file in old_files() {
                for name in ["defaults.json", FILE_NAME] {
                    let at = format!("{} {name}", file.version);
                    let old = file.json(name)["settings"].clone();
                    let older = old["settings_schema_version"].as_u64().unwrap_or(0) < 5;
                    let dir = TempDir::new().unwrap();
                    let path = dir.path().join(FILE_NAME);
                    std::fs::copy(file.dir.join(name), &path).unwrap();
                    let (disk, settings) = open(&path);
                    disk.finish().unwrap();
                    let written = disk.read().unwrap();
                    let want = if older {
                        true
                    } else {
                        old["forward_typed_keys"].as_bool().unwrap_or(false)
                    };
                    if settings.forward_typed_keys != want
                        || written["forward_typed_keys"] != Value::Bool(want)
                    {
                        found.push(format!(
                            "{at}: forward_typed_keys is {}, stored {}, should be {want}",
                            settings.forward_typed_keys, written["forward_typed_keys"]
                        ));
                    }
                    if written["settings_schema_version"].as_u64() < Some(5) {
                        found.push(format!(
                            "{at}: the note didn't go in with the switch: schema {}",
                            written["settings_schema_version"]
                        ));
                    }

                    // The person switches it off; the next start, and the
                    // version the file came from started in between, which
                    // writes only the fields it knows and keeps the schema
                    // number it doesn't lower.
                    let mut off = written.clone();
                    off["forward_typed_keys"] = Value::Bool(false);
                    let mut as_older = serde_json::Map::new();
                    for (key, value) in off.as_object().unwrap() {
                        if old.get(key).is_some() {
                            as_older.insert(key.clone(), value.clone());
                        }
                    }
                    for (way, stored) in [
                        ("the next start", off),
                        ("back from its own version", Value::Object(as_older)),
                    ] {
                        store(&path, &stored);
                        for start in 1..=2 {
                            let (disk, settings) = open(&path);
                            disk.finish().unwrap();
                            if settings.forward_typed_keys {
                                found.push(format!(
                                    "{at}: switched off, on again at {way}, start {start}"
                                ));
                            }
                        }
                    }
                }
            }
            assert!(found.is_empty(), "{}", found.join("\n"));
        },
    );
}

/// A field `AppSettings` leaves out of the bindings (the workflow, which
/// the window never sees) counts in the model, down to its types' fields.
#[test]
fn the_model_describes_the_fields_left_out_of_the_bindings() {
    let text = model::Model::of_app_settings().text();
    let line = |start: &str| {
        text.lines()
            .find(|l| l.starts_with(start))
            .map(str::to_string)
    };
    let workflow = line("AppSettings.workflow ").expect("the field workflow is in the model");
    assert!(workflow.contains("exits: [Exit]"), "{workflow}");
    let step = line("Step = ").expect("the workflow's step is in the model");
    assert!(step.contains("do: Action"), "{step}");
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
