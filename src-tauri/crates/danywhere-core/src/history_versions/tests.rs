use super::*;

use VersionAuthor::{Ai, Transcription, User};

pub fn v(text: &str, by: VersionAuthor) -> HistoryVersion {
    test_version(text, by)
}

pub fn step(by: VersionAuthor, at: i64) -> VersionStep {
    VersionStep {
        by,
        at: Some(at),
        prompt_name: None,
        model: None,
        spoken_instruction: false,
        prompts: Vec::new(),
        profile: None,
        provider: None,
        instruction: None,
        selection: None,
        request: None,
        server: None,
        text_pieces: 0,
        added_later: false,
        took_ms: None,
        replaced: None,
    }
}

pub fn texts(versions: &[HistoryVersion]) -> Vec<&str> {
    versions.iter().map(|v| v.text.as_str()).collect()
}

pub fn authors(versions: &[HistoryVersion]) -> Vec<Vec<VersionAuthor>> {
    versions
        .iter()
        .map(|v| v.steps.iter().map(|s| s.by).collect())
        .collect()
}

pub fn times(versions: &[HistoryVersion]) -> Vec<Vec<Option<i64>>> {
    versions
        .iter()
        .map(|v| v.steps.iter().map(|s| s.at).collect())
        .collect()
}

pub fn old<'a>(
    transcription: &'a str,
    transcription_correction: Option<&'a str>,
    post_processed: Option<&'a str>,
    from_correction: Option<&'a str>,
    post_processed_correction: Option<&'a str>,
) -> Vec<HistoryVersion> {
    StackColumns {
        transcription,
        versions: None,
        transcription_correction,
        post_processed,
        post_processed_correction,
        from_correction,
        ..Default::default()
    }
    .versions()
}

// ---- Derived from the columns of before ------------------------------

#[test]
fn without_post_processing_or_correction_the_transcription_is_alone() {
    let versions = old("raw", None, None, None, None);
    assert_eq!(versions, vec![HistoryVersion::transcription("raw")]);
    assert_eq!(authors(&versions), vec![vec![Transcription]]);
}

#[test]
fn a_corrected_transcription_is_a_users_version() {
    let versions = old("raw", Some("raw fixed"), None, None, None);
    assert_eq!(texts(&versions), vec!["raw", "raw fixed"]);
    assert_eq!(authors(&versions), vec![vec![Transcription], vec![User]]);
}

#[test]
fn a_post_processing_is_an_ai_version() {
    let versions = old("raw", None, Some("Clean."), None, None);
    assert_eq!(texts(&versions), vec!["raw", "Clean."]);
    assert_eq!(authors(&versions), vec![vec![Transcription], vec![Ai]]);
}

#[test]
fn a_post_processing_made_from_a_correction_sits_on_it() {
    let versions = old(
        "raw",
        Some("raw fixed"),
        Some("Clean."),
        Some("raw fixed"),
        None,
    );
    assert_eq!(texts(&versions), vec!["raw", "raw fixed", "Clean."]);
    assert_eq!(
        authors(&versions),
        vec![vec![Transcription], vec![User], vec![Ai]]
    );
}

#[test]
fn a_correction_the_post_processing_was_not_made_from_is_left_out() {
    // Corrected after the post-processing ("outdated" before versions).
    let after = old("raw", Some("raw fixed"), Some("Clean."), None, None);
    assert_eq!(texts(&after), vec!["raw", "Clean."]);
    // Corrected again after the post-processing was made from the first.
    let again = old(
        "raw",
        Some("raw fixed again"),
        Some("Clean."),
        Some("raw fixed"),
        None,
    );
    assert_eq!(texts(&again), vec!["raw", "raw fixed", "Clean."]);
}

#[test]
fn a_corrected_post_processing_is_a_users_version_on_top() {
    let versions = old("raw", None, Some("Clean."), None, Some("Cleaner."));
    assert_eq!(texts(&versions), vec!["raw", "Clean.", "Cleaner."]);
    assert_eq!(
        authors(&versions),
        vec![vec![Transcription], vec![Ai], vec![User]]
    );
    let all = old(
        "raw",
        Some("raw fixed"),
        Some("Clean."),
        Some("raw fixed"),
        Some("Cleaner."),
    );
    assert_eq!(texts(&all), vec!["raw", "raw fixed", "Clean.", "Cleaner."]);
}

#[test]
fn blank_texts_count_as_none() {
    assert_eq!(
        texts(&old("raw", Some("raw fixed"), Some("  \n"), None, None)),
        vec!["raw", "raw fixed"]
    );
    assert_eq!(texts(&old("raw", Some(" "), None, None, None)), vec!["raw"]);
    assert_eq!(
        texts(&old("raw", None, Some("Clean."), Some(" "), Some("\n"))),
        vec!["raw", "Clean."]
    );
}

#[test]
fn derived_steps_without_the_entrys_time_have_none_and_no_prompt() {
    let versions = old(
        "raw",
        Some("raw fixed"),
        Some("Clean."),
        Some("raw fixed"),
        Some("Cleaner."),
    );
    assert_eq!(versions.len(), 4);
    for step in versions.iter().flat_map(|v| &v.steps) {
        assert_eq!(step.at, None);
        assert_eq!(step.prompt_name, None);
    }
}

#[test]
fn derived_steps_that_happened_when_the_entry_was_made_get_its_time() {
    let columns = |is_file| StackColumns {
        transcription: "raw",
        post_processed: Some("Clean."),
        post_processed_correction: Some("Cleaner."),
        made_at: Some(5_000),
        is_file,
        ..Default::default()
    };
    // A dictation post-processed right away.
    assert_eq!(
        times(&columns(false).versions()),
        vec![vec![Some(5_000)], vec![Some(5_000)], vec![None]]
    );
    // A file's post-processing may have come later.
    assert_eq!(
        times(&columns(true).versions()),
        vec![vec![Some(5_000)], vec![None], vec![None]]
    );
    // So did one made from a correction.
    let from_correction = StackColumns {
        transcription_correction: Some("raw fixed"),
        from_correction: Some("raw fixed"),
        ..columns(false)
    };
    assert_eq!(
        times(&from_correction.versions()),
        vec![vec![Some(5_000)], vec![None], vec![None], vec![None]]
    );
}

#[test]
fn a_new_entry_has_the_stack_reading_it_back_gives() {
    assert_eq!(
        texts(&versions_of_new_entry("raw", None, None, None)),
        vec!["raw"]
    );
    let processed = versions_of_new_entry("raw", Some("Clean."), Some(7_000), None);
    assert_eq!(texts(&processed), vec!["raw", "Clean."]);
    assert_eq!(authors(&processed), vec![vec![Transcription], vec![Ai]]);
    assert_eq!(
        times(&processed),
        vec![vec![Some(7_000)], vec![Some(7_000)]]
    );
}

// ---- Stored ------------------------------------------------------------

fn stored<'a>(transcription: &'a str, json: &'a str) -> StackColumns<'a> {
    StackColumns {
        transcription,
        versions: Some(json),
        transcription_correction: Some("old correction"),
        post_processed: Some("Old post-processing."),
        post_processed_correction: Some("Old correction of it."),
        ..Default::default()
    }
}

/// The versions above the transcription as DanyWhere 0.2 stored them.
pub fn above_json(versions: &[HistoryVersion]) -> String {
    serde_json::to_string(versions).unwrap()
}

#[test]
fn the_versions_above_the_transcription_from_before_are_still_read() {
    let json = above_json(&[v("Clean.", Ai), v("Clean, mine.", User)]);
    let columns = stored("raw", &json);
    let versions = columns.versions();
    assert_eq!(texts(&versions), vec!["raw", "Clean.", "Clean, mine."]);
    assert_eq!(
        authors(&versions),
        vec![vec![Transcription], vec![Ai], vec![User]]
    );
    assert_eq!(texts(&stored("raw", "[]").versions()), vec!["raw"]);
}

#[test]
fn a_whole_stack_is_read_as_stored_without_the_transcription_column() {
    let json = stored_json(&[v("Clean.", Ai), HistoryVersion::transcription("raw")]).unwrap();
    let versions = stored("stale", &json).versions();
    assert_eq!(texts(&versions), vec!["Clean.", "raw"]);
    assert_eq!(authors(&versions), vec![vec![Ai], vec![Transcription]]);
}

#[test]
fn an_empty_whole_stack_is_the_transcription_alone() {
    let versions = stored("raw", r#"{"stack":[]}"#).versions();
    assert_eq!(versions, vec![HistoryVersion::transcription("raw")]);
}

#[test]
fn unreadable_stored_versions_fall_back_to_the_columns_of_before() {
    let columns = stored("raw", "{not json");
    assert_eq!(
        texts(&columns.versions()),
        vec!["raw", "Old post-processing.", "Old correction of it."]
    );
}

#[test]
fn the_texts_are_those_of_the_versions() {
    let derived = StackColumns {
        transcription: "raw",
        transcription_correction: Some("raw fixed"),
        post_processed: Some("Clean."),
        from_correction: Some("raw fixed"),
        ..Default::default()
    };
    let above = above_json(&[v("one", User), v("two", Ai)]);
    let whole = stored_json(&[v("two", Ai), HistoryVersion::transcription("raw")]).unwrap();
    for columns in [derived, stored("raw", &above), stored("stale", &whole)] {
        let versions = columns.versions();
        let texts_only: Vec<String> = columns.texts().into_iter().map(Cow::into_owned).collect();
        assert_eq!(texts_only, texts(&versions));
        assert!(versions.len() > 1);
    }
}

#[test]
fn the_column_stores_the_whole_stack() {
    let json = stored_json(&[
        HistoryVersion::transcription("raw"),
        HistoryVersion::made_of(
            "Clean.",
            VersionStep {
                by: Ai,
                at: Some(1_700_000_000_123),
                prompt_name: Some("E-Mail".to_string()),
                model: None,
                spoken_instruction: false,
                prompts: Vec::new(),
                profile: None,
                provider: None,
                instruction: None,
                selection: None,
                request: None,
                server: None,
                text_pieces: 0,
                added_later: false,
                took_ms: None,
                replaced: None,
            },
        ),
    ])
    .unwrap();
    assert_eq!(
        json,
        r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":null,"prompt_name":null}]},{"text":"Clean.","steps":[{"by":"ai","at":1700000000123,"prompt_name":"E-Mail"}]}]}"#
    );
}

#[test]
fn the_column_stores_the_model_of_a_transcription() {
    let json = stored_json(&[HistoryVersion::transcribed_by(
        "raw",
        Some(5),
        Some("canary-1b-v2"),
    )])
    .unwrap();
    assert_eq!(
        json,
        r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":5,"prompt_name":null,"model":"canary-1b-v2"}]}]}"#
    );
}

// DanyWhere: what a DanyWhere server had to do with a transcription
// (`VersionStep::server`), from its runs to the entry's column.

/// The server of these tests computed it.
fn the_server_ran() -> StepServer {
    StepServer::ran(Some("trooper-frankfurt".into()))
}

/// This computer computed it although that server was set.
fn here_for(part: ServerPart, sent: bool) -> StepServer {
    StepServer::here(Some("trooper-frankfurt".into()), part, sent)
}

#[test]
fn the_runs_of_a_transcription_say_together_what_the_server_had_to_do_with_it() {
    // No run was made with a server set.
    assert_eq!(StepServer::of_runs([None, None]), None);
    assert_eq!(StepServer::of_runs(Vec::new()), None);
    // The server ran every piece.
    assert_eq!(
        StepServer::of_runs([Some(the_server_ran()), Some(the_server_ran())]),
        Some(the_server_ran())
    );
    // It failed the second piece: this computer wrote the text for that
    // reason, and the server got audio.
    assert_eq!(
        StepServer::of_runs([
            Some(the_server_ran()),
            Some(here_for(ServerPart::Failed, true)),
            Some(here_for(ServerPart::Failed, false)),
        ]),
        Some(here_for(ServerPart::Failed, true))
    );
    // The model left the server after the first piece: the piece it ran
    // it got.
    assert_eq!(
        StepServer::of_runs([
            Some(the_server_ran()),
            Some(here_for(ServerPart::NotOffered, false)),
        ]),
        Some(here_for(ServerPart::NotOffered, true))
    );
    // This computer ran every piece, and the server got nothing.
    assert_eq!(
        StepServer::of_runs([
            Some(here_for(ServerPart::Unreachable, false)),
            Some(here_for(ServerPart::Unreachable, false)),
        ]),
        Some(here_for(ServerPart::Unreachable, false))
    );
    // The reason is the first one given, the name the first one known.
    assert_eq!(
        StepServer::of_runs([
            Some(StepServer::here(None, ServerPart::Unreachable, false)),
            Some(here_for(ServerPart::NotOffered, false)),
        ]),
        Some(here_for(ServerPart::Unreachable, false))
    );
    // A server set in the middle of a recording: the pieces before it
    // were none of its.
    assert_eq!(
        StepServer::of_runs([None, Some(here_for(ServerPart::NotOffered, false))]),
        Some(here_for(ServerPart::NotOffered, false))
    );
    assert_eq!(
        StepServer::of_runs([None, Some(the_server_ran())]),
        Some(here_for(ServerPart::NotAsked, true))
    );
}

// DanyWhere (user, 2026-12-08): whether the job a server got carried the
// profile's API key (`StepServer::with_key`), for History's line "Sent".

#[test]
fn a_job_to_hand_on_takes_the_key_to_the_server_wherever_it_goes() {
    // Handed on: the key went with it.
    assert!(the_server_ran().of_a_job(true).with_key);
    // Got and not done: the server has the key all the same.
    assert!(here_for(ServerPart::Failed, true).of_a_job(true).with_key);
    assert!(
        here_for(ServerPart::Unreachable, true)
            .of_a_job(true)
            .with_key
    );
    // Never sent: no key left this computer.
    for part in [
        ServerPart::Unreachable,
        ServerPart::Failed,
        ServerPart::NotOffered,
    ] {
        assert!(!here_for(part, false).of_a_job(true).with_key, "{part:?}");
    }
    // A model of the server's own is asked without a key.
    assert!(!the_server_ran().of_a_job(false).with_key);
    assert!(!here_for(ServerPart::Failed, true).of_a_job(false).with_key);
    // Nothing else of the step changes.
    assert_eq!(
        StepServer {
            with_key: false,
            ..the_server_ran().of_a_job(true)
        },
        the_server_ran()
    );
    // A recording carries none: its step is made of its runs.
    assert_eq!(
        StepServer::of_runs([Some(the_server_ran())]).map(|step| step.with_key),
        Some(false)
    );
}

#[test]
fn the_key_is_kept_in_the_column_only_where_one_went() {
    let with_key = the_server_ran().of_a_job(true);
    let kept = serde_json::to_string(&with_key).unwrap();
    assert_eq!(
        kept,
        r#"{"name":"trooper-frankfurt","part":"ran","sent":true,"with_key":true}"#
    );
    assert_eq!(serde_json::from_str::<StepServer>(&kept).unwrap(), with_key);
    // Without one the column reads as it did before the key was kept,
    // and a step stored then reads as one without a key.
    let before = r#"{"name":"trooper-frankfurt","part":"ran","sent":true}"#;
    assert_eq!(serde_json::to_string(&the_server_ran()).unwrap(), before);
    let stored_before: StepServer = serde_json::from_str(before).unwrap();
    assert!(!stored_before.with_key);
    assert_eq!(stored_before, the_server_ran());
}

#[test]
fn a_recording_a_server_previewed_says_that_the_server_got_its_audio() {
    assert_eq!(
        StepServer::heard_by_a_server(Some(the_server_ran())),
        Some(the_server_ran())
    );
    assert_eq!(
        StepServer::heard_by_a_server(Some(here_for(ServerPart::NotOffered, false))),
        Some(here_for(ServerPart::NotOffered, true))
    );
    // Nothing said of a server, and one got the audio all the same.
    assert_eq!(
        StepServer::heard_by_a_server(None),
        Some(StepServer::here(None, ServerPart::NotAsked, true))
    );
}

#[test]
fn a_new_entry_keeps_what_the_server_had_to_do_with_its_transcription() {
    let made = || versions_of_new_entry("raw", Some("Clean."), Some(5_000), Some("ultra"));
    let mut versions = made();
    note_the_server(&mut versions, Some(&the_server_ran()));
    assert_eq!(versions[0].steps[0].server, Some(the_server_ran()));
    assert_eq!(
        versions[1].steps[0].server, None,
        "the ✨ step says of itself where it ran"
    );
    // The entry's columns of before don't hold it: its stack is stored.
    let mut entry = test_entry(versions.clone());
    entry.timestamp = 5;
    entry.post_processed_text = Some("Clean.".into());
    entry.transcription_model = Some("ultra".into());
    let column = column_of_new_entry(&entry)
        .unwrap()
        .expect("the stack is stored");
    assert!(
        column.contains(r#""server":{"name":"trooper-frankfurt","part":"ran","sent":true}"#),
        "{column}"
    );
    assert_eq!(stored("raw", &column).versions(), versions);

    // Without a server set nothing changes, and the column stays empty.
    let mut plain = made();
    note_the_server(&mut plain, None);
    assert_eq!(plain, made());
    entry.versions = plain;
    assert_eq!(column_of_new_entry(&entry).unwrap(), None);
}

#[test]
fn a_transcription_made_again_keeps_what_the_server_had_to_do_with_it() {
    let old = [HistoryVersion::transcribed("old", Some(1))];
    let new = NewTranscription {
        text: "new".into(),
        model: Some("ultra".into()),
        server: Some(here_for(ServerPart::Failed, true)),
        ..Default::default()
    };
    let versions = with_new_transcription(&old, &new, 9);
    assert_eq!(texts(&versions), vec!["old", "new"]);
    assert_eq!(
        versions[1].steps[0].server,
        Some(here_for(ServerPart::Failed, true))
    );
    assert_eq!(
        versions[0].steps[0].server, None,
        "the older one keeps what it says"
    );
}

// ---- What an entry is ------------------------------------------------

#[test]
fn the_entry_is_its_top_version() {
    let entry = test_entry(vec![
        HistoryVersion::transcription("raw"),
        v("Clean.", Ai),
        v("Clean, mine.", User),
    ]);
    assert_eq!(entry_text(&entry), "Clean, mine.");
    let alone = test_entry(vec![HistoryVersion::transcription("raw")]);
    assert_eq!(entry_text(&alone), "raw");
}

#[test]
fn has_ai_step_looks_at_every_step() {
    let mut edited = v("Clean.", User);
    edited.steps.push(step(Ai, 1));
    assert!(has_ai_step(&[HistoryVersion::transcription("raw"), edited]));
    assert!(!has_ai_step(&[
        HistoryVersion::transcription("raw"),
        v("mine", User)
    ]));
}

#[test]
fn the_transcript_is_found_by_its_step_wherever_it_is() {
    let moved = [v("Clean.", Ai), HistoryVersion::transcription("raw")];
    assert_eq!(transcript_index(&moved), Some(1));
    assert_eq!(transcript(&moved).map(|v| v.text.as_str()), Some("raw"));
    assert_eq!(transcript_index(&[v("Clean.", Ai), v("mine", User)]), None);
    assert_eq!(transcript_index(&[]), None);
}

#[test]
fn the_transcript_is_the_one_the_speech_model_made_last() {
    let again = [
        HistoryVersion::transcribed("old", Some(1)),
        v("Old.", Ai),
        HistoryVersion::transcribed("new", Some(5)),
    ];
    assert_eq!(transcript_index(&again), Some(2));
    // Moved below the old one, it is still the last one made.
    let moved = [
        HistoryVersion::transcribed("new", Some(5)),
        HistoryVersion::transcribed("old", Some(1)),
    ];
    assert_eq!(transcript_index(&moved), Some(0));
    // One without a time is the oldest; of equal times the higher one.
    let untimed = [
        HistoryVersion::transcribed("timed", Some(1)),
        HistoryVersion::transcription("untimed"),
    ];
    assert_eq!(transcript_index(&untimed), Some(0));
    let equal = [
        HistoryVersion::transcription("a"),
        HistoryVersion::transcription("b"),
    ];
    assert_eq!(transcript_index(&equal), Some(1));
}

#[test]
fn handys_transcription_column_holds_the_transcript_else_the_top() {
    assert_eq!(
        transcript_column(&[v("Clean.", Ai), HistoryVersion::transcription("raw")]),
        "raw"
    );
    assert_eq!(
        transcript_column(&[v("mine", User), v("Clean.", Ai)]),
        "Clean."
    );
    assert_eq!(transcript_column(&[]), "");
}

// ---- Saving the user's edit ------------------------------------------

pub fn stack() -> Vec<HistoryVersion> {
    vec![
        HistoryVersion::transcription("raw"),
        v("Clean.", Ai),
        v("Clean, mine.", User),
    ]
}

#[test]
fn a_new_version_on_the_transcription() {
    let versions = save_version(
        &[HistoryVersion::transcription("raw")],
        0,
        "raw fixed",
        SaveVersionMode::New,
        42,
    )
    .unwrap()
    .expect("changed");
    assert_eq!(texts(&versions), vec!["raw", "raw fixed"]);
    assert_eq!(versions[1].steps, vec![step(User, 42)]);
}

#[test]
fn an_edit_of_any_version_saved_as_new_goes_on_top() {
    for base in 0..3 {
        let versions = save_version(&stack(), base, "Other.", SaveVersionMode::New, 42)
            .unwrap()
            .expect("changed");
        assert_eq!(
            texts(&versions),
            vec!["raw", "Clean.", "Clean, mine.", "Other."],
            "base {base}"
        );
    }
}

#[test]
fn replacing_the_top_keeps_its_steps_and_adds_one() {
    let versions = save_version(
        &stack()[..2],
        1,
        "Clean, fixed.",
        SaveVersionMode::Replace,
        42,
    )
    .unwrap()
    .expect("changed");
    assert_eq!(texts(&versions), vec!["raw", "Clean, fixed."]);
    assert_eq!(
        versions[1].steps,
        vec![VersionStep::new(Ai, None), step(User, 42)]
    );
}

#[test]
fn only_the_top_is_replaced() {
    for base in [0, 1] {
        assert_eq!(
            save_version(&stack(), base, "Other.", SaveVersionMode::Replace, 42),
            Err(VersionError::NotTop),
            "base {base}"
        );
    }
}

#[test]
fn a_transcription_on_top_is_replaced_like_any_version() {
    let versions = save_version(
        &[HistoryVersion::transcription("raw")],
        0,
        "raw fixed",
        SaveVersionMode::Replace,
        42,
    )
    .unwrap()
    .expect("changed");
    assert_eq!(texts(&versions), vec!["raw fixed"]);
    assert_eq!(authors(&versions), vec![vec![Transcription, User]]);
}

#[test]
fn replacing_the_top_with_the_text_below_keeps_both() {
    let versions = save_version(&stack(), 2, "Clean.", SaveVersionMode::Replace, 42)
        .unwrap()
        .expect("changed");
    assert_eq!(texts(&versions), vec!["raw", "Clean.", "Clean."]);
}

#[test]
fn an_unchanged_text_changes_nothing() {
    assert_eq!(
        save_version(&stack(), 1, " Clean.\n", SaveVersionMode::New, 42),
        Ok(None)
    );
    assert_eq!(
        save_version(&stack(), 2, "Clean, mine.", SaveVersionMode::Replace, 42),
        Ok(None)
    );
    assert_eq!(
        save_version(&stack(), 0, "raw", SaveVersionMode::New, 42),
        Ok(None)
    );
}

#[test]
fn a_new_version_equal_to_the_top_changes_nothing() {
    assert_eq!(
        save_version(&stack(), 0, "Clean, mine.", SaveVersionMode::New, 42),
        Ok(None)
    );
}

#[test]
fn a_blank_text_is_refused() {
    for mode in [SaveVersionMode::Replace, SaveVersionMode::New] {
        assert_eq!(
            save_version(&stack(), 2, " \n ", mode, 42),
            Err(VersionError::Blank)
        );
    }
}

#[test]
fn an_unknown_version_is_refused() {
    assert_eq!(
        save_version(&stack(), 3, "x", SaveVersionMode::New, 42),
        Err(VersionError::NoSuchVersion)
    );
}

#[test]
fn a_saved_text_keeps_its_line_breaks_but_not_outer_blanks() {
    let versions = save_version(&stack(), 2, "  first\nsecond \n", SaveVersionMode::New, 42)
        .unwrap()
        .expect("changed");
    assert_eq!(versions[3].text, "first\nsecond");
}

#[test]
fn the_errors_reach_the_frontend_as_codes() {
    assert_eq!(VersionError::Blank.to_string(), "blank");
    assert_eq!(VersionError::NoSuchVersion.to_string(), "no_such_version");
    assert_eq!(VersionError::NotTop.to_string(), "not_top");
    assert_eq!(VersionError::LastVersion.to_string(), "last_version");
    assert_eq!(
        anyhow::Error::from(VersionError::Blank).to_string(),
        "blank"
    );
}

#[test]
fn the_modes_reach_the_frontend_in_snake_case() {
    assert_eq!(
        serde_json::to_string(&SaveVersionMode::Replace).unwrap(),
        "\"replace\""
    );
    assert_eq!(
        serde_json::to_string(&SaveVersionMode::New).unwrap(),
        "\"new\""
    );
    assert_eq!(
        serde_json::to_string(&Transcription).unwrap(),
        "\"transcription\""
    );
}

// ---- Deleting and moving ---------------------------------------------

#[test]
fn any_version_can_be_deleted_the_transcription_too() {
    let cases = [
        (0, vec!["Clean.", "Clean, mine."]),
        (1, vec!["raw", "Clean, mine."]),
        (2, vec!["raw", "Clean."]),
    ];
    for (index, left) in cases {
        let versions = delete_version(&stack(), index).expect("deleted");
        assert_eq!(texts(&versions), left, "version {index}");
    }
}

#[test]
fn the_last_version_is_never_deleted() {
    assert_eq!(
        delete_version(&[HistoryVersion::transcription("raw")], 0),
        Err(VersionError::LastVersion)
    );
    assert_eq!(
        delete_version(&stack(), 3),
        Err(VersionError::NoSuchVersion)
    );
}

#[test]
fn a_version_moves_to_any_place() {
    let moved = |from, to| texts(&move_version(&stack(), from, to).unwrap().unwrap()).join(" | ");
    assert_eq!(moved(0, 2), "Clean. | Clean, mine. | raw");
    assert_eq!(moved(2, 0), "Clean, mine. | raw | Clean.");
    assert_eq!(moved(1, 2), "raw | Clean, mine. | Clean.");
    assert_eq!(moved(1, 0), "Clean. | raw | Clean, mine.");
}

#[test]
fn a_moved_version_keeps_its_steps() {
    let mut versions = stack();
    versions[1].steps.push(step(User, 3));
    let moved = move_version(&versions, 1, 2).unwrap().unwrap();
    assert_eq!(moved[2], versions[1]);
    assert_eq!(moved[1], versions[2]);
}

#[test]
fn moving_a_version_to_its_place_changes_nothing() {
    assert_eq!(move_version(&stack(), 1, 1), Ok(None));
    assert_eq!(
        move_version(&stack(), 3, 0),
        Err(VersionError::NoSuchVersion)
    );
    assert_eq!(
        move_version(&stack(), 0, 3),
        Err(VersionError::NoSuchVersion)
    );
}

// ---- Post-processing -----------------------------------------------------

use PostProcessTarget::{InPlaceOfAiTop, OnTop};

#[test]
fn post_processing_starts_from_the_version_chosen_or_the_top() {
    assert_eq!(post_processing_input(&stack(), None), Ok(2));
    assert_eq!(post_processing_input(&stack(), Some(0)), Ok(0));
    assert_eq!(post_processing_input(&stack(), Some(1)), Ok(1));
    assert_eq!(
        post_processing_input(&stack(), Some(3)),
        Err(VersionError::NoSuchVersion)
    );
    assert_eq!(
        post_processing_input(&[], None),
        Err(VersionError::NoSuchVersion)
    );
}

#[test]
fn post_processing_puts_its_result_on_top() {
    let versions =
        apply_post_processing(&stack(), OnTop, "Polished.", step(Ai, 9)).expect("a new version");
    assert_eq!(
        texts(&versions),
        vec!["raw", "Clean.", "Clean, mine.", "Polished."]
    );
    assert_eq!(versions[3].steps, vec![step(Ai, 9)]);
}

#[test]
fn a_result_equal_to_the_top_changes_nothing() {
    assert_eq!(
        apply_post_processing(&stack(), OnTop, " Clean, mine. ", step(Ai, 9)),
        None
    );
    // Equal to a version below the top, it still goes on top.
    let applied = apply_post_processing(&stack(), OnTop, "Clean.", step(Ai, 9));
    assert_eq!(
        applied.as_deref().map(texts),
        Some(vec!["raw", "Clean.", "Clean, mine.", "Clean."])
    );
}

#[test]
fn the_redo_for_another_application_replaces_the_dictations_post_processing() {
    let processed = [HistoryVersion::transcription("raw"), v("Clean.", Ai)];
    let versions =
        apply_post_processing(&processed, InPlaceOfAiTop, "Again.", step(Ai, 9)).expect("in place");
    assert_eq!(texts(&versions), vec!["raw", "Again."]);
    // DanyWhere: keeping where the dictation's own went (`replaced`).
    let (mut redone, own) = (versions[1].steps.clone(), &processed[1].steps);
    assert_eq!(redone[0].replaced.take().as_deref(), own.first());
    assert_eq!(redone, vec![step(Ai, 9)]);
    // Without one, or over the user's text, it goes on top.
    let bare = [HistoryVersion::transcription("raw")];
    let edited = [HistoryVersion::transcription("raw"), v("mine", User)];
    for versions in [&bare[..], &edited[..]] {
        let applied =
            apply_post_processing(versions, InPlaceOfAiTop, "Again.", step(Ai, 9)).expect("on top");
        assert_eq!(applied.len(), versions.len() + 1);
        assert_eq!(applied.last().map(|v| v.text.as_str()), Some("Again."));
    }
}

// ---- Which speech model made a transcription ---------------------------

#[test]
fn the_derived_transcription_names_its_model() {
    let derived = StackColumns {
        transcription: "raw",
        transcription_model: Some("canary-1b-v2"),
        ..Default::default()
    }
    .versions();
    assert_eq!(derived[0].steps[0].model.as_deref(), Some("canary-1b-v2"));
}

#[test]
fn a_stack_stored_before_models_reads_without_one() {
    let json = r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":1000,"prompt_name":null}]}]}"#;
    // The column names the latest transcription's model, which need not
    // be the one that made a stored version.
    let stack = StackColumns {
        transcription: "not read",
        versions: Some(json),
        transcription_model: Some("turbo"),
        ..Default::default()
    }
    .versions();
    assert_eq!(texts(&stack), vec!["raw"]);
    assert_eq!(stack[0].steps[0].model, None);
}

/// What made a post-processing, as the request carried it.
pub fn details() -> AiStepDetails {
    AiStepDetails {
        prompts: vec![
            StepPrompt {
                name: "Grammar".into(),
                text: "Fix the grammar.".into(),
            },
            StepPrompt {
                name: "Formal".into(),
                text: "Make it formal.".into(),
            },
        ],
        profile: Some(StepProfile {
            id: "profile_1795300000001".into(),
            name: "Arbeit".into(),
        }),
        provider: Some("anthropic".into()),
        model: Some("claude-sonnet-4-5".into()),
        instruction: Some("translate it into English".into()),
        request: Some(SentRequest {
            system: Some("The frame.\n\nInstructions:\nFix the grammar.".into()),
            user: "<transcript>\nraw\n</transcript>".into(),
            context_entry_ids: vec![3, 7],
        }),
        server: None,
        took_ms: Some(812),
        text_pieces: 0,
        selection: None,
    }
}

#[test]
fn a_step_keeps_what_made_it_in_the_column_and_reads_as_before_without() {
    let mut with = step(Ai, 5);
    with.describe(&details());
    let json = stored_json(&[
        HistoryVersion::transcription("raw"),
        HistoryVersion::made_of("Clean.", with.clone()),
    ])
    .unwrap();
    for key in [
        "prompts",
        "profile",
        "provider",
        "instruction",
        "model",
        "request",
        "took_ms",
    ] {
        assert!(json.contains(&format!("\"{key}\":")), "{key} in {json}");
    }
    assert_eq!(stored("raw", &json).versions()[1].steps, vec![with]);
    // Without them the column reads and writes as before.
    let plain = stored_json(&[HistoryVersion::made_of("Clean.", step(Ai, 5))]).unwrap();
    for key in [
        "prompts",
        "profile",
        "provider",
        "instruction",
        "model",
        "request",
        "took_ms",
    ] {
        assert!(!plain.contains(key), "{key} in {plain}");
    }
    let old =
        r#"{"stack":[{"text":"Clean.","steps":[{"by":"ai","at":5,"prompt_name":"E-Mail"}]}]}"#;
    let read = stored("raw", old).versions();
    assert_eq!(read[0].steps[0].prompt_name.as_deref(), Some("E-Mail"));
    assert!(read[0].steps[0].prompts.is_empty());
    assert_eq!(read[0].steps[0].profile, None);
}

// DanyWhere: what a DanyWhere server had to do with a step
// (`speech_server`).
#[test]
fn a_step_a_server_computed_keeps_the_server_in_the_column() {
    let mut ran = step(Transcription, 5);
    ran.server = Some(StepServer::ran(Some("trooper-frankfurt".into())));
    let json = stored_json(&[HistoryVersion::made_of("raw", ran.clone())]).unwrap();
    assert!(
        json.contains(r#""server":{"name":"trooper-frankfurt","part":"ran","sent":true}"#),
        "{json}"
    );
    assert_eq!(stored("raw", &json).versions()[0].steps, vec![ran]);
}

#[test]
fn a_step_this_computer_computed_with_a_server_set_keeps_why() {
    for (part, code) in [
        (ServerPart::Unreachable, "unreachable"),
        (ServerPart::Failed, "failed"),
        (ServerPart::NotOffered, "not_offered"),
        (ServerPart::NotAsked, "not_asked"),
    ] {
        // A name not known and nothing sent are left out.
        let mut here = step(Transcription, 5);
        here.server = Some(StepServer::here(None, part, false));
        let json = stored_json(&[HistoryVersion::made_of("raw", here.clone())]).unwrap();
        assert!(
            json.contains(&format!(r#""server":{{"part":"{code}"}}"#)),
            "{json}"
        );
        assert_eq!(stored("raw", &json).versions()[0].steps, vec![here]);
    }
    // The server got the audio and this computer wrote the text.
    let mut sent = step(Transcription, 5);
    sent.server = Some(StepServer::here(
        Some("trooper-frankfurt".into()),
        ServerPart::Failed,
        true,
    ));
    let json = stored_json(&[HistoryVersion::made_of("raw", sent.clone())]).unwrap();
    assert!(
        json.contains(r#""server":{"name":"trooper-frankfurt","part":"failed","sent":true}"#),
        "{json}"
    );
    assert_eq!(stored("raw", &json).versions()[0].steps, vec![sent]);
}

#[test]
fn a_step_made_without_a_server_set_reads_and_writes_as_before() {
    let plain = stored_json(&[HistoryVersion::made_of("raw", step(Transcription, 5))]).unwrap();
    assert!(!plain.contains("server"), "{plain}");
    let old =
        r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":5,"prompt_name":null}]}]}"#;
    let read = stored("raw", old).versions();
    assert_eq!(read[0].steps[0].server, None);
    assert_eq!(read[0].steps, vec![step(Transcription, 5)]);
}

#[test]
fn a_server_that_computed_a_step_got_what_the_step_was_made_from() {
    let ran = StepServer::ran(Some("trooper-frankfurt".into()));
    assert_eq!((ran.part, ran.sent), (ServerPart::Ran, true));
    assert_eq!(ran.name.as_deref(), Some("trooper-frankfurt"));
    // This computer's step says itself whether the server got anything.
    let here = StepServer::here(None, ServerPart::Unreachable, false);
    assert_eq!(
        (here.part, here.sent, here.name),
        (ServerPart::Unreachable, false, None)
    );
    assert!(StepServer::here(None, ServerPart::Failed, true).sent);
}

// DanyWhere: what a DanyWhere server had to do with an AI step
// (`post_process_place`).
#[test]
fn an_ai_step_says_what_a_server_had_to_do_with_it() {
    // The server ran it: a model of its own has no provider.
    let ran_there = StepServer::ran(Some("trooper-frankfurt".into()));
    let mut ran = step(Ai, 5);
    ran.describe(&AiStepDetails {
        provider: None,
        model: Some("gemma-4-12b".into()),
        server: Some(ran_there.clone()),
        ..details()
    });
    assert_eq!(ran.server, Some(ran_there));
    assert_eq!(ran.provider, None);
    assert_eq!(ran.model.as_deref(), Some("gemma-4-12b"));
    let json = stored_json(&[
        HistoryVersion::transcription(""),
        HistoryVersion::made_of("Polite.", ran.clone()),
    ])
    .unwrap();
    assert!(
        json.contains(r#""server":{"name":"trooper-frankfurt","part":"ran","sent":true}"#),
        "{json}"
    );
    assert_eq!(stored("", &json).versions()[1].steps, vec![ran]);

    // The server was to and didn't; the profile's provider did.
    let not_there = StepServer::here(None, ServerPart::Unreachable, false);
    let mut here = step(Ai, 5);
    here.describe(&AiStepDetails {
        server: Some(not_there.clone()),
        ..details()
    });
    assert_eq!(here.server, Some(not_there));
    assert_eq!(here.provider.as_deref(), Some("anthropic"));

    // A step no server was to run has no such key.
    let mut plain = step(Ai, 5);
    plain.describe(&details());
    assert_eq!(plain.server, None);
    let json = stored_json(&[HistoryVersion::made_of("Clean.", plain)]).unwrap();
    assert!(!json.contains("\"server\""), "{json}");
}

// DanyWhere: the selected text an AI step of a build before ran with. A
// step of today never has one (`AiStepDetails` has no selection); a stack
// that names one reads it again, and one without reads as none.
#[test]
fn an_ai_step_with_the_selection_of_a_build_before_reads_as_it_was_stored() {
    use crate::text_selection::SelectionUse;
    let old = r#"{"stack":[{"text":"","steps":[]},{"text":"Polite.","steps":[{"by":"ai","at":5,"selection":"rework"}]},{"text":"Clean.","steps":[{"by":"ai","at":6,"selection":"context"}]}]}"#;
    let versions = stored("", old).versions();
    assert_eq!(versions[1].steps[0].selection, Some(SelectionUse::Rework));
    assert_eq!(versions[2].steps[0].selection, Some(SelectionUse::Context));
    let json = stored_json(&versions).unwrap();
    assert!(json.contains("\"selection\":\"rework\""), "{json}");
    assert!(json.contains("\"selection\":\"context\""), "{json}");
    // Without one the column has no such key; older stacks read as none.
    let plain = stored_json(&[HistoryVersion::made_of("Clean.", step(Ai, 5))]).unwrap();
    assert!(!plain.contains("selection"), "{plain}");
    let older =
        r#"{"stack":[{"text":"Clean.","steps":[{"by":"ai","at":5,"prompt_name":"E-Mail"}]}]}"#;
    assert_eq!(stored("raw", older).versions()[0].steps[0].selection, None);
}

// DanyWhere (user, 2026-12-06): an AI step keeps the request it sent,
// word for word, for History's "Show what was sent".
#[test]
fn an_ai_step_keeps_the_request_it_sent_and_older_stacks_read_without() {
    let mut with = step(Ai, 5);
    with.describe(&details());
    assert_eq!(with.request, details().request);
    let json = stored_json(&[
        HistoryVersion::transcription("raw"),
        HistoryVersion::made_of("Clean.", with.clone()),
    ])
    .unwrap();
    assert!(
        json.contains(
            r#""request":{"system":"The frame.\n\nInstructions:\nFix the grammar.","user":"<transcript>\nraw\n</transcript>","context_entry_ids":[3,7]}"#
        ),
        "{json}"
    );
    assert_eq!(stored("raw", &json).versions()[1].steps, vec![with]);
    // One message without context: no system message, no ids.
    let mut single = step(Ai, 5);
    single.describe(&AiStepDetails {
        request: Some(SentRequest {
            system: None,
            user: "all of it".into(),
            context_entry_ids: Vec::new(),
        }),
        ..details()
    });
    let json = stored_json(&[HistoryVersion::made_of("Clean.", single.clone())]).unwrap();
    assert!(
        json.contains(r#""request":{"system":null,"user":"all of it"}"#),
        "{json}"
    );
    assert_eq!(stored("raw", &json).versions()[0].steps, vec![single]);
    // Without one the column has no such key; older stacks read as none.
    let plain = stored_json(&[HistoryVersion::made_of("Clean.", step(Ai, 5))]).unwrap();
    assert!(!plain.contains("request"), "{plain}");
    let old =
        r#"{"stack":[{"text":"Clean.","steps":[{"by":"ai","at":5,"prompt_name":"E-Mail"}]}]}"#;
    assert_eq!(stored("raw", old).versions()[0].steps[0].request, None);
}

// A post-processing from History or "Transcribe Again" gets its step
// through `VersionStep::ai`, a dictation's through `describe_ai_steps`.
#[test]
fn every_way_to_an_ai_step_keeps_the_request() {
    let result = PostProcessed {
        text: "Clean.".into(),
        details: details(),
        ..Default::default()
    };
    assert_eq!(VersionStep::ai(Some(5), &result).request, details().request);
    let mut versions = versions_of_new_entry("raw", Some("Clean."), Some(5), None);
    describe_ai_steps(&mut versions, &details());
    assert_eq!(versions[1].steps[0].request, details().request);
    assert_eq!(versions[0].steps[0].request, None, "not the transcription");
}

#[test]
fn a_step_names_its_profile_as_it_is_named_then() {
    let profiles = vec![crate::profiles::Profile::new(
        "profile_1795300000001",
        "Arbeit",
        crate::profiles::ProfileValues::default(),
    )];
    let named = AiStepDetails::default().in_profile(&profiles, "profile_1795300000001");
    assert_eq!(
        named.profile,
        Some(StepProfile {
            id: "profile_1795300000001".into(),
            name: "Arbeit".into(),
        })
    );
    // A profile that is gone keeps its id, without a name.
    let gone = AiStepDetails::default().in_profile(&profiles, "profile_1795300000009");
    assert_eq!(gone.profile.map(|p| p.name), Some(String::new()));
}

#[test]
fn a_step_with_the_instruction_keeps_the_flag_in_the_column() {
    let mut with = step(Ai, 5);
    with.spoken_instruction = true;
    let json = stored_json(&[
        HistoryVersion::transcription("raw"),
        HistoryVersion::made_of("Clean.", with.clone()),
    ])
    .unwrap();
    assert!(json.contains(r#""spoken_instruction":true"#), "{json}");
    let read = stored("raw", &json).versions();
    assert_eq!(read[1].steps, vec![with]);
    // Without one the column reads as before.
    let plain = stored_json(&[HistoryVersion::made_of("Clean.", step(Ai, 5))]).unwrap();
    assert!(!plain.contains("spoken_instruction"), "{plain}");
}

// ---- A stack deeper than serde_json reads (`deep`) ------------------------

/// The column of a stack [raw, Clean.] whose post-processing keeps a
/// chain of `depth` steps, by turns with Anthropic and on the server, each
/// at a time of its own: what a build without `replaced::compact` stored
/// after so many requests. Written by hand: serializing it would take as
/// deep a stack.
pub fn deep_column(depth: usize) -> String {
    let mut json = String::from(
        r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":1,"prompt_name":null}]},{"text":"Clean.","steps":[{"by":"ai","at":5000,"prompt_name":null,"provider":"anthropic""#,
    );
    for level in 0..depth {
        let way = if level % 2 == 0 {
            r#""provider":"anthropic""#
        } else {
            r#""server":{"name":"trooper-frankfurt","part":"ran","sent":true}"#
        };
        json.push_str(&format!(
            r#","replaced":{{"by":"ai","at":{},"prompt_name":null,{way},"added_later":true"#,
            100 + level
        ));
    }
    json.push_str(&"}".repeat(depth));
    json.push_str("}]}]}");
    json
}

/// The depth of `step`'s chain.
pub fn chain_depth(step: &VersionStep) -> usize {
    let mut depth = 0;
    let mut next = step.replaced.as_deref();
    while let Some(kept) = next {
        depth += 1;
        next = kept.replaced.as_deref();
    }
    depth
}

#[test]
fn a_stack_deeper_than_serde_json_reads_is_read_with_its_texts() {
    for depth in [130, 300, 5_000, 19_000] {
        let json = deep_column(depth);
        // What an older build and this one without `deep` find.
        assert!(serde_json::from_str::<serde_json::Value>(&json).is_err());
        let columns = StackColumns {
            transcription: "raw",
            versions: Some(&json),
            ..Default::default()
        };
        let read = columns.versions();
        assert_eq!(texts(&read), vec!["raw", "Clean."], "depth {depth}");
        assert_eq!(columns.texts(), vec!["raw", "Clean."]);
        // Each way kept once, with the first time it went.
        let top = &read[1].steps[0];
        assert_eq!(chain_depth(top), 2, "depth {depth}");
        let first = top.replaced.as_deref().expect("kept");
        assert_eq!(first.provider.as_deref(), Some("anthropic"));
        assert_eq!(first.at, Some(100));
        let second = first.replaced.as_deref().expect("kept");
        assert_eq!(second.at, Some(101));
        assert!(second.server.is_some());
        // Stored again, an older build reads it.
        let again = stored_json(&read).expect("json");
        assert!(serde_json::from_str::<serde_json::Value>(&again).is_ok());
    }
}

#[test]
fn a_column_that_is_no_stack_is_still_ignored_however_deep() {
    let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
    let read = StackColumns {
        transcription: "raw",
        versions: Some(&deep),
        ..Default::default()
    }
    .versions();
    assert_eq!(texts(&read), vec!["raw"]);
}
