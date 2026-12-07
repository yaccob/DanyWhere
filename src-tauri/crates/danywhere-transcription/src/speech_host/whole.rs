//! DanyWhere: the helper process `danywhere-live-host` as the port for whole
//! recordings (`danywhere_core::recognition::RunEngine`), beside the port
//! for streams in the module above, which holds the process and its
//! protocol. Not built yet: a load and a run answer that they can't.

use std::time::Duration;

use danywhere_core::recognition::{LoadRequest, Loaded, RunError, RunRequest, RunText};

use super::{lock, HostEngine, FAILURES_BEFORE_GIVING_UP};

/// How much longer a run may take that first has to start the helper and
/// load the model again (a cancel ended the process, or it ended by
/// itself): what a load is given.
pub const RELOAD_LIMIT: Duration = Duration::from_secs(180);

/// What a load and a run answer until the port is built.
const NOT_BUILT: &str = "the helper runs no whole recordings yet";

// The port for whole recordings. `load`, `unload` and `failing` are also
// `SpeechEngine`'s names, so this trait is named by its path and imported
// nowhere in this module: with both in scope `engine.load(…)` is ambiguous.
impl danywhere_core::recognition::RunEngine for HostEngine {
    fn load(&self, _request: &LoadRequest, _limit: Duration) -> Result<Loaded, String> {
        Err(NOT_BUILT.to_string())
    }

    fn run(
        &self,
        _pcm: &[f32],
        _request: &RunRequest,
        _limit: Duration,
    ) -> Result<RunText, RunError> {
        Err(RunError::Failed(NOT_BUILT.to_string()))
    }

    fn cancel(&self) {}

    fn unload(&self) {}

    fn failing(&self) -> bool {
        lock(&self.health).failures >= FAILURES_BEFORE_GIVING_UP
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

        const LIMIT: Duration = Duration::from_secs(5);

        /// An engine without its program, and a load for it.
        fn nothing_to_start() -> (HostEngine, LoadRequest) {
            let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
            let model = PathBuf::from("/no/such/model.gguf");
            let cpu_only = false;
            (engine, LoadRequest { model, cpu_only })
        }

        #[test]
        fn without_its_program_a_load_fails_and_the_engine_gives_up_after_two() {
            let (engine, request) = nothing_to_start();
            let reason = engine.load(&request, LIMIT).expect_err("no program");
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
            assert_eq!(lock(&engine.health).failures, 0, "no helper failed");
            // A load that failed leaves no model to run with either.
            assert!(engine.load(&request, LIMIT).is_err());
            assert_eq!(run(), no_model);
            assert_eq!(lock(&engine.host).started, 1);
            assert_eq!(lock(&engine.health).failures, 1, "only the load counts");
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
        use danywhere_core::recognition::{
            LoadRequest, Loaded, RunEngine, RunError, RunRequest, RunText,
        };
        use std::path::PathBuf;
        use std::sync::Arc;
        use std::thread;
        use std::time::{Duration, Instant};
        use tempfile::TempDir;

        /// Long enough for every answer of a script.
        const LIMIT: Duration = Duration::from_secs(5);
        /// A limit a test lets pass.
        const SHORT: Duration = Duration::from_millis(300);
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

        /// What a run gives that has `text` and no language.
        fn text(text: &str) -> Result<RunText, RunError> {
            Ok(RunText {
                text: text.to_string(),
                language: None,
            })
        }

        /// Why the run failed that ended as `outcome`.
        fn why_failed(outcome: Result<RunText, RunError>) -> String {
            match outcome {
                Err(RunError::Failed(reason)) => reason,
                other => panic!("the run should have failed, not {other:?}"),
            }
        }

        fn failures(engine: &HostEngine) -> u32 {
            lock(&engine.health).failures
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
            };
            assert_eq!(engine.load(&request(), LIMIT), Ok(on_what.clone()));
            // Asked again for the same model, it keeps its process and
            // answers at once.
            assert_eq!(engine.load(&request(), LIMIT), Ok(on_what));
            assert_eq!(started(&engine), 1);
            assert!(!engine.failing());
        }

        #[test]
        fn a_load_the_helper_refuses_fails_with_its_message_and_ends_the_process() {
            let refusal = load_error("no provider loads the model");
            let (_folder, engine) = engine_with(&format!("{HELLO}\n{refusal}\n{SWALLOW}"));
            let reason = engine.load(&request(), LIMIT).expect_err("refused");
            assert!(reason.contains("no provider loads the model"), "{reason}");
            assert!(!process_runs(&engine), "without a model it is ended");
            assert_eq!(failures(&engine), 1);
            assert!(!engine.failing());
            // The next load starts it again; refused again, the engine
            // gives up.
            assert!(engine.load(&request(), LIMIT).is_err());
            assert_eq!(started(&engine), 2);
            assert!(engine.failing());
            // Each process counted once, wherever its failure was seen.
            thread::sleep(A_MOMENT);
            assert_eq!(failures(&engine), 2);
        }

        #[test]
        fn a_helper_that_ends_before_it_loaded_fails_the_load() {
            let (_folder, engine) = engine_with(&format!("{HELLO}\nexit 1"));
            let reason = engine.load(&request(), LIMIT).expect_err("ended");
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
            let reason = engine.load(&request(), SHORT).expect_err("too late");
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
                assert!(!engine.failing(), "one failed run may be chance");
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

        #[test]
        fn two_runs_that_fail_in_a_row_make_the_engine_give_up() {
            let (_folder, engine) = loaded(&answering(&run_error(1, "the decoder failed")));
            why_failed(a_run(&engine));
            assert!(!engine.failing(), "one failed run may be chance");
            // The next run starts the helper again. That it loads its
            // model again clears nothing: only a run that succeeds does.
            why_failed(a_run(&engine));
            assert_eq!((started(&engine), failures(&engine)), (2, 2));
            assert!(engine.failing());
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
            assert!(!engine.failing(), "the success cleared the first failure");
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
            assert!(!engine.failing());
            // The model is still the engine's to hold: the next run
            // starts the helper again and gets its text.
            assert_eq!(a_run(&engine), text("nach dem Abbruch"));
            assert_eq!(started(&engine), 2);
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
            assert!(!engine.failing());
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
            assert!(!engine.failing(), "the ones before were ended on purpose");
        }
    }
}
