//! DanyWhere: a dictation History's instruction field waits for
//! (`field_dictation`), moved here from `dictation_flow`'s own file when it
//! grew past 2000 lines (AGENTS.md rule 7).

use std::time::Instant;

use log::warn;

use super::ports::DictationPorts;
use super::{end_cancelled, finish_without_text, Overlay, TranscriptionOutcome};
use crate::dictation_snapshot::DictationSnapshot;

/// DanyWhere: ends a dictation History's instruction field waits for
/// (`field_dictation`): its transcript goes there as heard, and nowhere
/// else: no post-processing, no "Append" text, no paste, no History entry,
/// and its recording isn't kept. Nothing heard, or a failed transcription,
/// tells the field that nothing came. Nothing takes its selection.
pub(super) fn finish_into_field<P: DictationPorts>(
    ports: &P,
    samples: Vec<f32>,
    snapshot: &DictationSnapshot,
    input_silent: bool,
    stop_time: Instant,
) {
    ports.discard_selection();
    let sample_count = samples.len();
    if samples.is_empty() {
        ports.cancel_stream();
        ports.deliver_to_field(None);
        finish_without_text(ports, input_silent, 0, stop_time);
        return;
    }
    let transcribed = ports.transcribe(
        samples,
        &snapshot.settings,
        snapshot.transcribed_with_end_values,
    );
    ports.release_model();
    if ports.cancelled() {
        end_cancelled(ports);
        return;
    }
    match transcribed {
        Ok(transcription) if !transcription.text.trim().is_empty() => {
            ports.deliver_to_field(Some(transcription.text.trim().to_string()));
            ports.overlay(Overlay::Hide);
            ports.complete(TranscriptionOutcome::Typed, sample_count, stop_time);
        }
        Ok(_) => {
            ports.deliver_to_field(None);
            finish_without_text(ports, input_silent, sample_count, stop_time);
        }
        Err(err) => {
            warn!("The dictation into the instruction field failed: {err}");
            ports.deliver_to_field(None);
            ports.overlay(Overlay::Hide);
            ports.complete(TranscriptionOutcome::Failed, sample_count, stop_time);
        }
    }
}
