//! DanyWhere: downloading the local post-processing model (`local_llm`).
//!
//! Its file comes over the same resumable HTTP transport as a speech model's
//! mirror download ([`ModelManager::download_http_resumable_with_events`]):
//! progress, cancel with the partial kept, resume with `Range`, and the
//! sha256 check before the file counts. It reports under its own download
//! id ([`download_id`]) with the speech models' events, so the frontend's
//! download store shows it the same way.

use crate::local_llm::catalog::LocalModel;
use anyhow::Result;
use danywhere_core::events::{CoreEvent, DownloadEvent};
use danywhere_transcription::model::download::{HttpDownloadEvent, HttpDownloadOutcome};
use danywhere_transcription::model::{ModelManager, ProgressTarget};
use hf_hub::api::tokio::CancellationToken;
use log::{error, info, warn};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where a download's events go.
type EmitAppEvent<'a> = &'a (dyn Fn(DownloadEvent) + Send + Sync);

/// The id under which `model`'s download reports progress, completion and
/// cancellation.
pub fn download_id(model: &LocalModel) -> String {
    format!("local-llm:{}", model.id)
}

/// The partial file of `model`'s download in `models_dir`.
fn partial_path(models_dir: &Path, model: &LocalModel) -> PathBuf {
    let mut path = crate::local_llm::model_path(models_dir, model).into_os_string();
    path.push(".partial");
    PathBuf::from(path)
}

/// Fetches `model` into `models_dir` from the first of `urls` that delivers
/// it, resuming a partial, and moves it into place once its size and sha256
/// are right.
async fn fetch_local_model(
    models_dir: &Path,
    model: &LocalModel,
    urls: &[String],
    cancel: &CancellationToken,
    emit: &(dyn Fn(HttpDownloadEvent<'_>) + Send + Sync),
) -> Result<HttpDownloadOutcome> {
    let target = crate::local_llm::model_path(models_dir, model);
    if crate::local_llm::is_downloaded(models_dir, model) {
        return Ok(HttpDownloadOutcome::Completed);
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = partial_path(models_dir, model);
    let mut failure = anyhow::anyhow!("no source for {}", model.name);
    for url in urls {
        match ModelManager::download_http_resumable_with_events(
            &download_id(model),
            url,
            &partial,
            Some(model.size_bytes),
            Some(model.sha256),
            cancel,
            emit,
        )
        .await
        {
            Ok(outcome) => {
                if matches!(outcome, HttpDownloadOutcome::Completed) {
                    std::fs::rename(&partial, &target)?;
                }
                return Ok(outcome);
            }
            Err(error) => {
                warn!(
                    "Download of {} from {url} failed: {error:#}; trying the next source",
                    model.name
                );
                failure = error;
            }
        }
    }
    Err(failure)
}

/// Removes `model`'s file and partial from `models_dir`.
fn remove_local_model(models_dir: &Path, model: &LocalModel) -> Result<()> {
    for path in [
        crate::local_llm::model_path(models_dir, model),
        partial_path(models_dir, model),
    ] {
        match std::fs::remove_file(&path) {
            Ok(()) => info!("Deleted {}", path.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Downloads `model` from `url` into `models_dir` and tells `emit` every app
/// event of it: progress and the check under [`download_id`], then exactly
/// one end, complete, cancelled or failed with the error. A start while
/// `model` downloads already is refused without an event, so the running
/// download's progress stays on screen. `cancel_flags` holds the running
/// downloads' tokens.
async fn run_local_model_download(
    models_dir: &Path,
    cancel_flags: &Mutex<HashMap<String, CancellationToken>>,
    model: &LocalModel,
    urls: &[String],
    emit: EmitAppEvent<'_>,
) -> Result<()> {
    let id = download_id(model);
    let cancel = CancellationToken::new();
    {
        let mut flags = cancel_flags.lock().unwrap();
        if flags.contains_key(&id) {
            anyhow::bail!("{} is already downloading", model.name);
        }
        flags.insert(id.clone(), cancel.clone());
    }
    let target = ProgressTarget::own(&id);
    let result = fetch_local_model(models_dir, model, urls, &cancel, &|event| {
        emit(match event {
            HttpDownloadEvent::Progress(progress) => DownloadEvent::Progress(target.progress(
                progress.downloaded,
                progress.total,
                progress.bytes_per_sec,
            )),
            HttpDownloadEvent::VerificationStarted => DownloadEvent::VerificationStarted {
                model_id: id.clone(),
            },
            HttpDownloadEvent::VerificationCompleted => DownloadEvent::VerificationCompleted {
                model_id: id.clone(),
            },
        })
    })
    .await;
    cancel_flags.lock().unwrap().remove(&id);
    match result {
        Ok(HttpDownloadOutcome::Completed) => {
            info!("{} downloaded and verified", model.name);
            emit(DownloadEvent::Complete { model_id: id });
            Ok(())
        }
        Ok(HttpDownloadOutcome::Cancelled) => {
            info!("Download of {} cancelled; the partial stays", model.name);
            emit(DownloadEvent::Cancelled { model_id: id });
            Ok(())
        }
        Err(failure) => {
            // Logged as well as sent: a failed download is otherwise
            // undiagnosable (Handy #1579).
            error!(
                "Download of the local model {} failed: {failure}",
                model.name
            );
            emit(DownloadEvent::Failed {
                model_id: id,
                error: failure.to_string(),
            });
            Err(failure)
        }
    }
}

/// The local model's download on the [`ModelManager`]. A trait, since the
/// manager lives in danywhere-transcription and the local model in the app,
/// which can't add methods to another crate's type; it goes with the local
/// model into its own crate later.
pub(crate) trait LocalModelDownloads {
    /// Bytes of `model`'s interrupted download (0 when there is none).
    fn local_model_partial_bytes(&self, model: &LocalModel) -> u64;

    /// Whether `model`'s download runs now.
    fn is_local_model_downloading(&self, model: &LocalModel) -> bool;

    /// Downloads `model`; [`ModelManager::cancel_download`] with its
    /// [`download_id`] stops it and keeps the partial.
    async fn download_local_model(&self, model: &'static LocalModel) -> Result<()>;

    /// Deletes `model`'s file and any partial; the server running it stops
    /// first (`local_llm::delete` in the command).
    fn delete_local_model(&self, model: &LocalModel) -> Result<()>;
}

/// What a local model's status reads about its file and download
/// (`local_llm::status`).
impl crate::local_llm::status::ModelFiles for ModelManager {
    fn folder(&self) -> &Path {
        self.models_dir()
    }

    fn partial_bytes(&self, model: &LocalModel) -> u64 {
        self.local_model_partial_bytes(model)
    }

    fn downloading(&self, model: &LocalModel) -> bool {
        self.is_local_model_downloading(model)
    }

    fn download_id(&self, model: &LocalModel) -> String {
        download_id(model)
    }

    fn free_disk_bytes(&self) -> Option<u64> {
        crate::local_llm::free_disk_bytes(self.models_dir())
    }
}

impl LocalModelDownloads for ModelManager {
    fn local_model_partial_bytes(&self, model: &LocalModel) -> u64 {
        partial_path(self.models_dir(), model)
            .metadata()
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    }

    fn is_local_model_downloading(&self, model: &LocalModel) -> bool {
        self.download_tokens()
            .lock()
            .unwrap()
            .contains_key(&download_id(model))
    }

    async fn download_local_model(&self, model: &'static LocalModel) -> Result<()> {
        let events = self.event_sink();
        run_local_model_download(
            self.models_dir(),
            self.download_tokens(),
            model,
            &model.urls(),
            &move |event| events.send(CoreEvent::Download(event)),
        )
        .await
    }

    fn delete_local_model(&self, model: &LocalModel) -> Result<()> {
        remove_local_model(self.models_dir(), model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const BODY: &[u8] = b"GGUF and the weights of a very small model";

    fn model_for(body: &[u8]) -> &'static LocalModel {
        Box::leak(Box::new(LocalModel {
            size_bytes: body.len() as u64,
            sha256: Box::leak(format!("{:x}", Sha256::digest(body)).into_boxed_str()),
            ..*crate::local_llm::catalog::testing::gemma_4_12b()
        }))
    }

    /// Serves `body` on every connection, from the requested range on, and
    /// records each request's `Range` header.
    async fn serve(body: &'static [u8]) -> (String, Arc<Mutex<Vec<Option<String>>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/model.gguf", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = ranges.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if socket.read_exact(&mut byte).await.is_err() {
                        break;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let range = head
                    .lines()
                    .find_map(|line| line.strip_prefix("range: bytes="))
                    .map(|range| range.trim().to_string());
                seen.lock().unwrap().push(range.clone());
                let start: usize = range
                    .as_deref()
                    .and_then(|range| range.trim_end_matches('-').parse().ok())
                    .unwrap_or(0);
                let rest = &body[start..];
                let response = if start > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\ncontent-length: {}\r\ncontent-range: bytes {}-{}/{}\r\nconnection: close\r\n\r\n",
                        rest.len(),
                        start,
                        body.len() - 1,
                        body.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        rest.len()
                    )
                };
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.write_all(rest).await;
                let _ = socket.shutdown().await;
            }
        });
        (url, ranges)
    }

    #[tokio::test]
    async fn a_download_puts_the_checked_file_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        let (url, _) = serve(BODY).await;
        let outcome = fetch_local_model(
            dir.path(),
            model,
            std::slice::from_ref(&url),
            &CancellationToken::new(),
            &|_| {},
        )
        .await
        .unwrap();
        assert!(matches!(outcome, HttpDownloadOutcome::Completed));
        assert!(crate::local_llm::is_downloaded(dir.path(), model));
        assert!(!partial_path(dir.path(), model).exists());
        assert_eq!(
            std::fs::read(crate::local_llm::model_path(dir.path(), model)).unwrap(),
            BODY
        );
    }

    /// Answers every request with 404, as DanyWhere's own server does for a
    /// file it doesn't hold.
    async fn refuse() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/model.gguf", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if socket.read_exact(&mut byte).await.is_err() {
                        break;
                    }
                    head.push(byte[0]);
                }
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                    )
                    .await;
                let _ = socket.shutdown().await;
            }
        });
        url
    }

    /// A source that doesn't deliver (DanyWhere's own server without the
    /// file, or a network that blocks it) hands over to the next one.
    #[tokio::test]
    async fn a_source_that_fails_hands_over_to_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        let missing = refuse().await;
        let (url, _) = serve(BODY).await;
        let outcome = fetch_local_model(
            dir.path(),
            model,
            &[missing, url],
            &CancellationToken::new(),
            &|_| {},
        )
        .await
        .unwrap();
        assert!(matches!(outcome, HttpDownloadOutcome::Completed));
        assert_eq!(
            std::fs::read(crate::local_llm::model_path(dir.path(), model)).unwrap(),
            BODY
        );
    }

    #[tokio::test]
    async fn an_interrupted_download_goes_on_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        let partial = partial_path(dir.path(), model);
        std::fs::create_dir_all(partial.parent().unwrap()).unwrap();
        std::fs::write(&partial, &BODY[..10]).unwrap();
        let (url, ranges) = serve(BODY).await;
        fetch_local_model(
            dir.path(),
            model,
            std::slice::from_ref(&url),
            &CancellationToken::new(),
            &|_| {},
        )
        .await
        .unwrap();
        assert_eq!(ranges.lock().unwrap()[0].as_deref(), Some("10-"));
        assert!(crate::local_llm::is_downloaded(dir.path(), model));
    }

    #[tokio::test]
    async fn a_file_with_the_wrong_checksum_never_counts() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(b"what the catalog expects, same length as BODY..");
        let wrong: &'static [u8] = b"what the server sends instead, same length here";
        assert_eq!(wrong.len() as u64, model.size_bytes);
        let (url, _) = serve(wrong).await;
        let result = fetch_local_model(
            dir.path(),
            model,
            std::slice::from_ref(&url),
            &CancellationToken::new(),
            &|_| {},
        )
        .await;
        assert!(result.is_err());
        assert!(!crate::local_llm::is_downloaded(dir.path(), model));
        assert!(!crate::local_llm::model_path(dir.path(), model).exists());
        assert!(
            !partial_path(dir.path(), model).exists(),
            "the bad bytes are gone"
        );
    }

    #[tokio::test]
    async fn a_cancelled_download_keeps_its_partial() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        let partial = partial_path(dir.path(), model);
        std::fs::create_dir_all(partial.parent().unwrap()).unwrap();
        std::fs::write(&partial, &BODY[..10]).unwrap();
        let (url, _) = serve(BODY).await;
        let cancel = CancellationToken::new();
        cancel.cancel();
        let outcome = fetch_local_model(
            dir.path(),
            model,
            std::slice::from_ref(&url),
            &cancel,
            &|_| {},
        )
        .await
        .unwrap();
        assert!(matches!(outcome, HttpDownloadOutcome::Cancelled));
        assert_eq!(std::fs::read(&partial).unwrap(), &BODY[..10]);
        assert!(!crate::local_llm::is_downloaded(dir.path(), model));
    }

    #[test]
    fn deleting_removes_the_file_and_its_partial() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        let path = crate::local_llm::model_path(dir.path(), model);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, BODY).unwrap();
        std::fs::write(partial_path(dir.path(), model), b"x").unwrap();
        remove_local_model(dir.path(), model).unwrap();
        assert!(!path.exists());
        assert!(!partial_path(dir.path(), model).exists());
        remove_local_model(dir.path(), model).unwrap();
    }

    type Events = Arc<Mutex<Vec<DownloadEvent>>>;

    /// Runs a download as the app does and records every event of it.
    async fn download_recording_events(
        dir: &Path,
        cancel_flags: &Mutex<HashMap<String, CancellationToken>>,
        model: &'static LocalModel,
        url: &str,
    ) -> (Result<()>, Vec<DownloadEvent>) {
        let urls = [url.to_string()];
        let events: Events = Arc::default();
        let seen = events.clone();
        let result = run_local_model_download(dir, cancel_flags, model, &urls, &move |event| {
            seen.lock().unwrap().push(event)
        })
        .await;
        let events = events.lock().unwrap().clone();
        (result, events)
    }

    /// The events that aren't progress.
    fn steps(events: &[DownloadEvent]) -> Vec<&DownloadEvent> {
        events
            .iter()
            .filter(|event| !matches!(event, DownloadEvent::Progress(_)))
            .collect()
    }

    #[tokio::test]
    async fn a_failed_download_reports_its_failure_once_with_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(b"what the catalog expects, same length as BODY..");
        let (url, _) = serve(b"what the server sends instead, same length here").await;
        let flags = Mutex::default();
        let (result, events) = download_recording_events(dir.path(), &flags, model, &url).await;
        assert!(result.is_err());
        let failed: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                DownloadEvent::Failed { model_id, error } => Some((model_id, error)),
                _ => None,
            })
            .collect();
        assert_eq!(
            failed.len(),
            1,
            "one failure, not {}: {events:?}",
            failed.len()
        );
        assert_eq!(*failed[0].0, download_id(model));
        assert!(!failed[0].1.is_empty(), "the failure says why");
        assert!(!events
            .iter()
            .any(|event| matches!(event, DownloadEvent::Complete { .. })));
        assert!(
            flags.lock().unwrap().is_empty(),
            "nothing counts as running"
        );
    }

    #[tokio::test]
    async fn a_second_start_leaves_the_running_download_alone() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        let (url, ranges) = serve(BODY).await;
        let running = CancellationToken::new();
        let flags = Mutex::new(HashMap::from([(download_id(model), running.clone())]));
        let (result, events) = download_recording_events(dir.path(), &flags, model, &url).await;
        assert!(result.is_err(), "the second start is refused");
        assert!(
            events.is_empty(),
            "the running download's progress stays on screen: {events:?}"
        );
        assert!(ranges.lock().unwrap().is_empty(), "nothing was fetched");
        assert!(!running.is_cancelled());
        assert!(
            flags.lock().unwrap().contains_key(&download_id(model)),
            "the running download still counts as running"
        );
    }

    #[tokio::test]
    async fn a_download_reports_progress_the_check_and_one_end() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        let (url, _) = serve(BODY).await;
        let flags = Mutex::default();
        let (result, events) = download_recording_events(dir.path(), &flags, model, &url).await;
        result.unwrap();
        let id = download_id(model);
        let progress: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                DownloadEvent::Progress(progress) => Some(progress),
                _ => None,
            })
            .collect();
        assert!(!progress.is_empty());
        assert!(progress.iter().all(|progress| progress.model_id == id));
        // The check, then one end, and nothing after it.
        assert_eq!(
            steps(&events),
            [
                &DownloadEvent::VerificationStarted {
                    model_id: id.clone()
                },
                &DownloadEvent::VerificationCompleted {
                    model_id: id.clone()
                },
                &DownloadEvent::Complete {
                    model_id: id.clone()
                },
            ]
        );
        assert_eq!(
            events.last(),
            Some(&DownloadEvent::Complete { model_id: id })
        );
        assert!(flags.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_cancelled_download_reports_only_that() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        // A server that takes the request and never answers, so the download
        // waits until the user cancels.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/model.gguf", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let _held = listener.accept().await;
            std::future::pending::<()>().await;
        });
        let flags: Arc<Mutex<HashMap<String, CancellationToken>>> = Arc::default();
        let id = download_id(model);
        let (watched, watched_id) = (flags.clone(), id.clone());
        tokio::spawn(async move {
            loop {
                if let Some(token) = watched.lock().unwrap().get(&watched_id) {
                    token.cancel();
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        });
        let (result, events) = download_recording_events(dir.path(), &flags, model, &url).await;
        result.unwrap();
        assert_eq!(
            steps(&events),
            [&DownloadEvent::Cancelled { model_id: id }],
            "one end: {events:?}"
        );
        assert!(flags.lock().unwrap().is_empty());
    }

    #[test]
    fn the_download_reports_under_an_id_of_its_own() {
        assert_eq!(
            download_id(crate::local_llm::catalog::testing::gemma_4_12b()),
            "local-llm:gemma-4-12b"
        );
    }
}
