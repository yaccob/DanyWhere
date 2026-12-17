//! A piece on its way while it is still being spoken
//! ([`RunEngine::begin_run`]): the same form as a piece sent whole, in one
//! request whose body grows with the recording.
//!
//! - The file comes first in the form and the fields after it, since the
//!   language may be known only at the piece's end; the server reads the
//!   form whole before it looks at either.
//! - The WAV's head names the longest the piece can get, since its length is
//!   in front of its samples: the server takes the samples that are there.
//! - Its body has no length, so it goes out in chunks. Dropping the piece
//!   ends the connection in the middle of the form, and the server runs
//!   nothing of it.
//! - It is asked once: whoever sent it has the audio, and sends the piece
//!   whole when this gives no text, with the tries that has.
//!
//! [`RunEngine::begin_run`]: danywhere_core::recognition::RunEngine::begin_run

use std::io;
use std::time::Duration;

use danywhere_core::recognition::{RunAhead, RunError, RunRequest, RunText};
use danywhere_core::speech_model_map::MapModel;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::AbortHandle;

use super::{
    authorized, boundary_for, end_of_form, fields_of, file_head, form_field, found_away, kind_of,
    samples_of, text_of, token_of, wav_head, SharplightClient, SharplightTarget,
};

/// The body's next bytes.
enum Part {
    More(Vec<u8>),
    /// The form ends with these. A body whose parts stop without them was
    /// dropped, and must not end as if it were whole.
    Last(Vec<u8>),
}

/// A piece being sent while it is spoken.
pub(super) struct SpokenPiece {
    client: SharplightClient,
    model: MapModel,
    boundary: String,
    /// Where the body's parts go.
    body: mpsc::UnboundedSender<Part>,
    /// What the server answered.
    answer: Option<oneshot::Receiver<Result<RunText, RunError>>>,
    /// The request, which a dropped piece ends.
    request: AbortHandle,
    /// Counts the engine's cancels.
    cancels: watch::Sender<u64>,
}

impl SpokenPiece {
    /// Opens the request for a piece of `longest` samples at most. Never
    /// waits: what is fed queues until the connection takes it.
    pub(super) fn begin(
        client: &SharplightClient,
        model: MapModel,
        target: SharplightTarget,
        longest: usize,
        cancels: watch::Sender<u64>,
    ) -> Self {
        let boundary = boundary_for(longest);
        let (body, queued) = mpsc::unbounded_channel();
        let mut head = file_head(&boundary);
        head.extend_from_slice(&wav_head(longest));
        let _ = body.send(Part::More(head));
        let (done, answer) = oneshot::channel();
        let http = client.0.http.clone();
        let content_type = format!("multipart/form-data; boundary={boundary}");
        let request = client.0.tasks.spawn(async move {
            let _ = done.send(send(http, target, content_type, queued).await);
        });
        Self {
            client: client.clone(),
            model,
            boundary,
            body,
            answer: Some(answer),
            request: request.abort_handle(),
            cancels,
        }
    }
}

/// The one request of a piece, with the body that comes out of `queued`.
async fn send(
    http: reqwest::Client,
    target: SharplightTarget,
    content_type: String,
    queued: mpsc::UnboundedReceiver<Part>,
) -> Result<RunText, RunError> {
    let bearer = token_of(&target).await?;
    let body = futures_util::stream::unfold(Some(queued), |queued| async move {
        let mut queued = queued?;
        Some(match queued.recv().await {
            Some(Part::More(bytes)) => (Ok(bytes), Some(queued)),
            Some(Part::Last(bytes)) => (Ok(bytes), None),
            None => (Err(io::Error::other("the piece was dropped")), None),
        })
    });
    let response = authorized(
        http.post(target.endpoint.transcriptions()),
        bearer.as_deref(),
    )
    .header(reqwest::header::CONTENT_TYPE, content_type)
    .body(reqwest::Body::wrap_stream(body))
    .send()
    .await
    .map_err(|error| RunError::Unreachable {
        reason: format!("the Sharplight server wasn't reached ({})", kind_of(&error)),
        sent: !error.is_connect(),
    })?;
    text_of(response).await
}

impl RunAhead for SpokenPiece {
    fn feed(&mut self, pcm: &[f32]) {
        // A request that has ended already says so at the finish.
        let _ = self.body.send(Part::More(samples_of(pcm)));
    }

    fn finish(
        mut self: Box<Self>,
        request: &RunRequest,
        limit: Duration,
    ) -> Result<RunText, RunError> {
        if request.translate {
            return Err(RunError::Failed(
                "a translation goes to an address of its own".to_string(),
            ));
        }
        // Before the form ends: a cancel from here on is this run's.
        let mut cancels = self.cancels.subscribe();
        cancels.borrow_and_update();
        let mut end = b"\r\n".to_vec();
        for (name, value) in fields_of(&self.model, request) {
            end.extend_from_slice(form_field(&self.boundary, name, &value).as_bytes());
        }
        end.extend_from_slice(end_of_form(&self.boundary).as_bytes());
        let _ = self.body.send(Part::Last(end));
        let ended = || RunError::Failed("the piece's request ended without an answer".to_string());
        let answer = self.answer.take().ok_or_else(ended)?;
        // The link finds the server unreachable meanwhile, or busy once this
        // piece went unanswered within its wait: no answer comes.
        let lost = self.client.until_given_up();
        self.client
            .wait_for(async move {
                tokio::select! {
                    answer = tokio::time::timeout(limit, answer) => match answer {
                        Ok(answer) => answer.unwrap_or_else(|_| Err(ended())),
                        Err(_) => Err(RunError::Unreachable {
                            reason: format!(
                                "the server didn't answer within {} ms",
                                limit.as_millis()
                            ),
                            sent: true,
                        }),
                    },
                    _ = cancels.changed() => Err(RunError::Cancelled),
                    away = lost => Err(RunError::Unreachable {
                        reason: found_away(away),
                        sent: true,
                    }),
                }
            })
            .unwrap_or_else(|| Err(ended()))
            .inspect(|_| self.client.piece_taken())
            .inspect_err(|error| {
                if matches!(error, RunError::Unreachable { .. }) {
                    self.client.piece_lost();
                }
            })
    }

    /// The link asks at once, as after a piece that didn't reach the
    /// server: where it finds the server unreachable, or busy, this run and
    /// the piece sent whole end ([`SharplightClient::until_given_up`]);
    /// where it finds it answering, both go on.
    fn when_unanswered(&self) -> Box<dyn FnOnce() + Send> {
        let client = self.client.clone();
        Box::new(move || client.piece_unanswered())
    }
}

impl Drop for SpokenPiece {
    fn drop(&mut self) {
        self.request.abort();
    }
}
