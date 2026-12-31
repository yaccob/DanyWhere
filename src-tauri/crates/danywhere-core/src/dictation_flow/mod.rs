//! DanyWhere: the end of a dictation, from the stopped recording to its
//! delivered text: transcribing, post-processing, History, the paste, and
//! what the user sees and hears meanwhile.
//!
//! `actions::stop_transcription` takes the dictation's snapshot
//! (`dictation_snapshot`), shows that the recording stopped ([`stopped`])
//! and hands the rest to [`finish_dictation`], which runs as an async task.
//! The paste runs on a thread of its own ([`deliver_dictation`]): it sleeps
//! between steps, and a paste into DanyWhere's own windows needs the main
//! thread free. What the dictation stores in History goes there on a thread
//! of its own too ([`saving`]): the text never waits for it.
//!
//! Both reach the app only through the [`ports`]: the app's adapters are
//! in the app module `app_ports::dictation_flow`, and a test
//! (`dictation_tests`) runs a whole dictation with fakes, real
//! History in a folder of its own and real post-processing against a local
//! server. The flow keeps every decision and the order of what the user
//! sees and hears.

use std::sync::Arc;
use std::time::Instant;

use log::{debug, error, warn};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::cancellation::complete_unless_cancelled;
use crate::delivery::{DictationTarget, Insertion, InsertionContext};
use crate::dictation_context::{ContextQuery, EntryWindowContext};
use crate::dictation_record::DeliveryWay;
use crate::dictation_snapshot::DictationSnapshot;
use crate::history_entry::{NewDictation, SpokenInstruction, TranscribedWith};
use crate::insert_now::Waiting;
use crate::insertion::{InputMethod, InsertError, InsertFailure, PasteOutcome};
use crate::notices::{Notice, NoticeCode, NoticeOrigin, NoticeSource};
use crate::post_process_failure::PostProcessFailure;
use crate::profile_redo::on_its_way::OnItsWay;
use crate::profile_redo::{ForInsert, Working};
use crate::profiles::ProfileValues;
use crate::redaction::redact_text;
use crate::settings::AppSettings;
use crate::speech_failure::notice_detail;
use crate::transcription_coordinator::FlowStep;
use crate::transcription_result::Transcription;
use guards::{Finished, Inserting, SignHeld};
use ports::RecordingFault;
// DanyWhere: the spoken instruction (its cut, its state, its building
// blocks); the coordinator cuts with `begin_instruction` when an
// instruction shortcut is pressed (strand Z2). Some blocks serve only the
// tests so far (`split_dictation`, `key_of_pending`, `is_ready`).
#[allow(dead_code)]
pub mod instruction;
// DanyWhere: the section before an instruction's key pressed during or
// shortly after the start sound counts as empty.
pub mod after_start_sound;
// DanyWhere: a dictation between the end of its recording and its entry.
/// The dictation under way when the app ends.
pub mod at_exit;
pub mod in_progress;
// DanyWhere: the end of a dictation with a spoken instruction.
pub mod nothing_back;
pub mod ports;
mod with_instruction;
// DanyWhere: the text pieces a dictation took, until it is over.
mod by_steps;
mod guards;
mod into_field;
mod only_own_sound;
// DanyWhere: the entry's way into History, beside the text's.
pub(crate) mod saving;
mod spoken_parts;
mod text_pieces;
use text_pieces::pieces_outcome;
mod way;
pub(crate) use text_pieces::PiecesHeld;
use way::delivery_way;

use in_progress::{in_progress_from_now, DictationInProgress, DictationNote, InProgressStage};
use ports::{Deliver, DictationPorts, History, InProgress, Overlay, Recording, Report, Session};

/// How a dictation ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum TranscriptionOutcome {
    /// The text was typed.
    Typed,
    /// Nothing was heard, so nothing was typed.
    Empty,
    /// The microphone sent only digital silence (e.g. muted).
    Silent,
    /// Transcribing or pasting failed.
    Failed,
}

/// A dictation whose recording was just stopped.
pub struct Dictation {
    /// What its end runs with.
    pub snapshot: DictationSnapshot,
    /// The start shortcut that started its recording.
    pub binding_id: String,
    /// When its recording was stopped.
    pub stop_time: Instant,
    /// The hold on DanyWhere's input source its recording's start took
    /// (`delivery::begin_input_source`), if it took one.
    pub input_source: Option<crate::delivery::InputSourceHold>,
    /// DanyWhere: the spoken instruction its recording went on to
    /// (`app_ports::dictation_flow::begin_instruction`); `None`: dictated as
    /// before. The recording stopped now is then the instruction's section.
    pub instruction: Option<instruction::InstructionPart>,
}

/// What the user sees and hears right when the recording of `snapshot`'s
/// dictation stops, before it is finished in the background.
pub fn stopped<P: Report + Session>(snapshot: &DictationSnapshot, ports: &P) {
    // Stop should give immediate visual feedback. Live streaming can keep
    // the larger panel, but it still switches from listening to a working
    // spinner while the stream finalizes. Non-streaming paths use the
    // compact transcribing pill (None no-ops in show_*).
    // DanyWhere: the dictation's profile's style; the snapshot read
    // whether a stream runs before it is finalized, so every later
    // working state targets the same overlay that was shown for this
    // transcription.
    ports.overlay(Overlay::Working {
        working: Working::Transcribing,
        streaming: snapshot.use_streaming_overlay,
    });

    // Unmute before playing audio feedback so the stop sound is audible
    ports.stop_sound();

    // DanyWhere: the end shortcut it ended with, in the profile it ends
    // with (`end_keys`, resolved in the snapshot).
    log::info!("The recording ends with end shortcut {}", snapshot.end.id);
    ports.sends_context(snapshot.with_context);
    // DanyWhere: its pill keeps the collected pieces it took from here on.
    ports.collected_context(
        snapshot.session,
        crate::collected_pill::Goes {
            text: snapshot.text_goes(),
            context: snapshot.pieces_go(),
        },
        Some(snapshot.taken_tallies()),
    );
    // DanyWhere: ➤ follows the end it took (`server_sign::told`).
    ports.text_decided(snapshot.session, snapshot.post_process);
    // DanyWhere: the window this dictation ends in, for context from
    // earlier dictations there (`dictation_context`). In the background.
    ports.begin_window_capture(&snapshot.settings);
}

/// DanyWhere: the dictation's hold on DanyWhere's input source
/// (`delivery::InputSourceHold`), if it has one: taken by its recording's
/// start when the start profile's text goes through the input method
/// (`delivery::begin_input_source`), else right before its text is
/// inserted through it ([`DictationInputSource::hold`]). Handed to the paste
/// thread with the text and dropped there once the text is in, ending the
/// hold after the last attempt to insert it; or dropped with the task when
/// the dictation ends without text. The paste thread may still run when the
/// next recording starts and holds the source too: the input method selects
/// the source from before only when the last hold ends.
struct DictationInputSource {
    input_method: Arc<dyn InputMethod>,
    hold: Option<crate::delivery::InputSourceHold>,
}

impl DictationInputSource {
    fn input_method(&self) -> &dyn InputMethod {
        &*self.input_method
    }

    /// Before inserting through the input method: a hold of the dictation's
    /// own, unless its recording's start took one; the hold's id, which the
    /// insertion names (a key caught at its recording's end goes out with
    /// its text only).
    fn hold(&mut self) -> crate::insertion::HoldId {
        self.hold
            .get_or_insert_with(|| {
                crate::delivery::InputSourceHold::begin(Arc::clone(&self.input_method))
            })
            .id()
    }
}

/// A cancelled dictation leaves nothing on screen.
fn end_cancelled<P: Report + Session>(ports: &P) {
    ports.overlay(Overlay::Hide);
}

/// DanyWhere: [`end_cancelled`] for a dictation whose recording was saved
/// as `file_name` and that no History entry names: the recording goes too,
/// since nothing else would ever delete it (review of 2026-12-05,
/// finding 12). A cancelled dictation leaves nothing behind.
/// DanyWhere: and its row on History's page, and the note beside its
/// recording (`in_progress`).
fn end_cancelled_discarding<P: History + InProgress + Report + Session>(
    ports: &P,
    file_name: &str,
) {
    ports.end_in_progress(file_name);
    end_cancelled(ports);
    ports.discard_recording(file_name);
}

/// DanyWhere: [`end_cancelled_discarding`] while the recording may still
/// be saved in the background (`saving`): deleted once its save ended, so
/// the save can't write it after it was deleted.
async fn end_cancelled_once_saved<P: History + InProgress + Report + Session>(
    ports: &P,
    file_name: &str,
    saving: RecordingSave,
) {
    ports.end_in_progress(file_name);
    end_cancelled(ports);
    let _ = saving.await;
    ports.discard_recording(file_name);
}

/// DanyWhere: [`end_cancelled`] for a dictation whose entry was handed over
/// to History (`saving`): in History it stays; before it got there nothing
/// of it does ([`saving::Saving::cancel`], [`end_cancelled_discarding`]), so
/// no later start brings it back.
fn end_cancelled_handed_over<P: History + InProgress + Report + Session>(
    ports: &P,
    saving: &saving::Saving,
) {
    match saving.cancel() {
        Some(file_name) => end_cancelled_discarding(ports, file_name),
        None => end_cancelled(ports),
    }
}

/// Nothing to type: `Silent` if the microphone sent only zeros, else `Empty`.
fn empty_outcome(input_silent: bool) -> TranscriptionOutcome {
    if input_silent {
        TranscriptionOutcome::Silent
    } else {
        TranscriptionOutcome::Empty
    }
}

/// Ends a dictation that has nothing to type. A microphone that sent only
/// digital silence (muted, or the wrong default device) gets a notice, so it
/// doesn't look like the model missed the speech (#1899).
fn finish_without_text<P: Report + Session>(
    ports: &P,
    input_silent: bool,
    sample_count: usize,
    stop_time: Instant,
) {
    if input_silent {
        warn!("The microphone sent only digital silence; nothing was transcribed");
        ports.raise(Notice::new(
            NoticeCode::MicrophoneSilent,
            NoticeSource::Dictation,
        ));
    } else {
        ports.overlay(Overlay::Hide);
    }
    ports.complete(empty_outcome(input_silent), sample_count, stop_time);
}

/// DanyWhere: ends a dictation without text whose recording broke off
/// before the user ended it (`fault`): the notice says so, instead of the
/// silence of a dictation in which nothing was said (review of 2026-12-05,
/// finding 13).
fn finish_interrupted<P: Report + Session>(
    ports: &P,
    fault: RecordingFault,
    sample_count: usize,
    stop_time: Instant,
) {
    warn!("The recording broke off before it was ended ({fault:?}); no text came out of it");
    // DanyWhere: a microphone that failed is the person's to look at, a
    // recording that couldn't be stopped or whose recorder failed ours
    // (`NoticeCode::cause`).
    let origin = match fault {
        RecordingFault::MicrophoneLost => NoticeOrigin::Microphone,
        RecordingFault::StopFailed | RecordingFault::RecorderFailed => NoticeOrigin::Recorder,
    };
    ports.raise(
        Notice::new(NoticeCode::RecordingInterrupted, NoticeSource::Dictation).with_origin(origin),
    );
    ports.complete(TranscriptionOutcome::Failed, sample_count, stop_time);
}

/// DanyWhere: ends a dictation left without text because its
/// post-processing failed (`failure`): nothing is inserted, and the
/// failure's notice names the reason, as for a text that went in unchanged
/// (`pasted_dictation_notice`).
fn finish_post_process_failed<P: Report + Session>(
    ports: &P,
    failure: &PostProcessFailure,
    notice: Notice,
    sample_count: usize,
    stop_time: Instant,
) {
    log::info!(
        "The post-processing failed ({:?}) and left no text; nothing is inserted.",
        failure.reason
    );
    // DanyWhere: where text pieces stay, the notice says so
    // (`text_pieces::failed_notice`).
    ports.raise(notice);
    ports.complete(TranscriptionOutcome::Failed, sample_count, stop_time);
}

/// Finishes `dictation`: stops its recording, transcribes it, post-processes
/// it, saves it to History and hands it to the paste thread, with what its
/// snapshot holds. DanyWhere: after a speech model without vocabulary, the
/// words that resemble a word list's term are checked before
/// post-processing (`word_list_check`). A dictation whose recording went on
/// to a spoken instruction takes its own way (`with_instruction::finish_with_instruction`).
pub async fn finish_dictation<P: DictationPorts>(dictation: Dictation, ports: P) {
    let Dictation {
        snapshot,
        binding_id,
        stop_time,
        input_source: start_hold,
        instruction,
    } = dictation;

    let _guard = Finished(&ports);
    // DanyWhere: the overlay's signs of this dictation stay while its flow
    // works on it, and while its paste thread does (`Inserting`).
    let _signs = SignHeld::new(ports.clone(), snapshot.session);
    // DanyWhere: and it keeps "Insert" from older dictations (`insert_now`).
    let _under_way = ports.insert_waiting().held();
    // Dropped before `_guard`, or handed to the paste thread.
    let input_source = DictationInputSource {
        input_method: ports.input_method(),
        hold: start_hold,
    };
    debug!(
        "Starting async transcription task for binding: {}",
        binding_id
    );

    // DanyWhere: its text pieces, given back unless a result with them went in.
    let pieces = PiecesHeld::new(ports.clone(), &snapshot);

    // DanyWhere: the recording stopped now is the instruction's section.
    if let Some(part) = instruction {
        with_instruction::finish_with_instruction(
            &ports,
            snapshot,
            &binding_id,
            stop_time,
            input_source,
            part,
            pieces,
        )
        .await;
        return;
    }

    let stop_recording_time = Instant::now();
    if let Some(recording) = ports.stop_recording(&binding_id) {
        let only_own_sound = only_own_sound::heard(&ports, &recording, &snapshot.settings);
        let Recording {
            samples,
            // Read now: by the time transcribing ends, another take may
            // have replaced it.
            input_silent,
            // DanyWhere: where its text pieces lie in it.
            timeline,
            ..
        } = recording;
        // DanyWhere: read now, as `input_silent` is.
        let recording_fault = ports.recording_fault();
        debug!(
            "Recording stopped and samples retrieved in {:?}, sample count: {}",
            stop_recording_time.elapsed(),
            samples.len()
        );

        if ports.cancelled() {
            debug!("Transcription operation cancelled after recording stop");
            ports.cancel_stream();
            end_cancelled(&ports);
            return;
        }

        // DanyWhere: History's instruction field waits for this text.
        if ports.field_waiting() {
            into_field::finish_into_field(&ports, samples, &snapshot, input_silent, stop_time);
            return;
        }

        if samples.is_empty() {
            debug!("Recording produced no audio samples; skipping persistence");
            // Tear down any streaming worker so its channel doesn't leak
            // and block the next start_stream.
            ports.cancel_stream();
            match recording_fault {
                Some(fault) => finish_interrupted(&ports, fault, 0, stop_time),
                None => finish_without_text(&ports, input_silent, 0, stop_time),
            }
        } else {
            // Save the recording (Opus) and check it by decoding it,
            // concurrently with transcription
            let sample_count = samples.len();
            // DanyWhere: with the note of what is known so far, written by
            // the save in the background (`in_progress`), and shown on
            // History's page from now on.
            let (file_name, saving) =
                ports.save_recording(samples.clone(), DictationNote::of_dictation(&snapshot));
            let recorded = in_progress_from_now(&ports, &file_name);

            // Transcribe concurrently with WAV save: the live decode's
            // result when it has one (all audio was already fed to it),
            // otherwise a batch run of the samples. A cancel is surfaced
            // as an error, so it never starts a batch run.
            let transcription_time = Instant::now();
            // DanyWhere: the end's model, also when the start's was
            // still loading at the end of the recording.
            // DanyWhere: cut where text pieces were collected while it ran,
            // each part by itself (`spoken_parts`); without such a piece,
            // one run as before.
            let planned = spoken_parts::plan(
                &snapshot.text_pieces,
                snapshot.recording_began_ms,
                &samples,
                &timeline,
            );
            let (transcription_result, spoken) = if only_own_sound {
                only_own_sound::pause(&ports, &planned, snapshot.recording_began_ms)
            } else {
                spoken_parts::transcribe(
                    &ports,
                    samples,
                    &planned,
                    snapshot.recording_began_ms,
                    &snapshot.settings,
                    (snapshot.transcribed_with_end_values, true),
                    &|| ports.cancelled(),
                )
            };

            // Await the saved and verified recording
            let wav_saved = recording_saved(saving).await;

            if ports.cancelled() {
                debug!("Transcription operation cancelled before output handling");
                end_cancelled_discarding(&ports, &file_name);
                return;
            }

            match transcription_result {
                Ok(transcription) => {
                    debug!(
                        "Transcription completed in {:?}: '{}'",
                        transcription_time.elapsed(),
                        redact_text(&transcription.text)
                    );
                    finish_transcribed(
                        &ports,
                        snapshot,
                        input_source,
                        Transcribed {
                            file_name,
                            recorded,
                            wav_saved,
                            transcription,
                            spoken,
                            pieces,
                            instruction: None,
                            input_silent,
                            recording_fault,
                            sample_count,
                            stop_time,
                        },
                    )
                    .await;
                }
                Err(err) => fail_transcription(
                    &ports,
                    &snapshot,
                    TranscriptionFailure {
                        file_name,
                        wav_saved,
                        text: String::new(),
                        instruction: None,
                        server: None,
                        sample_count,
                        stop_time,
                    },
                    err,
                ),
            }
        }
    } else {
        debug!("No samples retrieved from recording stop");
        // Tear down any streaming worker so its channel doesn't leak.
        ports.cancel_stream();
        end_cancelled(&ports);
        if !ports.cancelled() {
            ports.complete(TranscriptionOutcome::Empty, 0, stop_time);
        }
    }
}

/// Saving and checking a recording in the background: `Err((true, _))`
/// when it was saved but reads back otherwise.
pub type RecordingSave = crate::runtime::JoinHandle<Result<(), (bool, anyhow::Error)>>;

/// Whether the recording [`ports::History::save_recording`] saves was saved
/// and checked. DanyWhere: if not, why, for the notice that says so (review
/// of 2026-12-05, finding 24).
async fn recording_saved(saving: RecordingSave) -> Result<(), String> {
    match saving.await {
        Ok(Ok(())) => Ok(()),
        Ok(Err((true, e))) => {
            error!("Recording verification failed: {}", e);
            Err(e.to_string())
        }
        Ok(Err((false, e))) => {
            error!("Failed to save recording: {}", e);
            Err(e.to_string())
        }
        Err(e) => {
            error!("Recording save task panicked: {}", e);
            Err(e.to_string())
        }
    }
}

/// A dictation's transcription, with what the rest of its end needs.
struct Transcribed {
    /// Its recording, next to History.
    file_name: String,
    /// DanyWhere: its row on History's page while it is in progress.
    recorded: DictationInProgress,
    /// The recording was saved and checked; only then is it kept in History.
    /// DanyWhere: if not, why; its entry is kept without it.
    wav_saved: Result<(), String>,
    transcription: Transcription,
    /// DanyWhere: what was spoken in the parts its text pieces cut it
    /// into, and where they lie (`spoken_parts`).
    spoken: spoken_parts::Spoken,
    /// DanyWhere: the text pieces it reserved.
    pieces: Arc<PiecesHeld>,
    /// DanyWhere: the spoken instruction as heard, with its audio for
    /// History; `None`: dictated without the instruction key.
    instruction: Option<SpokenInstruction>,
    /// The microphone sent only digital silence.
    input_silent: bool,
    /// DanyWhere: how its recording broke off before the user ended it.
    recording_fault: Option<RecordingFault>,
    sample_count: usize,
    stop_time: Instant,
}

/// The rest of a dictation's end once it is transcribed: the word list
/// check, post-processing (with its spoken instruction, if any), History,
/// the user's hook and the paste thread.
async fn finish_transcribed<P: DictationPorts>(
    ports: &P,
    snapshot: DictationSnapshot,
    input_source: DictationInputSource,
    transcribed: Transcribed,
) {
    let Transcribed {
        file_name,
        recorded,
        wav_saved,
        transcription:
            Transcription {
                text: transcription,
                language,
                mut word_replacements,
                model_id,
                takes_vocabulary,
                server,
            },
        mut spoken,
        pieces,
        instruction,
        input_silent,
        recording_fault,
        sample_count,
        stop_time,
    } = transcribed;
    let use_streaming_overlay = snapshot.use_streaming_overlay;
    // DanyWhere: the live overlay ends on the recognition's final text,
    // which the transcription showed there; it is complete now, so the
    // overlay may let it stay a moment after the text went in
    // (`live_text_end`). Nothing waits for it.
    if use_streaming_overlay && !transcription.trim().is_empty() {
        ports.overlay(Overlay::TextComplete);
    }

    // DanyWhere: words that resemble a word list's term, after a model
    // that didn't take the lists: checked with the post-processing
    // provider or the server in use when the user wants it and the
    // dictation isn't post-processed (`word_list_check`); post-processing
    // gets the terms alone.
    let names = crate::word_list_check::Names::of(
        &snapshot.settings,
        &transcription,
        takes_vocabulary,
        snapshot.post_process,
        &crate::word_list_check::ServerSide::of(ports.check_server_offer(), server.as_ref()),
    );
    let checks_words = names.checks();
    // DanyWhere: the overlay's cloud is the transcript's now, and ➤ said
    // that the check may go out; where it asks nobody, it goes
    // (`server_sign::told`).
    ports.name_check_decided(snapshot.session, checks_words, server.as_ref());

    // DanyWhere: the text and the spoken instruction are kept in the note
    // next to the recording until the entry is saved, so the app ending
    // during the word list check or post-processing (a quit, a crash, an
    // update's restart) leaves them for the next start, which gives the
    // recording an entry with them (review finding 12). A cancel drops the
    // note with the recording. History's page shows the text meanwhile.
    // It says too that the recording was transcribed, also where nothing was
    // heard in it; a pause went to no model (`only_own_sound`, `HeardBefore`).
    let not_transcribed = spoken.pause;
    let mut note = DictationNote {
        not_transcribed,
        ..DictationNote::of_dictation(&snapshot)
    }
    .with_text(&transcription)
    .with_instruction(instruction.as_ref().map(|heard| heard.text.as_str()));
    if note.text.is_some() || note.instruction.is_some() || !not_transcribed {
        ports.keep_note(&file_name, &note);
    }
    let stage_after_check = if snapshot.post_process {
        InProgressStage::PostProcessing
    } else {
        InProgressStage::Transcribed
    };
    ports.show_in_progress(&recorded.with_text(
        &transcription,
        if checks_words {
            InProgressStage::PostProcessing
        } else {
            stage_after_check
        },
    ));

    // DanyWhere: from here on it may wait for a language model, and "Insert"
    // gets its text without the answer (`insert_now`), where something was
    // spoken: an instruction alone has no text to put in.
    let waiting = ports.insert_waiting();
    let insert_offered = waiting.section(!transcription.trim().is_empty());

    // DanyWhere: the check's request, which no step keeps.
    let mut word_check_sent = None;
    // DanyWhere: how the check failed, if it did and the person is to be
    // told (`word_check_failure`).
    let mut name_check_failure = None;
    let transcription = if let Some(asker) = names.asks.clone() {
        ports.step(FlowStep::PostProcessing);
        ports.overlay(Overlay::Working {
            working: Working::PostProcessing,
            streaming: use_streaming_overlay,
        });
        // DanyWhere: whether an answer came, for History's line "Sent"
        // (`word_list_check::request_kept`); the note says that the check
        // may have gone out before it goes, for an app that ends meanwhile.
        note.word_check = names.request_kept(
            &snapshot.settings,
            crate::failed_request::Reached::Maybe,
            chrono::Utc::now().timestamp(),
        );
        if note.word_check.is_some() {
            ports.keep_note(&file_name, &note);
        }
        let reached = std::sync::Mutex::new(crate::word_list_check::CheckReach::from(
            crate::failed_request::Reached::Maybe,
        ));
        // DanyWhere: "Forward typed keys" holds as long as the check may take.
        ports.work_step(
            snapshot.session,
            crate::word_list_check::step_limit(&snapshot.settings, &asker, &transcription),
        );
        let asked = ports.check_word_list(
            &snapshot.settings,
            &asker,
            &transcription,
            &names.candidates,
        );
        // DanyWhere: what it confirmed, for each spoken part.
        let confirmed = std::sync::Mutex::new(None);
        let failed_as = std::sync::Mutex::new(None);
        let checked = async {
            let checked = asked.await;
            *failed_as
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                checked.as_ref().err().and_then(|failed| failed.kind);
            *reached
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                crate::word_list_check::reached_by(&checked);
            *confirmed
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                checked.as_ref().ok().cloned();
            checked
        };
        let settled = waiting
            .scope(crate::word_list_check::settle(
                &snapshot.settings,
                &transcription,
                checked,
                || ports.cancelled(),
            ))
            .await;
        word_check_sent = names.request_kept(
            &snapshot.settings,
            reached
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            chrono::Utc::now().timestamp(),
        );
        note.word_check = word_check_sent.clone();
        let Some((text, replaced)) = settled else {
            debug!("Transcription operation cancelled during the word list check");
            end_cancelled_discarding(ports, &file_name);
            return;
        };
        name_check_failure = failed_as
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .filter(|kind| ports.name_check_failure_due(*kind, chrono::Utc::now().timestamp()));
        if !replaced.is_empty() && !text.trim().is_empty() {
            // The text as checked, for the next start too.
            note = note.with_text(&text);
            ports.keep_note(&file_name, &note);
        }
        ports.show_in_progress(&recorded.with_text(&text, stage_after_check));
        crate::word_list_check::add_replaced(&mut word_replacements, replaced);
        // DanyWhere: the parts as checked: the same confirmed names in each.
        let confirmed = confirmed
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        spoken.checked(&text, |part| match &confirmed {
            Some(confirmed) => {
                crate::word_list_check::apply(&snapshot.settings, part, Ok(confirmed.clone())).0
            }
            None => part.to_string(),
        });
        // DanyWhere: a recording cut for its pieces keeps its checked
        // parts as its transcript, so that History knows where in it each
        // piece stands (`EntryTextPiece::text_place`).
        if spoken.parts.len() > 1 {
            crate::context_collection::spoken_text(&spoken.parts)
        } else {
            text
        }
    } else {
        transcription
    };

    // DanyWhere: the text pieces go in only with something to go in with
    // (`text_pieces::LeftOut`); else they stay collected.
    let mut snapshot = snapshot;
    // An instruction counts where one was heard: a noise after its key with
    // nothing dictated sends no piece out alone with the prompts.
    let instruction_heard = instruction
        .as_ref()
        .is_some_and(|instruction| !instruction.text.trim().is_empty());
    let left_out = text_pieces::LeftOut::of(&snapshot, &transcription, instruction_heard);
    if left_out.is_some() {
        snapshot.text_pieces = Default::default();
        pieces.left_out();
    }

    // DanyWhere: the dictation's text: its text pieces and what was spoken,
    // in the parts the pieces collected while it ran cut it into
    // (`spoken_parts`), in the order of the time of collecting
    // (`context_collection::text`); without text pieces, what was spoken
    // exactly. It goes where the transcript went before: into
    // post-processing (whose request carries each of its parts by itself,
    // `ContextQuery::text_parts`), through the hook and in. The word lists,
    // their check and the text replacements above treated what was spoken
    // alone, and History keeps that as the transcript, its parts joined
    // with a space, with the pieces and their places beside it.
    let dictation_text = snapshot.text_of(&spoken.parts);

    // DanyWhere: what the speaker said after the instruction key; heard as
    // nothing, the profile's prompts alone run.
    let spoken_instruction = instruction
        .as_ref()
        .map(|instruction| instruction.text.as_str())
        .filter(|text| !text.is_empty());
    if let Some(heard) = spoken_instruction {
        // The live overlay's line "Instruction: …".
        ports.overlay(Overlay::Instruction {
            text_ready: true,
            heard: Some(heard.to_string()),
        });
    }
    if snapshot.post_process {
        ports.step(FlowStep::PostProcessing);
        ports.overlay(Overlay::Working {
            working: Working::PostProcessing,
            streaming: use_streaming_overlay,
        });
    }
    // DanyWhere: the window this dictation started
    // in, and what the word list replaced in it. Its capture also says
    // when the app is one the settings exclude from context.
    let captured = ports.take_window();
    let window = captured.app().cloned();
    // DanyWhere: the window for the next start too; never an application
    // the settings exclude, as for the entry.
    let note = note.with_window(&captured);
    if window.is_some() {
        ports.keep_note(&file_name, &note);
    }
    // DanyWhere: a spoken instruction alone, nothing dictated; it works on
    // the pieces that go along, or asks for a text of its own (F5 i).
    let instruction_alone = dictation_text.trim().is_empty()
        && crate::prompt_frame::spoken_instruction_text(spoken_instruction).is_some();
    // Only "Send Context" sends context; every
    // dictation keeps its window.
    // What counts as the same place is the profile's choice
    // (`dictation_context::ContextScope`), so the app goes along with
    // or without a title.
    // DanyWhere: the query also says why it names no app (not asked for,
    // excluded, none captured), which History keeps as the reason why no
    // earlier dictation went along (`EntryContextOutcome`).
    let asked_for = if snapshot.with_context {
        ContextQuery::for_capture(&captured, word_replacements.clone())
    } else {
        ContextQuery::for_new_dictation(None, word_replacements.clone()).without_context()
    };
    let context_query = asked_for
        // DanyWhere: the collected context taken when the recording ended.
        .with_pieces(snapshot.pieces_to_send())
        // DanyWhere: with text pieces each part goes and comes back by
        // itself (`llm_request`).
        .with_text_parts(snapshot.parts_of(&spoken.parts))
        // DanyWhere: the language the speech recognition named for it.
        .with_dictation_language(
            language
                .as_ref()
                .and_then(|decision| decision.language.clone()),
        );
    // DanyWhere: with the snapshot's settings; a
    // change made meanwhile applies from the next
    // dictation on.
    // DanyWhere: the prompt its post-processing step names goes in a
    // spoken instruction's place, before what was spoken (`end_steps`,
    // `workflow::ExitValues::prompt_id`);
    // History keeps only what was spoken. A dictation that doesn't
    // post-process sends nothing, and passes on what was spoken as before.
    let request_instruction = if snapshot.post_process {
        crate::end_steps::step_request_instruction(
            snapshot.taken.prompt_id.as_deref(),
            &snapshot.settings.post_process_prompts,
            &dictation_text,
            spoken_instruction,
        )
    } else {
        spoken_instruction.map(str::to_string)
    };
    // DanyWhere: "Forward typed keys" holds as long as it may take.
    if snapshot.post_process {
        ports.work_step(
            snapshot.session,
            crate::llm_timeouts::post_process_step(
                &snapshot.settings,
                &dictation_text,
                request_instruction.as_deref(),
                crate::collected_context::text_bytes(&context_query.pieces),
                if snapshot.with_context {
                    crate::dictation_context::earlier_bytes_at_most(
                        &snapshot.settings.dictation_context,
                    )
                } else {
                    0
                },
            ),
        );
    }
    let Some(mut processed) = complete_unless_cancelled(
        waiting.scope(ports.post_process(
            &snapshot.settings,
            &dictation_text,
            request_instruction.as_deref(),
            snapshot.post_process,
            &context_query,
        )),
        || ports.cancelled(),
    )
    .await
    else {
        debug!("Transcription operation cancelled during output handling");
        end_cancelled_discarding(ports, &file_name);
        return;
    };
    // The answer is there, or the text was asked for: from here on an ask
    // finds nothing to end.
    drop(insert_offered);

    if ports.cancelled() {
        debug!("Transcription operation cancelled before paste");
        end_cancelled_discarding(ports, &file_name);
        return;
    }

    // DanyWhere: a post-processing that failed puts in what was spoken
    // alone, never the text pieces, which stay in the collection for the
    // next dictation: no piece is both in the field and still collected.
    // Its notice says so (`PostProcessFailure::notice_with_pieces_kept`).
    let pieces_kept = text_pieces::settle(&mut processed, &snapshot.text_pieces, &transcription);
    // DanyWhere: the context pieces that went along are the exit's rule's
    // once a result of the post-processing went in (`PiecesHeld`).
    if processed.post_processed_text.is_some() && processed.post_process_failure.is_none() {
        pieces.context_used();
    }

    // Save to history. DanyWhere: also when its recording wasn't saved and
    // checked, without it, so its text is the one "Paste Last Transcript"
    // reaches; what couldn't be saved goes to the notice (review of
    // 2026-12-05, finding 24). The entry is made here and handed over to
    // History, and its text goes in without waiting for it (`saving`).
    // DanyWhere: its text pieces as History keeps them, each at its cut in
    // the recording and its place in the transcript.
    // DanyWhere: kept where they went in (`pieces_kept`: they didn't).
    let kept_text_pieces = (!snapshot.text_pieces.is_empty() && !pieces_kept).then(|| {
        crate::history_entry::EntryTextPieces::of(
            &snapshot.text_pieces,
            snapshot.recording_began_ms,
            &spoken.places,
            &spoken.parts,
            &transcription,
        )
        // What becomes of them once its text goes in later: the exit's rule.
        .with_after(snapshot.taken.pieces.text.after.clone())
    });
    // DanyWhere: with its prompt's name, for the ✨ step (as a redo stores
    // it).
    let post_processed = processed.post_processed_text.clone().map(|text| {
        crate::history_versions::PostProcessed {
            text,
            prompt: processed.post_process_prompt.clone(),
            prompt_name: processed.post_process_prompt_name.clone(),
            spoken_instruction: spoken_instruction.is_some(),
            // DanyWhere: and what else made it, in the profile it ends with.
            details: processed
                .post_process_details
                .clone()
                .in_profile(&snapshot.settings.profiles, &snapshot.profile_id),
        }
    });
    // DanyWhere (V6): its profile, its end, and why its post-processing
    // failed, if it did.
    let mut record = crate::dictation_record::DictationRecord::of_recorded_end(
        &snapshot.settings.profiles,
        &snapshot.profile_id,
        snapshot.recorded_end(),
        processed.post_process_failure.as_ref(),
        // DanyWhere: and whom its request was for, and whether it reached
        // them (`failed_request`).
        processed.post_process_sent.as_ref(),
    );
    // DanyWhere: and the word lists' check, sent before it.
    record.failed_requests.splice(0..0, word_check_sent);
    record.not_transcribed = not_transcribed;
    // DanyWhere: and the failed step, as History shows it (`failed_step`),
    // in the profile it ends with.
    record.failed_step = processed
        .post_process_failure
        .as_ref()
        .and(processed.post_process_failed_step.clone())
        .map(|step| step.in_profile(&snapshot.settings.profiles, &snapshot.profile_id));
    let mut entry = crate::history_entry::of_dictation(
        NewDictation {
            file_name,
            transcription_text: transcription,
            // DanyWhere: one asked for its text before the answer came
            // (`insert_now`) is kept as one without post-processing; its
            // record says whom the request was for.
            post_process_requested: snapshot.post_process && !processed.let_go,
            post_processed,
            made_with: TranscribedWith {
                language,
                model: model_id,
                // DanyWhere: and what a DanyWhere server had to do with
                // the transcript, for the entry's transcription step.
                server,
            },
            spoken_instruction: instruction.as_ref().map(|heard| heard.text.clone()),
            record: Some(record),
        },
        chrono::Utc::now().timestamp(),
    );
    // DanyWhere: its window, and its context with what became of it,
    // whether or not it asked for any.
    entry.window_context = EntryWindowContext {
        context_requested: snapshot.with_context,
        context_entry_ids: if snapshot.with_context {
            processed.context_entry_ids.clone()
        } else {
            Vec::new()
        },
        word_replacements,
        context_outcome: processed.context_outcome.clone(),
        ..EntryWindowContext::of_app(window)
    };
    entry.recording_not_saved = wav_saved.is_err();
    entry.recording_removed = wav_saved.is_err();
    // DanyWhere: what it was made with, for a redo.
    let made = snapshot
        .made_with(0)
        .with_pause(spoken.pause)
        .with_misheard(names.misheard());
    let saving = saving::hand_over(
        ports,
        DictationNote {
            pieces: processed.pieces_sent.clone(),
            text_pieces: kept_text_pieces.clone(),
            ..note
        },
        saving::Finished {
            entry: entry.clone(),
            instruction_audio: instruction.map(|heard| heard.samples).unwrap_or_default(),
            made: Some(made.clone()),
            recording_lost: wav_saved.err(),
        },
    );

    // The user's hook only changes what gets pasted;
    // history above keeps the text as produced.
    ports.work_step(snapshot.session, self::ports::HOOK_LIMIT);
    let Some(final_text) =
        complete_unless_cancelled(ports.apply_hook(processed.final_text), || ports.cancelled())
            .await
    else {
        debug!("Transcription operation cancelled during hook");
        end_cancelled_handed_over(ports, &saving);
        return;
    };

    if final_text.is_empty() {
        // DanyWhere: an instruction alone on text pieces in a profile that
        // never post-processes: nothing went in, the pieces stay, and the
        // notice says why.
        if let Some(notice) = left_out.and_then(text_pieces::LeftOut::notice) {
            ports.raise(notice);
            ports.complete(TranscriptionOutcome::Empty, sample_count, stop_time);
            return;
        }
        // DanyWhere: nothing back for a spoken instruction alone: the notice
        // says so instead of silence, never of a selection (user,
        // 2026-12-16): the pieces went along and the answer was empty, or
        // there was nothing to work on, and how to add a piece
        // (`nothing_back`). History keeps the dictation, as above.
        if instruction_alone
            && snapshot.post_process
            && nothing_back::got_nothing_back(processed.post_process_failure.as_ref())
        {
            let said = nothing_back::NothingBack::of(
                !snapshot.pieces_to_send().is_empty(),
                processed
                    .post_process_failure
                    .as_ref()
                    .is_some_and(|failure| {
                        failure.reason
                            == crate::post_process_failure::FailureReason::ImplausibleReply
                    }),
                &snapshot.settings,
                crate::settings::system_reads_selection(),
            );
            log::info!("The spoken instruction alone got nothing back ({said:?}).");
            ports.raise(
                Notice::new(NoticeCode::InstructionGaveNoText, NoticeSource::Dictation)
                    .with_detail(said.detail()),
            );
            ports.complete(TranscriptionOutcome::Empty, sample_count, stop_time);
            return;
        }
        // DanyWhere: no text because its post-processing failed (an
        // instruction alone whose time ran out, whose account has no credit,
        // whose key was refused, or a hook that made nothing of the
        // transcript it got back): the failure's notice says why, as after a
        // dictation whose text went in unchanged, instead of silence. It
        // weighs more than a recording that broke off, which would still
        // have given a text; a microphone that sent only digital silence
        // keeps its own notice.
        if let Some(failure) = processed
            .post_process_failure
            .as_ref()
            .filter(|_| !input_silent || pieces_kept)
        {
            let notice =
                text_pieces::failed_notice(failure, &snapshot.text_pieces, pieces_kept, true);
            finish_post_process_failed(ports, failure, notice, sample_count, stop_time);
            return;
        }
        match recording_fault {
            Some(fault) => finish_interrupted(ports, fault, sample_count, stop_time),
            None => finish_without_text(ports, input_silent, sample_count, stop_time),
        }
    } else {
        let delivery = Delivery {
            // DanyWhere: this dictation's session, taken
            // when its recording ended (the snapshot): the
            // next session starts only after this task.
            snapshot,
            text: final_text,
            handed_over: OnItsWay {
                entry,
                made,
                pieces: processed.pieces_sent,
                text_pieces: kept_text_pieces.unwrap_or_default(),
                saving,
            },
            post_process_failure: processed.post_process_failure.clone(),
            pieces_kept,
            pieces,
            waiting,
            effort_refused_by: processed.post_process_effort_refused_by.clone(),
            server_fell_back: processed.post_process_server_fallback,
            name_check_failure,
            recording_fault,
            sample_count,
            stop_time,
            paste_time: Instant::now(),
            input_source,
        };
        // DanyWhere: the paste thread's ports carry the dictation's
        // settings from its snapshot, so its sounds and notices follow
        // the dictation's profile (step 1b of the backend rework).
        let paste_ports = ports.clone();
        // DanyWhere: the keys typed meanwhile wait until this paste thread
        // is done, whichever way it ends (`typed_keys`); a thread that
        // can't start drops its guard at once.
        let delivering =
            crate::typed_keys::Delivering::begin(ports.typed_keys(), delivery.snapshot.session);
        // DanyWhere: the dictation is in progress until the paste thread
        // ends, however (the coordinator's `DictationPhase::Inserting`); a
        // thread that can't start drops its guard at once.
        let inserting = Inserting::begin(ports.clone(), delivery.snapshot.session);
        let under_way = delivery.waiting.delivers();
        // Off the main thread: paste sleeps between steps, and a
        // paste into Handy's own windows needs the main thread free.
        if let Err(e) = ports.spawn_paste(Box::new(move || {
            let _delivering = delivering;
            let _inserting = inserting;
            let _under_way = under_way;
            deliver_dictation(&paste_ports, delivery)
        })) {
            error!("Failed to start the paste thread: {:?}", e);
            ports.overlay(Overlay::Hide);
            ports.complete(TranscriptionOutcome::Failed, sample_count, stop_time);
        }
    }
}

/// What a dictation whose transcription failed keeps in History.
struct TranscriptionFailure {
    file_name: String,
    /// DanyWhere: if the recording wasn't saved and checked, why.
    wav_saved: Result<(), String>,
    /// What was transcribed anyway: the text before a spoken instruction
    /// whose own transcription failed.
    text: String,
    /// DanyWhere: its spoken instruction, as far as it was heard, and its
    /// audio, so "Transcribe Again" hears both.
    instruction: Option<SpokenInstruction>,
    /// DanyWhere: what a server had to do with the part that was
    /// transcribed anyway (the text before a spoken instruction whose own
    /// transcription failed, or the instruction heard after a text that
    /// failed): it got that part of the recording too.
    server: Option<crate::history_versions::StepServer>,
    sample_count: usize,
    stop_time: Instant,
}

/// Ends a dictation whose transcription failed with `err`: an entry the user
/// can transcribe again, and a notice; nothing is pasted, and the clipboard
/// stays as it was. DanyWhere: when only its spoken instruction failed, the
/// text before it is saved as the entry's transcript, so it is the last
/// transcript that "Paste Last Transcript" and "Copy Last Transcript" reach
/// (`last_dictation::latest_entry_and_text`), and the notice says so (user,
/// 2026-11-26).
fn fail_transcription<P: DictationPorts>(
    ports: &P,
    snapshot: &DictationSnapshot,
    failure: TranscriptionFailure,
    err: anyhow::Error,
) {
    if ports.cancelled() {
        debug!("Transcription operation cancelled after transcription error");
        end_cancelled_discarding(ports, &failure.file_name);
        return;
    }

    error!("Transcription failed: {}", err);
    // DanyWhere: a server that got the recording all the same, all of it
    // or a part, for its text or its live words: History's line "Sent"
    // names it (`sent_recording`); the error is read as it was.
    let (err, server) = crate::sent_recording::RecordingSent::split(err);
    let server = crate::sent_recording::either(server, failure.server.clone());
    // Save the entry, with what was transcribed anyway, so the user can
    // retry. DanyWhere: the notice says whether a text was kept, as if the
    // entry were saved where it is still on its way (`saving`): its note
    // keeps it.
    let text_kept = !failure.text.trim().is_empty();
    // DanyWhere: without its recording only when it keeps a text: an empty
    // entry without one couldn't be transcribed again (review of
    // 2026-12-05, finding 24).
    let keeps_entry = failure.wav_saved.is_ok() || text_kept;
    // DanyWhere: its window, as every dictation keeps it. One that doesn't
    // answer is waited for, and a cancel meanwhile leaves nothing, as one
    // before it.
    let captured = keeps_entry.then(|| ports.take_window());
    if ports.cancelled() {
        debug!("Transcription operation cancelled while its window was waited for");
        end_cancelled_discarding(ports, &failure.file_name);
        return;
    }
    // DanyWhere: its model has no files here and the server didn't take
    // it: why, as the link and the sign-in say it now (`server_dictation`),
    // asked once, for the notice and for the entry, which says it after the
    // notice is gone. Not asked where a text is kept: that entry has its
    // text, and its notice is another.
    let server_needed = (!text_kept)
        .then(|| err.downcast_ref::<crate::server_dictation::ServerNeededForModel>())
        .flatten()
        .map(|needed| ports.why_server_needed(&needed.model));
    let saving = captured.map(|captured| {
        // DanyWhere (V6): its profile and its end, and, where
        // post-processing was asked for, that it never began: nobody got a
        // request (`failed_request`).
        let record = crate::dictation_record::DictationRecord {
            server_needed,
            ..crate::dictation_record::DictationRecord::of_recorded_end(
                &snapshot.settings.profiles,
                &snapshot.profile_id,
                snapshot.recorded_end(),
                None,
                snapshot
                    .post_process
                    .then(|| {
                        crate::failed_request::FailedRequest::new(chrono::Utc::now().timestamp())
                    })
                    .as_ref(),
            )
        };
        let (spoken_instruction, instruction_audio) = match failure.instruction {
            Some(heard) => (Some(heard.text), heard.samples),
            None => (None, Vec::new()),
        };
        let mut entry = crate::history_entry::of_dictation(
            NewDictation {
                file_name: failure.file_name.clone(),
                transcription_text: failure.text,
                post_process_requested: snapshot.post_process,
                post_processed: None,
                made_with: TranscribedWith {
                    server,
                    ..Default::default()
                },
                spoken_instruction,
                record: Some(record),
            },
            chrono::Utc::now().timestamp(),
        );
        entry.window_context = EntryWindowContext::of_app(captured.app().cloned());
        entry.recording_not_saved = failure.wav_saved.is_err();
        entry.recording_removed = failure.wav_saved.is_err();
        saving::hand_over(
            ports,
            DictationNote {
                not_transcribed: false,
                ..DictationNote::of_dictation(snapshot).with_window(&captured)
            },
            saving::Finished {
                entry,
                instruction_audio,
                made: None,
                recording_lost: failure.wav_saved.err(),
            },
        )
    });
    if saving.is_none() {
        ports.end_in_progress(&failure.file_name);
    }
    let saved = saving.as_ref().is_some_and(|saving| !saving.failed());
    let (code, detail) = if saved && text_kept {
        log::info!("The text before the failed instruction waits for Paste Last Transcript.");
        (
            NoticeCode::InstructionTranscriptionFailed,
            notice_detail(&err),
        )
    } else if let Some(needed) = err.downcast_ref::<crate::server_dictation::ServerNeededForModel>()
    {
        // DanyWhere: the recording waits in History, which keeps the same
        // reason; asked here only for a kept text that couldn't be saved.
        let reason = server_needed.unwrap_or_else(|| ports.why_server_needed(&needed.model));
        (
            NoticeCode::ServerNeededForDictation,
            reason.detail(ports.runs_speech_here()),
        )
    } else {
        // DanyWhere: this computer's speech helper failed it: the notice says
        // what helps, the log has the reason (`speech_failure`).
        (NoticeCode::TranscriptionFailed, notice_detail(&err))
    };
    // DanyWhere: a model without files here, or one that went, is the
    // person's (`speech_failure::notice_origin`).
    let origin = crate::speech_failure::notice_origin(&err);
    ports.raise(
        Notice::new(code, NoticeSource::Dictation)
            .with_detail(detail)
            .with_origin(origin),
    );
    // DanyWhere: the text said to wait in History doesn't after all; what
    // else couldn't be saved weighs less than the failed transcription.
    if let Some(saving) = saving.filter(|_| saved && text_kept) {
        let told = ports.clone();
        let tell = move |notice: Notice| {
            if notice.code == NoticeCode::HistoryNotSaved {
                told.raise(notice);
            }
        };
        if let Some(notice) = saving.notice_or_later(tell.clone()) {
            tell(notice);
        }
    }
    ports.complete(
        TranscriptionOutcome::Failed,
        failure.sample_count,
        failure.stop_time,
    );
}

/// DanyWhere: looks at a finished dictation (`handed_over`, whose entry may
/// still be on its way into History) going into the application in front
/// right away, pasted or inserted by the service call waiting for it, and
/// redoes it for that application's profile when needed
/// (`profile_redo::on_its_way`). `None`: it goes as it is, with its own
/// profile's values; as when it is copied ("Copy Last Transcript" during the
/// dictation), waits to be inserted, or its entry couldn't be saved.
/// `settings` are the dictation's (`dictation_snapshot`), with its paste
/// method; `context` what else decides how its text is inserted
/// (`delivery::insertion`): through DanyWhere's input method it goes into
/// the application in front also without Accessibility. `waiting`: the
/// dictation's wait for a language model; one asked for its text already
/// asks no model any more (`insert_now::asked`).
fn redo_for_app_in_front<P: DictationPorts>(
    ports: &P,
    settings: &AppSettings,
    context: InsertionContext,
    handed_over: &OnItsWay,
    waiting: &Arc<Waiting>,
    show: &dyn Fn(Working),
) -> Option<ForInsert> {
    if handed_over.saving.failed()
        || context.copy_requested
        || !crate::delivery::goes_into_app_in_front(settings, context)
    {
        return None;
    }
    // DanyWhere: the redo waits for a language model too; its text there is
    // the dictation's own (`insert_now`).
    let _insert_offered = waiting.section(true);
    waiting.scope_blocking(|| ports.redo_for_app_in_front(handed_over, show))
}

/// DanyWhere: the notice a pasted dictation gets: a failed post-processing,
/// else a refused effort (the text came, but at the model's default). The
/// failure's notice names its reason (`post_process_failure`).
///
/// DanyWhere: between the failure and the refused effort comes a DanyWhere
/// server that was to post-process and didn't (`server_fell_back`): the
/// text came, but from the profile's provider, to which the dictation went
/// instead (`post_process_place`).
pub fn pasted_dictation_notice(
    post_process_failure: Option<&PostProcessFailure>,
    server_fell_back: bool,
    effort_refused_by: Option<&str>,
) -> Option<Notice> {
    if let Some(failure) = post_process_failure {
        return Some(failure.notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation));
    }
    if server_fell_back {
        return Some(Notice::new(
            NoticeCode::ServerDidNotPostProcess,
            NoticeSource::Dictation,
        ));
    }
    effort_refused_by.map(|model| {
        Notice::new(
            NoticeCode::PostProcessEffortRefused,
            NoticeSource::Dictation,
        )
        .with_detail(model.to_string())
    })
}

/// How a dictation's text got where it goes ([`deliver_text`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Delivered {
    /// DanyWhere's input method inserted it into the application in front.
    ThroughInputMethod,
    /// DanyWhere's input method didn't confirm it, and it may have arrived:
    /// it goes no other way, and nothing follows it.
    MayHaveArrived,
    /// A step put it on the clipboard instead of inserting it
    /// (`end_run::Goes::Clipboard`).
    OnClipboard,
    /// No step puts it anywhere: it stays in History only (`end_run`).
    KeptInHistory,
    /// As before the input method: pasted, or left where the settings say.
    AsBefore(PasteOutcome),
}

/// DanyWhere: the one point where a dictation's text goes where
/// `delivery::insertion` says for `settings`, the dictation's with the
/// values it goes with, and `context`. Once the user has added DanyWhere's
/// input source, a text that would be pasted with keys is inserted through
/// it as `with_append` (with its "Append" text), with Accessibility or
/// without and without the clipboard; then, with Accessibility, the
/// "Append" value's key presses and the copy the settings ask for. If that
/// fails, and where the input method has no part, as before: pasted with
/// the paste method of `values` and its "Append" value `append_text`; or,
/// where DanyWhere doesn't paste (without Accessibility, or pasting off),
/// left as a paste with method "None" leaves it: on the clipboard as
/// `with_append` when `delivery::copies_dictation_to_clipboard` says so,
/// else only in the History, waiting for the "Insert Last Dictation"
/// service where it does. A failed insertion through the input method gets
/// no notice of its own, only a log line: the text went as it did before.
/// Only when the input method found no link or no text field and the text
/// then waits for the service, the application in front may be one that
/// ignores DanyWhere's input source until it restarts: then its name comes
/// back with the outcome, for the notice that says so. The dictation holds
/// DanyWhere's input source before inserting through it (`input_source`).
#[allow(clippy::too_many_arguments)]
fn deliver_text<P: Deliver>(
    ports: &P,
    input_source: &mut DictationInputSource,
    settings: &AppSettings,
    context: InsertionContext,
    text: String,
    values: Option<ProfileValues>,
    append_text: &str,
    with_append: &str,
) -> (Result<Delivered, InsertError>, Option<String>) {
    let mut failed = None;
    let insertion = crate::delivery::insertion(settings, context);
    if matches!(insertion, Insertion::InputMethod { .. } | Insertion::Paste) {
        log::info!(
            "{}",
            ports
                .insertion_place()
                .log_line_in(settings, values.as_ref())
        );
    }
    if let Insertion::InputMethod {
        then_keys,
        then_copy,
    } = insertion
    {
        let hold = input_source.hold();
        // The place the keys after it go to, before the text goes in.
        let window = if then_keys {
            crate::delivery::key_window_for(append_text, || ports.key_window())
        } else {
            None
        };
        match input_source.input_method().insert(with_append, hold) {
            Ok(inserted) => {
                log::info!(
                    "Inserted this dictation through DanyWhere's input method (into {:?}).",
                    inserted.client
                );
                if then_keys {
                    crate::delivery::press_append_keys(append_text, |keys| {
                        ports.press_keys(keys, window, crate::own_keys::After::Text)
                    });
                }
                if then_copy {
                    if let Err(err) = ports.leave_on_clipboard(with_append) {
                        warn!("Inserted this dictation, but couldn't copy it: {err}");
                    }
                }
                return (Ok(Delivered::ThroughInputMethod), None);
            }
            // Nothing more: a paste could put it in twice, and the "Append"
            // keys could send what isn't there.
            Err(failure) if failure.may_have_arrived() => {
                warn!(
                    "DanyWhere's input method didn't confirm this dictation ({failure:?}); not inserting it another way."
                );
                return (Ok(Delivered::MayHaveArrived), None);
            }
            Err(failure) => {
                log::info!(
                    "Couldn't insert this dictation through DanyWhere's input method ({failure:?}); it goes as without it."
                );
                failed = Some(failure);
            }
        }
    }
    let insertion = crate::delivery::insertion(settings, context.without_input_method());
    // DanyWhere: an application whose input source cache lacks DanyWhere's
    // source neither links the input method up nor gives it a text field
    // until it restarts (user, 2026-11-29; `input_method::app_caches`).
    let app_to_restart = match failed {
        Some(InsertFailure::NotConnected | InsertFailure::NoClient)
            if insertion == Insertion::WaitForService =>
        {
            ports.app_to_restart_for_input_method()
        }
        _ => None,
    };
    let delivered = match insertion {
        // DanyWhere: the keys typed meanwhile wait until this paste thread
        // is done, the text and what the end appends in (`typed_keys`).
        Insertion::Paste => ports
            .paste(text, values.clone(), append_text)
            .map(Delivered::AsBefore),
        Insertion::LeaveOnClipboard => {
            log::info!("Not pasting this dictation: without Accessibility, or pasting is off.");
            ports
                .leave_on_clipboard(with_append)
                // Delivered as the settings say, as a paste with method "None".
                .map_err(InsertError::from)
                .map(|()| Delivered::AsBefore(PasteOutcome::Pasted))
        }
        Insertion::WaitForService
        | Insertion::HistoryOnly
        | Insertion::CopyInstead
        | Insertion::InputMethod { .. } => {
            log::info!("Not pasting this dictation: without Accessibility, or pasting is off.");
            Ok(Delivered::AsBefore(PasteOutcome::Pasted))
        }
    };
    (delivered, app_to_restart)
}

/// What the paste thread delivers ([`deliver_dictation`]).
struct Delivery {
    /// The dictation's snapshot: its settings, profile values, end, session
    /// and cancel generation.
    snapshot: DictationSnapshot,
    /// The text, after the user's hook.
    text: String,
    /// DanyWhere: its entry as it was handed over to History, saved by now
    /// or on its way.
    handed_over: OnItsWay,
    /// Why its post-processing failed, if it did.
    post_process_failure: Option<PostProcessFailure>,
    /// DanyWhere: post-processing failed; what was spoken went in, the text pieces stay.
    pieces_kept: bool,
    /// DanyWhere: the text pieces it reserved.
    pieces: Arc<PiecesHeld>,
    /// DanyWhere: its wait for a language model, which "Insert" ends
    /// (`insert_now`).
    waiting: Arc<Waiting>,
    effort_refused_by: Option<String>,
    /// DanyWhere: a DanyWhere server was to post-process it and didn't, and
    /// the profile's provider did instead (`post_process_place`).
    server_fell_back: bool,
    /// DanyWhere: the word lists' check failed in this way and the person
    /// is to be told (`word_check_failure`).
    name_check_failure: Option<crate::word_check_failure::FailureKind>,
    /// DanyWhere: how its recording broke off before the user ended it.
    recording_fault: Option<RecordingFault>,
    sample_count: usize,
    stop_time: Instant,
    paste_time: Instant,
    /// The dictation's hold on DanyWhere's input source, ended once the
    /// text is in.
    input_source: DictationInputSource,
}

/// The paste thread: puts the dictation's text where it goes, says how it
/// went, and ends the overlay state of the dictation (the tray follows the
/// coordinator's phase, which [`Inserting`] keeps until this thread ends).
fn deliver_dictation<P: DictationPorts>(ports: &P, delivery: Delivery) {
    let Delivery {
        snapshot,
        text: final_text,
        handed_over,
        post_process_failure,
        pieces_kept,
        pieces,
        waiting,
        effort_refused_by,
        server_fell_back,
        name_check_failure,
        recording_fault,
        sample_count,
        stop_time,
        paste_time,
        mut input_source,
    } = delivery;
    let session = snapshot.session;
    let use_streaming_overlay = snapshot.use_streaming_overlay;
    let dictation_values = Some(snapshot.values.clone());
    let service_available = ports.insert_service_available();
    if ports.cancelled() {
        debug!("Transcription operation cancelled before paste");
        end_cancelled_handed_over(ports, &handed_over.saving);
        return;
    }

    // DanyWhere: what besides the settings decides how the text is inserted
    // (`delivery::insertion`).
    let context = InsertionContext {
        service_available,
        input_method_added: input_source.input_method().added(),
        call_waiting: ports.call_waiting(),
        copy_requested: ports.copies_instead_of_pasting(session),
    };
    // A new session may have taken over the
    // UI while this paste ran.
    let owns_ui = || ports.owns_ui();
    // DanyWhere: the text goes into the
    // application in front now, or the one
    // whose service call waits for it. When
    // that application's profile differs from
    // the dictation's, the dictation is redone
    // for it from the first step that differs,
    // and its "Append" text applies
    // (`profile_redo`).
    // DanyWhere: a text redone for the application in front is the redo's:
    // what the dictation's own post-processing said of the server is gone
    // with its text.
    let mut server_fell_back = server_fell_back;
    let mut pieces_kept = pieces_kept;
    let (
        final_text,
        dictation_values,
        end,
        post_process_failure,
        effort_refused_by,
        other_profile,
        insert_carried,
    ) = match redo_for_app_in_front(
        ports,
        &snapshot.settings,
        context,
        &handed_over,
        &waiting,
        &|working| {
            ports.overlay(Overlay::Working {
                working,
                streaming: use_streaming_overlay,
            })
        },
    ) {
        Some(insert) => match insert.text {
            Some(text) => {
                server_fell_back = false;
                // DanyWhere: with the entry's text pieces, unless post-processing failed.
                pieces_kept = insert.post_process_failure.is_some() && !pieces.taken.is_empty();
                ports.work_step(session, self::ports::HOOK_LIMIT);
                (
                    crate::runtime::block_on(ports.apply_hook(text)),
                    Some(insert.values),
                    insert.end,
                    insert.post_process_failure,
                    None,
                    insert.other_profile,
                    insert.carried,
                )
            }
            None => (
                final_text,
                Some(insert.values),
                insert.end,
                post_process_failure,
                effort_refused_by,
                insert.other_profile,
                insert.carried,
            ),
        },
        None => (
            final_text,
            dictation_values,
            snapshot.end.clone(),
            post_process_failure,
            effort_refused_by,
            false,
            None,
        ),
    };
    // DanyWhere: cancelled while that redo ran: nothing of it goes in.
    if ports.cancelled() {
        debug!("Transcription operation cancelled during the redo before paste");
        end_cancelled_handed_over(ports, &handed_over.saving);
        return;
    }
    // DanyWhere: the "Insert Last Dictation"
    // service may be waiting for this text.
    let text_for_service = final_text.clone();
    // DanyWhere: the steps its text goes by (`end_run`): those of the exit
    // it ended through where a person changed them, else, for every end of
    // the settings, the text, then the end's "Append" value, as before. A
    // text that goes into an application of another profile goes by that
    // profile's exit of the same end where a person changed it, else by
    // its end; one whose profile is the dictation's own, redone or not, by
    // the exit it ended through.
    let append_text = end.append_text.clone();
    let carried = if other_profile {
        insert_carried.as_deref()
    } else {
        snapshot.carried.as_deref()
    };
    let of_end =
        || crate::end_steps::delivery_steps(&end, crate::append_text::KeyPlatform::current());
    let steps = carried.map_or_else(of_end, <[_]>::to_vec);
    let planned = |kept: &_| crate::end_run::plan_after(&steps, snapshot.pressed, kept);
    // DanyWhere: with nothing typed that waits there is nothing to let out in
    // between, and all of it goes in at once, as ever.
    let typed = || ports.typed_keys().and_then(|typed| typed.held_events());
    let plan = match planned(&snapshot.kept) {
        Ok(plan) if plan.lets_out() && typed().unwrap_or(0) == 0 => {
            planned(&snapshot.kept.untimed())
        }
        plan => plan,
    };
    // DanyWhere: with its end shortcut's "Append" text.
    let service_text = match &plan {
        Ok(plan) => plan.text_with(&text_for_service),
        Err(_) => crate::append_text::text_to_paste(text_for_service, &append_text),
    };
    // DanyWhere: the settings the text goes
    // with: the dictation's, with the values
    // of the profile it goes in with (the
    // redo's for the application in front).
    let settings = crate::app_profiles::with_values(&snapshot.settings, dictation_values.as_ref());
    // DanyWhere: asked again, as a redo can take
    // a while: "Copy Last Transcript" or a
    // service call may have come meanwhile.
    let context = InsertionContext {
        call_waiting: ports.call_waiting(),
        copy_requested: ports.copies_instead_of_pasting(session),
        ..context
    };
    // DanyWhere: "Copy Last Transcript"
    // during this dictation puts it on the
    // clipboard instead (below).
    // DanyWhere: what History keeps of where the text went (V6).
    let record_text = final_text.clone();
    let mut record_append = append_text.clone();
    // DanyWhere: the keys typed meanwhile wait while the text goes in, as
    // long as typing it may take (a typing tool on Linux takes its time per
    // character), and come out after it (`typed_keys`); told once the
    // deliveries' turn is this dictation's (`by_steps`).
    let insertion = crate::delivery::insert_limit(
        &final_text,
        &match (&plan, carried) {
            // What the exit's own steps type and press.
            (Ok(plan), Some(_)) => plan
                .parts
                .iter()
                .map(|part| part.value(crate::append_text::KeyPlatform::current()))
                .collect::<String>(),
            _ => append_text.clone(),
        },
    );
    let (pasted, app_to_restart) = if context.copy_requested {
        log::info!("Copy Last Transcript asked for this dictation; not pasting it.");
        (Ok(Delivered::AsBefore(PasteOutcome::Pasted)), None)
    } else {
        match &plan {
            Ok(plan) => {
                let outcome = by_steps::deliver_by_steps(
                    ports,
                    &mut input_source,
                    &settings,
                    context,
                    final_text,
                    dictation_values,
                    &append_text,
                    plan,
                    (session, insertion),
                );
                record_append = outcome.record_append;
                (outcome.delivered, outcome.app_to_restart)
            }
            // Never for an end of the settings; a workflow with a step this
            // version can't run doesn't run at all.
            Err(refused) => {
                error!("The steps after this dictation can't run ({refused}); its text stays in History");
                (Err(InsertError::from(refused.to_string())), None)
            }
        }
    };
    let inserted_by_input_method = matches!(
        pasted,
        Ok(Delivered::ThroughInputMethod | Delivered::MayHaveArrived)
    );
    // DanyWhere: an exit whose own step said where the text goes.
    let placed_by_step = way::placed_by_step(&pasted);
    let delivered_as: Result<Delivered, ()> =
        pasted.as_ref().map(|delivered| *delivered).map_err(|_| ());
    let (outcome, notice) = match pasted {
        Ok(
            Delivered::ThroughInputMethod
            | Delivered::MayHaveArrived
            | Delivered::OnClipboard
            | Delivered::KeptInHistory
            | Delivered::AsBefore(PasteOutcome::Pasted),
        ) => {
            debug!("Text pasted successfully in {:?}", paste_time.elapsed());
            // Leave a newer session's notice alone.
            if owns_ui() {
                ports.clear_notice();
            }
            let notice = pasted_dictation_notice(
                post_process_failure.as_ref(),
                server_fell_back,
                effort_refused_by.as_deref(),
            )
            .or_else(|| name_check_failure.map(crate::word_check_failure::FailureKind::notice));
            if post_process_failure
                .as_ref()
                .is_some_and(|failure| crate::not_set_up_notice::tells(&failure.reason))
            {
                ports.not_set_up_told();
            }
            let kept = post_process_failure.as_ref().filter(|_| pieces_kept);
            let notice = kept
                .map(|failure| text_pieces::failed_notice(failure, &pieces.taken, true, false))
                .or(notice);
            (TranscriptionOutcome::Typed, notice)
        }
        Ok(Delivered::AsBefore(PasteOutcome::Cancelled)) => {
            debug!("Transcription operation cancelled while its text waited for the person's key");
            return end_cancelled_handed_over(ports, &handed_over.saving);
        }
        Ok(Delivered::AsBefore(PasteOutcome::Blocked)) => (
            TranscriptionOutcome::Failed,
            Some(Notice::new(
                NoticeCode::PasteBlockedElevated,
                NoticeSource::Dictation,
            )),
        ),
        Err(e) => {
            error!("Failed to paste transcription: {}", e);
            // DanyWhere: steps this version can't run, or our own way of
            // pressing keys that broke, are ours (`NoticeCode::cause`).
            let origin = if plan.is_err() {
                Some(NoticeOrigin::EndSteps)
            } else {
                e.origin()
            };
            (
                TranscriptionOutcome::Failed,
                Some(
                    Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation)
                        .with_origin(origin),
                ),
            )
        }
    };
    // DanyWhere: a service call that ended
    // this dictation inserts it now, so it
    // doesn't wait for the user. Not one that
    // came once the input method had it: the
    // text would arrive twice.
    let inserted_by_service = outcome == TranscriptionOutcome::Typed
        && !inserted_by_input_method
        && !placed_by_step
        && ports.deliver_to_waiting_call(&service_text);
    // DanyWhere: the text is where it goes;
    // the dictation's hold on the input
    // source ends.
    drop(input_source);
    // DanyWhere: "Copy Last Transcript" during this dictation, or an app
    // that didn't know the dictation shortcut, asked for its text on the
    // clipboard, with its "Append" text as the service would have inserted
    // it (user, 2026-11-16). Not once the service or the input method put
    // it in (or may have): the app needs no copy, and without Accessibility
    // a dictation never replaces the clipboard. "Copy Last Transcript"
    // decided before inserting: its text was not inserted.
    let put_on_clipboard = if outcome == TranscriptionOutcome::Typed
        && !inserted_by_service
        && !inserted_by_input_method
        && !placed_by_step
    {
        ports.put_on_clipboard_if_requested(session, &service_text)
    } else {
        None
    };
    let way = delivery_way(
        context.copy_requested,
        delivered_as,
        crate::delivery::insertion(&settings, context.without_input_method()),
        inserted_by_service,
        put_on_clipboard.is_some(),
    );
    // DanyWhere: the text pieces are disabled where their result went, also
    // after a cancel that came while it went in, or a waiting service call
    // that took it in the place of a copy; else they stay.
    pieces.ended(pieces_outcome(
        way,
        pieces_kept,
        put_on_clipboard.is_some() || inserted_by_service,
    ));
    drop(pieces);
    // DanyWhere (V6): History keeps how and where the text went, word for
    // word, so the entry shows what went into the application after its
    // version was changed.
    let reached_app = way.inserted() || matches!(way, DeliveryWay::Blocked | DeliveryWay::Failed);
    saving::text_went(
        ports,
        &handed_over.saving,
        crate::dictation_record::RecordedDelivery {
            way,
            paste_method: (way == DeliveryWay::Pasted).then_some(settings.paste_method),
            app_name: if reached_app {
                ports.app_in_front()
            } else {
                None
            },
            text: record_text,
            append_text: record_append,
            at: chrono::Utc::now().timestamp(),
        },
    );
    // DanyWhere: a text that waits because the app in front ignores
    // DanyWhere's input source until it restarts: the notice names the app
    // instead of "Ready – ⌃⇧V to insert" (user, 2026-11-29). Not once a
    // service call took it or it went on the clipboard; the dictation's own
    // notice (a failed post-processing) stays.
    let notice = notice.or_else(|| {
        let waits = outcome == TranscriptionOutcome::Typed
            && !inserted_by_service
            && put_on_clipboard.is_none();
        app_to_restart.filter(|_| waits).map(|app| {
            Notice::new(
                NoticeCode::RestartAppForInputMethod,
                NoticeSource::Dictation,
            )
            .with_detail(app)
        })
    });
    // DanyWhere: what was said before the recording broke off went in; the
    // notice says the rest is missing, unless the dictation has one of its
    // own (review of 2026-12-05, finding 13).
    let notice = notice.or_else(|| {
        recording_fault.map(|fault| {
            warn!("The recording broke off before it was ended ({fault:?}); its beginning went in");
            Notice::new(NoticeCode::RecordingCutShort, NoticeSource::Dictation)
        })
    });
    // DanyWhere: one sound says the dictation is done, post-processing
    // included, also when post-processing failed (or, with that sound off,
    // that its text waits to be pasted or inserted); not while a newer
    // session records.
    ports.sound_after_dictation(crate::delivery::DictationEnd {
        outcome,
        cancelled: ports.cancelled(),
        inserted_by_service,
        inserted_by_input_method,
        put_on_clipboard: put_on_clipboard.is_some(),
        owns_ui: owns_ui(),
    });
    // DanyWhere: what History couldn't save, unless the dictation has a
    // notice of its own, which says what happened to its text (review of
    // 2026-12-05, finding 24); where its entry is still on its way, once it
    // is known.
    let notice = notice.or_else(|| {
        let told = ports.clone();
        handed_over.saving.notice_or_later(move |notice| {
            if told.owns_ui() {
                told.raise(notice);
            } else {
                told.raise_without_overlay(notice);
            }
        })
    });
    match (owns_ui(), notice, put_on_clipboard) {
        (true, Some(notice), _) => ports.raise(notice),
        (true, None, _) if inserted_by_service => ports.overlay(Overlay::Hide),
        (true, None, Some(reason)) => ports.overlay(Overlay::OnClipboard(reason)),
        // DanyWhere: says where the text waits
        // when it was not pasted, with the
        // settings it went with. Nothing waits
        // that the input method inserted.
        (true, None, None) => ports.overlay(Overlay::AfterDictation(if inserted_by_input_method {
            crate::delivery::overlay_after(DictationTarget::Pasted, &settings)
        } else {
            crate::delivery::overlay_after_dictation(&settings, service_available)
        })),
        (false, Some(notice), _) => ports.raise_without_overlay(notice),
        (false, None, _) => {}
    }
    // DanyWhere: once the text is in, macOS may
    // ask whether DanyWhere may read that app's
    // window title (user's choice, 2026-11-24);
    // not while it waits for ⌃⇧V.
    if inserted_by_input_method || inserted_by_service {
        ports.after_text_inserted();
    }
    ports.complete(outcome, sample_count, stop_time);
}
