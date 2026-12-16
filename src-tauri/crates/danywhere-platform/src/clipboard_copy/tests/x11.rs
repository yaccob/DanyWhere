//! Copies against a real X server's clipboard, written as the app writes
//! them (arboard, which the clipboard plugin holds for the app's life) and
//! read by `xclip`, a program of its own. They take the session's
//! clipboard, so they are `ignore`d and run in a display of their own, one
//! at a time, as the round trips of `clipboard_snapshot::linux::tests` do:
//!
//! ```text
//! xvfb-run -a cargo test -p danywhere-platform --lib clipboard_copy::tests::x11 -- --include-ignored --test-threads=1
//! ```

use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use super::*;
use crate::input::EnigoState;
use crate::platform_host::{ClipboardImage, PlatformHost};
use danywhere_core::overlay_look::DictationSelection;
use danywhere_core::settings::SettingsFile;
use danywhere_core::settings_access::SettingsAccess;

/// What a paste inserts.
const DICTATION: &str = "Hallo Welt, das ist das Diktat";

/// The app's host as far as the clipboard goes: the plugin's arboard for
/// text, `clipboard_snapshot` for the whole clipboard and its count.
struct X11Host {
    fake: FakeHost,
    board: Mutex<arboard::Clipboard>,
}

fn x11_host() -> Host {
    Arc::new(X11Host {
        fake: FakeHost::with_settings(&get_default_settings()),
        board: Mutex::new(arboard::Clipboard::new().expect("an X server (DISPLAY)")),
    })
}

impl SettingsAccess for X11Host {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        self.fake.settings_file()
    }
}

impl PlatformHost for X11Host {
    fn run_on_main_thread(&self, task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), String> {
        task();
        Ok(())
    }
    fn enigo(&self) -> Option<&EnigoState> {
        None
    }
    fn clipboard_read_text(&self) -> Result<String, String> {
        self.board
            .lock()
            .unwrap()
            .get_text()
            .map_err(|e| e.to_string())
    }
    fn clipboard_write_text(&self, text: &str) -> Result<(), String> {
        self.board
            .lock()
            .unwrap()
            .set_text(text)
            .map_err(|e| e.to_string())
    }
    fn clipboard_read_image(&self) -> Result<ClipboardImage, String> {
        Err("no images here".into())
    }
    fn clipboard_write_image(&self, _image: &ClipboardImage) -> Result<(), String> {
        Err("no images here".into())
    }
    fn clipboard_clear(&self) -> Result<(), String> {
        self.board
            .lock()
            .unwrap()
            .clear()
            .map_err(|e| e.to_string())
    }
    fn clipboard_is_empty(&self) -> Result<bool, String> {
        crate::clipboard_probe::is_empty()
    }
    fn clipboard_marks(&self) -> Vec<String> {
        Vec::new()
    }
    fn clipboard_write_marked_text(&self, text: &str, _marks: &[String]) -> Result<(), String> {
        self.clipboard_write_text(text)
    }
    fn clipboard_snapshot(&self) -> Option<crate::clipboard_snapshot::ClipboardSnapshot> {
        crate::clipboard_snapshot::capture_general()
    }
    fn clipboard_restore_snapshot(
        &self,
        snapshot: &crate::clipboard_snapshot::ClipboardSnapshot,
    ) -> Result<(), String> {
        crate::clipboard_snapshot::write_back_general(snapshot)
    }
    fn clipboard_write_transient_text(&self, text: &str) -> Result<(), String> {
        crate::clipboard_snapshot::write_dictation_general(text, true)
    }
    fn clipboard_change_count(&self) -> Option<i64> {
        crate::clipboard_probe::change_count()
    }
    fn pending_restore(&self) -> Option<&crate::clipboard_restore::PendingRestore> {
        Some(&self.fake.pending)
    }
    fn app_identifier(&self) -> String {
        self.fake.app_identifier()
    }
    fn show_read_selection(&self, session: u64, shown: Option<DictationSelection>) {
        self.fake.show_read_selection(session, shown)
    }
    fn own_keys(&self) -> Option<danywhere_core::own_keys::OwnKeys> {
        self.fake.own_keys()
    }
}

/// The clipboard's text as `xclip` reads it; none while nobody serves it.
fn xclip_out() -> Option<String> {
    let out = Command::new("xclip")
        .args(["-selection", "clipboard", "-o", "-t", "UTF8_STRING"])
        .stderr(Stdio::null())
        .output()
        .expect("xclip");
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Copies `text` with `xclip`, which stays the owner in the background.
fn xclip_in(text: &str) {
    use std::io::Write;
    let mut child = Command::new("xclip")
        .args(["-selection", "clipboard", "-i"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("xclip");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    child.wait().unwrap();
    until(
        || xclip_out().as_deref() == Some(text),
        "xclip to own the clipboard",
    );
}

fn until(done: impl Fn() -> bool, what: &str) {
    let deadline = Instant::now() + AT_MOST;
    while !done() {
        assert!(Instant::now() < deadline, "waited in vain for {what}");
        std::thread::sleep(ms(10));
    }
}

/// A paste of [`DICTATION`] through the clipboard, `meanwhile` run before
/// its keys: what `xclip` read at the keys.
fn paste(host: &Host, pickup: Duration, meanwhile: impl FnOnce()) -> Option<String> {
    let mut window = None;
    let _paste = paste_lock().lock().unwrap_or_else(PoisonError::into_inner);
    paste_via_clipboard_with(DICTATION, host, &PasteMethod::CtrlV, 0, 0, pickup, |_| {
        meanwhile();
        window = Some(xclip_out());
        Ok(())
    })
    .unwrap();
    window.expect("the paste keys went out")
}

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[test]
#[ignore = "needs an X server of its own and xclip"]
fn a_copy_during_a_paste_is_what_stays_and_its_owner_lives_on() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let host = x11_host();
    xclip_in("vorher");
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    let mut copied = None;
    let window = paste(&host, ms(300), || {
        copied = Some(copy(&copies, "kopiert"));
        waits(&heard);
    });
    assert_eq!(
        window.as_deref(),
        Some(DICTATION),
        "the window got the dictation"
    );
    assert_eq!(done(&copied.unwrap()), Ok(Copied::Written));
    assert_eq!(xclip_out().as_deref(), Some("kopiert"));
    // Past the pick-up and the restore it would have been: still there,
    // served by the owner the plugin keeps.
    std::thread::sleep(crate::clipboard_restore::PICKUP_WINDOW + ms(200));
    assert_eq!(xclip_out().as_deref(), Some("kopiert"));
}

#[test]
#[ignore = "needs an X server of its own and xclip"]
fn a_copy_without_a_paste_is_there_at_once_and_stays() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let host = x11_host();
    xclip_in("vorher");
    assert_eq!(copy_now(&host, "kopiert"), Ok(Copied::Written));
    assert_eq!(xclip_out().as_deref(), Some("kopiert"));
    std::thread::sleep(ms(500));
    assert_eq!(xclip_out().as_deref(), Some("kopiert"));
}

#[test]
#[ignore = "needs an X server of its own and xclip"]
fn something_copied_while_the_copy_waits_stays() {
    // While DanyWhere's offer holds the clipboard, another program's copy
    // is told by the offer's number going to 0.
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let host = x11_host();
    xclip_in("vorher");
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    let mut copied = None;
    paste(&host, ms(600), || {
        copied = Some(copy(&copies, "kopiert"));
        waits(&heard);
    });
    xclip_in("anderswo");
    assert_eq!(done(&copied.unwrap()), Ok(Copied::Superseded));
    assert_eq!(xclip_out().as_deref(), Some("anderswo"));
}
