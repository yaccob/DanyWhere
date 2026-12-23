//! DanyWhere: what the end of a dictation needs from the app, as small
//! traits. [`super::finish_dictation`] reaches the app only through them:
//! the app's adapters are in the app module `app_ports::dictation_flow`,
//! tests (`dictation_tests`) put fakes in their place and run a dictation
//! as a whole, without the app.
//!
//! The ports hold no decisions. Each method does one thing the app did
//! inline before (a manager call, an overlay, a sound, a notice), so the
//! flow keeps every decision and the order of what the user sees and hears.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::append_text::AppendKey;

/// DanyWhere: how long the user's hook may run before it is killed and the
/// text goes in as it was (`danywhere_platform::transcription_hook`).
pub const HOOK_LIMIT: Duration = Duration::from_secs(30);

use crate::delivery::{DictationEnd, DictationNotice};
use crate::dictation_context::{
    CapturedApp, ContextQuery, EntryContextOutcome, FrontCapture, WordReplacement,
};
use crate::dictation_flow::in_progress::{DictationInProgress, DictationNote};
use crate::dictation_flow::{RecordingSave, TranscriptionOutcome};
use crate::dictation_key_inserts::ClipboardReason;
use crate::history_entry::HistoryEntry;
use crate::insertion::{InputMethod, PasteOutcome};
use crate::notices::Notice;
use crate::own_keys::FrontWindow;
use crate::post_processing::ProcessedTranscription;
use crate::profile_redo::on_its_way::OnItsWay;
use crate::profile_redo::{ForInsert, MadeWith, Working};
use crate::profiles::ProfileValues;
use crate::settings::AppSettings;
use crate::transcript_text::WordListMatch;
use crate::transcription_coordinator::FlowStep;
use crate::transcription_result::Transcription;

/// A stopped recording.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recording {
    pub samples: Vec<f32>,
    /// The microphone sent only digital silence (muted, or the wrong
    /// default device).
    pub input_silent: bool,
    /// DanyWhere: the voice activity detection heard speech in it, not only
    /// the hangover of speech before a cut (`RecordedSection::speech`). A
    /// spoken instruction without speech isn't transcribed: Whisper makes a
    /// sentence up from silence, and the model would follow it.
    pub speech: bool,
    /// DanyWhere: when how many of its samples were kept, so that a text
    /// piece pressed while it ran finds its place in them
    /// (`piece_cuts`); empty where nothing noted it, and a piece then
    /// goes behind what was spoken.
    pub timeline: crate::piece_cuts::Timeline,
}

/// DanyWhere: the least voice the text section before a spoken
/// instruction's key holds to count as a dictation
/// ([`Recording::heard_before_instruction`]): a key's click or a breath
/// sets the detector off for a few of its frames (16 ms each, the four
/// that set it off counted as voice), a short word ("Ja.", "Danke.") holds
/// 200 ms and more.
pub const LEAST_VOICE_MS: usize = 150;

/// DanyWhere: the least voice left of a section once the app's own sound
/// is taken out for it to count as said: [`LEAST_VOICE_MS`] less one
/// detector frame (16 ms), which the fit takes of a word said into the
/// sound. A quiet "Ja." the detector heard for 160 ms alone kept 144 ms
/// beside the start sound; the start sound alone left at most 128 ms, and
/// that only with a strong echo (2026-12-17).
pub const LEAST_VOICE_BESIDE_OWN_SOUND_MS: usize = LEAST_VOICE_MS - 16;

/// DanyWhere: how far past the app's own sound's end the voice it sets off
/// in the detector may reach: the detector's memory and a room's echo.
/// The sound accounts for at most its own length and this
/// (`danywhere-audio`'s `own_sound::voice_of`).
pub const OWN_SOUND_ECHO_MS: usize = 1_000;

/// DanyWhere: what was heard in the text section before a spoken
/// instruction's key ([`Recording::heard_before_instruction`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeardBefore {
    /// No audio: the key came before anything was kept.
    Nothing,
    /// The voice activity detector heard a voice for less than
    /// [`LEAST_VOICE_MS`] (`voice_ms`), or none: a pause, a click, a
    /// breath. It isn't transcribed: Whisper makes a word up from it, and
    /// the instruction would work on that word. Its audio stays for
    /// History all the same.
    Pause { voice_ms: usize },
    /// The detector heard a voice for [`LEAST_VOICE_MS`] at least.
    Speech,
    /// No detector judged it (voice activity detection off in the
    /// profile): it is transcribed as any recording, since its level alone
    /// can't tell a whisper from a pause.
    NotJudged,
}

impl HeardBefore {
    /// Whether a model hears it.
    pub fn is_transcribed(self) -> bool {
        matches!(self, Self::Speech | Self::NotJudged)
    }

    /// Whether something was said before the key, with `text` what its
    /// transcription gave: never in a pause; elsewhere only where the model
    /// wrote something. Speech the detector heard that gave no word (a
    /// noise beside the start sound, or a text `speech_pace` dropped as
    /// made up) leaves the instruction alone, so it works on the collected
    /// text, the disabled text too (A226).
    pub fn said(self, text: &str) -> bool {
        match self {
            Self::Nothing | Self::Pause { .. } => false,
            Self::Speech | Self::NotJudged => !text.trim().is_empty(),
        }
    }
}

impl Recording {
    /// DanyWhere: what the text section before a spoken instruction's key
    /// holds ([`HeardBefore`]), by the voice the detector heard in it
    /// (`piece_cuts::Timeline`).
    pub fn heard_before_instruction(&self) -> HeardBefore {
        if self.samples.is_empty() {
            return HeardBefore::Nothing;
        }
        let timeline = &self.timeline;
        let judged = timeline.judged_by_detector();
        if !judged && (self.speech || timeline.voiced_samples().is_some()) {
            return HeardBefore::NotJudged;
        }
        let voice_ms = self.voice_ms();
        if voice_ms >= LEAST_VOICE_MS {
            HeardBefore::Speech
        } else {
            HeardBefore::Pause { voice_ms }
        }
    }

    /// DanyWhere: how many milliseconds of it the detector heard a voice in.
    pub(super) fn voice_ms(&self) -> usize {
        let voiced = if self.speech {
            self.timeline.voiced_samples().unwrap_or(0)
        } else {
            0
        };
        voiced * 1000 / crate::piece_cuts::SAMPLE_RATE
    }

    /// DanyWhere: [`heard_before_instruction`](Self::heard_before_instruction)
    /// with `of_sound` milliseconds of its voice the app's own sound
    /// accounts for ([`Transcribe::voice_of_own_sound`]; `None`: nothing
    /// to take out): speech only where the voice left still holds
    /// [`LEAST_VOICE_BESIDE_OWN_SOUND_MS`]. The start sound from the loudspeaker alone held
    /// up to a second of "voice" (2026-12-17), a short word holds 200 ms
    /// and more of its own.
    pub fn heard_beside_own_sound(&self, of_sound: Option<usize>) -> HeardBefore {
        match (self.heard_before_instruction(), of_sound) {
            (HeardBefore::Speech, Some(of_sound)) => {
                let voice_ms = self.voice_ms().saturating_sub(of_sound);
                if voice_ms >= LEAST_VOICE_BESIDE_OWN_SOUND_MS {
                    HeardBefore::Speech
                } else {
                    HeardBefore::Pause { voice_ms }
                }
            }
            (heard, _) => heard,
        }
    }

    /// DanyWhere: whether the app's own sound, `sound_ms` long, could
    /// account for so much of the voice heard in it that less than
    /// [`LEAST_VOICE_BESIDE_OWN_SOUND_MS`] is left: only where a detector
    /// heard a voice, and less of it than the sound with its echo
    /// ([`OWN_SOUND_ECHO_MS`]) and a word. Elsewhere the answer is clear
    /// without looking for the sound.
    pub fn could_be_only_own_sound(&self, sound_ms: usize) -> bool {
        self.speech
            && self.timeline.judged_by_detector()
            && self.voice_ms() < sound_ms + OWN_SOUND_ECHO_MS + LEAST_VOICE_BESIDE_OWN_SOUND_MS
    }

    /// DanyWhere: whether the app's own sound, accounting for `of_sound`
    /// milliseconds of its voice, was all that was heard in it: the sound
    /// accounts for some of it, and less than
    /// [`LEAST_VOICE_BESIDE_OWN_SOUND_MS`] is left
    /// ([`only_own_sound_in_dictation`]).
    pub fn only_own_sound(&self, of_sound: usize) -> bool {
        of_sound > 0 && !self.speech_beside_own_sound(Some(of_sound))
    }

    /// DanyWhere: whether a voice was heard in a spoken instruction's
    /// section ([`speech`](Self::speech)) that isn't the app's own
    /// instruction sound, with `of_sound` as for
    /// [`heard_beside_own_sound`](Self::heard_beside_own_sound): where the
    /// sound accounts for all but less than
    /// [`LEAST_VOICE_BESIDE_OWN_SOUND_MS`], only the
    /// sound was heard, and Whisper would make an instruction up from it.
    /// Without voice activity detection only a level judged it, and the
    /// sound isn't asked about, as a pause isn't
    /// ([`HeardBefore::NotJudged`]).
    pub fn speech_beside_own_sound(&self, of_sound: Option<usize>) -> bool {
        match of_sound {
            Some(of_sound) if self.speech && self.timeline.judged_by_detector() => {
                self.voice_ms().saturating_sub(of_sound) >= LEAST_VOICE_BESIDE_OWN_SOUND_MS
            }
            _ => self.speech,
        }
    }
}

/// DanyWhere: where the app's own sound is looked for in a section, which
/// decides how strictly what is left beside it counts as said
/// ([`Transcribe::voice_of_own_sound`]; `danywhere-audio`'s `own_sound`
/// holds a limit for each).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnSoundPlace {
    /// The text section before a spoken instruction's key, and the
    /// instruction's own section: a word made up there is the more
    /// frequent harm.
    Instruction,
    /// An ordinary dictation, without an instruction's key: a word lost
    /// there would be the whole dictation.
    Dictation,
}

/// DanyWhere: whether an ordinary dictation's `recording` (no
/// instruction's key) held nothing but the app's own start sound: its
/// detector heard a voice, no more than the sound with its echo and a word
/// can hold ([`Recording::could_be_only_own_sound`]), the sound accounts
/// for some of it, and less than [`LEAST_VOICE_BESIDE_OWN_SOUND_MS`] is
/// left. Never without voice activity detection, nor where no sound plays
/// or it wasn't found ([`own_sound_voice`]). Such a dictation is a pause:
/// nothing of it is transcribed, and Whisper makes no word up from the
/// sound.
pub fn only_own_sound_in_dictation<P: Transcribe + ?Sized>(
    ports: &P,
    recording: &Recording,
    settings: &AppSettings,
) -> bool {
    own_sound_voice(
        ports,
        recording,
        crate::sound_type::SoundType::Start,
        OwnSoundPlace::Dictation,
        settings,
    )
    .is_some_and(|of_sound| recording.only_own_sound(of_sound))
}

/// DanyWhere: how many milliseconds of the voice in `recording` the app's
/// own `sound` accounts for ([`Transcribe::voice_of_own_sound`]) at
/// `place`, asked
/// only where the sound could account for nearly all of it
/// ([`Recording::could_be_only_own_sound`]): a section with more voice is
/// speech whatever the sound did, and neither its file is decoded nor the
/// section filtered. `None`: not asked, or nothing to take out.
pub fn own_sound_voice<P: Transcribe + ?Sized>(
    ports: &P,
    recording: &Recording,
    sound: crate::sound_type::SoundType,
    place: OwnSoundPlace,
    settings: &AppSettings,
) -> Option<usize> {
    if !recording.speech || !recording.timeline.judged_by_detector() {
        return None;
    }
    let sound_ms = ports.own_sound_ms(sound, settings)?;
    if !recording.could_be_only_own_sound(sound_ms) {
        return None;
    }
    ports.voice_of_own_sound(&recording.samples, sound, place, settings)
}

/// DanyWhere: how a recording failed before the user ended it, so what it
/// handed over is not all that was said, or nothing at all, though not
/// because nothing was said (review of 2026-12-05, finding 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingFault {
    /// The microphone failed while recording (unplugged, a Bluetooth
    /// headset gone, the device stopped): the audio before it is kept.
    MicrophoneLost,
    /// DanyWhere's own recorder failed while recording (its audio
    /// processing or a sink that stalled, `recorder::fault_of_failure`):
    /// the audio before it is kept.
    RecorderFailed,
    /// The recording couldn't be stopped, or its audio processing failed:
    /// what it took, or its end, is lost.
    StopFailed,
}

/// The recording and its transcription.
pub trait Transcribe {
    /// Stops the recording of `binding_id` and hands over what it took;
    /// `None`: there was no recording to stop.
    fn stop_recording(&self, binding_id: &str) -> Option<Recording>;
    /// DanyWhere: how the recording [`stop_recording`](Self::stop_recording)
    /// handed over last failed; `None`: it ended as asked. Read right after
    /// the stop, as a later recording replaces it.
    fn recording_fault(&self) -> Option<RecordingFault> {
        None
    }
    /// Tears down a live stream, so its channel doesn't leak and block the
    /// next one.
    fn cancel_stream(&self);
    /// DanyWhere: ends the live side of a recording that isn't transcribed
    /// (only the app's own sound was heard in it) as
    /// [`cancel_stream`](Self::cancel_stream) does, and says what a server
    /// got of it while it ran, for its preview or of the pieces sent while
    /// it was spoken, for History's line "Sent"; `None`: nothing reached a
    /// server.
    fn drop_live(&self) -> Option<crate::history_versions::StepServer> {
        self.cancel_stream();
        None
    }
    /// Transcribes `samples` with `settings`, the dictation's: the live
    /// decode's result when it has one, otherwise a batch run.
    /// `load_end_model`: first load the model of the profile the dictation
    /// ends with (`app_profiles::choose_at_end`), the one `settings` select.
    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription>;
    /// DanyWhere: cuts the recording of `binding_id` in two while the
    /// microphone runs, for a spoken instruction
    /// (`AudioRecordingManager::split_recording`): hands over the text
    /// section; `stop_recording` later gives the instruction. No sound, no
    /// change to the mute. `None`: no recording of `binding_id` to cut.
    fn split_recording(&self, binding_id: &str) -> Option<Recording>;
    /// DanyWhere: the start sound of the recording that runs, as the thread
    /// that played it noted it (the recorder's `start_sound`), read at the
    /// cut for an instruction (`after_start_sound`).
    fn start_sound(&self) -> super::after_start_sound::StartSound {
        super::after_start_sound::StartSound::NotPlayed
    }
    /// DanyWhere: how many milliseconds of the voice the recording's own
    /// detector hears in `samples`, a section of this dictation's
    /// recording, the app's own `sound` accounts for, as the dictation's
    /// `settings` play it (its file and pitch): the microphone hears it
    /// from the loudspeaker, and the detector takes a marimba stroke for a
    /// voice (`danywhere-audio`'s `own_sound`). `None`: no such sound plays
    /// (sounds off), its file can't be read, it wasn't heard, or the
    /// detector failed; the detector's word stands then
    /// ([`Recording::heard_beside_own_sound`]). The recording itself stays
    /// as it is. Asked only through [`own_sound_voice`], where
    /// [`own_sound_ms`](Self::own_sound_ms) leaves it open. `place`: where
    /// the section lies, which decides how strictly what is left counts.
    fn voice_of_own_sound(
        &self,
        _samples: &[f32],
        _sound: crate::sound_type::SoundType,
        _place: OwnSoundPlace,
        _settings: &AppSettings,
    ) -> Option<usize> {
        None
    }
    /// DanyWhere: how long, in milliseconds, the app's own `sound` plays
    /// as the dictation's `settings` play it, read without decoding it;
    /// `None` where no such sound plays or its length can't be read, and
    /// the sound is then never looked for.
    fn own_sound_ms(
        &self,
        _sound: crate::sound_type::SoundType,
        _settings: &AppSettings,
    ) -> Option<usize> {
        None
    }
    /// DanyWhere: transcribes the text section of a cut recording as
    /// [`transcribe`](Self::transcribe) does (the live decode's result when
    /// it has one, which ended at the cut), but keeps the model loaded: the
    /// instruction is transcribed with it afterwards. `settings`: the
    /// dictation's at the cut.
    fn transcribe_text_section(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription>;
    /// DanyWhere: transcribes a spoken instruction in a batch run of its
    /// own, never from a live decode: the dictation's model, language
    /// setting, word lists and filler words; a language set to automatic is
    /// detected from the instruction itself. `settings` and
    /// `load_end_model` as for [`transcribe`](Self::transcribe).
    fn transcribe_instruction(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription>;
    /// DanyWhere: transcribes the parts of a recording cut for the text
    /// pieces collected while it ran (`piece_cuts`), in their order,
    /// each in a run of its own and never from the live decode, which ends
    /// unused; `settings` and `load_end_model` as for
    /// [`transcribe`](Self::transcribe). One that fails fails them all.
    /// The model stays loaded afterwards, whatever "Unload Model" says: the
    /// caller lets go of it ([`release_model`](Self::release_model)) once
    /// it is done, after a spoken instruction too. Out of the box each part
    /// is run as a spoken instruction is.
    fn transcribe_parts(
        &self,
        parts: Vec<Vec<f32>>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Vec<Transcription>> {
        self.cancel_stream();
        parts
            .into_iter()
            .enumerate()
            .map(|(index, part)| {
                self.transcribe_instruction(part, settings, load_end_model && index == 0)
            })
            .collect()
    }
    /// DanyWhere: the dictation is done with the speech model (both sections
    /// of a cut recording are transcribed, or one wasn't needed, or the
    /// parts of a recording cut for its text pieces): unloads it
    /// if it unloads right after use, as [`transcribe`](Self::transcribe)
    /// does after a dictation without a cut
    /// (`TranscriptionManager::maybe_unload_immediately`).
    fn release_model(&self);
    /// DanyWhere: why the server in use can't take a dictation with `model`
    /// now, whose files aren't on this computer, as the link and the
    /// sign-in say it at this moment (`server_dictation`): asked when a
    /// transcription failed with `ServerNeededForModel`. `Unknown` when
    /// nothing says why.
    fn why_server_needed(&self, _model: &str) -> crate::server_dictation::ServerNeeded {
        crate::server_dictation::ServerNeeded::Unknown
    }

    /// DanyWhere: whether this computer runs speech models at all
    /// (`speech_here`): where it doesn't, the notice that the server is
    /// needed doesn't advise to download one.
    fn runs_speech_here(&self) -> bool {
        true
    }
}

/// Post-processing.
pub trait PostProcess {
    /// The transcription after post-processing with `settings`, if
    /// `post_process` asks for it, with earlier dictations as `context`
    /// says (`actions::process_transcription_with_settings`). DanyWhere:
    /// `spoken_instruction` is what the speaker said after the instruction
    /// key, for this one dictation; it goes along only when `post_process`
    /// asks for post-processing (`dictation_snapshot::wants_post_processing`:
    /// never in a profile set to "never").
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        spoken_instruction: Option<&str>,
        post_process: bool,
        context: &ContextQuery,
    ) -> impl Future<Output = ProcessedTranscription> + Send;
}

/// The word list check (`word_list_check`).
pub trait CheckWordList {
    /// Which of `candidates` `asker` (the post-processing provider of
    /// `settings`, or the server in use) confirms as meant in the sentence
    /// `text` (`word_list_check::check_by`); an error when it can't be
    /// asked or its answer can't be read, with how far its request got.
    fn check_word_list(
        &self,
        settings: &AppSettings,
        asker: &crate::word_list_check::Asker,
        text: &str,
        candidates: &[WordListMatch],
    ) -> impl Future<Output = Result<Vec<WordListMatch>, crate::word_list_check::CheckFailed>> + Send;

    /// What the server in use post-processes with now, for whom the check
    /// asks (`word_list_check::whom`); `None` without a server or a session
    /// with it.
    fn check_server_offer(&self) -> Option<crate::post_process_place::ServerOffer>;

    /// Whether the person is told that the check failed as `kind` at `now`
    /// (seconds): not again within `word_check_failure::REPEAT_AFTER_SECS`
    /// (`Told::due`). Where nothing keeps that, always.
    fn name_check_failure_due(
        &self,
        _kind: crate::word_check_failure::FailureKind,
        _now: i64,
    ) -> bool {
        true
    }
}

/// History: the dictation is saved there, and its earlier entries go along
/// as context (through [`PostProcess`]).
pub trait History {
    /// Starts saving the recording `samples` as a new recording file next
    /// to History and checking it by reading it back, in the background;
    /// the file's name and the wait for that (`super::recording_saved`).
    /// DanyWhere: the same background task writes `note` beside it first
    /// (`in_progress`), so nothing is written between the recording's end
    /// and its transcription, and a cancel that waits for the save finds
    /// the note there to delete; a note that can't be written only warns.
    fn save_recording(&self, samples: Vec<f32>, note: DictationNote) -> (String, RecordingSave);
    /// DanyWhere: deletes the recording file `file_name` that
    /// [`save_recording`](Self::save_recording) saved, if it is there: its
    /// dictation was cancelled, and no entry names it.
    fn discard_recording(&self, file_name: &str);
    /// DanyWhere: keeps what is known of the dictation, `note`, beside its
    /// recording `file_name` until its entry is saved, so the app ending
    /// before that leaves it for the next start (`in_progress`,
    /// `HistoryManager::keep_note`). A note that can't be written only
    /// warns.
    fn keep_note(&self, file_name: &str, note: &DictationNote);
    /// DanyWhere: [`keep_note`](Self::keep_note) with the dictation's whole
    /// entry ([`DictationNote::unsaved`]), written before the entry goes to
    /// [`for_history`](Self::for_history), and again once its text went in
    /// before it was saved (`super::saving`).
    fn keep_entry(&self, file_name: &str, note: &DictationNote) {
        self.keep_note(file_name, note);
    }
    /// DanyWhere: runs `job`, which stores something in History, on a
    /// thread of its own, after every job handed over before it, and comes
    /// back at once: whatever a job waits for, the dictation's text and the
    /// next dictation don't (`danywhere_storage::save_queue`). Here, for a
    /// History nobody else holds: at once.
    fn for_history(&self, job: Box<dyn FnOnce() + Send>) {
        job();
    }
    /// Saves `entry`, a finished dictation's (`history_entry::of_dictation`),
    /// with the audio of its spoken instruction, if any
    /// (`HistoryManager::save_new_entry`), and gives it back with its
    /// number. Called in a job of [`for_history`](Self::for_history).
    fn save_entry(
        &self,
        entry: HistoryEntry,
        instruction_audio: &[f32],
    ) -> anyhow::Result<HistoryEntry>;
    /// DanyWhere: stores how and where the text of entry `entry_id` went
    /// (`HistoryManager::record_entry_delivered`, V6).
    fn record_entry_delivered(
        &self,
        entry_id: i64,
        delivered: &crate::dictation_record::RecordedDelivery,
    ) -> anyhow::Result<()>;
    /// Stores the entry's window, word replacements and the entries sent
    /// along as context (`None`: none were asked for), and marks those as
    /// sent (`HistoryManager::record_entry_context`).
    fn record_entry_context(
        &self,
        entry_id: i64,
        window: Option<&CapturedApp>,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> anyhow::Result<()>;
    /// DanyWhere: stores what became of the entry's context when it was
    /// post-processed: how many earlier dictations went along and from
    /// where, or why none did; `None`: no context was looked for
    /// (`HistoryManager::record_context_outcome`).
    fn record_context_outcome(
        &self,
        entry_id: i64,
        outcome: Option<&EntryContextOutcome>,
    ) -> anyhow::Result<()>;
    /// DanyWhere: stores the collected context's `pieces` that went along
    /// with the entry's post-processing, in their order
    /// (`HistoryManager::record_entry_pieces`).
    fn record_entry_pieces(
        &self,
        entry_id: i64,
        pieces: &[crate::collected_context::ContextPiece],
    ) -> anyhow::Result<()>;
    /// DanyWhere: stores the text pieces the entry's dictation put in with
    /// what was spoken, beside its transcript
    /// (`HistoryManager::record_entry_text_pieces`).
    fn record_entry_text_pieces(
        &self,
        entry_id: i64,
        pieces: &crate::history_entry::EntryTextPieces,
    ) -> anyhow::Result<()>;
    /// Remembers what a saved dictation was made with, for redoing it for
    /// another profile (`profile_redo::LastDictation::remember`).
    fn remember(&self, made: MadeWith);
    /// DanyWhere: the entry `entry_id` was saved, but its recording couldn't
    /// be saved and checked: History keeps it without one, and deletes what
    /// of the file is there (`HistoryManager::recording_not_saved`).
    fn recording_not_saved(&self, entry_id: i64) -> anyhow::Result<()>;
}

/// DanyWhere: the dictation in progress, between the end of its recording
/// and its History entry (`in_progress`), for History's page.
pub trait InProgress {
    /// `dictation` is in progress now, as far as it says.
    fn show_in_progress(&self, dictation: &DictationInProgress);
    /// The dictation of recording `file_name` is no longer in progress: its
    /// entry was saved (told after it), or it ended without one.
    fn end_in_progress(&self, file_name: &str);
}

/// Getting the text where it goes.
///
/// DanyWhere: how the text is inserted is decided in the flow, by
/// `delivery::insertion` (`deliver_text`): through [`Deliver::input_method`]
/// once its source is added, [`Deliver::paste`] only where DanyWhere may
/// paste, [`Deliver::leave_on_clipboard`] where it may not and the text is
/// to be copied.
pub trait Deliver {
    /// Whether this build offers the "Insert Last Dictation" service
    /// (`delivery::INSERT_SERVICE_AVAILABLE`), so a dictation without
    /// Accessibility can wait for it.
    fn insert_service_available(&self) -> bool;
    /// DanyWhere: the name of the application in front, for History's
    /// record of where a dictation's text went; `None` when the system
    /// doesn't say (Linux).
    fn app_in_front(&self) -> Option<String>;
    /// "Copy Last Transcript" was pressed during dictation `session`: its
    /// text goes on the clipboard instead of being pasted.
    fn copies_instead_of_pasting(&self, session: u64) -> bool;
    /// A call of the "Insert Last Dictation" service waits for this text.
    fn call_waiting(&self) -> bool;
    /// Redoes `dictation` for the profile of the application in front, when
    /// it differs from the dictation's, showing on the overlay what runs;
    /// reads the settings as they are now, for that profile. `None`: insert
    /// as it is. DanyWhere: its entry may still be on its way into History
    /// (`profile_redo::on_its_way`): what the redo makes is stored after it,
    /// through [`History::for_history`].
    fn redo_for_app_in_front(
        &self,
        dictation: &OnItsWay,
        show: &dyn Fn(Working),
    ) -> Option<ForInsert>;
    /// The user's transcription hook (`danywhere_platform::transcription_hook::apply`).
    fn apply_hook(&self, text: String) -> impl Future<Output = String> + Send;
    /// Pastes `text` and `append_text` into the application in front, with
    /// the profile `values` of the dictation it belongs to and their paste
    /// method; then sends the "Append" value's key presses, and copies the
    /// text if those values say so.
    fn paste(
        &self,
        text: String,
        values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, crate::insertion::InsertError>;
    /// DanyWhere: pastes only what an end appends, its text and then its
    /// key presses, after the dictation's text went in on its own (a freer
    /// order of the end's steps, `by_steps`).
    /// The key presses go only into `window`, the place
    /// [`Deliver::key_window`] named before the dictation's text went in;
    /// this default leaves the place to the paste.
    fn paste_append(
        &self,
        values: Option<ProfileValues>,
        append_text: &str,
        window: Option<FrontWindow>,
    ) -> Result<PasteOutcome, crate::insertion::InsertError> {
        let _ = window;
        self.paste(String::new(), values, append_text)
    }
    /// DanyWhere: the keys typed while this dictation ran, held by the
    /// keyboard library ("Forward typed keys", `typed_keys`); `None` where
    /// nothing holds them.
    fn typed_keys(&self) -> Option<Arc<dyn crate::typed_keys::TypedKeys>> {
        None
    }
    /// Puts a dictation's text, its "Append" text included, on the
    /// clipboard without pasting it (`clipboard::leave_on_clipboard`).
    fn leave_on_clipboard(&self, text: &str) -> Result<(), String>;
    /// DanyWhere: tells the collection how a dictation that took the
    /// pieces `used` ended (`context_collection::listing::pieces_over`):
    /// what the exit's rule makes of them, or given back; and the window
    /// and the menu bar of what changed.
    fn text_pieces_over(
        &self,
        used: &crate::context_collection::listing::PiecesUsed<'_>,
        outcome: crate::context_collection::Outcome,
    );
    /// Hands `text` to a waiting service call; whether one took it.
    fn deliver_to_waiting_call(&self, text: &str) -> bool;
    /// DanyWhere: History's instruction field waits for this dictation's
    /// text (`field_dictation`): it goes there as heard, and nowhere else.
    fn field_waiting(&self) -> bool;
    /// Hands the waiting field the dictation's text; `None`: nothing came.
    fn deliver_to_field(&self, text: Option<String>);
    /// Puts `text` on the clipboard if "Copy Last Transcript" asked for it
    /// during `session`, or the app in front missed the dictation shortcut;
    /// says why when it did.
    fn put_on_clipboard_if_requested(&self, session: u64, text: &str) -> Option<ClipboardReason>;
    /// DanyWhere's input method (`input_method::current`): whether its
    /// source is added, holding that source for the dictation
    /// (`delivery::InputSourceHold`) and inserting through it.
    fn input_method(&self) -> Arc<dyn InputMethod>;
    /// The place a text is about to go into, for the "Append" value's key
    /// presses after it (`own_keys_out::front_window`).
    fn key_window(&self) -> Option<FrontWindow>;
    /// DanyWhere: the application in front and whether a text field has the
    /// focus there, for the log's line before a text goes in
    /// (`insertion_place`, `danywhere_platform::insertion_place::now`).
    fn insertion_place(&self) -> crate::insertion_place::InsertionPlace;
    /// Sends `keys`, the "Append" value's key presses, after the text was
    /// inserted through the input method into `window`, the place
    /// [`Deliver::key_window`] named before it (`clipboard::press_keys`).
    fn press_keys(&self, keys: Vec<AppendKey>, window: Option<FrontWindow>) -> Result<(), String>;
    /// DanyWhere: the turn the steps of a dictation's end run in, one per
    /// app (`end_run::DeliveryTurn`), so two dictations' steps never mix;
    /// `None`: no turn, each dictation's steps run as they come.
    fn delivery_turn(&self) -> Option<&crate::end_run::DeliveryTurn> {
        None
    }
    /// DanyWhere: the name of the application in front if DanyWhere's input
    /// method can insert into it only after it restarts once
    /// (`input_method::app_to_restart`); removes that application's input
    /// source cache if it lacks the source. Asked when inserting through the
    /// input method found no link or no text field and the text then waits
    /// for the "Insert Last Dictation" service.
    fn app_to_restart_for_input_method(&self) -> Option<String>;
}

/// What the overlay shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Overlay {
    /// Transcribing or post-processing: the live overlay's working state
    /// while `streaming`, else the small pill.
    Working {
        working: Working,
        streaming: bool,
    },
    Hide,
    /// DanyWhere: the live overlay's text is complete: the recognition's
    /// final text went to it (`live_text_end`). Sent only for a dictation
    /// with the live overlay and a text that isn't empty; the overlay's end
    /// after the dictation lets it stay a moment.
    TextComplete,
    /// DanyWhere: the recording went on to a spoken instruction
    /// (`app_ports::dictation_flow::begin_instruction`): the pill says "Instruction" while
    /// the waveform goes on; `text_ready`: the text's transcription has
    /// finished (a check mark); `heard`: the instruction as heard, once it
    /// is (the line under the live overlay's text).
    Instruction {
        text_ready: bool,
        heard: Option<String>,
    },
    /// After a dictation: where the text waits when it was not pasted, and
    /// for how long; `None`: nothing (`delivery::overlay_after_dictation`).
    AfterDictation(Option<(DictationNotice, Duration)>),
    /// The text went on the clipboard (`app_dictation_keys::show_on_clipboard_notice`).
    OnClipboard(ClipboardReason),
}

/// What the user sees and hears.
pub trait Report {
    fn overlay(&self, overlay: Overlay);
    /// Unmutes the output muted while recording, then plays the stop sound.
    fn stop_sound(&self);
    /// DanyWhere: plays the instruction sound, without waiting for it: an
    /// instruction key cut the recording (`instruction::begin`). The
    /// microphone runs on, so it lands at the start of the instruction, as
    /// the start sound at the start of a recording; the mute while
    /// recording is lifted for it and put back after it, unless the
    /// recording ended meanwhile.
    fn instruction_sound(&self);
    /// Whether the dictation sends context, for the log and the pills
    /// (`send_context::decide_at_stop`).
    fn sends_context(&self, sends: bool);
    /// DanyWhere: whether the collected pieces go along with the dictation
    /// of recording session `session`, each kind apart, for its pill's
    /// page and paperclip, and what
    /// it took once its recording ended (`taken`; `None` at the cut for a
    /// spoken instruction, where it records on): `collected_pill`.
    fn collected_context(
        &self,
        session: u64,
        goes: crate::collected_pill::Goes,
        taken: Option<crate::context_collection::Tallies>,
    );
    /// DanyWhere: whether the dictation of recording session `session` is
    /// post-processed, as its end or the cut for a spoken instruction
    /// decided it, for the overlay's ➤ (`server_sign::told`,
    /// `SignTold::decide_text`).
    fn text_decided(&self, session: u64, post_process: bool);
    /// DanyWhere: the transcript of the dictation of recording session
    /// `session` is in, written as `written` says (what the transcription
    /// says a server had to do with it), and showed whether the check of
    /// its names asks somebody (`asks`): the overlay's cloud is the
    /// transcript's from now on, and ➤ for the check goes where nobody is
    /// asked (`SignTold::decide_name_check`).
    fn name_check_decided(
        &self,
        session: u64,
        asks: bool,
        written: Option<&crate::history_versions::StepServer>,
    );
    /// DanyWhere: the flow or the paste thread of the dictation of
    /// recording session `session` holds its run on the overlay's board of
    /// signs until [`Self::sign_let_go`]; once neither holds it, its signs
    /// are over (`SignTold::hold`).
    fn sign_held(&self, session: u64);
    /// DanyWhere: lets go of what [`Self::sign_held`] held
    /// (`SignTold::release`).
    fn sign_let_go(&self, session: u64);
    /// The one sound that ends a dictation, if any
    /// (`app_delivery::play_sound_after_dictation`).
    fn sound_after_dictation(&self, end: DictationEnd);
    /// The dictation's text is in the application in front (the input
    /// method or a waiting service call inserted it): now, and only now,
    /// macOS may be asked whether DanyWhere may read that application's
    /// window title (`window_capture::ask_pending_consent`), so its dialog
    /// never takes the focus before the text is there.
    fn after_text_inserted(&self);
    /// DanyWhere: a dictation said that post-processing isn't set up: from
    /// now on one that asks only through its end's box doesn't say it again
    /// (`not_set_up_notice`, `AppSettings::not_set_up_told`).
    fn not_set_up_told(&self);
    /// A dictation notice, in place of the overlay.
    fn raise(&self, notice: Notice);
    /// A dictation notice, leaving the overlay to a newer session.
    fn raise_without_overlay(&self, notice: Notice);
    /// The dictation succeeded: its earlier notice ends.
    fn clear_notice(&self);
    /// The dictation finished (`TranscriptionCompleteEvent`).
    fn complete(&self, outcome: TranscriptionOutcome, sample_count: usize, stop_time: Instant);
}

/// The dictation's session.
pub trait Session {
    /// Escape was pressed since the recording ended.
    fn cancelled(&self) -> bool;
    /// No newer dictation has taken the overlay and tray since.
    fn owns_ui(&self) -> bool;
    /// Starts capturing the window the dictation ends in, in the background
    /// (`window_capture::begin_capture`).
    fn begin_window_capture(&self, settings: &AppSettings);
    /// What that capture gave, once it is done: the app with its window,
    /// that the app is one the settings exclude from context, or nothing
    /// (`window_capture::take_capture`).
    fn take_window(&self) -> FrontCapture;
    /// Runs `run` off the async runtime, on a thread of its own. The ports
    /// it uses there carry the dictation's settings, so its sounds and
    /// notices follow the dictation's profile.
    fn spawn_paste(&self, run: Box<dyn FnOnce() + Send>) -> std::io::Result<()>;
    /// The dictation is done with the transcription pipeline: its profile
    /// ends, the model may unload, the coordinator may start the next one.
    fn finished(&self);
    /// DanyWhere: the flow went on to `step`; the coordinator publishes it
    /// (`TranscriptionCoordinator::flow_step`).
    fn step(&self, step: FlowStep);
    /// DanyWhere: a step of the work of the dictation of recording session
    /// `session` begins now that may take `limit` at most by its own limits
    /// (the word lists' check, the post-processing, the user's hook, the
    /// insertion): "Forward typed keys" holds what was typed that long, for
    /// that dictation alone, also where its paste thread tells it while
    /// the next dictation runs (`typed_keys::Keeper::on_step`). Nothing by
    /// default.
    fn work_step(&self, _session: u64, _limit: std::time::Duration) {}
    /// DanyWhere: the text goes to the paste thread now; `inserted` follows
    /// once that thread ends, however (`TranscriptionCoordinator::inserting`).
    fn inserting(&self);
    fn inserted(&self);
    /// The dictation post-processes now, whatever its start planned (a
    /// spoken instruction): a post-processing model on this computer starts
    /// loading while the instruction is spoken (`model_warmup`).
    fn warm_up_post_processing(&self);
}

/// Everything the end of a dictation needs, as one bound.
pub trait DictationPorts:
    Transcribe
    + PostProcess
    + CheckWordList
    + History
    + InProgress
    + Deliver
    + Report
    + Session
    + Clone
    + Send
    + Sync
    + 'static
{
}

impl<T> DictationPorts for T where
    T: Transcribe
        + PostProcess
        + CheckWordList
        + History
        + InProgress
        + Deliver
        + Report
        + Session
        + Clone
        + Send
        + Sync
        + 'static
{
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece_cuts::{Timeline, SAMPLE_RATE};

    /// A detector's frame: 16 ms.
    const FRAME: usize = 256;

    /// A text section of `frames` frames, of which the detector heard a
    /// voice in `voiced`; `by_level`: no detector, a level judged it.
    fn section(frames: usize, voiced: std::ops::Range<usize>, by_level: bool) -> Recording {
        let mut timeline = Timeline::default();
        for frame in 0..frames {
            let kept = frame * FRAME..(frame + 1) * FRAME;
            let voice = voiced.contains(&frame);
            if by_level {
                timeline.note_kept_by_level(kept, voice);
            } else {
                timeline.note_kept(kept, voice);
            }
        }
        Recording {
            samples: vec![0.1; frames * FRAME],
            input_silent: false,
            speech: !voiced.is_empty(),
            timeline,
        }
    }

    #[test]
    fn a_click_or_a_breath_before_the_instruction_is_a_pause() {
        // 1.3 s with the 4 frames a click sets the detector off with.
        assert_eq!(
            section(81, 40..44, false).heard_before_instruction(),
            HeardBefore::Pause { voice_ms: 64 }
        );
        assert_eq!(
            section(81, 0..0, false).heard_before_instruction(),
            HeardBefore::Pause { voice_ms: 0 }
        );
        assert_eq!(
            Recording::default().heard_before_instruction(),
            HeardBefore::Nothing
        );
    }

    /// "Ja." holds 200 ms, "Danke." more: both are a dictation, also a word
    /// right at the start; the edge is [`LEAST_VOICE_MS`] to the sample.
    #[test]
    fn a_short_word_before_the_instruction_is_speech() {
        assert_eq!(
            section(81, 30..43, false).heard_before_instruction(),
            HeardBefore::Speech
        );
        assert_eq!(
            section(81, 0..13, false).heard_before_instruction(),
            HeardBefore::Speech,
            "in the first 300 ms"
        );
        let edge = LEAST_VOICE_MS * SAMPLE_RATE / 1000;
        for (voiced, heard) in [
            (edge, HeardBefore::Speech),
            (edge - 1, HeardBefore::Pause { voice_ms: 149 }),
        ] {
            let mut timeline = Timeline::default();
            timeline.note_kept(0..voiced, true);
            timeline.note_kept(voiced..SAMPLE_RATE, false);
            let recording = Recording {
                samples: vec![0.1; SAMPLE_RATE],
                input_silent: false,
                speech: true,
                timeline,
            };
            assert_eq!(recording.heard_before_instruction(), heard, "{voiced}");
        }
    }

    /// Without voice activity detection only a level judged the section:
    /// a whisper or a quiet microphone stays below it, so the section is
    /// transcribed as any recording, however little "voice" it holds.
    #[test]
    fn without_a_detector_the_section_is_transcribed_as_before() {
        let heard = section(81, 0..0, true).heard_before_instruction();
        assert_eq!(heard, HeardBefore::NotJudged);
        assert!(heard.is_transcribed());
        assert!(!heard.said(""), "the model wrote nothing");
        assert!(heard.said("Ja."));
    }

    /// The start sound from the loudspeaker held 640 ms of "voice": where
    /// it accounts for all of it, or all but less than a word, it is a
    /// pause; what is left of a word said into it stays speech, to the
    /// millisecond of [`LEAST_VOICE_BESIDE_OWN_SOUND_MS`]. Without a sound to take out
    /// (`None`), the detector's word stands.
    #[test]
    fn the_own_sound_taken_out_leaves_a_pause_or_the_word_said_into_it() {
        let sound = section(81, 20..60, false);
        assert_eq!(sound.heard_before_instruction(), HeardBefore::Speech);
        for (of_sound, heard) in [
            (Some(640), HeardBefore::Pause { voice_ms: 0 }),
            (Some(700), HeardBefore::Pause { voice_ms: 0 }),
            (Some(507), HeardBefore::Pause { voice_ms: 133 }),
            // A word said into the sound loses a frame's voice to the fit.
            (Some(506), HeardBefore::Speech),
            (Some(491), HeardBefore::Speech),
            (Some(0), HeardBefore::Speech),
            (None, HeardBefore::Speech),
        ] {
            assert_eq!(
                sound.heard_beside_own_sound(of_sound),
                heard,
                "{of_sound:?}"
            );
        }
        // A pause stays one, and a section no detector judged isn't asked.
        let click = section(81, 40..44, false);
        assert_eq!(
            click.heard_beside_own_sound(Some(0)),
            HeardBefore::Pause { voice_ms: 64 }
        );
        let unjudged = section(81, 0..0, true);
        assert_eq!(
            unjudged.heard_beside_own_sound(Some(1_000)),
            HeardBefore::NotJudged
        );
    }

    /// The sound, 520 ms with its 1000 ms of echo, can account for a
    /// section's voice only up to 1653 ms, less a word: from there on the
    /// section is speech whatever the sound did, and it isn't looked for.
    /// Nothing heard, or no detector, isn't looked for either.
    #[test]
    fn only_a_voice_the_sound_could_hold_is_looked_at() {
        // 103 frames of 16 ms: 1648 ms; 104: 1664 ms.
        assert!(section(300, 103..206, false).could_be_only_own_sound(520));
        assert!(!section(300, 103..207, false).could_be_only_own_sound(520));
        assert!(section(300, 103..207, false).could_be_only_own_sound(600));
        assert!(!section(81, 0..0, false).could_be_only_own_sound(520));
        assert!(!section(81, 20..40, true).could_be_only_own_sound(520));
    }

    /// The instruction's section with only its sound in it holds no
    /// instruction; one said into the sound does.
    #[test]
    fn the_instruction_sound_alone_is_no_speech() {
        let sound = section(81, 20..60, false);
        assert!(sound.speech_beside_own_sound(None));
        assert!(!sound.speech_beside_own_sound(Some(640)));
        assert!(!sound.speech_beside_own_sound(Some(507)));
        assert!(sound.speech_beside_own_sound(Some(506)));
        let nothing = section(81, 0..0, false);
        assert!(!nothing.speech_beside_own_sound(None));
        assert!(!nothing.speech_beside_own_sound(Some(0)));
    }

    /// Something counts as said before the key only where the model wrote
    /// a text of it: speech the detector heard that gave no word, or whose
    /// made-up text was dropped (`speech_pace`), leaves the instruction as
    /// alone as a pause does, so it works on the collected text (A226); a
    /// pause never counts, whatever the model would make of it.
    #[test]
    fn what_counts_as_said_before_the_key() {
        assert!(!HeardBefore::Speech.said(""));
        assert!(!HeardBefore::Speech.said(" \n "));
        assert!(HeardBefore::Speech.said("Ja."));
        assert!(!HeardBefore::Pause { voice_ms: 64 }.said("Ja."));
        assert!(!HeardBefore::Nothing.said(""));
        assert!(!HeardBefore::Pause { voice_ms: 0 }.is_transcribed());
        assert!(!HeardBefore::Nothing.is_transcribed());
        assert!(HeardBefore::Speech.is_transcribed());
    }
}
