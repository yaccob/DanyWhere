//! The package on disk read from made-up bundles and programs.

use super::*;

fn plist(version: &str, program: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleExecutable</key>
	<string>{program}</string>
	<key>CFBundleIdentifier</key>
	<string>com.yaccob.danywhere</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
</dict>
</plist>
"#
    )
}

/// A bundle of `version` in `folder`, with its program and one helper.
fn bundle_in(folder: &Path, version: &str) -> (PathBuf, PathBuf) {
    let bundle = folder.join("DanyWhere.app");
    let contents = bundle.join("Contents");
    std::fs::create_dir_all(contents.join("MacOS")).unwrap();
    std::fs::create_dir_all(contents.join("Resources/danywhere-live-host")).unwrap();
    std::fs::write(contents.join("Info.plist"), plist(version, "danywhere")).unwrap();
    std::fs::write(contents.join("MacOS/danywhere"), b"program").unwrap();
    let helper = contents.join("Resources/danywhere-live-host/danywhere-live-host");
    std::fs::write(&helper, b"helper").unwrap();
    (bundle, helper)
}

fn version(on_disk: &OnDisk) -> Option<&str> {
    on_disk.version()
}

fn files(on_disk: &OnDisk) -> u64 {
    match on_disk {
        OnDisk::Whole { files, .. } => *files,
        OnDisk::NotWhole => panic!("not whole"),
    }
}

#[test]
fn a_whole_bundle_names_its_version() {
    let folder = tempfile::tempdir().unwrap();
    let (bundle, _) = bundle_in(folder.path(), "0.12.0");
    let package = DiskPackage::bundle(bundle);
    assert_eq!(version(&package.look()), Some("0.12.0"));
    assert_eq!(package.version().as_deref(), Some("0.12.0"));
    assert_eq!(
        package.look(),
        package.look(),
        "the same files, the same state"
    );
}

/// A version that leaves a helper out (as 0.10.0 left transcribe.cpp out)
/// is whole all the same: else it never restarted, and the installer
/// would put an older update over it at the Quit.
#[test]
fn a_bundle_without_a_helper_the_running_one_had_is_whole() {
    let folder = tempfile::tempdir().unwrap();
    let (bundle, helper) = bundle_in(folder.path(), "0.12.0");
    let package = DiskPackage::bundle(bundle.clone());
    std::fs::remove_dir_all(helper.parent().unwrap()).unwrap();
    assert_eq!(version(&package.look()), Some("0.12.0"));
    assert_eq!(package.version().as_deref(), Some("0.12.0"));
    std::fs::remove_file(bundle.join("Contents/MacOS/danywhere")).unwrap();
    assert_eq!(package.look(), OnDisk::NotWhole, "its program missing");
    assert_eq!(package.version(), None);
}

/// The Finder copying a bundle out of a disk image: the Info.plist is
/// there first, the program and the helpers grow after it. Each change of
/// any file changes the state, so the version settles only once the copy
/// is done.
#[test]
fn a_bundle_still_being_written_reads_as_changing() {
    let folder = tempfile::tempdir().unwrap();
    let (bundle, helper) = bundle_in(folder.path(), "0.12.0");
    let package = DiskPackage::bundle(bundle.clone());
    let first = files(&package.look());
    std::fs::write(&helper, b"helper, longer now").unwrap();
    let grown = files(&package.look());
    assert_ne!(first, grown, "a helper grew");
    let library = helper.with_file_name("libsharplight.dylib");
    std::fs::write(&library, b"x").unwrap();
    let added = files(&package.look());
    assert_ne!(grown, added, "a file came");
    std::fs::write(bundle.join("Contents/MacOS/danywhere"), b"program, whole").unwrap();
    let program = files(&package.look());
    assert_ne!(added, program, "the program grew");
    assert_eq!(program, files(&package.look()), "done: it stays");
}

#[test]
fn a_bundle_moved_away_or_with_a_plist_that_cant_be_read_is_not_whole() {
    let folder = tempfile::tempdir().unwrap();
    let (bundle, _) = bundle_in(folder.path(), "0.12.0");
    let package = DiskPackage::bundle(bundle.clone());
    let plist_path = bundle.join("Contents/Info.plist");
    // The binary form, which Tauri never writes.
    std::fs::write(&plist_path, b"bplist00\xd1\x01\x02").unwrap();
    assert_eq!(package.look(), OnDisk::NotWhole);
    // No version, or no number.
    std::fs::write(&plist_path, plist("", "danywhere")).unwrap();
    assert_eq!(package.look(), OnDisk::NotWhole);
    std::fs::write(&plist_path, plist("nightly", "danywhere")).unwrap();
    assert_eq!(package.look(), OnDisk::NotWhole);
    // A program outside its folder.
    std::fs::write(&plist_path, plist("0.12.0", "../../x")).unwrap();
    assert_eq!(package.look(), OnDisk::NotWhole);
    // Homebrew moved it away for the new one.
    std::fs::remove_dir_all(&bundle).unwrap();
    assert_eq!(package.look(), OnDisk::NotWhole);
}

#[test]
fn a_plist_written_with_other_spacing_reads_the_same() {
    let text = "<dict><key>CFBundleShortVersionString</key>\n   <string> 1.2.3 </string><key>CFBundleExecutable</key><string>a&amp;b</string></dict>";
    assert_eq!(
        plist_string(text, "CFBundleShortVersionString").as_deref(),
        Some("1.2.3")
    );
    assert_eq!(
        plist_string(text, "CFBundleExecutable").as_deref(),
        Some("a&b")
    );
    assert_eq!(plist_string(text, "CFBundleName"), None);
    // A key whose value isn't a string.
    assert_eq!(
        plist_string(
            "<key>CFBundleShortVersionString</key><integer>1</integer>",
            "CFBundleShortVersionString"
        ),
        None
    );
}

#[test]
fn the_version_is_the_first_word_that_is_one() {
    assert_eq!(
        version_in("danywhere 0.11.0 (commit 4ad9ecab2)\n").as_deref(),
        Some("0.11.0")
    );
    assert_eq!(
        version_in("danywhere-app 1.0.0-beta.2").as_deref(),
        Some("1.0.0-beta.2")
    );
    assert_eq!(version_in("error: unknown flag"), None);
    assert_eq!(version_in(""), None);
}

#[cfg(unix)]
mod program {
    use super::*;
    use danywhere_core::test_program;

    /// A program in `folder` whose `--version` runs `body`; each run is
    /// noted in `runs`.
    fn program_in(folder: &Path, name: &str, body: &str) -> PathBuf {
        let program = folder.join(name);
        let runs = folder.join("runs");
        test_program::write(
            &program,
            &format!(
                "#!/bin/sh\necho run >> '{}'\n[ \"$1\" = --version ] || exit 9\n{body}\n",
                runs.display()
            ),
        );
        program
    }

    fn runs(folder: &Path) -> usize {
        std::fs::read_to_string(folder.join("runs"))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }

    #[test]
    fn a_program_names_its_version_and_is_asked_again_only_once_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let program = program_in(
            folder.path(),
            "danywhere",
            "echo 'danywhere 0.11.0 (commit abc)'",
        );
        let package = DiskPackage::program(program.clone(), Vec::new());
        assert_eq!(version(&package.look()), Some("0.11.0"));
        assert_eq!(version(&package.look()), Some("0.11.0"));
        assert_eq!(runs(folder.path()), 1, "the same file isn't asked twice");
        // dpkg renames the new file over the old one.
        let new = program_in(
            folder.path(),
            "danywhere.dpkg-new",
            "echo 'danywhere 0.12.0 (commit def)'",
        );
        std::fs::rename(&new, &program).unwrap();
        assert_eq!(version(&package.look()), Some("0.12.0"));
        assert_eq!(runs(folder.path()), 2);
    }

    #[test]
    fn a_program_that_fails_hangs_or_says_no_version_is_not_whole() {
        let folder = tempfile::tempdir().unwrap();
        for (name, body) in [
            ("fails", "exit 1"),
            ("silent", "true"),
            ("garbled", "echo 'danywhere version unknown'"),
            ("hangs", "sleep 30"),
        ] {
            let program = program_in(folder.path(), name, body);
            let started = Instant::now();
            let package = DiskPackage::program(program, Vec::new())
                .with_version_within(Duration::from_millis(500));
            assert_eq!(package.look(), OnDisk::NotWhole, "{name}");
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "{name} isn't waited for"
            );
        }
        let gone = DiskPackage::program(folder.path().join("removed"), Vec::new());
        assert_eq!(gone.look(), OnDisk::NotWhole);
    }

    #[test]
    fn a_failed_answer_is_asked_again_at_the_next_look() {
        let folder = tempfile::tempdir().unwrap();
        let flag = folder.path().join("ready");
        let program = program_in(
            folder.path(),
            "danywhere",
            &format!(
                "[ -e '{}' ] || exit 1\necho 'danywhere 0.12.0'",
                flag.display()
            ),
        );
        let package = DiskPackage::program(program, Vec::new());
        assert_eq!(package.look(), OnDisk::NotWhole);
        std::fs::write(&flag, b"").unwrap();
        assert_eq!(version(&package.look()), Some("0.12.0"));
    }

    /// dpkg unpacks the helpers' files beside the old ones and renames
    /// them in a run: their folders' state changes until it is done, and
    /// a helper's folder gone leaves the package whole.
    #[test]
    fn a_programs_folders_count_for_its_state_and_none_is_required() {
        let folder = tempfile::tempdir().unwrap();
        let program = program_in(folder.path(), "danywhere", "echo 'danywhere 0.12.0'");
        let helpers = folder.path().join("lib/danywhere-live-host");
        std::fs::create_dir_all(&helpers).unwrap();
        std::fs::write(helpers.join("danywhere-live-host"), b"helper").unwrap();
        let package = DiskPackage::program(program, vec![helpers.clone()]);
        let first = files(&package.look());
        assert_eq!(first, files(&package.look()));
        std::fs::write(helpers.join("danywhere-live-host.dpkg-new"), b"new").unwrap();
        let unpacking = files(&package.look());
        assert_ne!(first, unpacking);
        std::fs::remove_dir_all(&helpers).unwrap();
        assert_eq!(
            version(&package.look()),
            Some("0.12.0"),
            "no helper is required"
        );
    }
}
