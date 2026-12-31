//! What the system reports of the keys, made into the events a workflow
//! knows: a key is pressed, its hold time passes, it is released. The one
//! place that knows of keys that bounce or repeat, of a release that never
//! came, of keys held back and of a combination whose main key is still down;
//! the workflow hears one press and, once, its release. The rules are the
//! `keys` of `workflow/workflow-rules.json`; this file says how each is kept.
//!
//! Pure: no clock, no window, no system. Whoever listens to the keys hands in
//! each [`Report`] with its moment, takes the events out one at a time with
//! [`KeyReports::next`], lets the workflow take each before asking for the
//! one after it (the hold time a key waits for depends on the state the
//! workflow is in then), and asks again at [`KeyReports::next_due`]:
//!
//! ```text
//! reports.report(report);                      // every one that waits
//! while let Some(event) = reports.next(now, hold_ms) { workflow.take(event) }
//! wake_at(reports.next_due(hold_ms));
//! ```
//!
//! - **A key is its main key** (`main_key`): ⌃Space is down until Space goes
//!   up, whatever ⌃ does, and any other combination on Space is the same key
//!   held on. A combination of modifiers only is a key of its own.
//! - **A release waits** (`bounce`): a press of the same key within that time
//!   takes it back, so a key that bounces, and a system that repeats a held
//!   key as releases and presses, make one press. How long depends on what the
//!   release does in the state there is, which is the caller's to say
//!   ([`Waits`], [`KeyReports::set_waits`]). One that ends or cuts a recording
//!   waits [`GRACE_MS`], since a key that slips for a moment must not end a
//!   dictation, whatever other keys do meanwhile, and counts in the state
//!   there is then, unless the caller knows that the next press comes after it
//!   ([`KeyReports::they_went_up`]); every other one [`SHORT_GRACE_MS`], so
//!   that a key pressed twice quickly counts twice, and another key's press
//!   settles it at once, so nothing overtakes it. Another combination on the main key is a press
//!   of its own in either case, however soon, but for one reported together
//!   with the release ([`AT_ONCE_MS`]), a repeat of the key held on without
//!   its modifier. The event carries the moment the key really went up. A key
//!   held back is reported by the library that judged it: its release doesn't
//!   wait, but for one that ends an instruction
//!   ([`KeyReports::waits_though_held_back`]). Where a report comes later than
//!   it happened ([`KeyReports::comes_within`]), time alone makes a release that
//!   ends nothing count so much later: a press that takes it back may be on its
//!   way, and each counts from when it happened. The order stays that of their
//!   own times: it counts no later than a release whose time is over after its,
//!   and a press within its time that is reported after that is a bounce. Once a
//!   report is there, none from before it is on its way any more
//!   ([`KeyReports::heard_until`]).
//! - **A repeat is no event** (`repeat`), marked or not. Only a press the
//!   caller knows to be none ([`Repeat::No`]) says that the release before it
//!   was lost, and [`LostRelease`] says what follows. Where nothing says
//!   whether a press of a key that counts as down is a repeat, the caller says
//!   what it means where the workflow is ([`Again`], [`KeyReports::press`]); it
//!   means so only once the key was quiet for longer than a repeat would be.
//! - **Hold times come before what follows them** (`hold_first`), the earliest
//!   first. Where the library reports the hold, no clock counts, as long as it
//!   hears the key ([`What::Unheard`]).
//! - **A key let go of** (`let_go`) is up for the workflow though a finger is
//!   still on it: its release and its repeats are no event.
//! - **A key DanyWhere sends itself** (`sent`) is no event ([`Report::own`]).
//!
//! A release nobody will report is the caller's to find out: a shortcut
//! unregistered while its key is down is never heard to go up, on no system.
//! So a key that is [`KeyReports::down`] stays registered; where that can't
//! be, or where the system reports a release with the first key that goes up
//! (macOS's own shortcuts), the caller says [`What::Unheard`] and reads the
//! key ([`KeyReports::to_read`]) until it is up. A key that can't be read is
//! reported up at once: the workflow must not wait for what nobody will say.
//!
//! Not here: commands from outside and Escape, which are no keys of the
//! workflow, and which key belongs to the app in front.

use std::collections::VecDeque;

use crate::workflow::keys::Keys;

/// How long after a press no other of the same key counts.
pub const BOUNCE_MS: u64 = 30;

/// How long a release that ends or cuts a recording waits for a press of the
/// same key that takes it back.
pub const GRACE_MS: u64 = 50;

/// How long every other release waits.
pub const SHORT_GRACE_MS: u64 = 15;

/// How soon after its release a press of the same main key in another
/// combination is still that release's: a system that repeats a held key as
/// releases and presses reports the two at once, with the modifiers there are.
pub const AT_ONCE_MS: u64 = 3;

/// How long nothing was heard of a key that counts as down before a press of
/// it can mean that it went up unheard ([`Again`]): one that was held on would
/// have been repeated by then, if whoever reports it lets repeats through.
pub const QUIET_MS: u64 = 350;

/// The same where a press taken for one by mistake would begin a dictation by
/// itself, or end one that a key still holds: longer than macOS and Windows can
/// be set to wait before they repeat a key (1.8 s and 1 s).
pub const LONG_QUIET_MS: u64 = 2_000;

/// How soon after a release a press is the one with which a library noticed it
/// ([`KeyReports::notices_lost_releases`]), or which made the key a tap: at the
/// same moment, but for the clock's next millisecond.
pub const NOTICED_MS: u64 = 1;

/// How often what handy-keys reports is taken from it: so long after it
/// happened a report may come ([`KeyReports::comes_within`]).
pub const TAKEN_EVERY_MS: u64 = 10;

/// How often a key whose release nobody reports is read.
pub const READ_EVERY_MS: u64 = 50;

/// What the system, or the library that listens to it, says of a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The combination as stored ("ctrl+space").
    pub keys: String,
    /// When it happened. One earlier than the report before it counts at
    /// that one's moment, one later than the moment it is asked for at that.
    pub at_ms: u64,
    pub what: What,
    /// DanyWhere sent the key itself: it is no event, neither its press nor
    /// its release.
    pub own: bool,
}

/// What happened to the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Down(Down),
    /// The library measured the hold time itself, and it passed.
    Held,
    /// The main key went up; also a key held back that turned out a tap.
    Up,
    /// The key is still down, but nobody will report its release: its
    /// shortcut was unregistered, or the system reported it with a modifier.
    /// The caller reads it from now on ([`KeyReports::to_read`]), and the
    /// clock counts its hold time, whoever measured it before.
    Unheard,
}

/// A key went down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Down {
    pub repeat: Repeat,
    /// The library holds the key back from the app in front until it knows
    /// what the press is: it judges each press itself, so neither its
    /// presses nor its releases bounce here.
    pub held_back: bool,
    /// The library measures this press's hold time and reports
    /// [`What::Held`]; else the clock counts, and such a report is ignored.
    /// Not while the library's holding back is paused: it then reports the
    /// hold together with the press.
    pub hold_reported: bool,
}

/// Whether a press is the system's repeat of a key that is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// The system marks it as one.
    Yes,
    /// It is a press for sure: this way reports no repeats.
    No,
    /// Nothing says so: a repeat where the key is down, else a press.
    Unknown,
}

/// What it means that a key that is down is pressed, though nobody heard it
/// go up (`repeat`, `lost_release`; [`KeyReports::set_lost_release`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostRelease {
    /// The key counts as still held: the press is no event, and its release is
    /// the one that was missing. While a recording runs, so that nothing said
    /// meanwhile is lost and no second one is left running.
    StillHeld,
    /// The lost release comes first, then the press.
    ReleaseFirst,
}

/// What a press means of a key that counts as down, where nothing says whether
/// it is a repeat: the key may have gone up with nobody hearing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Again {
    /// The key counts as still held: the press is no event, and that of another
    /// combination with modifiers more has a release of its own, as when one is
    /// tapped while the key is held.
    HeldOn,
    /// The press is no event, and whatever combination it is, its release is the
    /// one that was missing, once the one that is down was quiet for so long;
    /// before that the key counts as still held.
    TheMissingRelease { after_ms: u64 },
    /// The lost release comes first, then the press, once the key was quiet
    /// for so long.
    ReleaseFirst { after_ms: u64 },
    /// The press is no event for now. Once the key goes up again the lost
    /// release comes first, then the press and its release.
    AtItsRelease,
    /// The press is no event, nor is its release: that is the lost one, and
    /// the next press counts as any other; once that very combination was quiet
    /// for so long.
    OnlyTheRelease { after_ms: u64 },
    /// The key counts as still held, but its hold time from this press on
    /// ([`KeyOn::Again`]).
    Anew,
    /// The same for every key that is down: with this press's release they all
    /// went up, the last one pressed first.
    EveryMissingRelease { after_ms: u64 },
    /// The key counts as still held, and neither this press nor its release is
    /// an event.
    PassedOver,
}

/// What the release of a key that is down waits for (`bounce`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waits {
    /// For nothing: the key began the instruction that is recorded. A press
    /// right after it is a bounce all the same.
    No,
    /// For a bounce, or the press of another key.
    Short,
    /// [`GRACE_MS`], whatever other keys do: it ends or cuts a recording.
    Long,
}

/// What the workflow hears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    pub on: KeyOn,
    /// The combination as its press was reported, also at its release.
    pub keys: String,
    /// When it happened: for a release the moment the key went up, for a hold
    /// time the moment it passed, or, where the state that waits for it came
    /// later, the moment of the event before. Never earlier than that, unless
    /// the clock itself went back.
    pub at_ms: u64,
    /// A release nobody heard, made up for at the next press.
    pub lost: bool,
}

/// The events of a key, as the rules name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOn {
    Press,
    Hold,
    Release,
    /// The key, still held, was pressed again: its hold time counts from now.
    Again,
}

/// The keys as far as they were reported.
#[derive(Debug, Clone)]
pub struct KeyReports {
    lost_release: LostRelease,
    /// [`Self::notices_lost_releases`].
    notices: bool,
    /// [`Self::waits_though_held_back`].
    waits_though_held_back: bool,
    /// [`Self::passes_over_noticed`].
    passes_over_noticed: bool,
    /// [`Self::each_press_counts`].
    each_press_counts: bool,
    /// [`Self::only_its_own_release`].
    only_its_own_release: bool,
    /// [`Self::comes_within`].
    late_ms: u64,
    /// What the releases of the keys down wait for in the state the workflow
    /// is in. Until somebody says it, each waits [`GRACE_MS`] or for the press
    /// of another key.
    waits: Option<Vec<(Keys, Waits)>>,
    /// Handed in and not looked at yet.
    waiting: VecDeque<(Report, Keys, Again)>,
    /// The keys that are down, in the order of their presses.
    down: Vec<DownKey>,
    lately: Vec<WentUp>,
    /// When it was asked last.
    asked_ms: u64,
    /// The moment of the last report, or of the last event where that is
    /// later: nothing counts before it.
    last_ms: u64,
    /// The moment of the last event.
    told_ms: u64,
    /// [`Self::heard_until`].
    heard_ms: u64,
    /// How many releases were reported, for their order within a moment.
    reported_up: u64,
}

/// A key that went up lately.
#[derive(Debug, Clone)]
struct WentUp {
    keys: Keys,
    since_ms: u64,
    up_ms: u64,
    /// Until then a press of it is a bounce.
    quiet_ms: u64,
    /// A press it was noticed by is none ([`KeyReports::passes_over_noticed`]).
    passes_over: bool,
}

/// A key that is down.
#[derive(Debug, Clone)]
struct DownKey {
    /// As its press was reported.
    name: String,
    keys: Keys,
    since_ms: u64,
    /// When a press of it was reported last, a repeat or not.
    pressed_ms: u64,
    /// The same of the very combination that is down.
    itself_ms: u64,
    /// The press under way that is no event of its own.
    passes_over: Option<PassesOver>,
    hold: Hold,
    held_back: bool,
    /// Let go of, or on again after a bounce: up for the workflow, whatever is
    /// reported until it is up.
    silent: bool,
    /// Nobody reports its release.
    unheard: bool,
    /// Combinations on the same main key with modifiers more that were reported
    /// down since, as while the key repeats: each has a release of its own. One
    /// with a modifier less is the key itself, whose modifier went up first.
    others: Vec<Keys>,
    up: Option<Up>,
}

/// A press of a key that counts as down, and is passed over.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PassesOver {
    Always,
    /// Until its release, which ends what the lost one didn't; then this press
    /// counts, if there is one.
    Till(Option<(Report, Keys)>),
    /// Until its release, which is that of every key down.
    TillEveryOne,
}

/// Who says when a press's hold time passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    Clock,
    Library,
    /// It passed: once per press.
    Passed,
}

/// A release that waits for a press that takes it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Up {
    at_ms: u64,
    /// It is one: no press takes it back any more.
    settled: bool,
    /// Because what came after it needs it to be ([`KeyReports::they_went_up`]).
    followed: bool,
    /// Its number among the releases reported.
    order: u64,
}

/// What a press is.
enum Press {
    /// A press of a key that was up.
    New,
    /// Another combination on a key whose release still waits: that release is
    /// one, and the press is looked at anew after it.
    AfterUp,
    /// The one that took a release back.
    TakesBack(usize),
    /// A press of a key that is down as far as anybody heard: its release
    /// was lost, or it was let go of.
    AfterLost(usize),
    /// The same, where the key counts as still held: no event, but a press of
    /// its own for the releases of other keys, which may change what it is.
    HeldOn,
    /// The same, and its release may be no event either, or bring both.
    PassedOver(usize, Again),
    /// Still held, with a new hold time.
    Anew(usize),
    /// A bounce of a key that counts as up already, pressed at that moment:
    /// the finger is on it again.
    Bounce(u64),
    /// A repeat, or a bounce of a key that is down.
    Nothing,
}

/// What time brings next: the key, by its index, and the moment.
#[derive(Clone, Copy)]
enum Due {
    Hold(usize, u64),
    Release(usize, Up),
}

impl KeyReports {
    pub fn new(lost_release: LostRelease) -> Self {
        Self {
            lost_release,
            notices: false,
            waits_though_held_back: false,
            passes_over_noticed: false,
            each_press_counts: false,
            only_its_own_release: false,
            late_ms: 0,
            waits: None,
            waiting: VecDeque::new(),
            down: Vec::new(),
            lately: Vec::new(),
            asked_ms: 0,
            last_ms: 0,
            told_ms: 0,
            heard_ms: 0,
            reported_up: 0,
        }
    }

    /// What a lost release means from now on. The rules have it depend on the
    /// state the workflow is in, so the caller says it again after each event
    /// that led to another one.
    pub fn set_lost_release(&mut self, lost_release: LostRelease) {
        self.lost_release = lost_release;
    }

    /// Whether whoever reports the keys makes up for a release it missed with
    /// the next press of that main key: the two come at the same moment then,
    /// and are a release and a press. Else they are the system's repeat of a
    /// key that is held.
    pub fn notices_lost_releases(&mut self, notices: bool) {
        self.notices = notices;
    }

    /// Whether the release of a key the library holds back waits as any other
    /// where it ends the recording: while the instruction is recorded, which
    /// other keys go on with. Else that library's word counts at once.
    pub fn waits_though_held_back(&mut self, waits: bool) {
        self.waits_though_held_back = waits;
    }

    /// Whether a press of another combination that comes with a release it was
    /// noticed by belongs to what that release ends, and is none, also where
    /// the library holds the key back: while an instruction is recorded, or a
    /// start waits. Of any other key that holds a recording it always does,
    /// since the release only counts a moment later.
    pub fn passes_over_noticed(&mut self, passes_over: bool) {
        self.passes_over_noticed = passes_over;
    }

    /// Whether a press takes back no release, however soon it comes: while a
    /// start waits that its key only asks for, and each press asks for it or
    /// takes it back. One too few would begin a dictation nobody wants any more.
    pub fn each_press_counts(&mut self, each: bool) {
        self.each_press_counts = each;
    }

    /// Whether a key that is down goes up only with its own combination, and not
    /// with one with modifiers more reported meanwhile, also where its release
    /// ends nothing yet: before the hold time of a key that holds a recording.
    pub fn only_its_own_release(&mut self, only: bool) {
        self.only_its_own_release = only;
    }

    /// How much later than it happened a report may come.
    pub fn comes_within(&mut self, late_ms: u64) {
        self.late_ms = late_ms;
    }

    /// Something was reported of `at_ms`, though it may not be handed in yet:
    /// nothing from before that is still on its way.
    pub fn heard_until(&mut self, at_ms: u64) {
        self.heard_ms = self.heard_ms.max(at_ms);
    }

    /// Whether a press at `at_ms` came with such a release, at `up_ms`, of a key
    /// pressed at `since_ms`.
    fn is_noticed(&self, since_ms: u64, up_ms: u64, at_ms: u64) -> bool {
        self.notices && at_ms <= up_ms + NOTICED_MS && at_ms >= since_ms + BOUNCE_MS
    }

    /// What the releases of the keys down wait for from now on; like
    /// [`Self::set_lost_release`] said again after each event that led to
    /// another state.
    pub fn set_waits<'k>(&mut self, waits: impl IntoIterator<Item = (&'k str, Waits)>) {
        let read = |(combo, waits)| Some((Keys::of(combo)?, waits));
        self.waits = Some(waits.into_iter().filter_map(read).collect());
    }

    /// What the release of `key` waits for; none where nobody said it.
    fn waits(&self, key: &DownKey) -> Option<Waits> {
        let mut said = self.waits.as_ref()?.iter();
        let of_it = said.find(|(keys, _)| keys.same_key(&key.keys));
        // One let go of ends nothing any more.
        let waits = of_it.filter(|_| !key.silent).map(|(_, waits)| *waits);
        Some(waits.unwrap_or(Waits::Short))
    }

    fn grace_ms(&self, key: &DownKey) -> u64 {
        let over_ms = key.up.map_or(0, |up| up.at_ms + SHORT_GRACE_MS);
        let late_ms = match over_ms <= self.heard_ms {
            true => 0,
            false => self.late_ms,
        };
        match self.waits(key) {
            Some(Waits::No) => 0,
            Some(Waits::Short) => SHORT_GRACE_MS + late_ms,
            Some(Waits::Long) | None => GRACE_MS,
        }
    }

    /// `key` is up: a press of it is a bounce for a while.
    fn went_up(&mut self, key: DownKey) {
        let at_once = self.waits(&key) == Some(Waits::No);
        let quiet = key.up.and_then(|up| match up.followed {
            // It would have taken the release back but for what came between.
            true => Some(up.at_ms + GRACE_MS),
            // One that only time made count may have bounced, as a report says
            // that comes after it.
            false => (at_once || !up.settled).then_some(up.at_ms + SHORT_GRACE_MS),
        });
        let until = (key.since_ms + BOUNCE_MS).max(quiet.unwrap_or_default());
        let passes_over = self.notices
            && self.waits(&key) == Some(Waits::Long)
            && (!key.held_back || self.passes_over_noticed);
        let until = until.max(match (passes_over, key.up) {
            (true, Some(up)) => up.at_ms + NOTICED_MS + 1,
            _ => 0,
        });
        self.lately.push(WentUp {
            passes_over,
            up_ms: key.up.map_or(until, |up| up.at_ms),
            since_ms: key.since_ms,
            keys: key.keys,
            quiet_ms: until,
        });
    }

    /// Takes in what was reported. Hand in every report there is before
    /// asking for the events: a release's grace counts the press behind it.
    pub fn report(&mut self, report: Report) {
        self.press(report, Again::HeldOn);
    }

    /// [`Self::report`] of a press that means `again` if its key counts as
    /// down and nothing says whether it is a repeat.
    pub fn press(&mut self, report: Report, again: Again) {
        if report.own {
            return;
        }
        let Some(keys) = Keys::of(&report.keys) else {
            return;
        };
        self.last_ms = self.last_ms.max(report.at_ms);
        let at_ms = self.last_ms;
        self.heard_until(at_ms);
        self.waiting
            .push_back((Report { at_ms, ..report }, keys, again));
    }

    /// The next event by `now_ms`, if there is one. `hold_ms` says for a key
    /// that is down, named as its press was reported, which hold time the
    /// workflow waits for in the state it is in now; `None` where it waits
    /// for none.
    pub fn next(&mut self, now_ms: u64, hold_ms: impl Fn(&str) -> Option<u64>) -> Option<KeyEvent> {
        self.keep_to(now_ms);
        loop {
            // What time brings before the next report comes before it.
            let until = self.waiting.front().map_or(now_ms, |(next, ..)| next.at_ms);
            self.forget_silently_up(until);
            match self.due(&hold_ms) {
                Some((Due::Hold(index, at), ready)) if ready <= until => {
                    self.down[index].hold = Hold::Passed;
                    let name = self.down[index].name.clone();
                    return Some(self.tell(KeyOn::Hold, name, at));
                }
                Some((Due::Release(index, up), ready)) if ready <= until => {
                    let key = self.down.remove(index);
                    let name = key.name.clone();
                    self.went_up(key);
                    return Some(self.tell(KeyOn::Release, name, up.at_ms));
                }
                _ => {}
            }
            if self.settles_releases() {
                continue;
            }
            let (report, keys, again) = self.waiting.pop_front()?;
            if let Some(event) = self.take(report, keys, again) {
                return Some(event);
            }
        }
    }

    /// The earliest moment to ask [`next`](Self::next) again, where nothing
    /// is reported before; `None` while only a report can bring an event or
    /// change what is [`down`](Self::down).
    pub fn next_due(&self, hold_ms: impl Fn(&str) -> Option<u64>) -> Option<u64> {
        if let Some((next, ..)) = self.waiting.front() {
            return Some(next.at_ms);
        }
        let event = self.due(&hold_ms).map(|(_, ready)| ready);
        let read = (self.down.iter().any(|key| key.unheard)).then(|| self.asked_ms + READ_EVERY_MS);
        // A key let go of brings no event, but it is down until it is up.
        let silent = self.down.iter().filter(|key| key.silent);
        let gone = silent.filter_map(|key| Some(key.up?.at_ms + self.grace_ms(key)));
        event.into_iter().chain(read).chain(gone).min()
    }

    /// The combinations that are down, named as their presses were reported:
    /// their shortcuts stay registered until they are up. With those let go
    /// of, whose repeats must not reach the app in front.
    pub fn down(&self) -> Vec<&str> {
        self.down.iter().map(|key| key.name.as_str()).collect()
    }

    /// Whether a release was reported that may still be taken back.
    pub fn is_going_up(&self) -> bool {
        let mut keys = self.down.iter().filter(|key| !key.silent);
        keys.any(|key| key.up.is_some_and(|up| !up.settled))
    }

    /// Those keys went up for good: the next press only means what it does
    /// because they did (`bounce`), so nothing waits for them any more.
    pub fn they_went_up(&mut self) {
        let keys = self.down.iter_mut().filter(|key| !key.silent);
        for up in keys.filter_map(|key| key.up.as_mut()) {
            up.followed |= !up.settled;
            up.settled = true;
        }
    }

    /// The keys to read, every [`READ_EVERY_MS`] and before a press is
    /// handed in: one that is up, or can't be read, is reported
    /// [`What::Up`]. One still down needs no report.
    pub fn to_read(&self) -> Vec<&str> {
        let unheard = self.down.iter().filter(|key| key.unheard);
        unheard.map(|key| key.name.as_str()).collect()
    }

    /// The workflow counts every key that is down as up from now on (a
    /// cancel, the way back to rest).
    pub fn let_go_all(&mut self) {
        for key in &mut self.down {
            key.silent = true;
        }
    }

    /// The workflow counts the key of `keys` as up from now on.
    pub fn let_go(&mut self, keys: &str) {
        if let Some(index) = Keys::of(keys).and_then(|keys| self.index_of(&keys)) {
            self.down[index].silent = true;
        }
    }

    /// When the key of `keys`, which is down, was pressed; none once its
    /// release was reported.
    pub fn down_since(&self, keys: &str) -> Option<u64> {
        let key = &self.down[self.index_of(&Keys::of(keys)?)?];
        key.up.is_none().then_some(key.since_ms)
    }

    /// The press of `keys` at `pressed_ms`, if that key is down, counts from
    /// `from_ms` on: it is known by now that it lasts no longer than that says.
    pub fn counts_from(&mut self, keys: &str, pressed_ms: u64, from_ms: u64) {
        if let Some(index) = Keys::of(keys).and_then(|keys| self.index_of(&keys)) {
            let key = &mut self.down[index];
            if key.since_ms == pressed_ms {
                key.since_ms = from_ms;
            }
        }
    }

    /// Nothing happened after `now_ms`: a report stamped later counts now, and
    /// where the clock itself went back since it was asked last, everything
    /// goes back with it, so that what is under way keeps its length.
    fn keep_to(&mut self, now_ms: u64) {
        let back = self.asked_ms.saturating_sub(now_ms);
        self.asked_ms = now_ms;
        if back > 0 {
            let ups = self.down.iter_mut().filter_map(|key| key.up.as_mut());
            for at_ms in ups.map(|up| &mut up.at_ms) {
                *at_ms = at_ms.saturating_sub(back);
            }
            let moments = self.down.iter_mut();
            let presses = moments
                .flat_map(|key| [&mut key.since_ms, &mut key.pressed_ms, &mut key.itself_ms]);
            let lately = self.lately.iter_mut();
            let lately =
                lately.flat_map(|key| [&mut key.since_ms, &mut key.up_ms, &mut key.quiet_ms]);
            for at_ms in presses.chain(lately).chain([&mut self.told_ms]) {
                *at_ms = at_ms.saturating_sub(back);
            }
        }
        for (report, ..) in &mut self.waiting {
            report.at_ms = report.at_ms.min(now_ms);
        }
        self.last_ms = self.last_ms.min(now_ms);
        self.heard_ms = self.heard_ms.min(now_ms);
    }

    /// Those let go of that are really up by `now_ms`; like any key that went
    /// up, they may still bounce.
    fn forget_silently_up(&mut self, now_ms: u64) {
        let mut index = 0;
        while let Some(key) = self.down.get(index) {
            if key.is_silently_up(now_ms, self.grace_ms(key)) {
                let key = self.down.remove(index);
                self.went_up(key);
            } else {
                index += 1;
            }
        }
    }

    fn index_of(&self, keys: &Keys) -> Option<usize> {
        self.down.iter().position(|key| key.keys.same_key(keys))
    }

    /// The event `on` of the key `name`, at `at_ms` or at the moment of the
    /// event before it.
    fn tell(&mut self, on: KeyOn, keys: String, at_ms: u64) -> KeyEvent {
        // A hold time that passed long ago, for a state that waits for it now.
        let at_ms = match on {
            KeyOn::Hold => at_ms.max(self.told_ms),
            _ => at_ms,
        };
        self.told_ms = at_ms;
        self.last_ms = self.last_ms.max(at_ms);
        KeyEvent {
            on,
            keys,
            at_ms,
            lost: false,
        }
    }

    /// What time brings next to the keys that are down, and from when on it
    /// counts. The hold times and releases come by the moment they passed or
    /// went up: a release that may still be taken back holds up the hold times
    /// after it. Only one that waits whatever other keys do holds up nothing.
    fn due(&self, hold_ms: &impl Fn(&str) -> Option<u64>) -> Option<(Due, u64)> {
        let keys = self.down.iter().enumerate().filter(|(_, key)| !key.silent);
        let holds = keys.clone().filter_map(|(index, key)| {
            let clock = (key.hold == Hold::Clock).then(|| hold_ms(&key.name));
            let at = key.since_ms + clock.flatten()?;
            let is_up = key.up.is_some_and(|up| up.at_ms < at);
            (!is_up).then_some((Due::Hold(index, at), at))
        });
        let releases = keys.filter_map(|(index, key)| {
            let up = key.up?;
            let waits = if up.settled { 0 } else { self.grace_ms(key) };
            Some((Due::Release(index, up), up.at_ms + waits))
        });
        let alone = |due: &Due| match due {
            Due::Release(index, up) => !up.settled && self.waits_alone(&self.down[*index]),
            Due::Hold(..) => false,
        };
        let (alone, others): (Vec<_>, Vec<_>) =
            holds.chain(releases).partition(|(due, _)| alone(due));
        // Of the same moment the hold times first, the older press's first,
        // and the releases as they were reported.
        let first = others.into_iter().min_by_key(|(due, _)| match due {
            Due::Hold(index, at) => (*at, 0, *index as u64),
            Due::Release(_, up) => (up.at_ms, 1, up.order),
        });
        let waiting = alone.into_iter().min_by_key(|(_, ready)| *ready);
        // The wait for a report on its way doesn't change the order: a release
        // whose own time is over first counts first, at the latest with the other.
        match (first, waiting) {
            (Some((due @ Due::Release(_, up), ready)), Some((_, alone)))
                if up.at_ms + SHORT_GRACE_MS <= alone =>
            {
                Some((due, ready.min(alone)))
            }
            (first, waiting) => first.into_iter().chain(waiting).min_by_key(|(_, at)| *at),
        }
    }

    /// Whether the release of `key` waits whatever other keys do.
    fn waits_alone(&self, key: &DownKey) -> bool {
        self.waits(key) == Some(Waits::Long)
    }

    /// Whether the next report brings an event of its own, or may once the
    /// workflow heard of a release before it that could still be taken back:
    /// that one counts now, so that nothing overtakes it.
    fn settles_releases(&mut self) -> bool {
        let Some((next, keys, again)) = self.waiting.front() else {
            return false;
        };
        let key = self.index_of(keys).map(|index| &self.down[index]);
        let brings_one = match next.what {
            What::Down(down) => match self.what_press(down, keys, next.at_ms, *again) {
                Press::New | Press::AfterLost(_) | Press::AfterUp | Press::HeldOn => true,
                Press::PassedOver(..) | Press::Anew(_) => true,
                Press::TakesBack(_) | Press::Bounce(_) | Press::Nothing => false,
            },
            What::Held => key.is_some_and(DownKey::takes_reported_hold),
            What::Up => key.is_some_and(|key| key.held_back && !key.silent && key.up.is_none()),
            What::Unheard => false,
        };
        if !brings_one {
            return false;
        }
        let own = self.index_of(keys);
        let settles = |(index, key): &(usize, &DownKey)| {
            let waits = key.up.is_some_and(|up| !up.settled);
            waits && !key.silent && (own == Some(*index) || !self.waits_alone(key))
        };
        let keys = self.down.iter().enumerate();
        let settling: Vec<usize> = keys.filter(settles).map(|(index, _)| index).collect();
        for index in &settling {
            if let Some(up) = self.down[*index].up.as_mut() {
                up.settled = true;
            }
        }
        !settling.is_empty()
    }

    /// What a press of `keys` at `at_ms` is, which means `again` if they are
    /// down.
    fn what_press(&self, down: Down, keys: &Keys, at_ms: u64, again: Again) -> Press {
        let bounces = |until_ms: u64| !down.held_back && at_ms < until_ms;
        let Some(index) = self.index_of(keys) else {
            if down.repeat == Repeat::Yes {
                return Press::Nothing;
            }
            let mut lately = self.lately.iter();
            let bounced = lately.find(|key| {
                let bounces = match self.is_noticed(key.since_ms, key.up_ms, at_ms) {
                    true => key.passes_over,
                    false => bounces(key.quiet_ms),
                };
                key.keys.same_key(keys) && bounces
            });
            return bounced.map_or(Press::New, |key| {
                Press::Bounce(key.quiet_ms.saturating_sub(BOUNCE_MS))
            });
        };
        let key = &self.down[index];
        if let Some(up) = key.up {
            let another = key.keys != *keys;
            let noticed = self.is_noticed(key.since_ms, up.at_ms, at_ms);
            // Where its release ends the recording, the key pressed again goes on
            // holding that.
            let goes_on = !another && self.waits_alone(key);
            let is_one = match noticed || self.each_press_counts {
                true => !goes_on,
                false => another && at_ms >= up.at_ms + AT_ONCE_MS,
            };
            return match is_one && !up.settled {
                // The workflow hears nothing of the release of a key let go of.
                true if key.silent => Press::AfterLost(index),
                true => Press::AfterUp,
                false => Press::TakesBack(index),
            };
        }
        // Read and found down before this press was handed in: held on.
        let bounces = bounces(key.since_ms + BOUNCE_MS);
        if down.repeat == Repeat::Yes || key.unheard || bounces {
            return Press::Nothing;
        }
        if down.repeat == Repeat::Unknown {
            let quiet = |ms: u64| at_ms >= key.pressed_ms + ms;
            let itself_quiet = |ms: u64| at_ms >= key.itself_ms + ms;
            return match again {
                Again::ReleaseFirst { after_ms } if quiet(after_ms) => Press::AfterLost(index),
                Again::HeldOn | Again::TheMissingRelease { .. } | Again::ReleaseFirst { .. } => {
                    Press::Nothing
                }
                Again::OnlyTheRelease { after_ms } | Again::EveryMissingRelease { after_ms }
                    if !itself_quiet(after_ms) =>
                {
                    Press::Nothing
                }
                _ if !quiet(QUIET_MS) => Press::Nothing,
                Again::Anew => Press::Anew(index),
                again => Press::PassedOver(index, again),
            };
        }
        // A key let go of has nothing to hold on to.
        if self.lost_release == LostRelease::StillHeld && !key.silent {
            return Press::HeldOn;
        }
        Press::AfterLost(index)
    }

    fn take(&mut self, report: Report, keys: Keys, again: Again) -> Option<KeyEvent> {
        let at_ms = report.at_ms;
        match report.what {
            What::Down(down) => match self.pressed(down, &keys, at_ms, again) {
                Press::New => Some(self.press_down(report, down, keys)),
                Press::TakesBack(index) => {
                    self.down[index].up = None;
                    None
                }
                Press::AfterLost(index) if self.down[index].silent => {
                    self.down.remove(index);
                    Some(self.press_down(report, down, keys))
                }
                Press::AfterLost(index) => {
                    let lost = self.down.remove(index);
                    // The press is looked at anew, of a key that is up.
                    self.waiting.push_front((report, keys, again));
                    Some(KeyEvent {
                        lost: true,
                        ..self.tell(KeyOn::Release, lost.name, at_ms)
                    })
                }
                Press::Anew(index) => {
                    let key = &mut self.down[index];
                    key.since_ms = at_ms;
                    key.hold = Hold::of(down);
                    let name = key.name.clone();
                    Some(self.tell(KeyOn::Again, name, at_ms))
                }
                Press::PassedOver(index, again) => {
                    self.down[index].passes_over = Some(match again {
                        Again::AtItsRelease => PassesOver::Till(Some((report, keys))),
                        Again::OnlyTheRelease { .. } => PassesOver::Till(None),
                        Again::EveryMissingRelease { .. } => PassesOver::TillEveryOne,
                        _ => PassesOver::Always,
                    });
                    None
                }
                Press::Bounce(since_ms) => {
                    // Until it is up its repeats are no press either.
                    self.down.push(DownKey {
                        since_ms,
                        silent: true,
                        ..DownKey::of(report, down, keys)
                    });
                    None
                }
                // Its release was settled and told before it is taken.
                Press::AfterUp | Press::HeldOn | Press::Nothing => None,
            },
            What::Held => {
                let index = self.index_of(&keys)?;
                if !self.down[index].takes_reported_hold() {
                    return None;
                }
                self.down[index].hold = Hold::Passed;
                let name = self.down[index].name.clone();
                Some(self.tell(KeyOn::Hold, name, at_ms))
            }
            What::Up => {
                let index = self.index_of(&keys)?;
                // Where the release ends a recording, only that of the
                // combination that is down is one, not that of another one
                // reported meanwhile.
                let key = &self.down[index];
                let other = key.others.iter().position(|other| *other == keys);
                let only = self.only_its_own_release || self.waits(key) == Some(Waits::Long);
                if let Some(other) = other.filter(|_| only) {
                    let key = &mut self.down[index];
                    key.others.remove(other);
                    key.passes_over = None;
                    return None;
                }
                match self.down[index].passes_over.take() {
                    Some(PassesOver::Always) => return None,
                    Some(PassesOver::TillEveryOne) => {
                        let order = &mut self.reported_up;
                        for key in self.down.iter_mut().rev().filter(|key| key.up.is_none()) {
                            *order += 1;
                            key.up = Some(Up {
                                at_ms,
                                settled: true,
                                followed: false,
                                order: *order,
                            });
                        }
                        return None;
                    }
                    Some(PassesOver::Till(press)) => {
                        let lost = self.down.remove(index);
                        if let Some((press, pressed)) = press {
                            let press = Report { at_ms, ..press };
                            self.waiting.push_front((report, keys, Again::HeldOn));
                            self.waiting.push_front((press, pressed, Again::HeldOn));
                        }
                        return Some(KeyEvent {
                            lost: true,
                            ..self.tell(KeyOn::Release, lost.name, at_ms)
                        });
                    }
                    None => {}
                }
                self.reported_up += 1;
                let order = self.reported_up;
                let waits = self.waits_though_held_back && self.waits_alone(&self.down[index]);
                let key = &mut self.down[index];
                key.unheard = false;
                let settled = key.held_back && !waits;
                key.up.get_or_insert(Up {
                    at_ms,
                    settled,
                    followed: false,
                    order,
                });
                None
            }
            What::Unheard => {
                let index = self.index_of(&keys)?;
                let key = &mut self.down[index];
                key.unheard = key.up.is_none();
                // Whoever doesn't hear the key doesn't measure it either.
                if key.unheard && key.hold == Hold::Library {
                    key.hold = Hold::Clock;
                }
                None
            }
        }
    }

    /// [`Self::what_press`], noted on the key where it is down.
    fn pressed(&mut self, down: Down, keys: &Keys, at_ms: u64, again: Again) -> Press {
        let press = self.what_press(down, keys, at_ms, again);
        if let Some(index) = self.index_of(keys) {
            let key = &mut self.down[index];
            let quiet_ms = at_ms.saturating_sub(key.itself_ms);
            let missing = match again {
                Again::TheMissingRelease { after_ms } => quiet_ms >= after_ms,
                _ => matches!(press, Press::PassedOver(..)),
            };
            key.pressed_ms = at_ms;
            if key.keys == *keys {
                key.itself_ms = at_ms;
            }
            let own = key.keys.modifiers();
            let more = key.keys != *keys && keys.modifiers() & own == own;
            if more && !missing && !key.others.contains(keys) {
                key.others.push(keys.clone());
            }
        }
        press
    }

    fn press_down(&mut self, report: Report, down: Down, keys: Keys) -> KeyEvent {
        let (name, at_ms) = (report.keys.clone(), report.at_ms);
        self.lately.retain(|key| at_ms < key.quiet_ms);
        self.down.push(DownKey::of(report, down, keys));
        self.tell(KeyOn::Press, name, at_ms)
    }
}

impl Hold {
    fn of(down: Down) -> Self {
        match down.hold_reported {
            true => Self::Library,
            false => Self::Clock,
        }
    }
}

impl DownKey {
    fn of(report: Report, down: Down, keys: Keys) -> Self {
        Self {
            name: report.keys,
            keys,
            since_ms: report.at_ms,
            pressed_ms: report.at_ms,
            itself_ms: report.at_ms,
            passes_over: None,
            hold: Hold::of(down),
            held_back: down.held_back,
            silent: false,
            unheard: false,
            others: Vec::new(),
            up: None,
        }
    }

    /// Whether it is let go of and really up by `now_ms`.
    fn is_silently_up(&self, now_ms: u64, grace_ms: u64) -> bool {
        self.silent && self.up.is_some_and(|up| up.is_over(now_ms, grace_ms))
    }

    /// Whether a hold time the library reports is this press's.
    fn takes_reported_hold(&self) -> bool {
        self.hold == Hold::Library && !self.silent && self.up.is_none()
    }
}

impl Up {
    /// Whether no press takes it back any more at `now_ms`.
    fn is_over(&self, now_ms: u64, grace_ms: u64) -> bool {
        self.settled || now_ms >= self.at_ms + grace_ms
    }
}

#[cfg(test)]
mod tests;
