//! DanyWhere: the helper process `danywhere-live-host` as the port for whole
//! recordings (`danywhere_core::recognition::RunEngine`), beside the port
//! for streams in the module above, which holds the process and its
//! protocol.
//!
//! A load and a run wait for the helper's answer (`loaded`, `transcript`) on
//! their process's `Answers` alone, holding none of the engine's locks, so
//! that a cancel never waits for them: until the answer is there, the engine
//! ends the process (a cancel, the model let go), the process ends by itself
//! or the limit passes. A process that failed, hung or ended by itself is
//! ended and counts as one failure on the device it ran on, whoever notices
//! it first; a cancel is no failure, unless the run had gone so long without
//! its text that it hung
//! (`danywhere_core::helper_rescue::hung_when_cancelled_after`), and the next
//! run starts the process again.
//!
//! A run that has to start the process again waits for the model as long as
//! its load was given, and for its text as long as the run is given, one
//! after the other: a helper that hangs on the model keeps the run no longer
//! than it would have kept the load.
//!
//! DanyWhere: a model whose own stream writes the text streams in the same
//! process (`RunEngine::begin_stream`, `stream.rs`), loaded with its live
//! path (`LoadRequest::live`); the helper refuses a run while a stream runs,
//! so a stream is ended or dropped before its recording is run as a whole.

use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::helper_rescue::Failure;
use danywhere_core::recognition::{LoadError, LoadRequest, Loaded, RunError, RunRequest, RunText};
use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamSink};
use log::{debug, info, warn};

use super::{
    encode_frame, lock, run_payload, Answers, Heard, Host, HostEngine, Remembered, Running,
    SAMPLE_RATE, TAG_RUN,
};

impl Heard {
    /// What ended the process, if anything did. What the engine did itself
    /// comes first: the process's end only follows from it.
    pub(super) fn stopped(&self) -> Option<Stopped> {
        if self.cancelled {
            Some(Stopped::Cancelled)
        } else if self.let_go {
            Some(Stopped::LetGo)
        } else if self.ended {
            Some(Stopped::Ended)
        } else {
            None
        }
    }
}

/// How a wait for a helper's answer ended without one.
pub(super) enum Stopped {
    /// A cancel ended the process.
    Cancelled,
    /// The engine let the model go.
    LetGo,
    /// The process ended by itself.
    Ended,
    /// The limit passed.
    TimedOut,
    /// The helper answered that it can't: its message.
    Refused(String),
}

impl Stopped {
    /// How it failed, for what is tried next: a helper that refused did so
    /// on every device it was free to use.
    fn how(&self) -> Failure {
        match self {
            Self::Cancelled | Self::LetGo | Self::Ended => Failure::Broke,
            Self::TimedOut => Failure::TimedOut,
            Self::Refused(_) => Failure::Refused,
        }
    }

    /// Why the helper didn't do `task` ("load the model"), as a sentence
    /// for the caller and the log.
    pub(super) fn reason(&self, task: &str) -> String {
        match self {
            Self::Cancelled => format!("a cancel ended the helper before it could {task}"),
            Self::LetGo => format!("the model was let go before the helper could {task}"),
            Self::Ended => format!("the helper process ended before it could {task}"),
            Self::TimedOut => format!("the helper took too long to {task}"),
            Self::Refused(message) => format!("the helper couldn't {task}: {message}"),
        }
    }
}

/// What a load waits for, as [`Stopped::reason`] puts it into its sentence.
pub(super) const TO_LOAD: &str = "load the model";
/// What a run waits for.
const TO_RUN: &str = "transcribe the recording";

impl Answers {
    /// Waits until `find` takes its answer from what the process answered,
    /// something ended the process or `deadline` passes. An answer that is
    /// there counts, whatever ended the process after it.
    pub(super) fn wait<T>(
        &self,
        deadline: Instant,
        mut find: impl FnMut(&mut Heard) -> Option<Result<T, String>>,
    ) -> Result<T, Stopped> {
        let mut heard = lock(&self.heard);
        loop {
            if let Some(answer) = find(&mut heard) {
                return answer.map_err(Stopped::Refused);
            }
            if let Some(stopped) = heard.stopped() {
                return Err(stopped);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Stopped::TimedOut);
            }
            heard = self
                .changed
                .wait_timeout(heard, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl HostEngine {
    /// The process that holds `request`'s model for whole recordings, and
    /// whether it was started for this. One that ended, failed or holds
    /// something else is replaced, as [`SpeechEngine::load`] does it. `Err`
    /// when the process couldn't be started, which counts as a failure.
    pub(super) fn hold<'a>(
        &self,
        host: &'a mut Host,
        request: &LoadRequest,
    ) -> Result<(&'a mut Running, bool), String> {
        if let Some(running) = host.running.as_mut() {
            let ended = running.has_ended();
            let broken = lock(&self.health).broken == running.process;
            if ended || broken {
                warn!("Speech host: the helper process ended or failed; starting it again");
                lock(&self.current).sink = None;
                host.running = None;
            } else if running.request.as_ref() != Some(request) {
                // One model per process, loaded the way it is asked for.
                self.dismiss(host);
            }
        }
        let fresh = host.running.is_none();
        if fresh {
            host.started += 1;
            let process = host.started;
            match self.start(process, &request.model, Some(request)) {
                Some(running) => host.running = Some(running),
                None => {
                    lock(&self.health).count_start();
                    return Err("the helper process couldn't be started".to_string());
                }
            }
        }
        host.running
            .as_mut()
            .map(|running| (running, fresh))
            .ok_or_else(|| "no helper process runs".to_string())
    }

    /// What follows a load or a run that got no answer from `process`. A
    /// process that failed, hung or ended by itself is ended, so that none
    /// goes on running, and counts as one failure; `reason` goes to the log
    /// unless the helper's own error said it there. A process the engine
    /// ended itself (a cancel, the model let go) is no failure.
    pub(super) fn settle(&self, process: u64, answers: &Answers, stopped: &Stopped, reason: &str) {
        match stopped {
            Stopped::Cancelled | Stopped::LetGo => return,
            // Logged where the helper's error was read.
            Stopped::Refused(_) => {}
            Stopped::Ended | Stopped::TimedOut => {
                warn!("Speech host: {reason}; ending process {process}");
            }
        }
        let mut host = lock(&self.host);
        if host.running.as_ref().map(|running| running.process) == Some(process) {
            lock(&self.current).sink = None;
            host.running = None;
        }
        lock(&self.health).count(answers);
    }
}

impl HostEngine {
    /// A load or a run that took all its time has kept a dictation waiting:
    /// the helper rests where it ran, at once.
    fn rest_after_a_hang(&self, answers: &Answers, stopped: &Stopped) {
        if matches!(stopped, Stopped::TimedOut) {
            lock(&self.health).on(answers.on_cpu).hung(Instant::now());
        }
    }
}

// The port for whole recordings. `load`, `unload` and `failing` are also
// `SpeechEngine`'s names, so this trait is named by its path and imported
// nowhere in this module: with both in scope `engine.load(…)` is ambiguous.
impl danywhere_core::recognition::RunEngine for HostEngine {
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, LoadError> {
        let deadline = Instant::now() + limit;
        let (process, answers) = {
            let mut host = lock(&self.host);
            // Remembered for a run that finds its process gone, until the
            // model is let go; not when this load fails.
            host.remembered = None;
            let (running, _) = self
                .hold(&mut host, request)
                .map_err(|reason| LoadError::new(Failure::Broke, reason))?;
            let held = (running.process, Arc::clone(&running.answers));
            host.remembered = Some(Remembered {
                request: request.clone(),
                limit,
            });
            held
        };
        // At once for a process that has loaded the model already.
        answers
            .wait(deadline, |heard| heard.loaded.clone())
            .map_err(|stopped| {
                let reason = stopped.reason(TO_LOAD);
                self.settle(process, &answers, &stopped, &reason);
                self.rest_after_a_hang(&answers, &stopped);
                lock(&self.host).remembered = None;
                LoadError::new(stopped.how(), reason)
            })
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        let began = Instant::now();
        let (process, answers, frames, run, reload) = {
            let mut host = lock(&self.host);
            let Some(load) = host.remembered.clone() else {
                return Err(RunError::Failed("no model is loaded".to_string()));
            };
            // A process that is gone (a cancel ended it, or it ended by
            // itself) is started again here and loads the model again: the
            // caller only sees a run that takes longer.
            let (running, fresh) = self
                .hold(&mut host, &load.request)
                .map_err(RunError::Failed)?;
            running.runs += 1;
            let asked = (
                running.process,
                Arc::clone(&running.answers),
                running.frames.clone(),
                running.runs,
                // What the model's load was given, for loading it again.
                fresh.then_some(load.limit),
            );
            // From here to the run's return a cancel has something to end.
            host.run_waits_for = Some(asked.0);
            asked
        };
        // A process started for this run loads the model first, in the time
        // its load was given and no more; the run's own time counts from
        // then. One that runs has loaded it: the wait ends at once.
        let loaded_by = began + reload.unwrap_or(limit);
        // Whether the model is on a GPU and since when the run itself goes,
        // once it does.
        let mut runs = None;
        let outcome = answers
            .wait(loaded_by, |heard| heard.loaded.clone())
            .map_err(|stopped| (stopped, TO_LOAD))
            .and_then(|loaded| {
                runs = Some((loaded.provider != "cpu", Instant::now()));
                let deadline = match reload {
                    Some(_) => Instant::now() + limit,
                    None => began + limit,
                };
                let frame = encode_frame(TAG_RUN, &run_payload(run, request, pcm));
                if frames.send(frame).is_err() {
                    // The writer is gone: the helper's input closed under
                    // it. What the engine did to the process says so
                    // itself; else the process is as good as ended.
                    let stopped = lock(&answers.heard).stopped();
                    return Err((stopped.unwrap_or(Stopped::Ended), TO_RUN));
                }
                answers
                    .wait(deadline, |heard| match heard.run.take() {
                        Some(answer) if answer.run.is_none() || answer.run == Some(run) => {
                            Some(answer.result)
                        }
                        // An answer to another run: none waits for it.
                        _ => None,
                    })
                    .map_err(|stopped| (stopped, TO_RUN))
            });
        lock(&self.host).run_waits_for = None;
        match outcome {
            Ok(text) => {
                lock(&self.health).on(answers.on_cpu).worked();
                debug!(
                    "speech host: run {run} of process {process}: {:.2} s of audio in {:.0} ms",
                    pcm.len() as f64 / SAMPLE_RATE,
                    began.elapsed().as_secs_f64() * 1000.0
                );
                Ok(text)
            }
            // No failure: the process was ended on purpose, and the next
            // run starts it again. Unless the person gave a hung run up.
            Err((Stopped::Cancelled, _)) => {
                if let Some((on_gpu, since)) = runs {
                    let waited = since.elapsed();
                    if waited >= (self.hung_when_cancelled_after)(on_gpu, pcm.len()) {
                        warn!(
                            "Speech host: {:.1} s of audio had no text after {:.1} s when a \
                             cancel ended process {process}; it counts as hung",
                            pcm.len() as f64 / SAMPLE_RATE,
                            waited.as_secs_f64()
                        );
                        lock(&self.health).count(&answers);
                        self.rest_after_a_hang(&answers, &Stopped::TimedOut);
                    }
                }
                Err(RunError::Cancelled)
            }
            Err((stopped, task)) => {
                let reason = stopped.reason(task);
                self.settle(process, &answers, &stopped, &reason);
                self.rest_after_a_hang(&answers, &stopped);
                Err(match stopped {
                    Stopped::TimedOut => RunError::TimedOut(reason),
                    _ => RunError::Failed(reason),
                })
            }
        }
    }

    fn cancel(&self) {
        let mut host = lock(&self.host);
        let waited_for = host.run_waits_for;
        if waited_for.is_none()
            || host.running.as_ref().map(|running| running.process) != waited_for
        {
            // No run waits, or its process is gone already.
            return;
        }
        if let Some(running) = host.running.take() {
            info!("Speech host: a cancel ends process {}", running.process);
            // Its end is no failure, and the run it stops isn't one either.
            lock(&self.health).dismissed = running.process;
            lock(&self.current).sink = None;
            running.answers.note(|heard| heard.cancelled = true);
        }
    }

    fn unload(&self) {
        let mut host = lock(&self.host);
        if host.running.is_some() {
            info!("Speech host: letting the model go");
        }
        // Nothing to start again: a run after this has no model.
        host.remembered = None;
        self.dismiss(&mut host);
    }

    fn failing(&self) -> bool {
        let health = lock(&self.health);
        health.rests(false) && health.rests(true)
    }

    fn rests(&self, on_cpu: bool) -> bool {
        lock(&self.health).rests(on_cpu)
    }

    fn forget_failures(&self) {
        let mut health = lock(&self.health);
        health.own_device.worked();
        health.cpu.worked();
    }

    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        let mut host = lock(&self.host);
        let load = host.remembered.clone()?;
        // A process that is gone (a cancel ended it, or it ended by itself)
        // is started again and loads the model again, as for a run; the
        // stream's audio waits for it in the pipe.
        if let Some(reason) = self.hold(&mut host, &load.request).err() {
            warn!("Speech host: no stream on the model for whole recordings ({reason})");
            return None;
        }
        self.begin_in(&mut host, request, updates)
    }
}

#[cfg(test)]
mod tests {
    /// The engine as the port for whole recordings
    /// (`danywhere_core::recognition::RunEngine`), without its helper. Only
    /// that trait is in scope here: `load`, `unload` and `failing` are also
    /// `SpeechEngine`'s names.
    mod without_a_process {
        use crate::speech_host::{lock, HostEngine};
        use danywhere_core::recognition::{LoadRequest, RunEngine, RunError, RunRequest};
        use std::path::PathBuf;
        use std::time::Duration;

        const LIMIT: Duration = Duration::from_secs(30);

        /// An engine without its program, and a load for it.
        fn nothing_to_start() -> (HostEngine, LoadRequest) {
            let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
            let model = PathBuf::from("/no/such/model.gguf");
            let cpu_only = false;
            (
                engine,
                LoadRequest {
                    model,
                    cpu_only,
                    live: false,
                },
            )
        }

        #[test]
        fn without_its_program_a_load_fails_and_the_engine_gives_up_after_two() {
            let (engine, request) = nothing_to_start();
            let reason = engine.load(&request, LIMIT).expect_err("no program").reason;
            assert!(reason.contains("couldn't be started"), "{reason}");
            assert!(!engine.failing(), "one failed start may be chance");
            assert!(engine.load(&request, LIMIT).is_err());
            assert!(engine.failing());
        }

        #[test]
        fn a_run_without_a_loaded_model_fails_and_starts_nothing() {
            let (engine, request) = nothing_to_start();
            let run = || engine.run(&[0.0; 160], &RunRequest::default(), LIMIT);
            let no_model = Err(RunError::Failed("no model is loaded".to_string()));
            assert_eq!(run(), no_model);
            assert_eq!(lock(&engine.host).started, 0);
            assert_eq!(
                lock(&engine.health).own_device.failures(),
                0,
                "no helper failed"
            );
            // A load that failed leaves no model to run with either.
            assert!(engine.load(&request, LIMIT).is_err());
            assert_eq!(run(), no_model);
            assert_eq!(lock(&engine.host).started, 1);
            assert_eq!(
                lock(&engine.health).own_device.failures(),
                1,
                "only the load counts"
            );
        }

        #[test]
        fn cancelling_or_letting_go_of_nothing_is_no_failure() {
            let (engine, _) = nothing_to_start();
            engine.cancel();
            engine.unload();
            engine.cancel();
            assert!(!engine.failing());
            assert_eq!(lock(&engine.host).started, 0);
        }
    }

    /// The engine as the port for whole recordings
    /// (`danywhere_core::recognition::RunEngine`): a load and a run wait
    /// for the helper's answer. Only that trait is in scope here:
    /// `load`, `unload` and `failing` are also `SpeechEngine`'s names.
    #[cfg(unix)]
    mod with_a_process {
        use crate::speech_host::tests::with_a_process::{helper, wait_until, HELLO, LOADED, MODEL};
        use crate::speech_host::{
            encode_frame, lock, run_load_payload, run_payload, HostEngine, TAG_LOAD, TAG_RUN,
        };
        use danywhere_core::helper_rescue::{Failure, Rest};
        use danywhere_core::recognition::{
            LoadRequest, Loaded, RunEngine, RunError, RunRequest, RunText,
        };
        use std::path::PathBuf;
        use std::sync::{mpsc, Arc};
        use std::thread;
        use std::time::{Duration, Instant};
        use tempfile::TempDir;

        /// Long enough for every answer of a script.
        const LIMIT: Duration = Duration::from_secs(30);
        /// A limit a test lets pass.
        const SHORT: Duration = Duration::from_millis(300);
        /// What a load is given whose model a later run has to load again:
        /// long enough for a script's first lines on a busy computer, short
        /// enough for a test to let pass.
        const LOAD_GIVEN: Duration = Duration::from_secs(3);
        /// A run's own limit that no test waits for.
        const A_LONG_RUN: Duration = Duration::from_secs(60);
        /// Long enough for a thread that has nothing left to wait for.
        const A_MOMENT: Duration = Duration::from_millis(100);
        /// A recording; a script doesn't look at its samples.
        const PCM: [f32; 160] = [0.25; 160];
        /// The script line that swallows whatever else the engine
        /// sends, until it closes the helper's input.
        const SWALLOW: &str = "cat > /dev/null";
        /// The script lines that give a script `$n`, the number of this
        /// start of the helper, counted in a file beside it.
        const COUNT_STARTS: &str = "n=$(cat \"$0.starts\" 2>/dev/null || echo 0)\n\
                                    n=$((n + 1))\n\
                                    echo \"$n\" > \"$0.starts\"";

        fn request() -> LoadRequest {
            LoadRequest {
                model: PathBuf::from(MODEL),
                cpu_only: false,
                live: false,
            }
        }

        /// An engine whose helper runs `script`, and the folder the
        /// script lies in, which a test keeps until it ends.
        fn engine_with(script: &str) -> (TempDir, HostEngine) {
            let folder = tempfile::tempdir().unwrap();
            let engine = HostEngine::new(helper(folder.path(), script), None);
            (folder, engine)
        }

        /// The same, with its model loaded.
        fn loaded(script: &str) -> (TempDir, HostEngine) {
            let (folder, engine) = engine_with(script);
            engine.load(&request(), LIMIT).expect("the helper loads");
            (folder, engine)
        }

        /// The script line that reads `bytes` of the helper's input.
        fn read(bytes: usize) -> String {
            format!("head -c {bytes} > /dev/null")
        }

        /// The bytes of the load frame for whole recordings.
        fn load_bytes() -> usize {
            encode_frame(TAG_LOAD, &run_load_payload(&request())).len()
        }

        /// The bytes of run `run`'s frame, with [`PCM`] and no language.
        fn run_bytes(run: u64) -> usize {
            encode_frame(TAG_RUN, &run_payload(run, &RunRequest::default(), &PCM)).len()
        }

        /// The script line that refuses the load with `message`.
        fn load_error(message: &str) -> String {
            format!(r#"echo '{{"event":"error","request":"L","message":"{message}"}}'"#)
        }

        /// The script line that answers run `run` with `text`.
        fn transcript(run: u64, text: &str) -> String {
            format!(r#"echo '{{"event":"transcript","run":{run},"text":"{text}","ms":1}}'"#)
        }

        /// The script line that fails run `run` with `message`.
        fn run_error(run: u64, message: &str) -> String {
            format!(r#"echo '{{"event":"error","request":"R","run":{run},"message":"{message}"}}'"#)
        }

        /// A helper that loads and answers no run.
        fn silent() -> String {
            format!("{HELLO}\n{LOADED}\n{SWALLOW}")
        }

        /// A helper that loads, reads its first run and goes on with
        /// `then` (script lines).
        fn answering(then: &str) -> String {
            format!(
                "{HELLO}\n{LOADED}\n{}\n{then}\n{SWALLOW}",
                read(load_bytes() + run_bytes(1))
            )
        }

        /// A run of [`PCM`] without a language, with time for an answer.
        fn a_run(engine: &HostEngine) -> Result<RunText, RunError> {
            engine.run(&PCM, &RunRequest::default(), LIMIT)
        }

        /// The same in a thread of its own, once it waits for its answer.
        fn a_waiting_run(
            engine: &Arc<HostEngine>,
        ) -> thread::JoinHandle<Result<RunText, RunError>> {
            let its_engine = Arc::clone(engine);
            let run = thread::spawn(move || a_run(&its_engine));
            let waits = || lock(&engine.host).run_waits_for.is_some();
            assert!(wait_until(waits), "the run waits");
            run
        }

        /// A run of [`PCM`] with `limit` of its own, in a thread of its
        /// own: what it gave, or `None` when it still waited after
        /// [`LIMIT`]. A cancel then ends it, so that no test leaves a
        /// thread waiting.
        fn a_run_given(
            engine: &Arc<HostEngine>,
            limit: Duration,
        ) -> Option<Result<RunText, RunError>> {
            let (done, outcome) = mpsc::channel();
            let its_engine = Arc::clone(engine);
            let run = thread::spawn(move || {
                let _ = done.send(its_engine.run(&PCM, &RunRequest::default(), limit));
            });
            let outcome = outcome.recv_timeout(LIMIT).ok();
            if outcome.is_none() {
                engine.cancel();
            }
            run.join().expect("the run's thread");
            outcome
        }

        /// Ends the process of a loaded engine as a cancel does: a run
        /// waits, the cancel ends it. The model stays the engine's to hold.
        fn cancel_a_waiting_run(engine: &Arc<HostEngine>) {
            let waiting = a_waiting_run(engine);
            engine.cancel();
            let cancelled = waiting.join().expect("the run's thread");
            assert_eq!(cancelled, Err(RunError::Cancelled));
            assert!(!process_runs(engine), "the cancel ended the process");
        }

        /// What a run gives that has `text` and no language.
        fn text(text: &str) -> Result<RunText, RunError> {
            Ok(RunText {
                text: text.to_string(),
                language: None,
                last: None,
            })
        }

        /// Why the run failed that ended as `outcome`.
        fn why_failed(outcome: Result<RunText, RunError>) -> String {
            match outcome {
                Err(RunError::Failed(reason) | RunError::TimedOut(reason)) => reason,
                other => panic!("the run should have failed, not {other:?}"),
            }
        }

        fn failures(engine: &HostEngine) -> u32 {
            lock(&engine.health).own_device.failures()
        }

        fn started(engine: &HostEngine) -> u64 {
            lock(&engine.host).started
        }

        fn process_runs(engine: &HostEngine) -> bool {
            lock(&engine.host).running.is_some()
        }

        #[test]
        fn a_load_waits_for_the_model_and_says_what_it_is_loaded_on() {
            // The model takes a moment: the load comes back with it.
            let script = format!("{HELLO}\nsleep 0.2\n{LOADED}\n{SWALLOW}");
            let (_folder, engine) = engine_with(&script);
            let on_what = Loaded {
                provider: "cpu".to_string(),
                device: "fake".to_string(),
                ..Default::default()
            };
            assert_eq!(engine.load(&request(), LIMIT), Ok(on_what.clone()));
            // Asked again for the same model, it keeps its process and
            // answers at once.
            assert_eq!(engine.load(&request(), LIMIT), Ok(on_what));
            assert_eq!(started(&engine), 1);
            assert!(!engine.rests(false));
        }

        #[test]
        fn a_load_the_helper_refuses_fails_with_its_message_and_ends_the_process() {
            let refusal = load_error("no provider loads the model");
            let (_folder, engine) = engine_with(&format!("{HELLO}\n{refusal}\n{SWALLOW}"));
            let reason = engine.load(&request(), LIMIT).expect_err("refused").reason;
            assert!(reason.contains("no provider loads the model"), "{reason}");
            assert!(!process_runs(&engine), "without a model it is ended");
            assert_eq!(failures(&engine), 1);
            assert!(!engine.rests(false));
            // The next load starts it again; refused again, the engine
            // gives up.
            assert!(engine.load(&request(), LIMIT).is_err());
            assert_eq!(started(&engine), 2);
            assert!(engine.rests(false));
            // Each process counted once, wherever its failure was seen.
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 2);
        }

        #[test]
        fn a_helper_that_ends_before_it_loaded_fails_the_load() {
            let (_folder, engine) = engine_with(&format!("{HELLO}\nexit 1"));
            let reason = engine.load(&request(), LIMIT).expect_err("ended").reason;
            assert!(reason.contains("ended"), "{reason}");
            assert!(!process_runs(&engine));
            assert_eq!(failures(&engine), 1);
            // Its end is counted once, by the load or where it was read.
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 1);
        }

        #[test]
        fn a_helper_that_never_answers_fails_the_load_at_its_limit_and_is_ended() {
            let (_folder, engine) = engine_with(&format!("{HELLO}\n{SWALLOW}"));
            let began = Instant::now();
            let reason = engine.load(&request(), SHORT).expect_err("too late").reason;
            assert!(reason.contains("too long"), "{reason}");
            assert!(began.elapsed() >= SHORT && began.elapsed() < LIMIT);
            assert!(!process_runs(&engine), "a helper that hangs is ended");
            assert_eq!(failures(&engine), 1);
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 1, "ending it is no second failure");
        }

        #[test]
        fn a_run_gives_the_text_the_helper_wrote_for_it() {
            let (_folder, engine) = loaded(&answering(concat!(
                r#"echo '{"event":"transcript","run":1,"text":" Heute prüfen wir.","#,
                r#""language":"de","ms":12.5}'"#
            )));
            let text = RunText {
                // As the helper wrote it, its leading space included.
                text: " Heute prüfen wir.".to_string(),
                language: Some("de".to_string()),
                last: None,
            };
            assert_eq!(a_run(&engine), Ok(text));
            assert_eq!((started(&engine), failures(&engine)), (1, 0));
        }

        #[test]
        fn a_run_the_helper_fails_gives_its_message_and_ends_the_process() {
            // An error that names no run (the helper couldn't read the
            // number, or knows no runs) is the waiting run's too.
            let numbered = run_error(1, "the decoder failed");
            let unnumbered = numbered.replace(r#""run":1,"#, "");
            for error in [numbered, unnumbered] {
                let (_folder, engine) = loaded(&answering(&error));
                let reason = why_failed(a_run(&engine));
                assert!(reason.contains("the decoder failed"), "{reason}");
                assert!(!process_runs(&engine), "after a failed run it is ended");
                assert_eq!(failures(&engine), 1);
                assert!(!engine.rests(false), "one failed run may be chance");
            }
        }

        #[test]
        fn an_answer_to_another_run_is_passed_over() {
            let answers = format!("{}\n{}", transcript(7, "fremd"), transcript(1, "Heute"));
            let (_folder, engine) = loaded(&answering(&answers));
            assert_eq!(a_run(&engine), text("Heute"));
        }

        #[test]
        fn a_helper_that_ends_in_the_middle_of_a_run_fails_it() {
            let (_folder, engine) = loaded(&answering("exit 1"));
            let reason = why_failed(a_run(&engine));
            assert!(reason.contains("ended"), "{reason}");
            assert!(!process_runs(&engine));
            assert_eq!(failures(&engine), 1);
        }

        #[test]
        fn a_run_that_takes_too_long_fails_and_ends_the_process() {
            let (_folder, engine) = loaded(&silent());
            let began = Instant::now();
            let reason = why_failed(engine.run(&PCM, &RunRequest::default(), SHORT));
            assert!(reason.contains("too long"), "{reason}");
            assert!(began.elapsed() >= SHORT && began.elapsed() < LIMIT);
            assert!(!process_runs(&engine), "a helper that hangs is ended");
            assert_eq!(failures(&engine), 1);
        }

        /// The person has waited the whole limit for it.
        #[test]
        fn a_run_that_takes_too_long_makes_the_helper_rest_on_its_device_at_once() {
            let (_folder, engine) = loaded(&silent());
            let run = engine.run(&PCM, &RunRequest::default(), SHORT);
            assert!(matches!(run, Err(RunError::TimedOut(_))), "{run:?}");
            assert!(engine.rests(false));
            assert!(!engine.rests(true), "nothing was said of the CPU");
            assert!(!engine.failing(), "it can still run on the CPU");
        }

        #[test]
        fn a_rest_ends_by_itself_and_one_more_failure_begins_the_next() {
            let failing = answering(&run_error(1, "the decoder failed"));
            let (_folder, engine) = engine_with(&failing);
            let rests = Duration::from_millis(400);
            lock(&engine.health).own_device = Rest::of([rests; 3]);
            engine.load(&request(), LIMIT).expect("the helper loads");
            why_failed(a_run(&engine));
            why_failed(a_run(&engine));
            assert!(engine.rests(false));
            assert!(wait_until(|| !engine.rests(false)), "the rest is over");
            why_failed(a_run(&engine));
            assert!(engine.rests(false), "it still fails");
        }

        #[test]
        fn what_works_or_fails_on_the_cpu_says_nothing_of_the_gpu() {
            let on_cpu = LoadRequest {
                cpu_only: true,
                ..request()
            };
            let load = encode_frame(TAG_LOAD, &run_load_payload(&on_cpu)).len();
            // The first two helpers on the CPU fail their run, the third
            // does it.
            let script = format!(
                "{COUNT_STARTS}\n{HELLO}\n{LOADED}\n{}\n\
                 if [ \"$n\" -le 2 ]; then\n{}\nelse\n{}\nfi\n{SWALLOW}",
                read(load + run_bytes(1)),
                run_error(1, "the decoder failed"),
                transcript(1, "Heute"),
            );
            let (_folder, engine) = engine_with(&script);
            lock(&engine.health).own_device.hung(Instant::now());
            assert!(engine.rests(false) && !engine.rests(true));

            engine.load(&on_cpu, LIMIT).expect("it loads on the CPU");
            why_failed(a_run(&engine));
            assert!(!engine.failing(), "one failure there may be chance");
            why_failed(a_run(&engine));
            assert!(engine.failing(), "it rests on both");

            assert_eq!(a_run(&engine), text("Heute"));
            assert!(!engine.rests(true), "it works there");
            assert!(engine.rests(false), "which says nothing of the GPU");
            engine.forget_failures();
            assert!(!engine.rests(false));
        }

        #[test]
        fn a_load_says_how_it_failed() {
            let how = |script: &str, limit| {
                let (_folder, engine) = engine_with(script);
                engine.load(&request(), limit).expect_err("it fails").how
            };
            let refused = load_error("no provider loads the model");
            assert_eq!(
                how(&format!("{HELLO}\n{refused}\n{SWALLOW}"), LIMIT),
                Failure::Refused
            );
            assert_eq!(how(&format!("{HELLO}\nexit 1"), LIMIT), Failure::Broke);
            assert_eq!(
                how(&format!("{HELLO}\n{SWALLOW}"), SHORT),
                Failure::TimedOut
            );
        }

        #[test]
        fn two_runs_that_fail_in_a_row_make_the_engine_give_up() {
            let (_folder, engine) = loaded(&answering(&run_error(1, "the decoder failed")));
            why_failed(a_run(&engine));
            assert!(!engine.rests(false), "one failed run may be chance");
            // The next run starts the helper again. That it loads its
            // model again clears nothing: only a run that succeeds does.
            why_failed(a_run(&engine));
            assert_eq!((started(&engine), failures(&engine)), (2, 2));
            assert!(engine.rests(false));
        }

        #[test]
        fn a_run_that_succeeds_clears_the_failures_before_it() {
            // The first helper fails its run. The second one, which the
            // next run starts, answers that run and fails the one after.
            let script = format!(
                "{COUNT_STARTS}\n{HELLO}\n{LOADED}\n{}\n\
                 if [ \"$n\" = 1 ]; then\n{}\n\
                 else\n{}\n{}\n{}\nfi\n\
                 {SWALLOW}",
                read(load_bytes() + run_bytes(1)),
                run_error(1, "the first helper fails"),
                transcript(1, "Heute"),
                read(run_bytes(2)),
                run_error(2, "the second helper fails later"),
            );
            let (_folder, engine) = loaded(&script);
            why_failed(a_run(&engine));
            assert_eq!(failures(&engine), 1);
            assert_eq!(a_run(&engine), text("Heute"));
            assert_eq!((started(&engine), failures(&engine)), (2, 0));
            why_failed(a_run(&engine));
            assert_eq!(failures(&engine), 1);
            assert!(
                !engine.rests(false),
                "the success cleared the first failure"
            );
        }

        #[test]
        fn a_cancel_ends_the_waiting_run_without_a_failure_and_the_next_run_starts_again() {
            // The first helper never answers its run. The second one,
            // which the run after the cancel starts, does.
            let script = format!(
                "{COUNT_STARTS}\n{HELLO}\n{LOADED}\n\
                 if [ \"$n\" = 2 ]; then\n{}\n{}\nfi\n\
                 {SWALLOW}",
                read(load_bytes() + run_bytes(1)),
                transcript(1, "nach dem Abbruch"),
            );
            let (_folder, engine) = loaded(&script);
            let engine = Arc::new(engine);
            let waiting = a_waiting_run(&engine);
            engine.cancel();
            let cancelled = waiting.join().expect("the run's thread");
            assert_eq!(cancelled, Err(RunError::Cancelled));
            assert!(!process_runs(&engine), "the cancel ended the process");
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 0, "a cancel is no failure");
            assert!(!engine.rests(false));
            // The model is still the engine's to hold: the next run
            // starts the helper again and gets its text.
            assert_eq!(a_run(&engine), text("nach dem Abbruch"));
            assert_eq!(started(&engine), 2);
        }

        /// Someone who waits for a hung helper cancels before the limit: the
        /// next dictation must not wait for the same hang again.
        #[test]
        fn a_cancel_after_a_long_wait_makes_the_helper_rest_where_it_ran() {
            let (_folder, mut engine) = loaded(&silent());
            engine.hung_when_cancelled_after = |_, _| Duration::ZERO;
            let engine = Arc::new(engine);
            cancel_a_waiting_run(&engine);
            assert!(engine.rests(false), "it hung, the person says");
            assert!(!engine.rests(true), "nothing was said of the CPU");
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 1, "counted once");
        }

        /// Without a GPU the helper takes the CPU by itself, where a run may
        /// take longer.
        #[test]
        fn how_long_a_cancelled_run_may_have_taken_goes_by_the_device_the_model_is_on() {
            for (provider, on_gpu) in [("cpu", false), ("metal", true)] {
                let on_it = format!(r#""provider":"{provider}""#);
                let script = silent().replace(r#""provider":"cpu""#, &on_it);
                let (_folder, mut engine) = loaded(&script);
                engine.hung_when_cancelled_after = |on_gpu, _| match on_gpu {
                    true => Duration::ZERO,
                    false => Duration::MAX,
                };
                let engine = Arc::new(engine);
                cancel_a_waiting_run(&engine);
                assert_eq!(engine.rests(false), on_gpu, "{provider}");
            }
        }

        /// The wait for the model has a limit of its own, and a load may
        /// well take long: its cancel says nothing of a hang.
        #[test]
        fn a_cancel_while_a_run_waits_for_the_model_is_no_hang() {
            // The first helper loads, the second one never does.
            let script = format!(
                "{COUNT_STARTS}\n{HELLO}\n\
                 if [ \"$n\" = 1 ]; then\n{LOADED}\nfi\n\
                 {SWALLOW}"
            );
            let (_folder, engine) = loaded(&script);
            let engine = Arc::new(engine);
            cancel_a_waiting_run(&engine);
            let mut engine = Arc::into_inner(engine).expect("no run holds it any more");
            engine.hung_when_cancelled_after = |_, _| Duration::ZERO;
            let engine = Arc::new(engine);
            cancel_a_waiting_run(&engine);
            assert_eq!(started(&engine), 2);
            assert!(!engine.rests(false));
            assert_eq!(failures(&engine), 0);
        }

        #[test]
        fn a_run_that_starts_the_helper_again_waits_for_the_model_as_long_as_its_load_was_given() {
            // The first helper loads and never answers its run. The second
            // one, which the run after the cancel starts, never loads.
            let script = format!(
                "{COUNT_STARTS}\n{HELLO}\n\
                 if [ \"$n\" = 1 ]; then\n{LOADED}\nfi\n\
                 {SWALLOW}"
            );
            let (_folder, engine) = engine_with(&script);
            engine
                .load(&request(), LOAD_GIVEN)
                .expect("the first helper loads");
            let engine = Arc::new(engine);
            cancel_a_waiting_run(&engine);

            // The run's own limit is long. What it waits for the model is
            // what the load was given, and it says what it waited for.
            let began = Instant::now();
            let outcome = a_run_given(&engine, A_LONG_RUN)
                .expect("the run gives up once the load's limit has passed, not later");
            let waited = began.elapsed();
            let reason = why_failed(outcome);
            assert!(reason.contains("too long to load the model"), "{reason}");
            assert!(waited >= LOAD_GIVEN && waited < LIMIT, "{waited:?}");
            assert_eq!(started(&engine), 2);
            assert!(!process_runs(&engine), "a helper that hangs is ended");
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 1, "the cancel was none, the load is one");
        }

        #[test]
        fn a_run_that_starts_the_helper_again_has_its_own_limit_once_the_model_is_loaded() {
            // The first helper loads and never answers its run. The second
            // one takes longer to load than a run is given here, and then
            // answers its run at once.
            let script = format!(
                "{COUNT_STARTS}\n{HELLO}\n\
                 if [ \"$n\" = 1 ]; then\n{LOADED}\n\
                 else\nsleep 4\n{LOADED}\n{}\n{}\nfi\n\
                 {SWALLOW}",
                read(load_bytes() + run_bytes(1)),
                transcript(1, "nach dem Neuladen"),
            );
            let (_folder, engine) = engine_with(&script);
            engine
                .load(&request(), LIMIT)
                .expect("the first helper loads");
            let engine = Arc::new(engine);
            cancel_a_waiting_run(&engine);

            // Three seconds for the run itself: the model's second load takes
            // more, and takes none of it.
            let outcome = a_run_given(&engine, Duration::from_secs(3));
            assert_eq!(outcome, Some(text("nach dem Neuladen")));
            assert_eq!((started(&engine), failures(&engine)), (2, 0));
        }

        #[test]
        fn a_cancel_without_a_waiting_run_leaves_the_process_alone() {
            let (_folder, engine) = loaded(&answering(&transcript(1, "Heute")));
            engine.cancel();
            assert!(process_runs(&engine));
            assert_eq!(a_run(&engine), text("Heute"));
            assert_eq!(started(&engine), 1);
        }

        #[test]
        fn letting_the_model_go_forgets_it_and_a_run_after_that_fails() {
            let (_folder, engine) = loaded(&silent());
            engine.unload();
            assert!(!process_runs(&engine));
            assert_eq!(why_failed(a_run(&engine)), "no model is loaded");
            assert_eq!(started(&engine), 1, "nothing starts for a model let go");
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 0);
        }

        #[test]
        fn letting_the_model_go_ends_a_waiting_run_as_failed_and_counts_no_failure() {
            let (_folder, engine) = loaded(&silent());
            let engine = Arc::new(engine);
            let waiting = a_waiting_run(&engine);
            engine.unload();
            let reason = why_failed(waiting.join().expect("the run's thread"));
            assert!(reason.contains("let go"), "{reason}");
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 0);
            assert!(!engine.rests(false));
        }

        #[test]
        fn another_model_or_another_device_gets_a_process_of_its_own() {
            let (_folder, engine) = loaded(&silent());
            let mut another = request();
            another.cpu_only = true;
            engine.load(&another, LIMIT).expect("it loads on the CPU");
            assert_eq!(started(&engine), 2);
            another.model = PathBuf::from("/models/another.gguf");
            engine.load(&another, LIMIT).expect("another model loads");
            assert_eq!(started(&engine), 3);
            thread::sleep(A_MOMENT);
            assert!(
                !engine.rests(false),
                "the ones before were ended on purpose"
            );
        }

        #[test]
        fn a_run_replaces_a_helper_whose_output_closed_before_its_process_has_ended() {
            // The first helper loads, closes its output and stays: what a
            // helper that ends looks like in the moment between the end of
            // its output and the system having the end of its process. The
            // second one, which the run must start, answers the run.
            let script = format!(
                "{COUNT_STARTS}\n{HELLO}\n{LOADED}\n\
                 if [ \"$n\" = 1 ]; then\nexec >&-\n\
                 else\n{}\n{}\nfi\n\
                 {SWALLOW}",
                read(load_bytes() + run_bytes(1)),
                transcript(1, "Heute"),
            );
            let (_folder, engine) = loaded(&script);
            assert!(
                wait_until(|| {
                    lock(&engine.host)
                        .running
                        .as_ref()
                        .is_some_and(|running| lock(&running.answers.heard).ended)
                }),
                "the first helper closed its output"
            );
            assert!(
                lock(&engine.host)
                    .running
                    .as_mut()
                    .is_some_and(|running| matches!(running.child.try_wait(), Ok(None))),
                "the first process still runs"
            );
            // Nothing is read from it any more, so the dictation starts a
            // new process before sending the recording, instead of failing
            // on the old one.
            assert_eq!(a_run(&engine), text("Heute"));
            assert_eq!(started(&engine), 2, "the run starts the helper again");
            assert_eq!(failures(&engine), 0, "replacing it is no failure");
        }

        #[test]
        fn a_load_replaces_a_helper_whose_output_closed_before_its_process_has_ended() {
            // The first helper loads, closes its output and stays; the
            // second one loads and stays open.
            let script = format!(
                "{COUNT_STARTS}\n{HELLO}\n{LOADED}\n\
                 if [ \"$n\" = 1 ]; then\nexec >&-\nfi\n\
                 {SWALLOW}"
            );
            let (_folder, engine) = loaded(&script);
            assert!(
                wait_until(|| {
                    lock(&engine.host)
                        .running
                        .as_ref()
                        .is_some_and(|running| lock(&running.answers.heard).ended)
                }),
                "the first helper closed its output"
            );
            assert!(
                lock(&engine.host)
                    .running
                    .as_mut()
                    .is_some_and(|running| matches!(running.child.try_wait(), Ok(None))),
                "the first process still runs"
            );
            engine.load(&request(), LIMIT).expect("the next load works");
            assert_eq!(started(&engine), 2, "the next load starts the helper again");
            assert_eq!(failures(&engine), 0, "replacing it is no failure");
        }
    }
}
