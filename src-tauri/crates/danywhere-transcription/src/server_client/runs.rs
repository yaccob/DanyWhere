//! DanyWhere: a DanyWhere server's runs of whole recordings, as the core's
//! `RunEngine` (`danywhere_core::recognition`).
//!
//! The server holds its models itself, so loading one here is asking
//! whether it offers the model; nothing is loaded on this computer. A run
//! sends the audio once and waits for its text.
//!
//! **When the connection goes.** A run whose session ends before its answer
//! is sent again, once the link has a new session, and so is a run that
//! finds no session at its start. From the moment the connection is found
//! gone, the new session and the answer have three seconds ([`RECOVER`]);
//! after that the run fails, and whoever asked runs the same audio on this
//! computer. A run the server itself fails is not sent again.
//!
//! **What a run without a text says.** A server that had the run and gave
//! no text failed it (`RunError::Failed`). A server that wasn't reached, or
//! not any more, is another matter (`RunError::Unreachable`), and that says
//! whether a session was handed the audio: History keeps both, and audio
//! that found no session never left this computer.
//!
//! **A server that refuses the key or the session** gets nothing of a
//! model whose files are here: the run ends at once, and this computer runs
//! the audio, by the same rule the overlay's sign asks
//! (`danywhere_core::server_sign::run_hands_audio`). One the link found
//! unreachable is waited for three seconds while the link dials again, as
//! is any server for a model that runs nowhere else
//! (`RunRequest::only_there`).
//!
//! **A cancel** ends the wait at once and tells the server, which drops the
//! run's text; it stops no engine there.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::recognition::{
    LoadError, LoadRequest, Loaded, RunEngine, RunError, RunRequest, RunText,
};
use danywhere_core::server_protocol::{audio_message, AudioHead, AudioKind};
use danywhere_core::sharplight_server::ServerKind;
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
/// none will come. A post-processing waits for its session the same way
/// (`post_process`).
pub(super) async fn session_by(client: &ServerClient, by: Instant) -> Option<u64> {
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

    /// Runs `pcm` with the server's model `model` and waits for its text,
    /// `limit` at most; `cancels` is [`cancels`](Self::cancels), taken when
    /// the run was asked for.
    pub(crate) async fn run_with(
        &self,
        model: &str,
        pcm: &[f32],
        language: Option<&str>,
        limit: Duration,
        mut cancels: watch::Receiver<u64>,
    ) -> Result<RunText, RunError> {
        let client = &self.0.client;
        let give_up = Instant::now() + limit;
        // Set when the connection is found gone: the new session and the
        // answer must be there by then.
        let mut recover_by: Option<Instant> = None;
        // Whether a session was handed the run's audio. Whoever asked keeps
        // it for History: audio that found no session never left this
        // computer.
        let mut sent = false;
        loop {
            let session = match open_session(client) {
                Some(session) => session,
                None => {
                    let by = *recover_by.get_or_insert_with(|| Instant::now() + RECOVER);
                    tokio::select! {
                        session = session_by(client, by.min(give_up)) => match session {
                            Some(session) => session,
                            None => {
                                return Err(RunError::Unreachable {
                                    reason: "no session with the server within three seconds"
                                        .to_string(),
                                    sent,
                                });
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
            let handed = client.0.commands.send(Command::Run {
                id,
                model: model.to_string(),
                language: language.map(str::to_string),
                audio: audio_message(head, pcm),
                reply,
            });
            if handed.is_err() {
                // The link's task is gone: nothing takes a run any more,
                // and no session will come.
                return Err(RunError::Unreachable {
                    reason: "the link to the server is gone".to_string(),
                    sent,
                });
            }
            // Handed to a session that was open. Whether every byte got
            // through before a connection went, nobody here can know: the
            // audio counts as sent, unless the link says that it had no
            // session any more when it took the run.
            let sent_before = sent;
            sent = true;
            let by = recover_by.map_or(give_up, |by| by.min(give_up));
            tokio::select! {
                answer = answer => match answer {
                    Ok(RunReply::Done { text, language }) => {
                        return Ok(RunText { text, language });
                    }
                    Ok(RunReply::Failed(code)) => {
                        return Err(failed(format!("the server ran nothing ({code:?})")));
                    }
                    // The session went between the look at it and the link
                    // taking the run: this attempt sent nothing. Once more
                    // in a new session, if it comes in time.
                    Ok(RunReply::NotSent) => {
                        sent = sent_before;
                        let by = *recover_by.get_or_insert_with(|| Instant::now() + RECOVER);
                        session_over(client, session, by.min(give_up)).await;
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
                    // After a loss the server wasn't reached any more; with
                    // its session open all along, the run was the server's
                    // and it gave no text in time.
                    return Err(if recover_by.is_some() {
                        RunError::Unreachable {
                            reason: "no answer within three seconds after the connection to \
                                     the server was lost"
                                .to_string(),
                            sent,
                        }
                    } else {
                        failed("the server took longer than the run may")
                    });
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

impl ServerRuns {
    /// Whether a run of a model whose files are here hands the server its
    /// audio now, by the core's one rule, which the overlay's sign asks too.
    fn hands_audio(&self) -> bool {
        danywhere_core::server_sign::run_hands_audio(
            ServerKind::Danywhere,
            self.0.client.state().server_down(),
            false,
        )
    }
}

impl RunEngine for ServerRuns {
    /// Asks whether the server offers the model of the file `request`
    /// names, for whole recordings; nothing is loaded anywhere. While a
    /// server is set and no session is open (the app just started, or the
    /// connection went), it waits for one, [`RECOVER`] at most.
    fn load(&self, request: &LoadRequest, _limit: Duration) -> Result<Loaded, LoadError> {
        let file = request
            .model
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let Some(model) = danywhere_core::catalog::catalog_id_of_file(file) else {
            return Err(format!("no model of the catalog has the file '{file}'").into());
        };
        let client = self.0.client.clone();
        if open_session(&client).is_none() && client.state() != LinkState::Off {
            let waiting = client.clone();
            let _ =
                self.wait_for(async move { session_by(&waiting, Instant::now() + RECOVER).await });
        }
        let LinkState::Connected(hello) = client.state() else {
            return Err("no session with a DanyWhere server is open"
                .to_string()
                .into());
        };
        if !hello
            .models
            .iter()
            .any(|offered| offered.id == model && offered.whole)
        {
            return Err(format!(
                "the server '{}' doesn't offer the model {model} for whole recordings",
                hello.server
            )
            .into());
        }
        *self.0.held.lock().unwrap_or_else(PoisonError::into_inner) = Some(model.to_string());
        // A server's run gets its language and nothing else
        // (`danywhere_core::server_protocol`): no word lists, no translating.
        Ok(Loaded {
            provider: "server".to_string(),
            device: hello.server,
            ..Default::default()
        })
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        let Some(model) = self.held() else {
            return Err(failed("the server holds no model for this engine"));
        };
        // The model's files are here and the core's rule says that a run
        // hands the server nothing now (the key or the session refused):
        // nothing goes out, and this computer takes over at once,
        // as the overlay's sign already says, rather than after a wait for a
        // session (`danywhere_core::server_sign::run_hands_audio`).
        if !request.only_there && !self.hands_audio() {
            return Err(RunError::Unreachable {
                reason: "the DanyWhere server refused the key or the session".to_string(),
                sent: false,
            });
        }
        // Before the task starts: a cancel from here on is this run's.
        let cancels = self.cancels();
        let runs = self.clone();
        let pcm = pcm.to_vec();
        let language = request.language.clone();
        self.wait_for(async move {
            runs.run_with(&model, &pcm, language.as_deref(), limit, cancels)
                .await
        })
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
        by_hand, client, connected, hello, offer, target, until, Guest, LinkByHand, MemoryDial,
        Said, PREVIEW, TEXT,
    };
    use super::super::wire::Down;
    use super::*;
    use std::path::PathBuf;

    use danywhere_core::server_protocol::{
        AudioHead, AudioKind, ClientMessage, ErrorCode, OpId, PostProcessOffer, ServerMessage,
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
            runs.run_with(TEXT, &vec![0.25; SAMPLES], Some("de"), limit, cancels)
                .await
        })
    }

    /// The run's request as `guest` gets it: its number.
    async fn asked(guest: &mut Guest) -> OpId {
        let Said::Text(ClientMessage::Run {
            id,
            model,
            language,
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

    /// The run gave no text, and no cancel was why.
    fn failed(result: &Result<RunText, RunError>) -> bool {
        matches!(
            result,
            Err(RunError::Failed(_) | RunError::Unreachable { .. })
        )
    }

    /// The server wasn't reached; `sent`: the audio had gone out by then.
    fn not_reached(result: &Result<RunText, RunError>, sent: bool) -> bool {
        matches!(result, Err(RunError::Unreachable { sent: was, .. }) if *was == sent)
    }

    /// The server had the run and gave no text.
    fn the_servers_failure(result: &Result<RunText, RunError>) -> bool {
        matches!(result, Err(RunError::Failed(_)))
    }

    // What a run that gave no text says of the server: whether it was
    // reached at all, and whether it got the audio (History keeps both).

    #[tokio::test(start_paused = true)]
    async fn a_run_that_finds_no_session_was_not_reached_and_sent_nothing() {
        // A server set that nothing answers at.
        let (client, dial, _arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        let result = start(&client.runs(), LIMIT).await.unwrap();
        assert!(not_reached(&result, false), "{result:?}");

        // A session that was open and went before the run began.
        let (client, dial, _arrivals, mut guest) = connected().await;
        dial.line().unreachable(true);
        guest.close();
        until("the loss", || {
            !matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        let result = start(&client.runs(), LIMIT).await.unwrap();
        assert!(not_reached(&result, false), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_whose_connection_went_was_not_reached_any_more_and_had_sent_its_audio() {
        // The connection doesn't come back.
        let (client, dial, _arrivals, mut guest) = connected().await;
        let run = start(&client.runs(), LIMIT);
        asked(&mut guest).await;
        dial.line().unreachable(true);
        guest.close();
        let result = run.await.unwrap();
        assert!(not_reached(&result, true), "{result:?}");

        // It comes back, takes the run again and answers too late.
        let (client, _dial, mut arrivals, mut guest) = connected().await;
        let run = start(&client.runs(), LIMIT);
        asked(&mut guest).await;
        guest.close();
        let mut again = arrivals.accept(offer()).await;
        asked(&mut again).await;
        let result = run.await.unwrap();
        assert!(not_reached(&result, true), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_the_server_had_and_gave_no_text_for_is_the_servers_failure() {
        // The server fails it.
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let run = start(&client.runs(), LIMIT);
        let id = asked(&mut guest).await;
        guest.say(ServerMessage::RunFailed {
            id,
            code: ErrorCode::EngineFailed,
        });
        let result = run.await.unwrap();
        assert!(the_servers_failure(&result), "{result:?}");

        // The session stays open and the answer doesn't come in the run's
        // time.
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let run = start(&client.runs(), Duration::from_secs(5));
        asked(&mut guest).await;
        let result = run.await.unwrap();
        assert!(the_servers_failure(&result), "{result:?}");
    }

    // A run looks, sees a session open, and hands its audio to the link.
    // If the session went in between, the link has none when it takes the
    // run: it says so, and the audio counts as never sent.

    /// Hands the link a run, as `run_with` does once it saw a session open,
    /// and the link's answer; `None`: the link dropped the reply.
    async fn handed_a_run(client: &ServerClient) -> Option<RunReply> {
        let (reply, answer) = oneshot::channel();
        let _ = client.0.commands.send(Command::Run {
            id: client.next_id(),
            model: TEXT.to_string(),
            language: None,
            audio: vec![0; 8],
            reply,
        });
        answer.await.ok()
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_without_a_session_says_that_a_run_was_not_sent() {
        {
            // No server is set.
            let (client, _dial, _arrivals) = client();
            assert_eq!(handed_a_run(&client).await, Some(RunReply::NotSent));
        }
        {
            // A server nothing answers at: between two attempts.
            let (client, dial, _arrivals) = client();
            dial.line().unreachable(true);
            client.set_target(target("ws://server.test:8443"));
            until("the first attempt failed", || {
                matches!(client.state(), LinkState::Down(_))
            })
            .await;
            assert_eq!(handed_a_run(&client).await, Some(RunReply::NotSent));
        }
        {
            // A server whose hello doesn't come: while the link dials.
            let (client, dial, _arrivals) = client();
            dial.line().stall();
            client.set_target(target("ws://server.test:8443"));
            until("the dial", || dial.dials() >= 1).await;
            assert!(matches!(client.state(), LinkState::Connecting));
            assert_eq!(handed_a_run(&client).await, Some(RunReply::NotSent));
        }
    }

    /// The run a client hands the link the test plays: its reply.
    async fn taken_run(link: &mut LinkByHand) -> oneshot::Sender<RunReply> {
        loop {
            match link.taken.recv().await {
                Some(Command::Run { reply, .. }) => return reply,
                // A run that waits for a session has the link hurry.
                Some(_) => {}
                None => panic!("the client is gone"),
            }
        }
    }

    fn a_session() -> LinkState {
        LinkState::Connected(hello(PostProcessOffer::default()))
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_the_link_took_without_a_session_had_sent_nothing() {
        // The session is open when the run looks and gone when the link
        // takes the run; none comes back.
        let (client, mut link) = by_hand(a_session());
        let run = start(&client.runs(), LIMIT);
        let reply = taken_run(&mut link).await;
        link.stands(LinkState::Down(Down::Unreachable));
        let _ = reply.send(RunReply::NotSent);
        let result = run.await.unwrap();
        assert!(not_reached(&result, false), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn audio_that_went_out_once_stays_sent_whatever_the_next_attempt_finds() {
        let (client, mut link) = by_hand(a_session());
        let run = start(&client.runs(), LIMIT);
        // The first session takes the run and ends before its answer.
        drop(taken_run(&mut link).await);
        link.opens(2, hello(PostProcessOffer::default()));
        // The second is gone when the link takes the run again.
        let reply = taken_run(&mut link).await;
        link.stands(LinkState::Down(Down::Unreachable));
        let _ = reply.send(RunReply::NotSent);
        let result = run.await.unwrap();
        assert!(not_reached(&result, true), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_whose_link_is_gone_had_sent_nothing_and_does_not_wait() {
        // The link's task ended while its last word was a session: nothing
        // takes the run.
        let (client, link) = by_hand(a_session());
        drop(link.taken);
        let begun = Instant::now();
        let result = start(&client.runs(), LIMIT).await.unwrap();
        assert!(not_reached(&result, false), "{result:?}");
        assert!(begun.elapsed() < Duration::from_millis(100));
    }

    fn load_request(file: &str) -> LoadRequest {
        LoadRequest {
            model: PathBuf::from(file),
            cpu_only: false,
            live: false,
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

    /// A DanyWhere server the link found away a moment ago (right after
    /// sleep, or a change of the network) is waited for: a run of a model
    /// whose files are here waits up to three seconds for a session, as it
    /// did before the overlay's sign asked whether audio goes out, and the
    /// server often gets the dictation after all. Through the engine's
    /// `run`, the way a dictation goes, on the real clock as the
    /// transcription's thread has no other.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_session_that_opens_within_the_three_seconds_gets_the_run() {
        let (client, mut link) = by_hand(a_session());
        let runs = client.runs();
        runs.load(&load_request(FILE), LIMIT).expect("offered");
        link.stands(LinkState::Down(Down::Unreachable));
        let request = RunRequest {
            language: Some("de".to_string()),
            only_there: false,
            ..Default::default()
        };
        let waiting = {
            let runs = runs.clone();
            std::thread::spawn(move || runs.run(&vec![0.25; SAMPLES], &request, LIMIT))
        };
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(!waiting.is_finished(), "the run waits for a session");
        link.opens(2, hello(PostProcessOffer::default()));
        let reply = taken_run(&mut link).await;
        let _ = reply.send(RunReply::Done {
            text: "Heute ist Montag.".to_string(),
            language: Some("de".to_string()),
        });
        let result = tokio::task::spawn_blocking(move || waiting.join().expect("no panic"))
            .await
            .expect("joined");
        assert_eq!(result, text("Heute ist Montag."));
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

    /// A run of a model whose files are here hands the server its audio
    /// exactly where the core's rule says so, the rule the overlay's sign
    /// asks (`danywhere_core::server_sign::run_hands_audio`): where it says
    /// no, the run ends at once without handing the link anything, and this
    /// computer runs the audio; where it says yes, the run goes to the
    /// session that opens. A model that runs nowhere else is tried all the
    /// same. On the real clock, as the transcription's thread has no other.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_run_of_a_model_whose_files_are_here_hands_audio_by_the_cores_rule() {
        use danywhere_core::server_protocol::Refused;
        use danywhere_core::server_sign::run_hands_audio;
        use danywhere_core::sharplight_server::ServerKind;
        let downs = [
            Down::Unreachable,
            Down::Invalid,
            Down::NotAServer,
            Down::Refused(Refused::Unauthorized),
            Down::Refused(Refused::NoCommonVersion),
            Down::Refused(Refused::TooManySessions),
            Down::Busy,
        ];
        let mut said = Vec::new();
        for down in downs {
            for only_there in [false, true] {
                let state = LinkState::Down(down);
                let hands = only_there
                    || run_hands_audio(ServerKind::Danywhere, state.server_down(), false);
                let (client, mut link) = by_hand(a_session());
                let runs = client.runs();
                runs.load(&load_request(FILE), LIMIT).expect("offered");
                link.stands(state);
                let request = RunRequest {
                    language: Some("de".to_string()),
                    only_there,
                    ..Default::default()
                };
                let waiting = {
                    let runs = runs.clone();
                    std::thread::spawn(move || {
                        let begun = std::time::Instant::now();
                        let result = runs.run(&vec![0.25; SAMPLES], &request, LIMIT);
                        (result, begun.elapsed())
                    })
                };
                tokio::time::sleep(Duration::from_millis(300)).await;
                let case = format!("{down:?}, only there: {only_there}");
                if hands {
                    assert!(!waiting.is_finished(), "{case}: waits for a session");
                    link.opens(2, hello(PostProcessOffer::default()));
                    let reply = taken_run(&mut link).await;
                    let _ = reply.send(RunReply::Done {
                        text: "Heute ist Montag.".to_string(),
                        language: Some("de".to_string()),
                    });
                } else {
                    assert!(waiting.is_finished(), "{case}: ends at once");
                }
                let (result, took) =
                    tokio::task::spawn_blocking(move || waiting.join().expect("no panic"))
                        .await
                        .unwrap();
                if hands {
                    assert_eq!(result, text("Heute ist Montag."), "{case}");
                } else {
                    assert!(not_reached(&result, false), "{case}: {result:?}");
                    // Nothing reached the link: no run, nothing sent.
                    while let Ok(command) = link.taken.try_recv() {
                        assert!(
                            !matches!(command, Command::Run { .. }),
                            "{case}: the link was handed the run"
                        );
                    }
                    said.push((case, took));
                }
            }
        }
        // Where the rule says no, this computer gets the audio at once.
        for (case, took) in &said {
            println!("{case}: the run ended after {took:?}");
            assert!(*took < Duration::from_millis(100), "{case}: {took:?}");
        }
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
}
