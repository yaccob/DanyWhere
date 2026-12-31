//! The releases held back until their main key goes up, against a fake
//! keyboard.

use super::*;
use std::collections::HashSet;
use std::sync::mpsc;

/// The keys down on a fake keyboard; `None` for a key it can't read.
#[derive(Default)]
struct FakeKeys {
    down: Mutex<HashSet<Key>>,
    unreadable: Mutex<HashSet<Key>>,
    /// How often a key was read.
    reads: std::sync::atomic::AtomicUsize,
}

impl FakeKeys {
    fn press(&self, key: Key) {
        self.down.lock().unwrap().insert(key);
    }
    fn lift(&self, key: Key) {
        self.down.lock().unwrap().remove(&key);
    }
    fn lose(&self, key: Key) {
        self.unreadable.lock().unwrap().insert(key);
    }
    fn reads(&self) -> usize {
        self.reads.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl KeyState for FakeKeys {
    fn down(&self, key: Key) -> Option<bool> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.unreadable.lock().unwrap().contains(&key) {
            return None;
        }
        Some(self.down.lock().unwrap().contains(&key))
    }
}

/// A gate over `keys`, looked after by hand.
fn gate(keys: &Arc<FakeKeys>) -> MainKeyReleases {
    let keys: Arc<dyn KeyState> = keys.clone();
    MainKeyReleases::by_hand(Some(keys))
}

/// A release of `name` that tells `tx` the moment it counts at.
fn telling(tx: &mpsc::Sender<(String, Instant)>, name: &str) -> Release {
    let (tx, name) = (tx.clone(), name.to_string());
    Box::new(move |at| {
        let _ = tx.send((name, at));
    })
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn arrived(rx: &mpsc::Receiver<(String, Instant)>) -> Vec<(String, Instant)> {
    rx.try_iter().collect()
}

#[test]
fn a_release_while_the_main_key_is_down_waits_for_it_and_counts_from_then() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Return);
    gate.released("ctrl+return", t0, telling(&tx, "ctrl+return"));
    assert!(arrived(&rx).is_empty(), "↩ is still down");
    assert!(gate.look(t0 + ms(100)), "it still waits");
    assert!(arrived(&rx).is_empty());
    keys.lift(Key::Return);
    assert!(!gate.look(t0 + ms(400)));
    assert_eq!(
        arrived(&rx),
        vec![("ctrl+return".to_string(), t0 + ms(400))]
    );
}

#[test]
fn a_release_with_the_main_key_up_goes_at_once_with_its_own_moment() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    gate.released("ctrl+return", t0, telling(&tx, "ctrl+return"));
    assert_eq!(arrived(&rx), vec![("ctrl+return".to_string(), t0)]);
    assert!(!gate.look(t0 + ms(10)));
}

#[test]
fn where_nothing_can_be_read_a_release_goes_at_once() {
    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();
    // No reader on this system.
    let none = MainKeyReleases::by_hand(None);
    none.released("ctrl+return", t0, telling(&tx, "none"));
    // A key this system has no code for, or a keyboard it can't open.
    let keys = Arc::new(FakeKeys::default());
    keys.press(Key::Return);
    keys.lose(Key::Return);
    let unread = gate(&keys);
    unread.released("ctrl+return", t0, telling(&tx, "unread"));
    // A name that isn't a combination.
    unread.released("not a key+", t0, telling(&tx, "unparsed"));
    assert_eq!(
        arrived(&rx),
        vec![
            ("none".to_string(), t0),
            ("unread".to_string(), t0),
            ("unparsed".to_string(), t0)
        ]
    );
}

#[test]
fn a_combination_of_modifiers_only_ends_with_its_report_as_before() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Space);
    gate.released("ctrl+shift", t0, telling(&tx, "ctrl+shift"));
    assert_eq!(arrived(&rx), vec![("ctrl+shift".to_string(), t0)]);
}

#[test]
fn a_key_that_can_no_longer_be_read_lets_its_release_go() {
    // The keyboard unplugged, the device gone: nothing keeps the hold on.
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Space);
    gate.released("ctrl+space", t0, telling(&tx, "ctrl+space"));
    assert!(gate.look(t0 + ms(50)));
    keys.lose(Key::Space);
    assert!(!gate.look(t0 + ms(60)));
    assert_eq!(arrived(&rx), vec![("ctrl+space".to_string(), t0 + ms(60))]);
}

#[test]
fn a_main_key_held_long_keeps_its_release_back_as_long() {
    // ⌃ up, Space held on to talk for ten minutes: the recording goes on.
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Space);
    gate.released("ctrl+space", t0, telling(&tx, "ctrl+space"));
    assert!(gate.look(t0 + Duration::from_secs(600)));
    assert!(arrived(&rx).is_empty());
    keys.lift(Key::Space);
    assert!(!gate.look(t0 + Duration::from_secs(601)));
    assert_eq!(
        arrived(&rx),
        vec![("ctrl+space".to_string(), t0 + Duration::from_secs(601))]
    );
}

#[test]
fn a_press_again_while_the_main_key_stayed_down_goes_nowhere_nor_does_its_release() {
    // ⌃ up, ⌃ down again, ↩'s auto-repeat matched as ⌃↩ once more, ↩ up.
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Return);
    gate.released("ctrl+return", t0, telling(&tx, "first"));
    assert!(!gate.pressed(
        "ctrl+return",
        t0 + ms(200),
        telling(&tx, "ctrl+return pressed")
    ));
    keys.lift(Key::Return);
    gate.released("ctrl+return", t0 + ms(400), telling(&tx, "repeat's"));
    gate.look(t0 + ms(405));
    assert_eq!(arrived(&rx), vec![("first".to_string(), t0 + ms(405))]);
    assert!(!gate.look(t0 + ms(1000)));
    assert!(arrived(&rx).is_empty());
}

#[test]
fn a_press_of_another_combination_on_the_held_main_key_goes_nowhere() {
    // ⌃⇥ held, ⌃ up: ⇥'s repeat matches `tab` alone.
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Tab);
    gate.released("ctrl+tab", t0, telling(&tx, "ctrl+tab"));
    assert!(!gate.pressed("tab", t0 + ms(100), telling(&tx, "tab pressed")));
    // The backend reports `tab` up before the look sees ⇥ up.
    keys.lift(Key::Tab);
    gate.released("tab", t0 + ms(300), telling(&tx, "tab"));
    gate.look(t0 + ms(305));
    assert_eq!(arrived(&rx), vec![("ctrl+tab".to_string(), t0 + ms(305))]);
}

#[test]
fn a_press_after_the_main_key_went_up_hands_the_release_on_first() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Space);
    gate.released("ctrl+space", t0, telling(&tx, "ctrl+space"));
    keys.lift(Key::Space);
    // Up and down again before a look: a new press, after the release.
    assert!(gate.pressed(
        "ctrl+space",
        t0 + ms(300),
        telling(&tx, "ctrl+space pressed")
    ));
    assert_eq!(arrived(&rx), vec![("ctrl+space".to_string(), t0 + ms(300))]);
}

#[test]
fn a_release_reported_twice_goes_once() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Return);
    gate.released("ctrl+return", t0, telling(&tx, "one"));
    gate.released("ctrl+return", t0 + ms(50), telling(&tx, "two"));
    keys.lift(Key::Return);
    gate.look(t0 + ms(100));
    assert_eq!(arrived(&rx), vec![("one".to_string(), t0 + ms(100))]);
}

#[test]
fn a_release_never_reported_for_a_press_that_went_nowhere_is_forgotten() {
    // The binding was unregistered before its release came: the next
    // press and release of it are the person's.
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Tab);
    gate.released("ctrl+tab", t0, telling(&tx, "ctrl+tab"));
    assert!(!gate.pressed("tab", t0 + ms(100), telling(&tx, "tab pressed")));
    keys.lift(Key::Tab);
    gate.look(t0 + ms(200));
    assert!(!gate.look(t0 + ms(800)));
    let _ = arrived(&rx);
    assert!(gate.pressed("tab", t0 + ms(2000), telling(&tx, "tab pressed")));
    gate.released("tab", t0 + ms(2500), telling(&tx, "tab"));
    assert_eq!(arrived(&rx), vec![("tab".to_string(), t0 + ms(2500))]);
}

#[test]
fn a_press_of_another_key_goes_on_while_a_release_waits() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Space);
    gate.released("ctrl+space", t0, telling(&tx, "ctrl+space"));
    keys.press(Key::Escape);
    assert!(gate.pressed("escape", t0 + ms(100), telling(&tx, "escape pressed")));
    assert!(arrived(&rx).is_empty());
}

#[test]
fn the_thread_hands_a_release_on_once_its_main_key_went_up() {
    let keys = Arc::new(FakeKeys::default());
    let reader: Arc<dyn KeyState> = keys.clone();
    let gate = MainKeyReleases::new(Some(reader));
    let (tx, rx) = mpsc::channel();
    keys.press(Key::Return);
    let reported = Instant::now();
    gate.released("ctrl+return", reported, telling(&tx, "ctrl+return"));
    assert!(rx.recv_timeout(ms(100)).is_err(), "↩ is still down");
    let lifted = Instant::now();
    keys.lift(Key::Return);
    let (name, at) = rx.recv_timeout(Duration::from_secs(5)).expect("handed on");
    assert_eq!(name, "ctrl+return");
    assert!(at >= lifted, "it counts from when ↩ was seen up");
}

/// A keyboard whose first read on a thread other than the test's waits
/// until the test lifted the key, and then reads it: the gate's thread is
/// held up inside its read, as a busy machine may hold it.
struct HeldUpKeys {
    keys: FakeKeys,
    test: std::thread::ThreadId,
    /// Tells the test that a read is held up and waits for the lift.
    reading: Mutex<Option<mpsc::Sender<()>>>,
    lifted: Mutex<Option<mpsc::Receiver<()>>>,
}

impl KeyState for HeldUpKeys {
    fn down(&self, key: Key) -> Option<bool> {
        let reading = if std::thread::current().id() == self.test {
            None
        } else {
            self.reading.lock().unwrap().take()
        };
        if let Some(reading) = reading {
            reading.send(()).unwrap();
            let lifted = self.lifted.lock().unwrap().take().unwrap();
            lifted.recv().unwrap();
        }
        self.keys.down(key)
    }
}

#[test]
fn a_release_the_thread_hands_on_counts_from_after_the_read_that_saw_its_key_up() {
    // The thread looks every 50 ms. A look that is held up while it reads
    // the key (a busy machine) reads it up only after the key went up, and
    // the release counts from then, never from a moment the key was down.
    let (reading_tx, reading) = mpsc::channel();
    let (lifted, lifted_rx) = mpsc::channel();
    let keys = Arc::new(HeldUpKeys {
        keys: FakeKeys::default(),
        test: std::thread::current().id(),
        reading: Mutex::new(Some(reading_tx)),
        lifted: Mutex::new(Some(lifted_rx)),
    });
    let reader: Arc<dyn KeyState> = keys.clone();
    let gate = MainKeyReleases::new(Some(reader));
    let (tx, rx) = mpsc::channel();
    keys.keys.press(Key::Return);
    gate.released("ctrl+return", Instant::now(), telling(&tx, "ctrl+return"));
    reading
        .recv_timeout(Duration::from_secs(5))
        .expect("the thread reads ↩");
    let up = Instant::now();
    keys.keys.lift(Key::Return);
    lifted.send(()).unwrap();
    let (name, at) = rx.recv_timeout(Duration::from_secs(5)).expect("handed on");
    assert_eq!(name, "ctrl+return");
    assert!(
        at >= up,
        "it counts from after the read that saw ↩ up, {:?} too early",
        up.saturating_duration_since(at)
    );
}

#[test]
fn the_combination_as_danywhere_stores_it_waits_for_its_main_key() {
    // Tauri's shortcuts are handed over as DanyWhere stores them: the core
    // reads that spelling, never Tauri's own (`control+KeyD`, `Digit1`,
    // `ArrowUp`), whose release would go at once.
    let cases = [
        ("ctrl+d", Key::D),
        ("ctrl+1", Key::Num1),
        ("ctrl+up", Key::UpArrow),
        ("ctrl+backspace", Key::Delete),
        ("ctrl+return", Key::Return),
    ];
    for (combination, main) in cases {
        let keys = Arc::new(FakeKeys::default());
        let gate = gate(&keys);
        let (tx, rx) = mpsc::channel();
        let t0 = Instant::now();
        keys.press(main);
        gate.released(combination, t0, telling(&tx, combination));
        assert!(arrived(&rx).is_empty(), "{combination} waits for {main:?}");
        keys.lift(main);
        gate.look(t0 + ms(50));
        assert_eq!(arrived(&rx).len(), 1, "{combination}");
    }
    for tauri_spelling in ["control+KeyD", "control+Digit1", "control+ArrowUp"] {
        assert!(
            tauri_spelling.parse::<Hotkey>().is_err(),
            "{tauri_spelling} would be read"
        );
    }
}

#[test]
fn a_look_reads_no_key_once_no_release_waits_for_one() {
    // ⌃⇥ held, ⌃ up, ⇥'s repeat went nowhere, ⇥ up: what is left is a
    // release expected from the backend, which needs no key read.
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Tab);
    gate.released("ctrl+tab", t0, telling(&tx, "ctrl+tab"));
    assert!(!gate.pressed("tab", t0 + ms(100), telling(&tx, "tab pressed")));
    keys.lift(Key::Tab);
    assert!(!gate.look(t0 + ms(150)), "nothing waits for a main key");
    assert_eq!(arrived(&rx).len(), 1);
    let before = keys.reads();
    assert!(!gate.look(t0 + ms(200)));
    assert!(!gate.look(t0 + ms(250)));
    assert_eq!(keys.reads(), before, "no key read");
    // The swallowed release goes nowhere: nothing holds ⇥ any more.
    gate.released("tab", t0 + ms(300), telling(&tx, "tab"));
    assert!(arrived(&rx).is_empty());
}

#[test]
fn the_thread_looks_every_fifty_milliseconds_and_stops_with_the_release() {
    let keys = Arc::new(FakeKeys::default());
    let reader: Arc<dyn KeyState> = keys.clone();
    let gate = MainKeyReleases::new(Some(reader));
    let (tx, rx) = mpsc::channel();
    keys.press(Key::Return);
    let start = Instant::now();
    gate.released("ctrl+return", start, telling(&tx, "ctrl+return"));
    std::thread::sleep(ms(500));
    keys.lift(Key::Return);
    rx.recv_timeout(Duration::from_secs(5)).expect("handed on");
    let held = start.elapsed();
    let looks = keys.reads();
    // One read at the release, then one per look.
    let most = 2 + (held.as_millis() / 50) as usize;
    assert!(looks <= most, "{looks} reads in {held:?}, at most {most}");
    std::thread::sleep(ms(200));
    assert_eq!(keys.reads(), looks, "the thread stopped looking");
}

#[test]
fn a_second_combination_on_a_held_main_key_goes_nowhere_and_its_release_ends_the_first() {
    // X11's grabs: ⌃⌥⇧ Space held, ⇧ lifted, Space's repeat comes as ⌃⌥
    // Space pressed, and Space's key-up as ⌃⌥ Space released. Nothing can
    // be read there, and on macOS the key reads up by then.
    for reads in [false, true] {
        let keys = Arc::new(FakeKeys::default());
        let gate = if reads {
            gate(&keys)
        } else {
            MainKeyReleases::by_hand(None)
        };
        let (tx, rx) = mpsc::channel();
        let t0 = Instant::now();
        keys.press(Key::Space);
        assert!(gate.pressed("ctrl+alt+shift+space", t0, telling(&tx, "first")));
        assert!(!gate.pressed("ctrl+alt+space", t0 + ms(200), telling(&tx, "second")));
        assert!(arrived(&rx).is_empty(), "reads {reads}");
        keys.lift(Key::Space);
        gate.released("ctrl+alt+space", t0 + ms(400), telling(&tx, "second's"));
        assert_eq!(
            arrived(&rx),
            vec![("first".to_string(), t0 + ms(400))],
            "reads {reads}"
        );
        // Should the first one's own release come after all: once only.
        gate.released("ctrl+alt+shift+space", t0 + ms(410), telling(&tx, "again"));
        assert!(arrived(&rx).is_empty(), "reads {reads}");
        // The next press of either is a press again.
        keys.press(Key::Space);
        assert!(gate.pressed("ctrl+alt+space", t0 + ms(900), telling(&tx, "next")));
        keys.lift(Key::Space);
        gate.released("ctrl+alt+space", t0 + ms(1000), telling(&tx, "next's"));
        assert_eq!(arrived(&rx), vec![("next's".to_string(), t0 + ms(1000))]);
    }
}

#[test]
fn a_swallowed_press_released_while_its_main_key_reads_down_waits_with_the_first() {
    // macOS: the second combination's release comes with a modifier, ↩
    // still down: the first one's release waits for ↩.
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Return);
    assert!(gate.pressed("ctrl+shift+return", t0, telling(&tx, "first")));
    assert!(!gate.pressed("ctrl+return", t0 + ms(100), telling(&tx, "second")));
    gate.released("ctrl+return", t0 + ms(200), telling(&tx, "second's"));
    assert!(gate.look(t0 + ms(250)));
    assert!(arrived(&rx).is_empty());
    keys.lift(Key::Return);
    assert!(!gate.look(t0 + ms(300)));
    assert_eq!(arrived(&rx), vec![("first".to_string(), t0 + ms(300))]);
}

#[test]
fn a_press_that_goes_on_forgets_the_presses_that_went_nowhere_on_its_key() {
    // ⌃↩ held, ⌃ up and down again (a press that went nowhere, whose
    // release never comes), ↩ up, and at once ⌃↩ again: its release is
    // the person's.
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Return);
    assert!(gate.pressed("ctrl+return", t0, telling(&tx, "pressed")));
    gate.released("ctrl+return", t0 + ms(100), telling(&tx, "first"));
    assert!(!gate.pressed("ctrl+return", t0 + ms(200), telling(&tx, "again")));
    keys.lift(Key::Return);
    gate.look(t0 + ms(400));
    assert_eq!(arrived(&rx), vec![("first".to_string(), t0 + ms(400))]);
    keys.press(Key::Return);
    assert!(gate.pressed("ctrl+return", t0 + ms(450), telling(&tx, "pressed")));
    keys.lift(Key::Return);
    gate.released("ctrl+return", t0 + ms(600), telling(&tx, "second"));
    assert_eq!(arrived(&rx), vec![("second".to_string(), t0 + ms(600))]);
}

#[test]
fn a_shortcut_let_go_of_no_longer_holds_its_main_key() {
    // An end shortcut unregistered with its press before its release: the
    // next combination on its key is a press.
    let gate = MainKeyReleases::by_hand(None);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    assert!(gate.pressed("ctrl+return", t0, telling(&tx, "end")));
    gate.let_go("ctrl+return");
    assert!(gate.pressed("return", t0 + ms(500), telling(&tx, "return")));
    gate.released("return", t0 + ms(600), telling(&tx, "return's"));
    assert_eq!(arrived(&rx), vec![("return's".to_string(), t0 + ms(600))]);
}

#[test]
fn a_held_shortcut_that_goes_with_the_lock_ends_when_its_main_key_goes_up() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Space);
    assert!(gate.pressed("ctrl+space", t0, telling(&tx, "ctrl+space")));
    gate.ends_with_its_key("ctrl+space");
    gate.let_go("ctrl+space");
    gate.look(t0 + ms(900));
    assert_eq!(arrived(&rx), Vec::new(), "Space is still down");
    keys.lift(Key::Space);
    gate.look(t0 + ms(1000));
    let released = vec![("ctrl+space".to_string(), t0 + ms(1000))];
    assert_eq!(arrived(&rx), released);
    gate.look(t0 + ms(1100));
    assert_eq!(arrived(&rx), Vec::new(), "once");
    // The next press is one again.
    assert!(gate.pressed("ctrl+space", t0 + ms(1200), telling(&tx, "next")));
}

#[test]
fn a_shortcut_that_goes_with_the_lock_ends_nothing_it_didn_t_press() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    // Space belongs to the other combination.
    keys.press(Key::Space);
    assert!(gate.pressed("ctrl+space", t0, telling(&tx, "ctrl+space")));
    gate.ends_with_its_key("alt+space");
    gate.ends_with_its_key("ctrl+return");
    keys.lift(Key::Space);
    gate.look(t0 + ms(500));
    assert_eq!(arrived(&rx), Vec::new());
    gate.released("ctrl+space", t0 + ms(600), telling(&tx, "its own"));
    let own = vec![("its own".to_string(), t0 + ms(600))];
    assert_eq!(arrived(&rx), own);
}

#[test]
fn a_shortcut_that_goes_with_the_lock_and_can_t_be_read_is_let_go_of_as_before() {
    let gate = MainKeyReleases::by_hand(None);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    assert!(gate.pressed("ctrl+space", t0, telling(&tx, "ctrl+space")));
    gate.ends_with_its_key("ctrl+space");
    gate.let_go("ctrl+space");
    gate.look(t0 + ms(500));
    assert_eq!(arrived(&rx), Vec::new());
}

#[test]
fn a_shortcut_let_go_of_still_hands_on_the_release_it_held_back() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Space);
    gate.released("ctrl+space", t0, telling(&tx, "ctrl+space"));
    gate.let_go("ctrl+space");
    keys.lift(Key::Space);
    gate.look(t0 + ms(100));
    assert_eq!(arrived(&rx), vec![("ctrl+space".to_string(), t0 + ms(100))]);
}

/// A keyboard on which the release of ⌃⇥ is reported while a look reads
/// ↩, which is up; ⇥ stays down.
struct ReportedWhileReading {
    gate: Mutex<Option<MainKeyReleases>>,
    lifted: std::sync::atomic::AtomicBool,
    tx: mpsc::Sender<(String, Instant)>,
    at: Instant,
}

impl KeyState for ReportedWhileReading {
    fn down(&self, key: Key) -> Option<bool> {
        if key == Key::Return {
            // Down until the gate to report to is set, then up.
            let gate = self.gate.lock().unwrap().take();
            let Some(gate) = gate else {
                return Some(!self.lifted.load(std::sync::atomic::Ordering::SeqCst));
            };
            self.lifted.store(true, std::sync::atomic::Ordering::SeqCst);
            gate.released("ctrl+tab", self.at, telling(&self.tx, "ctrl+tab"));
            return Some(false);
        }
        Some(key == Key::Tab)
    }
}

#[test]
fn a_look_hands_on_only_the_releases_of_the_keys_it_read() {
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    let keys = Arc::new(ReportedWhileReading {
        gate: Mutex::new(None),
        lifted: std::sync::atomic::AtomicBool::new(false),
        tx: tx.clone(),
        at: t0 + ms(50),
    });
    let reader: Arc<dyn KeyState> = keys.clone();
    let gate = MainKeyReleases::by_hand(Some(reader));
    // ↩'s release waits; ⇥'s comes while the look reads ↩.
    gate.released("ctrl+return", t0, telling(&tx, "ctrl+return"));
    *keys.gate.lock().unwrap() = Some(gate.clone());
    assert!(gate.look(t0 + ms(100)), "⇥'s release still waits");
    let names: Vec<String> = arrived(&rx).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, vec!["ctrl+return".to_string()]);
}

#[test]
fn a_press_comes_after_the_releases_a_look_is_handing_on() {
    // The thread's look took ↩'s release out and hands it on while ↩ is
    // pressed again: the press goes after it, never before. The release is
    // handed on only once the press waits for it, and the press waits
    // longer than any busy machine holds a thread up, so no clock decides.
    let keys = Arc::new(FakeKeys::default());
    let gate = MainKeyReleases {
        handed_within: Duration::from_secs(600),
        ..gate(&keys)
    };
    let order = Arc::new(Mutex::new(Vec::new()));
    let (started_tx, started) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::Return);
    let slow = {
        let (order, waiting) = (order.clone(), gate.waiting.clone());
        Box::new(move |_| {
            let _ = started_tx.send(());
            let (lock, press_waits) = &*waiting;
            // Bounded only for a press that doesn't wait at all, which then
            // comes first and fails the test.
            let _ = press_waits
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(10), |waiting| {
                    waiting.pressing == 0
                })
                .unwrap();
            order.lock().unwrap().push("release");
        }) as Release
    };
    gate.released("ctrl+return", t0, slow);
    keys.lift(Key::Return);
    let looking = gate.clone();
    let thread = std::thread::spawn(move || looking.look(t0 + ms(50)));
    started.recv().unwrap();
    keys.press(Key::Return);
    let (tx, _rx) = mpsc::channel();
    assert!(gate.pressed("ctrl+return", t0 + ms(60), telling(&tx, "pressed")));
    order.lock().unwrap().push("press");
    thread.join().unwrap();
    assert_eq!(*order.lock().unwrap(), vec!["release", "press"]);
}

/// A release that breaks off while a look hands it on (a panic in the
/// handler): it no longer counts as being handed on, so a later press
/// doesn't wait for it.
#[test]
fn a_release_that_breaks_off_while_handed_on_holds_no_press_up() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    let t0 = Instant::now();
    keys.press(Key::Return);
    gate.released(
        "ctrl+return",
        t0,
        Box::new(|_| panic!("the handler broke off")),
    );
    keys.lift(Key::Return);
    let looking = gate.clone();
    let looked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        looking.look(t0 + ms(50))
    }));
    assert!(looked.is_err(), "the release broke off");
    assert_eq!(gate.waiting().in_flight, 0);
    let (tx, _rx) = mpsc::channel();
    let pressed = Instant::now();
    assert!(gate.pressed("ctrl+return", t0 + ms(60), telling(&tx, "pressed")));
    assert!(
        pressed.elapsed() < RELEASES_HANDED_WITHIN,
        "the press didn't wait"
    );
}

/// The thread that looks after the releases ends when one breaks off: the
/// next release held back gets a thread of its own all the same.
#[test]
fn a_release_that_breaks_off_on_the_thread_leaves_the_next_one_looked_after() {
    let keys = Arc::new(FakeKeys::default());
    let reader: Arc<dyn KeyState> = keys.clone();
    let gate = MainKeyReleases::new(Some(reader));
    keys.press(Key::Return);
    gate.released(
        "ctrl+return",
        Instant::now(),
        Box::new(|_| panic!("the handler broke off")),
    );
    keys.lift(Key::Return);
    let ended = Instant::now();
    while gate.waiting().watching && ended.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(ms(10));
    }
    assert!(!gate.waiting().watching, "no thread counts as looking");
    let (tx, rx) = mpsc::channel();
    keys.press(Key::Return);
    gate.released("ctrl+return", Instant::now(), telling(&tx, "ctrl+return"));
    keys.lift(Key::Return);
    let (name, _) = rx.recv_timeout(Duration::from_secs(5)).expect("handed on");
    assert_eq!(name, "ctrl+return");
}

// A key that is down as its shortcut comes or goes stays the same press.

/// [`gate`] over a library that reports a release as `reported` says.
fn gate_of(keys: &Arc<FakeKeys>, reported: Reported) -> MainKeyReleases {
    gate(keys).reported(reported)
}

const BOTH: [Reported; 2] = [Reported::WithItsFirstKey, Reported::WithItsMainKey];

/// F9 is held in the app in front and only then becomes a shortcut: its next
/// repeat, which X11's grab reports as a press, starts nothing.
#[test]
fn a_key_down_as_its_shortcut_is_registered_counts_from_its_next_press() {
    for reported in BOTH {
        let keys = Arc::new(FakeKeys::default());
        let gate = gate_of(&keys, reported);
        let (tx, rx) = mpsc::channel();
        let t0 = Instant::now();
        keys.press(Key::F9);
        gate.registers("f9");
        assert!(!gate.pressed("f9", t0 + ms(30), telling(&tx, "repeat")));
        assert!(gate.look(t0 + ms(1_000)), "{reported:?}: still the same");
        assert!(!gate.pressed("ctrl+f9", t0 + ms(1_010), telling(&tx, "repeat")));
        keys.lift(Key::F9);
        gate.released("f9", t0 + ms(2_000), telling(&tx, "repeat's"));
        gate.released("ctrl+f9", t0 + ms(2_000), telling(&tx, "repeat's"));
        gate.look(t0 + ms(2_010));
        assert!(arrived(&rx).is_empty(), "{reported:?}: it ends nothing");

        keys.press(Key::F9);
        assert!(gate.pressed("f9", t0 + ms(2_100), telling(&tx, "pressed")));
        keys.lift(Key::F9);
        gate.released("f9", t0 + ms(2_200), telling(&tx, "f9"));
        assert_eq!(
            arrived(&rx),
            vec![("f9".to_string(), t0 + ms(2_200))],
            "{reported:?}"
        );
    }
}

/// Let go before a repeat reported anything: the library says nothing of
/// that, and the key is read.
#[test]
fn a_key_let_go_of_before_its_first_repeat_counts_from_its_next_press_too() {
    for reported in BOTH {
        let keys = Arc::new(FakeKeys::default());
        let gate = gate_of(&keys, reported);
        let (tx, _rx) = mpsc::channel();
        let t0 = Instant::now();
        keys.press(Key::F9);
        gate.registers("f9");
        keys.lift(Key::F9);
        assert!(!gate.look(t0 + ms(50)), "{reported:?}: nothing to look for");
        keys.press(Key::F9);
        assert!(
            gate.pressed("f9", t0 + ms(100), telling(&tx, "pressed")),
            "{reported:?}"
        );
    }
}

#[test]
fn a_key_that_is_up_or_cannot_be_read_as_its_shortcut_is_registered_counts_at_once() {
    let t0 = Instant::now();
    let (tx, _rx) = mpsc::channel();
    let keys = Arc::new(FakeKeys::default());
    keys.press(Key::F8);
    let up = gate_of(&keys, Reported::WithItsMainKey);
    up.registers("f9");
    assert!(up.pressed("f9", t0, telling(&tx, "pressed")), "F8 is down");

    keys.press(Key::F9);
    keys.lose(Key::F9);
    let unread = gate_of(&keys, Reported::WithItsMainKey);
    let none = MainKeyReleases::by_hand(None);
    for gate in [unread, none] {
        gate.registers("f9");
        gate.registers("ctrl+shift");
        assert!(gate.pressed("f9", t0, telling(&tx, "pressed")));
        assert!(gate.pressed("ctrl+shift", t0, telling(&tx, "pressed")));
    }
}

/// F9 is taken off while it is down and registered again: the press before
/// goes on, and ends once.
#[test]
fn a_shortcut_that_comes_back_while_its_key_is_down_goes_on_with_its_press() {
    for reported in BOTH {
        let keys = Arc::new(FakeKeys::default());
        let gate = gate_of(&keys, reported);
        let (tx, rx) = mpsc::channel();
        let t0 = Instant::now();
        keys.press(Key::F9);
        assert!(gate.pressed("f9", t0, telling(&tx, "the press's")));
        gate.ends_with_its_key("f9");
        gate.let_go("f9");
        gate.registers("f9");
        assert!(!gate.pressed("f9", t0 + ms(100), telling(&tx, "repeat")));
        assert!(gate.look(t0 + ms(200)));
        assert!(arrived(&rx).is_empty(), "{reported:?}: still held");
        keys.lift(Key::F9);
        gate.released("f9", t0 + ms(300), telling(&tx, "repeat's"));
        gate.look(t0 + ms(300));
        let ends = vec![("the press's".to_string(), t0 + ms(300))];
        assert_eq!(arrived(&rx), ends, "{reported:?}");
        assert!(!gate.look(t0 + ms(400)));
    }
}

/// X11's library hears of the keys every 50 ms: at the report of a release the
/// key may be down again.
#[test]
fn a_quick_second_press_counts_where_a_release_comes_with_the_main_key() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate_of(&keys, Reported::WithItsMainKey);
    let (tx, rx) = mpsc::channel();
    let t0 = Instant::now();
    keys.press(Key::F9);
    assert!(gate.pressed("f9", t0, telling(&tx, "pressed")));
    gate.released("f9", t0 + ms(20), telling(&tx, "first"));
    assert_eq!(arrived(&rx), vec![("first".to_string(), t0 + ms(20))]);
    assert!(gate.pressed("f9", t0 + ms(40), telling(&tx, "pressed")));
}

#[test]
fn a_main_key_is_held_while_it_is_down_since_a_press_or_before_its_shortcut() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate_of(&keys, Reported::WithItsMainKey);
    let (tx, _rx) = mpsc::channel();
    let holds = |key: Key| gate.holds(|main| main == key);
    keys.press(Key::F8);
    assert!(!holds(Key::F8), "no shortcut's key");
    gate.registers("f8");
    keys.press(Key::F9);
    assert!(gate.pressed("ctrl+f9", Instant::now(), telling(&tx, "pressed")));
    assert_eq!((holds(Key::F8), holds(Key::F9)), (true, true));
    assert!(!holds(Key::F10));
    // Up, though the library hasn't said so yet.
    keys.lift(Key::F9);
    assert_eq!((holds(Key::F8), holds(Key::F9)), (true, false));
    keys.lose(Key::F8);
    assert!(!holds(Key::F8), "nobody can say");
}

/// The library reports a press up to 50 ms late, and the key has the keyboard
/// from its press on.
#[test]
fn any_shortcuts_key_counts_as_held_before_its_press_is_reported() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate_of(&keys, Reported::WithItsMainKey);
    gate.registers("ctrl+alt+space");
    gate.registers("ctrl+shift");
    assert!(!gate.holds_any(), "nothing is down");
    keys.press(Key::F9);
    assert!(!gate.holds_any(), "no shortcut's key");
    keys.press(Key::Space);
    assert!(gate.holds_any(), "down, not reported yet");
    let (tx, _rx) = mpsc::channel();
    assert!(gate.pressed("ctrl+alt+space", Instant::now(), telling(&tx, "pressed")));
    assert!(gate.holds_any());
    // Unregistered while it is down it still has the keyboard.
    gate.ends_with_its_key("ctrl+alt+space");
    gate.let_go("ctrl+alt+space");
    assert!(gate.holds_any());
    keys.lift(Key::Space);
    assert!(!gate.holds_any(), "up");
    gate.look(Instant::now());
    keys.press(Key::Space);
    assert!(!gate.holds_any(), "no shortcut's key any more");
}

#[test]
fn a_shortcut_that_is_gone_or_cannot_be_read_holds_nothing_back() {
    let keys = Arc::new(FakeKeys::default());
    keys.press(Key::F9);
    keys.lose(Key::F9);
    let unread = gate_of(&keys, Reported::WithItsMainKey);
    for gate in [unread, MainKeyReleases::by_hand(None)] {
        gate.registers("f9");
        assert!(!gate.holds_any());
    }
}
