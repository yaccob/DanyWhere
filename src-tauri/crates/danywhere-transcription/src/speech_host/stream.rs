//! DanyWhere: a stream of the helper process `danywhere-live-host` that ends
//! with its text (`danywhere_core::speech_engine::SpeechStream::finish`), and
//! a stream on the model the process for whole recordings holds
//! (`danywhere_core::recognition::RunEngine::begin_stream`), for a model
//! whose own stream writes a dictation's text.
//!
//! The helper's `E` ends a stream once everything it was sent is decoded:
//! it confirms the rest with `final` updates, then says `end` with the
//! stream's number (`src-live-host/Program.cs`, `PumpAsync`). Its text is
//! what the stream confirmed, then what was still tentative.

use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamSink, StreamUpdate};
use log::{info, warn};

use super::whole::Stopped;
use super::{
    begin_payload, encode_frame, lock, Current, Host, HostEngine, HostStream, Marks, TAG_BEGIN,
    TAG_END,
};

/// What a stream's text has come to: what it confirmed, and what is
/// tentative after that.
#[derive(Default)]
pub(super) struct Collected {
    confirmed: String,
    tentative: String,
}

impl Collected {
    /// Takes `update` in: a confirmed text is appended and ends what was
    /// tentative, a tentative one stands for all after the confirmed text.
    fn note(&mut self, update: &StreamUpdate) {
        match update {
            StreamUpdate::Final(text) => {
                self.confirmed.push_str(text);
                self.tentative.clear();
            }
            StreamUpdate::Partial(text) => self.tentative.clone_from(text),
        }
    }

    /// The whole text, as the helper wrote it.
    fn text(&self) -> String {
        format!("{}{}", self.confirmed, self.tentative)
    }
}

impl HostEngine {
    /// `StreamBegin` in the process that runs now, whatever it was started
    /// for: `updates` gets every change of the stream's text, which the
    /// stream also keeps for its finish. `None` without a process, or when
    /// it takes no frames (it is then forgotten).
    pub(super) fn begin_in(
        &self,
        host: &mut Host,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        let running = host.running.as_mut()?;
        running.streams += 1;
        let answers = Arc::clone(&running.answers);
        let (process, stream) = (running.process, running.streams);
        let frames = running.frames.clone();
        let fed = Arc::new(AtomicU64::new(0));
        let text = Arc::new(Mutex::new(Collected::default()));
        let (ends, ended) = mpsc::channel();
        let sink: StreamSink = {
            let text = Arc::clone(&text);
            Box::new(move |update: StreamUpdate| {
                lock(&text).note(&update);
                updates(update);
            })
        };
        *lock(&self.current) = Current {
            process,
            stream,
            sink: Some(sink),
            fed: Arc::clone(&fed),
            marks: Marks {
                begun: Some(Instant::now()),
                ..Marks::default()
            },
            ends: Some(ends),
        };
        if frames
            .send(encode_frame(TAG_BEGIN, &begin_payload(request)))
            .is_err()
        {
            // The writer is gone: the helper's input closed under it.
            warn!("Speech host: the helper process takes no frames");
            {
                let mut current = lock(&self.current);
                current.sink = None;
                current.ends = None;
            }
            host.running = None;
            return None;
        }
        Some(Box::new(HostStream {
            process,
            stream,
            frames,
            fed,
            current: Arc::clone(&self.current),
            text,
            ended,
            finished: false,
            answers,
            health: Arc::clone(&self.health),
        }))
    }
}

impl HostStream {
    /// `E`, then the wait for the stream's `end`, `limit` at most: its text,
    /// or `None` when the helper failed the stream, ended first, or took
    /// longer. A stream that took longer is dropped afterwards (`X`), so
    /// that the helper takes a run of the whole recording next instead of
    /// refusing it beside a stream; one the helper ended itself is not.
    pub(super) fn finish_within(&mut self, limit: Duration) -> Option<String> {
        let (stream, process) = (self.stream, self.process);
        let asked = Instant::now();
        if self.frames.send(encode_frame(TAG_END, &[])).is_err() {
            warn!("Speech host: the helper process took no end of stream {stream}; no text");
            return None;
        }
        match self.ended.recv_timeout(limit) {
            Ok(Ok(())) => {
                self.finished = true;
                lock(&self.health).on(self.answers.on_cpu).worked();
                let text = lock(&self.text).text();
                info!(
                    "Speech host: stream {stream} of process {process} ended with its text \
                     ({} characters) {:.0} ms after it was asked to",
                    text.chars().count(),
                    asked.elapsed().as_secs_f64() * 1000.0
                );
                Some(text)
            }
            Ok(Err(message)) => {
                // The helper ends a stream it failed by itself.
                self.finished = true;
                warn!(
                    "Speech host: stream {stream} of process {process} failed ({message}); \
                     no text"
                );
                None
            }
            Err(RecvTimeoutError::Timeout) => {
                warn!(
                    "Speech host: stream {stream} of process {process} didn't end within \
                     {:.1} s; dropping it, no text",
                    limit.as_secs_f64()
                );
                // The process hangs: the next load or run starts another.
                let mut health = lock(&self.health);
                health.broken = process;
                health.count(&self.answers);
                health.on(self.answers.on_cpu).hung(Instant::now());
                None
            }
            Err(RecvTimeoutError::Disconnected) => {
                warn!(
                    "Speech host: process {process} ended, or its stream {stream} was \
                     replaced, before the stream ended; no text"
                );
                // It ended by itself, not by a cancel or a model let go.
                if matches!(lock(&self.answers.heard).stopped(), Some(Stopped::Ended)) {
                    lock(&self.health).count(&self.answers);
                }
                None
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    /// The script lines a helper answers a stream with.
    mod lines {
        /// The update of `stream` of `kind` (`final`, `partial`) with
        /// `text`.
        pub(super) fn update(stream: u64, kind: &str, text: &str) -> String {
            format!(
                r#"echo '{{"event":"update","stream":{stream},"kind":"{kind}","text":"{text}"}}'"#
            )
        }

        /// The end of `stream`, all its audio decoded.
        pub(super) fn ended(stream: u64) -> String {
            format!(
                r#"echo '{{"event":"end","stream":{stream},"updates":3,"ms":12.5,"footprint_mb":1}}'"#
            )
        }

        /// The error of `stream`.
        pub(super) fn failed(stream: u64, message: &str) -> String {
            format!(r#"echo '{{"event":"error","stream":{stream},"message":"{message}"}}'"#)
        }
    }

    /// The bytes of a stream begun without a language, `samples` of audio
    /// fed to it in one frame, and its end.
    fn a_stream_and_its_end(samples: usize) -> usize {
        use crate::speech_host::{
            audio_payload, begin_payload, encode_frame, TAG_AUDIO, TAG_BEGIN, TAG_END,
        };
        use danywhere_core::speech_engine::StreamRequest;
        encode_frame(TAG_BEGIN, &begin_payload(&StreamRequest::default())).len()
            + encode_frame(TAG_AUDIO, &audio_payload(&vec![0.25; samples])).len()
            + encode_frame(TAG_END, &[]).len()
    }

    /// The engine as the live preview's port (`SpeechEngine`): a stream
    /// ends with its text. Only that trait is in scope here: `load`,
    /// `unload` and `failing` are also `RunEngine`'s names.
    #[cfg(unix)]
    mod for_streams {
        use super::a_stream_and_its_end;
        use super::lines::{ended, failed, update};
        use crate::speech_host::tests::with_a_process::{
            helper, keeps_frames, tags, until_a_stream_begins, wait_until, HELLO, LOADED, MODEL,
        };
        use crate::speech_host::{
            begin_payload, encode_frame, load_payload, HostEngine, TAG_BEGIN, TAG_LOAD,
        };
        use danywhere_core::speech_engine::{SpeechEngine, StreamRequest, StreamUpdate};
        use std::path::{Path, PathBuf};
        use std::sync::{Arc, Mutex};
        use std::thread;
        use std::time::{Duration, Instant};

        /// Long enough for every answer of a script.
        const LIMIT: Duration = Duration::from_secs(10);
        /// A limit a test lets pass.
        const SHORT: Duration = Duration::from_millis(300);
        /// One frame as the recorder hands them out: 32 ms at 16 kHz.
        const FRAME: [f32; 512] = [0.25; 512];

        /// The bytes of the load and of a stream with one [`FRAME`] and
        /// its end: a script that reads so many has seen the stream end.
        fn until_its_end() -> usize {
            encode_frame(TAG_LOAD, &load_payload(Path::new(MODEL))).len()
                + a_stream_and_its_end(FRAME.len())
        }

        /// A helper that reads the load and a stream to its end, then says
        /// `answer` (script lines) and keeps what comes after it in the
        /// file `<helper>.rest`.
        fn answering(folder: &Path, answer: &[String]) -> PathBuf {
            helper(
                folder,
                &format!(
                    "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n{}\ncat > \"$0.rest\"",
                    until_its_end(),
                    answer.join("\n")
                ),
            )
        }

        /// What `helper` was sent after it answered.
        fn rest(helper: &Path) -> Vec<u8> {
            std::fs::read(format!("{}.rest", helper.display())).unwrap_or_default()
        }

        /// An engine of `helper` with its model loaded.
        fn loaded(helper: PathBuf) -> HostEngine {
            let engine = HostEngine::new(helper, None);
            assert!(engine.load(Path::new(MODEL)));
            engine
        }

        #[test]
        fn finishing_ends_the_stream_and_gives_what_it_confirmed_and_the_tentative_rest() {
            let folder = tempfile::tempdir().unwrap();
            // Another stream's end and update are none of this one's.
            let helper = answering(
                folder.path(),
                &[
                    ended(9),
                    update(1, "final", "Heute"),
                    update(1, "final", " prüfen"),
                    update(9, "final", " fremd"),
                    update(1, "partial", " wir"),
                    ended(1),
                ],
            );
            let engine = loaded(helper.clone());
            let got = Arc::new(Mutex::new(Vec::new()));
            let sink = {
                let got = Arc::clone(&got);
                Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
            };
            let mut stream = engine
                .begin_stream(&StreamRequest::default(), sink)
                .expect("a stream begins in the running helper");
            stream.feed(&FRAME);

            assert_eq!(stream.finish(LIMIT).as_deref(), Some("Heute prüfen wir"));
            // The overlay got every update of its own stream on the way.
            assert_eq!(
                *got.lock().unwrap(),
                vec![
                    StreamUpdate::Final("Heute".to_string()),
                    StreamUpdate::Final(" prüfen".to_string()),
                    StreamUpdate::Partial(" wir".to_string()),
                ]
            );
            // The stream has ended in the helper: nothing drops it after.
            thread::sleep(Duration::from_millis(150));
            assert!(rest(&helper).is_empty(), "sent after: {:?}", rest(&helper));
            assert!(!engine.failing());
        }

        #[test]
        fn a_stream_whose_helper_ends_before_its_end_gives_no_text_at_once() {
            let folder = tempfile::tempdir().unwrap();
            let script = format!(
                "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n{}\nexit 0",
                until_its_end(),
                update(1, "final", "Heute"),
            );
            let engine = loaded(helper(folder.path(), &script));
            let mut stream = engine
                .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
                .expect("a stream begins in the running helper");
            stream.feed(&FRAME);
            let asked = Instant::now();
            assert_eq!(stream.finish(LIMIT), None);
            assert!(
                asked.elapsed() < LIMIT / 2,
                "the end of the process ends the wait: {:?}",
                asked.elapsed()
            );
        }

        #[test]
        fn a_stream_the_helper_failed_gives_no_text() {
            let folder = tempfile::tempdir().unwrap();
            let helper = answering(
                folder.path(),
                &[
                    update(1, "final", "Heute"),
                    failed(1, "InvalidOperationException: it broke"),
                    ended(1),
                ],
            );
            let engine = loaded(helper);
            let mut stream = engine
                .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
                .expect("a stream begins in the running helper");
            stream.feed(&FRAME);
            assert_eq!(stream.finish(LIMIT), None);
        }

        #[test]
        fn a_stream_whose_end_does_not_come_in_time_gives_no_text_and_is_dropped() {
            let folder = tempfile::tempdir().unwrap();
            let helper = keeps_frames(folder.path());
            let engine = loaded(helper.clone());
            let mut stream = engine
                .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
                .expect("a stream begins in the running helper");
            stream.feed(&FRAME);
            let asked = Instant::now();
            assert_eq!(stream.finish(SHORT), None);
            assert!(asked.elapsed() >= SHORT);
            // Dropped after its end, so that the helper takes a run of the
            // whole recording next instead of refusing it beside a stream.
            assert!(
                wait_until(|| tags(&helper) == "LBAEX"),
                "kept {:?}",
                tags(&helper)
            );
        }

        #[test]
        fn a_stream_begins_with_the_bytes_a_script_counts() {
            // What the scripts above count on: a load, then the stream's head.
            assert_eq!(
                until_a_stream_begins(),
                encode_frame(TAG_LOAD, &load_payload(Path::new(MODEL))).len()
                    + encode_frame(TAG_BEGIN, &[]).len()
            );
            assert_eq!(begin_payload(&StreamRequest::default()), b"{}");
        }
    }

    /// A stream on the model of the process for whole recordings
    /// (`RunEngine::begin_stream`). Only that trait is in scope here.
    #[cfg(unix)]
    mod on_the_model_for_whole_recordings {
        use super::a_stream_and_its_end;
        use super::lines::{ended, update};
        use crate::speech_host::tests::with_a_process::{helper, HELLO, LOADED, MODEL};
        use crate::speech_host::{encode_frame, lock, run_load_payload, HostEngine, TAG_LOAD};
        use danywhere_core::recognition::{LoadRequest, RunEngine};
        use danywhere_core::speech_engine::{StreamRequest, StreamUpdate};
        use std::path::PathBuf;
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        /// Long enough for every answer of a script.
        const LIMIT: Duration = Duration::from_secs(10);
        const FRAME: [f32; 512] = [0.25; 512];

        /// The load of a model whose own stream writes the text.
        fn request() -> LoadRequest {
            LoadRequest {
                model: PathBuf::from(MODEL),
                cpu_only: false,
                live: true,
            }
        }

        #[test]
        fn the_process_for_whole_recordings_streams_on_its_model_and_ends_with_the_text() {
            let folder = tempfile::tempdir().unwrap();
            let script = format!(
                "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n{}\n{}\n{}\ncat > /dev/null",
                encode_frame(TAG_LOAD, &run_load_payload(&request())).len()
                    + a_stream_and_its_end(FRAME.len()),
                update(1, "partial", "Heute"),
                update(1, "final", "Heute prüfen wir."),
                ended(1),
            );
            let engine = HostEngine::new(helper(folder.path(), &script), None);
            engine.load(&request(), LIMIT).expect("the helper loads");
            // A failure of an earlier process, days ago maybe.
            lock(&engine.health).own_device.failed(Instant::now());
            let got = Arc::new(Mutex::new(Vec::new()));
            let sink = {
                let got = Arc::clone(&got);
                Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
            };
            let mut stream = engine
                .begin_stream(&StreamRequest::default(), sink)
                .expect("a stream begins on the model for whole recordings");
            stream.feed(&FRAME);
            assert_eq!(stream.finish(LIMIT).as_deref(), Some("Heute prüfen wir."));
            assert_eq!(
                lock(&engine.health).own_device.failures(),
                0,
                "a stream that gave its text worked, as a run does"
            );
            assert_eq!(
                *got.lock().unwrap(),
                vec![
                    StreamUpdate::Partial("Heute".to_string()),
                    StreamUpdate::Final("Heute prüfen wir.".to_string()),
                ]
            );
            assert_eq!(lock(&engine.host).started, 1, "in the process it had");
            assert!(!engine.failing());
        }

        /// What the helper is told: a process of its own for the model, and
        /// whether it rests since.
        #[test]
        fn a_stream_that_never_ends_costs_its_process_the_next_run() {
            let folder = tempfile::tempdir().unwrap();
            let script = format!("{HELLO}\n{LOADED}\ncat > /dev/null");
            let engine = HostEngine::new(helper(folder.path(), &script), None);
            engine.load(&request(), LIMIT).expect("the helper loads");
            let mut stream = engine
                .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
                .expect("a stream begins on the model for whole recordings");
            stream.feed(&FRAME);
            assert_eq!(stream.finish(Duration::from_millis(300)), None);
            assert!(engine.rests(false), "someone waited for it");

            engine.load(&request(), LIMIT).expect("it loads again");
            assert_eq!(lock(&engine.host).started, 2, "in a fresh process");
        }

        #[test]
        fn a_stream_whose_process_ends_by_itself_counts_as_a_failure() {
            let folder = tempfile::tempdir().unwrap();
            let script = format!(
                "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\nexit 1",
                encode_frame(TAG_LOAD, &run_load_payload(&request())).len()
                    + a_stream_and_its_end(FRAME.len()),
            );
            let engine = HostEngine::new(helper(folder.path(), &script), None);
            engine.load(&request(), LIMIT).expect("the helper loads");
            let mut stream = engine
                .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
                .expect("a stream begins on the model for whole recordings");
            stream.feed(&FRAME);
            assert_eq!(stream.finish(LIMIT), None);
            assert_eq!(lock(&engine.health).own_device.failures(), 1);
            assert!(!engine.rests(false), "one may be chance");
        }

        #[test]
        fn without_a_model_the_process_for_whole_recordings_begins_no_stream() {
            let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
            assert!(engine
                .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
                .is_none());
            assert_eq!(lock(&engine.host).started, 0, "nothing was started");
        }
    }
}
