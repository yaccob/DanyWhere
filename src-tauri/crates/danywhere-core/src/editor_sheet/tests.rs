use super::*;
use std::sync::Arc;

/// A disk with one file on it; it outlives the sheet, as over a new start.
#[derive(Default)]
struct Shared {
    bytes: Mutex<Option<Vec<u8>>>,
    aside: Mutex<Vec<Vec<u8>>>,
    /// Why every write or removal fails now.
    full: Mutex<Option<String>>,
    /// Why the file can't be moved now.
    stuck: Mutex<Option<String>>,
    unreadable: Mutex<Option<String>>,
}

#[derive(Clone, Default)]
struct FakeDisk(Arc<Shared>);

fn refused(why: &Mutex<Option<String>>) -> Result<(), String> {
    match held(why).clone() {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

impl SheetFile for FakeDisk {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        let bytes = held(&self.0.bytes).clone();
        if bytes.is_some() {
            refused(&self.0.unreadable)?;
        }
        Ok(bytes)
    }
    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        refused(&self.0.full)?;
        *held(&self.0.bytes) = Some(bytes.to_vec());
        Ok(())
    }
    fn remove(&self) -> Result<(), String> {
        refused(&self.0.full)?;
        *held(&self.0.bytes) = None;
        Ok(())
    }
    fn set_aside(&self) -> Result<String, String> {
        refused(&self.0.stuck)?;
        let bytes = held(&self.0.bytes).take().ok_or("no such file")?;
        held(&self.0.aside).push(bytes);
        Ok("aside.json".to_string())
    }
    fn set_aside_before(&self) -> Option<String> {
        (!held(&self.0.aside).is_empty()).then(|| "aside.json".to_string())
    }
}

impl FakeDisk {
    fn with(bytes: &[u8]) -> Self {
        let disk = Self::default();
        *held(&disk.0.bytes) = Some(bytes.to_vec());
        disk
    }
    /// DanyWhere starts and opens the sheet.
    fn start(&self) -> EditorSheet {
        EditorSheet::open(Box::new(self.clone()))
    }
    fn bytes(&self) -> Option<Vec<u8>> {
        held(&self.0.bytes).clone()
    }
}

fn sheet(title: &str, text: &str) -> Sheet {
    Sheet {
        title: title.into(),
        text: text.into(),
    }
}

#[test]
fn the_sheet_is_there_after_a_new_start_to_the_character() {
    let disk = FakeDisk::default();
    assert_eq!(disk.start().view(), EditorView::default(), "the first time");
    for written in [
        sheet("Mail an Anna", "Hallo Anna,\n\n  die Fotos \t\n"),
        sheet("", "Ænna 😀 \"quoted\" \\ \u{2028} עברית"),
        sheet("only a title", ""),
        sheet(" ", " "),
    ] {
        disk.start().keep(written.clone(), None).unwrap();
        assert_eq!(disk.start().view().sheet, written);
    }
}

/// The write answers once the file has it, so a crash right after it loses
/// nothing.
#[test]
fn a_sheet_kept_is_in_the_file_before_the_answer() {
    let disk = FakeDisk::default();
    let kept = disk.start();
    for text in ["a", "ab", "abc"] {
        kept.keep(sheet("", text), None).unwrap();
        assert_eq!(disk.start().view().sheet.text, text);
    }
}

#[test]
fn cleared_the_file_is_gone_and_undo_lasts_until_danywhere_ends() {
    let disk = FakeDisk::default();
    let mail = sheet("Mail", "Hallo");
    let kept = disk.start();
    kept.keep(mail.clone(), None).unwrap();
    kept.keep(Sheet::default(), Some(mail.clone())).unwrap();
    assert_eq!(disk.bytes(), None);
    // The window's page loaded anew still has its "Undo".
    assert_eq!(kept.view().cleared, Some(mail));
    assert_eq!(disk.start().view(), EditorView::default());
    kept.keep(sheet("", "n"), None).unwrap();
    assert_eq!(kept.view().cleared, None);
}

#[test]
fn a_write_that_fails_says_so_and_leaves_the_last_sheet_in_the_file() {
    let disk = FakeDisk::default();
    let kept = disk.start();
    kept.keep(sheet("", "one"), None).unwrap();
    *held(&disk.0.full) = Some("no space left".into());
    assert_eq!(
        kept.keep(sheet("", "one two"), None),
        Err("no space left".to_string())
    );
    assert_eq!(kept.view().sheet.text, "one two", "the window's own");
    assert_eq!(disk.start().view().sheet.text, "one");
    *held(&disk.0.full) = None;
    kept.keep(sheet("", "one two"), None).unwrap();
    assert_eq!(disk.start().view().sheet.text, "one two");
}

#[test]
fn an_unreadable_file_is_set_aside_whole_and_said() {
    for bytes in [&b"{\"title\":\"M"[..], b"", b"[]", b"{\"text\":7}", b"\xff"] {
        let disk = FakeDisk::with(bytes);
        let view = disk.start().view();
        assert_eq!(view.set_aside.as_deref(), Some("aside.json"));
        assert!(view.sheet.is_empty());
        assert_eq!(*held(&disk.0.aside), [bytes.to_vec()]);
    }
}

#[test]
fn a_file_neither_read_nor_moved_is_never_written_over() {
    let disk = FakeDisk::with(b"held by another program");
    *held(&disk.0.unreadable) = Some("locked".into());
    *held(&disk.0.stuck) = Some("locked".into());
    let kept = disk.start();
    assert_eq!(kept.view().set_aside, None);
    assert!(kept.keep(sheet("", "new"), None).is_err());
    assert!(kept.keep(Sheet::default(), None).is_err());
    assert_eq!(disk.bytes().unwrap(), b"held by another program");
    // Let go of, it goes aside, and the sheet is kept from then on.
    *held(&disk.0.unreadable) = None;
    *held(&disk.0.stuck) = None;
    let told = kept.keep(sheet("", "new"), None).unwrap();
    assert_eq!(told.as_deref(), Some("aside.json"), "the window hears it");
    assert_eq!(kept.view().set_aside.as_deref(), Some("aside.json"));
    assert_eq!(*held(&disk.0.aside), [b"held by another program".to_vec()]);
    assert_eq!(disk.start().view().sheet.text, "new");
}

/// A newer version's file, used by this one for a while.
#[test]
fn what_a_newer_version_wrote_beside_the_sheet_stays() {
    let disk = FakeDisk::with(br#"{"title":"T","text":"x","font":{"size":14}}"#);
    let kept = disk.start();
    assert_eq!(kept.view().sheet, sheet("T", "x"));
    for changed in [sheet("T", "xy"), Sheet::default(), sheet("", "z")] {
        kept.keep(changed.clone(), None).unwrap();
        let now: serde_json::Value = serde_json::from_slice(&disk.bytes().unwrap()).unwrap();
        assert_eq!(now["font"]["size"], 14);
        assert_eq!(now["text"], changed.text);
    }
}

#[test]
fn the_window_s_title_is_the_person_s_on_one_line_or_none() {
    let titled = |title: &str| {
        let kept = FakeDisk::default().start();
        kept.keep(sheet(title, ""), None).unwrap();
        kept.title()
    };
    assert_eq!(titled("Mail an Anna").as_deref(), Some("Mail an Anna"));
    assert_eq!(titled("  Reise (2026) ").as_deref(), Some("Reise (2026)"));
    assert_eq!(titled("a\nb").as_deref(), Some("a b"));
    assert_eq!(titled(""), None);
    assert_eq!(titled("  "), None);
}

/// The window is titled anew only then.
#[test]
fn taking_a_sheet_says_whether_its_title_is_another_one() {
    let kept = FakeDisk::with(br#"{"title":"T","text":"x"}"#).start();
    assert!(!kept.take(sheet("T", "xy"), None));
    assert!(kept.take(sheet("T2", "xy"), None));
    assert!(kept.take(Sheet::default(), Some(sheet("T2", "xy"))));
    assert!(!kept.take(sheet("", "n"), None));
}

#[test]
fn debug_output_and_the_log_s_reason_hold_no_word_of_the_sheet() {
    let secret = sheet("Kündigung", "geheim");
    let view = EditorView {
        sheet: secret.clone(),
        cleared: Some(secret.clone()),
        set_aside: None,
    };
    let shown = format!("{secret:?} {view:?}");
    assert!(shown.contains("text_chars: 6"), "{shown}");
    assert!(!shown.contains("Kündigung") && !shown.contains("geheim"));
}

/// The disk was full, or another program held the file for a moment, and
/// DanyWhere ends before the window handed the sheet over again.
#[test]
fn what_a_write_left_behind_is_written_as_the_app_ends() {
    let disk = FakeDisk::default();
    let kept = disk.start();
    kept.keep(sheet("", "one"), None).unwrap();
    *held(&disk.0.full) = Some("no space left".into());
    assert!(kept.keep(sheet("", "one two"), None).is_err());
    assert!(kept.write_rest().is_err(), "still full");
    *held(&disk.0.full) = None;
    kept.write_rest().unwrap();
    assert_eq!(disk.start().view().sheet.text, "one two");
    // Taken from the window, not written yet.
    kept.take(sheet("", "one two three"), None);
    kept.write_rest().unwrap();
    assert_eq!(disk.start().view().sheet.text, "one two three");
}

/// Nothing is written where the file has the sheet, nor where nobody wrote.
#[test]
fn the_app_s_end_writes_nothing_that_is_in_the_file() {
    let disk = FakeDisk::with(b"{\"title\":\"T\",\"text\":\"x\"}");
    disk.start().write_rest().unwrap();
    assert_eq!(disk.bytes().unwrap(), b"{\"title\":\"T\",\"text\":\"x\"}");
    let kept = disk.start();
    kept.keep(sheet("T", "xy"), None).unwrap();
    *held(&disk.0.full) = Some("no space left".into());
    kept.write_rest().unwrap();
}

/// Another program (a virus scanner, a backup) holds the file as DanyWhere
/// starts and lets go of it before the window is opened.
#[test]
fn a_file_held_at_the_start_is_read_once_the_window_begins() {
    let disk = FakeDisk::with(br#"{"title":"T","text":"x","font":{"size":14}}"#);
    *held(&disk.0.unreadable) = Some("locked".into());
    *held(&disk.0.stuck) = Some("locked".into());
    let kept = disk.start();
    assert!(kept.view().sheet.is_empty(), "still held");
    *held(&disk.0.unreadable) = None;
    *held(&disk.0.stuck) = None;
    assert_eq!(kept.view().sheet, sheet("T", "x"));
    assert_eq!(kept.title().as_deref(), Some("T"));
    kept.keep(sheet("T", "xy"), None).unwrap();
    assert!(held(&disk.0.aside).is_empty());
    let now: serde_json::Value = serde_json::from_slice(&disk.bytes().unwrap()).unwrap();
    assert_eq!(now["font"]["size"], 14);
}

/// A virus scanner holds the file, then takes it away.
#[test]
fn a_file_held_at_the_start_and_gone_since_holds_nothing_up() {
    let disk = FakeDisk::with(b"{}");
    *held(&disk.0.unreadable) = Some("locked".into());
    *held(&disk.0.stuck) = Some("locked".into());
    let kept = disk.start();
    *held(&disk.0.stuck) = None;
    *held(&disk.0.bytes) = None;
    assert_eq!(kept.keep(sheet("", "new"), None), Ok(None));
    *held(&disk.0.unreadable) = None;
    assert_eq!(disk.start().view().sheet.text, "new");
}

/// Nobody opened the editor in the run that set the file aside.
#[test]
fn a_file_set_aside_is_said_until_something_is_written() {
    let disk = FakeDisk::with(b"cut o");
    disk.start();
    for _ in 0..2 {
        let kept = disk.start();
        assert_eq!(kept.view().set_aside.as_deref(), Some("aside.json"));
    }
    disk.start().keep(sheet("", "new"), None).unwrap();
    assert_eq!(disk.start().view().set_aside, None);
}
