//! DanyWhere: downloading the local post-processing model (`local_llm`).
//!
//! Its file comes over the same resumable HTTP transport as a speech model's
//! mirror download ([`ModelManager::download_http_resumable_with_events`]):
//! progress, cancel with the partial kept, resume with `Range`, and the
//! sha256 check before the file counts. It reports under its own download
//! id ([`download_id`]) with the speech models' events, so the frontend's
//! download store shows it the same way.

use super::download::{HttpDownloadEvent, HttpDownloadOutcome};
use super::{ModelManager, ProgressTarget};
use crate::local_llm::catalog::LocalModel;
use anyhow::Result;
use hf_hub::api::tokio::CancellationToken;
use log::info;
use std::path::{Path, PathBuf};
use tauri::Emitter;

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

/// Fetches `model` from `url` into `models_dir`, resuming a partial, and
/// moves it into place once its size and sha256 are right.
async fn fetch_local_model(
    models_dir: &Path,
    model: &LocalModel,
    url: &str,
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
    let outcome = ModelManager::download_http_resumable_with_events(
        &download_id(model),
        url,
        &partial,
        Some(model.size_bytes),
        Some(model.sha256),
        cancel,
        emit,
    )
    .await?;
    if matches!(outcome, HttpDownloadOutcome::Completed) {
        std::fs::rename(&partial, &target)?;
    }
    Ok(outcome)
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

impl ModelManager {
    /// Where the models are, the local model's folder inside it.
    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    /// Bytes of `model`'s interrupted download (0 when there is none).
    pub fn local_model_partial_bytes(&self, model: &LocalModel) -> u64 {
        partial_path(&self.models_dir, model)
            .metadata()
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    }

    /// Whether `model`'s download runs now.
    pub fn is_local_model_downloading(&self, model: &LocalModel) -> bool {
        self.cancel_flags
            .lock()
            .unwrap()
            .contains_key(&download_id(model))
    }

    /// Downloads `model`; [`ModelManager::cancel_download`] with its
    /// [`download_id`] stops it and keeps the partial.
    pub async fn download_local_model(&self, model: &'static LocalModel) -> Result<()> {
        let id = download_id(model);
        let cancel = CancellationToken::new();
        {
            let mut flags = self.cancel_flags.lock().unwrap();
            if flags.contains_key(&id) {
                anyhow::bail!("{} is already downloading", model.name);
            }
            flags.insert(id.clone(), cancel.clone());
        }
        let target = ProgressTarget::own(&id);
        let app_handle = self.app_handle.clone();
        let emit_id = id.clone();
        let result = fetch_local_model(
            &self.models_dir,
            model,
            &model.url(),
            &cancel,
            &move |event| {
                let _ = match event {
                    HttpDownloadEvent::Progress(progress) => app_handle.emit(
                        "model-download-progress",
                        target.progress(
                            progress.downloaded,
                            progress.total,
                            progress.bytes_per_sec,
                        ),
                    ),
                    HttpDownloadEvent::VerificationStarted => {
                        app_handle.emit("model-verification-started", &emit_id)
                    }
                    HttpDownloadEvent::VerificationCompleted => {
                        app_handle.emit("model-verification-completed", &emit_id)
                    }
                };
            },
        )
        .await;
        self.cancel_flags.lock().unwrap().remove(&id);
        match result {
            Ok(HttpDownloadOutcome::Completed) => {
                info!("{} downloaded and verified", model.name);
                let _ = self.app_handle.emit("model-download-complete", &id);
                Ok(())
            }
            Ok(HttpDownloadOutcome::Cancelled) => {
                info!("Download of {} cancelled; the partial stays", model.name);
                let _ = self.app_handle.emit("model-download-cancelled", &id);
                Ok(())
            }
            Err(error) => {
                let _ = self.app_handle.emit("model-download-failed", &id);
                Err(error)
            }
        }
    }

    /// Deletes `model`'s file and any partial; the server running it stops
    /// first (`local_llm::shutdown_for_delete` in the command).
    pub fn delete_local_model(&self, model: &LocalModel) -> Result<()> {
        remove_local_model(&self.models_dir, model)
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
            ..crate::local_llm::catalog::GEMMA_4_12B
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
        let outcome =
            fetch_local_model(dir.path(), model, &url, &CancellationToken::new(), &|_| {})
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

    #[tokio::test]
    async fn an_interrupted_download_goes_on_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let model = model_for(BODY);
        let partial = partial_path(dir.path(), model);
        std::fs::create_dir_all(partial.parent().unwrap()).unwrap();
        std::fs::write(&partial, &BODY[..10]).unwrap();
        let (url, ranges) = serve(BODY).await;
        fetch_local_model(dir.path(), model, &url, &CancellationToken::new(), &|_| {})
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
        let result =
            fetch_local_model(dir.path(), model, &url, &CancellationToken::new(), &|_| {}).await;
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
        let outcome = fetch_local_model(dir.path(), model, &url, &cancel, &|_| {})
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

    #[test]
    fn the_download_reports_under_an_id_of_its_own() {
        assert_eq!(
            download_id(&crate::local_llm::catalog::GEMMA_4_12B),
            "local-llm:gemma-4-12b"
        );
    }
}
