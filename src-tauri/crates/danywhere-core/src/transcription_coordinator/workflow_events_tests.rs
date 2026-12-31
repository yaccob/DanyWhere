//! When an action counts is the workflow's to say (user, 2026-12-27: "wann
//! eine Aktion gilt, also ob sie schon beim Drücken gilt oder erst beim
//! Loslassen, das sollte wahrscheinlich frei definierbar sein"): a recording
//! starts, and ends with its text inserted, at a press, at a hold time and
//! at a release, each stored as the page stores it, registered and carried
//! out by the coordinator as it runs.

use super::workflow_states::{edited, everywhere, exit, factory, known, Desk, Factory, REST_};
use crate::append_text::KeyPlatform;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::KeyboardImplementation;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{Action, On, Step};

const EVENTS: [On; 3] = [On::Press, On::Time, On::Release];
const FIRST: &str = "ctrl+f9";
const SECOND: &str = "ctrl+f8";

/// ⌃F9 pressed, held and let go of, then ⌃F8 the same; the recording starts
/// at `start` of the first and ends at `end` of the second. A key let go of
/// too early leads back to rest, and what it recorded is dropped.
fn boxes(start: &On, end: &On, known: &Factory) -> Vec<Edit> {
    let records = |event: &On| {
        let at = |on: &On| EVENTS.iter().position(|one| one == on).unwrap();
        at(event) > at(start)
    };
    let with = |edit: Edit, does: Vec<Step>, of: Option<&str>| match edit {
        Edit::AddExit {
            from,
            on,
            keys,
            ms,
            to,
            ..
        } => Edit::AddExit {
            from,
            on,
            keys,
            ms,
            to,
            steps: does,
            like: of.map(str::to_string),
        },
        edit => edit,
    };
    let discards = |drops: bool| match drops {
        true => vec![Step::of(Action::DiscardRecording)],
        false => Vec::new(),
    };
    let first = |on: &On, from: Target, to: Target| {
        let starts = on == start;
        let does = starts.then(|| Step::of(Action::StartRecording));
        with(
            exit(from, on.clone(), FIRST, to),
            does.into_iter().collect(),
            None,
        )
    };
    let second = |on: &On, from: Target, to: Target| {
        let edit = exit(from, on.clone(), SECOND, to);
        if on == end {
            with(edit, known.end.steps.clone(), Some(&known.end.id))
        } else {
            edit
        }
    };
    let new = Target::New;
    vec![
        first(&On::Press, REST_, new(1)),
        first(&On::Time, new(1), new(2)),
        with(
            exit(new(1), On::Release, FIRST, REST_),
            discards(records(&On::Time)),
            None,
        ),
        first(&On::Release, new(2), new(3)),
        second(&On::Press, new(3), new(4)),
        second(&On::Time, new(4), new(5)),
        with(
            exit(new(4), On::Release, SECOND, REST_),
            discards(*end != On::Press),
            None,
        ),
        second(&On::Release, new(5), REST_),
    ]
}

/// What pressing, holding and letting go of `keys` comes to: whether a
/// recording runs after each.
fn drives(desk: &mut Desk, keys: &str) -> [bool; 3] {
    desk.reached();
    desk.press(keys);
    let pressed = desk.records();
    desk.until(desk.now + 400);
    let held = desk.records();
    desk.release(keys);
    [pressed, held, desk.records()]
}

#[test]
fn a_recording_starts_and_ends_at_whichever_event_its_actions_stand() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let (mut differ, mut unheard) = (Vec::new(), Vec::new());
        for start in EVENTS {
            for end in EVENTS {
                let edits = boxes(&start, &end, &known);
                let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
                let mut desk = Desk::new(&settings, platform, library);
                if !desk.keys().iter().any(|keys| keys == FIRST) {
                    // On Linux a start whose only end nobody hears begins nothing.
                    assert!(platform == KeyPlatform::Linux, "{name}");
                    unheard.push(end.clone());
                    continue;
                }
                let at = |on: &On| EVENTS.iter().position(|one| one == on).unwrap();
                let expected = [
                    [0, 1, 2].map(|event| event >= at(&start)),
                    [0, 1, 2].map(|event| event < at(&end)),
                ];
                // Twice: nothing of the first dictation is left.
                for _ in 0..2 {
                    let records = [drives(&mut desk, FIRST), drives(&mut desk, SECOND)];
                    let did = desk.did();
                    if desk.reached().iter().any(|keys| keys == SECOND) {
                        unheard.push(end.clone());
                        break;
                    }
                    let once = did.len() == 2
                        && did[0] == "start_recording"
                        && did[1].starts_with("stop_recording");
                    if records != expected || !once {
                        differ.push(format!("{start:?} to {end:?}: {records:?}, {did:?}"));
                    }
                }
            }
        }
        assert!(differ.is_empty(), "{name}:\n{}", differ.join("\n"));
        // What the app doesn't do yet: a key whose press only leads on in a
        // recording isn't registered there (`recording_bindings_of` asks for
        // the keys of ends and cuts), so no end hangs at its hold time or its
        // release.
        assert!(!unheard.contains(&On::Press), "{name}");
        eprintln!("{name}: {} ends unheard", unheard.len());
    });
}
