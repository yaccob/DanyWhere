use std::cell::RefCell;

use super::*;

fn computer(os: &'static str, arch: &'static str) -> Computer {
    Computer { os, arch }
}

fn mac(translated: Option<i64>, brand: Option<&str>) -> SystemAnswer {
    SystemAnswer::Mac {
        translated,
        brand: brand.map(str::to_string),
    }
}

fn windows(native_machine: Option<u16>) -> SystemAnswer {
    SystemAnswer::Windows { native_machine }
}

const APPLE_M2: Option<&str> = Some("Apple M2");
const INTEL: Option<&str> = Some("Intel(R) Core(TM) i7-9750H CPU @ 2.60GHz");

/// What each build on each processor says: only the two wrong pairs say
/// something. A Mac with Apple silicon answers 1 in a translated process
/// and 0 in a native one; an Intel Mac has no `sysctl.proc_translated`.
#[test]
fn only_the_two_wrong_pairs_say_something() {
    let table: Vec<(&str, Computer, SystemAnswer, Option<RightPackage>)> = vec![
        (
            "Intel build on an Apple silicon Mac",
            computer("macos", "x86_64"),
            mac(Some(1), APPLE_M2),
            Some(RightPackage::MacAppleSilicon),
        ),
        (
            "Intel build on an Intel Mac",
            computer("macos", "x86_64"),
            mac(None, INTEL),
            None,
        ),
        (
            "Apple silicon build on an Apple silicon Mac",
            computer("macos", "aarch64"),
            mac(Some(0), APPLE_M2),
            None,
        ),
        (
            // It doesn't start there; were it asked, nothing is said.
            "Apple silicon build on an Intel Mac",
            computer("macos", "aarch64"),
            mac(None, INTEL),
            None,
        ),
        (
            "x64 build on Windows on ARM",
            computer("windows", "x86_64"),
            windows(Some(MACHINE_ARM64)),
            Some(RightPackage::WindowsArm64),
        ),
        (
            "x64 build on x64 Windows",
            computer("windows", "x86_64"),
            windows(Some(MACHINE_AMD64)),
            None,
        ),
        (
            "ARM64 build on Windows on ARM",
            computer("windows", "aarch64"),
            windows(Some(MACHINE_ARM64)),
            None,
        ),
        (
            // It doesn't start there either.
            "ARM64 build on x64 Windows",
            computer("windows", "aarch64"),
            windows(Some(MACHINE_AMD64)),
            None,
        ),
        (
            "Linux x86_64",
            computer("linux", "x86_64"),
            SystemAnswer::Nothing,
            None,
        ),
        (
            "Linux aarch64",
            computer("linux", "aarch64"),
            SystemAnswer::Nothing,
            None,
        ),
    ];
    for (name, built, answer, expected) in table {
        assert_eq!(of(built, &answer), expected, "{name}");
    }
}

#[test]
fn a_brand_is_not_needed_when_the_translation_is_known() {
    assert_eq!(
        of(computer("macos", "x86_64"), &mac(Some(1), None)),
        Some(RightPackage::MacAppleSilicon)
    );
}

#[test]
fn a_missing_or_senseless_answer_says_nothing() {
    let cases: Vec<(&str, Computer, SystemAnswer)> = vec![
        (
            "nothing read on a Mac",
            computer("macos", "x86_64"),
            SystemAnswer::Nothing,
        ),
        (
            "no translation known",
            computer("macos", "x86_64"),
            mac(None, None),
        ),
        (
            "translation 0 on Intel build",
            computer("macos", "x86_64"),
            mac(Some(0), APPLE_M2),
        ),
        (
            "translation 2",
            computer("macos", "x86_64"),
            mac(Some(2), APPLE_M2),
        ),
        (
            "translation -1",
            computer("macos", "x86_64"),
            mac(Some(-1), APPLE_M2),
        ),
        (
            "translated, but an Intel processor",
            computer("macos", "x86_64"),
            mac(Some(1), INTEL),
        ),
        (
            "translated, lower-case intel",
            computer("macos", "x86_64"),
            mac(Some(1), Some("intel xeon")),
        ),
        (
            "a native build translated",
            computer("macos", "aarch64"),
            mac(Some(1), APPLE_M2),
        ),
        (
            "nothing read on Windows",
            computer("windows", "x86_64"),
            SystemAnswer::Nothing,
        ),
        (
            "no native machine",
            computer("windows", "x86_64"),
            windows(None),
        ),
        (
            "unknown machine 0",
            computer("windows", "x86_64"),
            windows(Some(0)),
        ),
        (
            "i386 native machine",
            computer("windows", "x86_64"),
            windows(Some(0x014c)),
        ),
        (
            "ARM (32-bit) native machine",
            computer("windows", "x86_64"),
            windows(Some(0x01c4)),
        ),
        (
            "a Mac's answer on Windows",
            computer("windows", "x86_64"),
            mac(Some(1), APPLE_M2),
        ),
        (
            "Windows' answer on a Mac",
            computer("macos", "x86_64"),
            windows(Some(MACHINE_ARM64)),
        ),
        (
            "a Mac's answer on Linux",
            computer("linux", "x86_64"),
            mac(Some(1), APPLE_M2),
        ),
        (
            "Windows' answer on Linux",
            computer("linux", "x86_64"),
            windows(Some(MACHINE_ARM64)),
        ),
        (
            "an unknown arch on Windows",
            computer("windows", "x86"),
            windows(Some(MACHINE_ARM64)),
        ),
    ];
    for (name, built, answer) in cases {
        assert_eq!(of(built, &answer), None, "{name}");
    }
}

#[test]
fn the_frontend_reads_the_packages_by_these_names() {
    for package in [RightPackage::MacAppleSilicon, RightPackage::WindowsArm64] {
        assert_eq!(
            serde_json::to_string(&package).unwrap(),
            format!("\"{}\"", package.id())
        );
    }
    assert_eq!(RightPackage::MacAppleSilicon.id(), "mac_apple_silicon");
    assert_eq!(RightPackage::WindowsArm64.id(), "windows_arm64");
}

#[test]
fn the_notice_is_due_once_per_version_and_only_for_a_wrong_package() {
    let wrong = Some(RightPackage::MacAppleSilicon);
    assert!(notice_due(wrong, None, "0.10.2"));
    assert!(notice_due(wrong, Some("0.10.1"), "0.10.2"));
    assert!(!notice_due(wrong, Some("0.10.2"), "0.10.2"));
    // The right package says nothing, whatever was told before.
    for told in [None, Some("0.10.1"), Some("0.10.2")] {
        assert!(!notice_due(None, told, "0.10.2"), "{told:?}");
    }
}

/// The note of the version told, in memory.
#[derive(Default)]
struct Note {
    told: RefCell<Option<String>>,
    writes: RefCell<usize>,
    fails: bool,
}

impl ToldVersion for Note {
    fn told(&self) -> Option<String> {
        self.told.borrow().clone()
    }
    fn mark_told(&self, version: &str) -> Result<(), String> {
        *self.writes.borrow_mut() += 1;
        if self.fails {
            return Err("read-only".into());
        }
        *self.told.borrow_mut() = Some(version.to_string());
        Ok(())
    }
}

#[test]
fn starts_tell_once_per_version_and_the_right_package_tells_nothing() {
    let note = Note::default();
    let wrong = Some(RightPackage::WindowsArm64);
    // The first start of 0.10.2 in the wrong package tells, the next don't.
    assert_eq!(tell_at_start(wrong, &note, "0.10.2"), wrong);
    assert_eq!(tell_at_start(wrong, &note, "0.10.2"), None);
    assert_eq!(tell_at_start(wrong, &note, "0.10.2"), None);
    assert_eq!(*note.writes.borrow(), 1);
    // An update that is still the wrong package tells once more.
    assert_eq!(tell_at_start(wrong, &note, "0.10.3"), wrong);
    assert_eq!(tell_at_start(wrong, &note, "0.10.3"), None);
    // The right package with the same folder (and so the same note) tells
    // nothing and writes nothing, also in a version never told.
    assert_eq!(tell_at_start(None, &note, "0.10.3"), None);
    assert_eq!(tell_at_start(None, &note, "0.10.4"), None);
    assert_eq!(*note.writes.borrow(), 2);
    assert_eq!(note.told().as_deref(), Some("0.10.3"));
}

#[test]
fn a_note_that_cannot_be_written_tells_again_at_the_next_start() {
    let note = Note {
        fails: true,
        ..Note::default()
    };
    let wrong = Some(RightPackage::MacAppleSilicon);
    assert_eq!(tell_at_start(wrong, &note, "0.10.2"), wrong);
    assert_eq!(tell_at_start(wrong, &note, "0.10.2"), wrong);
}

#[test]
fn the_notice_names_the_right_package_and_is_a_warning() {
    let notice = notice(RightPackage::WindowsArm64);
    assert_eq!(notice.code, NoticeCode::WrongPackage);
    assert_eq!(notice.source, NoticeSource::Package);
    assert_eq!(notice.level, crate::notices::NoticeLevel::Warning);
    assert_eq!(notice.detail.as_deref(), Some("windows_arm64"));
}
