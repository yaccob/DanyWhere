//! DanyWhere: the browsers whose `AXEnhancedUserInterface` a request for the
//! selection switched on, noted until it is off again, also across a crash.
//!
//! Chromium makes every page slower while the flag is on, so it must never
//! stay on after DanyWhere is done: a request switches it off once it has
//! read (`super::read_on_request`), the app's end switches off whatever a
//! request still holds ([`SwitchedOn::put_back`] at `RunEvent::Exit`, which a
//! signal's end reaches too), and the note file, written before the flag
//! goes on and rewritten once it is off, lets the next start switch off what
//! a crash or a forced end left on. The next start does so only for a
//! process that still runs as the same application (a process number taken
//! over by another application is left alone).
//!
//! The note holds a line `<process id> <bundle identifier>` per browser,
//! nothing else; it is written whole or not at all, and removed when it
//! would be empty.

use std::path::PathBuf;
use std::sync::Mutex;

/// The browsers whose flag is on, and the note of them.
pub struct SwitchedOn {
    note: Option<PathBuf>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    on: Vec<(i32, String)>,
    /// Put back at the app's end: nothing is switched on any more.
    closed: bool,
}

impl SwitchedOn {
    /// Noting in the file `note` (none: in memory only).
    pub fn new(note: Option<PathBuf>) -> Self {
        Self {
            note,
            state: Mutex::new(State::default()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The flag of the browser `pid` (`id`) is about to go on: noted first.
    /// `false` once the app is ending, and then it mustn't go on.
    pub fn on(&self, pid: i32, id: &str) -> bool {
        let mut state = self.state();
        if state.closed {
            return false;
        }
        if !state.on.iter().any(|(p, _)| *p == pid) {
            state.on.push((pid, id.to_string()));
        }
        self.write(&state.on);
        true
    }

    /// The flag of the browser `pid` is off again.
    pub fn off(&self, pid: i32) {
        let mut state = self.state();
        state.on.retain(|(p, _)| *p != pid);
        self.write(&state.on);
    }

    /// Whether any flag is noted as on, in this run or by one before.
    pub fn any(&self) -> bool {
        !self.state().on.is_empty() || self.noted().next().is_some()
    }

    /// Switches off, with `switch_off`, every flag this run holds and every
    /// one a run before left in the note, for each process `app_of` still
    /// finds running as the noted application; forgets them all and removes
    /// the note. `closing`: the app ends, and no request switches one on
    /// after this.
    pub fn put_back(
        &self,
        app_of: &dyn Fn(i32) -> Option<String>,
        switch_off: &dyn Fn(i32),
        closing: bool,
    ) {
        let mut state = self.state();
        state.closed |= closing;
        let mut all: Vec<(i32, String)> = self.noted().collect();
        for entry in state.on.drain(..) {
            if !all.contains(&entry) {
                all.push(entry);
            }
        }
        for (pid, id) in all {
            match app_of(pid) {
                Some(now) if now.eq_ignore_ascii_case(&id) => {
                    log::info!("Selection: switching {id}'s enhanced accessibility back off");
                    switch_off(pid);
                }
                _ => log::debug!("Selection: {id} (process {pid}) no longer runs"),
            }
        }
        self.write(&[]);
    }

    /// The entries of the note on disk.
    fn noted(&self) -> impl Iterator<Item = (i32, String)> {
        let text = self
            .note
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        text.lines()
            .filter_map(|line| {
                let (pid, id) = line.trim().split_once(' ')?;
                Some((pid.parse().ok()?, id.trim().to_string()))
            })
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn write(&self, on: &[(i32, String)]) {
        let Some(path) = &self.note else {
            return;
        };
        if on.is_empty() {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => log::warn!("Can't remove the note of browser flags ({error})"),
            }
            return;
        }
        let text: String = on.iter().map(|(pid, id)| format!("{pid} {id}\n")).collect();
        let temporary = path.with_extension("partial");
        let written =
            std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, path));
        if let Err(error) = written {
            log::warn!("Can't note a browser's flag ({error}); a crash would leave it on");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn note_in(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("browser_accessibility.txt")
    }

    #[test]
    fn a_flag_is_noted_before_it_goes_on_and_forgotten_once_it_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let switched = SwitchedOn::new(Some(note_in(&dir)));
        assert!(switched.on(9, "com.google.Chrome"));
        assert_eq!(
            std::fs::read_to_string(note_in(&dir)).unwrap(),
            "9 com.google.Chrome\n"
        );
        switched.off(9);
        assert!(!note_in(&dir).exists());
        assert!(!switched.any());
    }

    #[test]
    fn the_next_start_switches_off_what_a_crashed_run_left_on() {
        let dir = tempfile::tempdir().unwrap();
        // The run that crashed: two flags on, never off.
        let crashed = SwitchedOn::new(Some(note_in(&dir)));
        assert!(crashed.on(9, "com.google.Chrome"));
        assert!(crashed.on(10, "com.brave.Browser"));
        drop(crashed);
        // The next start: Chrome still runs as 9; 10 is another app now.
        let next = SwitchedOn::new(Some(note_in(&dir)));
        assert!(next.any());
        let off = RefCell::new(Vec::new());
        next.put_back(
            &|pid| match pid {
                9 => Some("com.google.Chrome".into()),
                10 => Some("com.apple.TextEdit".into()),
                _ => None,
            },
            &|pid| off.borrow_mut().push(pid),
            false,
        );
        assert_eq!(*off.borrow(), vec![9]);
        assert!(!note_in(&dir).exists());
        assert!(!next.any());
        // Not closed: a request may switch one on again.
        assert!(next.on(9, "com.google.Chrome"));
    }

    #[test]
    fn the_end_switches_off_what_a_request_still_holds_and_none_goes_on_after() {
        let switched = SwitchedOn::new(None);
        assert!(switched.on(9, "com.google.Chrome"));
        let off = RefCell::new(Vec::new());
        switched.put_back(
            &|_| Some("com.google.Chrome".into()),
            &|pid| off.borrow_mut().push(pid),
            true,
        );
        assert_eq!(*off.borrow(), vec![9]);
        assert!(!switched.on(9, "com.google.Chrome"));
    }

    #[test]
    fn a_note_that_holds_nonsense_switches_nothing_off() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(note_in(&dir), "garbage\n12\n x y\n").unwrap();
        let switched = SwitchedOn::new(Some(note_in(&dir)));
        switched.put_back(&|_| panic!("no process to look at"), &|_| {}, false);
        assert!(!note_in(&dir).exists());
    }
}
