//! DanyWhere: a DanyWhere server's runs of whole recordings, as the core's
//! `RunEngine` (`danywhere_core::recognition`).
//!
//! The server holds its models itself, so loading one here is asking
//! whether it offers the model; nothing is loaded on this computer. A run
//! sends the audio once and waits for its text.
//!
//! **What a run asks for beside its language** (the word lists, translating,
//! a second try at what looks failed) goes along only where the server's
//! offer says the model's engine passes it on, and the word lists only
//! within the protocol's limits (`danywhere_core::server_protocol`). So a
//! server from before these wishes is sent, character for character, the
//! run it always was.
//!
//! **When the connection goes.** A run whose session ends before its answer
//! is sent again, once the link has a new session, and so is a run that
//! finds no session at its start. From the moment the connection is found
//! gone, the new session and the answer have three seconds ([`RECOVER`]);
//! after that the run fails, and whoever asked runs the same audio on this
//! computer. A run the server itself fails is not sent again.
//!
//! **A cancel** ends the wait at once and tells the server, which drops the
//! run's text; it stops no engine there.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::recognition::{LoadRequest, Loaded, RunEngine, RunError, RunRequest, RunText};
use danywhere_core::server_protocol::{
    audio_message, fit_vocabulary, AudioHead, AudioKind, RunWishes,
};
use tokio::sync::{oneshot, watch};
use tokio::time::Instant;

use super::link::{Command, RunReply};
use super::{LinkState, ServerClient};

/// How long a new session and the answer may take, from the moment a run
/// finds its connection gone.
pub const RECOVER: Duration = Duration::from_secs(3);

/// How often a run that waits for a session asks the link to dial now: the
/// link's own attempts grow further apart than a run can wait.
const HURRY: Duration = Duration::from_millis(250);

fn failed(reason: impl Into<String>) -> RunError {
    RunError::Failed(reason.into())
}

/// The number of the session that is open; `None` while none is.
fn open_session(client: &ServerClient) -> Option<u64> {
    let status = client.0.status.borrow();
    matches!(status.state, LinkState::Connected(_)).then_some(status.sessions)
}

/// Waits until a session is open, `by` at the latest, and has the link dial
/// meanwhile; the session's number. `None` at once while no server is set:
/// none will come.
async fn session_by(client: &ServerClient, by: Instant) -> Option<u64> {
    let mut status = client.0.status.clone();
    // At a steady pace, whatever the link says meanwhile: each attempt that
    // fails is news of the link's, and asking again on each would dial
    // without a pause.
    let mut hurry = tokio::time::interval(HURRY);
    loop {
        tokio::select! {
            settled = status.wait_for(|now| {
                matches!(now.state, LinkState::Connected(_) | LinkState::Off)
            }) => {
                return settled.ok().and_then(|now| {
                    matches!(now.state, LinkState::Connected(_)).then_some(now.sessions)
                });
            }
            _ = hurry.tick() => {
                let _ = client.0.commands.send(Command::Hurry);
            }
            () = tokio::time::sleep_until(by) => return None,
        }
    }
}

/// Waits until the link says that the session `session` is over, `by` at
/// the latest: a run whose reply was dropped knows it a moment before the
/// link's state does.
async fn session_over(client: &ServerClient, session: u64, by: Instant) {
    let mut status = client.0.status.clone();
    let over = status
        .wait_for(|now| !(matches!(now.state, LinkState::Connected(_)) && now.sessions == session));
    let _ = tokio::time::timeout_at(by, over).await;
}

struct Inner {
    client: ServerClient,
    /// The model the server holds for this engine, by its id in the
    /// catalog; `None` until one is loaded, and after it is let go.
    held: Mutex<Option<String>>,
    /// Counts the cancels: a run stops when it changes.
    cancels: watch::Sender<u64>,
}

/// A server's runs of whole recordings.
#[derive(Clone)]
pub struct ServerRuns(Arc<Inner>);

impl ServerClient {
    /// The server's runs of whole recordings, as the core's `RunEngine`.
    pub fn runs(&self) -> ServerRuns {
        ServerRuns(Arc::new(Inner {
            client: self.clone(),
            held: Mutex::new(None),
            cancels: watch::channel(0).0,
        }))
    }
}

impl ServerRuns {
    fn held(&self) -> Option<String> {
        self.0
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Where a run sees a cancel that comes from now on; one that came
    /// before is none of its.
    pub(crate) fn cancels(&self) -> watch::Receiver<u64> {
        let mut cancels = self.0.cancels.subscribe();
        cancels.borrow_and_update();
        cancels
    }

    /// What `request` asks of the server's model `model` beside its
    /// language, in the session that is open now: only what the server's
    /// offer says the model's engine passes on, and the word lists within
    /// the protocol's limits. A server from before these wishes offers none
    /// of them and is sent the run it always was; and a server sees no more
    /// of a list than a model can use.
    fn wishes(&self, model: &str, request: &RunRequest) -> RunWishes {
        let LinkState::Connected(hello) = self.0.client.state() else {
            return RunWishes::default();
        };
        let Some(offered) = hello.models.iter().find(|offered| offered.id == model) else {
            return RunWishes::default();
        };
        RunWishes {
            vocabulary: if offered.vocabulary {
                fit_vocabulary(&request.vocabulary)
            } else {
                Vec::new()
            },
            translate: request.translate && offered.translate,
            // An engine that passes word lists on takes this wish too.
            retry: request.retry_failed && offered.vocabulary,
        }
    }

    /// Runs `pcm` with the server's model `model` and waits for its text,
    /// `limit` at most; `cancels` is [`cancels`](Self::cancels), taken when
    /// the run was asked for.
    pub(crate) async fn run_with(
        &self,
        model: &str,
        pcm: &[f32],
        request: &RunRequest,
        limit: Duration,
        mut cancels: watch::Receiver<u64>,
    ) -> Result<RunText, RunError> {
        let client = &self.0.client;
        let give_up = Instant::now() + limit;
        // Set when the connection is found gone: the new session and the
        // answer must be there by then.
        let mut recover_by: Option<Instant> = None;
        loop {
            let session = match open_session(client) {
                Some(session) => session,
                None => {
                    let by = *recover_by.get_or_insert_with(|| Instant::now() + RECOVER);
                    tokio::select! {
                        session = session_by(client, by.min(give_up)) => match session {
                            Some(session) => session,
                            None => {
                                return Err(failed(
                                    "no session with the server within three seconds",
                                ));
                            }
                        },
                        _ = cancels.changed() => return Err(RunError::Cancelled),
                    }
                }
            };
            let id = client.next_id();
            let head = AudioHead {
                kind: AudioKind::Run,
                id,
            };
            let (reply, answer) = oneshot::channel();
            let _ = client.0.commands.send(Command::Run {
                id,
                model: model.to_string(),
                language: request.language.clone(),
                // Asked anew for each session: a run that is sent again
                // may reach a server that offers something else.
                wishes: self.wishes(model, request),
                audio: audio_message(head, pcm),
                reply,
            });
            let by = recover_by.map_or(give_up, |by| by.min(give_up));
            tokio::select! {
                answer = answer => match answer {
                    Ok(RunReply::Done { text, language }) => {
                        return Ok(RunText { text, language });
                    }
                    Ok(RunReply::Failed(code)) => {
                        return Err(failed(format!("the server ran nothing ({code:?})")));
                    }
                    // The session ended with the run unanswered: once more
                    // in a new one, if it comes in time.
                    Err(_) => {
                        let by = *recover_by.get_or_insert_with(|| Instant::now() + RECOVER);
                        session_over(client, session, by.min(give_up)).await;
                    }
                },
                _ = cancels.changed() => {
                    let _ = client.0.commands.send(Command::Cancel { id });
                    return Err(RunError::Cancelled);
                }
                () = tokio::time::sleep_until(by) => {
                    let _ = client.0.commands.send(Command::Cancel { id });
                    return Err(failed(if recover_by.is_some() {
                        "no answer within three seconds after the connection to the server was lost"
                    } else {
                        "the server took longer than the run may"
                    }));
                }
            }
        }
    }

    /// Runs `task` where the client's tasks run and waits for it here. The
    /// engine's callers are threads that wait: the stream worker's, and for
    /// a recording that isn't cut into pieces the thread that transcribes
    /// it, which is one of the app's runtime. The task must not wait for
    /// such a thread in turn, so it runs on the client's own
    /// (`ServerClient::start`).
    fn wait_for<T: Send + 'static>(
        &self,
        task: impl std::future::Future<Output = T> + Send + 'static,
    ) -> Option<T> {
        let (done, answer) = std::sync::mpsc::channel();
        self.0.client.0.tasks.spawn(async move {
            let _ = done.send(task.await);
        });
        answer.recv().ok()
    }
}

impl RunEngine for ServerRuns {
    /// Asks whether the server offers the model of the file `request`
    /// names, for whole recordings; nothing is loaded anywhere. While a
    /// server is set and no session is open (the app just started, or the
    /// connection went), it waits for one, [`RECOVER`] at most.
    fn load(&self, request: &LoadRequest, _limit: Duration) -> Result<Loaded, String> {
        let file = request
            .model
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let Some(model) = danywhere_core::catalog::catalog_id_of_file(file) else {
            return Err(format!("no model of the catalog has the file '{file}'"));
        };
        let client = self.0.client.clone();
        if open_session(&client).is_none() && client.state() != LinkState::Off {
            let waiting = client.clone();
            let _ =
                self.wait_for(async move { session_by(&waiting, Instant::now() + RECOVER).await });
        }
        let LinkState::Connected(hello) = client.state() else {
            return Err("no session with a DanyWhere server is open".to_string());
        };
        let Some(offered) = hello
            .models
            .iter()
            .find(|offered| offered.id == model && offered.whole)
        else {
            return Err(format!(
                "the server '{}' doesn't offer the model {model} for whole recordings",
                hello.server
            ));
        };
        // What the server's engine passes on to the model, as its offer
        // says; a server from before the wishes says nothing, which is
        // neither.
        let (takes_vocabulary, translates) = (offered.vocabulary, offered.translate);
        *self.0.held.lock().unwrap_or_else(PoisonError::into_inner) = Some(model.to_string());
        Ok(Loaded {
            provider: "server".to_string(),
            device: hello.server,
            takes_vocabulary,
            translates,
        })
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        let Some(model) = self.held() else {
            return Err(failed("the server holds no model for this engine"));
        };
        // Before the task starts: a cancel from here on is this run's.
        let cancels = self.cancels();
        let runs = self.clone();
        let pcm = pcm.to_vec();
        let request = request.clone();
        self.wait_for(async move { runs.run_with(&model, &pcm, &request, limit, cancels).await })
            .unwrap_or_else(|| Err(failed("the run's task ended without an answer")))
    }

    fn cancel(&self) {
        self.0.cancels.send_modify(|count| *count += 1);
    }

    fn unload(&self) {
        *self.0.held.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn failing(&self) -> bool {
        self.0.client.failing()
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{
        client, connected, offer, target, until, Arrivals, Guest, MemoryDial, Said, PREVIEW, TEXT,
    };
    use super::*;
    use std::path::PathBuf;

    use danywhere_core::server_protocol::{
        AudioHead, AudioKind, ClientMessage, ErrorCode, OfferedModel, OpId, RunWishes,
        ServerMessage, MAX_VOCABULARY_TERMS,
    };
    use danywhere_core::speech_engine::{SpeechEngine, StreamRequest};
    use tokio::task::JoinHandle;
    use tokio::time::Instant;

    /// The catalog's file of [`TEXT`], somewhere on this computer.
    const FILE: &str = "/models/parakeet-ultra-Q8_0.gguf";
    /// A second of audio.
    const SAMPLES: usize = 16_000;
    const LIMIT: Duration = Duration::from_secs(30);

    type Running = JoinHandle<Result<RunText, RunError>>;

    /// A run of a second of German audio, under way in a task.
    fn start(runs: &ServerRuns, limit: Duration) -> Running {
        let runs = runs.clone();
        let cancels = runs.cancels();
        tokio::spawn(async move {
            runs.run_with(TEXT, &vec![0.25; SAMPLES], &german(), limit, cancels)
                .await
        })
    }

    /// A German run that asks for nothing else.
    fn german() -> RunRequest {
        RunRequest {
            language: Some("de".to_string()),
            ..Default::default()
        }
    }

    /// The run's request as `guest` gets it: its number.
    async fn asked(guest: &mut Guest) -> OpId {
        let Said::Text(ClientMessage::Run {
            id,
            model,
            language,
            ..
        }) = guest.next().await
        else {
            panic!("a run is asked for first");
        };
        assert_eq!(model, TEXT);
        assert_eq!(language.as_deref(), Some("de"));
        let head = AudioHead {
            kind: AudioKind::Run,
            id,
        };
        assert_eq!(guest.next().await, Said::Audio(head, SAMPLES));
        id
    }

    fn done(id: OpId, text: &str) -> ServerMessage {
        ServerMessage::RunDone {
            id,
            text: text.to_string(),
            language: Some("de".to_string()),
            ms: 120,
            engine: "sharplight".to_string(),
        }
    }

    fn text(text: &str) -> Result<RunText, RunError> {
        Ok(RunText {
            text: text.to_string(),
            language: Some("de".to_string()),
        })
    }

    fn failed(result: &Result<RunText, RunError>) -> bool {
        matches!(result, Err(RunError::Failed(_)))
    }

    fn load_request(file: &str) -> LoadRequest {
        LoadRequest {
            model: PathBuf::from(file),
            cpu_only: false,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_sends_the_recording_once_and_gets_its_text() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        let id = asked(&mut guest).await;
        guest.say(done(id, "Heute ist Montag."));
        assert_eq!(run.await.unwrap(), text("Heute ist Montag."));
        // Nothing more was sent: no second copy, no cancel.
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_the_server_fails_is_failed_and_not_sent_again() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        let id = asked(&mut guest).await;
        guest.say(ServerMessage::RunFailed {
            id,
            code: ErrorCode::EngineFailed,
        });
        assert!(failed(&run.await.unwrap()));
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_the_server_refuses_fails_too() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        let id = asked(&mut guest).await;
        guest.say(ServerMessage::Error {
            code: ErrorCode::TooManyOperations,
            id: Some(id),
        });
        assert!(failed(&run.await.unwrap()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_whose_connection_is_lost_is_sent_again_in_the_new_session() {
        let (client, _dial, mut arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        asked(&mut guest).await;
        // The server ends before it answers, and is back at once.
        guest.close();
        let mut again = arrivals.accept(offer()).await;
        let id = asked(&mut again).await;
        again.say(done(id, "Heute ist Montag."));
        assert_eq!(run.await.unwrap(), text("Heute ist Montag."));
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_whose_connection_does_not_come_back_fails_three_seconds_after_it_went() {
        let (client, dial, _arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        asked(&mut guest).await;
        dial.line().unreachable(true);
        guest.close();
        let lost = Instant::now();
        assert!(failed(&run.await.unwrap()));
        let took = lost.elapsed();
        assert!(
            took >= Duration::from_secs(3) && took <= Duration::from_millis(3500),
            "{took:?}"
        );
        // It asked the link to dial all that time, not only once.
        assert!(dial.dials() >= 5, "{} dials", dial.dials());
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_whose_new_session_answers_too_late_fails_three_seconds_after_the_loss() {
        let (client, _dial, mut arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        asked(&mut guest).await;
        guest.close();
        let lost = Instant::now();
        // The server is back and takes the run, but its answer doesn't come.
        let mut again = arrivals.accept(offer()).await;
        let id = asked(&mut again).await;
        assert!(failed(&run.await.unwrap()));
        let took = lost.elapsed();
        assert!(
            took >= Duration::from_secs(3) && took <= Duration::from_millis(3500),
            "{took:?}"
        );
        // The server is told that nobody waits any more.
        assert_eq!(again.next().await, Said::Text(ClientMessage::Cancel { id }));
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_session_a_run_waits_three_seconds_for_one_and_no_longer() {
        let (client, dial, _arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        let runs = client.runs();
        let begun = Instant::now();
        let result = start(&runs, LIMIT).await.unwrap();
        assert!(failed(&result));
        let took = begun.elapsed();
        assert!(
            took >= Duration::from_secs(3) && took <= Duration::from_millis(3500),
            "{took:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_opens_within_the_three_seconds_gets_the_run() {
        let (client, dial, mut arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        // Long enough that the link dials only every ten seconds by itself.
        tokio::time::sleep(Duration::from_secs(60)).await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        tokio::time::sleep(Duration::from_secs(2)).await;
        dial.new_line();
        let mut guest = arrivals.accept(offer()).await;
        let id = asked(&mut guest).await;
        guest.say(done(id, "Heute ist Montag."));
        assert_eq!(run.await.unwrap(), text("Heute ist Montag."));
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_server_set_a_run_fails_at_once() {
        let (client, dial, _arrivals) = client();
        let runs = client.runs();
        let begun = Instant::now();
        assert!(failed(&start(&runs, LIMIT).await.unwrap()));
        assert!(begun.elapsed() < Duration::from_millis(100));
        assert_eq!(dial.dials(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancel_ends_the_run_at_once_and_tells_the_server() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        let id = asked(&mut guest).await;
        let cancelled = Instant::now();
        runs.cancel();
        assert_eq!(run.await.unwrap(), Err(RunError::Cancelled));
        assert!(cancelled.elapsed() < Duration::from_millis(100));
        assert_eq!(guest.next().await, Said::Text(ClientMessage::Cancel { id }));
        // The session stays, and the next run is none of that cancel's.
        let run = start(&runs, LIMIT);
        let id = asked(&mut guest).await;
        guest.say(done(id, "Und weiter."));
        assert_eq!(run.await.unwrap(), text("Und weiter."));
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancel_while_a_run_waits_for_a_session_ends_it_too() {
        let (client, dial, _arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        let runs = client.runs();
        let run = start(&runs, LIMIT);
        tokio::time::sleep(Duration::from_secs(1)).await;
        runs.cancel();
        assert_eq!(run.await.unwrap(), Err(RunError::Cancelled));
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_that_takes_longer_than_it_may_fails_and_is_dropped_on_the_server() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let begun = Instant::now();
        let run = start(&runs, Duration::from_secs(5));
        let id = asked(&mut guest).await;
        // The server is there (it answers the signs of life) and says
        // nothing of the run.
        assert!(failed(&run.await.unwrap()));
        let took = begun.elapsed();
        assert!(
            took >= Duration::from_secs(5) && took <= Duration::from_millis(5500),
            "{took:?}"
        );
        assert_eq!(guest.next().await, Said::Text(ClientMessage::Cancel { id }));
    }

    #[tokio::test(start_paused = true)]
    async fn loading_asks_whether_the_server_offers_the_model_of_the_file() {
        let (client, _dial, _arrivals, _guest) = connected().await;
        let runs = client.runs();
        assert_eq!(
            runs.load(&load_request(FILE), LIMIT),
            Ok(Loaded {
                provider: "server".to_string(),
                device: "testserver".to_string(),
                ..Default::default()
            })
        );
        // The preview's model is offered, but not for whole recordings; a
        // file of the user's is no model the server knows.
        let preview = "/models/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";
        assert!(runs.load(&load_request(preview), LIMIT).is_err());
        assert!(runs
            .load(&load_request("/models/my-own-model.gguf"), LIMIT)
            .is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_loads_without_a_session() {
        let (client, dial, _arrivals) = client();
        let runs = client.runs();
        assert!(runs.load(&load_request(FILE), LIMIT).is_err());
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        assert!(runs.load(&load_request(FILE), LIMIT).is_err());
    }

    // The engine as the transcription calls it: from a thread of its own,
    // which waits. On the real clock, as that thread has no other.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_engine_runs_the_loaded_model_for_a_thread_that_waits() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let runs = client.runs();
        let request = RunRequest {
            language: Some("de".to_string()),
            ..Default::default()
        };
        // Nothing is held yet.
        assert!(failed(&runs.run(&[0.25; 16], &request, LIMIT)));
        runs.load(&load_request(FILE), LIMIT).expect("offered");

        let waiting = {
            let runs = runs.clone();
            let request = request.clone();
            std::thread::spawn(move || runs.run(&vec![0.25; SAMPLES], &request, LIMIT))
        };
        let id = asked(&mut guest).await;
        guest.say(done(id, "Heute ist Montag."));
        let result = tokio::task::spawn_blocking(move || waiting.join().expect("no panic"))
            .await
            .unwrap();
        assert_eq!(result, text("Heute ist Montag."));

        // A cancel from another thread ends the wait.
        let waiting = {
            let runs = runs.clone();
            let request = request.clone();
            std::thread::spawn(move || runs.run(&vec![0.25; SAMPLES], &request, LIMIT))
        };
        let id = asked(&mut guest).await;
        runs.cancel();
        let result = tokio::task::spawn_blocking(move || waiting.join().expect("no panic"))
            .await
            .unwrap();
        assert_eq!(result, Err(RunError::Cancelled));
        assert_eq!(guest.next().await, Said::Text(ClientMessage::Cancel { id }));

        // Let go, the engine runs nothing.
        runs.unload();
        assert!(failed(&runs.run(&[0.25; 16], &request, LIMIT)));
    }

    /// A client as the app starts it, with a session open to a server that
    /// offers [`offer`] and the engine holding [`TEXT`].
    async fn started() -> (ServerClient, ServerRuns, Guest) {
        let (dial, mut arrivals) = MemoryDial::new();
        let client = ServerClient::start(dial);
        client.set_target(target("ws://server.test:8443"));
        let guest = arrivals.accept(offer()).await;
        until("the session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        let runs = client.runs();
        runs.load(&load_request(FILE), LIMIT).expect("offered");
        (client, runs, guest)
    }

    // Found in DanyWhere Dev on 2026-12-07: a dictation whose words the
    // server had shown got its text after 105 s, from this computer. The app
    // transcribes a recording in a task of its runtime and keeps that task's
    // thread until the text is there. Ending the preview there woke the
    // link for exactly that thread, where it then waited behind the wait
    // for its own answer, until the run gave up. On the real clock and the
    // app's runtime, as the app does it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_recording_that_ends_on_a_thread_of_the_apps_runtime_gets_its_text() {
        let (client, runs, mut guest) = started().await;
        let stream = client
            .streams(PREVIEW)
            .begin_stream(
                &StreamRequest {
                    language: Some("de".to_string()),
                },
                Box::new(|_| {}),
            )
            .expect("a stream");
        let Said::Text(ClientMessage::StreamBegin { id: shown, .. }) = guest.next().await else {
            panic!("the stream begins first");
        };

        // The recording's end: the preview goes, then the task waits on its
        // thread for the text, which the stream worker's thread asks the
        // engine for.
        let limit = Duration::from_secs(5);
        let ended = danywhere_core::runtime::spawn(async move {
            drop(stream);
            let request = RunRequest {
                language: Some("de".to_string()),
                ..Default::default()
            };
            std::thread::spawn(move || runs.run(&vec![0.25; SAMPLES], &request, limit))
                .join()
                .expect("no panic")
        });
        let reached = tokio::time::timeout(Duration::from_secs(3), async {
            assert_eq!(
                guest.next().await,
                Said::Text(ClientMessage::Cancel { id: shown })
            );
            asked(&mut guest).await
        })
        .await;
        if let Ok(id) = reached {
            guest.say(done(id, "Heute ist Montag."));
        }
        assert_eq!(ended.await.unwrap(), text("Heute ist Montag."));
    }

    // A recording that isn't cut into pieces is run by the thread that
    // transcribes it, a thread of the app's runtime: the run's own task
    // must not wait for that thread, which waits for the run.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_run_asked_for_on_a_thread_of_the_apps_runtime_gets_its_text() {
        let (_client, runs, mut guest) = started().await;
        let limit = Duration::from_secs(5);
        let run = danywhere_core::runtime::spawn(async move {
            let request = RunRequest {
                language: Some("de".to_string()),
                ..Default::default()
            };
            runs.run(&vec![0.25; SAMPLES], &request, limit)
        });
        let reached = tokio::time::timeout(Duration::from_secs(3), asked(&mut guest)).await;
        let Ok(id) = reached else {
            panic!("the server got no run within three seconds");
        };
        guest.say(done(id, "Heute ist Montag."));
        assert_eq!(run.await.unwrap(), text("Heute ist Montag."));
    }

    /// A model that decodes with a prompt.
    const SMALL: &str = "whisper-small";
    /// The catalog's file of [`SMALL`], somewhere on this computer.
    const SMALL_FILE: &str = "/models/whisper-small-Q8_0.gguf";

    /// [`SMALL`] as a server offers it; `vocabulary` and `translate` are
    /// what its engine says it passes on.
    fn whisper(vocabulary: bool, translate: bool) -> OfferedModel {
        OfferedModel {
            id: SMALL.to_string(),
            live: false,
            whole: true,
            vocabulary,
            translate,
        }
    }

    /// A client with a session open to a server that offers `models`.
    async fn connected_to(models: Vec<OfferedModel>) -> (ServerClient, Arrivals, Guest) {
        let (client, _dial, mut arrivals) = client();
        client.set_target(target("ws://server.test:8443"));
        let guest = arrivals.accept(models).await;
        until("the session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        (client, arrivals, guest)
    }

    /// The terms of a word list.
    fn words() -> Vec<String> {
        vec!["Okonkwo".to_string(), "Brehmer".to_string()]
    }

    /// A German run that asks for everything a run can ask for.
    fn everything() -> RunRequest {
        RunRequest {
            language: Some("de".to_string()),
            vocabulary: words(),
            translate: true,
            retry_failed: true,
        }
    }

    /// Runs a second of audio with [`SMALL`] and `request` on `client`'s
    /// server, which answers it; the message the server got for the run.
    async fn sent(client: &ServerClient, guest: &mut Guest, request: RunRequest) -> ClientMessage {
        let runs = client.runs();
        let cancels = runs.cancels();
        let run = tokio::spawn(async move {
            runs.run_with(SMALL, &vec![0.25; SAMPLES], &request, LIMIT, cancels)
                .await
        });
        let Said::Text(message) = guest.next().await else {
            panic!("a run is asked for first");
        };
        let id = match &message {
            ClientMessage::Run { id, .. } => *id,
            other => panic!("no run: {other:?}"),
        };
        let head = AudioHead {
            kind: AudioKind::Run,
            id,
        };
        assert_eq!(guest.next().await, Said::Audio(head, SAMPLES));
        guest.say(done(id, "Herr Okonkwo kommt."));
        assert_eq!(run.await.unwrap(), text("Herr Okonkwo kommt."));
        message
    }

    /// What the run [`sent`] asked for beside its language.
    async fn wishes_sent(
        client: &ServerClient,
        guest: &mut Guest,
        request: RunRequest,
    ) -> RunWishes {
        match sent(client, guest, request).await {
            ClientMessage::Run { wishes, .. } => wishes,
            other => panic!("no run: {other:?}"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn loading_says_what_the_servers_offer_says_of_the_model() {
        // The server's engine passes word lists on, and the model
        // translates.
        let (client, _arrivals, _guest) = connected_to(vec![whisper(true, true)]).await;
        let loaded = client
            .runs()
            .load(&load_request(SMALL_FILE), LIMIT)
            .expect("offered");
        assert_eq!((loaded.takes_vocabulary, loaded.translates), (true, true));
        // A server from before the wishes says nothing of them.
        let (client, _arrivals, _guest) = connected_to(vec![whisper(false, false)]).await;
        let loaded = client
            .runs()
            .load(&load_request(SMALL_FILE), LIMIT)
            .expect("offered");
        assert_eq!((loaded.takes_vocabulary, loaded.translates), (false, false));
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_carries_its_wishes_to_a_server_that_passes_them_on() {
        let (client, _arrivals, mut guest) = connected_to(vec![whisper(true, true)]).await;
        let message = sent(&client, &mut guest, everything()).await;
        let ClientMessage::Run {
            model,
            language,
            wishes,
            ..
        } = message
        else {
            panic!("no run");
        };
        assert_eq!(model, SMALL);
        assert_eq!(language.as_deref(), Some("de"));
        assert_eq!(
            wishes,
            RunWishes {
                vocabulary: words(),
                translate: true,
                retry: true,
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_is_asked_only_for_what_its_offer_says() {
        // Its model doesn't translate: the word lists and the second try
        // go, the wish to translate stays here.
        let (client, _arrivals, mut guest) = connected_to(vec![whisper(true, false)]).await;
        assert_eq!(
            wishes_sent(&client, &mut guest, everything()).await,
            RunWishes {
                vocabulary: words(),
                translate: false,
                retry: true,
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_from_before_the_wishes_is_sent_the_run_it_always_was() {
        let (client, _arrivals, mut guest) = connected_to(vec![whisper(false, false)]).await;
        let message = sent(&client, &mut guest, everything()).await;
        let ClientMessage::Run { id, .. } = &message else {
            panic!("no run");
        };
        // Character for character.
        assert_eq!(
            message.to_json(),
            format!(r#"{{"type":"run","id":{id},"model":"whisper-small","language":"de"}}"#)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_word_list_is_fitted_before_it_is_sent() {
        // A server sees no more of a list than a model can use.
        let (client, _arrivals, mut guest) = connected_to(vec![whisper(true, false)]).await;
        let many: Vec<String> = (0..MAX_VOCABULARY_TERMS + 40)
            .map(|n| format!("t{n}"))
            .collect();
        let request = RunRequest {
            vocabulary: many.clone(),
            ..RunRequest::default()
        };
        let wishes = wishes_sent(&client, &mut guest, request).await;
        assert_eq!(wishes.vocabulary, many[..MAX_VOCABULARY_TERMS]);
    }
}
