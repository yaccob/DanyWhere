#[cfg(not(target_os = "linux"))]
use super::super::paste_via_clipboard;
use super::super::{
    leave_on_clipboard, paste_with_values, press_keys, restore_clipboard, save_clipboard,
    SavedClipboard,
};
use crate::platform_host::testing::{Clip, FakeHost};
use crate::platform_host::{ClipboardImage, Host};
use danywhere_core::append_text::AppendKey;
use danywhere_core::insertion::PasteOutcome;
use danywhere_core::own_keys::After;
use danywhere_core::settings::{get_default_settings, ClipboardHandling, PasteMethod};
use std::sync::{Arc, Mutex};

#[test]
fn a_text_left_on_the_clipboard_goes_through_the_host() {
    let (fake, host) = FakeHost::with_settings(&get_default_settings()).host();
    leave_on_clipboard(&*host, "Hallo", &|_| {}).unwrap();
    assert_eq!(fake.clip(), Clip::Text("Hallo".into()));
}

#[test]
fn a_dictation_without_paste_is_copied_with_its_append_text_only_when_wanted() {
    for (handling, expected) in [
        (
            ClipboardHandling::CopyToClipboard,
            Clip::Text("Hallo Welt ".into()),
        ),
        (ClipboardHandling::DontModify, Clip::Empty),
    ] {
        let mut settings = get_default_settings();
        settings.paste_method = PasteMethod::None;
        settings.clipboard_handling = handling;
        let (fake, host) = FakeHost::with_settings(&settings).host();
        let outcome = paste_with_values("Hallo Welt".into(), host, None, r"\s", &|_| {}).unwrap();
        assert_eq!(outcome, PasteOutcome::Pasted, "{handling:?}");
        assert_eq!(fake.clip(), expected, "{handling:?}");
    }
}

/// A fake host whose clipboard holds `clip`, telling an empty one or
/// not (`tells_empty`, as macOS and Windows do and GNOME's Wayland
/// doesn't).
fn host_holding(clip: Clip, tells_empty: bool) -> (Arc<FakeHost>, Host) {
    FakeHost {
        clipboard: Mutex::new(clip),
        tells_empty,
        ..FakeHost::with_settings(&get_default_settings())
    }
    .host()
}

/// What the clipboard holds after a paste of "Hallo Welt" through
/// it, when it held `clip` before. The fake host has no Enigo, so
/// the paste keys fail and only the save and the restore run. Not
/// on Linux, where the paste keys go to the desktop's own tools
/// before Enigo.
#[cfg(not(target_os = "linux"))]
fn after_a_paste(clip: Clip, tells_empty: bool) -> Clip {
    let (fake, host) = host_holding(clip, tells_empty);
    let result = paste_via_clipboard("Hallo Welt", &host, &PasteMethod::CtrlV, 0, 0);
    assert_eq!(result, Err("Enigo state not initialized".into()));
    fake.clip()
}

// Review finding 28: the user copied something DanyWhere can't read
// back (a file in the Finder, an app's own format). It is gone once
// the dictation is on the clipboard; emptying the clipboard
// afterwards would lose the dictation too.
#[cfg(not(target_os = "linux"))]
#[test]
fn a_clipboard_holding_what_danywhere_cannot_read_keeps_the_dictation() {
    assert_eq!(
        after_a_paste(Clip::Unreadable("a file copied in the Finder".into()), true),
        Clip::Text("Hallo Welt".into())
    );
}

// Where the platform can't tell an empty clipboard (GNOME's Wayland), an
// unreadable one may have held something: don't empty it.
#[cfg(not(target_os = "linux"))]
#[test]
fn a_clipboard_that_may_not_have_been_empty_keeps_the_dictation() {
    assert_eq!(
        after_a_paste(Clip::Empty, false),
        Clip::Text("Hallo Welt".into())
    );
}

#[cfg(not(target_os = "linux"))]
#[test]
fn an_empty_clipboard_is_empty_again_after_the_paste() {
    assert_eq!(after_a_paste(Clip::Empty, true), Clip::Empty);
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_text_or_an_image_comes_back_after_the_paste() {
    let image = ClipboardImage {
        rgba: vec![0, 0, 0, 255],
        width: 1,
        height: 1,
    };
    for clip in [Clip::Text("vorher".into()), Clip::Image(image)] {
        for tells_empty in [true, false] {
            assert_eq!(
                after_a_paste(clip.clone(), tells_empty),
                clip,
                "tells empty: {tells_empty}"
            );
        }
    }
}

// The same on every platform, Linux included, without the paste
// keys: what a paste saves, and what is on the clipboard once it
// put that back over the dictation.
#[test]
fn a_paste_puts_back_what_it_saved_and_empties_only_an_empty_clipboard() {
    let image = ClipboardImage {
        rgba: vec![0, 0, 0, 255],
        width: 1,
        height: 1,
    };
    let dictation = Clip::Text("Hallo Welt".into());
    let unreadable = Clip::Unreadable("a file copied in Explorer".into());
    for (before, tells_empty, saved, after) in [
        (
            Clip::Text("vorher".into()),
            true,
            SavedClipboard::Text("vorher".into()),
            Clip::Text("vorher".into()),
        ),
        (
            Clip::Image(image.clone()),
            true,
            SavedClipboard::Image(image.clone()),
            Clip::Image(image.clone()),
        ),
        (Clip::Empty, true, SavedClipboard::Empty, Clip::Empty),
        (
            Clip::Empty,
            false,
            SavedClipboard::Unsaved,
            dictation.clone(),
        ),
        (
            unreadable.clone(),
            true,
            SavedClipboard::Unsaved,
            dictation.clone(),
        ),
        (
            unreadable,
            false,
            SavedClipboard::Unsaved,
            dictation.clone(),
        ),
    ] {
        let label = format!("{before:?}, tells empty: {tells_empty}");
        let (fake, host) = host_holding(before, tells_empty);
        assert_eq!(save_clipboard(&*host), saved, "{label}");
        host.clipboard_write_text("Hallo Welt").unwrap();
        restore_clipboard(&*host, &saved);
        assert_eq!(fake.clip(), after, "{label}");
    }
}

/// A password as a password manager copies it: concealed from
/// clipboard managers (nspasteboard.org).
fn concealed_password() -> Clip {
    Clip::MarkedText {
        text: "geheim".into(),
        marks: vec!["org.nspasteboard.ConcealedType".into()],
    }
}

// Task Z: put back unmarked, clipboard managers would keep the
// password, and the password manager wouldn't clear it any more.
#[cfg(not(target_os = "linux"))]
#[test]
fn a_concealed_password_comes_back_concealed_after_a_paste() {
    assert_eq!(
        after_a_paste(concealed_password(), true),
        concealed_password()
    );
}

#[test]
fn a_concealed_password_keeps_its_marks_when_it_is_put_back() {
    let (fake, host) = host_holding(concealed_password(), true);
    let saved = save_clipboard(&*host);
    host.clipboard_write_text("Hallo Welt").unwrap();
    restore_clipboard(&*host, &saved);
    assert_eq!(fake.clip(), concealed_password());
}

// A password whose marks couldn't be read (AppKit raised, Windows'
// clipboard was held open) is never put back as unmarked text:
// clipboard managers would keep it.
#[test]
fn a_text_whose_marks_cant_be_read_comes_back_kept_out_of_clipboard_managers() {
    let (fake, host) = FakeHost {
        clipboard: Mutex::new(concealed_password()),
        marks_readable: false,
        ..FakeHost::with_settings(&get_default_settings())
    }
    .host();
    let saved = save_clipboard(&*host);
    assert_eq!(
        saved,
        SavedClipboard::MarkedText {
            text: "geheim".into(),
            marks: FakeHost::KEEP_OUT.iter().map(|m| m.to_string()).collect(),
        }
    );
    host.clipboard_write_text("Hallo Welt").unwrap();
    restore_clipboard(&*host, &saved);
    assert_eq!(
        fake.clip(),
        Clip::MarkedText {
            text: "geheim".into(),
            marks: FakeHost::KEEP_OUT.iter().map(|m| m.to_string()).collect(),
        }
    );
}

// The receipt-sequenced paste saves on the main thread, which waits
// for no program: behind a whole read that was given up and still
// waits for a promised type, it saves nothing, and saves as ever
// once that read is over.
#[cfg(target_os = "macos")]
#[test]
fn the_main_thread_saves_nothing_while_a_given_up_read_waits_for_a_promise() {
    use crate::clipboard::save_clipboard_on_main_thread;
    let _alone = crate::pasteboard_turn::alone();
    let (_, host) = FakeHost {
        clipboard: Mutex::new(Clip::Text("Mein Text".into())),
        ..FakeHost::with_settings(&get_default_settings())
    }
    .host();
    let (held, holding) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let read = std::thread::spawn(move || {
        let until = std::time::Instant::now() + Duration::from_secs(1);
        crate::pasteboard_turn::in_turn_until("the test's whole read", until, || {
            crate::pasteboard_turn::asking_a_program(until, || {
                held.send(()).unwrap();
                let _ = released.recv_timeout(Duration::from_secs(10));
            })
        })
    });
    holding.recv().unwrap();
    let behind = save_clipboard_on_main_thread(&*host);
    release.send(()).unwrap();
    read.join().unwrap().unwrap();
    assert!(behind.is_err(), "{behind:?}");
    assert_eq!(
        save_clipboard_on_main_thread(&*host),
        Ok(SavedClipboard::Text("Mein Text".into()))
    );
}

// Where the platform saves the whole clipboard (macOS, Windows, X11,
// Wayland with data-control), a
// paste puts it back as it was, and marks the dictation it inserts.

use crate::clipboard_snapshot::ClipboardSnapshot;

fn formatted() -> Clip {
    Clip::Items(ClipboardSnapshot {
        items: vec![
            vec![
                ("public.rtf".into(), b"{\\rtf1 \\b fett}".to_vec()),
                ("public.html".into(), b"<b>fett</b>".to_vec()),
                ("public.utf8-plain-text".into(), b"fett".to_vec()),
            ],
            vec![("public.file-url".into(), b"file:///tmp/a.txt".to_vec())],
        ],
    })
}

fn host_saving(clip: Clip) -> (Arc<FakeHost>, Host) {
    FakeHost {
        clipboard: Mutex::new(clip),
        snapshots: true,
        ..FakeHost::with_settings(&get_default_settings())
    }
    .host()
}

#[test]
fn formatted_text_and_files_come_back_after_the_paste() {
    let (fake, host) = host_saving(formatted());
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    assert_eq!(settled(&fake), formatted());
}

#[test]
fn an_empty_clipboard_is_empty_again_with_the_whole_clipboard_saved() {
    let (fake, host) = host_saving(Clip::Empty);
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    assert_eq!(settled(&fake), Clip::Empty);
}

#[test]
fn what_is_copied_after_the_dictation_stays_with_the_whole_clipboard_saved() {
    let (fake, host) = host_saving(formatted());
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    fake.copy(Clip::Text("neu kopiert".into()));
    assert_eq!(settled(&fake), Clip::Text("neu kopiert".into()));
}

#[test]
fn what_is_copied_while_the_keys_fail_stays_with_the_whole_clipboard_saved() {
    let (fake, host) = host_saving(formatted());
    let copier = fake.clone();
    let result = paste_via_clipboard_with(
        "Hallo Welt",
        &host,
        &PasteMethod::CtrlV,
        0,
        0,
        WINDOW,
        |_| {
            copier.copy(Clip::Text("neu kopiert".into()));
            Err("keys failed".into())
        },
    );
    assert_eq!(result, Err("keys failed".to_string()));
    assert_eq!(fake.clip(), Clip::Text("neu kopiert".into()));
}

#[test]
fn the_whole_clipboard_comes_back_when_the_keys_fail() {
    let (fake, host) = host_saving(formatted());
    let result = paste_via_clipboard_with(
        "Hallo Welt",
        &host,
        &PasteMethod::CtrlV,
        0,
        0,
        WINDOW,
        |_| Err("keys failed".into()),
    );
    assert_eq!(result, Err("keys failed".to_string()));
    assert_eq!(fake.clip(), formatted());
}

#[test]
fn a_read_that_passes_its_limits_falls_back_to_the_text_and_never_empties() {
    let (fake, host) = host_saving(Clip::Text("vorher".into()));
    fake.snapshot_hangs
        .store(true, std::sync::atomic::Ordering::SeqCst);
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    assert_eq!(settled(&fake), Clip::Text("vorher".into()));
}

// The ways in which a text ends up on the clipboard, and whether it
// carries the mark: the paste (marked, while it is inserted),
// `leave_on_clipboard` (plain: a dictation that isn't pasted),
// "Copy to Clipboard" after a paste (plain), and the reliable
// paste's `preserve_transcript` (plain, `paste_tx/macos.rs`, which a
// test here can't reach: it needs the main thread's Enigo).
#[test]
fn the_dictation_is_marked_while_it_is_inserted() {
    let (fake, host) = host_saving(formatted());
    let seen = Mutex::new(None);
    paste_via_clipboard_with(
        "Hallo Welt",
        &host,
        &PasteMethod::CtrlV,
        0,
        0,
        WINDOW,
        |_| {
            *seen.lock().unwrap() = Some(fake.clip());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        seen.into_inner().unwrap(),
        Some(Clip::TransientText("Hallo Welt".into()))
    );
    settled(&fake);
}

#[test]
fn a_dictation_meant_to_stay_is_plain() {
    let (fake, host) = host_saving(Clip::Empty);
    leave_on_clipboard(&*host, "Hallo", &|_| {}).unwrap();
    assert_eq!(fake.clip(), Clip::Text("Hallo".into()));

    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::None;
    settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
    let (fake, host) = FakeHost {
        snapshots: true,
        ..FakeHost::with_settings(&settings)
    }
    .host();
    paste_with_values("Hallo Welt".into(), host, None, r"\s", &|_| {}).unwrap();
    assert_eq!(fake.clip(), Clip::Text("Hallo Welt ".into()));
}

// ROADMAP 0.9.2, point 5: the old clipboard comes back once the
// app in front could pick up the dictation, not after a fixed delay.

use super::super::paste_via_clipboard_with;
use crate::clipboard_restore::{settle_now, wait_after_keys, PICKUP_WINDOW};
use std::time::{Duration, Instant};

/// The time a test's app in front gets to pick up the dictation.
const WINDOW: Duration = Duration::from_millis(800);

/// Pastes `text` and sends its keys without fail, with `window` for
/// the pickup and "Paste Delay (After)" at `delay_after_ms`.
fn paste_whose_keys_go_out(host: &Host, text: &str, delay_after_ms: u64, window: Duration) {
    paste_via_clipboard_with(
        text,
        host,
        &PasteMethod::CtrlV,
        0,
        delay_after_ms,
        window,
        |_| Ok(()),
    )
    .unwrap();
}

/// What the clipboard holds once no restore is pending any more
/// (at most 5 s).
fn settled(fake: &FakeHost) -> Clip {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !fake.pending.is_idle() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(fake.pending.is_idle(), "a restore is still pending");
    fake.clip()
}

// Under load (TextEdit, a load of 70, 2026-12-05) the app in front
// got to the paste keys after the old content was back, and pasted
// that instead of the dictation.
#[test]
fn the_old_clipboard_stays_away_until_the_app_in_front_could_pick_up_the_dictation() {
    let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
    paste_whose_keys_go_out(&host, "Hallo Welt", 60, WINDOW);
    // The app in front picks the dictation up late, within the window.
    std::thread::sleep(WINDOW / 4);
    assert_eq!(fake.clip(), Clip::Text("Hallo Welt".into()));
    assert_eq!(settled(&fake), Clip::Text("vorher".into()));
}

// Waiting longer must not hold up the dictation: the keys of the
// end shortcut and the next dictation follow at once.
#[test]
fn the_paste_returns_once_its_keys_are_out() {
    let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
    let started = Instant::now();
    paste_whose_keys_go_out(&host, "Hallo Welt", 1000, WINDOW);
    let took = started.elapsed();
    assert!(took < Duration::from_millis(500), "the paste took {took:?}");
    assert_eq!(settled(&fake), Clip::Text("vorher".into()));
}

#[test]
fn what_the_user_copies_meanwhile_stays_on_the_clipboard() {
    let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    fake.copy(Clip::Text("neu kopiert".into()));
    assert_eq!(settled(&fake), Clip::Text("neu kopiert".into()));
}

#[test]
fn a_second_dictation_within_the_window_brings_back_the_user_s_clipboard() {
    let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    paste_whose_keys_go_out(&host, "Zweites Diktat", 0, WINDOW);
    assert_eq!(settled(&fake), Clip::Text("vorher".into()));
}

// The restore of a text is noted as the restore it is: the copy it
// puts back is the user's, the program's that copied it.
#[test]
fn after_a_dictation_the_copy_put_back_is_another_programs() {
    use crate::clipboard_copy::own_changes::Since;
    use crate::platform_host::PlatformHost;
    let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
    let own = &fake.pending.own;
    let mark = own.ask(|| fake.clipboard_change_count());
    fake.copy(Clip::Text("kopiert".into()));
    own.follow(mark);
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    assert_eq!(settled(&fake), Clip::Text("kopiert".into()));
    assert_eq!(
        own.since_followed(fake.clipboard_change_count()),
        Since::Others
    );
    own.done();
}

// The selection's way out through the clipboard follows whose
// content is there: the user's copy, put back after two pastes in
// a row, is still the user's.
#[test]
fn after_two_dictations_within_the_window_the_copy_put_back_is_another_programs() {
    use crate::clipboard_copy::own_changes::Since;
    use crate::platform_host::PlatformHost;
    let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
    let own = &fake.pending.own;
    let mark = own.ask(|| fake.clipboard_change_count());
    fake.copy(Clip::Text("kopiert".into()));
    own.follow(mark);
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    paste_whose_keys_go_out(&host, "Zweites Diktat", 0, WINDOW);
    assert_eq!(settled(&fake), Clip::Text("kopiert".into()));
    assert_eq!(
        own.since_followed(fake.clipboard_change_count()),
        Since::Others
    );
    own.done();
}

#[test]
fn an_empty_clipboard_is_empty_again_once_the_window_is_over() {
    let (fake, host) = host_holding(Clip::Empty, true);
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    assert_eq!(settled(&fake), Clip::Empty);
}

// GNOME's Wayland counts no changes: a later restore couldn't tell whether the
// user copied something since, so it stays as it was.
#[test]
fn without_a_change_count_the_clipboard_is_back_when_the_paste_returns() {
    let (fake, host) = FakeHost {
        clipboard: Mutex::new(Clip::Text("vorher".into())),
        counts_changes: false,
        ..FakeHost::with_settings(&get_default_settings())
    }
    .host();
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
    assert_eq!(fake.clip(), Clip::Text("vorher".into()));
    assert!(fake.pending.is_idle());
}

#[test]
fn keys_that_failed_bring_the_clipboard_back_at_once() {
    let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
    let result = paste_via_clipboard_with(
        "Hallo Welt",
        &host,
        &PasteMethod::CtrlV,
        0,
        0,
        WINDOW,
        |_| Err("no keys".into()),
    );
    assert_eq!(result, Err("no keys".to_string()));
    assert_eq!(fake.clip(), Clip::Text("vorher".into()));
    assert!(fake.pending.is_idle());
}

// When DanyWhere quits.
#[test]
fn a_pending_restore_can_be_brought_forward() {
    let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
    paste_whose_keys_go_out(&host, "Hallo Welt", 0, Duration::from_secs(30));
    settle_now(&*host);
    assert_eq!(fake.clip(), Clip::Text("vorher".into()));
    assert!(fake.pending.is_idle());
}

#[test]
fn the_window_is_never_shorter_than_the_paste_delay_after_and_a_second_at_least() {
    assert!(PICKUP_WINDOW >= Duration::from_secs(1));
    let ms = Duration::from_millis;
    assert_eq!(wait_after_keys(ms(60), PICKUP_WINDOW), PICKUP_WINDOW);
    assert_eq!(wait_after_keys(ms(2500), PICKUP_WINDOW), ms(2500));
}

#[test]
fn key_presses_need_the_shared_enigo() {
    // No shortcuts, and the window the text went into still in
    // front, so the key goes straight to Enigo.
    let (_, host, _) = host_in_front_of(&get_default_settings(), "chat");
    assert_eq!(
        press_keys(&host, Vec::new(), chat(), After::Text, &|_| {}),
        Ok(())
    );
    assert_eq!(
        press_keys(&host, vec![AppendKey::Enter], chat(), After::Text, &|_| {}),
        Err("1 key not sent: Enigo state not initialized".to_string())
    );
}

/// The notice of one that wasn't sent says that the text is in only
/// where it is.
#[test]
fn a_key_that_isnt_sent_is_told_without_a_text_where_none_went_in() {
    use danywhere_core::notices::NoticeCode::{KeyNotSent, KeyNotSentWithoutText};
    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::CtrlV;
    let (_, host, _) = host_in_front_of(&settings, "chat");
    let own = host.own_keys().unwrap();
    for (after, code) in [
        (After::Text, KeyNotSent),
        (After::Nothing, KeyNotSentWithoutText),
        (After::Text, KeyNotSent),
    ] {
        let pressed = press_keys(&host, vec![AppendKey::Enter], chat(), after, &|_| {});
        assert!(pressed.is_err());
        assert_eq!(own.code_not_sent(), code, "{after:?}, by itself");
    }
    danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
        let append = |after| {
            super::super::paste_append_with_values(
                host.clone(),
                None,
                "{Tab}",
                chat(),
                after,
                &|_| {},
            )
        };
        assert_eq!(append(After::Nothing), Ok(PasteOutcome::Pasted));
        assert_eq!(
            own.code_not_sent(),
            KeyNotSentWithoutText,
            "before the text"
        );
        assert_eq!(append(After::Text), Ok(PasteOutcome::Pasted));
        assert_eq!(own.code_not_sent(), KeyNotSent, "after it");
    });
}

#[test]
fn keys_appended_alone_that_arent_sent_leave_the_paste_done_and_are_told() {
    // The text went in before; only the end shortcut's Enter is left,
    // and it can't go out (no Enigo). That isn't a failed paste.
    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::CtrlV;
    let (fake, host, _) = host_in_front_of(&settings, "chat");
    let pasted = danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
        super::super::paste_append_with_values(
            host.clone(),
            None,
            "{Enter}",
            chat(),
            After::Text,
            &|_| {},
        )
    });
    assert_eq!(pasted, Ok(PasteOutcome::Pasted));
    assert_eq!(
        *fake.keys_told.lock().unwrap(),
        vec![Err(danywhere_core::own_keys::Unsent {
            keys: vec![AppendKey::Enter],
            why: danywhere_core::own_keys::Why::Failed("Enigo state not initialized".into())
        })]
    );
}

/// A host without shortcuts whose window in front is `front`
/// each time it is asked, with every answer written down.
fn host_in_front_of(
    settings: &danywhere_core::settings::AppSettings,
    front: &'static str,
) -> (Arc<FakeHost>, Host, Arc<Mutex<Vec<String>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let noted = asked.clone();
    let mut settings = settings.clone();
    settings.keyboard_implementation = danywhere_core::settings::KeyboardImplementation::None;
    let fake = FakeHost::with_settings(&settings);
    *fake.front.lock().unwrap() = Some(Box::new(move || {
        noted.lock().unwrap().push(front.to_string());
        Some(danywhere_core::own_keys::FrontWindow::named(front))
    }));
    let (fake, host) = fake.host();
    (fake, host, asked)
}

fn chat() -> Option<danywhere_core::own_keys::FrontWindow> {
    Some(danywhere_core::own_keys::FrontWindow::named("chat"))
}

const WINDOW_CHANGED: &str = "1 key not sent: another window came to the front meanwhile";

#[test]
fn after_the_input_method_a_key_goes_only_into_the_window_the_text_went_into() {
    // The input method waited for its answer: the person switched
    // to the mail meanwhile.
    let (_, host, asked) = host_in_front_of(&get_default_settings(), "mail");
    assert_eq!(
        press_keys(&host, vec![AppendKey::Enter], chat(), After::Text, &|_| {}),
        Err(WINDOW_CHANGED.to_string())
    );
    assert_eq!(*asked.lock().unwrap(), ["mail"]);
}

#[test]
fn after_the_typed_keys_a_key_goes_only_into_the_window_the_text_went_into() {
    // "Forward Typed Keys": the text and the keys typed meanwhile
    // went in since the place was taken.
    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::CtrlV;
    let (fake, host, _) = host_in_front_of(&settings, "mail");
    let pasted = danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
        super::super::paste_append_with_values(
            host.clone(),
            None,
            "{Enter}",
            chat(),
            After::Text,
            &|_| {},
        )
    });
    assert_eq!(pasted, Ok(PasteOutcome::Pasted));
    assert_eq!(
        *fake.keys_told.lock().unwrap(),
        vec![Err(danywhere_core::own_keys::Unsent {
            keys: vec![AppendKey::Enter],
            why: danywhere_core::own_keys::Why::WindowChanged
        })]
    );
}

#[test]
fn after_the_input_method_the_same_window_gets_the_key() {
    // Same window: past the look at it, on to the key, which the
    // fake host's missing Enigo refuses.
    let (_, host, asked) = host_in_front_of(&get_default_settings(), "chat");
    assert_eq!(
        press_keys(&host, vec![AppendKey::Enter], chat(), After::Text, &|_| {}),
        Err("1 key not sent: Enigo state not initialized".to_string())
    );
    assert_eq!(*asked.lock().unwrap(), ["chat"]);
}

/// The place a paste's keys go to is taken before the text goes in:
/// the script that pastes marks a file, and the host's window in
/// front says whether the mark was there when it was asked.
#[cfg(unix)]
#[test]
fn the_place_is_taken_before_the_paste() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let mark = dir.path().join("pasted");
    let script = dir.path().join("paste.sh");
    danywhere_core::test_program::write(
        &script,
        &format!("#!/bin/sh\ntouch '{}'\n", mark.display()),
    );
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::ExternalScript;
    settings.external_script_path = Some(script.display().to_string());
    settings.keyboard_implementation = danywhere_core::settings::KeyboardImplementation::None;
    let fake = FakeHost::with_settings(&settings);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (noted, seen) = (asked.clone(), mark.clone());
    *fake.front.lock().unwrap() = Some(Box::new(move || {
        let when = if seen.exists() { "after" } else { "before" };
        noted.lock().unwrap().push(when);
        Some(danywhere_core::own_keys::FrontWindow::named("chat"))
    }));
    let (_, host) = fake.host();
    let pasted = danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
        paste_with_values("Hallo".into(), host.clone(), None, "{Enter}", &|_| {})
    });
    assert_eq!(pasted, Ok(PasteOutcome::Pasted));
    assert!(mark.exists(), "the script ran");
    // Taken before the script, and looked at again after it: the
    // script's time was a pause (see below).
    assert_eq!(*asked.lock().unwrap(), ["before", "after"]);
}

/// Pastes "Hallo" with `{Enter}` through a script of the person's
/// own that marks a file, with `before` in front until the mark is
/// there and `after` from then on (`None`: the system names no
/// window), and gives what the host was told of the key.
#[cfg(unix)]
fn enter_after_a_script(
    before: Option<&'static str>,
    after: Option<&'static str>,
) -> Vec<Result<(), danywhere_core::own_keys::Unsent>> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let mark = dir.path().join("pasted");
    let script = dir.path().join("paste.sh");
    danywhere_core::test_program::write(
        &script,
        &format!("#!/bin/sh\ntouch '{}'\n", mark.display()),
    );
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::ExternalScript;
    settings.external_script_path = Some(script.display().to_string());
    settings.keyboard_implementation = danywhere_core::settings::KeyboardImplementation::None;
    let fake = FakeHost::with_settings(&settings);
    let seen = mark.clone();
    *fake.front.lock().unwrap() = Some(Box::new(move || {
        let front = if seen.exists() { after } else { before };
        front.map(danywhere_core::own_keys::FrontWindow::named)
    }));
    let (fake, host) = fake.host();
    let pasted = danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
        paste_with_values("Hallo".into(), host.clone(), None, "{Enter}", &|_| {})
    });
    assert_eq!(pasted, Ok(PasteOutcome::Pasted));
    assert!(mark.exists(), "the script ran");
    let told = fake.keys_told.lock().unwrap().clone();
    told
}

/// The fake host has no Enigo: a key that got past the look at the
/// window fails there.
#[cfg(unix)]
fn reached_enigo() -> Vec<Result<(), danywhere_core::own_keys::Unsent>> {
    vec![Err(danywhere_core::own_keys::Unsent {
        keys: vec![AppendKey::Enter],
        why: danywhere_core::own_keys::Why::Failed("Enigo state not initialized".into()),
    })]
}

#[cfg(unix)]
#[test]
fn after_an_own_script_a_key_goes_only_into_the_window_the_text_went_into() {
    // The person switched to the mail while their script pasted.
    assert_eq!(
        enter_after_a_script(Some("chat"), Some("mail")),
        vec![Err(danywhere_core::own_keys::Unsent {
            keys: vec![AppendKey::Enter],
            why: danywhere_core::own_keys::Why::WindowChanged
        })]
    );
}

#[cfg(unix)]
#[test]
fn after_an_own_script_the_same_window_gets_the_key() {
    assert_eq!(
        enter_after_a_script(Some("chat"), Some("chat")),
        reached_enigo()
    );
}

#[cfg(unix)]
#[test]
fn after_an_own_script_a_system_that_names_no_window_gets_the_key_as_before() {
    // Wayland names no window in front: the key goes out at once
    // after the script, as before, rather than never.
    assert_eq!(enter_after_a_script(None, None), reached_enigo());
}

#[test]
fn a_key_whose_shortcuts_cant_step_aside_is_not_pressed() {
    // Tauri's shortcuts and a host that can't take them off: the
    // key never reaches Enigo.
    let mut settings = get_default_settings();
    settings.keyboard_implementation = danywhere_core::settings::KeyboardImplementation::Tauri;
    let (_, host) = FakeHost::with_settings(&settings).host();
    assert_eq!(
        press_keys(&host, vec![AppendKey::Enter], None, After::Text, &|_| {}),
        Err("1 key not sent: the shortcuts on it couldn't step aside \
             (no shortcuts to step aside)"
            .to_string())
    );
}
