//! DanyWhere: the collected pieces and a spoken instruction started at
//! rest at an exit a person changed: where the exit has no
//! post-processing, neither the dictation, its text pieces, its context nor
//! the spoken instruction goes to a language model, though the entry the
//! exit stands for post-processes, or an instruction asks for it.

use super::super::exit_steps_flow::{changed_where, plain_post_processes, without};
use super::pause_before_instruction_flow::{section_with_voice, INVENTED};
use super::*;
use danywhere_core::collected_pill::Goes;
use danywhere_core::dictation_flow::instruction::{at_the_end, begin_from_rest, FromRest};
use danywhere_core::workflow::Action;

/// The snapshot of a dictation with `settings`, begun at [`BEGAN`], that
/// ends with the end [`PLAIN`] through its exit (`after_instruction`: out
/// of the instruction's circle) without post-processing, taking from
/// `collection` what it takes when its recording ends; `entry_box`: the
/// entry has the box "Post-process".
fn ended_without_post_processing(
    settings: AppSettings,
    after_instruction: bool,
    entry_box: bool,
    collection: &dyn danywhere_core::context_collection::CollectedPieces,
) -> DictationSnapshot {
    let mut stored = if entry_box {
        plain_post_processes(settings)
    } else {
        settings
    };
    ensure_profiles(&mut stored);
    let choice = EndChoice::Key(PLAIN.to_string());
    let removed = if after_instruction {
        Action::PostProcessWithInstruction
    } else {
        Action::PostProcess
    };
    let followed = changed_where(&stored, &choice, after_instruction, without(removed));
    danywhere_core::dictation_snapshot::build_followed(
        SnapshotInputs {
            recording_began_ms: BEGAN,
            stored: &stored,
            own_profile: None,
            end: &choice,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: collection,
        },
        Some(&followed),
    )
}

#[test]
fn neither_text_pieces_nor_context_go_to_a_model_at_an_exit_without_post_processing() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(
        dir.path(),
        &[
            (PARAGRAPH, Role::Text, BEGAN - 5_000),
            (CONTEXT_MAIL, Role::Context, BEGAN - 4_000),
        ],
    );
    let (url, requests) = llm_server(vec![("200 OK", REPLY)]);
    let snapshot = ended_without_post_processing(
        at(&url, post_process_settings(&url)),
        false,
        true,
        collection.as_ref(),
    );
    assert!(snapshot.end.post_processes, "the entry post-processes");
    assert!(!snapshot.post_process);
    assert!(snapshot.pieces_to_send().is_empty());
    let ports = FakePorts::new(Script::default()).with_collection(collection.clone());
    finish(&ports, snapshot);
    assert_eq!(requests.try_iter().count(), 0, "a request went out");
    // The text pieces go in with what was spoken, as without
    // post-processing anywhere; the context stays as it was.
    let pasted: Vec<String> = ports
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Paste { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(pasted.len(), 1, "{pasted:?}");
    assert!(pasted[0].contains(PARAGRAPH), "{pasted:?}");
    let context = collection
        .pieces()
        .into_iter()
        .find(|piece| piece.role == Role::Context)
        .expect("the context stays");
    assert!(!context.disabled);
}

#[test]
fn an_instruction_started_at_rest_goes_nowhere_at_an_exit_without_post_processing() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(MAIL, Role::Text, BEGAN - 5_000)]);
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script {
        recording: Some(section_with_voice(48_000, 120)),
        transcription: Ok(INVENTED.to_string()),
        instruction: Ok("mach daraus eine freundliche Antwort".to_string()),
        own_sound_ms: Some(590),
        ..Script::default()
    })
    .with_collection(collection.clone());
    let snapshot = ended_without_post_processing(
        at(&url, post_process_settings(&url)),
        true,
        false,
        collection.as_ref(),
    );
    // Without the box, the text recording's exit (the lists') doesn't
    // post-process; only the instruction would ask for it.
    assert!(!snapshot.end.post_processes);
    let slot = slot();
    assert!(begin_from_rest(
        &ports,
        slot,
        FromRest {
            session: 1,
            binding_id: START,
            goes: Goes {
                text: true,
                context: true,
            },
        },
    ));
    let pending = slot.take(1, START).expect("the instruction waits");
    let (snapshot, pending) = at_the_end(snapshot, Some(pending));
    // Its exit sends no instruction: the recording is no instruction.
    assert!(!snapshot.post_process);
    assert!(pending.is_none());
    stopped(&snapshot, &ports);
    danywhere_core::runtime::block_on(finish_dictation(
        Dictation {
            snapshot,
            binding_id: START.to_string(),
            stop_time: Instant::now(),
            input_source: None,
            instruction: None,
        },
        ports.clone(),
    ));
    assert!(requests.recv_timeout(Duration::from_millis(500)).is_err());
}
