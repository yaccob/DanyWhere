//! A key held longer than what it set off takes, with Tauri's shortcuts: from
//! its press to its release it is one press, whatever is registered and
//! unregistered meanwhile, and the application in front sees nothing of it.
//! Tauri's library, the person's keyboard and that application are played
//! here, and it is registered with as `tauri_impl` does.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Instant;

use danywhere_core::append_text::AppendKey;
use danywhere_core::key_combo::keys_here::KeysHere;
use danywhere_core::key_combo::{Hotkey, Key};
use danywhere_core::main_key::{KeyState, MainKeyReleases, Release, Reported};
use danywhere_core::own_keys::{
    heard_by, held_down, FrontWindow, Going, KeySender, OwnKeys, Pace, Reach, StepAside,
};

use super::*;
use crate::shortcut::backend::fake::binding;
use crate::shortcut::tauri_impl::unregistering;

const END: (&str, &str) = ("end_key:send", "f9");
const START: (&str, &str) = ("start_key:start", "f9");

/// Whose library hears the keys.
#[derive(Debug, Clone, Copy, PartialEq)]
enum System {
    /// A key of a shortcut takes the whole keyboard until it goes up, also
    /// once its shortcut is unregistered: no key reaches the application
    /// meanwhile, DanyWhere's neither. A repeat is a press like the first.
    X11,
    /// A key of a shortcut unregistered goes to the application from its next
    /// repeat on. Whether a repeat sets off a shortcut registered while the
    /// key was down Windows doesn't say; here it does. macOS goes this way.
    Windows,
}

const SYSTEMS: [System; 2] = [System::X11, System::Windows];

#[derive(Default)]
struct Library {
    /// The combinations registered, each with whether its press was reported.
    registered: Vec<(String, bool)>,
    /// The key that has the keyboard (X11).
    grabbed_by: Option<String>,
    /// What the application in front saw go down.
    app: Vec<String>,
}

impl Library {
    /// A press of `keys` on its way to the shortcuts: whether it is reported.
    fn reports_press(&mut self, keys: &str) -> bool {
        let one = self.registered.iter_mut().find(|(one, _)| one == keys);
        one.is_some_and(|(_, pressed)| !std::mem::replace(pressed, true))
    }
}

/// The keys the person holds, as the system reads them.
#[derive(Clone, Default)]
struct Held(Arc<Mutex<Vec<Key>>>);

impl KeyState for Held {
    fn down(&self, key: Key) -> Option<bool> {
        Some(self.0.lock().unwrap().contains(&key))
    }
}

fn main_key(keys: &str) -> Key {
    keys.parse::<Hotkey>().unwrap().key.unwrap()
}

#[derive(Clone)]
struct Desk {
    system: System,
    held: Held,
    library: Arc<Mutex<Library>>,
    releases: MainKeyReleases,
    /// The edges the coordinator was told of.
    told: Arc<Mutex<Vec<(String, bool)>>>,
}

impl Desk {
    fn new(system: System) -> Self {
        let held = Held::default();
        let keys: Arc<dyn KeyState> = Arc::new(held.clone());
        Self {
            system,
            held,
            library: Arc::default(),
            releases: MainKeyReleases::by_hand(Some(keys)).reported(Reported::WithItsMainKey),
            told: Arc::default(),
        }
    }

    fn tells(&self, keys: &str) -> Release {
        let (told, keys) = (self.told.clone(), keys.to_string());
        Box::new(move |_| told.lock().unwrap().push((keys, false)))
    }

    /// `keys` go down, or repeat, by the hand of `whose`.
    fn goes_down(&self, whose: &str, keys: &str) {
        let reported = {
            let mut library = self.library.lock().unwrap();
            let ours = library.registered.iter().any(|(one, _)| one == keys);
            if ours && self.system == System::X11 && library.grabbed_by.is_none() {
                library.grabbed_by = Some(keys.to_string());
            }
            if ours || library.grabbed_by.is_some() {
                library.reports_press(keys)
            } else {
                library.app.push(format!("{whose} {keys}"));
                false
            }
        };
        // As the shortcut handler (`handler::handle_shortcut_event`).
        let at = Instant::now();
        if reported && self.releases.pressed(keys, at, self.tells(keys)) {
            self.told.lock().unwrap().push((keys.to_string(), true));
        }
    }

    fn person_presses(&self, keys: &str) {
        self.held.0.lock().unwrap().push(main_key(keys));
        self.goes_down("the person's", keys);
    }

    fn person_repeats(&self, keys: &str) {
        self.goes_down("the person's", keys);
    }

    fn person_lets_go(&self, keys: &str) {
        let key = main_key(keys);
        self.held.0.lock().unwrap().retain(|held| *held != key);
        let reported = {
            let mut library = self.library.lock().unwrap();
            if library.grabbed_by.as_deref() == Some(keys) {
                library.grabbed_by = None;
            }
            let one = library.registered.iter_mut().find(|(one, _)| one == keys);
            one.is_some_and(|(_, pressed)| std::mem::take(pressed))
        };
        if reported {
            self.releases
                .released(keys, Instant::now(), self.tells(keys));
        }
        self.releases.look(Instant::now());
    }

    fn told(&self) -> Vec<(String, bool)> {
        self.told.lock().unwrap().clone()
    }

    fn app(&self) -> Vec<String> {
        self.library.lock().unwrap().app.clone()
    }

    fn registered(&self) -> Vec<String> {
        let library = self.library.lock().unwrap();
        library.registered.iter().map(|one| one.0.clone()).collect()
    }
}

impl ShortcutBackend for Desk {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::Tauri
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.releases.registers(&binding.current_binding);
        let keys = binding.current_binding.clone();
        self.library.lock().unwrap().registered.push((keys, false));
        Ok(())
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        let keys = &binding.current_binding;
        unregistering(Some(&self.releases), keys, || {
            let mut library = self.library.lock().unwrap();
            library.registered.retain(|(one, _)| one != keys);
            Ok(())
        })
    }
}

/// The app at that desk: its table of shortcuts, and the person who holds F9.
struct App {
    desk: Desk,
    following: Following,
    wanted: Vec<(&'static str, &'static str)>,
    /// How many repeats the person holds F9 for yet.
    repeats: usize,
}

impl App {
    fn new(system: System, wanted: &[(&'static str, &'static str)]) -> Self {
        let mut app = Self {
            desk: Desk::new(system),
            following: Following::new(),
            wanted: wanted.to_vec(),
            repeats: 0,
        };
        app.follow();
        app
    }

    /// What is wanted changes, as a recording's end or a state changes it.
    fn wants(&mut self, wanted: &[(&'static str, &'static str)]) {
        self.wanted = wanted.to_vec();
        self.follow();
    }

    /// A pass, with the keys down as the coordinator was told.
    fn follow(&mut self) {
        let mut held: Vec<String> = Vec::new();
        for (keys, down) in self.desk.told() {
            held.retain(|one| *one != keys);
            held.extend(down.then_some(keys));
        }
        let set = self.wanted.iter().map(|(id, keys)| binding(id, keys));
        let wanted = set.map(|one| (one.id.clone(), one)).collect();
        self.following.sync(&self.desk, || Target {
            wanted,
            how: Default::default(),
            frozen: Vec::new(),
            held,
            label: "the active profile".to_string(),
        });
    }

    fn person_holds_f9_for(&mut self, repeats: usize) {
        self.repeats = repeats;
        self.desk.person_presses("f9");
    }

    /// F9 repeats once more, or goes up after the last repeat.
    fn time_passes(&mut self) {
        match self.repeats {
            0 => return,
            1 => self.desk.person_lets_go("f9"),
            _ => self.desk.person_repeats("f9"),
        }
        self.repeats -= 1;
        self.follow();
    }

    /// DanyWhere presses F9 in the application in front, which was there as
    /// its text went in.
    fn presses_f9(&mut self) {
        let desk = RefCell::new(self);
        let (mut sender, mut aside) = (AtDesk(&desk), AtDesk(&desk));
        let sent = OwnKeys::new().send(&[f9()], chat(), &mut sender, &mut aside, Pace::WORKER);
        assert_eq!(sent, Ok(()));
        while desk.borrow().repeats > 0 {
            desk.borrow_mut().time_passes();
        }
    }
}

fn f9() -> AppendKey {
    AppendKey::sent_as("f9", KeyPlatform::Linux, false).expect("a key")
}

fn chat() -> Option<FrontWindow> {
    Some(FrontWindow::named("chat"))
}

struct AtDesk<'d, 'a>(&'d RefCell<&'a mut App>);

impl KeySender for AtDesk<'_, '_> {
    fn reach(&mut self) -> Reach {
        Reach::Taken
    }
    fn keys_here(&mut self) -> KeysHere {
        KeysHere::by_place(KeyPlatform::Linux)
    }
    fn front_window(&mut self) -> Option<FrontWindow> {
        chat()
    }
    fn can_mark(&mut self) -> bool {
        false
    }
    fn press(&mut self, _key: AppendKey, _marked: bool) -> Result<(), String> {
        self.0.borrow().desk.goes_down("DanyWhere's", "f9");
        Ok(())
    }
    fn modifiers_held(&mut self) -> bool {
        false
    }
    fn held_modifiers_join(&mut self) -> bool {
        true
    }
    fn pause(&mut self, _time: Duration) {
        self.0.borrow_mut().time_passes();
    }
}

impl StepAside for AtDesk<'_, '_> {
    fn held(&mut self, going: Going) -> bool {
        let app = self.0.borrow();
        let here = match app.desk.system {
            System::X11 => KeysHere::new(KeyPlatform::Linux, KeyboardImplementation::Tauri, None),
            System::Windows => KeysHere::by_place(KeyPlatform::Windows),
        };
        held_down(&app.desk.releases, going, &here, || false)
    }
    fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
        let here = self.keys_here();
        let mut app = self.0.borrow_mut();
        let desk = app.desk.clone();
        let hears = |one: &ShortcutBinding| heard_by(&one.current_binding, key, &here);
        app.following.take_off(&desk, hears)
    }
    fn put_back(&mut self) {
        let mut app = self.0.borrow_mut();
        app.following.put_back();
        app.follow();
    }
}

fn down_and_up() -> Vec<(String, bool)> {
    vec![("f9".to_string(), true), ("f9".to_string(), false)]
}

/// F9 ends the recording, and the workflow then presses F9. The person holds
/// it past the text: the application gets DanyWhere's F9, no repeat, and the
/// workflow hears of the release.
#[test]
fn a_key_held_longer_than_the_text_takes_is_one_press_and_ours_arrives() {
    for system in SYSTEMS {
        for repeats in [1, 2, 200] {
            let mut app = App::new(system, &[END]);
            app.person_holds_f9_for(repeats);
            app.wants(&[]);
            app.presses_f9();
            let desk = &app.desk;
            assert_eq!(desk.app(), ["DanyWhere's f9"], "{system:?}, {repeats}");
            assert_eq!(desk.told(), down_and_up(), "{system:?}, {repeats}");
            assert_eq!(desk.registered(), [""; 0], "{system:?}, {repeats}");
        }
    }
}

/// The same where F9 starts the next recording at rest, too.
#[test]
fn a_key_held_past_the_end_starts_nothing_where_it_is_a_start_too() {
    for system in SYSTEMS {
        let mut app = App::new(system, &[END]);
        app.person_holds_f9_for(20);
        app.wants(&[START]);
        app.presses_f9();
        assert_eq!(app.desk.app(), ["DanyWhere's f9"], "{system:?}");
        assert_eq!(app.desk.told(), down_and_up(), "{system:?}");

        app.person_holds_f9_for(1);
        let started = Some(&("f9".to_string(), true));
        assert_eq!(
            app.desk.told().last(),
            started,
            "{system:?}: the next press"
        );
    }
}

/// F9 starts nothing while another recording runs, so it isn't registered; the
/// person holds it past that recording's end.
#[test]
fn a_key_held_into_the_moment_it_becomes_a_start_starts_nothing() {
    for system in SYSTEMS {
        let mut app = App::new(system, &[]);
        app.person_holds_f9_for(20);
        app.time_passes();
        let before = app.desk.app();
        app.wants(&[START]);
        while app.repeats > 0 {
            app.time_passes();
        }
        assert_eq!(app.desk.told(), [], "{system:?}: nobody pressed a start");
        assert_eq!(app.desk.app(), before, "{system:?}: no repeat goes on");

        app.person_holds_f9_for(1);
        app.time_passes();
        assert_eq!(app.desk.told(), down_and_up(), "{system:?}: the next press");
    }
}

/// Every shortcut goes while F9 is down (the settings record a shortcut) and
/// comes back before it is up.
#[test]
fn a_key_held_while_its_shortcut_goes_and_comes_back_ends_once() {
    for system in SYSTEMS {
        let mut app = App::new(system, &[START]);
        app.person_holds_f9_for(20);
        let desk = app.desk.clone();
        app.following.suspend(&desk);
        app.following.resume();
        app.follow();
        while app.repeats > 0 {
            app.time_passes();
        }
        assert_eq!(app.desk.told(), down_and_up(), "{system:?}");
        assert_eq!(app.desk.app(), [""; 0], "{system:?}");
    }
}

/// It goes and stays away: its release comes all the same.
#[test]
fn a_key_held_while_its_shortcut_goes_for_good_ends_with_its_release() {
    for system in SYSTEMS {
        let mut app = App::new(system, &[START]);
        app.person_holds_f9_for(2);
        let desk = app.desk.clone();
        app.following.suspend(&desk);
        while app.repeats > 0 {
            app.time_passes();
        }
        assert_eq!(app.desk.told(), down_and_up(), "{system:?}");
    }
}
