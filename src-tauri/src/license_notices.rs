//! DanyWhere: the license notices every package ships.
//!
//! `resources/licenses/` holds `LICENSE` and `NOTICE`, copies of the repository's own, and
//! `THIRD-PARTY-NOTICES.txt`: the copyright notices and license texts of
//! everything the program includes. That is the Rust crates linked into it,
//! the npm packages of the interface and of the bundled manual, native parts
//! such as the VAD model and the MSVC runtime, and the Ubuntu
//! libraries that only the Linux AppImage carries
//! (`licenses/appimage-libraries.json`). `scripts/licenses.ts` writes both
//! files and `licenses/components.json`, the list of what the notices cover.
//! The tests below fail when the notices no longer match the program, so the
//! CI needs no license tool of its own.
//!
//! The About page opens the notices with [`open_notices`].

use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use danywhere_core::app_paths::AppPaths;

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

/// Opens the license notices in the system's default app for text files;
/// the work of the command `open_license_notices` (`commands::app_settings`).
pub fn open_notices(app: AppHandle) -> Result<(), String> {
    let paths = app.state::<AppPaths>();
    let source = paths
        .resource(NOTICES_RESOURCE)
        .map_err(|e| format!("Failed to find the license notices: {e}"))?;
    let dir = if paths.is_portable() {
        paths.data_dir()
    } else {
        paths.app_cache_dir()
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

    /// The program `danywhere-server`, which the packages carry beside the
    /// app: a package of this workspace that is built alone, with the
    /// features it asks for itself (scripts/ci/build-server.sh), so cargo
    /// may link crates into it that the app's build doesn't link.
    /// scripts/licenses.ts names it the same way.
    const SERVER_PROGRAM: &str = "danywhere-server";

    /// `name version` of every crate linked into a program the packages
    /// carry, the app or the program `danywhere-server`, on any platform
    /// DanyWhere ships for.
    fn linked_crates() -> BTreeSet<String> {
        let mut linked = crates_linked_into(None);
        linked.extend(crates_linked_into(Some(SERVER_PROGRAM)));
        linked
    }

    /// `name version` of every crate linked into one program on any platform
    /// DanyWhere ships for (`cargoTargets` in `licenses/config.json`): normal
    /// dependencies only, without build and dev dependencies and without
    /// procedural macros, which run while compiling and aren't linked.
    /// Without a package it is the app (`danywhere`, the workspace's root
    /// package), asked as before; with one, that package built alone.
    /// DanyWhere's own crates aren't third party.
    fn crates_linked_into(package: Option<&str>) -> BTreeSet<String> {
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
        if let Some(package) = package {
            command.args(["-p", package]);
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
                (!is_own_crate(name)).then(|| format!("{name} {version}"))
            })
            .collect()
    }

    /// DanyWhere's own crates: the app (`danywhere`) and the workspace crates
    /// under src-tauri/crates (`danywhere-*`) are not third-party components.
    fn is_own_crate(name: &str) -> bool {
        name == "danywhere" || name.starts_with("danywhere-")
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

    /// The server's crates are asked for by themselves and counted: the
    /// crate it speaks WebSocket with is a dependency of its own, so a list
    /// without it is not the server's.
    #[test]
    fn the_linked_crates_are_those_of_the_server_program_too() {
        let server = crates_linked_into(Some(SERVER_PROGRAM));
        assert!(
            server.iter().any(|c| c.starts_with("tokio-tungstenite ")),
            "cargo tree -p {SERVER_PROGRAM} names no tokio-tungstenite among {} crates",
            server.len()
        );
        let linked = linked_crates();
        let left_out: Vec<String> = server.difference(&linked).cloned().collect();
        assert!(
            left_out.is_empty(),
            "{} crates linked into {SERVER_PROGRAM} are not among the linked crates: {}",
            left_out.len(),
            left_out.join(", ")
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

    /// The parts from Handy are under the MIT License, whose text and
    /// copyright notice go with every copy: in `NOTICE` and in the notices
    /// the About page opens.
    #[test]
    fn the_shipped_notice_holds_handys_license() {
        let repository = read_or_empty(&repo().join("NOTICE"));
        let shipped = read_or_empty(&repo().join("src-tauri/resources/licenses/NOTICE"));
        assert!(
            shipped == repository,
            "src-tauri/resources/licenses/NOTICE differs from NOTICE (run `bun scripts/licenses.ts`)"
        );
        let notices = read_or_empty(&repo().join("src-tauri").join(NOTICES_RESOURCE));
        for text in [&repository, &notices] {
            let text = String::from_utf8_lossy(text);
            for part in [
                "Copyright (c) 2025 CJ Pais",
                "Permission is hereby granted, free of charge, to any person obtaining a copy",
                "The above copyright notice and this permission notice shall be included in all",
            ] {
                assert!(text.contains(part), "missing: {part}");
            }
        }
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
        for file in ["LICENSE", "NOTICE", "THIRD-PARTY-NOTICES.txt"] {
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

    /// The system libraries the Linux AppImage bundles, assigned to their
    /// Ubuntu packages (`licenses/appimage-libraries.json`, written from a
    /// release's AppImages by the assignment script its `$comment` names).
    fn appimage() -> Value {
        json(&repo().join("licenses/appimage-libraries.json"))
    }

    fn appimage_packages() -> Vec<Value> {
        appimage()["packages"]
            .as_array()
            .expect("packages in licenses/appimage-libraries.json")
            .clone()
    }

    fn text_of(value: &Value) -> &str {
        value.as_str().unwrap_or_default()
    }

    /// A text as `scripts/licenses.ts` writes it into the notices: without
    /// carriage returns, trailing spaces and blank lines at either end.
    fn normalized(text: &str) -> String {
        text.replace("\r\n", "\n")
            .replace('\r', "\n")
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
            .trim_matches('\n')
            .to_string()
    }

    fn notices_text() -> String {
        String::from_utf8_lossy(&read_or_empty(
            &repo().join("src-tauri").join(NOTICES_RESOURCE),
        ))
        .into_owned()
    }

    /// Each package the AppImage carries a file of has a line with its
    /// version and license, and each of those files is named.
    #[test]
    fn the_notices_name_every_package_the_appimage_bundles() {
        let notices = notices_text();
        let mut missing = Vec::new();
        for package in appimage_packages() {
            let line = format!(
                "{} {}  ({})",
                text_of(&package["package"]),
                text_of(&package["version"]),
                text_of(&package["license"])
            );
            if !notices.lines().any(|l| l.starts_with(&line)) {
                missing.push(line);
                continue;
            }
            for files in package["files"].as_object().expect("files").values() {
                for file in files.as_array().expect("a list of files") {
                    if !notices.contains(text_of(file)) {
                        missing.push(format!("{} ({line})", text_of(file)));
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "{} AppImage packages or files are missing from the license notices (run `bun scripts/licenses.ts`): {}",
            missing.len(),
            missing.join(", ")
        );
    }

    /// `licenses/components.json` lists the packages and other components of
    /// the AppImage that the data file names: a renewed data file fails until
    /// the notices are written again.
    #[test]
    fn the_notices_were_written_from_the_current_appimage_list() {
        let data = appimage();
        let mut wanted = BTreeSet::new();
        for package in appimage_packages() {
            wanted.insert(format!(
                "{} {}",
                text_of(&package["package"]),
                text_of(&package["version"])
            ));
        }
        for component in data["components"].as_array().expect("components") {
            wanted.insert(format!(
                "{} {}",
                text_of(&component["name"]),
                text_of(&component["version"])
            ));
        }
        let listed: BTreeSet<String> = manifest()["appimage"]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|c| format!("{} {}", text_of(&c["name"]), text_of(&c["version"])))
                    .collect()
            })
            .unwrap_or_default();
        let missing: Vec<&String> = wanted.difference(&listed).collect();
        let stale: Vec<&String> = listed.difference(&wanted).collect();
        assert!(
            missing.is_empty() && stale.is_empty(),
            "licenses/components.json doesn't match licenses/appimage-libraries.json (run `bun scripts/licenses.ts`): {} missing ({}), {} no longer in the AppImage ({})",
            missing.len(),
            missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "),
            stale.len(),
            stale.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
        );
    }

    /// Every copyright file and license text the data file names is in
    /// `licenses/appimage/` and, as it is there, in the notices.
    #[test]
    fn the_notices_hold_every_appimage_copyright_file_and_license_text() {
        let data = appimage();
        let notices = normalized(&notices_text());
        let texts = repo().join("licenses/appimage");
        let mut wanted = BTreeSet::new();
        for package in appimage_packages() {
            if let Some(copyright) = package["copyright"].as_str() {
                wanted.insert(copyright.to_string());
            }
            for name in package["commonLicenses"]
                .as_array()
                .expect("commonLicenses")
            {
                wanted.insert(format!("common-licenses/{}", text_of(name)));
            }
        }
        for component in data["components"].as_array().expect("components") {
            for file in component["files"].as_array().expect("files") {
                wanted.insert(text_of(file).to_string());
            }
        }
        assert!(!wanted.is_empty(), "the data file names no texts");
        let mut problems = Vec::new();
        for file in &wanted {
            match std::fs::read(texts.join(file)) {
                Err(_) => problems.push(format!("licenses/appimage/{file} is missing")),
                Ok(bytes) => {
                    if !notices.contains(&normalized(&String::from_utf8_lossy(&bytes))) {
                        problems.push(format!("licenses/appimage/{file} isn't in the notices"));
                    }
                }
            }
        }
        assert!(
            problems.is_empty(),
            "{} of {} AppImage texts are missing (run `bun scripts/licenses.ts`): {}",
            problems.len(),
            wanted.len(),
            problems.join(", ")
        );
    }

    /// The LGPL and GPL ask where the libraries' source code is. The notices
    /// also say which AppImages the list was made from: where no release
    /// published them (`build` in the data file), the workflow run that built
    /// them and its commit.
    #[test]
    fn the_notices_say_where_the_appimage_libraries_source_code_is() {
        let notices = notices_text();
        let data = appimage();
        let distribution = text_of(&data["distribution"]).to_string();
        let mut needles = vec![
            "LINUX APPIMAGE: BUNDLED SYSTEM LIBRARIES".to_string(),
            distribution,
            "https://launchpad.net/ubuntu/+source/".to_string(),
            "apt-get source".to_string(),
            "--appimage-extract".to_string(),
        ];
        if let Some(build) = data["build"].as_object() {
            needles.extend(build_needles(build));
        }
        for needle in &needles {
            assert!(
                !needle.is_empty() && notices.contains(needle.as_str()),
                "the notices don't say {needle:?} (run `bun scripts/licenses.ts`)"
            );
        }
    }

    /// What the notices must name of the build the AppImage list was made
    /// from: a workflow run on GitHub (`run`, a number), or a build on the
    /// project's own machines (`runs`, one run id per architecture), and its
    /// commit.
    fn build_needles(build: &serde_json::Map<String, Value>) -> Vec<String> {
        let commit = text_of(&build["commit"]);
        assert!(commit.len() >= 8, "build.commit is no commit: {commit:?}");
        let mut needles: Vec<String> = match build.get("runs").and_then(Value::as_object) {
            Some(runs) => runs.values().map(|run| text_of(run).to_string()).collect(),
            None => vec![build["run"]
                .as_u64()
                .expect("build.run, a number")
                .to_string()],
        };
        assert!(
            !needles.is_empty() && needles.iter().all(|run| !run.is_empty()),
            "build names no run: {build:?}"
        );
        needles.push(commit[..8].to_string());
        needles
    }

    #[test]
    fn a_workflow_build_is_named_by_its_run_and_its_commit() {
        let build = serde_json::json!({
            "workflow": "Build Test",
            "run": 48821789130_u64,
            "commit": "abd3865a4cd306f61378563f5cb22203ab9e40c3"
        });
        let needles = build_needles(build.as_object().expect("an object"));
        assert_eq!(needles, ["48821789130", "abd3865a"]);
    }

    /// Since 0.9.9 the AppImages come from the project's own build machines:
    /// a list made from such a build names one run per architecture, as text.
    #[test]
    fn a_build_on_the_projects_own_machines_is_named_by_each_run_and_its_commit() {
        let build = serde_json::json!({
            "runs": {
                "amd64": "20261214-110000-release-linux",
                "arm64": "20261214-095026-release-linux"
            },
            "commit": "2c49d074e47a4d5a15bbfdd0f99c8b2e33a40f6f"
        });
        let needles = build_needles(build.as_object().expect("an object"));
        assert_eq!(
            needles,
            [
                "20261214-110000-release-linux",
                "20261214-095026-release-linux",
                "2c49d074"
            ]
        );
    }

    /// Each native part `licenses/config.json` names (the VAD model, the
    /// MSVC runtime, the Vulkan headers ...) has its line.
    #[test]
    fn the_notices_name_every_native_part() {
        let notices = notices_text();
        let config = json(&repo().join("licenses/config.json"));
        let missing: Vec<String> = config["native"]
            .as_array()
            .expect("native")
            .iter()
            .map(|n| {
                format!(
                    "{} {}  ({})",
                    text_of(&n["name"]),
                    text_of(&n["version"]),
                    text_of(&n["license"])
                )
            })
            .filter(|line| !notices.lines().any(|l| l.starts_with(line.as_str())))
            .collect();
        assert!(
            missing.is_empty(),
            "{} native parts are missing from the license notices (run `bun scripts/licenses.ts`): {}",
            missing.len(),
            missing.join(", ")
        );
    }

    /// The data file was written for the build the CI does now: the runners
    /// that build the release's AppImage, the media framework, the packages
    /// installed on those runners, the excluded libraries. When one of these
    /// changes, the AppImage bundles other libraries, and the data file has
    /// to be written again from a new AppImage.
    /// `scripts/appimage-build-host.test.ts` checks that the pinned runners
    /// are the ones that build it.
    #[test]
    fn the_appimage_list_still_fits_the_build() {
        let mut problems = Vec::new();
        for pin in appimage()["pinnedBy"].as_array().expect("pinnedBy") {
            let file = text_of(&pin["file"]);
            let contains = text_of(&pin["contains"]);
            let text = std::fs::read_to_string(repo().join(file)).unwrap_or_default();
            if contains.is_empty() || !text.contains(contains) {
                problems.push(format!("{file} no longer contains {contains:?}"));
            }
        }
        assert!(
            problems.is_empty(),
            "licenses/appimage-libraries.json no longer fits the build; assign the libraries of a new AppImage again: {}",
            problems.join(", ")
        );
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
