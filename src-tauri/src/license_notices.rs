//! DanyWhere: the license notices every package ships.
//!
//! `resources/licenses/` holds `LICENSE`, a copy of the repository's own, and
//! `THIRD-PARTY-NOTICES.txt`: the copyright notices and license texts of
//! everything the program includes. That is the Rust crates linked into it,
//! the npm packages of the interface and of the bundled manual, and native
//! parts such as llama.cpp's `llama-server`. `scripts/licenses.ts` writes both
//! files and `licenses/components.json`, the list of what the notices cover.
//! The tests below fail when the notices no longer match the program, so the
//! CI needs no license tool of its own.
//!
//! The About page opens the notices with [`open_license_notices`].

use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

/// The notices inside the app's resources, as `BaseDirectory::Resource`
/// resolves them.
pub const NOTICES_RESOURCE: &str = "resources/licenses/THIRD-PARTY-NOTICES.txt";

/// Copies the notices into `dir` and returns the copy's path.
///
/// The About page opens this copy, not the file inside the app: an editor that
/// saves by itself (TextEdit does) would otherwise change the signed bundle.
/// Each call writes the copy anew, so it shows the installed version's
/// notices whatever happened to an earlier copy. It is written rather than
/// copied with its permissions: a read-only original (as in the Nix store)
/// would give a read-only copy that the next call couldn't replace.
fn copy_for_viewing(source: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let name = source.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} has no file name", source.display()),
        )
    })?;
    let notices = std::fs::read(source)?;
    std::fs::create_dir_all(dir)?;
    let copy = dir.join(name);
    match std::fs::remove_file(&copy) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    std::fs::write(&copy, notices)?;
    Ok(copy)
}

/// Opens the license notices in the system's default app for text files
/// (About page).
#[tauri::command]
#[specta::specta]
pub fn open_license_notices(app: AppHandle) -> Result<(), String> {
    let source = app
        .path()
        .resolve(NOTICES_RESOURCE, tauri::path::BaseDirectory::Resource)
        .map_err(|e| format!("Failed to find the license notices: {e}"))?;
    let dir = if crate::portable::is_portable() {
        crate::portable::app_data_dir(&app)
    } else {
        app.path().app_cache_dir()
    }
    .map_err(|e| format!("Failed to find a folder for the license notices: {e}"))?
    .join("licenses");
    let copy = copy_for_viewing(&source, &dir)
        .map_err(|e| format!("Failed to copy the license notices: {e}"))?;
    app.opener()
        .open_path(copy.to_string_lossy().to_string(), None::<String>)
        .map_err(|e| format!("Failed to open the license notices: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::collections::BTreeSet;
    use std::process::Command;

    /// The app repository's root (the parent of `src-tauri`).
    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("src-tauri has a parent")
            .to_path_buf()
    }

    fn json(path: &Path) -> Value {
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("can't read {}: {e}", path.display()));
        serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()))
    }

    /// What the notices were written for (`licenses/components.json`); a
    /// missing file counts as notices that cover nothing.
    fn manifest() -> Value {
        let path = repo().join("licenses/components.json");
        if path.exists() {
            json(&path)
        } else {
            Value::Null
        }
    }

    /// `name version` of every crate the manifest lists.
    fn listed_crates() -> BTreeSet<String> {
        manifest()["cargo"]["crates"]
            .as_array()
            .map(|crates| {
                crates
                    .iter()
                    .map(|c| {
                        format!(
                            "{} {}",
                            c["name"].as_str().unwrap_or_default(),
                            c["version"].as_str().unwrap_or_default()
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `name version` of every crate linked into the program on any platform
    /// DanyWhere ships for (`cargoTargets` in `licenses/config.json`): normal
    /// dependencies only, without build and dev dependencies and without
    /// procedural macros, which run while compiling and aren't linked. The
    /// program itself (`handy`) isn't third party.
    fn linked_crates() -> BTreeSet<String> {
        let config = json(&repo().join("licenses/config.json"));
        let targets: Vec<&str> = config["cargoTargets"]
            .as_array()
            .expect("cargoTargets")
            .iter()
            .map(|t| t.as_str().expect("a target triple"))
            .collect();
        assert!(!targets.is_empty(), "no cargoTargets");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        let mut command = Command::new(cargo);
        command.current_dir(env!("CARGO_MANIFEST_DIR")).args([
            "tree",
            "--locked",
            "--edges",
            "normal,no-proc-macro",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ]);
        for target in &targets {
            command.args(["--target", target]);
        }
        let output = command.output().expect("cargo tree runs");
        assert!(
            output.status.success(),
            "cargo tree failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                let name = words.next()?;
                let version = words.next()?.strip_prefix('v')?;
                (name != "handy").then(|| format!("{name} {version}"))
            })
            .collect()
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn read_or_empty(path: &Path) -> Vec<u8> {
        std::fs::read(path).unwrap_or_default()
    }

    #[test]
    fn the_notices_cover_every_crate_linked_into_the_program() {
        let listed = listed_crates();
        let missing: Vec<String> = linked_crates().difference(&listed).cloned().collect();
        assert!(
            missing.is_empty(),
            "{} linked crates are missing from the license notices (run `bun scripts/licenses.ts`): {}",
            missing.len(),
            missing.join(", ")
        );
    }

    #[test]
    fn the_notices_list_no_crate_the_program_no_longer_links() {
        let linked = linked_crates();
        let stale: Vec<String> = listed_crates().difference(&linked).cloned().collect();
        assert!(
            stale.is_empty(),
            "{} crates in the license notices are no longer linked (run `bun scripts/licenses.ts`): {}",
            stale.len(),
            stale.join(", ")
        );
    }

    #[test]
    fn the_shipped_license_is_the_repository_license() {
        let repository = read_or_empty(&repo().join("LICENSE"));
        assert!(!repository.is_empty(), "the repository has no LICENSE");
        let shipped = read_or_empty(&repo().join("src-tauri/resources/licenses/LICENSE"));
        assert!(
            shipped == repository,
            "src-tauri/resources/licenses/LICENSE differs from LICENSE (run `bun scripts/licenses.ts`)"
        );
    }

    #[test]
    fn the_notices_are_the_file_their_list_was_written_with() {
        let notices = read_or_empty(&repo().join("src-tauri").join(NOTICES_RESOURCE));
        assert!(
            !notices.is_empty(),
            "src-tauri/{NOTICES_RESOURCE} is missing"
        );
        let recorded = manifest()["notices"]["sha256"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            sha256_hex(&notices),
            recorded,
            "the notices were changed by hand or without licenses/components.json (run `bun scripts/licenses.ts`)"
        );
    }

    /// Every bundle configuration that sets `resources` ships the folder
    /// `resources/` as it is (macOS, Linux: the glob; Windows: a map), so
    /// `resources/licenses/` lands in every package next to the other
    /// resources, whose paths the code relies on.
    #[test]
    fn every_package_ships_the_license_files() {
        let src_tauri = repo().join("src-tauri");
        for file in ["LICENSE", "THIRD-PARTY-NOTICES.txt"] {
            let path = src_tauri.join("resources/licenses").join(file);
            assert!(path.is_file(), "{} is missing", path.display());
        }
        let mut configs = 0;
        for entry in std::fs::read_dir(&src_tauri).expect("src-tauri") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !(name.starts_with("tauri") && name.ends_with(".conf.json")) {
                continue;
            }
            configs += 1;
            let resources = &json(&path)["bundle"]["resources"];
            if resources.is_null() {
                assert!(
                    name != "tauri.conf.json",
                    "tauri.conf.json sets no bundle.resources"
                );
                continue; // a platform file that keeps the main file's resources
            }
            let ships_folder = match resources {
                Value::Array(globs) => globs.iter().any(|g| g == "resources/**/*"),
                Value::Object(map) => map.get("resources").is_some_and(|t| t == "resources"),
                _ => false,
            };
            assert!(
                ships_folder,
                "{name} doesn't ship resources/ as it is: {resources}"
            );
        }
        assert!(configs >= 2, "found only {configs} bundle configurations");
    }

    /// MIT and the other licenses need no consent: no installer may show a
    /// license page with "I agree". Tauri's NSIS and WiX installers show one
    /// whenever `bundle.licenseFile` is set.
    #[test]
    fn no_installer_asks_to_accept_a_license() {
        let src_tauri = repo().join("src-tauri");
        for entry in std::fs::read_dir(&src_tauri).expect("src-tauri") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with("tauri") && name.ends_with(".conf.json") {
                assert!(
                    json(&path)["bundle"].get("licenseFile").is_none(),
                    "{name} sets bundle.licenseFile, which adds a license page to the installers"
                );
            }
        }
    }

    #[test]
    fn the_about_page_opens_a_copy_outside_the_app() {
        let app = tempfile::tempdir().expect("a temp dir");
        let source = app.path().join("THIRD-PARTY-NOTICES.txt");
        std::fs::write(&source, "notices, version 1").expect("write");
        let viewing = app.path().join("cache/licenses");

        let copy = copy_for_viewing(&source, &viewing).expect("the first copy");
        assert_eq!(copy, viewing.join("THIRD-PARTY-NOTICES.txt"));
        assert_eq!(
            std::fs::read_to_string(&copy).unwrap(),
            "notices, version 1"
        );

        // An update of the app brings new notices; the next opening shows them,
        // and whatever an editor did to the old copy is gone.
        std::fs::write(&copy, "edited by accident").expect("edit the copy");
        std::fs::write(&source, "notices, version 2").expect("update");
        let copy = copy_for_viewing(&source, &viewing).expect("the second copy");
        assert_eq!(
            std::fs::read_to_string(&copy).unwrap(),
            "notices, version 2"
        );
        assert_eq!(
            std::fs::read_to_string(&source).unwrap(),
            "notices, version 2",
            "the app's own file stays as it is"
        );
    }

    /// In the Nix store (and some packages) the app's files are read-only.
    #[cfg(unix)]
    #[test]
    fn a_read_only_original_opens_again_and_again() {
        use std::os::unix::fs::PermissionsExt;
        let app = tempfile::tempdir().expect("a temp dir");
        let source = app.path().join("THIRD-PARTY-NOTICES.txt");
        std::fs::write(&source, "notices").expect("write");
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o444))
            .expect("read-only");
        let viewing = app.path().join("cache/licenses");

        copy_for_viewing(&source, &viewing).expect("the first copy");
        let copy = copy_for_viewing(&source, &viewing).expect("the second copy");
        assert_eq!(std::fs::read_to_string(copy).unwrap(), "notices");
    }
}
