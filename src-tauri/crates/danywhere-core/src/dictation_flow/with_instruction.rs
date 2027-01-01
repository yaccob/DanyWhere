//! DanyWhere: the end of a dictation whose recording went on to a spoken
//! instruction, moved here from `dictation_flow`'s own file when it grew
//! past 2000 lines (AGENTS.md rule 7); it keeps the dictation's note and
//! row (`in_progress`) as a dictation without an instruction does.

use std::time::Instant;

use log::debug;

use super::in_progress::DictationNote;
use super::ports::{DictationPorts, HeardBefore};
use super::{
    end_cancelled, end_cancelled_discarding, end_cancelled_once_saved, fail_transcription,
    finish_interrupted, finish_transcribed, finish_without_text, in_progress_from_now, instruction,
    recording_saved, DictationInputSource, Transcribed, TranscriptionFailure, TranscriptionOutcome,
};
use crate::cancellation::complete_unless_cancelled;
use crate::dictation_snapshot::DictationSnapshot;
use crate::history_entry::SpokenInstruction;
use crate::redaction::redact_text;
use crate::transcription_result::Transcription;

/// DanyWhere: the end of a dictation whose recording went on to a spoken
/// instruction (`app_ports::dictation_flow::begin_instruction`): the
/// recording stopped now is the instruction's section; the text before the
/// cut has been transcribed in the background since. The instruction is transcribed
/// after the text (the model is one), unless no speech was heard in it;
/// then the dictation is post-processed with both, whatever its end said,
/// unless the profile it ends with never post-processes (the snapshot,
/// `DictationSnapshot::with_spoken_instruction`), saved with the
/// instruction and its audio, and pasted with its end's "Append" text.
/// An empty text with an instruction is post-processed too (F5 i); with
/// neither, it ends as an empty dictation. When the profile it ends with
/// transcribes otherwise, the text is transcribed again with its values; only
/// now where it waited for the end (`instruction::TextTranscription::waits`).
pub(super) async fn finish_with_instruction<P: DictationPorts>(
    ports: &P,
    snapshot: DictationSnapshot,
    binding_id: &str,
    stop_time: Instant,
    input_source: DictationInputSource,
    part: instruction::InstructionPart,
    pieces: std::sync::Arc<super::PiecesHeld>,
) {
    let instruction::InstructionPart {
        key_id,
        text,
        from_rest,
    } = part;
    if from_rest {
        log::info!("The spoken instruction started at rest ends ({key_id})");
    } else {
        log::info!("The dictation ends with its spoken instruction (key {key_id})");
    }
    let Some(said) = ports.stop_recording(binding_id) else {
        debug!("No instruction retrieved from recording stop");
        text.discard();
        ports.cancel_stream();
        end_cancelled(ports);
        if !ports.cancelled() {
            ports.complete(TranscriptionOutcome::Empty, 0, stop_time);
        }
        return;
    };
    // DanyWhere: read now, as `input_silent` is.
    let recording_fault = ports.recording_fault();
    if ports.cancelled() {
        debug!("Transcription operation cancelled after recording stop");
        text.discard();
        ports.cancel_stream();
        end_cancelled(ports);
        return;
    }

    // DanyWhere: the instruction's own sound from the loudspeaker is no
    // instruction: where it accounts for the voice heard after the key,
    // nothing was said, and nothing is transcribed of it
    // (`Recording::speech_beside_own_sound`). An instruction started at
    // rest begins with the start sound instead.
    let mut said = said;
    let own_sound = if from_rest {
        crate::sound_type::SoundType::Start
    } else {
        crate::sound_type::SoundType::Instruction
    };
    if let Some(of_sound) = super::ports::own_sound_voice(
        ports,
        &said,
        own_sound,
        super::ports::OwnSoundPlace::Instruction,
        &snapshot.settings,
    ) {
        if !said.speech_beside_own_sound(Some(of_sound)) {
            log::info!("Only the app's own sound was heard in the spoken instruction");
            said.speech = false;
        }
    }

    let dictated = text.recording().clone();
    let input_silent = dictated.input_silent && said.input_silent;
    let sample_count = dictated.samples.len() + said.samples.len();
    let instruction_heard = said.speech && !said.samples.is_empty();
    // DanyWhere: a pause before the key is no dictation (`HeardBefore`),
    // but only beside an instruction: without one, a section the detector
    // heard a voice in is the dictation, transcribed as it always was,
    // here once it is clear that no instruction came. Not a pause that
    // only taking the start sound out made: the detector heard nothing
    // else, and Whisper would make words up from the sound.
    let heard_before = match text.heard() {
        HeardBefore::Pause { .. }
            if !instruction_heard && dictated.speech && !text.pause_of_own_sound() =>
        {
            HeardBefore::NotJudged
        }
        heard => heard,
    };
    let only_now = text.waits() || heard_before != text.heard();
    if !heard_before.is_transcribed() && !instruction_heard {
        debug!("Neither the dictation nor its spoken instruction has speech");
        text.discard();
        match recording_fault {
            Some(fault) => finish_interrupted(ports, fault, 0, stop_time),
            None => finish_without_text(ports, input_silent, 0, stop_time),
        }
        return;
    }

    // The text's recording, empty when nothing was said before the cut,
    // so the entry can be transcribed again.
    let (file_name, saving) = ports.save_recording(
        dictated.samples.clone(),
        DictationNote::of_dictation(&snapshot),
    );
    let recorded = in_progress_from_now(ports, &file_name);

    // DanyWhere: the text section cut where text pieces were collected
    // while it ran (`spoken_parts`), as a dictation without an instruction.
    let planned = super::spoken_parts::plan(
        &snapshot.text_pieces,
        snapshot.recording_began_ms,
        &dictated.samples,
        &dictated.timeline,
    );
    let mut spoken_parts = None;
    let transcripts = if snapshot.transcribed_with_end_values || planned.cuts() || only_now {
        // DanyWhere: the profile it ends with transcribes otherwise: the
        // text again with its values, once the model is free; and text
        // pieces collected while it ran cut it into parts, which the text
        // transcribed at the cut doesn't know.
        if complete_unless_cancelled(text.wait(), || ports.cancelled())
            .await
            .is_none()
        {
            debug!("Transcription operation cancelled while the text was transcribed");
            end_cancelled_once_saved(ports, &file_name, saving).await;
            return;
        }
        // DanyWhere: or in its parts, each by itself; a pause not at all.
        let transcription = if !heard_before.is_transcribed() {
            Ok(Transcription::nothing())
        } else {
            let (transcription, parts) = super::spoken_parts::transcribe(
                ports,
                dictated.samples.clone(),
                &planned,
                snapshot.recording_began_ms,
                &snapshot.settings,
                // The model stays for the instruction: it unloads below.
                (snapshot.transcribed_with_end_values, false),
                &|| ports.cancelled(),
            );
            spoken_parts = Some(parts);
            transcription
        };
        // ✕ or Escape meanwhile: the instruction isn't transcribed any more.
        if ports.cancelled() {
            debug!("Transcription operation cancelled while the text was transcribed again");
            end_cancelled_once_saved(ports, &file_name, saving).await;
            return;
        }
        instruction::SplitTranscripts {
            text: instruction::TranscribedSection {
                recording: dictated,
                transcription,
            },
            // Loaded whatever the text section's runs left: a fallback to
            // the whole recording may have let go of the model.
            instruction: instruction::transcribe_instruction(ports, said, &snapshot.settings, true),
        }
    } else {
        // `None` inside: cancelled once the text was there, before the
        // instruction was transcribed.
        let Some(Some(transcripts)) = complete_unless_cancelled(
            instruction::finish_split(ports, text, said, &snapshot.settings, false),
            || ports.cancelled(),
        )
        .await
        else {
            debug!("Transcription operation cancelled while the text was transcribed");
            end_cancelled_once_saved(ports, &file_name, saving).await;
            return;
        };
        transcripts
    };
    // DanyWhere: done with the model, whether the instruction needed it or
    // not: it unloads now if it unloads right after use, before the
    // post-processing, as after a dictation without a cut.
    ports.release_model();

    let wav_saved = recording_saved(saving).await;
    if ports.cancelled() {
        debug!("Transcription operation cancelled before output handling");
        end_cancelled_discarding(ports, &file_name);
        return;
    }

    let instruction::SplitTranscripts {
        text: dictation,
        instruction: said,
    } = transcripts;
    // Its audio for History only when speech was heard in it: without the
    // detection, "Transcribe Again" would make a sentence up from it.
    let instruction_audio = if said.recording.speech {
        said.recording.samples
    } else {
        Vec::new()
    };
    // DanyWhere: a server that got the instruction's audio got a part of
    // the recording, whatever became of the text's.
    let heard_server = said
        .transcription
        .as_ref()
        .ok()
        .and_then(|heard| heard.server.clone())
        .filter(|server| server.sent);
    let heard = said
        .transcription
        .map(|heard| heard.text.trim().to_string());
    let spoken = |text: String| SpokenInstruction {
        text,
        samples: instruction_audio.clone(),
    };
    match (dictation.transcription, heard) {
        (Ok(mut transcription), Ok(heard)) => {
            if heard_server.is_some() {
                transcription.server =
                    crate::sent_recording::either(transcription.server.take(), heard_server);
            }
            debug!(
                "The dictation and its spoken instruction were transcribed: '{}' / '{}'",
                redact_text(&transcription.text),
                redact_text(&heard)
            );
            // DanyWhere: with nothing said before the key, the instruction
            // alone works on the disabled text pieces again, where the
            // exit's text rule says so (`context_collection::AfterUse::of`).
            let mut snapshot = snapshot;
            // Speech heard before the key that gave no word counts as
            // nothing said (`HeardBefore::said`).
            if heard_before == HeardBefore::Speech && transcription.text.trim().is_empty() {
                log::info!("Speech was heard before the instruction's key, but no word came of it");
            }
            super::text_pieces::with_disabled_for_instruction(
                &mut snapshot,
                heard_before.said(&transcription.text),
                !heard.is_empty(),
            );
            let mut spoken_parts = spoken_parts.unwrap_or_else(|| {
                super::spoken_parts::Spoken::whole(
                    &transcription.text,
                    planned.first_from(snapshot.recording_began_ms),
                    planned.places.clone(),
                )
            });
            // A redo for another profile doesn't hear the pause again.
            spoken_parts.pause = matches!(heard_before, HeardBefore::Pause { .. });
            finish_transcribed(
                ports,
                snapshot,
                input_source,
                Transcribed {
                    file_name,
                    recorded,
                    wav_saved,
                    transcription,
                    spoken: spoken_parts,
                    pieces,
                    instruction: Some(spoken(heard)),
                    input_silent,
                    recording_fault,
                    sample_count,
                    stop_time,
                },
            )
            .await;
        }
        (Ok(transcription), Err(err)) => fail_transcription(
            ports,
            &snapshot,
            TranscriptionFailure {
                file_name,
                wav_saved,
                text: transcription.text,
                instruction: Some(spoken(String::new())),
                server: transcription.server,
                sample_count,
                stop_time,
            },
            err,
        ),
        (Err(err), heard) => fail_transcription(
            ports,
            &snapshot,
            TranscriptionFailure {
                file_name,
                wav_saved,
                text: String::new(),
                instruction: Some(spoken(heard.unwrap_or_default())),
                server: heard_server,
                sample_count,
                stop_time,
            },
            err,
        ),
    }
}
