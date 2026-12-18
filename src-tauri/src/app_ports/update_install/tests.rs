use super::*;

#[test]
fn the_updaters_errors_become_reasons_a_person_can_act_on() {
    use tauri_plugin_updater::Error as E;
    let cases: Vec<(E, InstallFailure)> = vec![
        (
            E::Network("Download request failed with status: 404".into()),
            InstallFailure::Server,
        ),
        (E::ReleaseNotFound, InstallFailure::Server),
        (
            E::TargetNotFound("linux-x86_64".into()),
            InstallFailure::Platform,
        ),
        (
            E::TargetsNotFound(vec!["linux-x86_64-appimage".into()]),
            InstallFailure::Platform,
        ),
        (E::SignatureUtf8("x".into()), InstallFailure::Signature),
        (
            E::SignedVersionMismatch {
                signed: "0.10.1".into(),
                announced: "0.11.0".into(),
            },
            InstallFailure::Signature,
        ),
        (E::MissingSignedVersion, InstallFailure::Signature),
        (E::AuthenticationFailed, InstallFailure::PasswordRefused),
        // dpkg or rpm may have failed with the right password.
        (E::PackageInstallFailed, InstallFailure::PackageInstaller),
        (E::DebInstallFailed, InstallFailure::PackageInstaller),
        (
            E::Io(io::Error::from(io::ErrorKind::StorageFull)),
            InstallFailure::DiskFull,
        ),
        (E::TempDirNotFound, InstallFailure::DiskFull),
        (
            E::Io(io::Error::from(io::ErrorKind::PermissionDenied)),
            InstallFailure::Other,
        ),
    ];
    for (error, reason) in cases {
        let text = error.to_string();
        let failure = failure_on(&error, false);
        assert_eq!(failure.reason, reason, "{text}");
        assert_eq!(failure.detail, text);
    }
}

#[test]
fn on_macos_a_refused_administrator_question_is_a_refused_password() {
    use tauri_plugin_updater::Error as E;
    let refused = E::Io(io::Error::from(io::ErrorKind::PermissionDenied));
    assert_eq!(
        failure_on(&refused, true).reason,
        InstallFailure::PasswordRefused
    );
    let full = E::Io(io::Error::from(io::ErrorKind::StorageFull));
    assert_eq!(failure_on(&full, true).reason, InstallFailure::DiskFull);
}

#[test]
fn a_full_disk_while_keeping_the_package_says_so() {
    assert_eq!(
        io_failure(&io::Error::from(io::ErrorKind::StorageFull)).reason,
        InstallFailure::DiskFull
    );
    assert_eq!(
        io_failure(&io::Error::from(io::ErrorKind::QuotaExceeded)).reason,
        InstallFailure::DiskFull
    );
}

#[test]
fn the_store_keeps_one_package_and_a_newer_one_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = PackageStore::new(dir.path().join("update"));
    assert_eq!(store.kept("0.11.0"), None);
    store.keep("0.11.0", b"old").unwrap();
    assert_eq!(store.kept("0.11.0").as_deref(), Some(&b"old"[..]));
    store.keep("0.11.1", b"new").unwrap();
    assert_eq!(store.kept("0.11.0"), None, "the older one went");
    assert_eq!(store.kept("0.11.1").as_deref(), Some(&b"new"[..]));
    let names: Vec<_> = std::fs::read_dir(dir.path().join("update"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        names,
        vec!["danywhere-0.11.1.update"],
        "nothing written aside stays"
    );
    store.forget_all_but(None);
    assert_eq!(store.kept("0.11.1"), None);
}

#[test]
fn a_version_names_no_other_folder() {
    let dir = tempfile::tempdir().unwrap();
    let store = PackageStore::new(dir.path().to_path_buf());
    let file = store.file("../../etc/0.11.0");
    assert_eq!(file.parent(), Some(dir.path()));
}

#[test]
fn a_store_that_cant_be_written_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("update");
    std::fs::write(&blocker, b"a file where the folder should be").unwrap();
    let store = PackageStore::new(blocker.clone());
    assert!(store.keep("0.11.0", b"x").is_err());
    assert_eq!(
        std::fs::read(&blocker).unwrap(),
        b"a file where the folder should be"
    );
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn kept_wish(version: &str) -> KeptWish {
    KeptWish {
        wish: QuitWish::new(version),
        release: serde_json::json!({"version": version}),
    }
}

#[test]
fn the_wish_for_the_next_start_is_kept_beside_its_package_and_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = PackageStore::new(dir.path().join("update"));
    store.keep("0.11.0", b"package").unwrap();
    assert!(store.kept_wish().is_none(), "no wish yet");
    store.keep_wish(Some(&kept_wish("0.11.0"))).unwrap();
    let (kept, package) = store.kept_wish().expect("read again");
    assert_eq!(kept.wish, QuitWish::new("0.11.0"));
    assert_eq!(kept.release, serde_json::json!({"version": "0.11.0"}));
    assert_eq!(package, b"package");
    assert_eq!(
        names_in(&dir.path().join("update")),
        vec!["danywhere-0.11.0.update", "danywhere-0.11.0.wish.json"]
    );
    store.keep_wish(None).unwrap();
    assert!(store.kept_wish().is_none());
    assert_eq!(
        names_in(&dir.path().join("update")),
        vec!["danywhere-0.11.0.update"],
        "the package stays for a click"
    );
}

#[test]
fn a_wish_without_its_package_or_unreadable_is_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = PackageStore::new(dir.path().to_path_buf());
    store.keep_wish(Some(&kept_wish("0.11.0"))).unwrap();
    assert!(store.kept_wish().is_none(), "no package");
    std::fs::write(dir.path().join("danywhere-0.11.0.update"), b"x").unwrap();
    assert!(store.kept_wish().is_some());
    std::fs::write(dir.path().join("danywhere-0.11.0.wish.json"), b"{not json").unwrap();
    assert!(store.kept_wish().is_none());
}

#[test]
fn a_newer_package_takes_the_older_ones_wish_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = PackageStore::new(dir.path().to_path_buf());
    store.keep("0.11.0", b"old").unwrap();
    store.keep_wish(Some(&kept_wish("0.11.0"))).unwrap();
    store.keep("0.11.1", b"new").unwrap();
    assert_eq!(names_in(dir.path()), vec!["danywhere-0.11.1.update"]);
}

#[test]
fn a_start_lets_go_of_what_isnt_newer_and_of_what_a_cut_off_write_left() {
    let dir = tempfile::tempdir().unwrap();
    let store = PackageStore::new(dir.path().to_path_buf());
    for name in [
        "danywhere-0.10.1.update",
        "danywhere-0.11.0.update",
        "danywhere-0.11.0.wish.json",
        "danywhere-0.11.1.partial",
        "danywhere-0.12.0.update",
        "danywhere-0.12.0.wish.json",
        "something-else",
    ] {
        std::fs::write(dir.path().join(name), b"x").unwrap();
    }
    store.tidy("0.11.0");
    assert_eq!(
        names_in(dir.path()),
        vec!["danywhere-0.12.0.update", "danywhere-0.12.0.wish.json"],
        "installed (Windows never comes back to let it go), older and cut off go"
    );
    store.tidy("0.12.0");
    assert!(names_in(dir.path()).is_empty());
}

mod silence;
