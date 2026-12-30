//! A recording or a file transcribed as a whole: the runs of one
//! transcription, its chunks joined, and the finished text with what is
//! known of it. A live decode's outcome is finished here too.

use std::time::Instant;

use anyhow::Result;
use log::{debug, info};

use super::chunked::{ChunkSetup, ChunkedDecode};
use super::run_setup::RunSetup;
use super::stream::{emit_stream_text, LiveEnd};
use super::text::{echoes_vocabulary, finish_text};
use super::{without_files, TranscriptionManager};
use crate::cancels::CancelMark;
use crate::engine_types::{Decoded, EngineError, LoadedInfo, RunOptions};
use danywhere_audio::audio_toolkit::chunking;
use danywhere_core::decode_policy::{batch_decode, BatchDecode, PieceLimits};
// DanyWhere: what a DanyWhere server had to do with a transcription.
use danywhere_core::history_versions::StepServer;
use danywhere_core::made_up_ending;
use danywhere_core::recognition::RunAhead;
use danywhere_core::sent_recording::RecordingSent;
use danywhere_core::settings::AppSettings;
// DanyWhere: a finished transcription, a value of the core since the
// dictation ports were cleaned (`transcription_result`).
use danywhere_core::transcription_result::Transcription;

/// DanyWhere: what a recording's live side said of a server, once it
/// ended (`TranscriptionManager::noting_audio_at_server`).
#[derive(Default)]
struct LiveSent {
    /// Its preview ran in a server.
    previewed_by_server: bool,
    /// Pieces sent while it was spoken reached a server.
    while_recording: Option<StepServer>,
}

impl LiveSent {
    fn note(&mut self, live: &LiveEnd) {
        self.previewed_by_server = live.previewed_by_server;
        self.while_recording = live.sent_while_recording.clone();
    }
}

impl TranscriptionManager {
    /// Transcribe a whole clip in batch: a re-transcribed history entry, or
    /// a file from the CLI. DanyWhere: with `settings` (here and below:
    /// the settings the work runs with, its profile's values over the
    /// stored ones).
    pub fn transcribe(&self, audio: Vec<f32>, settings: &AppSettings) -> Result<String> {
        Ok(self
            .complete(Instant::now(), audio, LiveEnd::none(), settings)?
            .text)
    }

    /// DanyWhere: [`transcribe`](Self::transcribe) with the language and the
    /// word list's replacements, for redoing a dictation for another profile
    /// (`profile_redo`). Never touches a live decode, which may belong to a
    /// dictation in progress.
    pub fn transcribe_batch(
        &self,
        audio: Vec<f32>,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        // DanyWhere: one that fails after a server got the audio says so
        // (`danywhere_core::sent_recording`): a spoken instruction's, a
        // redo's.
        self.noting_audio_at_server(|_| {
            self.complete(Instant::now(), audio, LiveEnd::none(), settings)
        })
    }

    /// DanyWhere: `transcribe`, the work of one transcription on this
    /// thread, keeping what reached a server meanwhile: an error after a
    /// server got the audio carries it
    /// (`danywhere_core::sent_recording::RecordingSent`), with what the
    /// recording's live side said of one (`LiveSent`, which `transcribe`
    /// fills once it ended it).
    fn noting_audio_at_server<T>(
        &self,
        transcribe: impl FnOnce(&mut LiveSent) -> Result<T>,
    ) -> Result<T> {
        self.collect_audio_at_server();
        let mut live = LiveSent::default();
        let transcribed = transcribe(&mut live);
        let at_server = self.audio_at_server();
        transcribed.map_err(|error| {
            let at_server =
                danywhere_core::sent_recording::either(at_server, live.while_recording.take());
            let at_server = if live.previewed_by_server {
                StepServer::heard_by_a_server(at_server.or_else(|| self.server_part_here(true)))
            } else {
                at_server
            };
            RecordingSent::wrap(error, at_server)
        })
    }

    /// Transcribe a finished recording: what its live decode produced, or a
    /// batch run of the whole recording when there is no live result.
    ///
    /// DanyWhere: one that fails after a server got its recording, all of
    /// it or a part, for its text or for the words it showed while the
    /// recording ran, says so in its error
    /// (`danywhere_core::sent_recording::RecordingSent`), for History.
    pub fn transcribe_recording(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        let started = Instant::now();
        self.noting_audio_at_server(|sent| {
            let live = self.finalize_live(samples.len())?;
            sent.note(&live);
            let showed_words = live.showed_words;
            let transcription = self.complete(started, samples, live, settings)?;
            self.show_final_text(showed_words, &transcription.text);
            Ok(transcription)
        })
    }

    /// DanyWhere: the parts of a recording cut for the text pieces collected
    /// while it ran (`danywhere_core::piece_cuts`), each in a batch run
    /// of its own, one after the other on the one model: the recording's
    /// live decode ends unused, since its text runs across the cuts, and
    /// the live overlay keeps what it showed; what a server got for its
    /// preview or of the pieces sent while it was spoken counts for the
    /// first part, or for the error. The model stays loaded, whatever
    /// "Unload Model" says: the dictation lets go of it once it is done
    /// with it, after its spoken instruction too
    /// (`maybe_unload_immediately`). One that fails fails them all, and
    /// says what reached a server.
    pub fn transcribe_parts(
        &self,
        parts: Vec<Vec<f32>>,
        settings: &AppSettings,
    ) -> Result<Vec<Transcription>> {
        let started = Instant::now();
        let count = parts.len();
        let heard = self.noting_audio_at_server(|sent| {
            let live = self.end_live_unused();
            sent.note(&live);
            let mut live = Some(live);
            parts
                .into_iter()
                .map(|part| {
                    let live = live.take().unwrap_or_else(LiveEnd::none);
                    self.complete_with(Instant::now(), part, live, false, settings)
                })
                .collect::<Result<Vec<_>>>()
        });
        info!(
            "The recording was transcribed in {count} parts in {:?}",
            started.elapsed()
        );
        heard
    }

    /// DanyWhere: ends the recording's live side unused and transcribes
    /// nothing, for a dictation in which only the app's own sound was heard
    /// (`danywhere_core::dictation_flow::ports::only_own_sound_in_dictation`):
    /// what a server got of it for its preview or of the pieces sent while
    /// it was spoken still counts, for History's line "Sent". `None`:
    /// nothing reached a server.
    pub fn drop_live(&self) -> Option<StepServer> {
        let live = self.end_live_unused();
        let previewed = if live.previewed_by_server {
            StepServer::heard_by_a_server(self.server_part_here(true))
        } else {
            None
        };
        with_sent_while_recording(previewed, live.sent_while_recording)
    }

    /// DanyWhere: the recording's final text as the live overlay's last
    /// text, where the overlay showed its words while it ran
    /// (`danywhere_core::live_text_end`). Whatever showed them had words
    /// left when the recording ended: the own stream showed what it had
    /// heard so far, a preview's model (beside the dictation's model, or
    /// in a server) ended with the recording without its last words. The
    /// final text is what goes in, so the overlay ends on it, all of it
    /// confirmed; after a preview it replaces the preview's guess rather
    /// than adding to it, which would show some words twice. An empty text
    /// leaves what showed, as before.
    fn show_final_text(&self, showed_words: bool, text: &str) {
        let text = text.trim();
        if showed_words && !text.is_empty() {
            emit_stream_text(self.events.as_ref(), text, "", false);
        }
    }

    /// DanyWhere: [`transcribe_recording`](Self::transcribe_recording) for
    /// the text section of a recording cut for a spoken instruction
    /// (`dictation_flow::instruction`): its live decode ended at the cut.
    /// Keeps the model loaded even when it unloads right after use: the
    /// instruction is transcribed with it next, and the dictation's end
    /// unloads it once both sections are dealt with, the instruction heard
    /// or not (`dictation_flow::ports::Transcribe::release_model`).
    pub fn transcribe_text_section(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        let started = Instant::now();
        // DanyWhere: as `transcribe_recording`, which a text section's
        // server is as much a part of.
        self.noting_audio_at_server(|sent| {
            let live = self.finalize_live(samples.len())?;
            sent.note(&live);
            let showed_words = live.showed_words;
            let transcription = self.complete_with(started, samples, live, false, settings)?;
            self.show_final_text(showed_words, &transcription.text);
            Ok(transcription)
        })
    }

    /// The final text of one transcription, from its live result or else a
    /// batch run of `audio`. Every transcription finishes here.
    pub(super) fn complete(
        &self,
        started: Instant,
        audio: Vec<f32>,
        live: LiveEnd,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        self.complete_with(started, audio, live, true, settings)
    }

    /// [`complete`](Self::complete); `unload`: unload the model afterwards
    /// if it unloads right after use.
    fn complete_with(
        &self,
        started: Instant,
        audio: Vec<f32>,
        live: LiveEnd,
        unload: bool,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        let LiveEnd {
            outcome: live,
            previewed_by_server,
            showed_words: _,
            sent_while_recording,
        } = live;
        #[cfg(debug_assertions)]
        if danywhere_core::env_vars::env_var("DANYWHERE_FORCE_TRANSCRIPTION_FAILURE").is_some() {
            return Err(anyhow::anyhow!(
                "Simulated transcription failure (DANYWHERE_FORCE_TRANSCRIPTION_FAILURE)"
            ));
        }

        let audio_len = audio.len();
        debug!("Audio vector length: {}", audio_len);
        if audio.is_empty() {
            debug!("Empty audio vector");
            if unload {
                self.maybe_unload_immediately("empty audio");
            }
            return Ok(Transcription {
                text: String::new(),
                language: None,
                word_replacements: Vec::new(),
                model_id: None,
                takes_vocabulary: false,
                server: None,
            });
        }

        let outcome = match live {
            Some(outcome) => outcome,
            None => self.decode_batch(audio, settings)?,
        };
        let language = outcome
            .setup
            .spoken_language(outcome.model_detected_language.as_deref());
        let model_id = outcome.model_id.clone();
        let takes_vocabulary = outcome.setup.takes_vocabulary;
        // DanyWhere: what a DanyWhere server had to do with the text
        // (`recognition`): what its runs say, and for a text no run says
        // anything of (a model's own stream), why this computer wrote it. A preview in the server sent it the recording
        // whoever wrote the text.
        let server = outcome
            .server
            .clone()
            .or_else(|| self.server_part_here(false));
        let server = if previewed_by_server {
            StepServer::heard_by_a_server(server)
        } else {
            server
        };
        // DanyWhere: and the pieces sent while the recording was spoken: a
        // server that got one got the recording, whoever wrote the text.
        let server = with_sent_while_recording(server, sent_while_recording);
        let given = outcome.text.clone();
        let (mut final_result, mut word_replacements) = finish_text(outcome, settings);
        // DanyWhere: a text nobody can have said in the recording's time is
        // made up (Whisper, from a second without speech), and counts as
        // nothing said: as the model gave it and as it is finished both.
        if danywhere_core::speech_pace::made_up(&given, &final_result, audio_len) {
            info!(
                "The model returned {} characters for {:.2} s of audio, more than anybody \
                 says; dropping them",
                final_result.chars().count(),
                audio_len as f64 / 16_000.0
            );
            final_result.clear();
            word_replacements.clear();
        }

        let translation_note = if settings.translate_to_english {
            " (translated)"
        } else {
            ""
        };
        // Real-time factor. Input PCM is 16 kHz mono, so audio length in seconds
        // is samples / 16000. `speedup` is audio_secs / elapsed_secs — e.g. 4.00x
        // means transcribed 4x faster than real time
        let elapsed_secs = started.elapsed().as_secs_f64();
        let audio_secs = audio_len as f64 / 16_000.0;
        let speedup = real_time_factor(audio_secs, elapsed_secs);
        info!(
            "Transcription completed in {:.2}s for {:.2}s of audio ({:.2}x real-time){}",
            elapsed_secs, audio_secs, speedup, translation_note
        );

        if final_result.is_empty() {
            info!("Transcription result is empty");
        } else {
            info!(
                "Transcription result: {}",
                danywhere_core::redaction::redact_text(&final_result)
            );
        }

        if unload {
            self.maybe_unload_immediately("transcription");
        }

        Ok(Transcription {
            text: final_result,
            language: Some(language),
            word_replacements,
            model_id: Some(danywhere_core::model_choice::model_of(&model_id).to_string()),
            takes_vocabulary,
            server,
        })
    }

    /// Decode a whole clip with the loaded model, loading it first if a load
    /// is under way.
    fn decode_batch(&self, audio: Vec<f32>, settings: &AppSettings) -> Result<RunOutcome> {
        // A cancel from here on (during the model-load wait or chunk planning
        // included) stops every run of this transcription.
        let mark = self.cancels.mark();
        self.touch_activity();
        let batch = self.batch_context(&audio, settings)?;
        self.run_whole(mark, batch, audio)
    }

    /// DanyWhere: a server holds a model, another dictation's, say, or the
    /// one before a load that failed, and the one `settings` choose is this
    /// computer's (`danywhere_core::model_choice`): loads it here now. Where
    /// that fails nothing is loaded any more, so that nothing of the audio
    /// goes to the server in its place.
    fn bring_here(&self, settings: &AppSettings) {
        let model = &settings.selected_model;
        while danywhere_core::model_choice::only_here(model)
            && self.holding_engine() == Some(danywhere_core::recognition::Engine::Server)
        {
            let Some(_loading) = self.try_start_loading() else {
                self.wait_for_load();
                continue;
            };
            if let Err(error) = self.load_model(model) {
                let model = danywhere_core::model_choice::for_log(model);
                log::warn!("The model {model} isn't loaded ({error})");
                drop(self.unload_dictation_model());
            }
        }
        // Not on this computer any more: another profile's model that is
        // held here doesn't write in its place either.
        if danywhere_core::model_choice::only_here(model)
            && self.get_current_model().as_deref() != Some(model)
            && !self.runs_here(model)
        {
            drop(self.unload_dictation_model());
        }
    }

    /// Waits out any model load, then reads what a batch transcription of
    /// `audio` with `settings` runs with: the loaded model, the settings,
    /// and the language resolved for it.
    pub(super) fn batch_context(
        &self,
        audio: &[f32],
        settings: &AppSettings,
    ) -> Result<BatchContext> {
        self.wait_for_load();
        self.bring_here(settings);
        let Some(info) = self.loaded_info() else {
            // DanyWhere: typed for a model without files here, which only a
            // server could have held (`server_dictation`).
            return Err(self.not_loaded_error(&settings.selected_model));
        };

        let settings = settings.clone();
        // Validate against the model that's actually loaded (which can differ
        // from settings.selected_model when a caller loaded a specific model —
        // e.g. the --transcribe-file path's --model), not the persisted
        // selection.
        let active_model = self
            .get_current_model()
            .unwrap_or_else(|| settings.selected_model.clone());
        let plan = self.language_plan(&settings, &active_model, &info);
        let setup = self.setup_for(&info, &settings, &plan, audio);
        Ok(BatchContext {
            info,
            settings,
            active_model,
            setup,
        })
    }

    /// The runs of one clip, set up as `batch` says.
    fn run_whole(
        &self,
        mark: CancelMark,
        batch: BatchContext,
        audio: Vec<f32>,
    ) -> Result<RunOutcome> {
        let BatchContext {
            info,
            settings,
            active_model,
            setup,
        } = batch;
        // `mark` covers every chunk, so a cancel between two stops the rest.
        // A failed chunk fails the whole transcription.
        // DanyWhere: a clip that isn't to be cut is cut all the same where
        // the speech helper takes no more in one run.
        let streams = info.capabilities.supports_streaming;
        let limits = match batch_decode(streams, settings.long_form_chunking) {
            BatchDecode::Chunked => Some(self.piece_limits()),
            BatchDecode::Whole => Some(PieceLimits::SHARPLIGHT_LONGEST)
                .filter(|limits| audio.len() > limits.max_samples()),
        };
        let (transcripts, setup) = match limits {
            Some(limits) => ChunkedDecode::decode_clip(
                self,
                mark,
                ChunkSetup::Ready(Box::new(setup)),
                audio,
                &active_model,
                limits,
            )
            .map_err(engine_error)?,
            None => {
                let transcript = self
                    .run_batch(mark, audio, &setup.run_options, &active_model)
                    .map_err(engine_error)?;
                (vec![transcript], setup)
            }
        };
        let Joined {
            text,
            model_detected_language,
            server,
        } = join_chunks(transcripts);
        Ok(RunOutcome {
            setup,
            text,
            model_detected_language,
            model_id: active_model,
            server,
        })
    }

    /// One batch run of a transcription that began at `mark`, so a cancel
    /// since then stops it. Keeps the idle watcher from unloading the model
    /// between the runs of a chunked transcription.
    pub(super) fn run_batch(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run_options: &RunOptions,
        active_model: &str,
    ) -> Result<Decoded, EngineError> {
        self.run_batch_ahead(mark, pcm, None, run_options, active_model)
    }

    /// DanyWhere: [`run_batch`](Self::run_batch) of audio a server may have
    /// already (`ahead`).
    pub(super) fn run_batch_ahead(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        ahead: Option<Box<dyn RunAhead>>,
        run_options: &RunOptions,
        active_model: &str,
    ) -> Result<Decoded, EngineError> {
        self.touch_activity();
        // DanyWhere: by the engine that holds the model (`recognition`).
        self.run_piece(mark, &pcm, ahead, run_options)
            .inspect_err(|e| {
                if !matches!(e, EngineError::Cancelled) {
                    self.forget_model_if_engine_dropped(active_model, &e.to_string());
                }
            })
            .map(|mut decoded| {
                if echoes_vocabulary(&decoded.transcript.text, &run_options.vocabulary) {
                    info!("The model returned the custom words, not speech; dropping them");
                    decoded.transcript.text.clear();
                }
                // DanyWhere: whichever engine ran the piece, and whichever
                // way its audio went there.
                if let Some(said) = decoded.last.as_ref().and_then(|last| {
                    made_up_ending::text_before(&decoded.transcript.text, last, &pcm)
                }) {
                    info!(
                        "The model ended the text with a sentence for a quiet moment; dropping it"
                    );
                    decoded.transcript.text = said.to_string();
                }
                decoded
            })
    }
}

/// What a batch transcription runs with, read once before its first run.
pub(super) struct BatchContext {
    pub(super) info: LoadedInfo,
    pub(super) settings: AppSettings,
    pub(super) active_model: String,
    pub(super) setup: RunSetup,
}

/// What one transcription decoded (live or in batch), with how its runs were
/// set up, which post-processing needs to know.
pub(super) struct RunOutcome {
    pub(super) setup: RunSetup,
    pub(super) text: String,
    /// The language the model itself detected, if it reported one.
    pub(super) model_detected_language: Option<String>,
    /// DanyWhere: the id of the model that decoded it.
    pub(super) model_id: String,
    /// DanyWhere: what a DanyWhere server had to do with its runs
    /// (`StepServer::of_runs`); `None` without a server set.
    pub(super) server: Option<StepServer>,
}

/// A batch run's error: a cancel stays recognisable as one, and so does what
/// the dictation's end says in words of its own.
pub(super) fn engine_error(e: EngineError) -> anyhow::Error {
    match e {
        EngineError::Cancelled => EngineError::Cancelled.into(),
        e => without_files::engine_error_as_is(e),
    }
}

/// One transcription's text from its chunks, in order, and the model's
/// detected language (Whisper's audio-based LID, auto mode only; `None` when a
/// language hint was passed). Chunks that disagree leave it unknown. A single
/// transcript passes through untouched.
pub(super) fn join_chunks(decoded: Vec<Decoded>) -> Joined {
    let model_detected_language = agreed_language(&decoded);
    let server = StepServer::of_runs(decoded.iter().map(|d| d.server.clone()));
    let text = match <[Decoded; 1]>::try_from(decoded) {
        Ok([one]) => one.transcript.text,
        Err(many) => chunking::join_transcripts(
            &many
                .iter()
                .map(|d| d.transcript.text.as_str())
                .collect::<Vec<_>>(),
        ),
    };
    Joined {
        text,
        model_detected_language,
        server,
    }
}

/// One transcription's chunks joined ([`join_chunks`]).
#[derive(Debug)]
pub(super) struct Joined {
    pub(super) text: String,
    pub(super) model_detected_language: Option<String>,
    /// DanyWhere: what a DanyWhere server had to do with the chunks' runs
    /// (`StepServer::of_runs`).
    pub(super) server: Option<StepServer>,
}

/// The language every chunk's model reported, if they all agree.
pub(super) fn agreed_language(decoded: &[Decoded]) -> Option<String> {
    let mut detected = decoded.iter().map(|d| d.transcript.language.clone());
    detected
        .next()
        .flatten()
        .filter(|first| detected.all(|language| language.as_ref() == Some(first)))
}

pub(super) fn real_time_factor(audio_secs: f64, compute_secs: f64) -> f64 {
    if compute_secs > 0.0 {
        audio_secs / compute_secs
    } else {
        0.0
    }
}

/// DanyWhere: what a server had to do with a text, `server`, with the pieces
/// sent while the recording was spoken, `spoken`: a server that got one got
/// the recording, whoever wrote the text.
fn with_sent_while_recording(
    server: Option<StepServer>,
    spoken: Option<StepServer>,
) -> Option<StepServer> {
    match (server, spoken) {
        (server, None) => server,
        (Some(server), Some(spoken)) => Some(StepServer {
            sent: true,
            name: server.name.or(spoken.name),
            ..server
        }),
        (None, Some(spoken)) => Some(spoken),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine_types::Transcript;

    fn chunk(text: &str, language: Option<&str>) -> Decoded {
        Decoded {
            transcript: Transcript {
                text: text.to_string(),
                language: language.map(str::to_string),
            },
            server: None,
            last: None,
        }
    }

    #[test]
    fn the_chunks_texts_are_joined_in_order() {
        let joined = join_chunks(vec![
            chunk("First part.", None),
            chunk("Second part.", None),
            chunk("Third part.", None),
        ]);
        assert_eq!(joined.text, "First part. Second part. Third part.");
        assert_eq!(join_chunks(vec![chunk(" One. ", None)]).text, " One. ");
    }

    #[test]
    fn the_language_is_the_one_every_chunk_agrees_on() {
        let language = |chunks| join_chunks(chunks).model_detected_language;
        assert_eq!(
            language(vec![chunk("a", Some("de")), chunk("b", Some("de"))]).as_deref(),
            Some("de")
        );
        assert_eq!(
            language(vec![chunk("a", Some("de")), chunk("b", Some("en"))]),
            None
        );
        assert_eq!(
            language(vec![chunk("a", Some("de")), chunk("b", None)]),
            None
        );
    }
}
