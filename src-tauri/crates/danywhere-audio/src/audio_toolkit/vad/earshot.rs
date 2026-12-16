use anyhow::Result;

use super::{check_whole_frames, SegmentThresholds, SpeechScorer, VadFrame, VoiceActivityDetector};

pub const EARSHOT_FRAME_SAMPLES: usize = 256;

/// How many frames of a fresh stream Earshot hears before it judges them:
/// 256 ms. A fresh detector starts from digital silence, so in a loud room
/// the first frames of noise sound like a voice setting in, and a recording
/// kept the noise before the first word (M2 of 2026-12-07: about 1 s in 16
/// of 26 recordings at 10 dB SNR). Having heard the room first, it judges
/// that noise as noise; 8 frames left 1 of the 26, 16 left none
/// (`qa/2026-12-10_2150_auftrag-earshot-statt-silero.md` in the sidecar).
pub const EARSHOT_WARM_UP_FRAMES: usize = 16;

type Frame = [f32; EARSHOT_FRAME_SAMPLES];

/// Pure-Rust Earshot VAD adapter.
///
/// Earshot expects exactly 16 ms of mono 16 kHz audio per prediction. The
/// recorder uses `frame_samples()` to configure its resampler accordingly.
///
/// A fresh stream is warmed up: the detector first hears its first
/// [`EARSHOT_WARM_UP_FRAMES`] frames, then judges them again from the
/// start and carries on from there. `push_frame` therefore answers `Noise`
/// for the frames before the last of them and judges from that one on; a
/// recording's pre-roll (450 ms) still holds them when speech is found.
pub struct EarshotVad {
    engine: Box<earshot::Detector>,
    threshold: f32,
    /// The frames of a fresh stream heard so far, until the warm-up; `None`
    /// once the detector has heard them.
    warm_up: Option<Vec<Frame>>,
}

impl EarshotVad {
    pub fn new(threshold: f32) -> Result<Self> {
        if !(0.0..=1.0).contains(&threshold) {
            anyhow::bail!("threshold must be between 0.0 and 1.0");
        }

        Ok(Self {
            // Construct directly on the heap: Detector keeps roughly 8 KiB of
            // model state and scratch buffers.
            engine: earshot::Detector::default_boxed(),
            threshold,
            warm_up: Some(Vec::with_capacity(EARSHOT_WARM_UP_FRAMES)),
        })
    }
}

impl EarshotVad {
    /// `frame` as Earshot takes it: checked, and clamped to [-1, 1].
    fn prepare(frame: &[f32]) -> Result<Frame> {
        let Ok(frame) = <&Frame>::try_from(frame) else {
            anyhow::bail!(
                "expected {EARSHOT_FRAME_SAMPLES} samples, got {}",
                frame.len()
            );
        };
        if frame.iter().any(|sample| !sample.is_finite()) {
            anyhow::bail!("Earshot VAD input contained a non-finite sample");
        }

        // cpal produces normalized f32 samples, but resampling a full-scale
        // signal can ring slightly outside [-1, 1]. Earshot documents that
        // range as a precondition and asserts it in debug builds, so clamp only
        // the prediction input while preserving the original audio on output.
        Ok(frame.map(|sample| sample.clamp(-1.0, 1.0)))
    }

    /// Hears the warm-up's frames, then judges them from the start: their
    /// speech scores.
    fn warm_up(&mut self, frames: &[Frame]) -> Vec<f32> {
        for frame in frames {
            self.engine.predict_f32(frame);
        }
        self.warm_up = None;
        frames
            .iter()
            .map(|frame| self.engine.predict_f32(frame))
            .collect()
    }

    /// The speech score of `frame`, or `None` while the warm-up still
    /// gathers frames.
    fn score_frame(&mut self, frame: &[f32]) -> Result<Option<f32>> {
        let frame = Self::prepare(frame)?;
        let Some(heard) = self.warm_up.as_mut() else {
            return Ok(Some(self.engine.predict_f32(&frame)));
        };
        heard.push(frame);
        if heard.len() < EARSHOT_WARM_UP_FRAMES {
            return Ok(None);
        }
        let heard = std::mem::take(heard);
        Ok(self.warm_up(&heard).last().copied())
    }
}

impl VoiceActivityDetector for EarshotVad {
    fn push_frame<'a>(&'a mut self, frame: &'a [f32]) -> Result<VadFrame<'a>> {
        match self.score_frame(frame)? {
            Some(score) if score >= self.threshold => Ok(VadFrame::Speech(frame)),
            _ => Ok(VadFrame::Noise),
        }
    }

    fn frame_samples(&self) -> usize {
        EARSHOT_FRAME_SAMPLES
    }

    /// The warm-up's frames before the last, which it judges.
    fn unjudged_frames(&self) -> usize {
        EARSHOT_WARM_UP_FRAMES - 1
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.warm_up = Some(Vec::with_capacity(EARSHOT_WARM_UP_FRAMES));
    }
}

impl SpeechScorer for EarshotVad {
    /// A fresh stream's first call warms up on its own first frames (on all
    /// of them, if it brings fewer than [`EARSHOT_WARM_UP_FRAMES`]): scored
    /// in pieces, a clip scores as in one go when its first piece holds the
    /// warm-up, as the chunker's always does.
    fn score(&mut self, frames: &[f32]) -> Result<Vec<f32>> {
        check_whole_frames(frames, EARSHOT_FRAME_SAMPLES)?;
        let frames = frames
            .chunks(EARSHOT_FRAME_SAMPLES)
            .map(Self::prepare)
            .collect::<Result<Vec<_>>>()?;
        let mut scores = Vec::with_capacity(frames.len());
        let mut rest = &frames[..];
        if let Some(mut heard) = self.warm_up.take() {
            let take = (EARSHOT_WARM_UP_FRAMES - heard.len()).min(rest.len());
            heard.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            scores = self.warm_up(&heard);
            // Frames that `push_frame` held back before were not scored for
            // this call's caller.
            scores.drain(..heard.len() - take);
        }
        scores.extend(rest.iter().map(|frame| self.engine.predict_f32(frame)));
        Ok(scores)
    }

    fn segment_thresholds(&self) -> SegmentThresholds {
        SegmentThresholds::EARSHOT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_frame_size() {
        let mut vad = EarshotVad::new(0.5).unwrap();
        assert!(vad.push_frame(&[0.0; EARSHOT_FRAME_SAMPLES - 1]).is_err());
    }

    #[test]
    fn silence_is_not_voice() {
        let mut vad = EarshotVad::new(0.5).unwrap();
        assert!(!vad
            .push_frame(&[0.0; EARSHOT_FRAME_SAMPLES])
            .unwrap()
            .is_speech());
    }

    #[test]
    fn validates_threshold() {
        assert!(EarshotVad::new(-0.1).is_err());
        assert!(EarshotVad::new(1.1).is_err());
    }

    #[test]
    fn clamps_resampler_overshoot_without_changing_output() {
        let mut vad = EarshotVad::new(0.0).unwrap();
        let frame = [1.01; EARSHOT_FRAME_SAMPLES];
        for _ in 1..EARSHOT_WARM_UP_FRAMES {
            vad.push_frame(&frame).unwrap();
        }
        match vad.push_frame(&frame).unwrap() {
            VadFrame::Speech(output) => assert_eq!(output, frame),
            VadFrame::Noise => panic!("zero threshold should retain the frame"),
        }
    }

    #[test]
    fn rejects_non_finite_audio() {
        let mut vad = EarshotVad::new(0.5).unwrap();
        let mut frame = [0.0; EARSHOT_FRAME_SAMPLES];
        frame[0] = f32::NAN;
        assert!(vad.push_frame(&frame).is_err());
    }

    /// Noise that changes from frame to frame, the same on every run: a
    /// detector's probabilities for it are neither 0 nor 1 and depend on
    /// what it heard before.
    fn noise(frames: usize) -> Vec<f32> {
        let mut state: u32 = 0x1234_5678;
        (0..frames * EARSHOT_FRAME_SAMPLES)
            .map(|i| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let white = (state >> 8) as f32 / (1 << 24) as f32 - 0.5;
                let swell = 0.15 + 0.1 * ((i as f32) * 0.0004).sin();
                white * swell
            })
            .collect()
    }

    /// What Earshot itself says for each frame when it first hears the
    /// first `warm_up` frames and then the whole stream from the start.
    fn reference(audio: &[f32], warm_up: usize) -> Vec<f32> {
        let mut engine = earshot::Detector::default_boxed();
        let frames: Vec<&[f32]> = audio.chunks(EARSHOT_FRAME_SAMPLES).collect();
        for frame in frames.iter().take(warm_up) {
            engine.predict_f32(frame);
        }
        frames
            .iter()
            .map(|frame| engine.predict_f32(frame))
            .collect()
    }

    #[test]
    fn a_fresh_detector_judges_the_first_frames_after_hearing_them() {
        let audio = noise(EARSHOT_WARM_UP_FRAMES * 3);
        let mut vad = EarshotVad::new(0.5).unwrap();
        let scored = vad.score(&audio).unwrap();
        let warmed = reference(&audio, EARSHOT_WARM_UP_FRAMES);
        let cold = reference(&audio, 0);
        assert_ne!(warmed, cold, "the noise must tell the two apart");
        assert_eq!(scored, warmed);
    }

    #[test]
    fn scoring_in_pieces_matches_scoring_in_one_go_after_the_warm_up() {
        let audio = noise(EARSHOT_WARM_UP_FRAMES * 4);
        let whole = EarshotVad::new(0.5).unwrap().score(&audio).unwrap();
        let mut pieces = EarshotVad::new(0.5).unwrap();
        let split = (EARSHOT_WARM_UP_FRAMES + 5) * EARSHOT_FRAME_SAMPLES;
        let mut scored = pieces.score(&audio[..split]).unwrap();
        scored.extend(pieces.score(&audio[split..]).unwrap());
        assert_eq!(scored, whole);
    }

    #[test]
    fn push_frame_holds_back_its_judgement_until_the_warm_up_is_heard() {
        // A zero threshold keeps every frame it judges, so a frame it
        // drops was not judged yet.
        let mut vad = EarshotVad::new(0.0).unwrap();
        let audio = noise(EARSHOT_WARM_UP_FRAMES + 2);
        let kept: Vec<bool> = audio
            .chunks(EARSHOT_FRAME_SAMPLES)
            .map(|frame| vad.push_frame(frame).unwrap().is_speech())
            .collect();
        let mut expected = vec![false; EARSHOT_WARM_UP_FRAMES - 1];
        expected.extend([true, true, true]);
        assert_eq!(kept, expected);
    }

    #[test]
    fn push_frame_judges_as_scoring_does() {
        let audio = noise(EARSHOT_WARM_UP_FRAMES * 3);
        let warmed = reference(&audio, EARSHOT_WARM_UP_FRAMES);
        // Between two neighbouring probabilities, so one frame is kept and
        // the next one not, wherever the warm-up shows.
        let mut vad = EarshotVad::new(0.5).unwrap();
        for (i, frame) in audio.chunks(EARSHOT_FRAME_SAMPLES).enumerate() {
            let speech = vad.push_frame(frame).unwrap().is_speech();
            if i + 1 >= EARSHOT_WARM_UP_FRAMES {
                assert_eq!(speech, warmed[i] >= 0.5, "frame {i}");
            } else {
                assert!(!speech, "frame {i} comes before the judgement");
            }
        }
    }

    #[test]
    fn chunking_reads_earshot_with_its_own_thresholds() {
        let vad = EarshotVad::new(0.5).unwrap();
        assert_eq!(vad.segment_thresholds(), SegmentThresholds::EARSHOT);
    }

    #[test]
    fn reset_warms_the_detector_up_again() {
        let audio = noise(EARSHOT_WARM_UP_FRAMES * 3);
        let mut vad = EarshotVad::new(0.5).unwrap();
        let first = vad.score(&audio).unwrap();
        vad.reset();
        assert_eq!(vad.score(&audio).unwrap(), first);

        let mut held = EarshotVad::new(0.0).unwrap();
        for frame in audio
            .chunks(EARSHOT_FRAME_SAMPLES)
            .take(EARSHOT_WARM_UP_FRAMES)
        {
            held.push_frame(frame).unwrap();
        }
        held.reset();
        assert!(!held
            .push_frame(&audio[..EARSHOT_FRAME_SAMPLES])
            .unwrap()
            .is_speech());
    }
}
