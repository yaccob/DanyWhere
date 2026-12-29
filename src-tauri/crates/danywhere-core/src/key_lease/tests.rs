use super::*;
use crate::workflow::decide::binding_of_other;

/// Whoever is asked, each of which may hang, and what the keys come to.
#[derive(Clone, Default)]
struct Desk(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    hangs: Vec<Part>,
    /// What a part that hangs was asked, in its queue.
    waiting: Vec<(Part, Answer)>,
    asked: usize,
    let_go: Vec<Vec<String>>,
    /// How often the way to the keys is barred still.
    barred: usize,
    /// The one whose keys these are, asked while they are given back.
    lease: Option<KeyLease>,
    /// What the log said by then.
    said_before: Vec<String>,
    /// The thread that asks dies of it.
    kills: bool,
    back: Vec<Vec<String>>,
}

fn ids(keys: &[ShortcutBinding]) -> Vec<String> {
    keys.iter().map(|key| key.id.clone()).collect()
}

impl Way for Desk {
    fn ask(&self, part: Part, answer: Answer) {
        let mut state = self.0.lock().unwrap();
        if std::mem::take(&mut state.kills) {
            drop(state);
            panic!("as the test asked");
        }
        state.asked += 1;
        if state.hangs.contains(&part) {
            state.waiting.push((part, answer));
        } else {
            answer();
        }
    }
    fn let_go(&self, keys: &[ShortcutBinding]) -> bool {
        // Whoever holds its own lock meanwhile waits here for ever.
        let lease = self.0.lock().unwrap().lease.clone();
        assert!(!lease.is_some_and(|lease| lease.is_off("nothing")));
        let mut state = self.0.lock().unwrap();
        state.let_go.push(ids(keys));
        state.said_before = crate::log_capture::mine();
        let barred = state.barred > 0;
        state.barred = state.barred.saturating_sub(1);
        !barred
    }
    fn back(&self, keys: Vec<ShortcutBinding>) {
        self.0.lock().unwrap().back.push(ids(&keys));
    }
}

impl Desk {
    fn hangs(&self, part: Part) {
        self.0.lock().unwrap().hangs.push(part);
    }
    fn goes_on(&self) {
        let mut state = self.0.lock().unwrap();
        state.hangs.clear();
        for (_, answer) in state.waiting.drain(..) {
            answer();
        }
    }
    fn let_go(&self) -> Vec<Vec<String>> {
        self.0.lock().unwrap().let_go.clone()
    }
    fn back(&self) -> Vec<Vec<String>> {
        self.0.lock().unwrap().back.clone()
    }
    fn asked(&self) -> usize {
        self.0.lock().unwrap().asked
    }
}

fn binding(id: &str, keys: &str) -> ShortcutBinding {
    ShortcutBinding {
        id: id.to_string(),
        name: String::new(),
        description: String::new(),
        default_binding: keys.to_string(),
        current_binding: keys.to_string(),
    }
}

fn other(number: u32, keys: &str) -> ShortcutBinding {
    binding(&binding_of_other(number), keys)
}

/// The clock of a test, whose thread looks every 200 ms.
struct Clock {
    lease: KeyLease,
    now: Instant,
}

impl Clock {
    fn goes(&mut self, ms: u64) -> bool {
        let mut goes_on = true;
        for _ in 0..ms.div_ceil(200) {
            self.now += Duration::from_millis(200);
            goes_on = self.lease.look(self.now);
        }
        goes_on
    }
    fn takes(&self, key: &ShortcutBinding) -> bool {
        self.lease.takes(key, self.now)
    }
}

/// A recording with a, e, ↩ and Escape taken, and ⌃F8.
fn recording() -> (Desk, Clock, Vec<String>) {
    let desk = Desk::default();
    let clock = Clock {
        lease: KeyLease::by_hand(desk.clone()),
        now: Instant::now(),
    };
    let typed = [
        binding("cancel", "escape"),
        other(1, "a"),
        other(2, "shift+a"),
        binding("workflow_state:key:return", "return"),
    ];
    for key in &typed {
        assert!(clock.takes(key));
    }
    assert!(clock.takes(&binding("start", "ctrl+f8")));
    let mut all = ids(&typed);
    all.sort();
    (desk, clock, all)
}

#[test]
fn whoever_hangs_every_key_somebody_types_with_is_given_back() {
    for part in PARTS {
        let (desk, mut clock, typed) = recording();
        clock.goes(60_000);
        assert!(desk.let_go().is_empty(), "{part:?}: all answer");
        desk.hangs(part);
        clock.goes(1_400);
        assert!(desk.let_go().is_empty(), "{part:?}: it may take a moment");
        clock.goes(800);
        assert_eq!(desk.let_go(), std::slice::from_ref(&typed), "{part:?}");
        clock.goes(60_000);
        assert_eq!(desk.let_go().len(), 1, "{part:?}: once");
        assert!(desk.back().is_empty(), "{part:?}: it hangs still");
        // None is taken meanwhile, but what nobody types with is.
        assert!(!clock.takes(&other(3, "b")), "{part:?}");
        assert!(!clock.takes(&binding("cancel", "escape")), "{part:?}");
        assert!(clock.takes(&binding("start", "ctrl+f8")), "{part:?}");
        assert!(clock.lease.is_off("cancel"), "{part:?}");
        assert!(!clock.lease.is_off("start"), "{part:?}");

        desk.goes_on();
        clock.goes(1_000);
        assert_eq!(desk.back(), std::slice::from_ref(&typed), "{part:?}");
        // What was on its way as they were given back is off again too.
        assert_eq!(desk.let_go(), [typed.clone(), typed], "{part:?}");
        assert!(clock.takes(&other(1, "a")), "{part:?}: taken anew");
        assert!(!clock.lease.is_off("cancel"), "{part:?}");
        // And it is looked after as before.
        desk.hangs(part);
        clock.goes(2_200);
        assert_eq!(desk.let_go().len(), 3, "{part:?}");
    }
}

#[test]
fn a_press_of_before_isnt_made_up_for() {
    let (desk, mut clock, _) = recording();
    let before = clock.now;
    assert!(!clock.lease.came_too_late("a", before), "nothing hung");
    desk.hangs(Part::Flow);
    clock.goes(3_000);
    desk.goes_on();
    clock.goes(1_000);
    for keys in ["a", "shift+a", "return", "escape", "fn+left"] {
        assert!(clock.lease.came_too_late(keys, before), "{keys}");
        assert!(!clock.lease.came_too_late(keys, clock.now), "{keys}: now");
    }
    // Those weren't given back.
    assert!(!clock.lease.came_too_late("ctrl+f8", before));
}

/// With no key taken as any other key nothing is asked, whatever else is.
#[test]
fn without_any_other_key_nobody_is_asked() {
    let desk = Desk::default();
    let lease = KeyLease::by_hand(desk.clone());
    let mut clock = Clock {
        lease,
        now: Instant::now(),
    };
    desk.hangs(Part::Flow);
    clock.takes(&binding("cancel", "escape"));
    clock.takes(&binding("end_key:x", "return"));
    assert!(!clock.goes(5_000), "no thread runs");
    assert_eq!((desk.asked(), desk.let_go().len()), (0, 0));
}

#[test]
fn it_ends_with_the_recording() {
    let (desk, mut clock, typed) = recording();
    assert!(clock.goes(1_000));
    for id in &typed {
        clock.lease.gives_up(id, clock.now);
    }
    assert!(!clock.goes(1_200), "nothing is left to look after");
    let asked = desk.asked();
    clock.goes(5_000);
    assert_eq!(desk.asked(), asked);
}

/// A key let go of whose turn the keyboard library's thread never comes to is
/// given back too.
#[test]
fn a_key_still_to_be_let_go_of_counts_as_taken() {
    let (desk, mut clock, typed) = recording();
    clock.goes(1_000);
    desk.hangs(Part::Keyboard);
    for id in &typed {
        clock.lease.gives_up(id, clock.now);
    }
    clock.goes(2_400);
    assert_eq!(desk.let_go(), [typed]);
}

/// Two hundred registrations in a row hold up the question put to their
/// thread, but each that goes through says that it moves; not for ever.
#[test]
fn a_long_row_of_registrations_is_no_hang() {
    let (desk, mut clock, _) = recording();
    desk.hangs(Part::Registration);
    let mut registers = |rounds: std::ops::Range<u32>| {
        for number in rounds {
            clock.takes(&other(number, "f5"));
            clock.goes(200);
        }
        desk.let_go().len()
    };
    assert_eq!(registers(10..35), 0);
    assert_eq!(registers(35..50), 1, "a row without an end is one");
}

/// Somebody else has the way to the keys: it is tried again until they are off.
#[test]
fn it_is_tried_until_the_keys_are_off() {
    let (desk, mut clock, typed) = recording();
    desk.0.lock().unwrap().barred = 3;
    desk.hangs(Part::Keyboard);
    clock.goes(10_000);
    assert_eq!(desk.let_go(), vec![typed; 4], "three in vain, and one");
}

/// The keys go before anything is said of it, and past the lock of whoever
/// looks after them: who writes the log may be the one who hangs.
#[test]
fn the_keys_are_given_back_before_the_log_says_so() {
    crate::log_capture::start();
    let (desk, mut clock, _) = recording();
    desk.0.lock().unwrap().lease = Some(clock.lease.clone());
    desk.hangs(Part::Flow);
    clock.goes(3_000);
    let says = |lines: &[String]| {
        lines
            .iter()
            .any(|line| line.contains("No answer from [Flow]"))
    };
    assert_eq!(desk.let_go().len(), 1);
    assert!(!says(&desk.0.lock().unwrap().said_before));
    assert!(says(&crate::log_capture::mine()));
}

/// Under load the thread itself comes late each time, which looks like sleep:
/// that is believed once.
#[test]
fn a_thread_that_always_comes_late_gives_them_back_too() {
    let (desk, mut clock, _) = recording();
    clock.goes(1_000);
    desk.hangs(Part::Flow);
    clock.goes(600);
    for _ in 0..4 {
        clock.now += Duration::from_millis(1_600);
        clock.lease.look(clock.now);
    }
    assert_eq!(desk.let_go().len(), 1);
}

/// The thread that looks after them dies: those taken as any other key go at
/// once, and the next one has a thread of its own again.
#[test]
fn a_thread_that_dies_leaves_no_key_taken() {
    let desk = Desk::default();
    desk.0.lock().unwrap().kills = true;
    let lease = KeyLease::new(desk.clone());
    assert!(lease.takes(&other(1, "a"), Instant::now()));
    let comes = |count: usize| {
        let began = Instant::now();
        while desk.let_go().len() < count && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        desk.let_go()
    };
    assert_eq!(comes(1), [[binding_of_other(1)]]);
    desk.hangs(Part::Flow);
    assert!(lease.takes(&other(2, "b"), Instant::now()));
    assert_eq!(comes(2).last(), Some(&vec![binding_of_other(2)]));
}

/// The computer slept: the first look after it says nothing of the others.
#[test]
fn sleep_is_no_hang() {
    let (desk, mut clock, _) = recording();
    clock.goes(1_000);
    desk.hangs(Part::Flow);
    clock.goes(600);
    clock.now += Duration::from_secs(3_600);
    clock.goes(200);
    assert!(desk.let_go().is_empty());
    desk.goes_on();
    clock.goes(5_000);
    assert!(desk.let_go().is_empty());
}

/// The app's own thread looks, on the real clock.
#[test]
fn a_thread_of_its_own_gives_them_back() {
    let desk = Desk::default();
    desk.hangs(Part::Flow);
    let lease = KeyLease::new(desk.clone());
    let began = Instant::now();
    assert!(lease.takes(&other(1, "a"), began));
    while desk.let_go().is_empty() && began.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(desk.let_go(), [[binding_of_other(1)]]);
    assert!(began.elapsed() >= ANSWERS_WITHIN);
}
