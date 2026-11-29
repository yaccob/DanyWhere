//! DanyWhere: the input source cache every application keeps of its own.
//!
//! macOS gives each application a cache of the input sources in the user's
//! cache folder (`$(getconf DARWIN_USER_CACHE_DIR)<bundle id>/`, the files
//! `com.apple.IntlDataCache.le` and `com.apple.IntlDataCache.le.kbdx`). An
//! application whose cache was written before DanyWhere's input source was
//! added never uses that source: when DanyWhere selects it, the application
//! neither starts the input method nor hands it its text field, so nothing
//! can be inserted (found 2026-11-29 on macOS 27 with DanyWhere NoAX:
//! TextEdit's cache of 2026-11-26 lacked the source and every end shortcut
//! but the ctrl+Space service failed; Safari's cache had it and inserted).
//! macOS rebuilds neither on adding the source nor on restarting the
//! application, only when the cache is missing at the application's next
//! start. A running application keeps what it read at its start.
//!
//! So DanyWhere removes the caches that lack its source ([`remove_stale`]);
//! each application then builds a new one, with the source, when it next
//! starts. [`state`] tells whether one application's cache knows the source.

use std::fs;
use std::path::Path;

/// The two files of an application's input source cache.
pub const CACHE_FILES: [&str; 2] = [
    "com.apple.IntlDataCache.le",
    "com.apple.IntlDataCache.le.kbdx",
];

/// The file that lists the input sources; a cache knows a source when its
/// id appears in it.
pub const INDEX_FILE: &str = "com.apple.IntlDataCache.le.kbdx";

/// What one application's input source cache says about a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheState {
    /// The application has no cache (never built one, or it was removed and
    /// the application hasn't started since).
    Missing,
    /// The cache lists the source.
    Knows,
    /// The cache doesn't list the source: the application ignores it.
    Lacks,
}

/// The state of the input source cache of the application `bundle_id` under
/// `root` (the user's cache folder) for the source `source_id`. A cache that
/// can't be read counts as missing.
pub fn state(root: &Path, bundle_id: &str, source_id: &str) -> CacheState {
    if !is_folder_name(bundle_id) {
        return CacheState::Missing;
    }
    match read_index(&root.join(bundle_id)) {
        Some(index) if lists(&index, source_id) => CacheState::Knows,
        Some(_) => CacheState::Lacks,
        None => CacheState::Missing,
    }
}

/// Whether `name` can only name a folder directly under the cache folder.
fn is_folder_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/')
}

/// The index file of the cache in `folder`, if it is a regular file (not a
/// symbolic link) that can be read.
fn read_index(folder: &Path) -> Option<Vec<u8>> {
    let path = folder.join(INDEX_FILE);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    fs::read(path).ok()
}

/// Whether `index` lists `id`: the id followed by a byte that can't be part
/// of an id (the cache ends each id with a NUL), so a longer id that starts
/// the same doesn't count.
fn lists(index: &[u8], id: &str) -> bool {
    let id = id.as_bytes();
    if id.is_empty() || index.len() < id.len() {
        return false;
    }
    let part_of_id = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    index.windows(id.len()).enumerate().any(|(at, window)| {
        window == id
            && index
                .get(at + id.len())
                .is_none_or(|next| !part_of_id(*next))
    })
}

/// Removes under `root` (the user's cache folder) the input source cache of
/// every application that lacks `source_id`. Returns the bundle ids (the
/// folders' names) whose cache it removed, sorted. Only regular files with
/// the two cache names in a folder directly under `root` are touched, never
/// a symbolic link, never the shared cache at `root` itself; a cache that
/// can't be read stays.
pub fn remove_stale(root: &Path, source_id: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let folder = entry.path();
        match read_index(&folder) {
            Some(index) if !lists(&index, source_id) => {}
            _ => continue,
        }
        let mut gone = false;
        for file in CACHE_FILES {
            let path = folder.join(file);
            let is_file = fs::symlink_metadata(&path)
                .map(|meta| meta.file_type().is_file())
                .unwrap_or(false);
            if is_file {
                match fs::remove_file(&path) {
                    Ok(()) => gone |= file == INDEX_FILE,
                    Err(e) => log::warn!(
                        "Input source caches: couldn't remove {}: {e}",
                        path.display()
                    ),
                }
            }
        }
        if gone {
            removed.push(name);
        }
    }
    removed.sort();
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const SOURCE: &str = "com.yaccob.danywhere.inputmethod.DanyWhere";

    /// A cache folder with the given applications' caches; `Some(true)`
    /// writes an index that lists the source, `Some(false)` one that
    /// doesn't, `None` a folder without a cache.
    fn root_with(apps: &[(&str, Option<bool>)]) -> tempfile::TempDir {
        let root = tempfile::tempdir().expect("temp dir");
        for (bundle_id, cache) in apps {
            let folder = root.path().join(bundle_id);
            fs::create_dir_all(&folder).expect("folder");
            if let Some(knows) = cache {
                write_cache(&folder, *knows);
            }
        }
        root
    }

    fn write_cache(folder: &Path, knows: bool) {
        let mut index =
            b"\x00\x01kbdx\x00com.apple.keylayout.German\x00com.apple.PressAndHold\x00".to_vec();
        if knows {
            index.extend_from_slice(SOURCE.as_bytes());
            index.push(0);
        }
        index.extend_from_slice(b"com.apple.inputmethod.Kotoeri\x00");
        fs::write(folder.join(INDEX_FILE), index).expect("index");
        fs::write(folder.join(CACHE_FILES[0]), b"\x00le").expect("le");
    }

    fn has_cache(root: &Path, bundle_id: &str) -> (bool, bool) {
        let folder = root.join(bundle_id);
        (
            folder.join(CACHE_FILES[0]).exists(),
            folder.join(CACHE_FILES[1]).exists(),
        )
    }

    #[test]
    fn state_tells_knows_lacks_and_missing() {
        let root = root_with(&[
            ("com.apple.Safari", Some(true)),
            ("com.apple.TextEdit", Some(false)),
            ("com.apple.Terminal", None),
        ]);
        assert_eq!(
            state(root.path(), "com.apple.Safari", SOURCE),
            CacheState::Knows
        );
        assert_eq!(
            state(root.path(), "com.apple.TextEdit", SOURCE),
            CacheState::Lacks
        );
        assert_eq!(
            state(root.path(), "com.apple.Terminal", SOURCE),
            CacheState::Missing
        );
        assert_eq!(
            state(root.path(), "com.microsoft.Outlook", SOURCE),
            CacheState::Missing
        );
    }

    #[test]
    fn a_similar_id_does_not_count_as_the_source() {
        let root = root_with(&[("com.apple.TextEdit", None)]);
        let folder = root.path().join("com.apple.TextEdit");
        fs::write(
            folder.join(INDEX_FILE),
            b"\x00com.yaccob.danywhere.inputmethod.DanyWhereX\x00com.pais.handy.noax.inputmethod.DanyWhere\x00",
        )
        .expect("index");
        assert_eq!(
            state(root.path(), "com.apple.TextEdit", SOURCE),
            CacheState::Lacks
        );
    }

    #[test]
    fn remove_stale_removes_only_caches_that_lack_the_source() {
        let root = root_with(&[
            ("com.apple.Safari", Some(true)),
            ("com.apple.TextEdit", Some(false)),
            ("com.microsoft.Outlook", Some(false)),
            ("com.apple.Terminal", None),
        ]);
        let removed = remove_stale(root.path(), SOURCE);
        assert_eq!(
            removed,
            vec![
                "com.apple.TextEdit".to_string(),
                "com.microsoft.Outlook".to_string()
            ]
        );
        assert_eq!(has_cache(root.path(), "com.apple.Safari"), (true, true));
        assert_eq!(has_cache(root.path(), "com.apple.TextEdit"), (false, false));
        assert_eq!(
            has_cache(root.path(), "com.microsoft.Outlook"),
            (false, false)
        );
        assert!(
            root.path().join("com.apple.TextEdit").is_dir(),
            "the folder stays"
        );
        assert_eq!(
            state(root.path(), "com.apple.TextEdit", SOURCE),
            CacheState::Missing
        );
        // A second run finds nothing more to do.
        assert!(remove_stale(root.path(), SOURCE).is_empty());
    }

    #[test]
    fn remove_stale_leaves_other_files_and_the_shared_cache_alone() {
        let root = root_with(&[("com.apple.TextEdit", Some(false))]);
        let other = root.path().join("com.apple.TextEdit").join("Cache.db");
        fs::write(&other, b"keep").expect("other");
        // The shared cache directly in the cache folder lacks the source too,
        // but it isn't an application's.
        fs::write(
            root.path().join(INDEX_FILE),
            b"\x00com.apple.keylayout.German\x00",
        )
        .expect("shared");
        fs::write(root.path().join(CACHE_FILES[0]), b"\x00le").expect("shared le");
        let removed = remove_stale(root.path(), SOURCE);
        assert_eq!(removed, vec!["com.apple.TextEdit".to_string()]);
        assert!(other.exists());
        assert!(root.path().join(INDEX_FILE).exists());
        assert!(root.path().join(CACHE_FILES[0]).exists());
    }

    #[cfg(unix)]
    #[test]
    fn remove_stale_never_follows_a_symbolic_link() {
        let root = root_with(&[]);
        let elsewhere = root_with(&[("target", Some(false))]);
        let linked: PathBuf = root.path().join("com.example.Linked");
        std::os::unix::fs::symlink(elsewhere.path().join("target"), &linked).expect("folder link");
        let app = root.path().join("com.example.FileLinks");
        fs::create_dir_all(&app).expect("folder");
        std::os::unix::fs::symlink(
            elsewhere.path().join("target").join(INDEX_FILE),
            app.join(INDEX_FILE),
        )
        .expect("file link");
        assert!(remove_stale(root.path(), SOURCE).is_empty());
        assert_eq!(has_cache(elsewhere.path(), "target"), (true, true));
    }

    #[test]
    fn remove_stale_in_a_missing_folder_does_nothing() {
        let root = root_with(&[]);
        assert!(remove_stale(&root.path().join("gone"), SOURCE).is_empty());
    }
}
