//! What a flow does, in words: one paragraph per sequence, a line per event
//! with what followed it, what is shown and which keys are taken only where
//! they changed. An event's words can be read again ([`read`]), so a
//! sequence is written in the tests as it stands in the files.

use std::fmt::Write;
use std::path::PathBuf;

use super::super::today::Outcome;
use super::play::Moment;
use super::setups::{FACTORY, PROFILES};
use super::{Event, Part, Recorded, Seen, Shown, Stands, What};
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

/// An event in words, without its moment.
pub(super) fn event(what: &What) -> String {
    match what {
        What::Press(keys) => format!("press {keys}"),
        What::Release(keys) => format!("release {keys}"),
        What::ReleaseLost(keys) => format!("lose the release of {keys}"),
        What::Command(name) => format!("command {name}"),
        What::Escape => "escape".to_string(),
        What::Cancel => "cancel".to_string(),
        What::Field => "field's button".to_string(),
        What::Insert => "insert".to_string(),
        What::InsertLate => "insert too late".to_string(),
        What::Finished => "finished".to_string(),
        What::Failed => "failed".to_string(),
        What::Profile(None) => "profile defaults".to_string(),
        What::Profile(Some(id)) => {
            let mut all = PROFILES.iter().chain([&FACTORY]);
            let name = all.find(|(_, one)| one == id);
            format!("profile {}", name.map_or(*id, |(name, _)| name))
        }
        What::Microphone(true) => "microphone opens".to_string(),
        What::Microphone(false) => "microphone fails".to_string(),
        What::Cut(true) => "cut works".to_string(),
        What::Cut(false) => "cut fails".to_string(),
        What::ToRest => "to rest".to_string(),
        What::Changed => "workflow changed".to_string(),
        What::Away => "away".to_string(),
        What::Breaks => "breaks".to_string(),
        What::Waits => "wait".to_string(),
        What::ServiceEnds => "service ends it".to_string(),
        What::ServiceStarts => "service starts one".to_string(),
        What::CopyLast => "copy last ends it".to_string(),
        What::Button => "overlay's button".to_string(),
        What::PostProcesses => "post-processes".to_string(),
        What::Inserting => "text goes in".to_string(),
        What::Inserted => "text is in".to_string(),
        What::StartsHeld(true) => "update holds starts".to_string(),
        What::StartsHeld(false) => "update lets go".to_string(),
        What::Locked(true) => "keys taken by another app".to_string(),
        What::Locked(false) => "keys free again".to_string(),
        What::Looks => "look at the pill".to_string(),
    }
}

fn what(words: &str) -> What {
    let after = |prefix: &str| words.strip_prefix(prefix).map(str::to_string);
    if let Some(keys) = after("press ") {
        return What::Press(keys);
    }
    if let Some(keys) = after("release ") {
        return What::Release(keys);
    }
    if let Some(keys) = after("lose the release of ") {
        return What::ReleaseLost(keys);
    }
    if let Some(name) = after("profile ") {
        let mut all = PROFILES.iter().chain([&FACTORY]);
        let profile = all.find(|(one, _)| *one == name);
        assert!(profile.is_some() || name == "defaults", "profile {name}?");
        return What::Profile(profile.map(|(_, id)| *id));
    }
    match words {
        "escape" => What::Escape,
        "cancel" => What::Cancel,
        "field's button" => What::Field,
        "insert" => What::Insert,
        "insert too late" => What::InsertLate,
        "finished" => What::Finished,
        "failed" => What::Failed,
        "microphone opens" => What::Microphone(true),
        "microphone fails" => What::Microphone(false),
        "cut works" => What::Cut(true),
        "cut fails" => What::Cut(false),
        "to rest" => What::ToRest,
        "workflow changed" => What::Changed,
        "away" => What::Away,
        "breaks" => What::Breaks,
        "wait" => What::Waits,
        "service ends it" => What::ServiceEnds,
        "service starts one" => What::ServiceStarts,
        "copy last ends it" => What::CopyLast,
        "overlay's button" => What::Button,
        "post-processes" => What::PostProcesses,
        "text goes in" => What::Inserting,
        "text is in" => What::Inserted,
        "update holds starts" => What::StartsHeld(true),
        "update lets go" => What::StartsHeld(false),
        "keys taken by another app" => What::Locked(true),
        "keys free again" => What::Locked(false),
        "look at the pill" => What::Looks,
        "command toggle" => What::Command(TOGGLE),
        "command toggle_post_process" => What::Command(TOGGLE_POST_PROCESS),
        _ => panic!("{words:?} is no event"),
    }
}

/// Events in words, `<ms> <event>, <ms> <event>`.
pub(super) fn read(words: &str) -> Vec<Event> {
    let events: Vec<Event> = words
        .split(',')
        .map(|one| {
            let (at, words) = one.trim().split_once(' ').expect("a moment and an event");
            Event {
                at: at.parse().unwrap_or_else(|_| panic!("{at} is no moment")),
                what: what(words),
            }
        })
        .collect();
    assert!(
        events.is_sorted_by_key(|event| event.at),
        "one after the other: {words}"
    );
    events
}

/// Events in words, as [`read`] takes them.
pub(super) fn written(events: &[Event]) -> String {
    let each: Vec<String> = events
        .iter()
        .map(|one| format!("{} {}", one.at, event(&one.what)))
        .collect();
    each.join(", ")
}

pub(super) fn seen(seen: &Seen) -> String {
    match seen {
        Seen::Begins(Recorded::Secret) => "records secretly".to_string(),
        Seen::Begins(Recorded::Text) => "records the text".to_string(),
        Seen::Begins(Recorded::Instruction) => "records an instruction".to_string(),
        Seen::NotOpened => "the microphone doesn't open".to_string(),
        Seen::Shows => "the recording shows".to_string(),
        Seen::GoesOn => "goes on to the instruction".to_string(),
        Seen::Dropped => "the recording is dropped".to_string(),
        Seen::Cancelled { recording, work } => match (recording, work) {
            (true, false) => "cancels the recording".to_string(),
            (false, _) => "cancels the dictation at work".to_string(),
            (true, true) => "cancels the recording and the dictation at work".to_string(),
        },
        Seen::BrokeOff => "says that the dictation broke off".to_string(),
        Seen::ToApp(keys) => format!("the app gets {keys}"),
        Seen::StartHeld => "says that an update holds the start".to_string(),
        Seen::WouldEnd(None) => "let go of now it would go on".to_string(),
        Seen::WouldEnd(Some(end)) => format!("let go of now it would {}", ending("end:", end)),
        Seen::Ends(end) => ending("ends:", end),
    }
}

fn ending(begins: &str, end: &Outcome) -> String {
    let mut text = begins.to_string();
    match &end.post {
        None => text.push_str(" as spoken"),
        Some(post) => {
            text.push_str(" post-processed");
            if post.instruction {
                text.push_str(" by the instruction");
            }
            if let Some(prompt) = &post.prompt {
                write!(text, " with prompt {prompt}").unwrap();
            }
            if post.earlier {
                text.push_str(" with earlier dictations");
            }
            if !post.context {
                text.push_str(" without the context");
            }
        }
    }
    text.push_str(if end.insert {
        ", inserted"
    } else {
        ", onto the clipboard"
    });
    if !end.text.is_empty() {
        write!(text, ", then {:?}", end.text).unwrap();
    }
    for key in &end.keys {
        write!(text, ", then key {key}").unwrap();
    }
    text
}

fn shows(stands: &Stands) -> String {
    let mut text = match stands.shown {
        Shown::Nothing => "nothing".to_string(),
        Shown::Records => "records".to_string(),
        Shown::Works => "at work".to_string(),
    };
    if stands.held {
        text.push_str(", held");
    }
    if stands.offers {
        text.push_str(", offers Insert");
    }
    if let Some(state) = &stands.state {
        write!(text, ", in {state:?}").unwrap();
    }
    if stands.microphone != stands.records.is_some() {
        text.push_str(match stands.microphone {
            true => ", BUT THE MICROPHONE IS OPEN",
            false => ", but the microphone is shut",
        });
    }
    text
}

/// What a moment came to, in words, and how things stand where that is
/// another way than `before`.
pub(super) fn moment(moment: &Moment, before: Option<&Stands>) -> Vec<String> {
    let mut parts: Vec<String> = moment.seen.iter().map(seen).collect();
    let now = shows(&moment.stands);
    if before.is_none_or(|before| shows(before) != now) {
        parts.push(format!("[{now}]"));
    }
    if before.is_none_or(|before| before.keys != moment.stands.keys) {
        parts.push(format!("keys: {}", moment.stands.keys.join(" ")));
    }
    parts
}

/// The paragraph of a sequence.
pub(super) fn paragraph(name: &str, part: Part, events: &[Event], moments: &[Moment]) -> String {
    let mut text = format!("{name}\n  from part {}\n", part as u8);
    let mut before = None;
    let mut told = usize::MAX;
    for one in moments {
        let parts = moment(one, before);
        before = Some(&one.stands);
        let first = one.event != told;
        told = one.event;
        if parts.is_empty() && !first {
            continue;
        }
        let words = match first {
            true => {
                let event_ = &events[one.event];
                format!("{:>6} {}", event_.at, event(&event_.what))
            }
            false => "       later".to_string(),
        };
        let does = match parts.is_empty() {
            true => "nothing".to_string(),
            false => parts.join("; "),
        };
        writeln!(text, "{words:<32} => {does}").unwrap();
    }
    text
}

/// A sequence in one line: what is to be seen, without how things stand.
pub(super) fn line(events: &[Event], moments: &[Moment]) -> String {
    let did: Vec<String> = moments
        .iter()
        .flat_map(|moment| &moment.seen)
        .map(seen)
        .collect();
    let last = moments.last().map(|moment| shows(&moment.stands));
    format!(
        "{} => {} [{}]",
        written(events),
        did.join("; "),
        last.unwrap_or_default()
    )
}

/// What writes the files anew, set to 1.
const WRITES: &str = "DANYWHERE_WRITE_SEQUENCES";

/// Whether the files are written anew.
pub(super) fn writes() -> bool {
    std::env::var_os(WRITES).is_some_and(|value| value == "1")
}

/// Holds `text` to the file `name`, or writes it there.
pub(super) fn hold_to_file(name: &str, text: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/transcription_coordinator/side_by_side")
        .join(name);
    if writes() {
        std::fs::write(&path, text).unwrap();
        return;
    }
    // A file is of every computer.
    if std::env::var_os("DANYWHERE_COMPUTER").is_some() {
        return;
    }
    // Some files say what the new flow does, too.
    if super::new::today_alone() {
        return;
    }
    let kept = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    if kept == text {
        return;
    }
    let same = kept.lines().zip(text.lines()).take_while(|(a, b)| a == b);
    let line = same.count();
    panic!(
        "{} doesn't hold what today's flow does; first other line {}:\n  file  {}\n  today {}\n\
         ({WRITES}=1 writes it anew, where the change is meant)",
        path.display(),
        line + 1,
        kept.lines().nth(line).unwrap_or("<none>"),
        text.lines().nth(line).unwrap_or("<none>"),
    );
}
