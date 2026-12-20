//! DanyWhere: the task that holds the app's session with a DanyWhere server.
//!
//! One task per client ([`run`]). While a server is set it dials, reads the
//! server's `hello` and carries the session: the app's commands out, the
//! server's messages in. A writer of its own sends what goes out, so that a
//! large message on a slow line never keeps the task from reading and from
//! watching the clock.
//!
//! **Whether the server is still there.** The task sends a sign of life every
//! five seconds, and twice a second while a stream runs or an answer is
//! waited for. A sign of life that is two seconds old without any sign of
//! the server since (`wire::Activity`) means the connection is dead, though
//! nothing closed it: a network that dropped closes nothing.
//!
//! **Runs** of whole recordings wait for their answer in whoever asked
//! (`runs`); a session that ends first drops their replies, and the one who
//! waits sees that.
//!
//! **Post-processings** wait for their answer in whoever asked too
//! (`post_process`), and count as busy like a run: a model may take ten
//! seconds without the server saying anything, and a connection that died
//! meanwhile must not take longer to see. Their messages come ready-made
//! from whoever asked and are sent once: a session that ends first drops
//! their replies, and no later session gets them. A warm-up is sent and
//! forgotten, and counts for nothing.
//!
//! **After a session is lost** the task dials again at once, then further and
//! further apart, for as long as the server is set. An address that is none
//! is never dialled.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use danywhere_core::post_process_place::ServerJobError;
use danywhere_core::server_protocol::{port_update, ClientMessage, ErrorCode, OpId, ServerMessage};
use danywhere_core::speech_engine::StreamSink;
use futures_util::{SinkExt, StreamExt};
use log::{info, warn};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::sync::{oneshot, watch};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::tungstenite::Message;

use super::post_process::{JobAnswer, Pending};
use super::wire::{self, Activity, Dial, Down, Socket, Target};
use super::{Hello, LinkState, Status};

/// How long making a connection and reading the server's `hello` may take.
pub(super) const CONNECT_LIMIT: Duration = Duration::from_secs(3);

/// How old a sign of life may get without any sign of the server.
pub(super) const DEAD_AFTER: Duration = Duration::from_secs(2);

/// How often a sign of life goes while a stream, a run or a post-processing
/// is open: often enough to see a dead connection two seconds after it died.
const PING_ACTIVE: Duration = Duration::from_millis(500);

/// How often a sign of life goes otherwise: it keeps the session open (the
/// server ends one that says nothing for a minute) and what lies between
/// from forgetting the connection.
const PING_IDLE: Duration = Duration::from_secs(5);

/// How often the task looks at the clock.
const CHECK: Duration = Duration::from_millis(100);

/// How long the task waits before it dials again, after the first, second,
/// … attempt in a row that failed.
const WAITS: [Duration; 5] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];

/// What the link is asked.
pub(super) enum Command {
    /// The server to hold a session with; `None`: none.
    Target(Option<Target>),
    /// Begins a stream with the server's model `model`.
    Begin {
        id: OpId,
        model: String,
        language: Option<String>,
        updates: StreamSink,
    },
    /// The next audio of the stream `id`, as a binary message.
    Audio { id: OpId, message: Vec<u8> },
    /// The stream `id` is over: the server drops it.
    End { id: OpId },
    /// Runs a whole recording with the server's model `model`: `audio` is
    /// its binary message. `reply` gets the answer, or is dropped when the
    /// session that took the run ends first. With no session open it gets
    /// [`RunReply::NotSent`]: whoever asked saw one open a moment ago.
    Run {
        id: OpId,
        model: String,
        language: Option<String>,
        audio: Vec<u8>,
        reply: oneshot::Sender<RunReply>,
    },
    /// Whoever asked for the run `id` waits no longer: the server drops it.
    Cancel { id: OpId },
    /// Post-processes a dictation on the server: `message` is the job's
    /// text message (`post_process`), made by whoever asks. `reply` gets
    /// the answer, or is dropped when the session that took the job ends
    /// first. With no session open it gets a job lost unsent
    /// (`ServerJobError::Lost`). It is sent in the session that is open
    /// and in no other.
    PostProcess {
        id: OpId,
        message: String,
        reply: oneshot::Sender<JobAnswer>,
    },
    /// Whoever asked for the post-processing `id` waits no longer: the
    /// server drops it.
    DropPostProcess { id: OpId },
    /// Lets a model of the server read ahead: `message` is the warm-up's
    /// text message (`post_process.warm`). Nobody waits for its answer.
    Warm { id: OpId, message: String },
    /// Someone waits for a session: dial now, whatever the wait.
    Hurry,
}

/// How the server answered a run.
#[derive(Debug, PartialEq)]
pub(super) enum RunReply {
    Done {
        text: String,
        language: Option<String>,
    },
    /// The server ran nothing, or its engine failed.
    Failed(ErrorCode),
    /// No session was open when the link took the run: its audio never
    /// left this computer.
    NotSent,
}

/// How a session ended.
enum Ended {
    /// Nobody holds the client any more.
    Closed,
    /// Another server is set, or none.
    Retarget(Option<Target>),
    /// The connection is gone.
    Lost(Down),
}

/// Runs the link until every sender of `commands` is gone.
pub(super) async fn run(
    dial: Arc<dyn Dial>,
    mut commands: UnboundedReceiver<Command>,
    status: watch::Sender<Status>,
) {
    // The sessions opened so far: a run that lost its session tells the next
    // one from it.
    let sessions = AtomicU64::new(0);
    let publish = |state: LinkState, failures: u32| {
        status.send_replace(Status {
            state,
            failures,
            sessions: sessions.load(Ordering::Relaxed),
        });
    };
    let mut target: Option<Target> = None;
    // The attempts in a row that opened no session.
    let mut failures: u32 = 0;
    // The server set was never dialled yet.
    let mut fresh = true;
    loop {
        let Some(current) = target.clone() else {
            failures = 0;
            fresh = true;
            publish(LinkState::Off, 0);
            match commands.recv().await {
                None => return,
                Some(Command::Target(new)) => target = new,
                // Without a session nothing begins, and nothing is carried.
                Some(other) => without_a_session(other),
            }
            continue;
        };
        if fresh {
            fresh = false;
            publish(LinkState::Connecting, 0);
        }
        // Dials, and takes commands meanwhile: another server set ends the
        // attempt.
        let opened = {
            let connecting = connect(dial.as_ref(), &current);
            tokio::pin!(connecting);
            loop {
                tokio::select! {
                    opened = &mut connecting => break Some(opened),
                    command = commands.recv() => match command {
                        None => return,
                        Some(Command::Target(new)) => {
                            if new != target {
                                target = new;
                                break None;
                            }
                        }
                        Some(other) => without_a_session(other),
                    },
                }
            }
        };
        let Some(opened) = opened else {
            failures = 0;
            fresh = true;
            continue;
        };
        match opened {
            Ok((socket, activity, hello)) => {
                failures = 0;
                info!(
                    "DanyWhere server '{}' ({}) at {}: session open, {} models on offer",
                    hello.server,
                    hello.version,
                    current.address,
                    hello.models.len()
                );
                if !hello.post_process.is_empty() {
                    info!(
                        "DanyWhere server '{}' post-processes with {} models of its own and hands on to {} providers",
                        hello.server,
                        hello.post_process.models.len(),
                        hello.post_process.forwards.len()
                    );
                }
                sessions.fetch_add(1, Ordering::Relaxed);
                publish(LinkState::Connected(hello), 0);
                match session(socket, activity, &mut commands, &current).await {
                    Ended::Closed => return,
                    Ended::Retarget(new) => {
                        target = new;
                        fresh = true;
                    }
                    Ended::Lost(down) => {
                        warn!(
                            "The session with the DanyWhere server at {} is gone; dialling again",
                            current.address
                        );
                        // At once: `failures` is 0.
                        publish(LinkState::Down(down), 0);
                    }
                }
            }
            Err(down) => {
                failures += 1;
                if failures == 1 {
                    warn!(
                        "No session with the DanyWhere server at {} ({down:?}); trying again",
                        current.address
                    );
                }
                publish(LinkState::Down(down), failures);
                // An address that is none stays none until it changes.
                let wait = (down != Down::Invalid).then(|| {
                    let step = (failures as usize - 1).min(WAITS.len() - 1);
                    WAITS[step]
                });
                let pause = async {
                    match wait {
                        Some(wait) => tokio::time::sleep(wait).await,
                        None => std::future::pending().await,
                    }
                };
                tokio::pin!(pause);
                loop {
                    tokio::select! {
                        () = &mut pause => break,
                        command = commands.recv() => match command {
                            None => return,
                            Some(Command::Target(new)) => {
                                if new != target {
                                    target = new;
                                    failures = 0;
                                    fresh = true;
                                    break;
                                }
                            }
                            // A run waits for a session.
                            Some(Command::Hurry) => break,
                            Some(other) => without_a_session(other),
                        },
                    }
                }
            }
        }
    }
}

/// Takes a command while no session is open: nothing is sent. A run or a
/// job is told so. Whoever handed it over saw a session open a moment ago,
/// and a reply that is only dropped reads there as one whose session ended
/// with the audio or the job on its way.
fn without_a_session(command: Command) {
    match command {
        Command::Run { reply, .. } => {
            let _ = reply.send(RunReply::NotSent);
        }
        Command::PostProcess { reply, .. } => {
            let _ = reply.send(Err(ServerJobError::Lost { sent: false }));
        }
        // Nobody waits for an answer to any other.
        _ => {}
    }
}

/// Opens a session with `target`: the connection, then the server's
/// `hello`, [`CONNECT_LIMIT`] at most.
async fn connect(dial: &dyn Dial, target: &Target) -> Result<(Socket, Arc<Activity>, Hello), Down> {
    let opening = async {
        let (mut socket, activity) = wire::open(dial, target).await?;
        loop {
            match socket.next().await {
                Some(Ok(Message::Text(text))) => {
                    return match ServerMessage::parse(text.as_str()) {
                        // A server of a build before the post-processing
                        // names none, and reads as one that does none.
                        Ok(ServerMessage::Hello {
                            server,
                            version,
                            models,
                            limits,
                            post_process,
                            ..
                        }) => Ok((
                            socket,
                            activity,
                            Hello {
                                server,
                                version,
                                models,
                                limits,
                                post_process,
                            },
                        )),
                        _ => Err(Down::NotAServer),
                    };
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(_)) => return Err(Down::NotAServer),
                Some(Err(_)) | None => return Err(Down::Unreachable),
            }
        }
    };
    tokio::time::timeout(CONNECT_LIMIT, opening)
        .await
        .unwrap_or(Err(Down::Unreachable))
}

/// Carries one session until it ends.
async fn session(
    socket: Socket,
    activity: Arc<Activity>,
    commands: &mut UnboundedReceiver<Command>,
    target: &Target,
) -> Ended {
    let (mut sink, mut incoming) = socket.split();
    // What goes out, in order. Its writer may wait for the line; this task
    // never does.
    let (out, mut outgoing) = unbounded_channel::<Message>();
    let mut writer = tokio::spawn(async move {
        while let Some(message) = outgoing.recv().await {
            if sink.send(message).await.is_err() {
                return;
            }
        }
        // Nothing more to say: a goodbye.
        let _ = sink.close().await;
    });
    let say = |message: ClientMessage| {
        let _ = out.send(Message::text(message.to_json()));
    };
    // The streams that run, and where their updates go.
    let mut streams: HashMap<OpId, StreamSink> = HashMap::new();
    // The runs under way, and who waits for each.
    let mut runs: HashMap<OpId, oneshot::Sender<RunReply>> = HashMap::new();
    // The post-processings and warm-ups the server hasn't answered.
    let mut pending = Pending::default();
    let mut clock = tokio::time::interval(CHECK);
    clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_ping = Instant::now();
    let mut pings: OpId = 0;
    // The oldest sign of life the server hasn't shown itself since.
    let mut unanswered: Option<Instant> = None;

    let ended = loop {
        tokio::select! {
            message = incoming.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    on_message(text.as_str(), &mut streams, &mut runs, &mut pending);
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break Ended::Lost(Down::Unreachable),
                // The library answers a ping itself; nothing else is ours.
                Some(Ok(_)) => {}
            },
            command = commands.recv() => match command {
                None => break Ended::Closed,
                Some(Command::Target(new)) => {
                    if new.as_ref() != Some(target) {
                        break Ended::Retarget(new);
                    }
                }
                Some(Command::Begin { id, model, language, updates }) => {
                    say(ClientMessage::StreamBegin {
                        id,
                        preview_model: Some(model),
                        // The app writes the text with runs of its own
                        // pieces for now.
                        text_model: None,
                        language,
                    });
                    streams.insert(id, updates);
                }
                Some(Command::Audio { id, message }) => {
                    if streams.contains_key(&id) {
                        let _ = out.send(Message::binary(message));
                    }
                }
                Some(Command::End { id }) => {
                    if streams.remove(&id).is_some() {
                        say(ClientMessage::Cancel { id });
                    }
                }
                Some(Command::Run { id, model, language, audio, reply }) => {
                    say(ClientMessage::Run { id, model, language });
                    let _ = out.send(Message::binary(audio));
                    runs.insert(id, reply);
                }
                Some(Command::Cancel { id }) => {
                    if runs.remove(&id).is_some() {
                        say(ClientMessage::Cancel { id });
                    }
                }
                Some(Command::PostProcess { id, message, reply }) => {
                    let _ = out.send(Message::text(message));
                    pending.sent(id, reply);
                }
                Some(Command::DropPostProcess { id }) => {
                    // Only a job this session still waits for: one that is
                    // answered, or was another session's, is none here.
                    if pending.dropped(id) {
                        say(ClientMessage::Cancel { id });
                    }
                }
                Some(Command::Warm { id, message }) => {
                    let _ = out.send(Message::text(message));
                    pending.warming(id);
                }
                // A session is open.
                Some(Command::Hurry) => {}
            },
            _ = clock.tick() => {
                let now = Instant::now();
                if unanswered.is_some_and(|since| activity.last_sign() >= since) {
                    unanswered = None;
                }
                // A job that waits for its answer is as busy as a run; a
                // warm-up is not.
                let idle = streams.is_empty() && runs.is_empty() && !pending.waiting();
                let every = if idle { PING_IDLE } else { PING_ACTIVE };
                if now.duration_since(last_ping) >= every {
                    pings = pings.wrapping_add(1);
                    say(ClientMessage::Ping { id: pings });
                    last_ping = now;
                    unanswered.get_or_insert(now);
                }
                if unanswered.is_some_and(|since| now.duration_since(since) >= DEAD_AFTER) {
                    break Ended::Lost(Down::Unreachable);
                }
            }
        }
    };
    // The streams' sinks go with the session: nothing more shows. So do the
    // runs' replies and the post-processings': whoever waits sees that the
    // session is gone.
    drop(streams);
    drop(runs);
    drop(pending);
    drop(out);
    match ended {
        // A connection that is gone takes no goodbye.
        Ended::Lost(_) => writer.abort(),
        Ended::Closed | Ended::Retarget(_) => {
            if tokio::time::timeout(Duration::from_secs(1), &mut writer)
                .await
                .is_err()
            {
                writer.abort();
            }
        }
    }
    ended
}

/// Takes one message of the server.
fn on_message(
    text: &str,
    streams: &mut HashMap<OpId, StreamSink>,
    runs: &mut HashMap<OpId, oneshot::Sender<RunReply>>,
    pending: &mut Pending,
) {
    match ServerMessage::parse(text) {
        Ok(ServerMessage::StreamUpdate { id, kind, text, .. }) => {
            if let Some(updates) = streams.get(&id) {
                updates(port_update(kind, text));
            }
        }
        Ok(ServerMessage::StreamRefused { id, reason }) => {
            if streams.remove(&id).is_some() {
                info!("The DanyWhere server shows no words for a recording ({reason:?})");
            }
        }
        Ok(ServerMessage::StreamEnded { id }) => {
            streams.remove(&id);
        }
        Ok(ServerMessage::RunDone {
            id, text, language, ..
        }) => {
            if let Some(reply) = runs.remove(&id) {
                let _ = reply.send(RunReply::Done { text, language });
            }
        }
        Ok(ServerMessage::RunFailed { id, code }) => {
            if let Some(reply) = runs.remove(&id) {
                let _ = reply.send(RunReply::Failed(code));
            }
        }
        Ok(ServerMessage::PostProcessQueued { id, position }) => pending.queued(id, position),
        Ok(ServerMessage::PostProcessDone { id, result }) => pending.done(id, result),
        Ok(ServerMessage::PostProcessFailed {
            id,
            code,
            reason,
            status,
            answer,
        }) => pending.failed(id, code, reason, status, answer),
        Ok(ServerMessage::PostProcessWarmed { id, ms }) => pending.warmed(id, ms),
        Ok(ServerMessage::Error { code, id: Some(id) }) => {
            if streams.remove(&id).is_some() {
                info!("The DanyWhere server ended a recording's stream ({code:?})");
            }
            if let Some(reply) = runs.remove(&id) {
                let _ = reply.send(RunReply::Failed(code));
            }
            pending.refused(id, code);
        }
        Ok(ServerMessage::Error { code, id: None }) => {
            info!("The DanyWhere server refused a message ({code:?})");
        }
        // Answers to signs of life, and what a later version added.
        Ok(_) | Err(_) => {}
    }
}
