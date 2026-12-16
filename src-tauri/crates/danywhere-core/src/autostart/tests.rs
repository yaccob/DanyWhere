use super::*;
use crate::log_capture;
use log::Level;
use std::cell::{Cell, RefCell};

/// An entry in memory: there or not, with the answers a test sets for
/// reading, adding and removing it.
struct FakeEntry {
    there: Cell<bool>,
    read_fails: Option<EntryError>,
    remove_fails: Option<EntryError>,
    add_fails: Option<EntryError>,
    calls: RefCell<Vec<&'static str>>,
}

impl FakeEntry {
    fn new(there: bool) -> Self {
        Self {
            there: Cell::new(there),
            read_fails: None,
            remove_fails: None,
            add_fails: None,
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl LoginEntry for FakeEntry {
    fn is_there(&self) -> Result<bool, EntryError> {
        self.calls.borrow_mut().push("is_there");
        match &self.read_fails {
            Some(e) => Err(e.clone()),
            None => Ok(self.there.get()),
        }
    }

    fn add(&self) -> Result<(), EntryError> {
        self.calls.borrow_mut().push("add");
        match &self.add_fails {
            Some(e) => Err(e.clone()),
            None => {
                self.there.set(true);
                Ok(())
            }
        }
    }

    fn remove(&self) -> Result<(), EntryError> {
        self.calls.borrow_mut().push("remove");
        match &self.remove_fails {
            Some(e) => Err(e.clone()),
            None if !self.there.get() => Err(EntryError::NotThere),
            None => {
                self.there.set(false);
                Ok(())
            }
        }
    }
}

/// Runs `bring_in_line` and gives back its result with the lines it logged.
fn apply(entry: &FakeEntry, wanted: bool) -> (Applied, Vec<(Level, String)>) {
    log_capture::start();
    let before = log_capture::mine_with_level().len();
    let applied = bring_in_line(entry, wanted);
    let lines = log_capture::mine_with_level().split_off(before);
    (applied, lines)
}

fn no_access() -> EntryError {
    EntryError::Failed("Access is denied. (os error 5)".to_string())
}

#[test]
fn off_and_not_there_changes_and_logs_nothing() {
    let entry = FakeEntry::new(false);
    let (applied, lines) = apply(&entry, false);
    assert_eq!(applied, Applied::AsItWas);
    assert_eq!(lines, vec![]);
    assert!(!entry.calls.borrow().contains(&"remove"));
}

#[test]
fn off_and_there_removes_it_and_says_so() {
    let entry = FakeEntry::new(true);
    let (applied, lines) = apply(&entry, false);
    assert_eq!(applied, Applied::Removed);
    assert!(!entry.there.get());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].0, Level::Info);
}

#[test]
fn on_and_not_there_adds_it_and_says_so() {
    let entry = FakeEntry::new(false);
    let (applied, lines) = apply(&entry, true);
    assert_eq!(applied, Applied::Added);
    assert!(entry.there.get());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].0, Level::Info);
}

#[test]
fn on_and_there_writes_it_again_and_logs_nothing() {
    let entry = FakeEntry::new(true);
    let (applied, lines) = apply(&entry, true);
    assert_eq!(applied, Applied::AsItWas);
    assert_eq!(lines, vec![]);
    // Written again, so that it names the program where it is now.
    assert!(entry.calls.borrow().contains(&"add"));
}

#[test]
fn removing_what_turns_out_not_to_be_there_logs_nothing() {
    // Read as there, gone by the time it is removed.
    let mut entry = FakeEntry::new(true);
    entry.remove_fails = Some(EntryError::NotThere);
    let (applied, lines) = apply(&entry, false);
    assert_eq!(applied, Applied::AsItWas);
    assert_eq!(lines, vec![]);
}

#[test]
fn removing_that_fails_and_leaves_no_entry_logs_nothing() {
    // An adapter that can't tell the reason: the entry is asked again.
    let mut entry = FakeEntry::new(true);
    entry.remove_fails = Some(EntryError::Failed("gone meanwhile".to_string()));
    struct GoneOnRemove(FakeEntry);
    impl LoginEntry for GoneOnRemove {
        fn is_there(&self) -> Result<bool, EntryError> {
            self.0.is_there()
        }
        fn add(&self) -> Result<(), EntryError> {
            self.0.add()
        }
        fn remove(&self) -> Result<(), EntryError> {
            self.0.there.set(false);
            self.0.remove()
        }
    }
    let gone = GoneOnRemove(entry);
    log_capture::start();
    let before = log_capture::mine_with_level().len();
    let applied = bring_in_line(&gone, false);
    let lines = log_capture::mine_with_level().split_off(before);
    assert_eq!(applied, Applied::AsItWas);
    assert_eq!(lines, vec![]);
}

#[test]
fn removing_without_access_warns_once_with_the_reason() {
    let mut entry = FakeEntry::new(true);
    entry.remove_fails = Some(no_access());
    let (applied, lines) = apply(&entry, false);
    assert_eq!(
        applied,
        Applied::Failed {
            wanted: false,
            reason: "Access is denied. (os error 5)".to_string()
        }
    );
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].0, Level::Warn);
    assert!(lines[0].1.contains("Access is denied"), "{lines:?}");
}

#[test]
fn adding_without_access_warns_once_with_the_reason() {
    let mut entry = FakeEntry::new(false);
    entry.add_fails = Some(no_access());
    let (applied, lines) = apply(&entry, true);
    assert!(matches!(applied, Applied::Failed { wanted: true, .. }));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].0, Level::Warn);
    assert!(lines[0].1.contains("Access is denied"), "{lines:?}");
}

#[test]
fn an_entry_that_cannot_be_read_is_removed_all_the_same() {
    let mut entry = FakeEntry::new(true);
    entry.read_fails = Some(no_access());
    let (applied, lines) = apply(&entry, false);
    assert_eq!(applied, Applied::Removed);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].0, Level::Info);
}

#[test]
fn an_entry_that_cannot_be_read_nor_removed_warns() {
    let mut entry = FakeEntry::new(true);
    entry.read_fails = Some(no_access());
    entry.remove_fails = Some(no_access());
    let (applied, lines) = apply(&entry, false);
    assert!(matches!(applied, Applied::Failed { wanted: false, .. }));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].0, Level::Warn);
}
