use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::recognition::{
    LoadError, LoadRequest, Loaded, RunAhead, RunEngine, RunError, RunRequest, RunText,
};
use danywhere_core::speech_model_map::MapModel;
use danywhere_core::speech_server::ServerDown;
use tokio::sync::watch;

use super::piece::Piece;
use super::{found_away, spoken, SharplightClient, Status, FIRST_ANSWER};
use crate::server_client::LinkState;

/// A Sharplight server's runs of whole pieces, as the core's `RunEngine`.
/// Cheap to clone; every clone is the same engine.
#[derive(Clone)]
pub struct SharplightRuns(pub(super) Arc<Runs>);

pub(super) struct Runs {
    pub(super) client: SharplightClient,
    /// The model the last load found on offer.
    pub(super) held: Mutex<Option<MapModel>>,
    /// Counts the cancels; a run stops at the first one after its start.
    pub(super) cancels: watch::Sender<u64>,
}

impl SharplightRuns {
    fn held(&self) -> Option<MapModel> {
        self.0
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl RunEngine for SharplightRuns {
    /// Asks whether the server offers the model of the file `request` names
    /// for pieces; nothing is loaded anywhere. A server set a moment ago is
    /// given [`FIRST_ANSWER`] to answer its first model list.
    fn load(&self, request: &LoadRequest, _limit: Duration) -> Result<Loaded, LoadError> {
        let file = request
            .model
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let Some(catalog_id) = danywhere_core::catalog::catalog_id_of_file(file) else {
            return Err(format!("no model of the catalog has the file '{file}'").into());
        };
        let client = &self.0.client;
        let unknown =
            |status: &Status| status.set_aside || matches!(status.state, LinkState::Connecting);
        if unknown(&client.0.status.borrow()) {
            let mut status = client.0.status.subscribe();
            let _ = client.wait_for(async move {
                let _ =
                    tokio::time::timeout(FIRST_ANSWER, status.wait_for(|status| !unknown(status)))
                        .await;
            });
        }
        let LinkState::Connected(hello) = client.state() else {
            return Err("no Sharplight server answers".to_string().into());
        };
        // The map holds only what the server lists, as the offer does.
        let map = client.map();
        let Some(model) = map
            .model_of(catalog_id)
            .filter(|model| model.whole)
            .cloned()
        else {
            return Err(format!(
                "the server '{}' lists no model that writes the text of {catalog_id}",
                hello.server
            )
            .into());
        };
        *self.0.held.lock().unwrap_or_else(PoisonError::into_inner) = Some(model.clone());
        Ok(Loaded {
            provider: "server".to_string(),
            device: hello.server,
            takes_vocabulary: model.takes_prompt,
            translates: model.translates,
            needs_language: model.needs_language,
        })
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        let Some(model) = self.held() else {
            return Err(RunError::Failed(
                "the server holds no model for this engine".to_string(),
            ));
        };
        let Some(target) = self.0.client.target() else {
            return Err(RunError::Unreachable {
                reason: "no Sharplight server is set".to_string(),
                sent: false,
            });
        };
        // Before anything waits: a cancel from here on is this run's.
        let mut cancels = self.0.cancels.subscribe();
        cancels.borrow_and_update();
        let mut cancelled_later = cancels.clone();
        // The model's files are here and the core's rule says that a run
        // hands the server nothing now (the link found it away for any
        // reason, the sign-in has ended): nothing goes out, and this
        // computer takes over at once, as the overlay's sign and the tray's
        // line already say (`danywhere_core::server_sign::run_hands_audio`).
        if !request.only_there && !self.0.client.0.status.borrow().hands_audio(&target) {
            return Err(RunError::Unreachable {
                reason: "the link to the Sharplight server found it away".to_string(),
                sent: false,
            });
        }
        // The link knows that the server isn't reached: the audio goes
        // nowhere, and this computer takes over at once. Where it can't,
        // the server is asked once more first.
        if self.0.client.unreachable() {
            let mut cancelled = cancels.clone();
            let reached = request.only_there.then(|| {
                let reached = self.0.client.reached_after_all();
                self.0.client.wait_for(async move {
                    tokio::select! {
                        reached = reached => Ok(reached),
                        _ = cancelled.changed() => Err(RunError::Cancelled),
                    }
                })
            });
            match reached.flatten() {
                Some(Ok(true)) => {}
                Some(Err(cancelled)) => return Err(cancelled),
                Some(Ok(false)) | None => {
                    return Err(RunError::Unreachable {
                        reason: "the link to the Sharplight server found it unreachable"
                            .to_string(),
                        sent: false,
                    })
                }
            }
        }
        let piece = Piece::of(&model, request, pcm);
        let http = self.0.client.0.http.clone();
        let again = self.0.client.0.connect_again_after;
        // An ask that finds the server unreachable meanwhile (the one a
        // dictation's start sent, say) ends the wait: the run needn't find
        // out by itself, which a server that takes the connection and never
        // answers would make it wait for its whole limit.
        // So does one that finds it busy after the dictation's piece sent
        // while it was spoken got no answer within its wait.
        let lost = self.0.client.until_given_up();
        // The server, the sign-in or something in between said why the
        // piece isn't taken.
        let refused = Arc::new(Mutex::new(None));
        let refusal = Arc::clone(&refused);
        let outcome = self
            .0
            .client
            .wait_for(async move {
                // Nothing has gone out before the piece's first try.
                let unsent = AtomicBool::new(true);
                tokio::select! {
                    outcome = tokio::time::timeout(limit, piece.send(&http, &target, again, &unsent, &refusal)) => {
                        // The limit ended: the audio went out unless no
                        // connection was tried yet or the server refused the
                        // last one that was.
                        outcome.unwrap_or_else(|_| Err(RunError::Unreachable {
                            reason: format!("the server didn't answer within {} ms", limit.as_millis()),
                            sent: !unsent.load(Ordering::SeqCst),
                        }))
                    }
                    _ = cancels.changed() => Err(RunError::Cancelled),
                    away = lost => Err(RunError::Unreachable {
                        reason: found_away(away),
                        sent: !unsent.load(Ordering::SeqCst),
                    }),
                }
            })
            .unwrap_or_else(|| {
                Err(RunError::Failed(
                    "the run's task ended without an answer".to_string(),
                ))
            })
            ;
        // Escape while the piece waited to go out once more to a busy
        // server: the person ended it, not the server.
        let fault = refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .filter(|_| outcome != Err(RunError::Cancelled));
        if let Err(error) = &outcome {
            // An ended sign-in sends nothing too (`token_error`), but it is
            // a refusal, not a lost server. A busy server that left the
            // piece sent once more without an answer is lost.
            let lost = matches!(error, RunError::Unreachable { .. })
                && fault.is_none_or(|fault| {
                    matches!(fault, ServerDown::Unreachable | ServerDown::Busy)
                });
            if lost {
                self.0.client.piece_lost();
            }
            // The server, the sign-in or something in between answered at
            // once, and the link may still have the server answering: it
            // asks now, for the dictation, so that what the person reads
            // names why (a sign-in ended, an account not let in, a busy
            // server, a hotel's page) and not "can't take it now". A piece
            // nothing else runs waits for that answer (the dictation's end
            // reads the link at once); one this computer runs anyway doesn't.
            if let Some(fault) = fault {
                self.0
                    .client
                    .piece_refused(fault, !request.only_there && !lost);
                // Escape ends the wait. A busy server that then left the
                // piece without an answer has given its reason already, and
                // the dictation waits for nothing more.
                if request.only_there && !(lost && fault == ServerDown::Busy) {
                    let answered = self.0.client.reached_after_all();
                    let waited = self.0.client.wait_for(async move {
                        tokio::select! {
                            _ = answered => false,
                            _ = cancelled_later.changed() => true,
                        }
                    });
                    if waited == Some(true) {
                        return Err(RunError::Cancelled);
                    }
                }
            }
        } else {
            self.0.client.piece_taken();
        }
        outcome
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

    fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
        let model = self.held()?;
        let target = self.0.client.target()?;
        Some(Box::new(spoken::SpokenPiece::begin(
            &self.0.client,
            model,
            target,
            longest,
            self.0.cancels.clone(),
        )))
    }
}
