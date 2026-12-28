//! Every setting reset and the backup of before brought back: what a person
//! built before the reset is there again as it was, running or one press of
//! "Previous State" away, and what they built last between the two is one
//! press away, whatever took its place meanwhile.

use super::*;
use crate::settings::reset::testing::MemoryBackup;
use crate::settings::reset::{reset_all, restore};

/// Where what the person built before the reset stands then: with an end
/// given to the defaults after the templates, the profile's behind what
/// DanyWhere made of its template, while the defaults run what that end
/// built.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Before {
    Runs,
    BehindATemplate,
    BehindATemplateAndADefault,
}

/// What they do in the defaults after the reset, which leaves no profile.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Since {
    Nothing,
    Drawn,
    DrawnThenATemplate,
    DrawnThenAnEndInTheList,
    EndInTheList,
    EndInTheListThenATemplate,
}

/// Builds in `scope` and lets `before` happen; what was built.
fn build(memory: &MemoryFile, scope: &Scope, ms: u32, before: Before) -> (Value, String) {
    built(memory, scope, ms);
    let own = has(memory, scope);
    if before != Before::Runs {
        template(memory, scope, Template::SeparateKeys);
    }
    own
}

/// What the person built last in the defaults since the reset.
fn since_the_reset(memory: &MemoryFile, since: Since) -> Option<(Value, String)> {
    let scope = Scope::Defaults;
    let end = || end_in_the_list(memory, &scope, "end_1795307930055", "f7");
    match since {
        Since::Nothing => return None,
        Since::EndInTheList | Since::EndInTheListThenATemplate => end(),
        _ => drop(built(memory, &scope, 900)),
    }
    // The end goes into what is drawn.
    if since == Since::DrawnThenAnEndInTheList {
        end();
    }
    let own = has(memory, &scope);
    if let Since::DrawnThenATemplate | Since::EndInTheListThenATemplate = since {
        template(memory, &scope, Template::OneKeyAsSpoken);
    }
    Some(own)
}

/// Whether `own` runs in `scope`, or one press brings it back there.
fn there_or_one_press_away(memory: &MemoryFile, scope: &Scope, own: &(Value, String)) -> bool {
    let runs = |memory: &MemoryFile| {
        let now = has(memory, scope);
        same(&now.0, &own.0) && now.1 == own.1
    };
    let memory = copy_of(memory);
    runs(&memory) || (brought_back(&memory, scope).is_ok() && runs(&memory))
}

fn lost(before: Before, since: Since, by_0_12_0: bool, restart: bool) -> Vec<&'static str> {
    let mut memory = with_profile();
    let of_profile = build(&memory, &profile_scope(), 700, before);
    let mut of_defaults = build(&memory, &Scope::Defaults, 650, before);
    if before == Before::BehindATemplateAndADefault {
        end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6");
        of_defaults = has(&memory, &Scope::Defaults);
    }
    if by_0_12_0 {
        memory = as_0_12_0_wrote_them(&memory);
    }
    let backup = MemoryBackup::default();
    reset_all(&memory, &backup, 1, &|_| false).unwrap();
    let last = since_the_reset(&memory, since);
    if restart {
        memory = restarted(&memory);
    }
    restore(&memory, &backup, &|_| false).unwrap();
    if restart {
        memory = restarted(&memory);
    }
    let mut lost = Vec::new();
    if !there_or_one_press_away(&memory, &profile_scope(), &of_profile) {
        lost.push("the profile's");
    }
    let defaults = Scope::Defaults;
    let runs = same(&workflow_in(&memory, &defaults), &of_defaults.0);
    match last {
        Some(last) => {
            if !there_or_one_press_away(&memory, &defaults, &last) {
                lost.push("the defaults' built since");
            }
            if before != Before::BehindATemplate && !runs {
                lost.push("the defaults' built before, which ran");
            }
        }
        None if !there_or_one_press_away(&memory, &defaults, &of_defaults) => {
            lost.push("the defaults' built before");
        }
        None => {}
    }
    lost
}

/// What stood before the reset, what is done since, whether 0.12.0 stored
/// what was before, and whether DanyWhere is started again in between.
type Row = (Before, Since, bool, bool);

fn none_is_lost(rows: impl IntoIterator<Item = Row>) {
    let mut all = Vec::new();
    for (before, since, by_0_12_0, restart) in rows {
        for what in lost(before, since, by_0_12_0, restart) {
            all.push(format!(
                "{before:?}, {since:?}, {by_0_12_0}, {restart}: {what}"
            ));
        }
    }
    assert!(all.is_empty(), "{} lost:\n{}", all.len(), all.join("\n"));
}

/// Each thing done since the reset once, and nothing done beside each of what
/// stood before. Left out, and only in the whole table below: each thing done
/// beside each other one that stood before, by each version, with and without
/// a new start.
#[test]
fn a_reset_and_its_backup_brought_back_lose_no_built_one() {
    none_is_lost([
        (Before::Runs, Since::Nothing, true, false),
        (Before::BehindATemplate, Since::Nothing, false, true),
        (
            Before::BehindATemplateAndADefault,
            Since::Nothing,
            true,
            false,
        ),
        (Before::Runs, Since::Drawn, false, false),
        (
            Before::BehindATemplate,
            Since::DrawnThenATemplate,
            false,
            true,
        ),
        (Before::Runs, Since::DrawnThenAnEndInTheList, true, false),
        (
            Before::BehindATemplateAndADefault,
            Since::EndInTheList,
            false,
            true,
        ),
        (Before::Runs, Since::EndInTheListThenATemplate, false, true),
    ]);
}

/// The whole table, 54 rows.
#[test]
#[ignore = "takes a minute"]
fn no_reset_and_its_backup_brought_back_lose_a_built_one() {
    let mut all = Vec::new();
    for before in [
        Before::Runs,
        Before::BehindATemplate,
        Before::BehindATemplateAndADefault,
    ] {
        for since in [
            Since::Nothing,
            Since::Drawn,
            Since::DrawnThenATemplate,
            Since::DrawnThenAnEndInTheList,
            Since::EndInTheList,
            Since::EndInTheListThenATemplate,
        ] {
            let stored = [(false, false), (false, true), (true, false)];
            all.extend(stored.map(|(by_0_12_0, restart)| (before, since, by_0_12_0, restart)));
        }
    }
    none_is_lost(all);
}
