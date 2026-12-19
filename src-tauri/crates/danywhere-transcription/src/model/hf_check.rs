//! Where the Hugging Face fallback downloads from, and the check of what it
//! delivers against the catalog.

use super::fetch::FileTransfer;
use super::hf_cache::{remove_file_if_present, unshared_blob};
use super::ModelManager;
use anyhow::Result;
use danywhere_core::catalog::PinnedFile;
use danywhere_core::events::{CoreEvent, DownloadEvent};
use hf_hub::api::tokio::ApiBuilder;
use hf_hub::Cache;
use log::{info, warn};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Where hf-hub downloads from and into: the environment's (`HF_ENDPOINT`,
/// `HF_HOME`) in the app. Tests point it at a local stand-in server and a
/// cache of their own.
#[derive(Clone, Debug, Default)]
pub(super) struct HfOrigin {
    endpoint: Option<String>,
    cache_dir: Option<PathBuf>,
}

impl HfOrigin {
    /// A client for this origin, before the per-attempt settings.
    pub(super) fn api_builder(&self) -> ApiBuilder {
        let builder = match &self.cache_dir {
            Some(dir) => ApiBuilder::from_cache(Cache::new(dir.clone())),
            None => ApiBuilder::from_env(),
        };
        match &self.endpoint {
            Some(endpoint) => builder.with_endpoint(endpoint.clone()),
            None => builder,
        }
    }
}

impl ModelManager {
    /// Check the file Hugging Face delivered at `path` against the size and
    /// SHA-256 the catalog pins for it, off the async runtime as the mirror's
    /// check is, and with the same events, so the window says "Verifying".
    /// A file that doesn't match is deleted, its bytes with it, and the
    /// error says so in the mirror's words. A file the catalog doesn't list
    /// has nothing to be checked against and is taken as it is.
    pub(super) async fn check_hf_download(
        &self,
        transfer: &FileTransfer<'_>,
        path: &Path,
    ) -> Result<()> {
        let Some(pinned) = transfer.pinned.clone() else {
            info!(
                "{} isn't in the catalog: no size or hash to check it against",
                transfer.label
            );
            return Ok(());
        };
        let model_id = transfer.progress.model_id.clone();
        self.events
            .send(CoreEvent::Download(DownloadEvent::VerificationStarted {
                model_id: model_id.clone(),
            }));
        let label = transfer.label.to_string();
        let path = path.to_path_buf();
        let checked = tokio::task::spawn_blocking(move || check_pinned(&path, &pinned, &label))
            .await
            .map_err(|e| anyhow::anyhow!("SHA256 task panicked: {}", e))?;
        // Over either way: a refused detector doesn't stop its model's
        // download, whose bar must not stay at "Verifying".
        self.events
            .send(CoreEvent::Download(DownloadEvent::VerificationCompleted {
                model_id,
            }));
        checked
    }
}

/// Whether `path` holds the file `pinned` describes; if not, it is deleted.
fn check_pinned(path: &Path, pinned: &PinnedFile, label: &str) -> Result<()> {
    match matches_pin(path, pinned, label) {
        Ok(true) => {
            info!("SHA256 verified for {}", label);
            Ok(())
        }
        Ok(false) => {
            discard(path);
            Err(anyhow::anyhow!(
                "Download verification failed for {}: file is corrupt. Please retry.",
                label
            ))
        }
        Err(e) => {
            discard(path);
            Err(anyhow::anyhow!(
                "Failed to verify download for {}: {}. Please retry.",
                label,
                e
            ))
        }
    }
}

/// The size first, which costs nothing, then the hash.
fn matches_pin(path: &Path, pinned: &PinnedFile, label: &str) -> Result<bool> {
    let size = fs::metadata(path)?.len();
    if size != pinned.size_bytes {
        warn!(
            "{} from Hugging Face has {} bytes, the catalog says {}",
            label, size, pinned.size_bytes
        );
        return Ok(false);
    }
    let sha256 = ModelManager::compute_sha256(path)?;
    if sha256 != pinned.sha256 {
        warn!(
            "SHA256 mismatch for {} from Hugging Face: expected {}, got {}",
            label, pinned.sha256, sha256
        );
        return Ok(false);
    }
    Ok(true)
}

/// Delete a file hf-hub put into its cache: the snapshot's pointer and the
/// blob it points at, unless another file shares that blob. What can't be
/// removed is logged; the error the caller returns says the file is no good.
fn discard(pointer: &Path) {
    let deleting = HashSet::from([pointer.to_path_buf()]);
    match unshared_blob(pointer, &deleting) {
        Ok(Some(blob)) => {
            if let Err(e) = remove_file_if_present(&blob) {
                warn!("Couldn't delete the refused download's bytes: {}", e);
            }
        }
        Ok(None) => {}
        Err(e) => warn!("Keeping HF cache blob for {:?}: {}", pointer, e),
    }
    if let Err(e) = remove_file_if_present(pointer) {
        warn!("Couldn't delete the refused download: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::super::fetch::FileTransfer;
    use super::super::hf_cache::hf_cached_paths_in;
    use super::super::*;
    use super::HfOrigin;
    use danywhere_core::app_paths::SystemDirs;
    use danywhere_core::catalog::{MirrorFile, PinnedFile};
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::settings::testing::MemoryFile;
    use hf_hub::{Cache, Repo, RepoType};
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use tempfile::TempDir;

    const REPO: &str = "someone/speech-gguf";
    const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";
    const FILE: &str = "speech-Q8_0.gguf";

    fn sha_hex(data: &[u8]) -> String {
        format!("{:x}", Sha256::digest(data))
    }

    /// A stand-in for Hugging Face that answers every file request with
    /// `body`, the way hf-hub asks for it: a one-byte probe for the metadata,
    /// then byte ranges. Returns its address.
    ///
    /// It answers by the range asked, which `llm_test_server::http_server`
    /// can't, but keeps that server's rules: only a request below its own
    /// path is answered, so another test's stray request takes nothing, and
    /// each connection is read on a thread of its own with a time limit.
    fn stand_in_hub(body: Vec<u8>) -> String {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let path = format!(
            "/test-server-{}-hub-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let body = Arc::new(body);
        let own = path.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let body = body.clone();
                let own = own.clone();
                std::thread::spawn(move || answer(stream, &own, &body));
            }
        });
        format!("http://{addr}{path}")
    }

    fn answer(mut stream: TcpStream, own: &str, body: &[u8]) {
        if stream
            .set_read_timeout(Some(std::time::Duration::from_secs(60)))
            .is_err()
        {
            return;
        }
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut byte) {
                Ok(0) | Err(_) => return,
                Ok(_) => head.push(byte[0]),
            }
        }
        let target = String::from_utf8_lossy(&head)
            .split(' ')
            .nth(1)
            .unwrap_or_default()
            .to_string();
        if !target.starts_with(&format!("{own}/")) {
            return;
        }
        let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
        let last = body.len() - 1;
        let (start, stop) = head
            .lines()
            .find_map(|line| line.strip_prefix("range: bytes="))
            .and_then(|range| range.trim().split_once('-'))
            .map(|(start, stop)| {
                let stop = stop.parse::<usize>().map_or(last, |stop| stop.min(last));
                (start.parse::<usize>().unwrap(), stop)
            })
            .unwrap_or((0, last));
        let slice = &body[start..=stop];
        let reply = format!(
            "HTTP/1.1 206 Partial Content\r\netag: \"{etag}\"\r\nx-repo-commit: {REVISION}\r\n\
             content-range: bytes {start}-{stop}/{total}\r\ncontent-length: {len}\r\n\
             connection: close\r\n\r\n",
            etag = sha_hex(body),
            total = body.len(),
            len = slice.len(),
        );
        let _ = stream.write_all(reply.as_bytes());
        let _ = stream.write_all(slice);
    }

    struct Fixture {
        manager: ModelManager,
        sink: Arc<RecordingSink>,
        cache: TempDir,
        _data: TempDir,
    }

    /// A manager whose Hugging Face is `endpoint`, with a cache of its own.
    fn manager_fetching_from(endpoint: String) -> Fixture {
        let data = TempDir::new().unwrap();
        let cache = TempDir::new().unwrap();
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let sink = Arc::new(RecordingSink::default());
        let mut manager =
            ModelManager::new(&paths, sink.clone(), Arc::new(MemoryFile::default())).unwrap();
        manager.hf_origin = HfOrigin {
            endpoint: Some(endpoint),
            cache_dir: Some(cache.path().to_path_buf()),
        };
        sink.take();
        Fixture {
            manager,
            sink,
            cache,
            _data: data,
        }
    }

    /// The test file, whose mirror fails (nothing listens there), so the
    /// Hugging Face fallback fetches it.
    fn transfer(pinned: Option<PinnedFile>) -> FileTransfer<'static> {
        FileTransfer {
            label: "speech",
            repo_id: REPO,
            revision: REVISION,
            filename: FILE,
            folder: None,
            mirrors: vec![MirrorFile {
                url: format!("http://127.0.0.1:1/{FILE}"),
                sha256: pinned
                    .as_ref()
                    .map_or_else(String::new, |p| p.sha256.clone()),
                size_bytes: pinned.as_ref().map_or(0, |p| p.size_bytes),
            }],
            pinned,
            progress: ProgressTarget::own("speech"),
        }
    }

    /// Every copy of the test file in `cache`, dangling links included.
    fn copies(cache: &TempDir) -> Vec<PathBuf> {
        hf_cached_paths_in(
            &[Cache::new(cache.path().to_path_buf())],
            REPO,
            REVISION,
            FILE,
        )
    }

    /// Where hf-hub keeps the bytes of `body` (its blob, named by the ETag).
    fn blob(cache: &TempDir, body: &[u8]) -> PathBuf {
        Cache::new(cache.path().to_path_buf())
            .repo(Repo::new(REPO.to_string(), RepoType::Model))
            .blob_path(&sha_hex(body))
    }

    fn verification_events(sink: &RecordingSink) -> Vec<CoreEvent> {
        sink.take()
            .into_iter()
            .filter(|event| {
                matches!(
                    event,
                    CoreEvent::Download(
                        DownloadEvent::VerificationStarted { .. }
                            | DownloadEvent::VerificationCompleted { .. }
                    )
                )
            })
            .collect()
    }

    fn checked(model_id: &str) -> Vec<CoreEvent> {
        vec![
            CoreEvent::Download(DownloadEvent::VerificationStarted {
                model_id: model_id.into(),
            }),
            CoreEvent::Download(DownloadEvent::VerificationCompleted {
                model_id: model_id.into(),
            }),
        ]
    }

    // Finding 26 of the architecture review: the server of the fallback
    // sends other bytes than the catalog pins, of the same size. The file is
    // refused with the reason the mirror gives, and no copy stays behind.
    #[tokio::test]
    async fn a_wrong_file_from_the_fallback_is_refused_and_deleted() {
        let pinned_bytes = vec![7u8; 4096];
        let served = vec![66u8; 4096];
        let f = manager_fetching_from(stand_in_hub(served.clone()));
        let pin = PinnedFile {
            size_bytes: 4096,
            sha256: sha_hex(&pinned_bytes),
        };

        let result = f
            .manager
            .fetch_hf_file(&transfer(Some(pin)), &CancellationToken::new())
            .await;

        let error = result.expect_err("a file other than the pinned one was taken");
        assert!(
            error.to_string().contains("file is corrupt"),
            "unexpected error: {error:#}"
        );
        assert_eq!(copies(&f.cache), Vec::<PathBuf>::new());
        assert!(!blob(&f.cache, &served).exists(), "its bytes stayed");
        assert_eq!(verification_events(&f.sink), checked("speech"));
    }

    // A file of another size than the catalog's is refused as well, even
    // when its hash were right.
    #[tokio::test]
    async fn a_file_of_another_size_is_refused() {
        let served = vec![66u8; 1000];
        let f = manager_fetching_from(stand_in_hub(served.clone()));
        let pin = PinnedFile {
            size_bytes: 4096,
            sha256: sha_hex(&served),
        };

        let result = f
            .manager
            .fetch_hf_file(&transfer(Some(pin)), &CancellationToken::new())
            .await;

        let error = result.expect_err("a file of another size was taken");
        assert!(
            error.to_string().contains("file is corrupt"),
            "unexpected error: {error:#}"
        );
        assert_eq!(copies(&f.cache), Vec::<PathBuf>::new());
        assert!(!blob(&f.cache, &served).exists(), "its bytes stayed");
    }

    // The pinned file arrives: it stays, and the check is reported like the
    // mirror's, so the window can say "Verifying".
    #[tokio::test]
    async fn the_pinned_file_is_checked_and_kept() {
        let served: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
        let f = manager_fetching_from(stand_in_hub(served.clone()));
        let pin = PinnedFile {
            size_bytes: served.len() as u64,
            sha256: sha_hex(&served),
        };

        let result = f
            .manager
            .fetch_hf_file(&transfer(Some(pin)), &CancellationToken::new())
            .await;

        assert!(result.expect("the pinned file was refused"));
        let copies = copies(&f.cache);
        assert_eq!(copies.len(), 1, "{copies:?}");
        assert_eq!(fs::read(&copies[0]).unwrap(), served);
        assert_eq!(verification_events(&f.sink), checked("speech"));
    }

    // A file the catalog doesn't list has nothing to be checked against: it
    // is taken as before, without a check.
    #[tokio::test]
    async fn a_file_the_catalog_does_not_pin_is_taken_unchecked() {
        let served = vec![66u8; 4096];
        let f = manager_fetching_from(stand_in_hub(served.clone()));

        let result = f
            .manager
            .fetch_hf_file(&transfer(None), &CancellationToken::new())
            .await;

        assert!(result.expect("an unpinned file was refused"));
        assert_eq!(copies(&f.cache).len(), 1);
        assert_eq!(verification_events(&f.sink), Vec::<CoreEvent>::new());
    }

    // What the fallback fetches for a speech model carries the catalog's
    // pin, so it is checked.
    #[test]
    fn the_fallback_checks_catalog_files_against_their_pin() {
        let model = danywhere_core::catalog::CATALOG
            .first()
            .expect("the catalog offers a model");
        let ModelSource::HuggingFace { repo_id, revision } = &model.source else {
            panic!("{}: not from Hugging Face", model.id);
        };
        let file = model.files.first().expect("the model has a file");
        let id = format!("{repo_id}/{}", file.filename);
        let transfer = FileTransfer::model(&id, repo_id, revision, &file.filename, 0);
        let pinned = transfer
            .pinned
            .expect("the speech model's file is not pinned");
        assert_eq!(pinned.size_bytes, file.size_bytes);
    }
}
