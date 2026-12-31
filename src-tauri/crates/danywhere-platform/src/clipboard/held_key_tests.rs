//! A text that is ready while the person holds a shortcut's key which has the
//! whole keyboard (`own_keys::held_down`), on every system: which key that is
//! the host says here. The fake host has no Enigo, so a paste gets as far as
//! its keys and fails there; at a real X server they arrive
//! (`shortcut::tauri_impl::tests::on_x11::pasting` in the app).

use std::sync::atomic::{AtomicBool, Ordering};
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

/// The person holds the key for the next dictation and copies something
/// meanwhile: at once, and it is what the paste puts back.
#[test]
fn while_a_text_waits_the_person_can_copy() {
    let (fake, host) = held_host(0);
    let pasting = pastes(&host, "Hallo");
    waits(&fake);
    let turn = paste_lock().take_plain_within(Waits {
        at_least: Duration::from_secs(2),
        beyond: Duration::ZERO,
    });
    assert!(turn.is_some(), "the text waits out of its turn");
    drop(turn);
    crate::clipboard_copy::copy_now(&host, "copied").unwrap();
    assert_eq!(fake.clip(), Clip::Text("copied".into()));
    fake.person_holds.store(false, Ordering::SeqCst);
    assert_eq!(pasting.join().unwrap(), at_its_keys());
    let text = |text: &str| Clip::Text(text.into());
    assert_eq!(
        written(&fake),
        [text("copied"), text("Hallo"), text("copied")]
    );
}

/// An earlier paste holds the turn, and past its word, as the key goes down:
/// the text doesn't give up on it while the person holds the key.
#[test]
fn a_text_that_waits_for_the_key_doesnt_wait_for_its_turn_yet() {
    let (fake, host) = held_host(0);
    let earlier = paste_lock().take_plain();
    let pasting = pastes(&host, "Hallo");
    waits(&fake);
    drop(earlier);
    fake.person_holds.store(false, Ordering::SeqCst);
    assert_eq!(pasting.join().unwrap(), at_its_keys());
}

/// A text that is only copied sends nothing a key could take.
#[test]
fn a_text_that_isnt_inserted_waits_for_no_key() {
    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::None;
    let (fake, host) = FakeHost::with_settings(&settings).host();
    fake.person_holds.store(true, Ordering::SeqCst);
    assert_eq!(
        pastes(&host, "Hallo").join().unwrap(),
        Ok(PasteOutcome::Pasted)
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
fn presses_enter(
    host: &Host,
    caller: impl PasteCaller + Send + 'static,
) -> JoinHandle<Result<(), String>> {
    let host = host.clone();
    let chat = Some(FrontWindow::named("chat"));
    std::thread::spawn(move || {
        press_keys(&host, vec![AppendKey::Enter], chat, After::Text, &caller)
    })
}

/// A key of a workflow's waits as the text does.
#[test]
fn a_key_of_ours_waits_too() {
    let (fake, host) = held_host(0);
    let pressing = presses_enter(&host, |_| {});
    waits(&fake);
    assert!(!pressing.is_finished());
    fake.person_holds.store(false, Ordering::SeqCst);
    // Past the wait, on its way out.
    let stay = "1 key not sent: the shortcuts on it couldn't step aside \
                (no shortcuts to step aside)";
    assert_eq!(pressing.join().unwrap(), Err(stay.to_string()));
}

/// One whose dictation can be cancelled, by its flag.
struct Cancellable(Arc<AtomicBool>);

impl PasteCaller for Cancellable {
    fn waits(&self, _limit: Duration) {}
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[test]
fn a_dictation_cancelled_while_its_text_waits_puts_nothing_in() {
    for up_first in [false, true] {
        let (fake, host) = held_host(0);
        let cancelled = Arc::new(AtomicBool::new(false));
        let pasting = std::thread::spawn({
            let caller = Cancellable(cancelled.clone());
            let host = host.clone();
            move || paste_with_values("Hallo".into(), host, None, "", &caller)
        });
        waits(&fake);
        cancelled.store(true, Ordering::SeqCst);
        if up_first {
            fake.person_holds.store(false, Ordering::SeqCst);
        }
        assert_eq!(pasting.join().unwrap(), Ok(PasteOutcome::Cancelled));
        assert_eq!(written(&fake), []);
        fake.person_holds.store(false, Ordering::SeqCst);
        // Its turn is the next one's.
        assert_eq!(pastes(&host, "Welt").join().unwrap(), at_its_keys());
    }
}

/// Of a cancel that comes while no key is held the paste knows nothing, as
/// before.
#[test]
fn a_text_that_waits_for_nothing_isnt_asked_whether_it_was_cancelled() {
    let (fake, host) = held_host(0);
    fake.person_holds.store(false, Ordering::SeqCst);
    let caller = Cancellable(Arc::new(AtomicBool::new(true)));
    let pasted = paste_with_values("Hallo".into(), host, None, "", &caller);
    assert_eq!(pasted, at_its_keys());
}

#[test]
fn a_key_of_a_dictation_cancelled_while_it_waits_goes_nowhere() {
    let (fake, host) = held_host(0);
    let cancelled = Arc::new(AtomicBool::new(false));
    let pressing = presses_enter(&host, Cancellable(cancelled.clone()));
    waits(&fake);
    cancelled.store(true, Ordering::SeqCst);
    let why = "1 key not sent: the dictation was cancelled";
    assert_eq!(pressing.join().unwrap(), Err(why.to_string()));
}

/// The same key before the text: its paste says so, so that the text after it
/// stays out, too.
#[test]
fn an_append_of_keys_alone_says_that_it_was_cancelled() {
    let (fake, host) = held_host(0);
    let cancelled = Arc::new(AtomicBool::new(false));
    let caller = Cancellable(cancelled.clone());
    let chat = Some(FrontWindow::named("chat"));
    let appending = std::thread::spawn(move || {
        danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
            paste_append_with_values(host, None, "{Tab}", chat, After::Nothing, &caller)
        })
    });
    waits(&fake);
    cancelled.store(true, Ordering::SeqCst);
    assert_eq!(appending.join().unwrap(), Ok(PasteOutcome::Cancelled));
}
