//! Reading, writing and reading again gives the same file, with what this
//! version doesn't know kept where it stood.

use serde_json::{json, Value};

use super::super::*;

/// A workflow in its file form as a newer version might write it: a field
/// unknown here at every level, an action, an event and a piece rule
/// unknown here.
fn from_a_newer_version() -> Value {
    json!({
        "format": 1,
        "hold_ms": 300,
        "colour": "teal",
        "defaults": {
            "earlier_dictations": false,
            "pieces": {
                "text": { "along": true, "after": "disabled", "order": "as_collected" },
                "context": { "along": true, "after": "kept" },
                "selection": { "along": false, "after": "kept" }
            },
            "language": "de"
        },
        "circles": [ { "nr": 1, "x": 120 }, { "nr": 2 }, { "nr": 3 } ],
        "exits": [
            { "id": "x1", "from": 0, "on": "press", "keys": "ctrl+space", "to": 1,
              "steps": [ { "do": "start_recording", "sound": "soft" } ] },
            { "id": "x2", "from": 1, "on": "release", "keys": "ctrl+space", "to": 2, "steps": [] },
            { "id": "x3", "from": 1, "on": "time", "keys": "ctrl+space", "ms": 450, "to": 3, "steps": [] },
            { "id": "x4", "from": 2, "on": "press", "keys": "return", "to": 0,
              "steps": [ { "do": "stop_recording" }, { "do": "recognize" },
                         { "do": "post_process", "prompt_id": "mail_reply", "earlier_dictations": true },
                         { "do": "history" }, { "do": "insert" },
                         { "do": "send_key", "key": "Enter" },
                         { "do": "speak_aloud", "voice": "Anna" } ],
              "pieces": { "text": { "after": "archived" }, "context": { "along": false } },
              "colour": "red" },
            { "id": "x5", "from": 3, "on": "release", "keys": "ctrl+space", "to": 0,
              "steps": [ { "do": "stop_recording" }, { "do": "recognize" }, { "do": "history" },
                         { "do": "insert" }, { "do": "type_text", "text": " " } ] },
            { "id": "x6", "from": 0, "on": "double_tap", "keys": "fn", "to": 0, "steps": [] },
            { "id": "x7", "from": 0, "on": "command", "keys": "toggle", "to": 2,
              "steps": [ { "do": "start_recording" } ] }
        ]
    })
}

#[test]
fn reading_writing_and_reading_again_gives_the_same_file() {
    let file = from_a_newer_version();
    let read = Workflow::from_json(&file).unwrap();
    let written = read.to_json();
    assert_eq!(written, file, "what was written isn't what was read");
    let again = Workflow::from_json(&written).unwrap();
    assert_eq!(again, read);
    assert_eq!(
        serde_json::to_string(&again.to_json()).unwrap(),
        serde_json::to_string(&written).unwrap()
    );
}

#[test]
fn an_unknown_field_in_a_step_is_kept_with_its_step() {
    let read = Workflow::from_json(&from_a_newer_version()).unwrap();
    let start = &read.exits[0].steps[0];
    assert_eq!(start.action, Action::StartRecording);
    assert_eq!(start.extra.get("sound"), Some(&json!("soft")));
    let unknown = &read.exits[3].steps[6];
    assert_eq!(unknown.action, Action::Unknown("speak_aloud".to_string()));
    assert_eq!(unknown.extra.get("voice"), Some(&json!("Anna")));
    assert_eq!(
        read.exits[3].steps[2].prompt_id.as_deref(),
        Some("mail_reply")
    );
}

#[test]
fn what_this_version_doesn_t_know_reads_as_unknown_and_stays() {
    let read = Workflow::from_json(&from_a_newer_version()).unwrap();
    assert_eq!(read.exits[5].on, On::Unknown("double_tap".to_string()));
    let pieces = read.exits[3].pieces.as_ref().unwrap();
    assert_eq!(
        pieces.text.as_ref().unwrap().after,
        Some(After::Unknown("archived".to_string()))
    );
    assert_eq!(pieces.context.as_ref().unwrap().along, Some(false));
    assert_eq!(read.defaults.pieces.extra.len(), 1);
    assert_eq!(read.extra.get("colour"), Some(&json!("teal")));
    // A list of circles is no field of this version's: kept as it was.
    assert_eq!(read.extra.get("circles").unwrap()[0]["x"], json!(120));
    assert_eq!(read.hold_ms_of(&read.exits[2]), 450);
}

#[test]
fn a_file_without_defaults_has_those_of_the_factory() {
    let read = Workflow::from_json(&json!({ "format": 1, "hold_ms": 300 })).unwrap();
    assert!(!read.defaults.earlier_dictations);
    let pieces = read.default_pieces();
    assert_eq!(pieces, Pieces::factory());
    assert_eq!(pieces.text.after, After::Disabled);
    assert!(pieces.text.along);
    assert_eq!(pieces.context.after, After::Kept);
    assert!(pieces.context.along);
    assert!(read.exits.is_empty());
    // A new workflow writes every value.
    let new = Workflow::new(300).to_json();
    assert_eq!(
        new["defaults"]["pieces"],
        json!({
            "text": { "along": true, "after": "disabled" },
            "context": { "along": true, "after": "kept" }
        })
    );
}

#[test]
fn a_rule_for_the_pieces_written_in_part_runs_whole_and_is_written_as_it_was() {
    let file = json!({
        "format": 1,
        "hold_ms": 300,
        "defaults": { "pieces": {
            "text": { "after": "removed" },
            "context": { "along": false, "keep_for": "a day" }
        } }
    });
    let read = Workflow::from_json(&file).unwrap();
    let pieces = read.default_pieces();
    assert!(pieces.text.along, "the factory's");
    assert_eq!(pieces.text.after, After::Removed);
    assert!(!pieces.context.along);
    assert_eq!(pieces.context.after, After::Kept, "the factory's");
    let written = &read.defaults.pieces;
    assert_eq!(
        written.context.as_ref().unwrap().extra.get("keep_for"),
        Some(&json!("a day"))
    );
    // Second review 15: written again, nothing is filled in silently, and
    // the checks point it out.
    assert_eq!(
        read.to_json()["defaults"]["pieces"],
        file["defaults"]["pieces"]
    );
    let again = Workflow::from_json(&read.to_json()).unwrap();
    assert_eq!(again, read);
    assert_eq!(
        check(&read, &super::on_macos()),
        vec![Problem::PiecesInPart]
    );
    assert_eq!(Problem::PiecesInPart.severity(), Severity::Hint);
}

#[test]
fn a_workflow_of_a_newer_form_is_kept_whole_and_never_run() {
    let mut file = from_a_newer_version();
    file["format"] = json!(FORMAT + 1);
    file["exits"][0]["on"] = json!("press_twice");
    let error = Workflow::from_json(&file).unwrap_err();
    assert_eq!(error, format!("workflow-newer:{}", FORMAT + 1));
    let stored = Stored::read(&file);
    assert_eq!(stored, Stored::Newer(file.clone()));
    assert_eq!(stored.to_json(), file);
    assert_eq!(stored.runs(), None);
    let known = Stored::read(&from_a_newer_version());
    assert!(matches!(known, Stored::Known(_)));
    assert!(known.runs().is_some());
    assert_eq!(known.to_json(), from_a_newer_version());
}

#[test]
fn a_workflow_this_version_can_t_read_is_kept_as_it_was_and_never_run() {
    // Second review 15: of form 1, but a field of the wrong kind; and one
    // without a form.
    let mut file = from_a_newer_version();
    file["hold_ms"] = json!("slow");
    for file in [file, json!({ "hold_ms": 300, "exits": [] })] {
        let stored = Stored::read(&file);
        let Stored::Unreadable { value, reason } = &stored else {
            panic!("{stored:?}");
        };
        assert_eq!(value, &file);
        assert!(reason.starts_with("workflow-unreadable:"), "{reason}");
        assert_eq!(stored.to_json(), file);
        assert_eq!(stored.runs(), None);
    }
}

#[test]
fn an_exit_s_pieces_are_the_defaults_with_its_changes() {
    let read = Workflow::from_json(&from_a_newer_version()).unwrap();
    let changed = read.pieces_of(&read.exits[3]);
    assert_eq!(changed.text.after, After::Unknown("archived".to_string()));
    assert!(changed.text.along, "the workflow's");
    assert!(!changed.context.along);
    assert_eq!(changed.context.after, After::Kept, "the workflow's");
    assert_eq!(read.pieces_of(&read.exits[0]), read.default_pieces());
}

#[test]
fn a_file_that_isn_t_a_workflow_says_so() {
    let error = Workflow::from_json(&json!({ "format": "one" })).unwrap_err();
    assert!(error.starts_with("workflow-unreadable:"), "{error}");
}

#[test]
fn every_action_and_event_keeps_its_name() {
    for name in [
        "start_recording",
        "start_secret",
        "reveal_recording",
        "discard_recording",
        "pass_key",
        "stop_recording",
        "recognize",
        "start_instruction",
        "post_process",
        "post_process_with_instruction",
        "history",
        "insert",
        "clipboard",
        "type_text",
        "send_key",
    ] {
        let action = Action::from(name.to_string());
        assert!(!matches!(action, Action::Unknown(_)), "{name}");
        assert_eq!(action.name(), name);
    }
    for name in ["press", "release", "time", "command"] {
        let on = On::from(name.to_string());
        assert!(!matches!(on, On::Unknown(_)), "{name}");
        assert_eq!(on.name(), name);
    }
}

/// An older version finds the first key where it always was, and keeps the
/// others; a file without further ones is the same byte for byte.
#[test]
fn further_keys_have_a_field_of_their_own_which_one_key_leaves_out() {
    let mut several = Workflow::new(300);
    let mut exit = super::exit("a", 0, On::Press, Some("return"), 0, Vec::new());
    several.exits.push(exit.clone());
    assert!(!several.to_json().to_string().contains("more_keys"));
    exit.set_keys(["return", "shift+return", "space"].map(str::to_string));
    several.exits = vec![exit];
    let file = several.to_json();
    assert_eq!(file["exits"][0]["keys"], "return");
    assert_eq!(
        file["exits"][0]["more_keys"],
        json!(["shift+return", "space"])
    );
    assert_eq!(Workflow::from_json(&file).unwrap(), several);
}
