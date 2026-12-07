//! Finds the command line tools DanyWhere inserts with on Linux (`wtype`,
//! `wl-copy`, `ydotool`, …) by reading `PATH` itself, without the help of
//! another program.
//!
//! Asking the program `which` for them fails where it isn't installed (a
//! minimal Fedora, Fedora's container image): every tool then counts as
//! missing, and on Wayland the paste keys go out through X11, where no
//! Wayland window gets them.

use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// Whether `tool` is installed: this process can start it by its name.
pub(crate) fn is_installed(tool: &str) -> bool {
    is_on_path(tool, std::env::var_os("PATH").as_deref())
}

/// Whether one of the folders of `path`, the value of `PATH`, holds a file
/// named `tool` that this process may execute.
///
/// The folders are read as the system reads them when it starts a program by
/// its name: an empty or a relative one counts from the current folder.
/// Without a `PATH` nothing is found.
fn is_on_path(tool: &str, path: Option<&OsStr>) -> bool {
    let Some(path) = path else {
        return false;
    };
    std::env::split_paths(path).any(|folder| is_executable_file(&folder.join(tool)))
}

/// A file, or a link to one, that this process may execute.
fn is_executable_file(file: &Path) -> bool {
    // A folder passes the permission check too (there it means "may be
    // entered"), so it is ruled out first.
    if !std::fs::metadata(file).is_ok_and(|metadata| metadata.is_file()) {
        return false;
    }
    let Ok(file) = CString::new(file.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `file` is a NUL-terminated string that lives until `access` returns.
    unsafe { libc::access(file.as_ptr(), libc::X_OK) == 0 }
}

#[cfg(test)]
mod tests {
    use super::is_on_path;
    use std::ffi::{OsStr, OsString};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    /// Puts a file named `name` with the permission bits `mode` into `folder`.
    fn put(folder: &Path, name: &str, mode: u32) {
        let file = folder.join(name);
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// The value of `PATH` that names `folders` in this order.
    fn path_of(folders: &[&Path]) -> OsString {
        std::env::join_paths(folders).unwrap()
    }

    fn found(tool: &str, path: &OsStr) -> bool {
        is_on_path(tool, Some(path))
    }

    /// `tool` alone in the only folder of `PATH`, so without `which` beside
    /// it: what a system looks like that doesn't install `which`.
    fn found_where_which_is_missing(tool: &str) -> bool {
        let folder = tempfile::tempdir().unwrap();
        put(folder.path(), tool, 0o755);
        found(tool, &path_of(&[folder.path()]))
    }

    // One case for each tool `clipboard` and `primary_selection` look for.

    #[test]
    fn wtype_is_found_where_which_is_missing() {
        assert!(found_where_which_is_missing("wtype"));
    }

    #[test]
    fn dotool_is_found_where_which_is_missing() {
        assert!(found_where_which_is_missing("dotool"));
    }

    #[test]
    fn ydotool_is_found_where_which_is_missing() {
        assert!(found_where_which_is_missing("ydotool"));
    }

    #[test]
    fn xdotool_is_found_where_which_is_missing() {
        assert!(found_where_which_is_missing("xdotool"));
    }

    #[test]
    fn kwtype_is_found_where_which_is_missing() {
        assert!(found_where_which_is_missing("kwtype"));
    }

    #[test]
    fn wl_copy_is_found_where_which_is_missing() {
        assert!(found_where_which_is_missing("wl-copy"));
    }

    #[test]
    fn wl_paste_is_found_where_which_is_missing() {
        assert!(found_where_which_is_missing("wl-paste"));
    }

    #[test]
    fn a_tool_that_is_not_there_is_not_found() {
        let folder = tempfile::tempdir().unwrap();
        let path = path_of(&[folder.path()]);
        assert!(!found("wtype", &path), "an empty folder");

        put(folder.path(), "wtype", 0o755);
        assert!(!found("dotool", &path), "another tool's file");

        let gone = folder.path().join("gone");
        assert!(
            !found("wtype", &path_of(&[gone.as_path()])),
            "a folder that isn't there"
        );
    }

    #[test]
    fn a_file_that_may_not_be_executed_is_not_a_tool() {
        let folder = tempfile::tempdir().unwrap();
        put(folder.path(), "wtype", 0o644);
        assert!(!found("wtype", &path_of(&[folder.path()])));
    }

    #[test]
    fn a_folder_with_the_tool_s_name_is_not_a_tool() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("wtype")).unwrap();
        assert!(!found("wtype", &path_of(&[folder.path()])));
    }

    #[test]
    fn nothing_is_found_without_a_path() {
        assert!(!is_on_path("wtype", None), "PATH not set");
        assert!(!found("wtype", OsStr::new("")), "PATH empty");
    }

    #[test]
    fn the_tool_is_found_in_any_folder_of_the_path() {
        // An empty folder, one whose `wtype` may not be executed, one with
        // the tool, and one that isn't there.
        let (empty, plain, tools) = (folder(), folder(), folder());
        let (empty, plain, tools) = (empty.path(), plain.path(), tools.path());
        put(plain, "wtype", 0o644);
        put(tools, "wtype", 0o755);
        let gone = empty.join("gone");
        let gone = gone.as_path();

        let orders: [&[&Path]; 3] = [
            &[tools, empty, plain],
            &[empty, tools, plain],
            &[gone, empty, plain, tools],
        ];
        for folders in orders {
            assert!(found("wtype", &path_of(folders)), "{folders:?}");
        }
        assert!(!found("wtype", &path_of(&[gone, empty, plain])));
    }

    /// NixOS, for one, has nothing but links in the folders of `PATH`.
    #[test]
    fn a_link_to_the_tool_counts_and_a_link_to_nothing_does_not() {
        let store = tempfile::tempdir().unwrap();
        put(store.path(), "wtype-0.4", 0o755);
        let profile = tempfile::tempdir().unwrap();
        let path = path_of(&[profile.path()]);

        std::os::unix::fs::symlink(store.path().join("wtype-0.4"), profile.path().join("wtype"))
            .unwrap();
        assert!(found("wtype", &path));

        std::os::unix::fs::symlink(store.path().join("removed"), profile.path().join("dotool"))
            .unwrap();
        assert!(!found("dotool", &path));
    }

    /// DanyWhere once started the program `which` for each tool, and a commit
    /// taken over from elsewhere could bring that back: no source file of
    /// the backend starts it.
    #[test]
    fn nothing_in_the_backend_asks_which_for_a_tool() {
        let asks_which = regex::Regex::new(r#"Command::new\(\s*"([^"]*/)?which"\s*\)"#).unwrap();
        // The app's package (`src-tauri`) with every crate of the workspace.
        let root = &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let mut files = vec![root.join("build.rs")];
        let mut dirs = vec![root.join("src"), root.join("crates")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        let mut found = Vec::new();
        for file in &files {
            let text = std::fs::read_to_string(file).unwrap();
            for (number, line) in text.lines().enumerate() {
                if asks_which.is_match(line) {
                    found.push(format!(
                        "{}:{}: {}",
                        file.strip_prefix(root).unwrap().display(),
                        number + 1,
                        line.trim()
                    ));
                }
            }
        }
        assert!(
            found.is_empty(),
            "{} places start `which`; use `tool_lookup::is_installed`:\n{}",
            found.len(),
            found.join("\n")
        );
    }
}
