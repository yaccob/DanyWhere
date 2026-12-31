//! A text that is ready while the person holds a shortcut's key which has the
//! whole keyboard (`own_keys::held_down`), on every system: which key that is
//! the host says here. The fake host has no Enigo, so a paste gets as far as
//! its keys and fails there; at a real X server they arrive
//! (`shortcut::tauri_impl::tests::on_x11::pasting` in the app).

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use danywhere_core::append_text::AppendKey;
use danywhere_core::insertion::{InsertError, PasteOutcome};
use danywhere_core::own_keys::{After, FrontWindow};
use danywhere_core::settings::{get_default_settings, KeyboardImplementation, PasteMethod};

use super::*;
use crate::platform_host::testing::{Clip, FakeHost};

/// Far longer than a paste takes to its next step.
const A_WHILE: Duration = Duration::from_millis(300);

fn before() -> Clip {
    Clip::Text("before".into())
}

/// A host whose clipboard holds [`before`], with the person's key down.
fn held_host(paste_delay_ms: u64) -> (Arc<FakeHost>, Host) {
    let mut settings = get_default_settings();
    settings.keyboard_implementation = KeyboardImplementation::Tauri;
    settings.paste_method = PasteMethod::CtrlV;
    settings.paste_delay_ms = paste_delay_ms;
    settings.paste_delay_after_ms = 0;
    let fake = FakeHost::with_settings(&settings);
    *fake.clipboard.lock().unwrap() = before();
    fake.person_holds.store(true, Ordering::SeqCst);
    fake.host()
}

fn pastes(host: &Host, text: &str) -> JoinHandle<Result<PasteOutcome, InsertError>> {
    let (host, text) = (host.clone(), text.to_string());
    std::thread::spawn(move || paste_with_values(text, host, None, "", &|_| {}))
}

fn until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "{what}: never within 10 s");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Until something of `fake`'s waits for the person's key, and a while on.
fn waits(fake: &FakeHost) {
    let asked = || fake.holds_asked.load(Ordering::SeqCst);
    let before = asked();
    until("a look at the person's key", || asked() >= before + 2);
    std::thread::sleep(A_WHILE);
}

/// What the clipboard was given so far.
fn written(fake: &FakeHost) -> Vec<Clip> {
    fake.clipboard_writes.lock().unwrap().clone()
}

/// The paste got to its keys, which the fake host hasn't.
fn at_its_keys() -> Result<PasteOutcome, InsertError> {
    Err("Enigo state not initialized".into())
}

#[test]
fn a_text_touches_nothing_until_the_persons_key_is_up() {
    let (fake, host) = held_host(0);
    let pasting = pastes(&host, "Hallo");
    waits(&fake);
    assert_eq!(written(&fake), [], "the clipboard is the person's");
    assert!(!pasting.is_finished());
    fake.person_holds.store(false, Ordering::SeqCst);
    assert_eq!(pasting.join().unwrap(), at_its_keys());
    assert_eq!(written(&fake), [Clip::Text("Hallo".into()), before()]);
}

/// The person holds the key for the next dictation: they copy something, a
/// second text gets ready, and both go in, in their order.
#[test]
fn while_a_text_waits_the_person_copies_and_the_next_text_stays_behind_it() {
    let (fake, host) = held_host(0);
    let first = pastes(&host, "one");
    waits(&fake);
    let second = pastes(&host, "two");
    until("the second in line", || paste_lock().waiting() >= 1);
    crate::clipboard_copy::copy_now(&host, "copied").unwrap();
    assert_eq!(fake.clip(), Clip::Text("copied".into()));
    fake.person_holds.store(false, Ordering::SeqCst);
    assert_eq!(first.join().unwrap(), at_its_keys());
    assert_eq!(second.join().unwrap(), at_its_keys());
    let copied = || Clip::Text("copied".into());
    let text = |text: &str| Clip::Text(text.into());
    assert_eq!(
        written(&fake),
        [copied(), text("one"), copied(), text("two"), copied()]
    );
}

/// A key that goes down in the delay between the clipboard and the paste's
/// keys: the clipboard is the person's again while the text waits, and the
/// text goes in once.
#[test]
fn a_key_that_goes_down_before_the_pastes_keys_sends_the_text_back_to_its_wait() {
    let (fake, host) = held_host(300);
    fake.person_holds.store(false, Ordering::SeqCst);
    let pasting = pastes(&host, "Hallo");
    until("the text on the clipboard", || !written(&fake).is_empty());
    fake.person_holds.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(300));
    waits(&fake);
    let text = || Clip::Text("Hallo".into());
    assert_eq!(written(&fake), [text(), before()], "back at once");
    assert!(!pasting.is_finished());
    fake.person_holds.store(false, Ordering::SeqCst);
    assert_eq!(pasting.join().unwrap(), at_its_keys());
    assert_eq!(written(&fake), [text(), before(), text(), before()]);
}

/// An Enter of a workflow's, on its way into the chat.
fn presses_enter(host: &Host) -> JoinHandle<Result<(), String>> {
    let host = host.clone();
    let chat = Some(FrontWindow::named("chat"));
    std::thread::spawn(move || {
        press_keys(&host, vec![AppendKey::Enter], chat, After::Text, &|_| {})
    })
}

/// A key of a workflow's waits as the text does, out of the pastes' turn.
#[test]
fn a_key_of_ours_that_waits_holds_up_nobody_either() {
    let (fake, host) = held_host(0);
    let pressing = presses_enter(&host);
    waits(&fake);
    assert!(!pressing.is_finished());
    let copy = paste_lock().take_plain_within(Waits {
        at_least: Duration::from_secs(2),
        beyond: Duration::ZERO,
    });
    assert!(copy.is_some(), "a copy goes on");
    drop(copy);
    fake.person_holds.store(false, Ordering::SeqCst);
    // Past the wait, on its way out.
    let stay = "1 key not sent: the shortcuts on it couldn't step aside \
                (no shortcuts to step aside)";
    assert_eq!(pressing.join().unwrap(), Err(stay.to_string()));
}

/// "Copy to Clipboard" is on, and the key after the text waits for the
/// person's: what they copy meanwhile stays, not the dictation.
#[cfg(unix)]
#[test]
fn what_the_person_copies_while_a_key_after_the_text_waits_stays() {
    use danywhere_core::settings::ClipboardHandling;
    let mut settings = get_default_settings();
    settings.keyboard_implementation = KeyboardImplementation::Tauri;
    settings.paste_method = PasteMethod::ExternalScript;
    settings.external_script_path = Some("true".into());
    settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
    for copies in [false, true] {
        let (fake, host) = FakeHost::with_settings(&settings).host();
        // Down right before the text goes in, once it waited for nothing.
        let mut goes_down = Some(fake.clone());
        *fake.front.lock().unwrap() = Some(Box::new(move || {
            if let Some(fake) = goes_down.take() {
                fake.person_holds.store(true, Ordering::SeqCst);
            }
            Some(FrontWindow::named("chat"))
        }));
        let script = host.clone();
        let pasting = std::thread::spawn(move || {
            danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
                paste_with_values("Hallo".into(), script, None, "{Enter}", &|_| {})
            })
        });
        waits(&fake);
        if copies {
            crate::clipboard_copy::copy_now(&host, "copied").unwrap();
        }
        fake.person_holds.store(false, Ordering::SeqCst);
        assert_eq!(pasting.join().unwrap(), Ok(PasteOutcome::Pasted));
        let stays = if copies { "copied" } else { "Hallo" };
        assert_eq!(fake.clip(), Clip::Text(stays.into()));
    }
}
