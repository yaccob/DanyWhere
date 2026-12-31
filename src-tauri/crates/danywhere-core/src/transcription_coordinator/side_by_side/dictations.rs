//! No dictation is lost: what today's flow begins and brings in, the new one
//! does too, at the places where the two could part ([`sequences::dangerous`]).

use super::new::New;
use super::play::{played, Moment};
use super::proof::computers;
use super::today::Today;
use super::{sequences, told, Seen, Setup};
use crate::workflow::runnable::Lacks;

/// Whether every box of the defaults' and every profile's workflow runs
/// wherever it can happen, but for those with something wrong in themselves.
fn drawn_whole(setup: &Setup) -> bool {
    let mut app = setup.app_by_rules.clone();
    let layers = setup.settings.profiles.iter();
    let layers = layers.map(|profile| Some(profile.id.clone()));
    std::iter::once(None).chain(layers).all(|layer| {
        app.layer = layer;
        let kept = app.kept();
        let not_running = kept.runnable.not_running().iter();
        let mut lacks = not_running.flat_map(|one| &one.lacks);
        lacks.all(|lacks| {
            matches!(
                lacks,
                Lacks::NeverHappens | Lacks::NobodyComes | Lacks::Fault { .. }
            )
        })
    })
}

/// What became of the dictations of a sequence.
struct Tally {
    begun: usize,
    /// Worked on, so that their text goes in.
    ended: usize,
    dropped: usize,
    /// One is recorded still at the end.
    open: bool,
}

fn tally(moments: &[Moment]) -> Tally {
    let count = |is: fn(&Seen) -> bool| {
        let seen = moments.iter().flat_map(|moment| &moment.seen);
        seen.filter(|seen| is(seen)).count()
    };
    let last = moments.last();
    Tally {
        begun: count(|seen| matches!(seen, Seen::Begins(_))),
        ended: count(|seen| matches!(seen, Seen::Ends(_))),
        dropped: count(|seen| match seen {
            Seen::Dropped | Seen::BrokeOff => true,
            Seen::Cancelled { recording, .. } => *recording,
            _ => false,
        }),
        open: last.is_some_and(|moment| moment.stands.records.is_some()),
    }
}

/// What the new flow loses of what today's does; none: nothing.
fn loses(today: &[Moment], new: &[Moment]) -> Option<&'static str> {
    let (today, new) = (tally(today), tally(new));
    if new.ended < today.ended {
        Some("fewer end with their text")
    } else if new.open && !today.open {
        Some("one is recorded still")
    } else if new.dropped > today.dropped {
        Some("more are dropped")
    } else if new.begun < today.begun {
        Some("fewer begin")
    } else {
        None
    }
}

#[test]
fn no_dictation_of_a_workflow_drawn_whole_is_lost() {
    let mut lost = Vec::new();
    for (platform, library) in computers() {
        for group in sequences::dangerous(platform, library) {
            for sequence in &group.sequences {
                let name = &sequence.setup.name;
                assert!(drawn_whole(&sequence.setup), "{name}");
                let (today, new) = (played::<Today>(sequence), played::<New>(sequence));
                if let Some(how) = loses(&today, &new) {
                    let events = told::written(&sequence.events);
                    lost.push(format!("{how}: {}, on {name}: {events}", sequence.name));
                }
            }
        }
    }
    assert!(lost.is_empty(), "{}:\n{}", lost.len(), lost.join("\n"));
}

/// A flow that loses one is found out, whichever way it does.
#[test]
fn a_lost_dictation_is_found() {
    let (platform, library) = computers()[0];
    let groups = sequences::dangerous(platform, library);
    let mut dictations = groups.iter().flat_map(|group| &group.sequences);
    let whole = dictations.find_map(|sequence| {
        let moments = played::<Today>(sequence);
        (tally(&moments).ended == 1 && !tally(&moments).open).then_some(moments)
    });
    let whole = whole.unwrap();
    assert_eq!(loses(&whole, &whole), None);
    let until = |is: fn(&Seen) -> bool| {
        let at = whole.iter().position(|moment| moment.seen.iter().any(is));
        &whole[..at.unwrap()]
    };
    let unended = until(|seen| matches!(seen, Seen::Ends(_)));
    assert_eq!(loses(&whole, unended), Some("fewer end with their text"));
    assert_eq!(loses(&[], unended), Some("one is recorded still"));
    let unbegun = until(|seen| matches!(seen, Seen::Begins(_)));
    assert_eq!(loses(unended, unbegun), Some("fewer begin"));
}
