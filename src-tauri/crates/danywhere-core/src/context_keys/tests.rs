use super::press::{press, CollectedNotice, ContextKeyHost, ContextKeys, NotTaken};
use super::tray::tray_count;
use super::*;

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::context_collection::{CollectionFile, ContextCollection, NewPiece, Role};
use crate::events::testing::RecordingSink;
use crate::events::{CoreEvent, EventSink};
use crate::profiles::{Profile, DEFAULT_PROFILE_ID};
use crate::selection_request::{NoSelection, SelectionAnswer};
use crate::settings::testing::MemoryFile;
use crate::settings::{get_default_settings_for, KeyboardImplementation, SystemFacts};

/// Words that stand in every text and window title of these tests, and
/// that no notice, event or tray text may hold.
const MARKERS: [&str; 2] = ["wombatmarker", "titlemarker"];

const PROFILE: &str = "profile_1795300000001";

// --- The factory combinations -------------------------------------------

/// `platform` as a system that reads a selection on request, which the
/// tests up to [`systems`] take; [`systems`] plays either answer.
fn facts_on(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        selection_on_request: Some(true),
        ..SystemFacts::default()
    }
}

/// This build's system as one that reads a selection on request.
fn reading_here() -> SystemFacts {
    SystemFacts {
        selection_on_request: Some(true),
        ..SystemFacts::default()
    }
}

const PLATFORMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

#[test]
fn a_new_installation_has_the_four_shortcuts_and_copy_last_has_none() {
    for (platform, add, text, newest) in [
        (
            KeyPlatform::Macos,
            "ctrl+shift+c",
            "ctrl+shift+t",
            "ctrl+shift+backspace",
        ),
        (
            KeyPlatform::Windows,
            "alt+shift+c",
            "alt+shift+x",
            "alt+shift+backspace",
        ),
        (
            KeyPlatform::Linux,
            "alt+shift+c",
            "alt+shift+x",
            "alt+shift+backspace",
        ),
    ] {
        let s = get_default_settings_for(&facts_on(platform));
        let at = format!("{platform:?}");
        for (id, keys) in [
            (ADD_BINDING, add),
            (ADD_TEXT_BINDING, text),
            (REMOVE_NEWEST_BINDING, newest),
            (REMOVE_ALL_BINDING, ""),
            (CLEAR_TEXT_BINDING, ""),
            (CLEAR_CONTEXT_BINDING, ""),
            (COPY_LAST_BINDING, ""),
        ] {
            assert_eq!(s.bindings[id].current_binding, keys, "{at} {id}");
            assert_eq!(s.bindings[id].default_binding, keys, "{at} {id}");
        }
    }
}

#[test]
fn the_factory_combinations_collide_with_nothing_on_any_system() {
    for platform in PLATFORMS {
        let mut s = get_default_settings_for(&facts_on(platform));
        crate::profiles::ensure_profiles(&mut s);
        let values = crate::app_keys::values_to_check(&s);
        for id in [ADD_BINDING, ADD_TEXT_BINDING, REMOVE_NEWEST_BINDING] {
            let keys = values.bindings[id].current_binding.clone();
            assert!(
                free_in(&keys, &values, &[id]),
                "{platform:?}: {id} {keys} collides"
            );
            for implementation in [
                KeyboardImplementation::HandyKeys,
                KeyboardImplementation::Tauri,
            ] {
                assert_eq!(
                    implementation.check_shortcut(&keys),
                    Ok(()),
                    "{platform:?} {implementation:?}: {keys}"
                );
            }
        }
    }
}

#[test]
fn each_binding_names_its_key() {
    for key in [
        ContextKey::Add,
        ContextKey::AddToText,
        ContextKey::RemoveNewest,
        ContextKey::RemoveAll,
        ContextKey::ClearText,
        ContextKey::ClearContext,
    ] {
        assert_eq!(ContextKey::of(key.binding()), Some(key));
        assert!(crate::app_keys::is_app_binding(key.binding()), "{key:?}");
    }
    assert_eq!(ContextKey::of(COPY_LAST_BINDING), None);
    assert_eq!(ContextKey::of("cycle_profile"), None);
}

// --- Settings from before ------------------------------------------------

/// This build's factory combinations.
fn add_keys() -> String {
    factory_add_keys(KeyPlatform::current())
}

fn newest_keys() -> String {
    factory_remove_newest_keys(KeyPlatform::current())
}

/// `values` as a store from before the shortcuts had them: no binding of
/// the collected context, "Copy Last Transcript" on its factory
/// combination.
fn rewind_on(values: &mut ProfileValues, platform: KeyPlatform) {
    let factory = factory_add_keys(platform);
    for id in [
        ADD_BINDING,
        ADD_TEXT_BINDING,
        REMOVE_NEWEST_BINDING,
        REMOVE_ALL_BINDING,
        CLEAR_TEXT_BINDING,
        CLEAR_CONTEXT_BINDING,
    ] {
        values.bindings.remove(id);
    }
    let copy = values
        .bindings
        .get_mut(COPY_LAST_BINDING)
        .expect("copy last");
    copy.default_binding = factory.clone();
    copy.current_binding = factory;
    copy.name = "Copy Last Transcript".to_string();
}

/// A store from before: the defaults in use and one profile that follows
/// them, both changed by `defaults` and `profile` first (each a layer's
/// values; what the profile changes is its own).
fn old_store(
    defaults: impl FnOnce(&mut ProfileValues),
    profile: impl FnOnce(&mut ProfileValues),
) -> serde_json::Value {
    old_store_on(&reading_here(), defaults, profile)
}

/// [`old_store`] written on the system of `facts`.
fn old_store_on(
    facts: &SystemFacts,
    defaults: impl FnOnce(&mut ProfileValues),
    profile: impl FnOnce(&mut ProfileValues),
) -> serde_json::Value {
    let mut s = get_default_settings_for(facts);
    crate::profiles::ensure_profiles(&mut s);
    let mut values = crate::profiles::default_values(&s);
    // A store from before held the whole app's shortcuts in every layer.
    values.bindings = s.bindings.clone();
    rewind_on(&mut values, facts.platform());
    defaults(&mut values);
    let mut own = values.clone();
    profile(&mut own);
    let mut work = Profile::new(PROFILE, "Arbeit", own);
    for field in ["bindings", "end_keys"] {
        crate::profile_layers::own_where_different(&mut work, &values, field);
    }
    s.active_profile_id = DEFAULT_PROFILE_ID.to_string();
    values.apply_to(&mut s);
    s.bindings = values.bindings.clone();
    s.default_values = Some(values);
    s.profiles = vec![work];
    let json = serde_json::to_value(&s).expect("serializes");
    assert!(json["bindings"].get(ADD_BINDING).is_none());
    json
}

/// The keys of binding `id` after a start with `stored`: one of the whole
/// app's shortcuts, in the flat values alone (`app_keys`).
fn keys_after(stored: &serde_json::Value, id: &str) -> String {
    keys_in(&read(stored.clone()), id)
}

/// The settings a start that reads a selection reads from `stored`.
fn read(stored: serde_json::Value) -> AppSettings {
    crate::settings::loaded_for(&reading_here(), stored)
}

fn keys_in(s: &AppSettings, id: &str) -> String {
    let defaults = s.default_values.as_ref().expect("defaults");
    let profile = s
        .profiles
        .iter()
        .find(|p| p.id == PROFILE)
        .expect("profile");
    assert!(!defaults.bindings.contains_key(id), "{id} in the defaults");
    assert!(
        !profile.values.bindings.contains_key(id),
        "{id} in the profile"
    );
    s.bindings
        .get(id)
        .map(|b| b.current_binding.clone())
        .unwrap_or_else(|| "missing".to_string())
}

fn all(keys: &str) -> String {
    keys.to_string()
}

#[test]
fn the_factory_combination_moves_to_add_once() {
    let stored = old_store(|_| {}, |_| {});
    let s = read(stored);
    assert_eq!(keys_in(&s, COPY_LAST_BINDING), all(""));
    assert_eq!(keys_in(&s, ADD_BINDING), all(&add_keys()));
    assert_eq!(keys_in(&s, REMOVE_NEWEST_BINDING), all(&newest_keys()));
    assert_eq!(keys_in(&s, REMOVE_ALL_BINDING), all(""));
    // "Copy Last Transcript"'s factory button gives it no combination.
    assert_eq!(s.bindings[COPY_LAST_BINDING].default_binding, "");
    // The profile follows the defaults in its shortcuts.
    let profile = s.profiles.iter().find(|p| p.id == PROFILE).unwrap();
    assert!(
        profile
            .own_entries
            .get("bindings")
            .is_none_or(|own| own.is_empty()),
        "{:?}",
        profile.own_entries.get("bindings")
    );
}

#[test]
fn a_second_start_changes_nothing() {
    let file = MemoryFile::holding(old_store(|_| {}, |_| {}));
    let first = crate::settings::load(&file);
    let writes = file.writes();
    let second = crate::settings::load(&file);
    assert_eq!(file.writes(), writes, "nothing written again");
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        serde_json::to_value(&second).unwrap()
    );
    // Also when the person gave the new shortcut away meanwhile.
    let mut changed = file.stored().unwrap();
    changed["bindings"][ADD_BINDING]["current_binding"] = "f13".into();
    changed["bindings"][COPY_LAST_BINDING]["current_binding"] = add_keys().into();
    let s = read(changed);
    assert_eq!(s.bindings[COPY_LAST_BINDING].current_binding, add_keys());
    assert_eq!(s.bindings[ADD_BINDING].current_binding, "f13");
}

#[test]
fn a_changed_combination_of_copy_last_stays_and_add_gets_the_factory_one() {
    let stored = old_store(
        |values| {
            values
                .bindings
                .get_mut(COPY_LAST_BINDING)
                .unwrap()
                .current_binding = "f13".into()
        },
        |_| {},
    );
    assert_eq!(keys_after(&stored, COPY_LAST_BINDING), all("f13"));
    assert_eq!(keys_after(&stored, ADD_BINDING), all(&add_keys()));
}

#[test]
fn a_removed_combination_of_copy_last_stays_removed() {
    let stored = old_store(
        |values| {
            values
                .bindings
                .get_mut(COPY_LAST_BINDING)
                .unwrap()
                .current_binding = String::new()
        },
        |_| {},
    );
    assert_eq!(keys_after(&stored, COPY_LAST_BINDING), all(""));
    assert_eq!(keys_after(&stored, ADD_BINDING), all(&add_keys()));
}

#[test]
fn a_profile_with_its_own_combination_keeps_it() {
    let stored = old_store(
        |_| {},
        |values| {
            values
                .bindings
                .get_mut(COPY_LAST_BINDING)
                .unwrap()
                .current_binding = "alt+f12".into()
        },
    );
    // The defaults have none now, so the profile's own count for the
    // whole app (`app_keys`).
    assert_eq!(keys_after(&stored, COPY_LAST_BINDING), "alt+f12");
    assert_eq!(keys_after(&stored, ADD_BINDING), all(&add_keys()));
}

/// An end shortcut with the factory combination of "Copy Last Transcript",
/// which the person gave another one.
fn end_on_add_keys(values: &mut ProfileValues) {
    values
        .bindings
        .get_mut(COPY_LAST_BINDING)
        .unwrap()
        .current_binding = "f13".into();
    let mut end = values.end_keys[0].clone();
    end.id = "end_1795307930035".to_string();
    end.name = "Kopieren".to_string();
    end.shortcut = add_keys();
    values.end_keys.push(end);
}

#[test]
fn an_end_shortcut_on_the_combination_keeps_it_and_add_gets_none() {
    // In the defaults (and so in the profile that follows them).
    let stored = old_store(end_on_add_keys, |_| {});
    assert_eq!(keys_after(&stored, ADD_BINDING), all(""));
    assert_eq!(keys_after(&stored, COPY_LAST_BINDING), all("f13"));
    let s = read(stored.clone());
    assert!(s.end_keys.iter().any(|end| end.shortcut == add_keys()));
    // In the profile alone: the end shortcut keeps its keys and its
    // meaning there, so the whole app's "Add to Context" gets none, and
    // "Copy Last Transcript" the profile's own F13 (`app_keys`).
    let stored = old_store(|_| {}, end_on_add_keys);
    let s = read(stored);
    assert_eq!(keys_in(&s, ADD_BINDING), "");
    assert_eq!(keys_in(&s, COPY_LAST_BINDING), "f13");
    let profile = s.profiles.iter().find(|p| p.id == PROFILE).unwrap();
    assert!(profile
        .values
        .end_keys
        .iter()
        .any(|end| end.shortcut == add_keys()));
}

// --- Presses -------------------------------------------------------------

/// The collection's file in memory; writing fails while `fails` is set.
#[derive(Clone, Default)]
struct MemFile {
    bytes: Arc<Mutex<Option<Vec<u8>>>>,
    fails: Arc<AtomicBool>,
}

impl CollectionFile for MemFile {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.bytes.lock().unwrap().clone())
    }
    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        if self.fails.load(Ordering::SeqCst) {
            return Err("the disk is full".to_string());
        }
        *self.bytes.lock().unwrap() = Some(bytes.to_vec());
        Ok(())
    }
    fn remove(&self) -> Result<(), String> {
        if self.fails.load(Ordering::SeqCst) {
            return Err("the folder is read-only".to_string());
        }
        *self.bytes.lock().unwrap() = None;
        Ok(())
    }
    fn set_aside(&self) -> Result<String, String> {
        Err("not in these tests".to_string())
    }
    fn remove_set_aside(&self) -> Result<usize, String> {
        Ok(0)
    }
    fn count_set_aside(&self) -> Result<usize, String> {
        Ok(0)
    }
}

/// A made-up app: a collection in memory, a reader that answers what the
/// test scripted (in order, then "nothing selected"), a clock, the events,
/// and the notices shown.
struct FakeHost {
    file: MemFile,
    collection: Option<Arc<ContextCollection>>,
    answers: Mutex<Vec<SelectionAnswer>>,
    read_time: Duration,
    /// The read says that it waits for its application, before its time.
    waits: bool,
    /// Told each time a read said that it waits.
    wait_said: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    /// A read that said it waits holds on until this hears (once).
    held_until: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    reads: AtomicI64,
    clock: AtomicI64,
    sink: RecordingSink,
    busy: AtomicBool,
    shown: Mutex<Vec<(CollectedNotice, Duration)>>,
    /// The reader's texts may be old ones (Linux's primary selection).
    old_selections: bool,
    /// How far the clock moves while a read runs, in milliseconds: a
    /// browser that builds its selection only once asked.
    read_advances_ms: i64,
    /// Told when a read begins, whatever it says.
    read_began: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    /// A read holds on until this hears (once), whatever it says.
    gate: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    /// DanyWhere's own window in front.
    own_window: Mutex<Option<String>>,
    /// Which one each read was told its press was made in.
    pressed_in: Mutex<Vec<Option<String>>>,
}

impl FakeHost {
    fn new() -> Self {
        let file = MemFile::default();
        let (collection, _) = ContextCollection::load(Box::new(file.clone()));
        Self {
            file,
            collection: Some(Arc::new(collection)),
            answers: Mutex::new(Vec::new()),
            read_time: Duration::ZERO,
            waits: false,
            wait_said: Mutex::new(None),
            held_until: Mutex::new(None),
            reads: AtomicI64::new(0),
            clock: AtomicI64::new(1_797_000_000_000),
            sink: RecordingSink::default(),
            busy: AtomicBool::new(false),
            shown: Mutex::new(Vec::new()),
            old_selections: false,
            read_advances_ms: 0,
            read_began: Mutex::new(None),
            gate: Mutex::new(None),
            own_window: Mutex::default(),
            pressed_in: Mutex::default(),
        }
    }

    fn keeping_old_selections(mut self) -> Self {
        self.old_selections = true;
        self
    }

    fn answering(self, answers: Vec<SelectionAnswer>) -> Self {
        *self.answers.lock().unwrap() = answers;
        self
    }

    fn texts(&self) -> Vec<String> {
        self.collection
            .as_ref()
            .map(|c| c.pieces().into_iter().map(|p| p.text).collect())
            .unwrap_or_default()
    }

    fn shown(&self) -> Vec<CollectedNotice> {
        std::mem::take(&mut *self.shown.lock().unwrap())
            .into_iter()
            .map(|(notice, time)| {
                let expected = match notice {
                    CollectedNotice::Reading => {
                        Duration::from_millis(crate::selection_request::ANSWER_LIMIT_MS)
                    }
                    _ => press::NOTICE_TIME,
                };
                assert_eq!(time, expected, "{notice:?}");
                notice
            })
            .collect()
    }

    /// What the window and the menu bar heard: the tallies sent.
    fn told(&self) -> Vec<(u32, u32)> {
        self.sink
            .take()
            .into_iter()
            .map(|event| match event {
                CoreEvent::CollectedContextChanged(tallies) => {
                    (tallies.context.pieces, tallies.context.chars)
                }
                other => panic!("unexpected event {other:?}"),
            })
            .collect()
    }

    /// Both collections' pieces, as the tray lists them.
    fn pieces(&self) -> Vec<crate::context_collection::CollectedPiece> {
        self.collection
            .as_ref()
            .map(|c| c.pieces())
            .unwrap_or_default()
    }
}

impl ContextKeyHost for FakeHost {
    fn collection(&self) -> Option<Arc<ContextCollection>> {
        self.collection.clone()
    }
    fn own_window(&self) -> Option<String> {
        self.own_window.lock().unwrap().clone()
    }
    fn read_selection(&self, pressed_in: Option<&str>, waiting: &dyn Fn()) -> SelectionAnswer {
        let pressed_in = pressed_in.map(str::to_string);
        self.pressed_in.lock().unwrap().push(pressed_in);
        self.reads.fetch_add(1, Ordering::SeqCst);
        if let Some(began) = self.read_began.lock().unwrap().as_ref() {
            let _ = began.send(());
        }
        if let Some(gate) = self.gate.lock().unwrap().take() {
            let _ = gate.recv_timeout(Duration::from_secs(10));
        }
        self.clock
            .fetch_add(self.read_advances_ms, Ordering::SeqCst);
        if self.waits {
            waiting();
            if let Some(said) = self.wait_said.lock().unwrap().as_ref() {
                let _ = said.send(());
            }
            if let Some(held) = self.held_until.lock().unwrap().take() {
                let _ = held.recv_timeout(Duration::from_secs(10));
            }
        }
        std::thread::sleep(self.read_time);
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        if answers.is_empty() {
            SelectionAnswer::None(NoSelection::NothingSelected)
        } else {
            answers.remove(0)
        }
    }
    fn keeps_old_selections(&self) -> bool {
        self.old_selections
    }
    fn now_ms(&self) -> i64 {
        self.clock.fetch_add(1000, Ordering::SeqCst)
    }
    fn events(&self) -> &dyn EventSink {
        &self.sink
    }
    fn overlay_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }
    fn show_collected_notice(&self, notice: &CollectedNotice, duration: Duration) {
        self.shown.lock().unwrap().push((notice.clone(), duration));
    }
}

fn selected(text: &str, app: Option<&str>) -> SelectionAnswer {
    SelectionAnswer::Text(NewPiece {
        text: text.to_string(),
        app_name: app.map(str::to_string),
        app_id: app.map(|_| "org.example.app".to_string()),
        window_title: Some(format!("{} – draft", MARKERS[1])),
    })
}

fn english() -> crate::tray_i18n::TrayStrings {
    crate::tray_i18n::get_tray_translations(Some("en".to_string()))
}

/// The tray's number beside the icon on macOS.
fn tray_title(host: &FakeHost) -> Option<String> {
    tray_count(&host.pieces(), KeyPlatform::Macos, &english()).title
}

#[test]
fn add_three_remove_one_remove_all() {
    let host = FakeHost::new().answering(vec![
        selected(&format!("Erste Notiz {}", MARKERS[0]), Some("Notes")),
        selected("Zweite", None),
        selected("Dritte Notiz", Some("Mail")),
    ]);
    let added = |app: Option<&str>, chars, pieces| CollectedNotice::Added {
        app: app.map(str::to_string),
        chars,
        pieces,
        role: Role::Context,
    };
    // A press, its notice, the texts after it, the tally and the tray's title.
    type Step<'a> = (
        ContextKey,
        CollectedNotice,
        Vec<&'a str>,
        (u32, u32),
        Option<&'a str>,
    );
    let steps: Vec<Step> = vec![
        (
            ContextKey::Add,
            added(Some("Notes"), 24, 1),
            vec!["Erste Notiz wombatmarker"],
            (1, 24),
            Some("0 · 1"),
        ),
        (
            ContextKey::Add,
            added(None, 6, 2),
            vec!["Erste Notiz wombatmarker", "Zweite"],
            (2, 30),
            Some("0 · 2"),
        ),
        (
            ContextKey::Add,
            added(Some("Mail"), 12, 3),
            vec!["Erste Notiz wombatmarker", "Zweite", "Dritte Notiz"],
            (3, 42),
            Some("0 · 3"),
        ),
        (
            ContextKey::RemoveNewest,
            CollectedNotice::Removed {
                app: Some("Mail".to_string()),
                chars: 12,
                pieces: 2,
                role: Role::Context,
            },
            vec!["Erste Notiz wombatmarker", "Zweite"],
            (2, 30),
            Some("0 · 2"),
        ),
        (
            ContextKey::RemoveAll,
            CollectedNotice::RemovedAll { pieces: 2 },
            vec![],
            (0, 0),
            None,
        ),
    ];
    for (key, notice, texts, told, title) in steps {
        assert_eq!(press(key, &host), notice, "{key:?}");
        assert_eq!(host.shown(), vec![notice.clone()], "{key:?}");
        assert_eq!(host.texts(), texts, "{key:?}");
        assert_eq!(host.told(), vec![told], "{key:?}");
        assert_eq!(tray_title(&host).as_deref(), title, "{key:?}");
    }
    assert_eq!(
        host.file.bytes.lock().unwrap().clone(),
        None,
        "the file went with the last piece"
    );
}

#[test]
fn removing_the_last_piece_says_it_is_empty_and_an_empty_collection_says_so() {
    let host = FakeHost::new().answering(vec![selected("Nur eine", Some("Notes"))]);
    press(ContextKey::Add, &host);
    host.shown();
    host.told();
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Removed {
            app: Some("Notes".to_string()),
            chars: 8,
            pieces: 0,
            role: Role::Context,
        }
    );
    host.told();
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Empty
    );
    assert_eq!(press(ContextKey::RemoveAll, &host), CollectedNotice::Empty);
    assert_eq!(
        host.told(),
        Vec::<(u32, u32)>::new(),
        "nothing changed, nothing told"
    );
}

#[test]
fn every_reason_for_no_text_has_its_notice_and_changes_nothing() {
    use NoSelection::*;
    let reasons = [
        (NothingSelected, NotTaken::NothingSelected),
        (NotGivenAway, NotTaken::NotGivenAway),
        (ExcludedApp, NotTaken::ExcludedApp),
        (SecretField, NotTaken::SecretField),
        (OwnApp, NotTaken::OwnApp),
        (NoAccessibility, NotTaken::NoAccessibility),
        (Unavailable, NotTaken::Unavailable),
        (AppChanged, NotTaken::AppChanged),
        (NoPrimarySelection, NotTaken::NoPrimarySelection),
        (RunsAsAdministrator, NotTaken::RunsAsAdministrator),
        (CopyFirst, NotTaken::CopyFirst),
    ];
    let host = FakeHost::new().answering(vec![selected("Schon da", Some("Notes"))]);
    press(ContextKey::Add, &host);
    host.shown();
    host.told();
    for (reason, said) in reasons {
        *host.answers.lock().unwrap() = vec![SelectionAnswer::None(reason)];
        let notice = CollectedNotice::NotTaken { reason: said };
        assert_eq!(press(ContextKey::Add, &host), notice, "{reason:?}");
        assert_eq!(host.shown(), vec![notice], "{reason:?}");
        assert_eq!(host.texts(), ["Schon da"], "{reason:?}");
        assert_eq!(host.told(), Vec::<(u32, u32)>::new(), "{reason:?}");
    }
    // A selection of white space only is nothing selected.
    *host.answers.lock().unwrap() = vec![selected(" \n\t ", Some("Notes"))];
    assert_eq!(
        press(ContextKey::Add, &host),
        CollectedNotice::NotTaken {
            reason: NotTaken::NothingSelected
        }
    );
    assert_eq!(host.texts(), ["Schon da"]);
}

#[test]
fn a_collection_that_cannot_be_written_says_nothing_was_added_or_removed() {
    let host = FakeHost::new().answering(vec![selected("Bleibt", Some("Notes"))]);
    press(ContextKey::Add, &host);
    host.shown();
    host.told();
    host.file.fails.store(true, Ordering::SeqCst);
    *host.answers.lock().unwrap() = vec![selected("Kommt nicht", Some("Notes"))];
    assert_eq!(press(ContextKey::Add, &host), CollectedNotice::NotAdded);
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::NotRemoved
    );
    assert_eq!(
        press(ContextKey::RemoveAll, &host),
        CollectedNotice::NotRemoved
    );
    assert_eq!(
        host.shown(),
        [
            CollectedNotice::NotAdded,
            CollectedNotice::NotRemoved,
            CollectedNotice::NotRemoved
        ]
    );
    assert_eq!(host.texts(), ["Bleibt"]);
    assert_eq!(host.told(), Vec::<(u32, u32)>::new());
    // A run without a collection says the same, and reads nothing.
    let mut host = FakeHost::new().answering(vec![selected("Ungelesen", None)]);
    host.collection = None;
    assert_eq!(press(ContextKey::Add, &host), CollectedNotice::NotAdded);
    assert_eq!(host.answers.lock().unwrap().len(), 1, "not read");
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::NotRemoved
    );
    assert_eq!(
        press(ContextKey::RemoveAll, &host),
        CollectedNotice::NotRemoved
    );
}

#[test]
fn a_press_during_a_dictation_changes_the_collection_and_leaves_the_overlay_alone() {
    let host = FakeHost::new().answering(vec![selected("Während", Some("Notes"))]);
    host.busy.store(true, Ordering::SeqCst);
    assert_eq!(
        press(ContextKey::Add, &host),
        CollectedNotice::Added {
            app: Some("Notes".to_string()),
            chars: 7,
            pieces: 1,
            role: Role::Context,
        }
    );
    assert_eq!(host.shown(), Vec::new());
    assert_eq!(host.texts(), ["Während"]);
    assert_eq!(host.told(), vec![(1, 7)]);
}

#[test]
fn ten_presses_one_after_the_other_give_ten_pieces_in_order() {
    let host = Arc::new({
        let mut host = FakeHost::new().answering(
            (1..=10)
                .map(|n| selected(&format!("Stück {n}"), Some("Notes")))
                .collect(),
        );
        host.read_time = Duration::from_millis(15);
        host
    });
    let keys = ContextKeys::start(host.clone());
    // Each after the read before it ended: a press during a read of the
    // same key is that read again.
    for _ in 0..10 {
        keys.press(ContextKey::Add);
        assert!(keys.flush(Duration::from_secs(10)), "the press ran");
    }
    let expected: Vec<String> = (1..=10).map(|n| format!("Stück {n}")).collect();
    assert_eq!(host.texts(), expected);
    let pieces: Vec<u32> = host
        .shown()
        .into_iter()
        .map(|notice| match notice {
            CollectedNotice::Added { pieces, .. } => pieces,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(pieces, (1..=10).collect::<Vec<_>>());
    // Each piece was taken at its own time, in order.
    let times: Vec<i64> = host
        .collection
        .as_ref()
        .unwrap()
        .pieces()
        .iter()
        .map(|p| p.taken_at_ms)
        .collect();
    assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "{times:?}");
}

#[test]
fn a_press_on_the_thread_never_waits_for_the_reading() {
    let host = Arc::new({
        let mut host = FakeHost::new().answering(vec![selected("Langsam", None)]);
        host.read_time = Duration::from_millis(400);
        host
    });
    let keys = ContextKeys::start(host.clone());
    let started = std::time::Instant::now();
    keys.press(ContextKey::Add);
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "{:?}",
        started.elapsed()
    );
    assert!(keys.flush(Duration::from_secs(10)));
    assert_eq!(host.texts(), ["Langsam"]);
}

#[test]
fn a_read_that_waits_for_its_application_says_so_first() {
    let mut host = FakeHost::new().answering(vec![selected("Seite", Some("Chrome"))]);
    host.waits = true;
    press(ContextKey::Add, &host);
    assert_eq!(
        host.shown(),
        vec![
            CollectedNotice::Reading,
            CollectedNotice::Added {
                app: Some("Chrome".to_string()),
                chars: 5,
                pieces: 1,
                role: Role::Context,
            }
        ]
    );
    // Not while a dictation has the overlay.
    let mut host = FakeHost::new().answering(vec![selected("Seite", Some("Chrome"))]);
    host.waits = true;
    host.busy.store(true, Ordering::SeqCst);
    press(ContextKey::Add, &host);
    assert_eq!(host.shown(), Vec::new());
    assert_eq!(host.texts(), ["Seite"]);
}

#[test]
fn an_add_pressed_while_the_first_waits_for_its_application_is_the_same_request() {
    let (said, wait_said) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let host = Arc::new({
        let mut host = FakeHost::new().answering(vec![
            selected("Seite", Some("Chrome")),
            selected("Seite", Some("Chrome")),
        ]);
        host.waits = true;
        *host.wait_said.lock().unwrap() = Some(said);
        *host.held_until.lock().unwrap() = Some(released);
        host
    });
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::Add);
    // The first read said that it waits, and still reads.
    wait_said
        .recv_timeout(Duration::from_secs(10))
        .expect("the read said that it waits");
    keys.press(ContextKey::Add);
    release.send(()).unwrap();
    assert!(keys.flush(Duration::from_secs(10)));
    assert_eq!(host.texts(), ["Seite"]);
    assert_eq!(host.reads.load(Ordering::SeqCst), 1);
    // A press after that read ended reads again.
    keys.press(ContextKey::Add);
    assert!(keys.flush(Duration::from_secs(10)));
    assert_eq!(host.texts(), ["Seite", "Seite"]);
    assert_eq!(host.reads.load(Ordering::SeqCst), 2);
}

#[test]
fn a_remove_pressed_while_an_add_waits_still_runs_after_it() {
    let host = Arc::new({
        let mut host = FakeHost::new().answering(vec![selected("Seite", Some("Chrome"))]);
        host.waits = true;
        host.read_time = Duration::from_millis(300);
        host
    });
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::Add);
    std::thread::sleep(Duration::from_millis(100));
    keys.press(ContextKey::RemoveNewest);
    assert!(keys.flush(Duration::from_secs(10)));
    assert_eq!(host.texts(), Vec::<String>::new());
}

#[test]
fn no_notice_or_event_holds_a_text_or_a_window_title() {
    let host = FakeHost::new().answering(vec![selected(
        &format!("Geheim {}", MARKERS[0]),
        Some("Notes"),
    )]);
    let mut said = Vec::new();
    for key in [
        ContextKey::Add,
        ContextKey::AddToText,
        ContextKey::RemoveNewest,
        ContextKey::RemoveAll,
    ] {
        said.push(serde_json::to_string(&press(key, &host)).unwrap());
    }
    said.extend(host.shown().iter().map(|n| format!("{n:?}")));
    said.extend(host.sink.take().iter().map(|e| format!("{e:?}")));
    for text in said {
        for marker in MARKERS {
            assert!(!text.contains(marker), "{text}");
        }
    }
}

// --- The tray -------------------------------------------------------------

/// A piece of `role` from `app` as the collection keeps it.
fn kept(
    id: &str,
    text: &str,
    app: Option<&str>,
    role: Role,
) -> crate::context_collection::CollectedPiece {
    let json = serde_json::json!({
        "id": id,
        "text": text,
        "app_name": app,
        "taken_at_ms": 1_797_000_000_000_i64,
        "role": role,
    });
    serde_json::from_value(json).expect("a piece")
}

#[test]
fn the_tray_shows_both_numbers_beside_the_icon_or_in_the_tooltip_and_nothing_at_zero() {
    let strings = english();
    for platform in PLATFORMS {
        let empty = tray_count(&[], platform, &strings);
        assert_eq!(empty.title, None, "{platform:?}");
        assert_eq!(empty.tooltip, None, "{platform:?}");
        assert_eq!(empty.text.line, "Text: no pieces");
        assert_eq!(empty.context.line, "Context: no pieces");
        assert!(empty.text.pieces.is_empty() && empty.context.pieces.is_empty());
        assert!(!empty.can_remove && !empty.text.can_clear && !empty.context.can_clear);
    }
    // (text pieces, context pieces) → title on macOS and Linux, tooltip on
    // Windows.
    for (text, context) in [(2, 3), (0, 1), (1, 0), (12, 100)] {
        let mut pieces = Vec::new();
        for n in 0..text {
            pieces.push(kept(&format!("t{n}"), "abcd", Some("Mail"), Role::Text));
        }
        for n in 0..context {
            pieces.push(kept(&format!("c{n}"), "xy", Some("Safari"), Role::Context));
        }
        for platform in [KeyPlatform::Macos, KeyPlatform::Linux] {
            let shown = tray_count(&pieces, platform, &strings);
            assert_eq!(shown.title, Some(format!("{text} · {context}")));
            assert_eq!(shown.tooltip, None);
        }
        let windows = tray_count(&pieces, KeyPlatform::Windows, &strings);
        assert_eq!(windows.title, None);
        assert_eq!(
            windows.tooltip,
            Some(format!("Text: {text} · Context: {context}"))
        );
        assert_eq!(
            windows.text.line,
            if text == 0 {
                "Text: no pieces".to_string()
            } else {
                format!("Text: {text} · {} characters", text * 4)
            }
        );
        assert_eq!(
            windows.context.line,
            if context == 0 {
                "Context: no pieces".to_string()
            } else {
                format!("Context: {context} · {} characters", context * 2)
            }
        );
        assert_eq!(windows.text.can_clear, text > 0);
        assert_eq!(windows.context.can_clear, context > 0);
        assert!(windows.can_remove);
    }
}

/// `kept` as disabled text (`context_collection::disabled`).
fn disabled(id: &str, text: &str, app: Option<&str>) -> crate::context_collection::CollectedPiece {
    let mut piece = kept(id, text, app, Role::Text);
    piece.disabled = true;
    piece
}

/// Disabled text stays in the menu, in words that say so, a screen
/// reader's too; the numbers beside the icon count only what goes along
/// with the next dictation, and nothing shows there where nothing goes.
#[test]
fn the_tray_names_disabled_text_in_words_and_counts_only_what_goes_along() {
    let strings = english();
    let pieces = [
        disabled("t1", "abcd", Some("Mail")),
        kept("c1", "xy", Some("Safari"), Role::Context),
    ];
    let mac = tray_count(&pieces, KeyPlatform::Macos, &strings);
    assert_eq!(mac.title.as_deref(), Some("0 · 1"));
    assert_eq!(mac.text.line, "Text pieces disabled: 1 · 4 characters");
    assert_eq!(mac.text.pieces.len(), 1);
    assert_eq!(mac.text.pieces[0].label, "Text piece disabled: Mail · abcd");
    assert!(mac.text.can_clear && mac.can_remove);
    let windows = tray_count(&pieces, KeyPlatform::Windows, &strings);
    assert_eq!(windows.tooltip.as_deref(), Some("Text: 0 · Context: 1"));
    // Disabled text alone: nothing beside the icon, the menu still has it.
    for platform in PLATFORMS {
        let alone = tray_count(&pieces[..1], platform, &strings);
        assert_eq!(alone.title, None, "{platform:?}");
        assert_eq!(alone.tooltip, None, "{platform:?}");
        assert_eq!(alone.text.pieces.len(), 1);
        assert!(alone.can_remove && alone.text.can_clear);
    }
    // Beside new text (taken by a dictation while new text came): the line
    // counts the new, each disabled piece says it is.
    let mixed = [
        disabled("t1", "abcd", Some("Mail")),
        kept("t2", "efg", Some("Notes"), Role::Text),
    ];
    let shown = tray_count(&mixed, KeyPlatform::Linux, &strings);
    assert_eq!(shown.title.as_deref(), Some("1 · 0"));
    assert_eq!(shown.text.line, "Text: 1 · 3 characters");
    assert_eq!(
        shown.text.pieces[0].label,
        "Text piece disabled: Mail · abcd"
    );
    assert_eq!(shown.text.pieces[1].label, "Text: Notes · efg");
    // In German.
    let german = crate::tray_i18n::get_tray_translations(Some("de".to_string()));
    let de = tray_count(&pieces, KeyPlatform::Macos, &german);
    assert_eq!(
        de.text.pieces[0].label,
        "Textbaustein deaktiviert: Mail · abcd"
    );
    assert_eq!(de.text.line, "Textbausteine deaktiviert: 1 · 4 Zeichen");
}

#[test]
fn the_menu_lists_each_collections_pieces_with_their_beginning_and_the_rest_on_the_page() {
    let strings = english();
    let mut pieces = vec![
        kept(
            "t1",
            "Sehr geehrte Frau Varga,\n\n  vielen Dank für Ihre Nachricht vom Montag.",
            Some("Mail"),
            Role::Text,
        ),
        kept("c1", "kurz", None, Role::Context),
        kept(
            "t2",
            "cargo test -p danywhere-core",
            Some("Terminal"),
            Role::Text,
        ),
    ];
    for n in 0..12 {
        pieces.push(kept(
            &format!("c{}", n + 2),
            "Glossar",
            Some("Notes"),
            Role::Context,
        ));
    }
    let shown = tray_count(&pieces, KeyPlatform::Macos, &strings);
    let labels = |role: &super::tray::TrayRole| {
        role.pieces
            .iter()
            .map(|piece| (piece.id.clone(), piece.label.clone(), piece.first))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(&shown.text),
        vec![
            (
                "t1".to_string(),
                "Text: Mail · Sehr geehrte Frau Varga, vielen…".to_string(),
                true
            ),
            (
                "t2".to_string(),
                "Text: Terminal · cargo test -p danywhere-core".to_string(),
                false
            ),
        ]
    );
    assert_eq!(shown.text.more, None);
    assert_eq!(shown.context.pieces.len(), super::tray::MENU_PIECES);
    // Each line names its collection, which a screen reader says first.
    assert_eq!(shown.context.pieces[0].label, "Context: Unknown app · kurz");
    assert!(shown.context.pieces[0].first);
    assert!(!shown.context.pieces[1].first);
    assert_eq!(shown.context.more.as_deref(), Some("3 more …"));
    assert_eq!(shown.context.line, "Context: 13 · 88 characters");
    // The Debug output holds no beginning of a text.
    let debug = format!("{shown:?}");
    assert!(
        !debug.contains("geehrte") && !debug.contains("cargo"),
        "{debug}"
    );
}

#[test]
fn a_beginning_is_one_line_cut_at_its_length_and_says_where_it_goes_on() {
    use super::tray::{beginning, BEGINNING_CHARS};
    assert_eq!(beginning("kurz"), "kurz");
    assert_eq!(beginning("  zwei\n\tZeilen \r\n"), "zwei Zeilen");
    let exact = "a".repeat(BEGINNING_CHARS);
    assert_eq!(beginning(&exact), exact);
    let longer = format!("{exact}b");
    assert_eq!(beginning(&longer), format!("{exact}…"));
    // Characters, not bytes: no letter is cut in two.
    let umlauts = "ü".repeat(BEGINNING_CHARS + 5);
    assert_eq!(
        beginning(&umlauts),
        format!("{}…", "ü".repeat(BEGINNING_CHARS))
    );
    // A cut after a space leaves no space before "…".
    let spaced = format!("{} rest", "w".repeat(BEGINNING_CHARS - 1));
    assert_eq!(
        beginning(&spaced),
        format!("{}…", "w".repeat(BEGINNING_CHARS - 1))
    );
}

#[test]
fn after_a_restart_the_tray_has_the_number_at_once() {
    let file = MemFile::default();
    let (collection, _) = ContextCollection::load(Box::new(file.clone()));
    for n in 0..12 {
        collection
            .add(
                NewPiece {
                    text: format!("Stück {n}"),
                    ..NewPiece::default()
                },
                1_797_000_000_000 + n,
            )
            .unwrap();
    }
    drop(collection);
    let (again, _) = ContextCollection::load(Box::new(file));
    assert_eq!(
        tray_count(&again.pieces(), KeyPlatform::Macos, &english())
            .title
            .as_deref(),
        Some("0 · 12")
    );
}

// Linux's primary selection stays after a click elsewhere: the same text
// as the newest piece isn't added again, and the notice says so; another
// text, or the same one once the newest piece is another, is added.
#[test]
fn an_old_selection_is_not_added_twice_in_a_row() {
    let same = || selected("gleicher Text", Some("kitty"));
    let host = FakeHost::new().keeping_old_selections().answering(vec![
        same(),
        same(),
        selected("anderer Text", Some("kitty")),
        same(),
    ]);
    let notices: Vec<CollectedNotice> = (0..4).map(|_| press(ContextKey::Add, &host)).collect();
    assert_eq!(
        notices[1],
        CollectedNotice::NotTaken {
            reason: NotTaken::AlreadyAdded
        }
    );
    assert!(matches!(
        notices[0],
        CollectedNotice::Added { pieces: 1, .. }
    ));
    assert!(matches!(
        notices[2],
        CollectedNotice::Added { pieces: 2, .. }
    ));
    assert!(matches!(
        notices[3],
        CollectedNotice::Added { pieces: 3, .. }
    ));
    assert_eq!(
        host.texts(),
        vec!["gleicher Text", "anderer Text", "gleicher Text"]
    );
}

// Once the newest piece is removed, the same selection is added again.
#[test]
fn an_old_selection_comes_in_again_after_its_piece_was_removed() {
    let host = FakeHost::new()
        .keeping_old_selections()
        .answering(vec![selected("Notiz", None), selected("Notiz", None)]);
    press(ContextKey::Add, &host);
    press(ContextKey::RemoveNewest, &host);
    assert!(matches!(
        press(ContextKey::Add, &host),
        CollectedNotice::Added { pieces: 1, .. }
    ));
}

// A reader that asks the application in front (macOS) adds the same text
// twice, as before.
#[test]
fn a_reader_of_the_application_in_front_adds_the_same_text_twice() {
    let host = FakeHost::new().answering(vec![selected("Notiz", None), selected("Notiz", None)]);
    press(ContextKey::Add, &host);
    assert!(matches!(
        press(ContextKey::Add, &host),
        CollectedNotice::Added { pieces: 2, .. }
    ));
}

#[test]
fn a_desktop_without_a_primary_selection_has_its_own_reason() {
    let host =
        FakeHost::new().answering(vec![SelectionAnswer::None(NoSelection::NoPrimarySelection)]);
    assert_eq!(
        press(ContextKey::Add, &host),
        CollectedNotice::NotTaken {
            reason: NotTaken::NoPrimarySelection
        }
    );
}

// --- Two collections --------------------------------------------------------

#[test]
fn add_to_text_and_add_to_context_read_alike_and_say_where_the_piece_went() {
    let host = FakeHost::new().answering(vec![
        selected(&format!("Liebe Grüße {}", MARKERS[0]), Some("Mail")),
        selected("Absatz", Some("Pages")),
        selected("Noch ein Absatz", None),
    ]);
    assert_eq!(
        press(ContextKey::AddToText, &host),
        CollectedNotice::Added {
            app: Some("Mail".to_string()),
            chars: 24,
            pieces: 1,
            role: Role::Text,
        }
    );
    assert_eq!(
        press(ContextKey::Add, &host),
        CollectedNotice::Added {
            app: Some("Pages".to_string()),
            chars: 6,
            pieces: 1,
            role: Role::Context,
        }
    );
    assert_eq!(
        press(ContextKey::AddToText, &host),
        CollectedNotice::Added {
            app: None,
            chars: 15,
            pieces: 2,
            role: Role::Text,
        }
    );
    let collection = host.collection.as_ref().unwrap();
    let roles: Vec<(String, Role)> = collection
        .pieces()
        .into_iter()
        .map(|p| (p.text, p.role))
        .collect();
    assert_eq!(
        roles,
        vec![
            (format!("Liebe Grüße {}", MARKERS[0]), Role::Text),
            ("Absatz".to_string(), Role::Context),
            ("Noch ein Absatz".to_string(), Role::Text),
        ]
    );
    assert_eq!(host.reads.load(Ordering::SeqCst), 3);
    // The notices say it in the overlay, never the text.
    let shown = host.shown();
    assert_eq!(shown.len(), 3);
    let json = serde_json::to_string(&shown).unwrap();
    assert!(!json.contains(MARKERS[0]), "{json}");
    assert!(json.contains(r#""role":"text""#), "{json}");
    assert!(json.contains(r#""role":"context""#), "{json}");
}

#[test]
fn remove_last_piece_takes_the_newest_of_both_and_says_from_which() {
    let host = FakeHost::new().answering(vec![
        selected("Kontext", Some("Notes")),
        selected("Text", Some("Mail")),
    ]);
    press(ContextKey::Add, &host);
    press(ContextKey::AddToText, &host);
    host.shown();
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Removed {
            app: Some("Mail".to_string()),
            chars: 4,
            // None left in the text, which it came from.
            pieces: 0,
            role: Role::Text,
        }
    );
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Removed {
            app: Some("Notes".to_string()),
            chars: 7,
            pieces: 0,
            role: Role::Context,
        }
    );
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Empty
    );
}

#[test]
fn remove_all_counts_the_pieces_of_both() {
    let host = FakeHost::new().answering(vec![
        selected("Kontext", Some("Notes")),
        selected("Text", Some("Mail")),
    ]);
    press(ContextKey::Add, &host);
    press(ContextKey::AddToText, &host);
    assert_eq!(
        press(ContextKey::RemoveAll, &host),
        CollectedNotice::RemovedAll { pieces: 2 }
    );
    assert_eq!(host.texts(), Vec::<String>::new());
}

/// A host whose reads answer `answers`, each read holding on until the
/// test lets it go: what tells the test that a read began, and what lets
/// it go.
fn held_host(
    answers: Vec<SelectionAnswer>,
) -> (
    Arc<FakeHost>,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let (began, read_began) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let host = FakeHost::new().answering(answers);
    *host.read_began.lock().unwrap() = Some(began);
    *host.gate.lock().unwrap() = Some(released);
    (Arc::new(host), read_began, release)
}

#[test]
fn a_second_press_of_the_same_key_during_a_short_read_joins_it() {
    for key in [ContextKey::Add, ContextKey::AddToText] {
        // However short the read: the second press comes while it runs,
        // which the gate decides, not the machine's load.
        let (host, read_began, release) = held_host(vec![
            selected("Seite", Some("Chrome")),
            selected("Seite", Some("Chrome")),
        ]);
        let keys = ContextKeys::start(host.clone());
        keys.press(key);
        read_began
            .recv_timeout(Duration::from_secs(10))
            .expect("the read began");
        keys.press(key);
        release.send(()).unwrap();
        assert!(keys.flush(Duration::from_secs(10)));
        assert_eq!(host.texts(), ["Seite"], "{key:?}");
        assert_eq!(host.reads.load(Ordering::SeqCst), 1, "{key:?}");
        // Pressed at once, before the read even began: the same request.
        // The gate holds that read too, so both presses come before its end
        // whatever the load.
        let (release, released) = std::sync::mpsc::channel();
        *host.gate.lock().unwrap() = Some(released);
        keys.press(key);
        keys.press(key);
        read_began
            .recv_timeout(Duration::from_secs(10))
            .expect("the second read began");
        release.send(()).unwrap();
        assert!(keys.flush(Duration::from_secs(10)));
        assert_eq!(host.reads.load(Ordering::SeqCst), 2, "{key:?}");
    }
}

#[test]
fn the_other_adding_key_during_a_read_is_a_request_of_its_own() {
    let (host, read_began, release) = held_host(vec![
        selected("Seite", Some("Chrome")),
        selected("Seite", Some("Chrome")),
    ]);
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::Add);
    read_began
        .recv_timeout(Duration::from_secs(10))
        .expect("the read began");
    keys.press(ContextKey::AddToText);
    release.send(()).unwrap();
    assert!(keys.flush(Duration::from_secs(10)));
    assert_eq!(host.reads.load(Ordering::SeqCst), 2);
    let roles: Vec<Role> = host
        .collection
        .as_ref()
        .unwrap()
        .pieces()
        .into_iter()
        .map(|p| p.role)
        .collect();
    assert_eq!(roles, vec![Role::Context, Role::Text]);
}

#[test]
fn a_piece_is_taken_at_the_press_not_at_the_end_of_its_read() {
    // A browser that takes five seconds to give its selection.
    let mut host = FakeHost::new().answering(vec![selected("Seite", Some("Chrome"))]);
    host.read_advances_ms = 5_000;
    let host = Arc::new(host);
    let pressed_at = host.clock.load(Ordering::SeqCst);
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::AddToText);
    assert!(keys.flush(Duration::from_secs(10)));
    let pieces = host.collection.as_ref().unwrap().pieces();
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].taken_at_ms, pressed_at);
    // The same when a press runs without the thread.
    let mut host = FakeHost::new().answering(vec![selected("Absatz", Some("Pages"))]);
    host.read_advances_ms = 5_000;
    let pressed_at = host.clock.load(Ordering::SeqCst);
    press(ContextKey::AddToText, &host);
    assert_eq!(
        host.collection.as_ref().unwrap().pieces()[0].taken_at_ms,
        pressed_at
    );
}

#[test]
fn the_same_old_selection_is_compared_within_the_collection_the_key_fills() {
    // Linux: the primary selection may be an old one.
    let host = FakeHost::new().keeping_old_selections().answering(vec![
        selected("Seite", Some("Chrome")),
        selected("Seite", Some("Chrome")),
        selected("Seite", Some("Chrome")),
    ]);
    assert!(matches!(
        press(ContextKey::Add, &host),
        CollectedNotice::Added {
            role: Role::Context,
            ..
        }
    ));
    // Pressed "Add to Context" by mistake, then "Add to Text": it isn't in
    // the text yet.
    assert!(matches!(
        press(ContextKey::AddToText, &host),
        CollectedNotice::Added {
            role: Role::Text,
            pieces: 1,
            ..
        }
    ));
    // Again into the text: there already.
    assert_eq!(
        press(ContextKey::AddToText, &host),
        CollectedNotice::NotTaken {
            reason: NotTaken::AlreadyAdded
        }
    );
}

// --- "Add to Text" for a store from before --------------------------------

/// A store with the pieces' shortcuts but without "Add to Text".
fn store_before_add_to_text(change: impl FnOnce(&mut AppSettings)) -> serde_json::Value {
    store_before_add_to_text_of(crate::settings::get_default_settings(), change)
}

/// [`store_before_add_to_text`] made of `s`, a new installation's settings.
fn store_before_add_to_text_of(
    mut s: AppSettings,
    change: impl FnOnce(&mut AppSettings),
) -> serde_json::Value {
    crate::profiles::ensure_profiles(&mut s);
    s.bindings.remove(ADD_TEXT_BINDING);
    change(&mut s);
    let json = serde_json::to_value(&s).expect("serializes");
    assert!(json["bindings"].get(ADD_TEXT_BINDING).is_none());
    json
}

fn text_keys() -> String {
    factory_add_text_keys(KeyPlatform::current())
}

#[test]
fn a_store_from_before_gets_add_to_text_with_its_combination() {
    // On each system, where a selection can be read there and where not.
    for (platform, reads) in PLATFORMS.into_iter().flat_map(|p| [(p, true), (p, false)]) {
        let facts = SystemFacts {
            selection_on_request: Some(reads),
            ..facts_on(platform)
        };
        let new = crate::settings::get_default_settings_for(&facts);
        let stored = store_before_add_to_text_of(new, |_| {});
        let s = crate::settings::loaded_for(&facts, stored);
        let at = format!("{platform:?}, reads {reads}");
        let keys = |factory: String| if reads { factory } else { String::new() };
        let text_keys = keys(factory_add_text_keys(platform));
        let add_text = &s.bindings[ADD_TEXT_BINDING];
        assert_eq!(add_text.current_binding, text_keys, "{at}");
        assert_eq!(add_text.default_binding, text_keys, "{at}");
        // "Add to Context" keeps its keys.
        let add_keys = keys(factory_add_keys(platform));
        assert_eq!(s.bindings[ADD_BINDING].current_binding, add_keys, "{at}");
        for values in s
            .default_values
            .iter()
            .chain(s.profiles.iter().map(|p| &p.values))
        {
            assert!(!values.bindings.contains_key(ADD_TEXT_BINDING), "{at}");
        }
    }
}

#[test]
fn a_combination_the_person_uses_stays_theirs_and_add_to_text_gets_none() {
    // An app's shortcut on it.
    let stored = store_before_add_to_text(|s| {
        s.bindings
            .get_mut(COPY_LAST_BINDING)
            .unwrap()
            .current_binding = text_keys();
    });
    let s = crate::settings::load(&MemoryFile::holding(stored));
    assert_eq!(s.bindings[ADD_TEXT_BINDING].current_binding, "");
    assert_eq!(s.bindings[COPY_LAST_BINDING].current_binding, text_keys());
    // A profile's end shortcut on it.
    let stored = store_before_add_to_text(|s| {
        let mut values = crate::profiles::default_values(s);
        let mut end = values.end_keys[0].clone();
        end.id = "end_1795307930035".to_string();
        end.shortcut = text_keys();
        values.end_keys.push(end);
        let mut work = Profile::new(PROFILE, "Arbeit", values.clone());
        crate::profile_layers::own_where_different(
            &mut work,
            &crate::profiles::default_values(s),
            "end_keys",
        );
        s.profiles.push(work);
    });
    let s = crate::settings::load(&MemoryFile::holding(stored));
    assert_eq!(s.bindings[ADD_TEXT_BINDING].current_binding, "");
    let work = s.profiles.iter().find(|p| p.id == PROFILE).unwrap();
    assert!(work
        .values
        .end_keys
        .iter()
        .any(|end| end.shortcut == text_keys()));
}

#[test]
fn a_profile_that_starts_with_the_factory_keys_keeps_them_and_add_to_text_gets_none() {
    let stored = store_before_add_to_text(|s| {
        let defaults = crate::profiles::default_values(s);
        let mut values = defaults.clone();
        values.start_keys[0].shortcut = text_keys();
        let mut work = Profile::new(PROFILE, "Work", values);
        crate::profile_layers::own_where_different(&mut work, &defaults, "start_keys");
        s.profiles.push(work);
    });
    let s = crate::settings::load(&MemoryFile::holding(stored));
    assert_eq!(s.bindings[ADD_TEXT_BINDING].current_binding, "");
    let work = s.profiles.iter().find(|p| p.id == PROFILE).unwrap();
    assert_eq!(work.values.start_keys[0].shortcut, text_keys());
}

#[test]
fn a_combination_a_profile_gave_a_whole_app_shortcut_isnt_taken_by_add_to_text() {
    // From 0.10.1: the profile "Work" pastes the last dictation with the
    // keys "Add to Text" would get, the defaults with others.
    let stored = store_before_add_to_text(|s| {
        // As 0.10.1 kept it: in the defaults too, with the factory's keys.
        let factory_paste = s.bindings[crate::app_keys::PASTE_LAST_BINDING].clone();
        if let Some(defaults) = s.default_values.as_mut() {
            defaults.bindings.insert(
                crate::app_keys::PASTE_LAST_BINDING.to_string(),
                factory_paste,
            );
        }
        let defaults = crate::profiles::default_values(s);
        let mut values = defaults.clone();
        let mut paste = s.bindings[crate::app_keys::PASTE_LAST_BINDING].clone();
        paste.current_binding = text_keys();
        values
            .bindings
            .insert(crate::app_keys::PASTE_LAST_BINDING.to_string(), paste);
        let mut work = Profile::new(PROFILE, "Work", values);
        crate::profile_layers::own_where_different(&mut work, &defaults, "bindings");
        s.profiles.push(work);
    });
    let profile = stored["profiles"]
        .as_array()
        .and_then(|profiles| profiles.iter().find(|p| p["id"] == PROFILE))
        .expect("the profile is stored");
    assert_eq!(
        profile["values"]["bindings"][crate::app_keys::PASTE_LAST_BINDING]["current_binding"],
        text_keys(),
        "the store holds the profile's keys"
    );
    let s = crate::settings::load(&MemoryFile::holding(stored));
    // The shortcut of the whole app keeps the defaults' keys, and nobody
    // gets the profile's.
    assert_ne!(
        s.bindings[crate::app_keys::PASTE_LAST_BINDING].current_binding,
        text_keys()
    );
    assert_eq!(s.bindings[ADD_TEXT_BINDING].current_binding, "");
}

#[test]
fn add_to_text_comes_in_once() {
    let stored = store_before_add_to_text(|_| {});
    let mut s = crate::settings::load(&MemoryFile::holding(stored));
    s.bindings
        .get_mut(ADD_TEXT_BINDING)
        .unwrap()
        .current_binding = String::new();
    let again = serde_json::to_value(&s).unwrap();
    let s = crate::settings::load(&MemoryFile::holding(again));
    assert_eq!(s.bindings[ADD_TEXT_BINDING].current_binding, "");
}

#[test]
fn a_store_from_before_the_pieces_gets_both_adding_keys() {
    let stored = old_store(|_| {}, |_| {});
    assert_eq!(keys_after(&stored, ADD_BINDING), add_keys());
    assert_eq!(keys_after(&stored, ADD_TEXT_BINDING), text_keys());
}

#[test]
fn with_text_pieces_only_remove_all_and_the_tray_count_them() {
    let host = FakeHost::new().answering(vec![
        selected("Absatz eins", Some("Pages")),
        selected("Absatz zwei", Some("Pages")),
    ]);
    press(ContextKey::AddToText, &host);
    press(ContextKey::AddToText, &host);
    let count = tray_count(&host.pieces(), KeyPlatform::Macos, &english());
    assert_eq!(count.title.as_deref(), Some("2 · 0"));
    assert!(count.can_remove, "the menu's items can be chosen");
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Removed {
            app: Some("Pages".to_string()),
            chars: 11,
            pieces: 1,
            role: Role::Text,
        }
    );
    assert_eq!(
        press(ContextKey::RemoveAll, &host),
        CollectedNotice::RemovedAll { pieces: 1 }
    );
    assert_eq!(press(ContextKey::RemoveAll, &host), CollectedNotice::Empty);
    assert!(!tray_count(&host.pieces(), KeyPlatform::Macos, &english()).can_remove);
}

#[test]
fn clear_text_and_clear_context_each_empty_their_own_and_name_it() {
    let host = FakeHost::new().answering(vec![
        selected("Absatz eins", Some("Pages")),
        selected("Spezifikation", Some("Safari")),
        selected("Absatz zwei", Some("Pages")),
        selected("Thread", Some("Mail")),
    ]);
    press(ContextKey::AddToText, &host);
    press(ContextKey::Add, &host);
    press(ContextKey::AddToText, &host);
    press(ContextKey::Add, &host);
    host.shown();
    host.told();
    assert_eq!(tray_title(&host).as_deref(), Some("2 · 2"));

    assert_eq!(
        press(ContextKey::ClearText, &host),
        CollectedNotice::Cleared {
            role: Role::Text,
            pieces: 2
        }
    );
    assert_eq!(
        host.shown(),
        vec![CollectedNotice::Cleared {
            role: Role::Text,
            pieces: 2
        }]
    );
    assert_eq!(host.texts(), ["Spezifikation", "Thread"]);
    // The event carries both numbers: the context's stay.
    assert_eq!(host.told(), vec![(2, 19)]);
    assert_eq!(tray_title(&host).as_deref(), Some("0 · 2"));
    assert_eq!(
        press(ContextKey::ClearText, &host),
        CollectedNotice::RoleEmpty { role: Role::Text }
    );
    assert_eq!(host.told(), Vec::<(u32, u32)>::new());

    assert_eq!(
        press(ContextKey::ClearContext, &host),
        CollectedNotice::Cleared {
            role: Role::Context,
            pieces: 2
        }
    );
    assert_eq!(host.told(), vec![(0, 0)]);
    assert_eq!(tray_title(&host), None);
    assert_eq!(
        press(ContextKey::ClearContext, &host),
        CollectedNotice::RoleEmpty {
            role: Role::Context
        }
    );
}

#[test]
fn removing_the_newest_counts_what_is_left_in_its_own_collection() {
    let host = FakeHost::new().answering(vec![
        selected("c1", Some("Mail")),
        selected("c2", Some("Mail")),
        selected("t1", Some("Pages")),
        selected("c3", Some("Mail")),
    ]);
    press(ContextKey::Add, &host);
    press(ContextKey::Add, &host);
    press(ContextKey::AddToText, &host);
    press(ContextKey::Add, &host);
    // c3 goes: two context pieces are left, beside the text piece.
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Removed {
            app: Some("Mail".to_string()),
            chars: 2,
            pieces: 2,
            role: Role::Context,
        }
    );
    // t1 goes: the text is empty, although the context has two.
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Removed {
            app: Some("Pages".to_string()),
            chars: 2,
            pieces: 0,
            role: Role::Text,
        }
    );
}

/// Disables every text piece of `host`'s collection, as a dictation whose
/// result went in does (`context_collection::disabled`).
fn disable_text(host: &FakeHost) {
    let collection = host.collection.as_ref().unwrap();
    let taken = collection.take_at_end(false);
    collection
        .dictation_over(&taken.text, crate::context_collection::Outcome::Inserted)
        .unwrap();
}

/// Disabled text pieces are pieces for the keys that remove: "Remove All
/// Pieces" takes them too and counts them, "Remove Last Piece" counts them
/// among what is left of its role.
#[test]
fn the_removing_keys_count_and_take_disabled_text_pieces() {
    let host = FakeHost::new().answering(vec![
        selected("t1", Some("Pages")),
        selected("t2", Some("Pages")),
        selected("c1", Some("Mail")),
    ]);
    press(ContextKey::AddToText, &host);
    press(ContextKey::AddToText, &host);
    disable_text(&host);
    // t2 goes; t1 is left, disabled.
    assert_eq!(
        press(ContextKey::RemoveNewest, &host),
        CollectedNotice::Removed {
            app: Some("Pages".to_string()),
            chars: 2,
            pieces: 1,
            role: Role::Text,
        }
    );
    press(ContextKey::Add, &host);
    assert_eq!(
        press(ContextKey::RemoveAll, &host),
        CollectedNotice::RemovedAll { pieces: 2 }
    );
    assert!(host.pieces().is_empty());
    // With disabled text alone, too.
    let host = FakeHost::new().answering(vec![selected("t1", Some("Pages"))]);
    press(ContextKey::AddToText, &host);
    disable_text(&host);
    assert_eq!(
        press(ContextKey::RemoveAll, &host),
        CollectedNotice::RemovedAll { pieces: 1 }
    );
    assert!(host.pieces().is_empty());
}

/// The same text collected again while it lies there disabled is new text,
/// not one already added: it replaces the disabled one and goes along with
/// the next dictation.
#[test]
fn the_same_text_collected_again_while_it_lies_disabled_is_new_text() {
    let host = FakeHost::new().keeping_old_selections().answering(vec![
        selected("Seite", Some("Chrome")),
        selected("Seite", Some("Chrome")),
    ]);
    press(ContextKey::AddToText, &host);
    disable_text(&host);
    assert!(matches!(
        press(ContextKey::AddToText, &host),
        CollectedNotice::Added {
            role: Role::Text,
            pieces: 1,
            ..
        }
    ));
    let pieces = host.pieces();
    assert_eq!(pieces.len(), 1);
    assert!(!pieces[0].disabled);
}

#[test]
fn remove_all_with_keys_somebody_gave_it_still_clears_both() {
    let host = FakeHost::new().answering(vec![
        selected("t1", Some("Pages")),
        selected("c1", Some("Mail")),
    ]);
    press(ContextKey::AddToText, &host);
    press(ContextKey::Add, &host);
    assert_eq!(
        press(ContextKey::RemoveAll, &host),
        CollectedNotice::RemovedAll { pieces: 2 }
    );
    assert!(host.texts().is_empty());
}

#[test]
fn a_store_from_before_gets_clear_text_and_clear_context_once_without_keys() {
    // A store with "Remove All Pieces" on keys of the person's.
    let stored = old_store(
        |values| {
            values.bindings.insert(
                REMOVE_ALL_BINDING.to_string(),
                binding(REMOVE_ALL_BINDING, "Remove All Pieces", "", ""),
            );
        },
        |_| {},
    );
    let mut s = read(stored);
    assert_eq!(keys_in(&s, CLEAR_TEXT_BINDING), all(""));
    assert_eq!(keys_in(&s, CLEAR_CONTEXT_BINDING), all(""));
    assert_eq!(s.bindings[CLEAR_TEXT_BINDING].name, "Clear Text");
    // Keys given to it afterwards stay at the next start, and so do the
    // keys somebody gave "Remove All Pieces".
    s.bindings
        .get_mut(CLEAR_TEXT_BINDING)
        .unwrap()
        .current_binding = "ctrl+alt+t".to_string();
    s.bindings
        .get_mut(REMOVE_ALL_BINDING)
        .unwrap()
        .current_binding = "ctrl+alt+r".to_string();
    assert!(!migrate_clear_keys(&mut s, KeyPlatform::Macos));
    assert_eq!(s.bindings[CLEAR_TEXT_BINDING].current_binding, "ctrl+alt+t");
    assert_eq!(s.bindings[REMOVE_ALL_BINDING].current_binding, "ctrl+alt+r");
    let again = read(serde_json::to_value(&s).unwrap());
    assert_eq!(keys_in(&again, CLEAR_TEXT_BINDING), all("ctrl+alt+t"));
    assert_eq!(keys_in(&again, REMOVE_ALL_BINDING), all("ctrl+alt+r"));
    assert_eq!(keys_in(&again, CLEAR_CONTEXT_BINDING), all(""));
}

#[test]
fn a_text_from_the_clipboard_is_added_and_said_to_come_from_there() {
    let copied = format!("{} copied", MARKERS[0]);
    let from_clipboard = |text: &str| {
        SelectionAnswer::FromClipboard(NewPiece {
            text: text.to_string(),
            app_name: None,
            app_id: None,
            window_title: None,
        })
    };
    let host = FakeHost::new().answering(vec![from_clipboard(&copied), from_clipboard("Absatz")]);
    let notice = press(ContextKey::Add, &host);
    assert_eq!(
        notice,
        CollectedNotice::AddedFromClipboard {
            chars: copied.chars().count() as u32,
            pieces: 1,
            role: Role::Context,
        }
    );
    assert_eq!(host.shown(), vec![notice]);
    // "Add to Text" takes it the same way, into its own collection.
    assert_eq!(
        press(ContextKey::AddToText, &host),
        CollectedNotice::AddedFromClipboard {
            chars: 6,
            pieces: 1,
            role: Role::Text,
        }
    );
    assert_eq!(host.texts(), [copied, "Absatz".to_string()]);
    // White space only from the clipboard is nothing.
    *host.answers.lock().unwrap() = vec![from_clipboard(" \n")];
    assert_eq!(
        press(ContextKey::Add, &host),
        CollectedNotice::NotTaken {
            reason: NotTaken::NothingSelected
        }
    );
}

mod at_work;
mod pressed_in;
mod systems;
mod text_keys;

#[test]
fn from_0_10_1_a_profiles_whole_app_shortcut_on_the_text_keys_keeps_them_from_add_to_text() {
    // A store of 0.10.1, without "Add to Context" yet: "Arbeit" pastes the
    // last dictation with the keys "Add to Text" would get, the defaults
    // with the factory's.
    let stored = old_store(
        |_| {},
        |work| {
            work.bindings
                .get_mut(crate::app_keys::PASTE_LAST_BINDING)
                .expect("paste last")
                .current_binding = text_keys();
        },
    );
    let s = read(stored);
    assert_eq!(keys_in(&s, ADD_TEXT_BINDING), "");
    assert_ne!(
        keys_in(&s, crate::app_keys::PASTE_LAST_BINDING),
        text_keys()
    );
}
