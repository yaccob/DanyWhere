//! DanyWhere: a speech engine in a process of its own, as the core sees it.
//!
//! The transcription worker's contract (`Hello`, `Load`, `Run`,
//! `StreamBegin`, `Feed`, `Finalize`, `StreamReset`:
//! `danywhere_transcription::engine_supervisor::protocol`) as a port, so that
//! more than one engine fits behind it. The first one behind it is the
//! helper `danywhere-live-host` on Sharplight
//! (`danywhere_transcription::speech_host`), which holds the live preview's
//! model ([`crate::live_preview`]).
//!
//! The port has what a preview needs: load a model, begin a stream, feed it,
//! drop it, let the model go. A whole recording (`Run`) and a stream whose
//! end gives the inserted text (`Finalize`) come with the recognition after
//! a recording; they add to the port and change nothing here.

use std::path::Path;

/// What a stream is begun with (the worker's `StreamBegin`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamRequest {
    /// The language spoken, as the model names it (`de`, `en`); `None`
    /// leaves it to the model.
    pub language: Option<String>,
}

/// One change of a stream's text, as the engine reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamUpdate {
    /// Confirmed text, to append; it keeps the whitespace that separates it
    /// from what came before.
    Final(String),
    /// The whole text after the last confirmed one; it may still change.
    Partial(String),
}

/// Where a stream's updates go, in order.
pub type StreamSink = Box<dyn Fn(StreamUpdate) + Send>;

/// What became of a [`SpeechEngine::rewarm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rewarm {
    /// The engine has its model run once; nothing shows.
    Asked,
    /// A stream runs: the model is in use, and nothing cuts into it.
    Streaming,
    /// No process holds a model: there is nothing to warm up.
    NotLoaded,
}

/// A speech engine in a process of its own.
pub trait SpeechEngine: Send + Sync {
    /// `Hello` and `Load`: starts the engine's process unless it runs, and
    /// has it load `model` unless it holds it. Returns at once: a stream
    /// begun meanwhile waits for the model, its audio queued. `false` when
    /// the process couldn't be started.
    fn load(&self, model: &Path) -> bool;

    /// `StreamBegin`: begins a stream on the loaded model; `updates` gets
    /// every change of its text, none after the stream is dropped. `None`
    /// when no process runs or it takes no requests.
    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>>;

    /// Has the model the engine holds run once on a moment of silence, in
    /// a stream of its own that shows nothing, so that what the model needs
    /// is in memory again before the next stream. A computer short of
    /// memory pages an idle model out when something large loads beside it,
    /// and the next stream's first words then wait until it is read back.
    /// Returns at once; never starts a process, never loads a model and
    /// never touches a running stream ([`Rewarm`]).
    fn rewarm(&self) -> Rewarm;

    /// Lets the model go and ends the process. The next [`load`](Self::load)
    /// starts it again.
    fn unload(&self);

    /// Whether the engine keeps failing to start or to load: asking it
    /// again would only make a dictation wait for nothing. It says so until
    /// the app ends.
    fn failing(&self) -> bool;
}

/// One stream of a [`SpeechEngine`]. Dropping it is the worker's
/// `StreamReset`: the stream ends without confirming the rest.
pub trait SpeechStream: Send {
    /// `Feed`: takes the next samples (16 kHz mono). Never waits for the
    /// engine.
    fn feed(&mut self, pcm: &[f32]);
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{Rewarm, SpeechEngine, SpeechStream, StreamRequest, StreamSink, StreamUpdate};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    #[derive(Default)]
    struct Seen {
        loads: Vec<PathBuf>,
        /// A model is held: loaded and not let go since.
        loaded: bool,
        rewarms: usize,
        requests: Vec<StreamRequest>,
        samples: usize,
        ended: usize,
        unloads: usize,
        sink: Option<StreamSink>,
        refuses_to_start: bool,
        failing: bool,
    }

    /// A speech engine that keeps what it was asked, and reports text
    /// through the running stream's sink when a test tells it to.
    #[derive(Clone, Default)]
    pub struct RecordingEngine(Arc<Mutex<Seen>>);

    impl RecordingEngine {
        fn seen(&self) -> MutexGuard<'_, Seen> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// The model of every load, in order.
        pub fn loads(&self) -> Vec<PathBuf> {
            self.seen().loads.clone()
        }

        /// What every stream was begun with, in order.
        pub fn requests(&self) -> Vec<StreamRequest> {
            self.seen().requests.clone()
        }

        /// The samples fed to all streams.
        pub fn samples(&self) -> usize {
            self.seen().samples
        }

        /// How many streams have ended.
        pub fn ended(&self) -> usize {
            self.seen().ended
        }

        /// How often the model was let go.
        pub fn unloads(&self) -> usize {
            self.seen().unloads
        }

        /// How often the held model was warmed up again.
        pub fn rewarms(&self) -> usize {
            self.seen().rewarms
        }

        /// From now on the engine's process doesn't start.
        pub fn refuse_to_start(&self) {
            self.seen().refuses_to_start = true;
        }

        /// From now on the engine says it keeps failing.
        pub fn fail(&self) {
            self.seen().failing = true;
        }

        /// Reports `update` as the running stream's engine would; whether a
        /// stream runs to take it.
        pub fn report(&self, update: StreamUpdate) -> bool {
            match &self.seen().sink {
                Some(sink) => {
                    sink(update);
                    true
                }
                None => false,
            }
        }
    }

    impl SpeechEngine for RecordingEngine {
        fn load(&self, model: &Path) -> bool {
            let mut seen = self.seen();
            if seen.refuses_to_start {
                return false;
            }
            seen.loads.push(model.to_path_buf());
            seen.loaded = true;
            true
        }

        fn rewarm(&self) -> Rewarm {
            let mut seen = self.seen();
            if !seen.loaded {
                return Rewarm::NotLoaded;
            }
            if seen.sink.is_some() {
                return Rewarm::Streaming;
            }
            seen.rewarms += 1;
            Rewarm::Asked
        }

        fn begin_stream(
            &self,
            request: &StreamRequest,
            updates: StreamSink,
        ) -> Option<Box<dyn SpeechStream>> {
            let mut seen = self.seen();
            if seen.refuses_to_start {
                return None;
            }
            seen.requests.push(request.clone());
            seen.sink = Some(updates);
            Some(Box::new(RecordingStream(Arc::clone(&self.0))))
        }

        fn unload(&self) {
            let mut seen = self.seen();
            seen.unloads += 1;
            seen.loaded = false;
        }

        fn failing(&self) -> bool {
            self.seen().failing
        }
    }

    struct RecordingStream(Arc<Mutex<Seen>>);

    impl SpeechStream for RecordingStream {
        fn feed(&mut self, pcm: &[f32]) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .samples += pcm.len();
        }
    }

    impl Drop for RecordingStream {
        fn drop(&mut self) {
            let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            seen.ended += 1;
            seen.sink = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::RecordingEngine;
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    #[test]
    fn the_recording_engine_keeps_what_it_was_asked_and_reports_while_a_stream_runs() {
        let engine = RecordingEngine::default();
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let got = Arc::clone(&got);
            Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
        };
        assert!(
            !engine.report(StreamUpdate::Partial("too early".to_string())),
            "no stream runs yet"
        );

        assert!(engine.load(Path::new("/models/preview.gguf")));
        let request = StreamRequest {
            language: Some("de".to_string()),
        };
        let mut stream = engine
            .begin_stream(&request, sink)
            .expect("the fake always begins");
        stream.feed(&[0.0; 512]);
        stream.feed(&[0.0; 256]);
        assert!(engine.report(StreamUpdate::Final("Heute".to_string())));
        drop(stream);
        assert!(
            !engine.report(StreamUpdate::Partial("too late".to_string())),
            "the stream has ended"
        );
        engine.unload();

        assert_eq!(engine.loads(), vec![PathBuf::from("/models/preview.gguf")]);
        assert_eq!(engine.requests(), vec![request]);
        assert_eq!(engine.samples(), 768);
        assert_eq!(engine.ended(), 1);
        assert_eq!(engine.unloads(), 1);
        assert_eq!(
            *got.lock().unwrap(),
            vec![StreamUpdate::Final("Heute".to_string())]
        );
    }

    #[test]
    fn the_recording_engine_warms_up_again_only_a_held_model_that_no_stream_uses() {
        let engine = RecordingEngine::default();
        assert_eq!(engine.rewarm(), Rewarm::NotLoaded, "nothing is loaded yet");
        assert!(engine.load(Path::new("/models/preview.gguf")));
        let stream = engine
            .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
            .expect("the fake always begins");
        assert_eq!(engine.rewarm(), Rewarm::Streaming);
        assert_eq!(engine.rewarms(), 0);
        drop(stream);
        assert_eq!(engine.rewarm(), Rewarm::Asked);
        assert_eq!(engine.rewarms(), 1);
        engine.unload();
        assert_eq!(engine.rewarm(), Rewarm::NotLoaded, "the model was let go");
        assert_eq!(engine.rewarms(), 1);
    }

    #[test]
    fn an_engine_that_does_not_start_loads_nothing_and_begins_no_stream() {
        let engine = RecordingEngine::default();
        engine.refuse_to_start();
        assert!(!engine.load(Path::new("/models/preview.gguf")));
        assert!(engine
            .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
            .is_none());
        assert!(engine.loads().is_empty());
    }
}
