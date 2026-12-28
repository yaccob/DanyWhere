//! What holds whichever flow plays and whatever is played.

use super::play::{Moment, Player};
use super::{Event, Flow, Recorded, Seen, Shown, Stands, What};

/// What of `moments` never may be, in words; empty: nothing.
///
/// - Nothing shows a recording while the microphone is shut.
/// - The microphone is open exactly while something is recorded, whenever
///   no key is down and no dictation is worked on.
/// - A secret recording has a key down.
/// - A recording that began ends once: it is worked on, dropped or
///   cancelled, before the next one begins.
pub(super) fn broken(events: &[Event], moments: &[Moment]) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut open = false;
    let mut at_work = 0usize;
    let mut down: Vec<&String> = Vec::new();
    let mut heard = 0;
    for one in moments {
        while heard <= one.event {
            match &events[heard].what {
                What::Press(keys) => down.push(keys),
                What::Release(keys) | What::ReleaseLost(keys) => down.retain(|one| *one != keys),
                What::Finished | What::Failed => at_work = at_work.saturating_sub(1),
                _ => {}
            }
            heard += 1;
        }
        let at = events[one.event].at;
        for seen in &one.seen {
            let ends = match seen {
                Seen::Begins(_) => {
                    if open {
                        wrong.push(format!("{at}: a recording begins in another"));
                    }
                    open = true;
                    continue;
                }
                Seen::Ends(_) => {
                    at_work += 1;
                    true
                }
                Seen::Dropped
                | Seen::Cancelled {
                    recording: true, ..
                } => true,
                // Told only of a recording that had begun.
                Seen::BrokeOff | Seen::NotOpened if open => true,
                _ => continue,
            };
            if ends && !std::mem::take(&mut open) {
                wrong.push(format!("{at}: a recording ends that hadn't begun"));
            }
        }
        let stands = &one.stands;
        if stands.shown == Shown::Records && !stands.microphone {
            wrong.push(format!("{at}: shows a recording, the microphone is shut"));
        }
        // One that failed is told once the key's hold time passed.
        let secret = stands.records == Some(Recorded::Secret);
        let quiet = down.is_empty() && at_work == 0 && !secret;
        if quiet && stands.microphone != stands.records.is_some() {
            wrong.push(format!(
                "{at}: records {:?}, and the microphone is {}",
                stands.records,
                if stands.microphone { "open" } else { "shut" }
            ));
        }
        if secret && down.is_empty() {
            wrong.push(format!("{at}: records on unseen, and no key is down"));
        }
        if open != stands.records.is_some() {
            wrong.push(format!(
                "{at}: what began {} still running, and records {:?}",
                if open { "is" } else { "isn't" },
                stands.records
            ));
        }
    }
    wrong
}

/// Whether the keyboard is dead: nothing is recorded, no key is down, and
/// the workflow is in a state in which no key does anything any more.
pub(super) fn dead(stands: &Stands) -> bool {
    stands.records.is_none() && stands.state.is_some() && stands.keys.is_empty()
}

/// Whether some key ends the recording that runs, pressed and let go of, or
/// a second one after it, or "Insert" is offered since none does; every key
/// is up. True where nothing is recorded.
pub(super) fn a_key_ends_it<F: Flow>(player: &Player<F>, now: u64) -> bool {
    let mut open = vec![(player.clone(), now)];
    for _ in 0..2 {
        let mut next = Vec::new();
        for (mut player, now) in open {
            let stands = player.flow.stands();
            if stands.records.is_none() || stands.offers {
                return true;
            }
            for keys in stands.keys.iter().filter(|keys| *keys != "escape") {
                let mut player = player.clone();
                let press = Event {
                    at: now + 500,
                    what: What::Press(keys.clone()),
                };
                let release = Event {
                    at: now + 600,
                    what: What::Release(keys.clone()),
                };
                player.event(&press);
                player.event(&release);
                player.until(now + 700);
                if player.flow.stands().records.is_none() {
                    return true;
                }
                next.push((player, now + 700));
            }
        }
        open = next;
    }
    false
}
