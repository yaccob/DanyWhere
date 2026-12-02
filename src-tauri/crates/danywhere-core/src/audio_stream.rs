//! The recorder's frames for a live transcription.
//!
//! The audio adapter records and the transcription adapter streams; this
//! port sits between them, so neither depends on the other. The recorder
//! holds an `Arc<dyn LiveFrames>` and hands it every frame its voice
//! detector passed; the transcription side implements it and forwards the
//! frames to the stream that is open, if any.

/// Takes the recorder's voice-passed 16 kHz mono frames while a live
/// transcription runs.
///
/// Called on the audio thread for every frame, recording or not, so an
/// implementation must return at once when no stream is open (a relaxed
/// atomic load, no lock) and must never block.
pub trait LiveFrames: Send + Sync {
    /// Hands one frame to the open stream; drops it when none is open.
    fn feed(&self, frame: &[f32]);
}

#[cfg(test)]
mod tests {
    use super::LiveFrames;
    use std::sync::{Arc, Mutex};

    /// Keeps every frame it is fed.
    #[derive(Default)]
    struct Kept(Mutex<Vec<Vec<f32>>>);

    impl LiveFrames for Kept {
        fn feed(&self, frame: &[f32]) {
            self.0.lock().unwrap().push(frame.to_vec());
        }
    }

    #[test]
    fn the_recorder_can_share_one_sink_across_threads() {
        let kept = Arc::new(Kept::default());
        let frames: Arc<dyn LiveFrames> = kept.clone();
        let other = Arc::clone(&frames);
        std::thread::spawn(move || other.feed(&[0.5; 2]))
            .join()
            .unwrap();
        frames.feed(&[0.25; 2]);

        assert_eq!(*kept.0.lock().unwrap(), vec![vec![0.5; 2], vec![0.25; 2]]);
    }
}
