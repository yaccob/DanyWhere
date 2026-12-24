//! DanyWhere: the helper process `danywhere-live-host` as the identifier of
//! a recording's spoken language, beside the ports for streams and for
//! whole recordings, which the module above holds the process for.
//!
//! The process loads the identifier (SpeechBrain's VoxLingua107 ECAPA-TDNN,
//! a folder of files) as it loads a model for whole recordings, on the CPU,
//! and answers each request `I` with every language it tells apart and its
//! probability. Which of them the person speaks is the caller's to choose
//! (`crate::language_detection`). A request waits for the process's answer
//! as a run does, on the process's `Answers` alone; a process that failed,
//! hung or ended by itself is ended and counts as one failure, and the next
//! request starts it again.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use danywhere_core::recognition::LoadRequest;
use log::debug;

use super::whole::{Stopped, TO_LOAD};
use super::{encode_frame, lock, HostEngine, SAMPLE_RATE};

/// Identifies a recording's spoken language; the payload is laid out as a
/// run's (`R`): the length of a JSON object, the object with the request's
/// number, and the samples.
pub const TAG_IDENTIFY: u8 = b'I';

/// What a request for the spoken language waits for.
const TO_IDENTIFY: &str = "identify the spoken language";

/// A helper's answer to a request for the spoken language.
pub(super) struct LanguageAnswer {
    /// The request it names. An error names none when the helper couldn't
    /// read the request's number; it is the waiting request's all the
    /// same, since a process answers one request at a time.
    pub(super) request: Option<u64>,
    /// Every language with its probability, or the helper's message.
    pub(super) result: Result<Vec<(String, f32)>, String>,
}

/// An identify frame's payload: the length of its JSON object as a
/// little-endian `i32`, the object with the request's number (a process
/// counts its requests and runs together, from 1), then `pcm` as
/// little-endian `f32` samples.
pub fn identify_payload(request: u64, pcm: &[f32]) -> Vec<u8> {
    let head = serde_json::json!({ "run": request })
        .to_string()
        .into_bytes();
    let mut payload = Vec::with_capacity(4 + head.len() + pcm.len() * 4);
    // The helper reads the length as an `i32`; the object is a few bytes.
    payload.extend_from_slice(&(head.len() as i32).to_le_bytes());
    payload.extend_from_slice(&head);
    payload.extend(pcm.iter().flat_map(|sample| sample.to_le_bytes()));
    payload
}

impl HostEngine {
    /// Every language the identifier in the folder `identifier` tells apart
    /// in `speech` (16 kHz mono), with its probability over all of them.
    /// The process loads the identifier on the CPU in `load_limit` when it
    /// doesn't hold it yet; the answer then has `limit`. `Err` with the
    /// reason when there is none, which counts as one failure unless the
    /// engine let the identifier go meanwhile.
    pub fn identify(
        &self,
        identifier: &Path,
        speech: &[f32],
        load_limit: Duration,
        limit: Duration,
    ) -> Result<Vec<(String, f32)>, String> {
        let began = Instant::now();
        let request = LoadRequest {
            model: identifier.to_path_buf(),
            cpu_only: true,
            // An identifier has no live path.
            live: false,
        };
        let (process, answers, frames, number) = {
            let mut host = lock(&self.host);
            let (running, _) = self.hold(&mut host, &request)?;
            // Requests and runs are counted together: a process holds one
            // model and answers one of them at a time.
            running.runs += 1;
            (
                running.process,
                Arc::clone(&running.answers),
                running.frames.clone(),
                running.runs,
            )
        };
        // A process that holds the identifier already answers at once.
        let outcome = answers
            .wait(began + load_limit, |heard| heard.loaded.clone())
            .map_err(|stopped| (stopped, TO_LOAD))
            .and_then(|_| {
                let deadline = Instant::now() + limit;
                let frame = encode_frame(TAG_IDENTIFY, &identify_payload(number, speech));
                if frames.send(frame).is_err() {
                    // The writer is gone: the helper's input closed under it.
                    let stopped = lock(&answers.heard).stopped();
                    return Err((stopped.unwrap_or(Stopped::Ended), TO_IDENTIFY));
                }
                answers
                    .wait(deadline, |heard| match heard.language.take() {
                        Some(answer)
                            if answer.request.is_none() || answer.request == Some(number) =>
                        {
                            Some(answer.result)
                        }
                        // An answer to another request: none waits for it.
                        _ => None,
                    })
                    .map_err(|stopped| (stopped, TO_IDENTIFY))
            });
        match outcome {
            Ok(languages) => {
                lock(&self.health).on(answers.on_cpu).worked();
                debug!(
                    "speech host: request {number} of process {process}: {:.2} s of speech in \
                     {:.0} ms",
                    speech.len() as f64 / SAMPLE_RATE,
                    began.elapsed().as_secs_f64() * 1000.0
                );
                Ok(languages)
            }
            Err((stopped, task)) => {
                let reason = stopped.reason(task);
                self.settle(process, &answers, &stopped, &reason);
                Err(reason)
            }
        }
    }

    /// Lets the identifier go: its process ends, which is no failure, and
    /// the failures counted so far are forgotten, so that the next request
    /// tries the helper again.
    pub fn let_identifier_go(&self) {
        let mut host = lock(&self.host);
        self.dismiss(&mut host);
        lock(&self.health).cpu.worked();
    }

    /// Whether requests keep failing: two in a row did, the identifier
    /// wasn't let go since, and its rest isn't over
    /// (`danywhere_core::helper_rescue::Rest`). It runs on the CPU.
    pub fn identifier_failing(&self) -> bool {
        lock(&self.health).rests(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floats(bytes: &[u8]) -> Vec<f32> {
        let (whole, rest) = bytes.as_chunks::<4>();
        assert!(rest.is_empty(), "whole floats");
        whole.iter().map(|b| f32::from_le_bytes(*b)).collect()
    }

    #[test]
    fn a_request_goes_out_as_its_objects_length_the_object_and_the_floats() {
        let payload = identify_payload(3, &[0.25, -1.0]);
        let head = i32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
        let object: serde_json::Value = serde_json::from_slice(&payload[4..4 + head]).unwrap();
        assert_eq!(object, serde_json::json!({ "run": 3 }));
        assert_eq!(floats(&payload[4 + head..]), [0.25, -1.0]);
    }

    /// The identifier in a process of the helper, which a script plays.
    #[cfg(unix)]
    mod with_a_process {
        use super::*;
        use crate::speech_host::tests::with_a_process::{helper, HELLO, LOADED};
        use crate::speech_host::{run_load_payload, TAG_LOAD};
        use std::path::PathBuf;
        use tempfile::TempDir;

        const FOLDER: &str = "/models/voxlingua107-ecapa-0253049ae131";
        /// Long enough for every answer of a script.
        const LIMIT: Duration = Duration::from_secs(30);
        /// A limit a test lets pass.
        const SHORT: Duration = Duration::from_millis(300);
        /// Speech; a script doesn't look at its samples.
        const SPEECH: [f32; 160] = [0.25; 160];
        /// The script line that swallows whatever else the engine sends.
        const SWALLOW: &str = "cat > /dev/null";

        fn engine_with(script: &str) -> (TempDir, HostEngine) {
            let folder = tempfile::tempdir().unwrap();
            let engine = HostEngine::new(helper(folder.path(), script), None);
            (folder, engine)
        }

        /// The bytes of the load frame: the identifier's folder, on the CPU,
        /// without the live path.
        fn load_bytes() -> usize {
            let request = LoadRequest {
                model: PathBuf::from(FOLDER),
                cpu_only: true,
                live: false,
            };
            encode_frame(TAG_LOAD, &run_load_payload(&request)).len()
        }

        fn request_bytes(request: u64) -> usize {
            encode_frame(TAG_IDENTIFY, &identify_payload(request, &SPEECH)).len()
        }

        fn read(bytes: usize) -> String {
            format!("head -c {bytes} > /dev/null")
        }

        fn languages(request: u64) -> String {
            format!(
                r#"echo '{{"event":"language","run":{request},"languages":[{{"code":"de","p":0.7}},{{"code":"en","p":0.25}},{{"code":"fr","p":0.05}}],"ms":3}}'"#
            )
        }

        fn identify(engine: &HostEngine, limit: Duration) -> Result<Vec<(String, f32)>, String> {
            engine.identify(Path::new(FOLDER), &SPEECH, LIMIT, limit)
        }

        fn expected() -> Vec<(String, f32)> {
            vec![
                ("de".to_string(), 0.7),
                ("en".to_string(), 0.25),
                ("fr".to_string(), 0.05),
            ]
        }

        #[test]
        fn the_helper_names_every_language_with_its_probability() {
            let script = format!(
                "{HELLO}\n{LOADED}\n{}\n{}\n{SWALLOW}",
                read(load_bytes() + request_bytes(1)),
                languages(1)
            );
            let (_folder, engine) = engine_with(&script);
            assert_eq!(identify(&engine, LIMIT), Ok(expected()));
            assert!(!engine.identifier_failing());
        }

        #[test]
        fn a_second_request_goes_to_the_process_that_holds_the_identifier() {
            let script = format!(
                "{HELLO}\n{LOADED}\n{}\n{}\n{}\n{}\n{SWALLOW}",
                read(load_bytes() + request_bytes(1)),
                languages(1),
                read(request_bytes(2)),
                languages(2)
            );
            let (_folder, engine) = engine_with(&script);
            assert_eq!(identify(&engine, LIMIT), Ok(expected()));
            assert_eq!(identify(&engine, LIMIT), Ok(expected()));
            assert_eq!(lock(&engine.host).started, 1);
        }

        #[test]
        fn a_refused_request_fails_ends_its_process_and_counts_once() {
            let script = format!(
                "{HELLO}\n{LOADED}\n{}\n{}\n{SWALLOW}",
                read(load_bytes() + request_bytes(1)),
                r#"echo '{"event":"error","request":"I","run":1,"message":"no identifier"}'"#
            );
            let (_folder, engine) = engine_with(&script);
            let reason = identify(&engine, LIMIT).expect_err("refused");
            assert!(reason.contains("no identifier"), "{reason}");
            assert!(lock(&engine.host).running.is_none(), "the process ended");
            assert_eq!(lock(&engine.health).cpu.failures(), 1);
            assert!(!engine.identifier_failing(), "one failure may be chance");
        }

        #[test]
        fn a_helper_that_never_answers_fails_once_the_limit_passed() {
            let script = format!("{HELLO}\n{LOADED}\n{SWALLOW}");
            let (_folder, engine) = engine_with(&script);
            let reason = identify(&engine, SHORT).expect_err("no answer");
            assert!(reason.contains("took too long"), "{reason}");
            assert!(identify(&engine, SHORT).is_err());
            assert!(engine.identifier_failing(), "two in a row");
            // Letting the identifier go forgets them.
            engine.let_identifier_go();
            assert!(!engine.identifier_failing());
        }

        #[test]
        fn letting_the_identifier_go_ends_its_process_and_is_no_failure() {
            let script = format!(
                "{HELLO}\n{LOADED}\n{}\n{}\n{SWALLOW}",
                read(load_bytes() + request_bytes(1)),
                languages(1)
            );
            let (_folder, engine) = engine_with(&script);
            assert!(identify(&engine, LIMIT).is_ok());
            engine.let_identifier_go();
            assert!(lock(&engine.host).running.is_none());
            assert_eq!(lock(&engine.health).cpu.failures(), 0);
        }

        #[test]
        fn without_its_program_a_request_fails_and_starts_nothing_that_runs() {
            let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
            let reason = identify(&engine, LIMIT).expect_err("no program");
            assert!(reason.contains("couldn't be started"), "{reason}");
        }
    }
}
