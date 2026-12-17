use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};

use handy_recorder::{AudioChunk, Sink};

use crate::audio_toolkit::{
    audio::AudioVisualiser,
    constants,
    vad::{VadFrame, VoiceActivityDetector},
};

// DanyWhere: where a recording is cut for a text piece.
use danywhere_core::piece_cuts::Timeline;

// DanyWhere: where the platform lost audio before the recorder got it.
use super::arrival_gaps::{ArrivalGap, Arrivals};

/// DanyWhere: now, in milliseconds since the Unix epoch, as a text piece's
/// press is noted.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

// DanyWhere: how frames are filtered for one recording, a value of the core
// since the dictation ports were cleaned (`decode_policy`).
use danywhere_core::decode_policy::VadPolicy;

/// A single VAD engine plus the two hangover-tail lengths its smoothing wrapper
/// should use. The offline and streaming policies are never active
/// concurrently, so one detector is reconfigured per recording rather than
/// kept as two resident engines.
pub struct CaptureVad {
    detector: Box<dyn VoiceActivityDetector>,
    offline_hangover_frames: usize,
    streaming_hangover_frames: usize,
}

impl CaptureVad {
    pub fn new(
        detector: Box<dyn VoiceActivityDetector>,
        offline_hangover_frames: usize,
        streaming_hangover_frames: usize,
    ) -> Self {
        assert!(
            detector.frame_samples() > 0,
            "VAD frame size must be non-zero"
        );
        Self {
            detector,
            offline_hangover_frames,
            streaming_hangover_frames,
        }
    }

    /// Samples per detector frame; the recorder delivers chunks of this size.
    pub fn frame_samples(&self) -> usize {
        self.detector.frame_samples()
    }

    /// Post-speech hangover tail (in detector frames) for the given policy.
    /// `Disabled` never reaches the detector, so it maps to the offline value.
    fn hangover_for(&self, policy: VadPolicy) -> usize {
        match policy {
            VadPolicy::Streaming => self.streaming_hangover_frames,
            VadPolicy::Offline | VadPolicy::Disabled => self.offline_hangover_frames,
        }
    }
}

/// Receives spectrum levels for the recording overlay.
pub type LevelCallback = Arc<dyn Fn(Vec<f32>) + Send + Sync + 'static>;
/// Receives each 16 kHz mono frame that passes the recording's VAD policy, in
/// order. Used to feed live streaming transcription as audio arrives.
pub type AudioFrameCallback = Arc<dyn Fn(&[f32]) + Send + Sync + 'static>;

/// What a finished recording hands back.
pub struct CapturedAudio {
    /// 16 kHz mono samples that passed the VAD policy.
    pub samples: Vec<f32>,
    /// Every sample received (pre-VAD) was exactly zero, e.g. a muted mic.
    /// False when no audio arrived at all.
    pub input_silent: bool,
    /// DanyWhere: the detector heard a voice in it (in its last section,
    /// after a cut): see [`SplitSection::heard_speech`].
    pub heard_speech: bool,
    /// DanyWhere: when how much of it was kept (its last section's).
    pub timeline: Timeline,
    /// DanyWhere: where audio of the whole recording, both sections after
    /// a cut, is missing because it arrived that much later for good
    /// (`arrival_gaps`), by the audio received before it, before voice
    /// activity detection left anything out.
    pub arrival_gaps: Vec<ArrivalGap>,
    /// DanyWhere: how much audio the recording received, before voice
    /// activity detection left anything out.
    pub received: std::time::Duration,
    /// The detector the recording borrowed, for the next one.
    pub vad: CaptureVad,
}

/// DanyWhere: the first section of a recording cut in two while the
/// microphone runs ([`RecordingSections::split`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SplitSection {
    /// 16 kHz mono samples that passed the VAD policy before the cut.
    pub samples: Vec<f32>,
    /// Every sample of the section (pre-VAD) was exactly zero; false when no
    /// audio arrived in it.
    pub input_silent: bool,
    /// The detector heard a voice in one of the frames it kept in this
    /// section: frames kept only as the hangover of speech before the cut
    /// don't count (`VoiceActivityDetector::last_frame_voiced`). Without VAD,
    /// any sound counts.
    pub heard_speech: bool,
    /// DanyWhere: when how many of its samples were kept, so that a text
    /// piece's press finds its place in them (`piece_cuts`).
    pub timeline: Timeline,
}

/// What a sink kept of the section it records into now.
#[derive(Default)]
struct Section {
    /// 16 kHz mono samples that passed the VAD policy.
    samples: Vec<f32>,
    /// A chunk arrived in this section.
    got_audio: bool,
    /// One of its chunks was not exact digital silence.
    heard_sound: bool,
    /// DanyWhere: see [`SplitSection::heard_speech`].
    heard_speech: bool,
    /// DanyWhere: see [`SplitSection::timeline`].
    timeline: Timeline,
}

impl Section {
    /// Every sample received was exactly zero, e.g. a muted mic. False when
    /// no audio arrived at all.
    fn input_silent(&self) -> bool {
        self.got_audio && !self.heard_sound
    }

    /// DanyWhere: notes, as the section ends, that all its samples were
    /// kept by now: a mark is noted before each frame, so the last frame's
    /// samples would otherwise count only from the next frame on.
    fn close_timeline(&mut self) {
        if !self.timeline.is_empty() {
            self.timeline.note(now_ms(), self.samples.len());
        }
    }
}

#[derive(Default)]
struct Sections {
    current: Section,
    /// The first section was handed over: frames go into the second, and
    /// no longer to the live feed.
    split: bool,
    /// The sink finished; nothing is cut any more.
    finished: bool,
}

/// DanyWhere: the audio a recording's sink has kept, shared with whoever may
/// cut the recording in two while the microphone runs (the spoken
/// instruction). The sink adds each frame it keeps under the same lock that
/// a cut takes, so a frame lands in exactly one section, and its live feed
/// ends with the first. Clones share it.
#[derive(Clone, Default)]
pub struct RecordingSections(Arc<Mutex<Sections>>);

impl RecordingSections {
    fn lock(&self) -> MutexGuard<'_, Sections> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the first section at the next frame boundary: hands over what
    /// the sink kept so far; from here on its frames go into the second
    /// section, which `finish` hands back, and no longer to the live feed.
    /// `None` after a cut or once the recording finished.
    pub fn split(&self) -> Option<SplitSection> {
        let mut sections = self.lock();
        if sections.split || sections.finished {
            return None;
        }
        sections.split = true;
        let mut first = std::mem::take(&mut sections.current);
        // DanyWhere: all it kept by now, so that a press after its last
        // frame stands behind all of it (`piece_cuts`).
        first.close_timeline();
        Some(SplitSection {
            input_silent: first.input_silent(),
            heard_speech: first.heard_speech,
            samples: first.samples,
            timeline: first.timeline,
        })
    }

    /// The section recorded into now, for the sink's `finish`; nothing is
    /// cut afterwards.
    fn finish(&self) -> Section {
        let mut sections = self.lock();
        sections.finished = true;
        let mut last = std::mem::take(&mut sections.current);
        last.close_timeline();
        last
    }
}

/// One recording's consumer of 16 kHz mono audio from handy-recorder. Runs on
/// the recorder's delivery thread, never the real-time audio thread, so it
/// can run VAD inline. Chunks are exactly one VAD frame long.
pub struct CaptureSink {
    vad: CaptureVad,
    policy: VadPolicy,
    visualizer: AudioVisualiser,
    on_levels: LevelCallback,
    on_audio: AudioFrameCallback,
    /// Signalled on the first chunk: the device is delivering audio. Silence
    /// counts; readiness is not speech.
    ready: Option<mpsc::Sender<()>>,
    /// DanyWhere: what it kept, in the section it records into now.
    sections: RecordingSections,
    /// DanyWhere: when each chunk came, for the audio the platform lost.
    arrivals: Arrivals,
    /// DanyWhere: how many frames the detector heard since its reset.
    frames_heard: usize,
}

/// Spectrum window at 16 kHz: 32 ms, near the overlay's ~30 Hz refresh.
const VISUALIZER_WINDOW: usize = 512;
const VISUALIZER_BUCKETS: usize = 16;

impl CaptureSink {
    /// A sink for one recording. Resets the detector and applies the policy's
    /// hangover tail, so no state carries over from the previous recording.
    pub fn new(
        mut vad: CaptureVad,
        policy: VadPolicy,
        on_levels: LevelCallback,
        on_audio: AudioFrameCallback,
        ready: mpsc::Sender<()>,
    ) -> Self {
        if policy != VadPolicy::Disabled {
            let hangover = vad.hangover_for(policy);
            vad.detector.set_hangover_frames(hangover);
            vad.detector.reset();
        }
        Self {
            vad,
            policy,
            visualizer: AudioVisualiser::new(
                constants::WHISPER_SAMPLE_RATE,
                VISUALIZER_WINDOW,
                VISUALIZER_BUCKETS,
                400.0,
                4000.0,
            ),
            on_levels,
            on_audio,
            ready: Some(ready),
            sections: RecordingSections::default(),
            arrivals: Arrivals::default(),
            frames_heard: 0,
        }
    }

    /// DanyWhere: the handle that cuts this recording in two.
    pub fn sections(&self) -> RecordingSections {
        self.sections.clone()
    }

    /// The detector, from a sink that never recorded (its start failed).
    pub fn into_vad(self) -> CaptureVad {
        self.vad
    }

    /// Hands back the recording and the detector. Logs what VAD still held
    /// back when the recording stopped.
    pub fn finish(self) -> CapturedAudio {
        // Diagnostic for audio still withheld when capture stopped; it is not
        // conclusive in either direction.
        if self.policy != VadPolicy::Disabled {
            if let Some(report) = self.vad.detector.tail_report() {
                log::debug!(
                    "VAD at stop: withheld tail {} frames (~{}ms, {} voiced), in_speech={}, onset_counter={}, hangover_counter={}",
                    report.withheld_frames,
                    report.withheld_frames * self.vad.frame_samples() * 1000
                        / constants::WHISPER_SAMPLE_RATE as usize,
                    report.withheld_voiced_frames,
                    report.in_speech,
                    report.onset_counter,
                    report.hangover_counter
                );
            }
        }
        // DanyWhere: the section recorded into last, the second after a cut.
        let section = self.sections.finish();
        CapturedAudio {
            input_silent: section.input_silent(),
            heard_speech: section.heard_speech,
            samples: section.samples,
            timeline: section.timeline,
            arrival_gaps: self.arrivals.gaps(),
            received: self.arrivals.received(),
            vad: self.vad,
        }
    }

    /// Keeps `frame` in `section` and feeds it to the live stream, unless
    /// the first section was cut off (`live` is then `None`).
    fn emit(section: &mut Section, live: Option<&AudioFrameCallback>, frame: &[f32]) {
        section.samples.extend_from_slice(frame);
        if let Some(on_audio) = live {
            on_audio(frame);
        }
    }
}

impl Sink for CaptureSink {
    fn process_chunk(&mut self, chunk: AudioChunk<'_>) {
        if let Some(ready) = self.ready.take() {
            let _ = ready.send(());
        }
        // DanyWhere: the moment first, before anything this chunk costs.
        self.arrivals.note(
            std::time::Instant::now(),
            chunk.valid_frames,
            chunk.sample_rate,
        );

        // Mono by construction: the recorder mixes down or picks one channel.
        let real = &chunk.samples[..chunk.valid_frames];
        if let Some(levels) = self.visualizer.feed(real) {
            (self.on_levels)(levels);
        }

        // DanyWhere: under the lock a cut takes, so this chunk belongs to
        // one section, whole (`RecordingSections::split`).
        let mut sections = self.sections.lock();
        let Sections { current, split, .. } = &mut *sections;
        // DanyWhere: what was kept before this chunk, by the moment it came,
        // for the place of a text piece's press (`piece_cuts`).
        let kept_before = current.samples.len();
        current.timeline.note(now_ms(), kept_before);
        current.got_audio = true;
        if !current.heard_sound && !chunk.is_digital_silence() {
            current.heard_sound = true;
        }
        let live = (!*split).then_some(&self.on_audio);

        if self.policy == VadPolicy::Disabled {
            // DanyWhere: without a detector, any sound counts as speech.
            current.heard_speech |= current.heard_sound;
            Self::emit(current, live, real);
            // Nobody judged it: a voice by its level, as the cut asks where
            // nothing was noted, not every noise of the room.
            let kept = kept_before..current.samples.len();
            let voiced =
                danywhere_core::piece_cuts::as_loud_as_a_voice(&current.samples[kept.clone()]);
            current.timeline.note_kept_by_level(kept, voiced);
            return;
        }

        // The detector needs whole frames, so the final chunk goes in with its
        // zero padding; at most one frame of silence reaches the recording.
        // DanyWhere: its state goes on across a cut, so the two sections
        // hold what one recording would.
        // DanyWhere: this frame's place in the detector's stream.
        let frame_index = self.frames_heard;
        self.frames_heard += 1;
        let voiced = match self.vad.detector.push_frame(chunk.samples) {
            Ok(VadFrame::Speech(frame)) => {
                Self::emit(current, live, frame);
                None
            }
            Ok(VadFrame::Noise) => Some(false),
            // A frame the detector couldn't judge is kept, as speech.
            Err(_) => {
                Self::emit(current, live, chunk.samples);
                Some(true)
            }
        };
        // DanyWhere: whether a voice was heard in this frame, not only the
        // hangover of the speech before (`SplitSection::heard_speech`): for
        // the section, and for the samples it kept of it, so that a part
        // of a recording cut for a text piece counts as heard by its voice
        // alone (`piece_cuts::Timeline::voice_in`).
        let voiced_now = match voiced {
            Some(voiced) => voiced,
            None => self.vad.detector.last_frame_voiced().unwrap_or(true),
        };
        current.heard_speech |= voiced_now;
        // Where the voice sets in, the detector hands back its prefill
        // with it: only the frames that set it off count as voice, the
        // pause before them stays one.
        let kept = kept_before..current.samples.len();
        let frame = chunk.samples.len().max(1);
        let onset = crate::audio_toolkit::vad::frames_for_duration_ms(
            crate::audio_toolkit::vad::VAD_ONSET_MS,
            frame,
        ) * frame;
        let voice_from = kept.end.saturating_sub(onset.max(frame)).max(kept.start);
        // Of the prefill, the frames the detector heard before it could
        // judge any (its warm-up) count by their level, as without a
        // detector, but only where the first frame it judged was already
        // voice: else a short word right at the start, which only the
        // prefill holds, would count as a pause, while a click in the
        // warm-up followed by silence would count as a word. (The start
        // sound reaches the microphone only at the warm-up's end, 210 to
        // 250 ms in, and the detector takes it for a voice for longer:
        // the flow asks `own_sound` about it.)
        // The prefill's frames end with this one, one after the other.
        let onset_first = (frame_index + 1).checked_sub((kept.end - voice_from).div_ceil(frame));
        let unjudged =
            if onset_first.is_some_and(|first| first <= self.vad.detector.unjudged_frames()) {
                self.vad.detector.unjudged_frames()
            } else {
                0
            };
        let mut from = kept.start;
        while from < voice_from {
            let to = (from + frame).min(voice_from);
            let back = (kept.end - from).div_ceil(frame);
            let index = (frame_index + 1).checked_sub(back);
            let voiced = index.is_some_and(|index| index < unjudged)
                && danywhere_core::piece_cuts::as_loud_as_a_voice(&current.samples[from..to]);
            current.timeline.note_kept(from..to, voiced);
            from = to;
        }
        current.timeline.note_kept(voice_from..kept.end, voiced_now);
    }
}

#[cfg(test)]
mod tests;
