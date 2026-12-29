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

/// A release nobody heard, since another app held the keyboard for itself: the
/// key is read as up. One still down isn't, nor one that can't be read.
#[test]
fn a_key_whose_release_nobody_heard_is_read_as_up() {
    let keys = Arc::new(FakeKeys::default());
    let gate = gate(&keys);
    keys.press(Key::A);
    assert!(!gate.is_up("shift+a"));
    keys.lift(Key::A);
    assert!(gate.is_up("shift+a"));
    keys.lose(Key::A);
    assert!(!gate.is_up("shift+a"));
    assert!(!gate.is_up("shift"), "modifiers alone have no main key");
    assert!(
        !MainKeyReleases::by_hand(None).is_up("a"),
        "nothing is read"
    );
}

#[test]
fn the_log_names_no_key_that_types() {
    let named = |keys: &str| for_the_log(&keys.parse().unwrap());
    for keys in ["q", "shift+q", "return", "fn+left"] {
        assert_eq!(named(keys), "a key that types");
    }
    assert!(named("ctrl+q").to_lowercase().contains('q'));
}
