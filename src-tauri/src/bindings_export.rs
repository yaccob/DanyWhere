//! Where a debug build writes `src/bindings.ts` at its start.
//!
//! Only a debug build exports the bindings (`#[cfg(debug_assertions)]` at the
//! call in `src-tauri/src/lib.rs`; a release build never does). The file goes
//! into the source tree the binary was built from, found by the crate's
//! folder at compile time, never by the working directory: a debug package
//! started elsewhere has another one (an AppImage's runtime starts it inside
//! its read-only image), and writing there failed the start. A package whose
//! source tree isn't on this computer exports nothing.

use std::path::{Path, PathBuf};

/// The bindings file of the source tree whose `src-tauri` is
/// `manifest_dir`, or `None` where that tree has no `src` folder.
pub(crate) fn target_in(manifest_dir: &Path) -> Option<PathBuf> {
    let tree = manifest_dir.parent()?;
    let src = tree.join("src");
    src.is_dir().then(|| src.join("bindings.ts"))
}

/// The bindings file of the tree this binary was built from.
pub(crate) fn target() -> Option<PathBuf> {
    target_in(Path::new(env!("CARGO_MANIFEST_DIR")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_lies_in_the_source_tree_whatever_the_working_directory() {
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir(tree.path().join("src-tauri")).unwrap();
        std::fs::create_dir(tree.path().join("src")).unwrap();
        let found = target_in(&tree.path().join("src-tauri")).unwrap();
        assert!(found.is_absolute(), "{found:?}");
        assert_eq!(
            found.parent().unwrap().canonicalize().unwrap(),
            tree.path().join("src").canonicalize().unwrap()
        );
        assert_eq!(found.file_name().unwrap(), "bindings.ts");
    }

    #[test]
    fn a_package_without_its_source_tree_exports_nothing() {
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir(tree.path().join("src-tauri")).unwrap();
        assert_eq!(target_in(&tree.path().join("src-tauri")), None);
    }

    #[test]
    fn this_build_exports_into_its_own_tree() {
        let found = target().unwrap();
        assert!(found.is_absolute(), "{found:?}");
        assert!(found.exists(), "{found:?}");
    }
}
