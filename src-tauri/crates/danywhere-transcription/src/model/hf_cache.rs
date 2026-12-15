//! The Hugging Face caches: where a model's file lies in them, and how one
//! file's copies leave them without another file's bytes.

use super::ModelManager;
use danywhere_core::app_paths::AppPaths;
use hf_hub::{Cache, Repo, RepoType};
use log::{info, warn};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Return the active HF cache followed by the pre-v0.9.6 cache for portable
/// upgrades. Downloads still use `Cache::from_env()` and therefore only write
/// to the active portable cache.
pub(super) fn hf_caches(paths: &AppPaths) -> Vec<Cache> {
    let current = Cache::from_env();
    let mut caches = vec![current.clone()];

    if paths.is_portable() {
        let legacy = paths
            .previous_hf_home()
            .map(|home| Cache::new(home.join("hub")))
            .unwrap_or_default();
        if legacy.path() != current.path() {
            caches.push(legacy);
        }
    }

    caches
}

pub(super) fn hf_cached_path(
    paths: &AppPaths,
    repo_id: &str,
    revision: &str,
    filename: &str,
) -> Option<PathBuf> {
    hf_cached_path_in(&hf_caches(paths), repo_id, revision, filename)
}

/// Reuse an existing file regardless of which revision originally downloaded it.
/// Prefer the requested pin, then main, then other snapshots.
fn hf_cached_path_in(
    caches: &[Cache],
    repo_id: &str,
    revision: &str,
    filename: &str,
) -> Option<PathBuf> {
    hf_cached_paths_in(caches, repo_id, revision, filename)
        .into_iter()
        .find(|path| path.is_file())
}

/// Whether `name` can be a snapshot folder of the HF cache: one plain name of
/// ASCII letters, digits, `-` and `_` (a commit hash is 40 hex characters),
/// never a path.
fn is_snapshot_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Snapshot directories in lookup order, with the active cache winning ties.
/// Shared by lookup, discovery and deletion; no catalog revision history needed.
pub(super) fn hf_snapshot_paths(caches: &[Cache], repo_id: &str, revision: &str) -> Vec<PathBuf> {
    let mut snapshots = Vec::new();
    for (cache_index, cache) in caches.iter().enumerate() {
        let repo_dir = cache
            .path()
            .join(Repo::new(repo_id.to_string(), RepoType::Model).folder_name());
        let root = repo_dir.join("snapshots");
        let refs = repo_dir.join("refs");
        // A ref names a commit; anything else (a path) is not followed.
        let read_ref = |name: &str| {
            fs::read_to_string(refs.join(name))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|commit| is_snapshot_name(commit))
        };
        let pin = read_ref(revision).unwrap_or_else(|| revision.to_string());
        let main = read_ref("main");
        // Known refs still work when directory listing is unavailable.
        let mut paths = vec![root.join(&pin), root.join(revision)];
        if let Some(main) = &main {
            paths.push(root.join(main));
        }
        match fs::read_dir(&root) {
            Ok(entries) => paths.extend(entries.flatten().map(|e| e.path())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => warn!("Couldn't list HF snapshots at {:?}: {}", root, e),
        }
        for path in paths.into_iter().filter(|path| path.is_dir()) {
            let Some(commit) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let rank = if commit == revision || commit == pin {
                0
            } else if main.as_deref() == Some(commit) {
                1
            } else {
                2
            };
            snapshots.push((rank, cache_index, path));
        }
    }
    snapshots.sort();
    snapshots.dedup();
    snapshots.into_iter().map(|(_, _, path)| path).collect()
}

/// Include dangling pointers so deleting a model cleans up all of its copies.
pub(super) fn hf_cached_paths_in(
    caches: &[Cache],
    repo_id: &str,
    revision: &str,
    filename: &str,
) -> Vec<PathBuf> {
    hf_snapshot_paths(caches, repo_id, revision)
        .into_iter()
        .map(|snapshot| snapshot.join(filename))
        .filter(|path| path.is_file() || path.is_symlink())
        .collect()
}

/// The `models--org--name` dir a cached file lives in.
fn hf_repo_dir(cached_file: &Path) -> Option<PathBuf> {
    cached_file
        .ancestors()
        .find(|dir| {
            dir.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("models--"))
        })
        .map(Path::to_path_buf)
}

/// The blob a snapshot pointer owns, if it may be deleted along with it:
/// `None` for plain files (on Windows hf-hub's symlink fallback renames the
/// blob into the snapshot), dangling pointers (copies at other pins can share
/// a blob that's already gone), targets outside the repo's `blobs/`, and blobs
/// another filename still references.
pub(super) fn unshared_blob(
    pointer: &Path,
    deleting: &HashSet<PathBuf>,
) -> std::io::Result<Option<PathBuf>> {
    let is_symlink = fs::symlink_metadata(pointer)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    let Some(repo_dir) = hf_repo_dir(pointer).filter(|_| is_symlink) else {
        return Ok(None);
    };
    let blob = match fs::canonicalize(pointer) {
        Ok(blob) => blob,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // Only delete actual HF blobs, not arbitrary symlink targets.
    let blobs = fs::canonicalize(repo_dir.join("blobs"))?;
    if blob.parent() != Some(blobs.as_path())
        || blob_is_shared(&repo_dir.join("snapshots"), &blob, deleting)?
    {
        return Ok(None);
    }
    Ok(Some(blob))
}

/// Preserve blobs referenced by another filename, including files in subfolders.
/// Listing errors are returned rather than guessing that a blob is unshared.
fn blob_is_shared(dir: &Path, blob: &Path, deleting: &HashSet<PathBuf>) -> std::io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if deleting.contains(&path) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if blob_is_shared(&path, blob, deleting)? {
                return Ok(true);
            }
        } else if kind.is_symlink() {
            match fs::canonicalize(&path) {
                Ok(target) if target == blob => return Ok(true),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(false)
}

/// `fs::remove_file`, where a file that's already gone counts as nothing
/// removed rather than an error, so deleting stays idempotent.
pub(super) fn remove_file_if_present(path: &Path) -> std::io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        // Name the file: a delete can stop partway through several copies.
        Err(e) => Err(std::io::Error::new(
            e.kind(),
            format!("couldn't remove {}: {}", path.display(), e),
        )),
    }
}

impl ModelManager {
    /// Remove a filename's snapshot pointers and unshared blobs from the HF
    /// cache. Everything else in the repo (other quants, refs) is left
    /// untouched. Returns whether anything was removed, or the error that kept
    /// the model's file on disk.
    pub(super) fn delete_hf_cache_file(
        paths: &AppPaths,
        repo_id: &str,
        revision: &str,
        filename: &str,
    ) -> std::io::Result<bool> {
        Self::delete_hf_cache_file_in(&hf_caches(paths), repo_id, revision, filename)
    }

    /// Remove every cached copy of this filename and its unshared blobs.
    /// Leave the repo's other files and empty directories alone.
    fn delete_hf_cache_file_in(
        caches: &[Cache],
        repo_id: &str,
        revision: &str,
        filename: &str,
    ) -> std::io::Result<bool> {
        let pointers = hf_cached_paths_in(caches, repo_id, revision, filename);
        let deleting: HashSet<PathBuf> = pointers.iter().cloned().collect();

        let mut deleted = false;
        for pointer in pointers {
            // The blob goes first: if it can't be removed, the pointer still
            // marks the model as downloaded, which stays true.
            match unshared_blob(&pointer, &deleting) {
                Ok(Some(blob)) => {
                    info!("Deleting HF cache blob at: {:?}", blob);
                    deleted |= remove_file_if_present(&blob)?;
                }
                Ok(None) => {}
                // Can't tell which blob it is or whether it's shared (e.g.
                // canonicalize is unsupported on some Windows volumes): keep
                // the blob rather than fail the delete or guess. At worst
                // its space stays used.
                Err(e) => warn!("Keeping HF cache blob for {:?}: {}", pointer, e),
            }
            info!("Deleting HF cache file at: {:?}", pointer);
            deleted |= remove_file_if_present(&pointer)?;
        }

        Ok(deleted)
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{add_cached_model, catalog_model};
    use super::*;
    use danywhere_core::model_spec::{ModelDescriptor, ModelSource};
    use std::collections::HashMap;
    use tempfile::TempDir;

    #[test]
    fn test_hf_cached_path_falls_back_to_legacy_cache() {
        let active = TempDir::new().unwrap();
        let legacy = TempDir::new().unwrap();
        let expected = add_cached_model(
            legacy.path(),
            "handy-computer/test-model",
            "old-revision",
            "model.gguf",
        );
        let caches = vec![
            Cache::new(active.path().to_path_buf()),
            Cache::new(legacy.path().to_path_buf()),
        ];

        assert_eq!(
            hf_cached_path_in(
                &caches,
                "handy-computer/test-model",
                "old-revision",
                "model.gguf"
            ),
            Some(expected)
        );
    }

    #[test]
    fn test_hf_cached_path_prefers_active_cache() {
        let active = TempDir::new().unwrap();
        let legacy = TempDir::new().unwrap();
        let expected = add_cached_model(
            active.path(),
            "handy-computer/test-model",
            "revision",
            "model.gguf",
        );
        add_cached_model(
            legacy.path(),
            "handy-computer/test-model",
            "revision",
            "model.gguf",
        );
        let caches = vec![
            Cache::new(active.path().to_path_buf()),
            Cache::new(legacy.path().to_path_buf()),
        ];

        assert_eq!(
            hf_cached_path_in(
                &caches,
                "handy-computer/test-model",
                "revision",
                "model.gguf"
            ),
            Some(expected)
        );
    }

    /// A file in snapshot `commit` with no ref pointing at it — how
    /// huggingface_hub leaves a download made at a commit revision, and how an
    /// earlier pin looks once the catalog moves on.
    fn add_unreferenced_snapshot_file(
        cache: &Path,
        repo_id: &str,
        commit: &str,
        filename: &str,
    ) -> PathBuf {
        let path = cache
            .join(format!("models--{}", repo_id.replace('/', "--")))
            .join("snapshots")
            .join(commit)
            .join(filename);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"model").unwrap();
        path
    }

    fn hf_source(desc: &ModelDescriptor) -> (&str, &str) {
        match &desc.source {
            ModelSource::HuggingFace { repo_id, revision } => (repo_id, revision),
            _ => panic!("catalog descriptors are HF-sourced"),
        }
    }

    #[test]
    fn test_cache_lookup_prefers_pin_then_main_then_any_snapshot() {
        let cache = TempDir::new().unwrap();
        let repo = "someone/model";
        let revision = "a".repeat(40);
        let old = add_unreferenced_snapshot_file(cache.path(), repo, "unknown", "model.gguf");
        let main = add_cached_model(cache.path(), repo, "main", "model.gguf");
        let pin = add_unreferenced_snapshot_file(cache.path(), repo, &revision, "model.gguf");
        let caches = vec![Cache::new(cache.path().to_path_buf())];

        assert_eq!(
            hf_cached_paths_in(&caches, repo, &revision, "model.gguf"),
            vec![pin.clone(), main.clone(), old.clone()]
        );
        for expected in [pin, main, old] {
            assert_eq!(
                hf_cached_path_in(&caches, repo, &revision, "model.gguf"),
                Some(expected.clone())
            );
            fs::remove_file(expected).unwrap();
        }
        assert!(hf_cached_path_in(&caches, repo, &revision, "model.gguf").is_none());
    }

    /// A ref file names a commit; one that holds a path (absolute or with
    /// `..`) leads neither the lookup nor a delete out of the cache.
    #[test]
    fn test_cache_lookup_follows_only_refs_that_name_a_commit() {
        let root = TempDir::new().unwrap();
        let cache = root.path().join("cache");
        let repo = "someone/model";
        let repo_dir = cache.join(Repo::new(repo.to_string(), RepoType::Model).folder_name());
        fs::create_dir_all(repo_dir.join("snapshots")).unwrap();
        fs::create_dir_all(repo_dir.join("refs")).unwrap();
        let outside = root.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        let caches = vec![Cache::new(cache.clone())];

        let mut followed = Vec::new();
        for target in [
            outside.to_string_lossy().into_owned(),
            "../../../outside".to_string(),
        ] {
            fs::write(outside.join("model.gguf"), b"not from the cache").unwrap();
            fs::write(repo_dir.join("refs").join("main"), &target).unwrap();
            let found = hf_cached_paths_in(&caches, repo, "main", "model.gguf");
            ModelManager::delete_hf_cache_file_in(&caches, repo, "main", "model.gguf").unwrap();
            if !found.is_empty() || !outside.join("model.gguf").exists() {
                followed.push(target);
            }
        }
        assert!(
            followed.is_empty(),
            "{} of 2 refs led out of the cache: {followed:?}",
            followed.len()
        );
    }

    #[test]
    fn test_old_q5_is_discovered_and_survives_deleting_all_q8_copies() {
        let desc = catalog_model("handy-computer/whisper-large-v3-turbo-gguf/");
        let (repo, revision) = hf_source(desc);
        let q5 = desc.files.iter().find(|f| f.quant == "Q5_K_M").unwrap();
        let q8 = desc.default_file().unwrap();
        assert_eq!(q8.quant, "Q8_0");

        let cache = TempDir::new().unwrap();
        let legacy = TempDir::new().unwrap();
        let old = add_unreferenced_snapshot_file(cache.path(), repo, "unknown", &q5.filename);
        let caches = vec![
            Cache::new(cache.path().to_path_buf()),
            Cache::new(legacy.path().to_path_buf()),
        ];
        for cache in &caches {
            for rev in [revision, "main", "unknown"] {
                add_unreferenced_snapshot_file(cache.path(), repo, rev, &q8.filename);
            }
        }
        let readme = old.parent().unwrap().join("README.md");
        fs::write(&readme, "unrelated file").unwrap();

        let mut models = HashMap::new();
        ModelManager::seed_catalog_models(&mut models);
        ModelManager::discover_hf_cache_models_in(cache.path(), &mut models);
        let info = &models[&format!("{repo}/{}", q5.filename)];
        assert!(info.is_downloaded);
        assert_eq!(info.name, format!("{} (Q5_K_M)", desc.name));
        assert!(models.contains_key(&desc.id));

        assert!(
            ModelManager::delete_hf_cache_file_in(&caches, repo, revision, &q8.filename).unwrap()
        );
        assert!(hf_cached_paths_in(&caches, repo, revision, &q8.filename).is_empty());
        assert_eq!(
            hf_cached_path_in(&caches, repo, revision, &q5.filename),
            Some(old)
        );
        assert!(readme.exists());
    }

    /// An HF-style cached file: a snapshot symlink to a blob named after its
    /// content, so copies at several revisions can share one blob.
    #[cfg(unix)]
    fn add_cached_blob(cache: &Path, repo_id: &str, commit: &str, filename: &str) -> PathBuf {
        let repo_dir = cache.join(format!("models--{}", repo_id.replace('/', "--")));
        let blob = repo_dir.join("blobs").join("b".repeat(64));
        fs::create_dir_all(blob.parent().unwrap()).unwrap();
        fs::write(&blob, b"model").unwrap();
        let pointer = repo_dir.join("snapshots").join(commit).join(filename);
        fs::create_dir_all(pointer.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&blob, &pointer).unwrap();
        pointer
    }

    #[cfg(unix)]
    #[test]
    fn test_delete_preserves_other_filenames_sharing_a_blob() {
        let cache = TempDir::new().unwrap();
        let repo = "someone/model";
        let first = add_cached_blob(cache.path(), repo, "first", "model.gguf");
        let second = add_cached_blob(cache.path(), repo, "second", "model.gguf");
        let other = add_cached_blob(cache.path(), repo, "second", "other.gguf");
        let blob = fs::canonicalize(&other).unwrap();
        let caches = vec![Cache::new(cache.path().to_path_buf())];

        assert!(
            ModelManager::delete_hf_cache_file_in(&caches, repo, "main", "model.gguf").unwrap()
        );
        assert!(fs::symlink_metadata(first).is_err());
        assert!(fs::symlink_metadata(second).is_err());
        assert!(other.is_file());
        assert!(
            ModelManager::delete_hf_cache_file_in(&caches, repo, "main", "other.gguf").unwrap()
        );
        assert!(!blob.exists());
    }

    #[cfg(unix)]
    #[test]
    fn test_delete_reports_a_file_it_cant_remove() {
        // A file that can't be removed (in use on Windows, permissions) must
        // fail the delete, not report success while the model stays on disk.
        use std::os::unix::fs::PermissionsExt;

        let desc = catalog_model("handy-computer/canary-180m-flash-gguf/");
        let (repo_id, revision) = hf_source(desc);
        let filename = &desc.default_file().unwrap().filename;
        let caches_in = |cache: &TempDir| vec![Cache::new(cache.path().to_path_buf())];
        let lock =
            |dir: &Path, mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();

        // Plain file (hf-hub's no-symlink layout) in a read-only snapshot.
        let cache = TempDir::new().unwrap();
        let file = add_cached_model(cache.path(), repo_id, revision, filename);
        lock(file.parent().unwrap(), 0o555);
        let result =
            ModelManager::delete_hf_cache_file_in(&caches_in(&cache), repo_id, revision, filename);
        lock(file.parent().unwrap(), 0o755);
        assert!(result.is_err(), "undeletable file read as {result:?}");
        assert!(file.exists());

        // Symlinked blob in a read-only blobs dir: the pointer stays, so the
        // entry still (correctly) reads as downloaded.
        let cache = TempDir::new().unwrap();
        let pointer = add_cached_blob(cache.path(), repo_id, revision, filename);
        let blobs = hf_repo_dir(&pointer).unwrap().join("blobs");
        lock(&blobs, 0o555);
        let result =
            ModelManager::delete_hf_cache_file_in(&caches_in(&cache), repo_id, revision, filename);
        lock(&blobs, 0o755);
        assert!(result.is_err(), "undeletable blob read as {result:?}");
        assert!(pointer.exists(), "pointer removed while its blob stayed");
    }
}
