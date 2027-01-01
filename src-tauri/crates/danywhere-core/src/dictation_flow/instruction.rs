//! DanyWhere: the building blocks of a dictation with a spoken instruction
//! (sidecar note `qa/2026-11-26_1720_nachbearbeitung-gesprochene-anweisung.md`).
//!
//! The instruction shortcut cuts the running recording in two
//! ([`split_dictation`]): the text section goes at once to a transcription
//! in the background ([`TextTranscription`]), while the microphone goes on
//! recording the instruction. When the instruction ends, its section is
//! transcribed after the text ([`finish_split`]): the model is one, so the
//! two never run at the same time. What follows (post-processing with the
//! instruction, History, the paste) is the dictation's end as today.
//!
//! These blocks hold no decisions about shortcuts or prompts; the
//! coordinator and `finish_dictation` put them together.
//!
//! # How strand Z2's coordinator uses it
//!
//! - **The instruction key is pressed during a recording** (tapped or held,
//!   the same call): `app_ports::dictation_flow::begin_instruction`
//!   `(app, settings, binding_id, key_id)`, with
//!   the start binding of the running recording and the id of the
//!   instruction key pressed. It cuts the recording (no sound, the
//!   microphone goes on), starts the text's transcription in the
//!   background, shows "Instruction" on the overlay and keeps all of it for
//!   the recording's session in its [`InstructionSlot`]. `false`: nothing was cut (no
//!   recording of `binding_id`, or it was cut already); the coordinator
//!   then stays where it was. A second press during the instruction does
//!   nothing: it was cut already.
//! - **The dictation ends** as every dictation does: the coordinator calls
//!   `actions::stop_transcription` (`TranscribeAction::stop`) with how it
//!   ended. `stop_transcription` takes the pending instruction of the
//!   session ([`take_pending`]) and `finish_dictation` goes the
//!   instruction's way; nothing else is handed over. An end shortcut ends
//!   with its own values; the release of a held instruction key ends with
//!   the values of that key: Z2 resolves them as an end (`EndChoice`, id
//!   `instruction:<key id>`; [`key_of_pending`] says which key it was) and
//!   the snapshot takes them as from any end. With the instruction the
//!   dictation post-processes unless the profile it ends with never does
//!   (`dictation_snapshot::wants_post_processing`); then nothing goes to a
//!   provider, and History keeps the instruction as text.
//! - **Escape** (`app_ports::cancel::cancel_current_operation`) and a **new start**
//!   (`dictation_start`) throw it away ([`discard_pending`]): the text's
//!   transcription goes nowhere, and the audio manager drops the second
//!   section with the recording.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use log::debug;

use super::after_start_sound::{self, StartSound};
use super::ports::{Overlay, Recording, Report, Session, Transcribe};
use crate::dictation_snapshot::DictationSnapshot;
use crate::model_choice::only_here;
use crate::profiles::ProfileValues;
use crate::settings::AppSettings;
use crate::step_models::stays_while_spoken;
use crate::transcription_result::Transcription;

/// A section of a cut recording and what transcribing it gave.
pub struct TranscribedSection {
    /// Its audio, for History.
    pub recording: Recording,
    pub transcription: anyhow::Result<Transcription>,
}

/// Both sections of a dictation with a spoken instruction, transcribed.
pub struct SplitTranscripts {
    pub text: TranscribedSection,
    pub instruction: TranscribedSection,
}

/// What a section without audio is heard as: nothing, and no model ran.
fn nothing_heard() -> Transcription {
    Transcription {
        text: String::new(),
        language: None,
        word_replacements: Vec::new(),
        model_id: None,
        takes_vocabulary: false,
        server: None,
    }
}

/// The text section of a cut recording, being transcribed in the
/// background on a blocking thread of the async runtime.
/// [`wait`](Self::wait) collects the result; dropping it or
/// [`discard`](Self::discard) throws it away without waiting: the
/// transcription runs to its end (unless the engine's cancel stops it, as
/// Escape does), and its result goes nowhere.
pub struct TextTranscription {
    recording: Recording,
    /// DanyWhere: what was heard in it; only speech, or a section no
    /// detector judged, is transcribed.
    heard: super::ports::HeardBefore,
    /// DanyWhere: whether [`heard`](Self::heard) is a pause only because
    /// of the app's own start sound: taken out, or its key came too soon
    /// after it ([`after_start_sound`]); the detector took it for speech,
    /// or none judged it.
    pause_of_own_sound: bool,
    /// `None`: the section holds no speech or waits for the end, nothing runs.
    task: Option<crate::runtime::JoinHandle<anyhow::Result<Transcription>>>,
    ready: Arc<AtomicBool>,
    /// Set when the result is thrown away, so its end isn't reported.
    discarded: Arc<AtomicBool>,
}

impl TextTranscription {
    /// Starts transcribing `recording`, the text section, in the
    /// background with the port's `transcribe_text_section` (the live
    /// decode's result when there is one), and returns at once. `settings`:
    /// the dictation's at the cut, which it runs with whatever the
    /// dictation's profile becomes meanwhile. `on_ready` runs once it
    /// finished, on its thread, unless the
    /// result was thrown away by then; for a section without speech
    /// ([`HeardBefore`](super::ports::HeardBefore)), which isn't
    /// transcribed (its live stream is ended instead), at once on this one;
    /// for one that [`waits`](Self::waits) for the end, not at all.
    ///
    /// `key`: the start sound as the recording noted it at the cut, and
    /// when the instruction's key was pressed; a section whose key came while
    /// the sound played or shortly after it is a pause, whatever it sounds
    /// like ([`after_start_sound::empty_by_time`]).
    pub fn start<P>(
        ports: &P,
        recording: Recording,
        settings: AppSettings,
        key: (StartSound, Instant),
        on_ready: impl FnOnce() + Send + 'static,
    ) -> Self
    where
        P: Transcribe + Clone + Send + Sync + 'static,
    {
        let ready = Arc::new(AtomicBool::new(false));
        let discarded = Arc::new(AtomicBool::new(false));
        // DanyWhere: a pause before the instruction's key, or a noise in
        // it, is no dictation: no model hears it, here, on a server or in
        // the live decode. Its audio stays for History, as every
        // dictation's does, so that "Transcribe Again" can still hear it.
        // DanyWhere: the start sound from the loudspeaker is no voice: where
        // the detector heard speech, it is asked how much of it the sound
        // accounts for. Here, after the cut and the instruction's sound, so
        // that neither waits for it.
        let detector_heard = recording.heard_before_instruction();
        // The sound's length is read here, never before the sound plays,
        // and only where the time could decide.
        let (sound, pressed_at) = key;
        let empty_by_time = detector_heard.is_transcribed()
            && sound != StartSound::NotPlayed
            && after_start_sound::empty_by_time(
                sound,
                pressed_at,
                ports
                    .own_sound_ms(crate::sound_type::SoundType::Start, &settings)
                    .map(|ms| std::time::Duration::from_millis(ms as u64)),
            );
        let heard = match detector_heard {
            // DanyWhere: the key came while the start sound played or
            // shortly after it: nobody said a word in that time. Before the
            // sound is looked for, so that nothing waits for its decoding.
            _ if empty_by_time => {
                log::info!(
                    "The text section before the instruction isn't transcribed: its key \
                     came while the start sound played or within {:?} after it",
                    after_start_sound::EMPTY_WITHIN
                );
                super::ports::HeardBefore::Pause {
                    voice_ms: recording.voice_ms(),
                }
            }
            super::ports::HeardBefore::Speech => {
                recording.heard_beside_own_sound(super::ports::own_sound_voice(
                    ports,
                    &recording,
                    crate::sound_type::SoundType::Start,
                    super::ports::OwnSoundPlace::Instruction,
                    &settings,
                ))
            }
            heard => heard,
        };
        let pause_of_own_sound = heard != detector_heard;
        if let (super::ports::HeardBefore::Pause { voice_ms }, false) = (heard, empty_by_time) {
            log::info!(
                "The text section before the instruction isn't transcribed: {} ms long, \
                 {voice_ms} ms of voice heard, less than {} ms",
                recording.samples.len() * 1000 / crate::piece_cuts::SAMPLE_RATE,
                super::ports::LEAST_VOICE_MS
            );
        }
        // Which box ends the dictation shows only at its end, in the profile
        // in front then: where one may recognize on this computer, there or in
        // the profile it began in, no server hears the text before.
        let waits = !only_here(&settings.selected_model)
            && (stays_while_spoken(&settings) || ports.may_end_here());
        if waits || !heard.is_transcribed() {
            debug!("The text section has no speech or waits for the end; nothing to transcribe");
            // Ends a live stream, so its channel doesn't block the next one.
            ports.cancel_stream();
            if !heard.is_transcribed() {
                ready.store(true, Ordering::Release);
                on_ready();
            }
            return Self {
                recording,
                heard,
                pause_of_own_sound,
                task: None,
                ready,
                discarded,
            };
        }

        let task = {
            let ports = ports.clone();
            let samples = recording.samples.clone();
            let ready = Arc::clone(&ready);
            let discarded = Arc::clone(&discarded);
            crate::runtime::spawn_blocking(move || {
                let started = Instant::now();
                let transcription = ports.transcribe_text_section(samples, &settings);
                debug!(
                    "The text section was transcribed in the background in {:?}",
                    started.elapsed()
                );
                ready.store(true, Ordering::Release);
                if !discarded.load(Ordering::Acquire) {
                    on_ready();
                }
                transcription
            })
        };
        Self {
            recording,
            heard,
            pause_of_own_sound,
            task: Some(task),
            ready,
            discarded,
        }
    }

    /// DanyWhere: no text section at all: a spoken instruction started at
    /// rest records the instruction from its first moment, and nothing
    /// before it is heard ([`HeardBefore::Nothing`](super::ports::HeardBefore)),
    /// so neither the start sound nor a noise beside it can be a dictation.
    pub fn none() -> Self {
        Self {
            recording: Recording {
                samples: Vec::new(),
                input_silent: false,
                speech: false,
                timeline: Default::default(),
            },
            heard: super::ports::HeardBefore::Nothing,
            pause_of_own_sound: false,
            task: None,
            ready: Arc::new(AtomicBool::new(true)),
            discarded: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The text section's audio.
    pub fn recording(&self) -> &Recording {
        &self.recording
    }

    /// DanyWhere: what was heard in it ([`Recording::heard_before_instruction`]).
    pub fn heard(&self) -> super::ports::HeardBefore {
        self.heard
    }

    /// DanyWhere: whether it is a pause only because the app's own start
    /// sound was taken out of the voice the detector heard.
    pub fn pause_of_own_sound(&self) -> bool {
        self.pause_of_own_sound
    }

    /// Whether only the dictation's end has it transcribed, as it says: its
    /// profile's model is a server's, and an end of that profile or of the one
    /// in front at the cut may be recognized here.
    pub fn waits(&self) -> bool {
        self.task.is_none() && self.heard.is_transcribed()
    }

    /// Whether its transcription has finished.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    /// The text section and its transcription, once finished. Dropping the
    /// future throws the result away, as [`discard`](Self::discard) does.
    pub async fn wait(mut self) -> TranscribedSection {
        let transcription = match self.task.take() {
            None => Ok(nothing_heard()),
            Some(task) => task.await.unwrap_or_else(|e| {
                Err(anyhow::anyhow!(
                    "The text section's transcription didn't finish: {e}"
                ))
            }),
        };
        let recording = std::mem::replace(
            &mut self.recording,
            Recording {
                samples: Vec::new(),
                input_silent: false,
                speech: false,
                timeline: Default::default(),
            },
        );
        TranscribedSection {
            recording,
            transcription,
        }
    }

    /// Throws the transcription away without waiting for it (Escape).
    pub fn discard(self) {
        debug!("The text section's transcription is thrown away");
    }
}

impl Drop for TextTranscription {
    fn drop(&mut self) {
        self.discarded.store(true, Ordering::Release);
    }
}

/// Cuts the recording of `binding_id` for a spoken instruction
/// ([`Transcribe::split_recording`]: no sound, no change to the mute, the
/// microphone keeps recording the instruction) and starts transcribing its
/// text section in the background ([`TextTranscription::start`]) with
/// `settings`, the dictation's at the cut. The key counts as pressed at the
/// cut. Returns at once. `None`: no recording of `binding_id` to cut.
pub fn split_dictation<P>(
    ports: &P,
    binding_id: &str,
    settings: AppSettings,
    on_ready: impl FnOnce() + Send + 'static,
) -> Option<TextTranscription>
where
    P: Transcribe + Clone + Send + Sync + 'static,
{
    let pressed_at = Instant::now();
    let text = ports.split_recording(binding_id)?;
    let key = (ports.start_sound(), pressed_at);
    debug!(
        "Recording for binding {binding_id} cut for a spoken instruction: {} samples of text",
        text.samples.len()
    );
    Some(TextTranscription::start(
        ports, text, settings, key, on_ready,
    ))
}

/// Transcribes the instruction section `recording` in a batch run of its
/// own ([`Transcribe::transcribe_instruction`]): never from a live decode,
/// with the dictation's model, language setting, word lists and filler
/// words, its language detected from it when set to automatic; no word list
/// check and no post-processing. A section without audio, or one in which
/// the voice activity detection heard no speech ([`Recording::speech`]),
/// isn't transcribed and is heard as nothing: Whisper makes a sentence up
/// from silence ("Thank you."), and as an instruction the model would
/// follow it. Blocks while the model runs. `settings`: the dictation's.
pub fn transcribe_instruction<P: Transcribe>(
    ports: &P,
    recording: Recording,
    settings: &AppSettings,
    load_end_model: bool,
) -> TranscribedSection {
    let transcription = if recording.samples.is_empty() {
        debug!("The spoken instruction has no audio; nothing to transcribe");
        Ok(nothing_heard())
    } else if !recording.speech {
        debug!("No speech was heard in the spoken instruction; nothing to transcribe");
        Ok(nothing_heard())
    } else {
        ports.transcribe_instruction(recording.samples.clone(), settings, load_end_model)
    };
    TranscribedSection {
        recording,
        transcription,
    }
}

/// Both sections of a dictation with a spoken instruction, transcribed:
/// waits for the text's transcription, then transcribes `instruction`, the
/// section `stop_recording` gave ([`transcribe_instruction`]). The model is
/// one, so the instruction never runs beside the text. `None`: the
/// dictation was cancelled (✕ or Escape) while it waited for the text; the
/// instruction isn't transcribed then.
pub async fn finish_split<P: Transcribe + Session>(
    ports: &P,
    text: TextTranscription,
    instruction: Recording,
    settings: &AppSettings,
    load_end_model: bool,
) -> Option<SplitTranscripts> {
    let text = text.wait().await;
    if ports.cancelled() {
        debug!("Cancelled while the text was transcribed; the instruction isn't");
        return None;
    }
    let instruction = transcribe_instruction(ports, instruction, settings, load_end_model);
    Some(SplitTranscripts { text, instruction })
}

// ---- The instruction of the dictation in progress ------------------------

/// A spoken instruction the recording of a session went on to, until the
/// recording ends ([`take_pending`]) or is thrown away ([`discard_pending`]).
pub struct PendingInstruction {
    /// The recording session it belongs to (`actions::current_recording_session`).
    session: u64,
    /// The start binding of that recording.
    binding_id: String,
    /// The instruction key that was pressed.
    key_id: String,
    /// The overlay showed the live text at the cut; the stream ended with
    /// it, so the end can't tell any more
    /// (`DictationSnapshot::use_streaming_overlay`).
    use_streaming_overlay: bool,
    text: TextTranscription,
    /// DanyWhere: the recording is the instruction from its first moment
    /// ([`begin_from_rest`]): no text section, no cut.
    from_rest: bool,
}

impl PendingInstruction {
    /// Whether the overlay showed the live text at the cut.
    pub fn use_streaming_overlay(&self) -> bool {
        self.use_streaming_overlay
    }

    /// DanyWhere: whether the recording is the instruction from its first
    /// moment ([`begin_from_rest`]).
    pub fn from_rest(&self) -> bool {
        self.from_rest
    }

    /// The part the dictation's end takes (`Dictation::instruction`).
    pub fn into_part(self) -> InstructionPart {
        InstructionPart {
            key_id: self.key_id,
            text: self.text,
            from_rest: self.from_rest,
        }
    }
}

/// DanyWhere: the snapshot a dictation ends with and the spoken instruction
/// it ends with, once its recording stopped (`actions::stop_transcription`):
/// with an instruction after a cut, the snapshot of a spoken instruction
/// ([`DictationSnapshot::with_spoken_instruction`]); with one started at
/// rest ([`begin_from_rest`]), the snapshot of an instruction without a
/// dictation ([`DictationSnapshot::with_instruction_from_rest`]), unless
/// the profile it ends with never post-processes or the exit it took, one a
/// person changed, has no post-processing: then the recording is an
/// ordinary dictation, which carries out that exit's steps
/// ([`DictationSnapshot::as_ordinary_at`]) and sends no text to a language
/// model, and the instruction goes.
pub fn at_the_end(
    snapshot: DictationSnapshot,
    pending: Option<PendingInstruction>,
) -> (DictationSnapshot, Option<PendingInstruction>) {
    match pending {
        Some(pending) if pending.from_rest => {
            let instruction = snapshot.clone().with_instruction_from_rest();
            if instruction.post_process {
                (instruction, Some(pending))
            } else {
                pending.text.discard();
                match snapshot.carried_after_instruction.clone() {
                    // The exit taken, out of the instruction's circle, is
                    // one a person changed and has no post-processing: the
                    // ordinary dictation carries out its steps, and no text
                    // goes to a language model, whatever the entry or the
                    // profile's mode would say.
                    Some(steps) => {
                        log::info!(
                            "The spoken instruction started at rest is an ordinary dictation: \
                             its exit doesn't post-process"
                        );
                        (snapshot.as_ordinary_at(steps), None)
                    }
                    None => {
                        log::info!(
                            "The spoken instruction started at rest is an ordinary dictation: \
                             the profile never post-processes"
                        );
                        (snapshot, None)
                    }
                }
            }
        }
        Some(pending) => {
            let snapshot = snapshot.with_spoken_instruction(pending.use_streaming_overlay);
            (snapshot, Some(pending))
        }
        None => (snapshot, None),
    }
}

/// The spoken instruction of a dictation that ends (`Dictation::instruction`).
pub struct InstructionPart {
    /// The instruction key that was pressed, for the log.
    pub key_id: String,
    /// The text before the cut, transcribed in the background;
    /// [`TextTranscription::none`] for an instruction started at rest.
    pub text: TextTranscription,
    /// DanyWhere: the recording is the instruction from its first moment
    /// ([`begin_from_rest`]).
    pub from_rest: bool,
}

/// Where the instruction of the dictation in progress waits for its end.
/// The app's dictation state owns one (`dictation_state::DictationState`);
/// tests make their own.
pub struct InstructionSlot(Mutex<Option<PendingInstruction>>);

impl InstructionSlot {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn lock(&self) -> MutexGuard<'_, Option<PendingInstruction>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `pending`; one held before is thrown away.
    fn hold(&self, pending: PendingInstruction) {
        if let Some(left) = self.lock().replace(pending) {
            debug!(
                "A spoken instruction of session {} was left; thrown away",
                left.session
            );
            left.text.discard();
        }
    }

    /// The instruction of `session`'s recording of `binding_id`, taken out;
    /// one of another session or recording is thrown away.
    pub fn take(&self, session: u64, binding_id: &str) -> Option<PendingInstruction> {
        let pending = self.lock().take()?;
        if pending.session == session && pending.binding_id == binding_id {
            return Some(pending);
        }
        debug!(
            "The spoken instruction of session {} ({}) isn't the one ending now (session {session}, {binding_id}); thrown away",
            pending.session, pending.binding_id
        );
        pending.text.discard();
        None
    }

    /// Throws the instruction away, if one waits; whether one did.
    pub fn discard(&self) -> bool {
        match self.lock().take() {
            Some(pending) => {
                pending.text.discard();
                true
            }
            None => false,
        }
    }

    /// DanyWhere: the audio of the text before the cut, where an instruction
    /// waits, for the app's end (`dictation_flow::at_exit`): empty for one
    /// started at rest. It goes on waiting.
    pub fn text_audio(&self) -> Option<Vec<f32>> {
        self.lock()
            .as_ref()
            .map(|pending| pending.text.recording().samples.clone())
    }

    /// Whether an instruction of `session` waits.
    pub fn holds(&self, session: u64) -> bool {
        self.lock()
            .as_ref()
            .is_some_and(|pending| pending.session == session)
    }

    /// The instruction key of `session`'s waiting instruction.
    pub fn key_of(&self, session: u64) -> Option<String> {
        self.lock()
            .as_ref()
            .filter(|pending| pending.session == session)
            .map(|pending| pending.key_id.clone())
    }
}

impl Default for InstructionSlot {
    fn default() -> Self {
        Self::new()
    }
}

/// What a cut for a spoken instruction runs with ([`begin`]).
pub struct Cut<'a> {
    /// The recording session (`actions::current_recording_session`).
    pub session: u64,
    /// The start binding of the running recording.
    pub binding_id: &'a str,
    /// The instruction key that was pressed.
    pub key_id: &'a str,
    /// DanyWhere: when it was pressed, by the monotonic clock: the edge's
    /// own moment, before the coordinator got to the cut
    /// (`TranscriptionCoordinator::send_instruction_key`'s `at`).
    pub pressed_at: Instant,
    /// The dictation's settings at the cut, its profile's values over the
    /// stored ones, which its text is transcribed with
    /// ([`TextTranscription::start`]).
    pub settings: AppSettings,
    /// The overlay shows the live text now.
    pub use_streaming_overlay: bool,
    /// DanyWhere: the dictation sends context if it ends now, with the
    /// instruction key's values: its pills show whether earlier dictations
    /// go along (the speech bubble).
    pub sends_context: bool,
    /// DanyWhere: the collected pieces go along if it ends now, with the
    /// instruction key's values: its pill's paperclip
    /// ([`sends_collected_at_the_cut`]).
    pub sends_collected: bool,
}

/// Cuts the running recording for a spoken instruction, as
/// [`split_dictation`] does, and keeps it in `slot` for the recording's end:
/// plays the instruction sound (user, 2026-11-27; after the cut, so it
/// lands in the instruction, not in the text), shows the instruction on the
/// overlay (the tray stays "recording"), and a check mark once the text is
/// transcribed, unless the dictation was cancelled or a newer one owns the
/// overlay by then.
/// `false`: nothing was cut, as when the recording was cut already.
pub fn begin<P>(ports: &P, slot: &InstructionSlot, cut: Cut<'_>) -> bool
where
    P: Transcribe + Report + Session + Clone + Send + Sync + 'static,
{
    if slot.holds(cut.session) {
        debug!("The recording was cut for an instruction already");
        return false;
    }
    let Some(text) = ports.split_recording(cut.binding_id) else {
        debug!(
            "No recording of {} to cut for an instruction",
            cut.binding_id
        );
        return false;
    };
    // DanyWhere: read right after the cut, before the instruction's sound.
    let key = (ports.start_sound(), cut.pressed_at);
    log::info!(
        "The recording goes on to a spoken instruction (key {}): {} samples of text",
        cut.key_id,
        text.samples.len()
    );
    ports.instruction_sound();
    ports.overlay(Overlay::Instruction {
        text_ready: false,
        heard: None,
    });
    // DanyWhere: whether earlier dictations go along now, as the end would
    // send them if the key ended the dictation; the stop decides again.
    ports.sends_context(cut.sends_context);
    ports.collected_context(cut.session, cut.sends_collected.into(), None);
    // An instruction is always post-processed: ➤ says where to.
    ports.text_decided(cut.session, true);
    // An instruction is always post-processed, also when the start planned
    // no post-processing (the mode "only with an instruction key"): a model
    // on this computer loads while the instruction is spoken, not after it.
    ports.warm_up_post_processing();
    // The check mark, unless Escape or a newer dictation came first: a
    // result thrown away may still report (`TextTranscription::discard`).
    let on_ready = {
        let ports = ports.clone();
        move || {
            if !ports.cancelled() && ports.owns_ui() {
                ports.overlay(Overlay::Instruction {
                    text_ready: true,
                    heard: None,
                });
            }
        }
    };
    let text = TextTranscription::start(ports, text, cut.settings, key, on_ready);
    slot.hold(PendingInstruction {
        session: cut.session,
        binding_id: cut.binding_id.to_string(),
        key_id: cut.key_id.to_string(),
        use_streaming_overlay: cut.use_streaming_overlay,
        text,
        from_rest: false,
    });
    true
}

/// DanyWhere: what a spoken instruction started at rest runs with
/// ([`begin_from_rest`]).
pub struct FromRest<'a> {
    /// The recording session (`actions::current_recording_session`).
    pub session: u64,
    /// The binding the recording started under.
    pub binding_id: &'a str,
    /// What the pill shows of the pieces from its start on
    /// ([`goes_from_rest`]).
    pub goes: crate::collected_pill::Goes,
}

/// DanyWhere: the recording that just started under `start.binding_id` is
/// the spoken instruction from its first moment (a workflow's exit at rest
/// that takes A8): nothing is cut and nothing dictated before it, so no
/// text section is transcribed ([`TextTranscription::none`]). The start
/// played its sound and opened the microphone as every start does; the
/// overlay says "Instruction" from now on, its live decode ends (an
/// instruction is transcribed in a run of its own), nothing earlier goes
/// along, and a model on this computer loads while the instruction is
/// spoken. Its end takes it from `slot` as an instruction after a cut is
/// taken ([`take_pending`], [`at_the_end`]). `false`: one waits for this
/// session already.
pub fn begin_from_rest<P>(ports: &P, slot: &InstructionSlot, start: FromRest<'_>) -> bool
where
    P: Transcribe + Report + Session,
{
    if slot.holds(start.session) {
        debug!("The recording is an instruction already");
        return false;
    }
    log::info!(
        "The recording of {} is a spoken instruction from its start",
        start.binding_id
    );
    ports.cancel_stream();
    ports.overlay(Overlay::Instruction {
        text_ready: true,
        heard: None,
    });
    // Earlier dictations never go along with an instruction alone.
    ports.sends_context(false);
    ports.collected_context(start.session, start.goes, None);
    ports.text_decided(start.session, true);
    ports.warm_up_post_processing();
    slot.hold(PendingInstruction {
        session: start.session,
        binding_id: start.binding_id.to_string(),
        key_id: start.binding_id.to_string(),
        use_streaming_overlay: false,
        text: TextTranscription::none(),
        from_rest: true,
    });
    true
}

/// DanyWhere: whether a spoken instruction started at rest in a profile
/// with `values` sends the collected pieces: where it post-processes, as
/// every instruction does unless the profile never does.
pub fn sends_collected_from_rest(values: &ProfileValues) -> bool {
    crate::dictation_snapshot::wants_post_processing(values, true, false)
}

/// DanyWhere: what the pill of a spoken instruction started at rest in a
/// profile with `values` shows of the pieces, by `pieces`, the rule of the
/// exit that starts it (`workflow::decide::pieces_at_instruction_start`):
/// the text pieces as its text rule says, the collected context as its
/// context rule says where [`sends_collected_from_rest`] lets it go.
pub fn goes_from_rest(
    values: &ProfileValues,
    pieces: &crate::workflow::Pieces,
) -> crate::collected_pill::Goes {
    crate::collected_pill::Goes {
        text: pieces.text.along,
        context: pieces.context.along && sends_collected_from_rest(values),
    }
}

/// DanyWhere: what goes along with a dictation of `values`, over the
/// `settings` it runs with, when the instruction key `key_id` it was cut
/// with ends it: while the key is down the end is its
/// (`end_keys::EndChoice::Instruction`), with the workflow's defaults where
/// it says nothing itself, and an instruction post-processes unless the
/// profile never does, so then nothing (`None`).
fn along_at_the_cut(
    settings: &AppSettings,
    values: &ProfileValues,
    key_id: &str,
) -> Option<crate::workflow::ExitValues> {
    if !crate::dictation_snapshot::wants_post_processing(values, true, false) {
        return None;
    }
    let end = crate::instruction_keys::instruction_end(values, key_id)?;
    let defaults = crate::workflow::stored::defaults_for(settings, values);
    Some(
        crate::end_steps::ExitSteps::of_end(&end, values.post_process_mode)
            .values_in(values, &defaults),
    )
}

/// DanyWhere: whether a dictation with `values` sends context when the
/// instruction key `key_id` it was cut with ends it ([`along_at_the_cut`]).
pub fn sends_context_at_the_cut(
    settings: &AppSettings,
    values: &ProfileValues,
    key_id: &str,
) -> bool {
    along_at_the_cut(settings, values, key_id).is_some_and(|along| along.earlier_dictations)
}

/// DanyWhere: whether a dictation with `values` sends the collected pieces
/// when the instruction key `key_id` it was cut with ends it, as
/// [`sends_context_at_the_cut`] says it of context.
pub fn sends_collected_at_the_cut(
    settings: &AppSettings,
    values: &ProfileValues,
    key_id: &str,
) -> bool {
    along_at_the_cut(settings, values, key_id).is_some_and(|along| along.collected_context)
}

/// The waiting instruction of the recording `binding_id` of `session` (the
/// recording session, `actions::current_recording_session`) that ends now,
/// for `actions::stop_transcription`.
pub fn take_pending(
    slot: &InstructionSlot,
    session: u64,
    binding_id: &str,
) -> Option<PendingInstruction> {
    slot.take(session, binding_id)
}

/// Which instruction key the recording in progress went on to its
/// instruction with, if any: the release of that key, held, ends the
/// dictation with its values (strand Z2). `session`: the recording session
/// (`actions::current_recording_session`).
pub fn key_of_pending(slot: &InstructionSlot, session: u64) -> Option<String> {
    slot.key_of(session)
}

/// Throws the waiting instruction away: Escape, or a new recording starts.
pub fn discard_pending(slot: &InstructionSlot) {
    if slot.discard() {
        debug!("The spoken instruction of the dictation was thrown away");
    }
}
