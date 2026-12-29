//! Every place at which a dictation is decided, with the shortest sequence
//! played there and what came of it: each line of `workflow-rules.json`, and
//! each rule of today's flow no line says anything of. What is said of today
//! counts only once it was played.
//!
//! The list is written from the rules' own lines (`side_by_side/places.tsv`),
//! so a line added to them is missing in it until it is written anew, and
//! stands there as not played until a sequence is put here.

use serde_json::Value;

use super::new::{New, IS_TODAYS};
use super::play::{played, Moment};
use super::sequences::sequence;
use super::setups::*;
use super::today::Today;
use super::{told, Flow, Sequence, Setup};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;
use std::sync::Arc;

const RULES: &str = include_str!("../../workflow/workflow-rules.json");

/// The sections about how a workflow is drawn, checked and edited, or that
/// only name things: no dictation is decided there.
const NO_DICTATION: [&str; 4] = ["variables", "always", "editor", "open_decisions"];

type Make = fn(KeyPlatform, KeyboardImplementation) -> Arc<Setup>;

/// What is said of a place beside its sequence.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    /// Nothing was said of today, or what was said is so.
    AsPlayed,
    /// It was read otherwise: how it is.
    Otherwise(&'static str),
}

use Read::{AsPlayed, Otherwise};

/// A place with its sequence, played on macOS with handy-keys.
struct Played(&'static str, Make, &'static str, Read);

const TAP: &str =
    "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 1500 finished";

/// The places of the rules, as [`of_the_rules`] names them.
const OF_THE_RULES: &[Played] = &[
    Played("events/press", as_new, TAP, AsPlayed),
    Played("events/hold", secret, "0 press ctrl+x, 1000 release ctrl+x, 1500 finished", AsPlayed),
    Played("events/release", as_new, "0 press $key, 1000 release $key, 1500 finished", AsPlayed),
    Played("events/ignore", f8_in_the_instruction, "0 press $key, 60 release $key, 500 press f8, 560 release f8", AsPlayed),
    Played("events/command", as_new, "0 command toggle, 1000 command toggle, 1500 finished", AsPlayed),
    Played("events/cancel", as_new, "0 press $key, 60 release $key, 1000 escape", AsPlayed),
    Played("events/reset", f9_and_t, "0 press ctrl+f9, 60 release ctrl+f9, 500 to rest", AsPlayed),
    Played("events/away", as_new, "0 press $key, 500 away, 1000 release $key, 1500 finished", AsPlayed),
    Played("events/switch", as_new, "0 press $key, 60 release $key, 500 profile other keys, 1000 press $other, 1060 release $other, 1500 finished", AsPlayed),
    Played("events/edit", f9_and_t, "0 press ctrl+f9, 60 release ctrl+f9, 500 workflow changed", AsPlayed),
    Played("unanswered/press while secret", secret, "0 press ctrl+x, 100 press v, 160 release v, 1000 release ctrl+x", AsPlayed),
    Played("unanswered/press", as_new, "0 press v, 60 release v", AsPlayed),
    Played("unanswered/hold", f9_and_t, "0 press ctrl+f9, 1000 release ctrl+f9, 1500 press t, 1560 release t", AsPlayed),
    Played("unanswered/release while secret", tap_undrawn, "0 press ctrl+x, 100 release ctrl+x", AsPlayed),
    Played("unanswered/release", f9_and_t, "0 press ctrl+f9, 60 release ctrl+f9", AsPlayed),
    Played("unanswered/command", f9_and_t, "0 press ctrl+f9, 60 release ctrl+f9, 500 command toggle", AsPlayed),
    Played("unanswered/cancel while secret, text, instruction", as_new, "0 press $key, 500 cancel, 1000 release $key", AsPlayed),
    Played("unanswered/cancel while none", f9_and_t, "0 press ctrl+f9, 60 release ctrl+f9, 500 cancel, 1000 press t, 1060 release t", AsPlayed),
    Played("unanswered/fail", as_new, "0 microphone fails, 100 press $key, 1000 release $key", AsPlayed),
    Played("unanswered/reset", while_down, "0 press ctrl+f9, 500 to rest, 1000 release ctrl+f9", AsPlayed),
    Played("unanswered/away", as_new, "0 press $key, 500 away, 600 lose the release of $key, 5000 press $key, 5060 release $key, 6000 finished", AsPlayed),
    Played("unanswered/switch while none", f9_and_t, "0 press ctrl+f9, 60 release ctrl+f9, 500 profile other keys, 1000 profile defaults, 1500 press t, 1560 release t", AsPlayed),
    Played("unanswered/switch while secret, text, instruction", as_new, "0 press $key, 1000 profile other end, 1020 release $key, 1500 finished", AsPlayed),
    Played("unanswered/edit while none", f9_and_t, "0 press ctrl+f9, 60 release ctrl+f9, 500 workflow changed, 1000 press t, 1060 release t", AsPlayed),
    Played("unanswered/edit while secret, text, instruction", f9_and_t, "0 press $key, 500 workflow changed, 1000 release $key, 1500 finished", AsPlayed),
    Played("deferred", f9_and_t, "0 press $key, 60 release $key, 1000 press $key, 1040 press ctrl+f9, 1100 release $key, 1160 release ctrl+f9, 2000 finished", AsPlayed),
    Played("over", hold_runs_on, "0 press ctrl+x, 1000 release ctrl+x, 1500 press ctrl+space, 1560 release ctrl+space, 2000 finished, 3000 press ctrl+x, 4000 release ctrl+x, 4500 press ctrl+space, 4560 release ctrl+space, 5000 finished", AsPlayed),
    Played("queue", starts_at_release, "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 1200 press ctrl+f8, 1260 release ctrl+f8, 2000 finished", Otherwise("the start is lost, and the workflow stays in the state that waits for the release: no key does anything any more")),
    Played("commands/toggle", as_new, "0 command toggle, 1000 command toggle, 1500 finished", AsPlayed),
    Played("commands/toggle_post_process", as_new, "0 command toggle_post_process, 1000 command toggle_post_process, 1500 finished", AsPlayed),
    Played("keys/main_key", as_new, "0 press ctrl+space, 1000 release space, 1500 finished", AsPlayed),
    Played("keys/which_exit", users, "0 press shift+space, 1000 press shift+return, 1060 release shift+return, 1500 release shift+space, 2000 finished", AsPlayed),
    Played("keys/other", secret, "0 press ctrl+x, 100 press v, 160 release v, 1000 release ctrl+x", AsPlayed),
    Played("keys/repeat", as_new, "0 press $key, 60 release $key, 1000 press $key, 1060 lose the release of $key, 2000 finished, 3000 press $key, 3100 release $key", AsPlayed),
    Played("keys/held_back", secret, "0 press ctrl+x, 100 release ctrl+x", AsPlayed),
    Played("keys/let_go", f9_and_t, "0 press $key, 60 release $key, 1000 press $key, 1040 press ctrl+f9, 1500 release $key, 1560 release ctrl+f9, 2000 finished", AsPlayed),
    Played("keys/let_go_all", as_new, "0 press $key, 500 cancel, 1000 release $key, 1500 press $key, 1560 release $key", AsPlayed),
    Played("keys/hold_first", as_new, "0 press $key, 299 release $key, 1000 cancel, 1500 press $key, 1800 release $key, 2000 finished", AsPlayed),
    Played("keys/bounce", f9_and_t, "0 press ctrl+f9, 20 press t, 80 release ctrl+f9, 200 release t", Otherwise("the instruction's key counts within the 30 ms, only a start or hold key's press doesn't")),
    Played("keys/taken", f8_in_the_instruction, "0 press $key, 60 release $key, 500 press f8, 560 release f8", AsPlayed),
    Played("guards/way_out", super::reached::a_letter_ends, "0 press ctrl+f8, 60 release ctrl+f8, 500 keys taken by another app, 1000 press ctrl+f8, 1060 release ctrl+f8, 1500 finished", AsPlayed),
    Played("guards/start_lock", as_new, "0 update holds starts, 100 press $key, 160 release $key, 500 update lets go, 1000 press $key, 1060 release $key", AsPlayed),
    Played("effects/start_recording", as_new, "0 press $key, 60 release $key", AsPlayed),
    Played("effects/start_secret", secret, "0 press ctrl+x, 100 release ctrl+x", AsPlayed),
    Played("effects/reveal_recording", secret, "0 press ctrl+x, 1000 release ctrl+x, 1500 finished", AsPlayed),
    Played("effects/discard_recording", secret, "0 press ctrl+x, 100 release ctrl+x", AsPlayed),
    Played("effects/pass_key", secret, "0 press ctrl+x, 100 release ctrl+x", AsPlayed),
    Played("effects/stop_recording", as_new, "0 press $key, 1000 release $key", AsPlayed),
    Played("effects/start_instruction", as_new, "0 press $key, 60 release $key, 500 press $spoken, 560 release $spoken", AsPlayed),
    Played("effects/post_process", as_new, TAP, AsPlayed),
    Played("effects/insert", as_new, "0 press $key, 1000 release $key, 1500 finished", AsPlayed),
    Played("effects/type_text", as_new, "0 press $key, 1000 release $key, 1500 finished", AsPlayed),
    Played("effects/send_key", users, "0 press return, 1000 release return, 1500 finished", AsPlayed),
    Played("rest", as_new, TAP, AsPlayed),
    Played("outside/own_recording", users, "0 field's button, 1000 press ctrl+space, 1060 release ctrl+space, 1500 press return, 1560 release return, 2000 finished", Otherwise("only a dictation key that ends too ends it, not one that only starts")),
    Played("outside/quiet_time", as_new, "0 press $key, 60 release $key, 150 press $key, 210 release $key, 1000 finished", AsPlayed),
    Played("older_files/with_an_error", with_an_error, "0 press $key, 60 release $key, 500 press $spoken, 560 release $spoken, 1000 press $key, 1060 release $key, 1500 finished", Otherwise("with a step of a newer version the workflow the lists make runs already")),
    Played("tells/shown", f9_and_t, "0 press ctrl+f9, 60 release ctrl+f9, 500 press t, 560 release t, 1000 press t, 1060 release t, 1500 finished", AsPlayed),
];

/// The rules of today's flow no line of the rules speaks of, by file and
/// function (paths under `danywhere-core/src/`).
const OF_TODAY: &[Played] = &[
    Played("transcription_coordinator/instruction.rs, on_instruction_result: a cut that fails", as_new, "0 cut fails, 100 press $key, 160 release $key, 500 press $spoken, 560 release $spoken, 1000 press $key, 1060 release $key, 1500 finished", AsPlayed),
    Played("transcription_coordinator.rs, on_finish_as and on_start_locked: the services that end or begin a dictation", as_new, "0 service starts one, 1000 service ends it, 1500 finished", AsPlayed),
    Played("transcription_coordinator.rs, on_inserted: a cancel while the text goes in", as_new, "0 press $key, 60 release $key, 1000 press $ends, 1060 release $ends, 1200 text goes in, 1300 finished, 1400 cancel, 1500 text is in", AsPlayed),
    Played("transcription_coordinator.rs, on_input: a release that comes back within 50 ms never was", as_new, "0 press $key, 1000 release $key, 1020 press $key, 2000 release $key, 2500 finished", AsPlayed),
    Played("transcription_coordinator.rs, recover_after_panic: the machine starts anew, and forgets the dictation at work", as_new, "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 1200 breaks, 1500 press $key, 1560 release $key, 2000 finished", Otherwise("the end of the old dictation then ends the new recording for the coordinator alone: the microphone stays open")),
    Played("transcription_coordinator/classify.rs, classify_busy_input: a second press takes the start back", as_new, "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 1200 press $key, 1260 release $key, 1500 press $key, 1560 release $key, 2000 finished", AsPlayed),
    Played("transcription_coordinator.rs, finish_pending_hold: a key held and let go of while one is worked on starts nothing", as_new, "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 1200 press $key, 1700 release $key, 2000 finished", AsPlayed),
    Played("transcription_coordinator/external.rs, command_does_nothing_at_work: a command takes a waiting start back", as_new, "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 1200 press $key, 1260 release $key, 1500 command toggle, 2000 finished", AsPlayed),
    Played("transcription_coordinator/between.rs, first_let_go: two releases right after each other", as_new, "0 press $key, 500 press $spoken, 1000 release $key, 1020 release $spoken, 1500 finished", AsPlayed),
    Played("transcription_coordinator/insert_offer.rs, look_at_offer: Insert is offered where no key ends the recording", no_key_ends, "0 press ctrl+x, 1000 release ctrl+x, 1500 insert, 1520 insert too late, 2000 finished", AsPlayed),
    Played("transcription_coordinator/follow.rs, outlives_its_hold: a hold key without a box for its release records on", hold_runs_on, "0 press ctrl+x, 1000 release ctrl+x, 1500 press ctrl+space, 1560 release ctrl+space, 2000 finished", AsPlayed),
    Played("transcription_coordinator.rs, next_deadline: in a recording no hold time is waited for", instructs_once_held, "0 press ctrl+f8, 1000 release ctrl+f8, 1500 press $key, 1560 release $key, 2000 finished", Otherwise("a box at the hold time that goes on to the instruction does nothing")),
    Played("transcription_coordinator/tap_through.rs, on_tap_through: held on, a secret recording without a box for its hold time stays unseen", tap_undrawn, "0 press ctrl+x, 1000 release ctrl+x, 5000 press v, 5060 release v", Otherwise("it records on unseen after its key went up, and nothing shows it")),
    Played("app_profiles/held_key.rs, keys_layer: the keys stay the profile's in which the recording began while the held key means nothing in the one in front", as_new, "0 press $key, 500 profile other keys, 1000 release $key, 1500 finished", AsPlayed),
    Played("end_keys.rs, followed: the end takes the values of the profile in front where its key means something there", as_new, "0 press $key, 60 release $key, 500 profile other end, 1000 press $end, 1060 release $end, 1500 finished", AsPlayed),
];

/// The rules of today's flow nothing can be played of here, each with why.
const OF_TODAY_NOT_PLAYED: &[(&str, &str)] = &[
    ("transcription_coordinator.rs, let_held_back_go: what a hold key records goes to a server once it is held", "nothing of it is to be seen; short_hold_tests.rs"),
];

/// Why a line of the rules isn't played, where that isn't only still to do.
const WHY_NOT: &[(&str, &str)] = &[
    (
        "effects/recognize",
        "nothing of it is to be seen by itself: it belongs to every end",
    ),
    (
        "effects/history",
        "decided by the dictation's flow after its end, which the bench doesn't play",
    ),
    (
        "effects/check_names",
        "decided by the dictation's flow after its end, which the bench doesn't play",
    ),
    (
        "effects/clipboard",
        "no box of today's can put a text onto the clipboard",
    ),
    (
        "exit_ends/nothing_in_hand",
        "a rule of the checks; the flow is never given another exit",
    ),
    (
        "exit_ends/over_after_it",
        "today's workflows have no exit for a cancel",
    ),
    ("outside/processing", "says what the rules leave to others"),
    ("outside/registering", "says what the rules leave to others"),
    ("outside/conditions", "says what the rules leave to others"),
    (
        "tells/position",
        "says what the evaluator tells, not what happens",
    ),
    (
        "tells/steps",
        "says what the evaluator tells, not what happens",
    ),
    (
        "tells/next_due",
        "says what the evaluator tells, not what happens",
    ),
    (
        "tells/possible",
        "says what the evaluator tells, not what happens",
    ),
    (
        "older_files/one_state_per_content",
        "how a file is read, before any dictation",
    ),
    (
        "older_files/drop_impossible",
        "how a file is read, before any dictation",
    ),
    (
        "older_files/press_without_effect",
        "how a file is read, before any dictation",
    ),
    (
        "older_files/file_stays",
        "how a file is read, before any dictation",
    ),
    (
        "older_files/one_post_process",
        "how a file is read, before any dictation",
    ),
    (
        "older_files/already_there",
        "how a file is read, before any dictation",
    ),
    (
        "events/fail",
        "no message tells the coordinator of a microphone that breaks off in a recording",
    ),
    (
        "keys/sent",
        "decided before the coordinator hears of a key (shortcut/handler.rs)",
    ),
    (
        "outside/typed_meanwhile",
        "decided before the coordinator hears of a key (shortcut/typed_keys.rs)",
    ),
];

/// A line of the rules by its section and its name, with what it says.
struct Line {
    place: String,
    says: String,
    differs: Option<String>,
}

/// Every line of the rules, each place once.
fn of_the_rules() -> Vec<Line> {
    let rules: Value = serde_json::from_str(RULES).unwrap();
    let mut lines = Vec::new();
    let line = |place: String, one: &Value| {
        let text = |field: &str| one[field].as_str().map(str::to_string);
        Line {
            place,
            says: text("says").unwrap_or_default(),
            differs: text("differs"),
        }
    };
    for (section, value) in rules.as_object().unwrap() {
        if NO_DICTATION.contains(&section.as_str()) {
            continue;
        }
        if let Some(each) = value.as_array() {
            for one in each {
                let name = one["id"].as_str().or(one["event"].as_str()).unwrap();
                let mut place = format!("{section}/{name}");
                if let (None, Some(while_)) =
                    (one["id"].as_str(), one["needs"]["recording"].as_array())
                {
                    let each: Vec<&str> = while_.iter().filter_map(Value::as_str).collect();
                    place.push_str(&format!(" while {}", each.join(", ")));
                }
                lines.push(line(place, one));
            }
        } else if value.is_object() {
            lines.push(line(section.clone(), value));
        }
    }
    let places: std::collections::BTreeSet<&str> =
        lines.iter().map(|one| one.place.as_str()).collect();
    assert_eq!(places.len(), lines.len(), "two lines of one name");
    lines
}

fn came_to(sequence: &Sequence, moments: &[Moment]) -> String {
    let line = told::line(&sequence.events, moments);
    let (_, came) = line.split_once(" => ").unwrap();
    match came.starts_with(" [") {
        true => format!("nothing{came}"),
        false => came.to_string(),
    }
}

fn row<F: Flow>(place: &str, played_: &Played, says: &str) -> String {
    let Played(_, make, words, read) = played_;
    let setup = make(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let sequence = sequence(&setup, place, words);
    let today = came_to(&sequence, &played::<Today>(&sequence));
    let new = match IS_TODAYS {
        true => "not there yet".to_string(),
        false => match came_to(&sequence, &played::<F>(&sequence)) {
            new if new == today => "the same".to_string(),
            new => new,
        },
    };
    let read = match read {
        AsPlayed => "",
        Otherwise(how) => how,
    };
    let workflow = setup.name.split(" on ").next().unwrap_or_default();
    let events = told::written(&sequence.events);
    [
        place,
        &format!("{workflow}: {events}"),
        &today,
        &new,
        says,
        read,
    ]
    .join("\t")
}

/// The list, one place a line, and first how many there are, how many were
/// played, and how many of those are otherwise than was read.
pub(super) fn listed() -> String {
    let lines = of_the_rules();
    let mut known = OF_THE_RULES.iter().map(|one| one.0);
    let gone = known.find(|place| !lines.iter().any(|line| line.place == *place));
    assert_eq!(gone, None, "is no line of the rules");
    let mut rows = Vec::new();
    for line in &lines {
        let says = match &line.differs {
            Some(differs) => format!("{} DIFFERS: {differs}", line.says),
            None => line.says.clone(),
        };
        let played = OF_THE_RULES.iter().find(|one| one.0 == line.place);
        rows.push(match played {
            Some(played) => row::<New>(&line.place, played, &says),
            None => {
                let why = WHY_NOT.iter().find(|(place, _)| *place == line.place);
                let why = why.map_or("", |(_, why)| *why);
                [&line.place, "not played", "", "", &says, why].join("\t")
            }
        });
    }
    let no_line = "no line";
    rows.extend(OF_TODAY.iter().map(|one| row::<New>(one.0, one, no_line)));
    let not_played = OF_TODAY_NOT_PLAYED.iter();
    rows.extend(
        not_played.map(|(place, why)| [place, "not played", "", "", no_line, why].join("\t")),
    );
    let all = OF_THE_RULES.iter().chain(OF_TODAY);
    let otherwise = all.clone().filter(|one| one.3 != AsPlayed).count();
    let numbers = format!(
        "# {} places, {} played, {otherwise} of them otherwise than was read. Written by \
         side_by_side/proof.rs with DANYWHERE_WRITE_SEQUENCES=1.",
        rows.len(),
        all.count()
    );
    let head = "place\tsequence\ttoday\tnew\tthe rules say\tnote";
    format!("{numbers}\n{head}\n{}\n", rows.join("\n"))
}
