use super::{AudioFrameCallback, CaptureSink, CaptureVad, LevelCallback, SplitSection};
use crate::audio_toolkit::vad::{VadFrame, VoiceActivityDetector};
use danywhere_core::decode_policy::VadPolicy;
use handy_recorder::{AudioChunk, Sink};
use std::sync::{mpsc, Arc, Mutex};

/// Keeps frames whose first sample is non-zero, and records how the sink
/// configured it.
#[derive(Default)]
struct ScriptedVad {
    frame_samples: usize,
    hangover: Arc<Mutex<Option<usize>>>,
    resets: Arc<Mutex<usize>>,
    last_voiced: bool,
    /// What the frame a voice sets in with hands back before it: the
    /// detector's prefill.
    prefill: Vec<f32>,
}

/// DanyWhere: a frame starting with this is the one a voice sets in with,
/// handed back with [`PREFILL`] samples of near silence before it.
const ONSET: f32 = 7.0;
const PREFILL: usize = 3_000;

/// DanyWhere: a frame starting with this is kept as the hangover after
/// speech, without a voice of its own.
const HANGOVER: f32 = 9.0;

impl VoiceActivityDetector for ScriptedVad {
    fn push_frame<'a>(&'a mut self, frame: &'a [f32]) -> anyhow::Result<VadFrame<'a>> {
        self.last_voiced = frame[0] != 0.0 && frame[0] != HANGOVER;
        if frame[0] == ONSET {
            self.prefill = vec![0.000_1; PREFILL];
            self.prefill.extend_from_slice(frame);
            return Ok(VadFrame::Speech(&self.prefill));
        }
        Ok(if frame[0] != 0.0 {
            VadFrame::Speech(frame)
        } else {
            VadFrame::Noise
        })
    }

    fn last_frame_voiced(&self) -> Option<bool> {
        Some(self.last_voiced)
    }

    fn frame_samples(&self) -> usize {
        self.frame_samples
    }

    fn set_hangover_frames(&mut self, frames: usize) {
        *self.hangover.lock().unwrap() = Some(frames);
    }

    fn reset(&mut self) {
        *self.resets.lock().unwrap() += 1;
    }
}

const FRAME: usize = 4;

struct Harness {
    sink: CaptureSink,
    ready: mpsc::Receiver<()>,
    fed: Arc<Mutex<Vec<f32>>>,
    hangover: Arc<Mutex<Option<usize>>>,
    resets: Arc<Mutex<usize>>,
}

fn harness(policy: VadPolicy) -> Harness {
    let vad = ScriptedVad {
        frame_samples: FRAME,
        ..Default::default()
    };
    let hangover = Arc::clone(&vad.hangover);
    let resets = Arc::clone(&vad.resets);
    let fed = Arc::new(Mutex::new(Vec::new()));
    let on_audio: AudioFrameCallback = {
        let fed = Arc::clone(&fed);
        Arc::new(move |frame: &[f32]| fed.lock().unwrap().extend_from_slice(frame))
    };
    let on_levels: LevelCallback = Arc::new(|_| {});
    let (ready_tx, ready) = mpsc::channel();
    let sink = CaptureSink::new(
        CaptureVad::new(Box::new(vad), 10, 20),
        policy,
        on_levels,
        on_audio,
        ready_tx,
    );
    Harness {
        sink,
        ready,
        fed,
        hangover,
        resets,
    }
}

fn chunk(samples: &[f32], valid_frames: usize) -> AudioChunk<'_> {
    AudioChunk {
        samples,
        sample_rate: 16_000,
        channels: 1,
        valid_frames,
    }
}

#[test]
fn readiness_fires_once_on_the_first_chunk() {
    let mut h = harness(VadPolicy::Disabled);
    assert!(h.ready.try_recv().is_err());

    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));

    assert!(h.ready.try_recv().is_ok());
    // The sender is gone after the first chunk, so a second signal can't come.
    assert_eq!(h.ready.try_recv(), Err(mpsc::TryRecvError::Disconnected));
}

#[test]
fn readiness_waiter_wakes_when_a_recording_ends_without_audio() {
    let h = harness(VadPolicy::Offline);
    let _ = h.sink.finish();
    assert!(h.ready.recv().is_err());
}

#[test]
fn disabled_vad_keeps_every_real_sample_and_drops_padding() {
    let mut h = harness(VadPolicy::Disabled);
    h.sink.process_chunk(chunk(&[1.0, 0.0, 2.0, 0.0], FRAME));
    // Final chunk: one real frame, three of zero padding.
    h.sink.process_chunk(chunk(&[3.0, 0.0, 0.0, 0.0], 1));

    let expected = vec![1.0, 0.0, 2.0, 0.0, 3.0];
    assert_eq!(*h.fed.lock().unwrap(), expected);
    assert_eq!(h.sink.finish().samples, expected);
    assert_eq!(
        *h.resets.lock().unwrap(),
        0,
        "a disabled policy leaves VAD alone"
    );
}

#[test]
fn a_recording_of_only_zeros_is_silent_input() {
    let mut h = harness(VadPolicy::Offline);
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    assert!(h.sink.finish().input_silent);
}

#[test]
fn a_recording_stopped_before_any_audio_is_not_silent_input() {
    // A quick tap that ends before the device delivers its first chunk says
    // nothing about the microphone.
    let h = harness(VadPolicy::Offline);
    assert!(!h.sink.finish().input_silent);
}

#[test]
fn sound_counts_even_when_vad_drops_it() {
    let mut h = harness(VadPolicy::Offline);
    // Noise to the detector (its first sample is zero), but not silence.
    h.sink.process_chunk(chunk(&[0.0, 0.01, 0.0, 0.0], FRAME));
    let captured = h.sink.finish();
    assert!(captured.samples.is_empty());
    assert!(!captured.input_silent);
}

#[test]
fn vad_keeps_speech_frames_only() {
    let mut h = harness(VadPolicy::Offline);
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));

    let expected = [[1.0; FRAME], [2.0; FRAME]].concat();
    assert_eq!(*h.fed.lock().unwrap(), expected);
    assert_eq!(h.sink.finish().samples, expected);
}

#[test]
fn each_recording_resets_the_detector_with_its_policys_hangover() {
    let offline = harness(VadPolicy::Offline);
    assert_eq!(*offline.hangover.lock().unwrap(), Some(10));
    assert_eq!(*offline.resets.lock().unwrap(), 1);

    let streaming = harness(VadPolicy::Streaming);
    assert_eq!(*streaming.hangover.lock().unwrap(), Some(20));
    assert_eq!(*streaming.resets.lock().unwrap(), 1);
}

#[test]
fn finish_returns_the_detector_for_the_next_recording() {
    let h = harness(VadPolicy::Offline);
    let captured = h.sink.finish();
    assert_eq!(captured.vad.frame_samples(), FRAME);
    assert_eq!(captured.vad.hangover_for(VadPolicy::Streaming), 20);
}

// DanyWhere: cutting a recording in two while the microphone runs
// (`RecordingSections`), for the spoken instruction.

#[test]
fn a_split_hands_over_the_first_section_and_the_finish_the_second() {
    let mut h = harness(VadPolicy::Disabled);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[1.0, 2.0, 3.0, 4.0], FRAME));
    h.sink.process_chunk(chunk(&[5.0, 6.0, 7.0, 8.0], FRAME));

    let first = sections.split().expect("the recording is cut");
    assert_eq!(first.samples, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    assert!(!first.input_silent);

    h.sink.process_chunk(chunk(&[9.0, 10.0, 11.0, 12.0], FRAME));
    h.sink.process_chunk(chunk(&[13.0, 0.0, 0.0, 0.0], 1));
    assert_eq!(h.sink.finish().samples, [9.0, 10.0, 11.0, 12.0, 13.0]);
}

#[test]
fn after_a_split_the_live_feed_gets_nothing_more() {
    let mut h = harness(VadPolicy::Offline);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    let first = sections.split().expect("the recording is cut");
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));

    assert_eq!(first.samples, [1.0; FRAME]);
    assert_eq!(
        *h.fed.lock().unwrap(),
        first.samples,
        "the live stream had exactly the first section"
    );
    assert_eq!(h.sink.finish().samples, [2.0; FRAME]);
}

#[test]
fn each_section_says_whether_its_own_input_was_silent() {
    let mut h = harness(VadPolicy::Offline);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    let first = sections.split().expect("the recording is cut");
    assert!(first.input_silent, "the first section had only zeros");
    h.sink.process_chunk(chunk(&[0.0, 0.01, 0.0, 0.0], FRAME));
    assert!(
        !h.sink.finish().input_silent,
        "the second section had sound"
    );

    let mut h = harness(VadPolicy::Offline);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    assert!(!sections.split().expect("the recording is cut").input_silent);
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    assert!(
        h.sink.finish().input_silent,
        "the second section had only zeros"
    );
}

#[test]
fn a_split_before_any_audio_is_empty_and_not_silent() {
    let mut h = harness(VadPolicy::Disabled);
    let sections = h.sink.sections();
    let first = sections.split().expect("the recording is cut");
    assert_eq!(
        first,
        SplitSection {
            samples: Vec::new(),
            input_silent: false,
            heard_speech: false,
            timeline: Default::default(),
        }
    );
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    assert_eq!(h.sink.finish().samples, [1.0; FRAME]);
}

#[test]
fn a_recording_is_cut_only_once_and_not_after_it_finished() {
    let mut h = harness(VadPolicy::Disabled);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    assert!(sections.split().is_some());
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));
    assert_eq!(sections.split(), None, "a second cut gives nothing");
    assert_eq!(h.sink.finish().samples, [2.0; FRAME]);

    let mut h = harness(VadPolicy::Disabled);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    assert_eq!(h.sink.finish().samples, [1.0; FRAME]);
    assert_eq!(sections.split(), None, "a finished recording isn't cut");
}

// DanyWhere: whether a section of a cut recording heard speech, so an
// instruction section without any isn't transcribed (Whisper makes a
// sentence up from silence).

#[test]
fn a_section_with_only_the_hangover_of_the_speech_before_the_cut_heard_none() {
    let mut h = harness(VadPolicy::Offline);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    let first = sections.split().expect("the recording is cut");
    assert!(first.heard_speech, "the text was spoken");
    h.sink.process_chunk(chunk(&[HANGOVER; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    let second = h.sink.finish();
    assert_eq!(second.samples, [HANGOVER; FRAME], "the hangover is kept");
    assert!(!second.heard_speech, "but no voice was heard after the cut");
}

#[test]
fn a_section_with_a_voice_heard_speech() {
    let mut h = harness(VadPolicy::Offline);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    let first = sections.split().expect("the recording is cut");
    assert!(!first.heard_speech, "nothing was said before the cut");
    h.sink.process_chunk(chunk(&[HANGOVER; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[HANGOVER; FRAME], FRAME));
    assert!(h.sink.finish().heard_speech);
}

#[test]
fn without_vad_a_section_heard_speech_when_it_had_sound() {
    let mut h = harness(VadPolicy::Disabled);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    assert!(
        !sections.split().expect("cut").heard_speech,
        "digital silence"
    );
    h.sink.process_chunk(chunk(&[0.0, 0.01, 0.0, 0.0], FRAME));
    assert!(
        h.sink.finish().heard_speech,
        "it can't tell, so sound counts"
    );
}

#[test]
fn a_recording_never_cut_finishes_as_before() {
    let mut h = harness(VadPolicy::Disabled);
    let _sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));
    let both = [[1.0; FRAME], [2.0; FRAME]].concat();
    assert_eq!(*h.fed.lock().unwrap(), both);
    assert_eq!(h.sink.finish().samples, both);
}

// DanyWhere: where a text piece's press lies in the samples kept, which
// leave out what the detector didn't keep (`piece_cuts`).

#[test]
fn the_timeline_says_how_many_samples_were_kept_by_each_moment_pauses_left_out() {
    let mut h = harness(VadPolicy::Offline);
    let before = super::now_ms();
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    // Three frames the detector leaves out: the place doesn't move on.
    for _ in 0..3 {
        h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    }
    // The clock counts milliseconds: the press lies between two of them.
    std::thread::sleep(std::time::Duration::from_millis(3));
    let in_the_pause = super::now_ms();
    std::thread::sleep(std::time::Duration::from_millis(3));
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[3.0; FRAME], FRAME));
    let captured = h.sink.finish();
    assert_eq!(captured.samples.len(), 3 * FRAME);
    assert_eq!(captured.timeline.place_at(before - 1), 0);
    // A press in the pause: right after the first frame, whatever the time.
    assert_eq!(captured.timeline.place_at(in_the_pause), FRAME);
    assert!(captured.timeline.place_at(super::now_ms()) >= 2 * FRAME);
}

#[test]
fn after_a_cut_the_second_section_has_a_timeline_of_its_own() {
    let mut h = harness(VadPolicy::Disabled);
    let sections = h.sink.sections();
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    let first = sections.split().expect("the recording is cut");
    // A press after its last frame stands behind all of it.
    assert_eq!(first.timeline.place_at(super::now_ms()), 2 * FRAME);
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));
    let second = h.sink.finish();
    assert_eq!(second.timeline.place_at(super::now_ms()), FRAME);
}

#[test]
fn a_press_after_the_last_frame_stands_behind_all_the_recording_kept() {
    let mut h = harness(VadPolicy::Offline);
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));
    std::thread::sleep(std::time::Duration::from_millis(2));
    let captured = h.sink.finish();
    assert_eq!(captured.timeline.place_at(super::now_ms()), 2 * FRAME);
}

#[test]
fn the_timeline_says_which_samples_a_voice_was_heard_in_not_the_hangover() {
    let mut h = harness(VadPolicy::Offline);
    // Voice, the hangover after it, a frame left out, voice again.
    h.sink.process_chunk(chunk(&[1.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[HANGOVER; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[2.0; FRAME], FRAME));
    let captured = h.sink.finish();
    assert_eq!(captured.samples.len(), 3 * FRAME);
    let heard: Vec<bool> = (0..3)
        .map(|frame| {
            captured
                .timeline
                .voice_in(&captured.samples, frame * FRAME..(frame + 1) * FRAME)
        })
        .collect();
    assert_eq!(heard, [true, false, true]);
    // Without a detector any sound is a voice, digital silence none.
    let mut h = harness(VadPolicy::Disabled);
    h.sink.process_chunk(chunk(&[0.0; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[0.5; FRAME], FRAME));
    let captured = h.sink.finish();
    let heard: Vec<bool> = (0..2)
        .map(|frame| {
            captured
                .timeline
                .voice_in(&captured.samples, frame * FRAME..(frame + 1) * FRAME)
        })
        .collect();
    assert_eq!(heard, [false, true]);
}

#[test]
fn where_a_voice_sets_in_only_the_frames_that_set_it_off_count_as_voice_not_the_prefill() {
    let mut h = harness(VadPolicy::Offline);
    let mut frame = [1.0; FRAME];
    frame[0] = ONSET;
    h.sink.process_chunk(chunk(&frame, FRAME));
    let captured = h.sink.finish();
    let len = captured.samples.len();
    assert_eq!(len, PREFILL + FRAME);
    let onset = crate::audio_toolkit::vad::frames_for_duration_ms(
        crate::audio_toolkit::vad::VAD_ONSET_MS,
        FRAME,
    ) * FRAME;
    let voice = |range| captured.timeline.voice_in(&captured.samples, range);
    assert!(!voice(0..len - onset), "the prefill before the onset");
    assert!(voice(len - onset..len));
}

#[test]
fn without_a_detector_only_a_sound_as_loud_as_a_voice_counts_as_one() {
    let mut h = harness(VadPolicy::Disabled);
    h.sink.process_chunk(chunk(&[0.001; FRAME], FRAME));
    h.sink.process_chunk(chunk(&[0.5; FRAME], FRAME));
    let captured = h.sink.finish();
    let voice = |range| captured.timeline.voice_in(&captured.samples, range);
    assert!(!voice(0..FRAME), "room noise");
    assert!(voice(FRAME..2 * FRAME));
}

/// DanyWhere: a detector that calls its first `unjudged` frames noise,
/// whatever they hold, as Earshot does during its warm-up, and then a frame
/// that begins above 0.1 a voice; a voice sets in at once and hands back
/// every frame not handed back before as its prefill.
struct WarmingVad {
    unjudged: usize,
    heard: usize,
    buffered: Vec<f32>,
    out: Vec<f32>,
    last_voiced: bool,
    in_voice: bool,
}

impl VoiceActivityDetector for WarmingVad {
    fn push_frame<'a>(&'a mut self, frame: &'a [f32]) -> anyhow::Result<VadFrame<'a>> {
        let judged = self.heard >= self.unjudged;
        self.heard += 1;
        self.last_voiced = judged && frame[0] > 0.1;
        if !self.last_voiced {
            self.in_voice = false;
            self.buffered.extend_from_slice(frame);
            return Ok(VadFrame::Noise);
        }
        if self.in_voice {
            return Ok(VadFrame::Speech(frame));
        }
        self.in_voice = true;
        self.out = std::mem::take(&mut self.buffered);
        self.out.extend_from_slice(frame);
        Ok(VadFrame::Speech(&self.out))
    }

    fn last_frame_voiced(&self) -> Option<bool> {
        Some(self.last_voiced)
    }

    fn unjudged_frames(&self) -> usize {
        self.unjudged
    }

    fn frame_samples(&self) -> usize {
        EARSHOT_FRAME
    }
}

const EARSHOT_FRAME: usize = 256;

/// A sink of Earshot's frame size with a detector that judges no frame
/// before its `unjudged`-th.
fn warming_sink(unjudged: usize) -> CaptureSink {
    let vad = WarmingVad {
        unjudged,
        heard: 0,
        buffered: Vec::new(),
        out: Vec::new(),
        last_voiced: false,
        in_voice: false,
    };
    let (ready_tx, _ready) = mpsc::channel();
    CaptureSink::new(
        CaptureVad::new(Box::new(vad), 10, 20),
        VadPolicy::Offline,
        Arc::new(|_| {}),
        Arc::new(|_: &[f32]| {}),
        ready_tx,
    )
}

/// Feeds one frame of `level` per entry.
fn feed(sink: &mut CaptureSink, levels: &[f32]) {
    for level in levels {
        let frame = [*level; EARSHOT_FRAME];
        sink.process_chunk(chunk(&frame, EARSHOT_FRAME));
    }
}

/// DanyWhere: a short word right at the recording's start ("Ja.") falls
/// into the frames the detector hears before it can judge any, and reaches
/// the recording only as the prefill of the voice it then hears: those
/// frames count as voice by their level, so the word isn't taken for a
/// pause before an instruction (`HeardBefore`).
#[test]
fn a_word_in_the_frames_before_the_detector_judges_counts_as_voice_by_its_level() {
    let mut sink = warming_sink(15);
    // 2 quiet frames, a word of 5 frames (80 ms), 8 quiet frames: all
    // before the detector judges; then a voice for 6 frames.
    let mut levels = vec![0.000_1; 2];
    levels.extend([0.5; 5]);
    levels.extend([0.000_1; 8]);
    levels.extend([0.5; 6]);
    feed(&mut sink, &levels);
    let captured = sink.finish();
    assert_eq!(captured.samples.len(), levels.len() * EARSHOT_FRAME);
    let frames =
        |range: std::ops::Range<usize>| range.start * EARSHOT_FRAME..range.end * EARSHOT_FRAME;
    let voice = |range| captured.timeline.voice_in(&captured.samples, frames(range));
    assert!(voice(2..7), "the word in the warm-up");
    assert!(!voice(0..2), "the quiet before it");
    assert!(!voice(7..11), "the quiet after it, before the onset");
    assert!(captured.timeline.judged_by_detector());
    // The word's 5 frames, the 4 of the onset and the 5 voiced after it.
    assert_eq!(captured.timeline.voiced_samples(), Some(14 * EARSHOT_FRAME));
}

/// DanyWhere: a loud sound in the warm-up (a key's click) followed by
/// silence, which the detector judges as such before it hears a voice,
/// counts as no voice: the warm-up counts by its level only where its
/// first judged frame is already voice. (The start sound reaches the
/// microphone only at the warm-up's end and lasts beyond it: `own_sound`.)
#[test]
fn a_loud_sound_in_the_warm_up_and_then_silence_is_a_pause() {
    let mut sink = warming_sink(15);
    // 7 quiet frames, a sound of 3 frames, 10 quiet ones (five of them
    // judged, more than the onset's four), then a voice for 6 frames.
    let mut levels = vec![0.000_1; 7];
    levels.extend([0.5; 3]);
    levels.extend([0.000_1; 10]);
    levels.extend([0.5; 6]);
    feed(&mut sink, &levels);
    let captured = sink.finish();
    let frames =
        |range: std::ops::Range<usize>| range.start * EARSHOT_FRAME..range.end * EARSHOT_FRAME;
    assert!(
        !captured.timeline.voice_in(&captured.samples, frames(0..16)),
        "the sound before the silence"
    );
    // The 4 frames of the onset and the 5 voiced after it.
    assert_eq!(captured.timeline.voiced_samples(), Some(9 * EARSHOT_FRAME));
}

/// DanyWhere: once the detector judges, a loud frame it called noise
/// counts as none in the prefill: only the warm-up is judged by its level.
#[test]
fn a_loud_frame_the_detector_judged_as_noise_counts_as_none() {
    let mut sink = warming_sink(2);
    // Two unjudged quiet frames, 4 loud ones judged as noise (they begin
    // below 0.1), 6 quiet ones, a voice of 6 frames.
    let mut levels = vec![0.000_1; 2];
    levels.extend([-0.5; 4]);
    levels.extend([0.000_1; 6]);
    levels.extend([0.5; 6]);
    feed(&mut sink, &levels);
    let captured = sink.finish();
    let frames =
        |range: std::ops::Range<usize>| range.start * EARSHOT_FRAME..range.end * EARSHOT_FRAME;
    assert!(!captured.timeline.voice_in(&captured.samples, frames(2..6)));
    // The 4 frames of the onset and the 5 voiced after it.
    assert_eq!(captured.timeline.voiced_samples(), Some(9 * EARSHOT_FRAME));
}

/// DanyWhere: without a detector the timeline says nobody judged a voice,
/// only a level (`Timeline::judged_by_detector`), so a section before an
/// instruction is transcribed as any recording.
#[test]
fn without_a_detector_the_timeline_says_it_was_judged_by_level() {
    let mut h = harness(VadPolicy::Disabled);
    h.sink.process_chunk(chunk(&[0.5; FRAME], FRAME));
    assert!(!h.sink.finish().timeline.judged_by_detector());
    let mut h = harness(VadPolicy::Offline);
    h.sink.process_chunk(chunk(&[0.5; FRAME], FRAME));
    assert!(h.sink.finish().timeline.judged_by_detector());
}
