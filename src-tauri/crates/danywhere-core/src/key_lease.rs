//! The keys a person types with are only on loan. While a recording ends on
//! any other key ([`any_other_key`](crate::workflow::any_other_key)), every
//! key that writes is taken from the app in front. Whatever hangs then,
//! nobody could type any more until the program ends: the worst there is
//! here. So a thread of its own asks everybody a press goes through whether
//! they are still there ([`Part`]), and where one doesn't answer in time it
//! gives every key back that is taken without ⌃, ⌥ or ⌘, itself and past all
//! of them ([`Way::let_go`]); Escape and an end on ↩ are among them. Once all
//! answer again the keys are taken anew ([`Way::back`]): the recording runs
//! on, its keys count as before, and a press from before they were given back
//! isn't made up for ([`KeyLease::came_too_late`]).
//!
//! The main thread is none of those asked: no key of these goes through it,
//! and an open menu may hold it for as long as somebody likes. That is why
//! any other key isn't offered through the system's shortcuts, which the main
//! thread alone gives back.
//!
//! What this can't help is the whole program standing still, this thread too.
//! macOS and Windows then drop a listener that doesn't answer by themselves;
//! Linux doesn't, so any other key isn't offered there either
//! (`workflow/any-other-key.json`).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::key_combo::registration::has_typing_guard;
use crate::key_combo::Hotkey;
use crate::settings::ShortcutBinding;
use crate::workflow::decide::is_binding_of_other;

/// How often each part is asked, once it answered.
pub const ASK_EVERY: Duration = Duration::from_millis(500);
/// How long an answer may take. The flow opens the microphone on its thread,
/// which may take a second.
pub const ANSWERS_WITHIN: Duration = Duration::from_millis(1_500);
/// How much longer it may take whoever registers many keys, each of which that
/// goes through is a sign of life.
pub const REGISTERS_WITHIN: Duration = Duration::from_secs(5);
/// How often the thread looks.
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// Looks further apart than this say that the program or the computer slept,
/// and the others with it.
const SLEPT: Duration = Duration::from_millis(1_000);

/// Whoever a press goes through, and the keys as they are taken and given
/// back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The dictation's flow, which says what a press does.
    Flow,
    /// The thread that registers the shortcuts.
    Registration,
    /// The one that hears the keyboard library.
    Keyboard,
}

const PARTS: [Part; 3] = [Part::Flow, Part::Registration, Part::Keyboard];

/// What a part runs to answer.
pub type Answer = Box<dyn FnOnce() + Send>;

/// The way to the parts and to the keys.
pub trait Way: Send + Sync + 'static {
    /// Has `part` run `answer` on its thread after what it was asked before;
    /// never waits for it.
    fn ask(&self, part: Part, answer: Answer);
    /// Gives `keys` back to the app in front without any of the parts, and
    /// waits for none of them for long; whether they are off now, else it is
    /// asked again. Some may be off already.
    fn let_go(&self, keys: &[ShortcutBinding]) -> bool;
    /// Every part answers again: `keys` are off, and those wanted now are to be
    /// taken; never waits for it.
    fn back(&self, keys: Vec<ShortcutBinding>);
}

/// The keys on loan. The app keeps one; a copy is the same one.
#[derive(Clone)]
pub struct KeyLease(Arc<Inner>);

struct Inner {
    way: Box<dyn Way>,
    table: Mutex<Table>,
    /// Tests look themselves ([`KeyLease::look`]); no thread does.
    by_hand: bool,
}

#[derive(Default)]
struct Table {
    /// Those taken, by their binding.
    taken: BTreeMap<String, ShortcutBinding>,
    /// Those given up since this moment, which the keyboard library's thread
    /// may still have to carry out.
    leaving: Vec<(String, Instant)>,
    parts: [Asked; PARTS.len()],
    /// A registration went through.
    moved: Option<Instant>,
    looked: Option<Instant>,
    given_back: Option<GivenBack>,
    /// When keys were last given back.
    void_until: Option<Instant>,
    watching: bool,
}

/// What a part was asked.
#[derive(Default)]
struct Asked {
    /// The question that is open.
    open: Option<Question>,
    /// When the last one it answered was asked.
    answered: Option<Instant>,
}

/// A question to a part that isn't answered yet.
struct Question {
    since: Instant,
    answered: Arc<AtomicBool>,
    /// The computer slept meanwhile and it was counted anew: once only, or
    /// under load, where each look comes late, nobody would ever be silent.
    counted_anew: bool,
}

/// The keys given back, until every part answers again.
struct GivenBack {
    at: Instant,
    keys: Vec<ShortcutBinding>,
    /// They are off, as far as the way to them says.
    off: bool,
}

/// Whether a person types with `keys`: a key without ⌃, ⌥ or ⌘.
fn types(keys: &str) -> bool {
    !has_typing_guard(keys) && keys.parse::<Hotkey>().is_ok_and(|keys| keys.key.is_some())
}

/// What a look came to, done once nothing is locked.
enum Next {
    Nothing,
    Ask(Vec<(Part, Arc<AtomicBool>)>),
    /// With whoever was silent, where it is the first try.
    LetGo(Vec<ShortcutBinding>, Vec<Part>),
    Back(Vec<ShortcutBinding>),
    /// No key is taken as any other key.
    Over,
}

impl KeyLease {
    pub fn new(way: impl Way) -> Self {
        Self::with(way, false)
    }

    /// [`Self::new`] without a thread: the caller looks.
    #[cfg(any(test, feature = "test-support"))]
    pub fn by_hand(way: impl Way) -> Self {
        Self::with(way, true)
    }

    fn with(way: impl Way, by_hand: bool) -> Self {
        Self(Arc::new(Inner {
            way: Box::new(way),
            table: Mutex::default(),
            by_hand,
        }))
    }

    fn table(&self) -> MutexGuard<'_, Table> {
        let table = self.0.table.lock();
        table.unwrap_or_else(PoisonError::into_inner)
    }

    /// `binding` is about to be registered: whether it may be. No key a person
    /// types with is while they are given back.
    pub fn takes(&self, binding: &ShortcutBinding, now: Instant) -> bool {
        let mut table = self.table();
        table.moved = Some(now);
        if !types(&binding.current_binding) {
            return true;
        }
        if table.given_back.is_some() {
            return false;
        }
        let begins = is_binding_of_other(&binding.id) && !table.watching;
        if begins && !self.0.by_hand && !self.watch() {
            // Nobody would give it back.
            return false;
        }
        if begins {
            table.watching = true;
            table.looked = None;
        }
        table.leaving.retain(|(id, _)| *id != binding.id);
        let (id, taken) = (binding.id.clone(), binding.clone());
        table.taken.insert(id, taken);
        true
    }

    /// The binding `id` was let go of, or wasn't registered after all, as far
    /// as the keyboard library's thread got to it.
    pub fn gives_up(&self, id: &str, now: Instant) {
        let mut table = self.table();
        table.moved = Some(now);
        if table.taken.contains_key(id) {
            table.leaving.push((id.to_string(), now));
        }
    }

    /// Whether the binding `id` was given back: nothing of it is left to let go
    /// of.
    pub fn is_off(&self, id: &str) -> bool {
        let table = self.table();
        let mut off = table.given_back.iter().flat_map(|given| &given.keys);
        off.any(|key| key.id == id)
    }

    /// Whether a press of `keys` at `at` is one of before the keys were given
    /// back, which somebody who hung comes to only now.
    pub fn came_too_late(&self, keys: &str, at: Instant) -> bool {
        self.table().void_until.is_some_and(|until| at <= until) && types(keys)
    }

    /// One look at `now`: whether another one is needed.
    pub fn look(&self, now: Instant) -> bool {
        let next = self.table().look(now);
        match next {
            Next::Nothing => {}
            Next::Ask(parts) => {
                for (part, answered) in parts {
                    let answer = move || answered.store(true, Ordering::SeqCst);
                    self.0.way.ask(part, Box::new(answer));
                }
            }
            Next::LetGo(keys, silent) => {
                // First of all, and past our own lock: whoever writes the log
                // may be the one who hangs.
                let off = self.0.way.let_go(&keys);
                if let Some(given) = self.table().given_back.as_mut() {
                    given.off = off;
                }
                if !silent.is_empty() {
                    log::error!(
                        "No answer from {silent:?} while {} keys are taken; given back: {off}",
                        keys.len()
                    );
                }
            }
            Next::Back(keys) => {
                // One that was on its way as they were given back is there by
                // now: whoever registers answered since.
                let _ = self.0.way.let_go(&keys);
                self.0.way.back(keys);
                log::info!("Everybody answers again: the keys are taken anew");
            }
            Next::Over => return false,
        }
        true
    }

    /// Starts the thread; whether it runs.
    fn watch(&self) -> bool {
        let watcher = Watcher(self.clone());
        let looks = move || {
            // The first look waits for the table, which `takes` holds as it
            // starts this.
            while watcher.0.look(Instant::now()) {
                std::thread::sleep(LOOK_EVERY);
            }
        };
        let thread = std::thread::Builder::new().name("key-lease".into());
        thread.spawn(looks).is_ok()
    }

    /// The thread died: nobody would give a key back any more. Those taken as
    /// any other key go at once, and the next one starts another thread.
    fn died(&self) {
        let keys: Vec<ShortcutBinding> = {
            let mut table = self.table();
            table.watching = false;
            table.parts = Default::default();
            let taken = std::mem::take(&mut table.taken).into_iter();
            let (others, rest): (BTreeMap<_, _>, _) =
                taken.partition(|(id, _)| is_binding_of_other(id));
            table.taken = rest;
            others.into_values().collect()
        };
        let _ = self.0.way.let_go(&keys);
    }
}

/// While the thread looks.
struct Watcher(KeyLease);

impl Drop for Watcher {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.died();
        }
    }
}

impl Table {
    fn look(&mut self, now: Instant) -> Next {
        let slept = self.looked.is_some_and(|last| now > last + SLEPT);
        self.looked = Some(now);
        for (part, asked) in PARTS.iter().zip(&mut self.parts) {
            if let Some(open) = asked
                .open
                .as_mut()
                .filter(|open| slept && !open.counted_anew)
            {
                open.since = now;
                open.counted_anew = true;
            }
            let is_answered = |open: &mut Question| open.answered.load(Ordering::SeqCst);
            let Some(Question { since, .. }) = asked.open.take_if(is_answered) else {
                continue;
            };
            asked.answered = Some(since);
            if *part == Part::Keyboard {
                // What it was to let go of before that question is off.
                let off = self.leaving.extract_if(.., |(_, gone)| *gone <= since);
                off.for_each(|(id, _)| {
                    self.taken.remove(&id);
                });
            }
        }
        if let Some(given) = &self.given_back {
            let since = given.at;
            let answers = |asked: &Asked| asked.answered.is_some_and(|asked| asked >= since);
            if self.parts.iter().all(answers) {
                let given = self.given_back.take();
                return Next::Back(given.map(|given| given.keys).unwrap_or_default());
            }
            if !given.off {
                return Next::LetGo(given.keys.clone(), Vec::new());
            }
        } else {
            if !self.taken.keys().any(|id| is_binding_of_other(id)) {
                self.parts = Default::default();
                self.watching = false;
                return Next::Over;
            }
            let silent = self.silent(now);
            if !silent.is_empty() {
                let keys: Vec<_> = std::mem::take(&mut self.taken).into_values().collect();
                self.leaving.clear();
                self.void_until = Some(now);
                self.given_back = Some(GivenBack {
                    at: now,
                    keys: keys.clone(),
                    off: false,
                });
                return Next::LetGo(keys, silent);
            }
        }
        let mut asks = Vec::new();
        for (part, asked) in PARTS.into_iter().zip(&mut self.parts) {
            let is_due = asked.answered.is_none_or(|last| now >= last + ASK_EVERY);
            if asked.open.is_none() && is_due {
                let answered = Arc::new(AtomicBool::new(false));
                asked.open = Some(Question {
                    since: now,
                    answered: answered.clone(),
                    counted_anew: false,
                });
                asks.push((part, answered));
            }
        }
        match asks.is_empty() {
            true => Next::Nothing,
            false => Next::Ask(asks),
        }
    }

    /// The parts that leave a question open for too long. Whoever registers
    /// many keys comes to a question only after them; each one that goes
    /// through is an answer too, for [`REGISTERS_WITHIN`].
    fn silent(&self, now: Instant) -> Vec<Part> {
        let parts = PARTS.into_iter().zip(&self.parts);
        let silent = parts.filter(|(part, asked)| {
            let Some(since) = asked.open.as_ref().map(|open| open.since) else {
                return false;
            };
            let moved = self.moved.filter(|_| *part == Part::Registration);
            let sign = since.max(moved.unwrap_or(since));
            now >= sign.min(since + REGISTERS_WITHIN) + ANSWERS_WITHIN
        });
        silent.map(|(part, _)| part).collect()
    }
}

#[cfg(test)]
mod tests;
