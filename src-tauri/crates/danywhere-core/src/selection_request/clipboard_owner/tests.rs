//! The program of a copy, with made-up processes.

use super::*;
use std::collections::HashMap;

const OWN: u32 = 7;

/// Processes by number: program, parent, start.
struct Table(HashMap<u32, ProcessFacts>, std::cell::Cell<usize>);

impl Table {
    fn of(rows: &[(u32, &str, Option<u32>, Option<u64>)]) -> Self {
        Self(
            rows.iter()
                .map(|(pid, exe, parent, started)| {
                    (
                        *pid,
                        ProcessFacts {
                            exe: exe.to_string(),
                            parent: *parent,
                            started: *started,
                        },
                    )
                })
                .collect(),
            std::cell::Cell::new(0),
        )
    }
}

impl Processes for Table {
    fn facts(&self, pid: u32) -> Option<ProcessFacts> {
        self.1.set(self.1.get() + 1);
        self.0.get(&pid).cloned()
    }
}

fn named(exe: &str) -> ClipboardOwner {
    program(exe)
}

#[test]
fn an_ordinary_program_is_itself_and_danywhere_is_its_own() {
    let table = Table::of(&[(20, "Code.exe", Some(1), Some(100))]);
    assert_eq!(owner_of(20, OWN, None, &table), named("Code.exe"));
    assert_eq!(owner_of(OWN, OWN, None, &table), danywhere());
    assert_eq!(owner_of(21, OWN, None, &table), ClipboardOwner::Unknown);
}

#[test]
fn a_copy_in_a_web_view_is_the_application_that_started_it() {
    // olk.exe → msedgewebview2.exe (browser) → msedgewebview2.exe (renderer)
    let table = Table::of(&[
        (10, "olk.exe", Some(1), Some(100)),
        (11, WEB_VIEW, Some(10), Some(110)),
        (12, "MSEdgeWebView2.EXE", Some(11), Some(120)),
    ]);
    assert_eq!(owner_of(11, OWN, None, &table), named("olk.exe"));
    assert_eq!(owner_of(12, OWN, None, &table), named("olk.exe"));
}

#[test]
fn a_copy_in_danywheres_own_web_view_is_danywheres() {
    let table = Table::of(&[
        (OWN, "danywhere.exe", Some(1), Some(100)),
        (30, WEB_VIEW, Some(OWN), Some(110)),
        (31, WEB_VIEW, Some(30), Some(120)),
    ]);
    assert_eq!(owner_of(31, OWN, None, &table), danywhere());
}

#[test]
fn a_parent_that_started_after_its_child_or_cant_be_told_is_not_known() {
    // The web view's application ended and its number went to a newer
    // process.
    let reused = Table::of(&[
        (10, "notepad.exe", Some(1), Some(500)),
        (11, WEB_VIEW, Some(10), Some(110)),
    ]);
    assert_eq!(owner_of(11, OWN, None, &reused), ClipboardOwner::Unknown);
    // A reused number that is DanyWhere's own.
    let reused_own = Table::of(&[
        (OWN, "danywhere.exe", Some(1), Some(500)),
        (11, WEB_VIEW, Some(OWN), Some(110)),
    ]);
    assert_eq!(
        owner_of(11, OWN, None, &reused_own),
        ClipboardOwner::Unknown
    );
    // The parent gone, no parent, or a start that can't be read.
    let gone = Table::of(&[(11, WEB_VIEW, Some(10), Some(110))]);
    assert_eq!(owner_of(11, OWN, None, &gone), ClipboardOwner::Unknown);
    let orphan = Table::of(&[(11, WEB_VIEW, None, Some(110))]);
    assert_eq!(owner_of(11, OWN, None, &orphan), ClipboardOwner::Unknown);
    let no_start = Table::of(&[
        (10, "olk.exe", Some(1), None),
        (11, WEB_VIEW, Some(10), Some(110)),
    ]);
    assert_eq!(owner_of(11, OWN, None, &no_start), ClipboardOwner::Unknown);
}

#[test]
fn a_chain_of_web_views_longer_than_the_limit_is_not_known() {
    let mut rows = vec![(100, "olk.exe", Some(1), Some(0))];
    for at in 0..=UP_TO as u32 {
        rows.push((101 + at, WEB_VIEW, Some(100 + at), Some(u64::from(at) + 1)));
    }
    let table = Table::of(&rows);
    assert_eq!(
        owner_of(101 + UP_TO as u32, OWN, None, &table),
        ClipboardOwner::Unknown
    );
    assert_eq!(owner_of(101, OWN, None, &table), named("olk.exe"));
}

#[test]
fn only_a_web_view_has_the_processes_asked() {
    // Every other program is told by its own name, so no list of every
    // process is made for a copy of an ordinary program.
    let table = Table::of(&[
        (20, "Code.exe", Some(1), Some(100)),
        (10, "olk.exe", Some(1), Some(100)),
        (11, WEB_VIEW, Some(10), Some(110)),
    ]);
    let exe = |pid: u32| table.0.get(&pid).map(|facts| facts.exe.clone());
    assert_eq!(owner_of(20, OWN, exe(20), &table), named("Code.exe"));
    assert_eq!(table.1.get(), 0, "nothing asked of the processes");
    assert_eq!(owner_of(11, OWN, exe(11), &table), named("olk.exe"));
    assert!(table.1.get() > 0, "a web view's parents asked");
}
