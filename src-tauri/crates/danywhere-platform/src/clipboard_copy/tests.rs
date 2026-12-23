use super::*;
use crate::clipboard::{paste_lock, paste_via_clipboard_with};
use crate::platform_host::testing::{Clip, FakeHost};
use danywhere_core::settings::{get_default_settings, PasteMethod};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a test waits for something that is due at once.
const AT_MOST: Duration = Duration::from_secs(5);

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn host_holding(clip: Clip, counts_changes: bool) -> (Arc<FakeHost>, Host) {
    FakeHost {
        clipboard: Mutex::new(clip),
        counts_changes,
        ..FakeHost::with_settings(&get_default_settings())
    }
    .host()
}

/// Copies that give up waiting after `wait`, and a receiver that hears
/// each time a copy finds it has to wait: for a paste that holds the
/// clipboard, or for the app in front to pick up a pasted dictation.
fn copies_with(host: Host, wait: Duration) -> (Copies, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let copies = Copies::start_with(
        host,
        wait,
        Box::new(move || {
            let _ = tx.send(());
        }),
    );
    (copies, rx)
}

/// A copy's end, as a receiver of what it did.
fn copy(copies: &Copies, text: &str) -> mpsc::Receiver<Result<Copied, String>> {
    let (tx, rx) = mpsc::channel();
    copies.copy(text.to_string(), move |copied| {
        let _ = tx.send(copied);
    });
    rx
}

/// Waits until the copy said it waits: from then on, a copy that didn't
/// wait would have written already.
fn waits(heard: &mpsc::Receiver<()>) {
    heard
        .recv_timeout(AT_MOST)
        .expect("the copy said that it waits");
}

/// A paste of "Hallo Welt" as `paste_with_values` runs one, with the
/// paste lock held, whose keys go out after `meanwhile` ran: what the
/// window got, the clipboard at the moment of the paste keys.
fn paste_with(host: &Host, fake: &FakeHost, pickup: Duration, meanwhile: impl FnOnce()) -> Clip {
    let mut window = None;
    {
        let _paste = paste_lock().take_plain();
        paste_via_clipboard_with(
            "Hallo Welt",
            host,
            &PasteMethod::CtrlV,
            0,
            0,
            pickup,
            |_| {
                meanwhile();
                window = Some(fake.clip());
                Ok(())
            },
        )
        .unwrap();
    }
    window.expect("the paste keys went out")
}

/// What the clipboard holds once no restore is pending any more.
fn settled(fake: &FakeHost) -> Clip {
    let deadline = Instant::now() + AT_MOST;
    while !fake.pending.is_idle() && Instant::now() < deadline {
        std::thread::sleep(ms(5));
    }
    assert!(fake.pending.is_idle(), "a restore is still pending");
    fake.clip()
}

fn done(rx: &mpsc::Receiver<Result<Copied, String>>) -> Result<Copied, String> {
    rx.recv_timeout(AT_MOST).expect("the copy ended")
}

fn writes(fake: &FakeHost) -> Vec<Clip> {
    fake.clipboard_writes.lock().unwrap().clone()
}

fn text(text: &str) -> Clip {
    Clip::Text(text.into())
}

#[test]
fn a_copy_in_the_middle_of_a_paste_waits_for_it_and_stays() {
    // With a change count (macOS, Windows, most of Linux), the restore
    // comes later in the background; without (GNOME's Wayland), the
    // paste puts the clipboard back itself before it returns.
    for counts_changes in [true, false] {
        let (fake, host) = host_holding(text("vorher"), counts_changes);
        let (copies, heard) = copies_with(host.clone(), AT_MOST);
        let mut copied = None;
        let window = paste_with(&host, &fake, ms(20), || {
            copied = Some(copy(&copies, "kopiert"));
            waits(&heard);
        });
        assert_eq!(
            window,
            text("Hallo Welt"),
            "the window gets the dictation (change count: {counts_changes})"
        );
        assert_eq!(done(&copied.unwrap()), Ok(Copied::Written));
        assert_eq!(
            settled(&fake),
            text("kopiert"),
            "the copy stays (change count: {counts_changes})"
        );
        assert_eq!(writes(&fake).last(), Some(&text("kopiert")));
    }
}

#[test]
fn a_copy_waits_until_the_app_in_front_could_pick_up_the_dictation() {
    // The paste lets go of the clipboard once its keys are out; the app
    // in front reads it whenever it gets to them, within the pick-up.
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    let pasted = Instant::now();
    paste_with(&host, &fake, ms(300), || {});
    let copied = copy(&copies, "kopiert");
    waits(&heard);
    assert_eq!(done(&copied), Ok(Copied::Written));
    // The pick-up ends 300 ms after the keys at the earliest; the copy
    // came after it, before or after the restore whose turn it took.
    assert!(pasted.elapsed() >= ms(300), "{:?}", pasted.elapsed());
    let writes = writes(&fake);
    assert!(
        writes == [text("Hallo Welt"), text("vorher"), text("kopiert")]
            || writes == [text("Hallo Welt"), text("kopiert")],
        "the dictation stays until the pick-up is over, then the copy: {writes:?}"
    );
    assert_eq!(settled(&fake), text("kopiert"));
}

#[test]
fn a_copy_right_before_the_restore_is_not_overwritten_by_it() {
    let (fake, host) = host_holding(text("vorher"), true);
    let copies = Arc::new(copies_with(host.clone(), AT_MOST).0);
    // The paste's own look at the change count is over once it
    // returns; the next look is the restore's, right before its write.
    let window = paste_with(&host, &fake, ms(20), || {});
    let (tx, rx) = mpsc::channel();
    let hook_copies = copies.clone();
    *fake.after_change_count.lock().unwrap() = Some(Box::new(move || {
        let _ = tx.send(copy(&hook_copies, "kopiert"));
    }));
    let copied = rx.recv_timeout(AT_MOST).expect("the restore looked");
    assert_eq!(done(&copied), Ok(Copied::Written));
    assert_eq!(window, text("Hallo Welt"));
    assert_eq!(settled(&fake), text("kopiert"));
}

#[test]
fn a_pick_up_longer_than_the_wait_ends_with_the_copy() {
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, _heard) = copies_with(host.clone(), ms(100));
    paste_with(&host, &fake, Duration::from_secs(30), || {});
    assert!(!fake.pending.is_idle(), "the restore is due in 30 s");
    assert_eq!(done(&copy(&copies, "kopiert")), Ok(Copied::Written));
    assert!(fake.pending.is_idle(), "the copy is what stays");
    assert_eq!(fake.clip(), text("kopiert"));
}

#[test]
fn a_paste_that_holds_on_past_the_wait_neither_keeps_the_copy_nor_comes_over_it() {
    // An external script that hangs, a long text typed key by key: the
    // copy goes on the clipboard after the wait without the paste's turn,
    // and the paste doesn't put its saved clipboard back over it.
    for counts_changes in [true, false] {
        let (fake, host) = host_holding(text("vorher"), counts_changes);
        let (copies, _heard) = copies_with(host.clone(), ms(100));
        paste_with(&host, &fake, ms(20), || {
            let copied = copy(&copies, "kopiert");
            assert_eq!(
                copied.recv_timeout(AT_MOST),
                Ok(Ok(Copied::Written)),
                "written once the wait is over, the paste still under way (change count: {counts_changes})"
            );
        });
        assert_eq!(
            settled(&fake),
            text("kopiert"),
            "the copy stays (change count: {counts_changes})"
        );
        assert_eq!(writes(&fake).last(), Some(&text("kopiert")));
    }
}

#[test]
fn a_copy_that_goes_over_while_the_paste_saves_the_clipboard_is_what_comes_back() {
    // An earlier paste's restore is due; the next paste takes it over and
    // looks at the change count. Right then the copy's wait runs out and
    // it goes on the clipboard: that paste must put the copy back, not
    // the clipboard from before it.
    let (fake, host) = host_holding(text("vorher"), true);
    paste_with(&host, &fake, Duration::from_secs(30), || {});
    let (copies, _heard) = copies_with(host.clone(), ms(50));
    let copies = Arc::new(copies);
    let hook_copies = copies.clone();
    *fake.after_change_count.lock().unwrap() = Some(Box::new(move || {
        assert_eq!(done(&copy(&hook_copies, "kopiert")), Ok(Copied::Written));
    }));
    let window = paste_with(&host, &fake, ms(20), || {});
    assert_eq!(window, text("Hallo Welt"));
    assert_eq!(settled(&fake), text("kopiert"));
}

/// A paste through an external script that runs until the test lets it
/// end, with "Copy to Clipboard" on: what the clipboard holds after it,
/// with `meanwhile` run while the script runs.
#[cfg(unix)]
fn paste_by_script_copying(meanwhile: impl FnOnce(&Host)) -> Clip {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (started, end) = (dir.path().join("started"), dir.path().join("end"));
    let script = dir.path().join("paste.sh");
    danywhere_core::test_program::write(
        &script,
        &format!(
            "#!/bin/sh\ntouch '{}'\nwhile [ ! -e '{}' ]; do sleep 0.01; done\n",
            started.display(),
            end.display()
        ),
    );
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::ExternalScript;
    settings.external_script_path = Some(script.to_string_lossy().into_owned());
    settings.clipboard_handling = danywhere_core::settings::ClipboardHandling::CopyToClipboard;
    let (fake, host) = FakeHost {
        clipboard: Mutex::new(text("vorher")),
        ..FakeHost::with_settings(&settings)
    }
    .host();

    let paste_host = host.clone();
    let paste = std::thread::spawn(move || {
        crate::clipboard::paste_with_values("Hallo Welt".into(), paste_host, None, "", &|_| {})
    });
    let deadline = Instant::now() + AT_MOST;
    while !started.exists() {
        assert!(Instant::now() < deadline, "the script started");
        std::thread::sleep(ms(5));
    }
    meanwhile(&host);
    std::fs::write(&end, "").unwrap();
    paste.join().unwrap().unwrap();
    fake.clip()
}

#[cfg(unix)]
#[test]
fn a_copy_during_a_paste_by_script_waits_for_it_and_stays() {
    // "Direct" or a script with "Copy to Clipboard": the paste puts the
    // dictation on the clipboard once it is in. A copy asked meanwhile
    // waits for the paste, which keeps to what it said it may take, however
    // long past the copy's own wait, and comes after its copy: the copy
    // stays.
    let mut copied = None;
    let mut kept = None;
    paste_by_script_copying(|host| {
        let (copies, heard) = copies_with(host.clone(), ms(50));
        copied = Some(copy(&copies, "kopiert"));
        waits(&heard);
        std::thread::sleep(ms(200));
        kept = Some((copies, host.clone()));
    });
    assert_eq!(done(&copied.unwrap()), Ok(Copied::Written));
    let (_copies, host) = kept.unwrap();
    assert_eq!(host.clipboard_read_text(), Ok("kopiert".to_string()));

    // Without a copy the dictation is copied, as before.
    assert_eq!(paste_by_script_copying(|_| {}), text("Hallo Welt"));
}

#[test]
fn something_copied_after_the_copy_was_asked_for_stays() {
    // Asked for during a paste that types key by key (it holds the
    // clipboard's turn, but writes nothing), then ⌘C in another app.
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    let copied;
    {
        let _paste = paste_lock().take_plain();
        copied = copy(&copies, "kopiert");
        waits(&heard);
        fake.copy(text("anderswo"));
    }
    assert_eq!(done(&copied), Ok(Copied::Superseded));
    assert_eq!(fake.clip(), text("anderswo"));

    // Asked for during a paste through the clipboard, whose dictation
    // and restore don't count; ⌘C once its keys are out.
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    let mut copied = None;
    paste_with(&host, &fake, ms(300), || {
        copied = Some(copy(&copies, "kopiert"));
        waits(&heard);
    });
    fake.copy(text("anderswo"));
    assert_eq!(done(&copied.unwrap()), Ok(Copied::Superseded));
    assert_eq!(settled(&fake), text("anderswo"));
    assert!(!writes(&fake).contains(&text("kopiert")));
}

#[test]
fn the_first_copy_after_the_sign_in_made_while_a_copy_waits_stays() {
    // Windows' count is 0 until something was copied since the sign-in.
    let (fake, host) = FakeHost {
        counts_as_windows: true,
        ..FakeHost::with_settings(&get_default_settings())
    }
    .host();
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    let copied;
    {
        let _paste = paste_lock().take_plain();
        copied = copy(&copies, "kopiert");
        waits(&heard);
        fake.copy(text("anderswo"));
    }
    assert_eq!(done(&copied), Ok(Copied::Superseded));
    assert_eq!(fake.clip(), text("anderswo"));
}

#[test]
fn without_a_change_count_a_copy_can_not_tell_and_is_written() {
    // GNOME's Wayland says nothing of other programs' copies.
    let (fake, host) = host_holding(text("vorher"), false);
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    let copied;
    {
        let _paste = paste_lock().take_plain();
        copied = copy(&copies, "kopiert");
        waits(&heard);
        fake.copy(text("anderswo"));
    }
    assert_eq!(done(&copied), Ok(Copied::Written));
    assert_eq!(fake.clip(), text("kopiert"));
}

// A dictation that is to stay on the clipboard (paste method "None",
// "Copy to Clipboard") is a copy the person wanted as well.
#[test]
fn a_dictation_left_on_the_clipboard_ends_the_restore_still_due() {
    let (fake, host) = host_holding(text("vorher"), true);
    paste_with(&host, &fake, Duration::from_secs(30), || {});
    crate::clipboard::leave_on_clipboard(&*host, "Diktat", &|_| {}).unwrap();
    assert!(fake.pending.is_idle());
    assert_eq!(fake.clip(), text("Diktat"));
}

#[test]
fn two_copies_in_a_row_during_a_paste_end_with_the_second() {
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    let mut copied = Vec::new();
    let window = paste_with(&host, &fake, ms(20), || {
        copied.push(copy(&copies, "eins"));
        waits(&heard);
        copied.push(copy(&copies, "zwei"));
    });
    assert_eq!(window, text("Hallo Welt"));
    for rx in &copied {
        assert_eq!(done(rx), Ok(Copied::Written));
    }
    assert_eq!(settled(&fake), text("zwei"));
    let writes = writes(&fake);
    assert_eq!(
        writes[writes.len() - 2..],
        [text("eins"), text("zwei")],
        "in the order they were asked for: {writes:?}"
    );
}

// A copy asked while one paste holds the clipboard and two more wait
// stands behind all three. Each keeps the clipboard well within what a copy
// waits for one holder, but together they keep it longer: the copy waits
// for each of them, and never goes between a paste's write to the clipboard
// and its keys, where the window would get the copy instead of the
// dictation.
#[test]
fn a_copy_behind_several_pastes_never_goes_into_one_of_them() {
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, heard) = copies_with(host.clone(), Duration::from_secs(1));
    let mut copied = None;
    let mut later = Vec::new();
    let first = paste_with(&host, &fake, ms(20), || {
        for waiting in 1..=2 {
            let (host, fake) = (host.clone(), fake.clone());
            later.push(std::thread::spawn(move || {
                paste_with(&host, &fake, ms(20), || std::thread::sleep(ms(400)))
            }));
            while paste_lock().waiting() < waiting {
                std::thread::yield_now();
            }
        }
        copied = Some(copy(&copies, "kopiert"));
        waits(&heard);
        while paste_lock().waiting() < 3 {
            std::thread::yield_now();
        }
        std::thread::sleep(ms(400));
    });
    let windows: Vec<_> = std::iter::once(first)
        .chain(later.into_iter().map(|paste| paste.join().unwrap()))
        .collect();
    assert_eq!(
        windows,
        [text("Hallo Welt"), text("Hallo Welt"), text("Hallo Welt")]
    );
    assert_eq!(done(&copied.unwrap()), Ok(Copied::Written));
    assert_eq!(settled(&fake), text("kopiert"));
}

#[test]
fn a_copy_with_nothing_to_copy_leaves_the_clipboard_to_the_paste() {
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, _heard) = copies_with(host.clone(), AT_MOST);
    let window = paste_with(&host, &fake, ms(20), || {
        // Nothing to wait for: it ends while the paste still runs.
        assert_eq!(done(&copy(&copies, " \n ")), Ok(Copied::NothingToCopy));
    });
    assert_eq!(window, text("Hallo Welt"));
    assert_eq!(settled(&fake), text("vorher"));
    assert!(
        !writes(&fake).contains(&text(" \n ")),
        "nothing was written for it"
    );
}

#[test]
fn asking_for_a_copy_never_waits_for_a_paste() {
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, heard) = copies_with(host, AT_MOST);
    let rx;
    {
        // A paste holds the lock; the caller (the main thread, a
        // shortcut's thread) goes on at once.
        let _paste = paste_lock().take_plain();
        rx = copy(&copies, "kopiert");
        waits(&heard);
        assert!(rx.try_recv().is_err(), "the copy waits for the paste");
        assert_eq!(fake.clip(), text("vorher"));
    }
    assert_eq!(done(&rx), Ok(Copied::Written));
    assert_eq!(fake.clip(), text("kopiert"));
}

#[test]
fn a_copy_without_a_paste_is_written_at_once() {
    let (fake, host) = host_holding(Clip::Empty, true);
    assert_eq!(copy_now(&host, "kopiert"), Ok(Copied::Written));
    assert_eq!(fake.clip(), text("kopiert"));
    assert_eq!(copy_now(&host, ""), Ok(Copied::NothingToCopy));
    assert_eq!(fake.clip(), text("kopiert"));
}

#[cfg(target_os = "linux")]
mod x11;

/// A copy asked for is work until it is over, waiting for a paste
/// included: a restart for a package replaced on disk waits for it
/// (`updates::replaced::Busy::copy`).
#[test]
fn a_copy_is_at_work_from_its_ask_until_it_is_over() {
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, heard) = copies_with(host.clone(), AT_MOST);
    assert!(!copies.at_work(), "nothing asked");
    let mut copied = None;
    let mut while_waiting = false;
    paste_with(&host, &fake, ms(20), || {
        copied = Some(copy(&copies, "kopiert"));
        waits(&heard);
        while_waiting = copies.at_work();
    });
    assert!(while_waiting, "at work while it waits for the paste");
    assert_eq!(done(&copied.unwrap()), Ok(Copied::Written));
    let deadline = Instant::now() + AT_MOST;
    while copies.at_work() && Instant::now() < deadline {
        std::thread::sleep(ms(5));
    }
    assert!(!copies.at_work(), "over once written");
    settled(&fake);
}

/// A copy asked for while DanyWhere starts again (an update, a package
/// replaced on disk) or quits: nothing is queued, so nothing goes down with
/// the app, and the caller tells the person. Asked otherwise it is queued.
/// It counts as at work before the hold is asked, so a restart that holds
/// starts and then looks at the work finds it.
#[test]
fn a_copy_asked_for_while_starts_are_held_is_not_queued() {
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, _heard) = copies_with(host, AT_MOST);
    let mut at_work_when_asked = false;
    assert!(!copies.copy_unless_held(
        "kopiert".into(),
        || {
            at_work_when_asked = copies.at_work();
            true
        },
        |_| panic!("not run"),
    ));
    assert!(at_work_when_asked, "at work before the hold is asked");
    assert!(!copies.at_work(), "nothing queued");
    let (tx, rx) = mpsc::channel();
    assert!(copies.copy_unless_held(
        "kopiert".into(),
        || false,
        move |copied| {
            let _ = tx.send(copied);
        }
    ));
    assert_eq!(done(&rx), Ok(Copied::Written));
    settled(&fake);
}

/// What follows a copy panics: the copy is over all the same, so a restart
/// doesn't wait for it for ever, and the copies after it still run.
#[test]
fn a_copy_whose_end_panics_is_over_and_the_next_runs() {
    let (fake, host) = host_holding(text("vorher"), true);
    let (copies, _heard) = copies_with(host, AT_MOST);
    copies.copy("eins".into(), |_| panic!("its end fails"));
    let after = copy(&copies, "zwei");
    assert_eq!(done(&after), Ok(Copied::Written));
    let deadline = Instant::now() + AT_MOST;
    while copies.at_work() && Instant::now() < deadline {
        std::thread::sleep(ms(5));
    }
    assert!(!copies.at_work(), "over");
    settled(&fake);
}
