use super::*;
use crate::platform_host::testing::{Clip, FakeHost};
use danywhere_core::settings::get_default_settings;
use std::sync::{mpsc, Arc};

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A restore's waits, short for a test.
const WAITS: Waits = Waits {
    at_least: Duration::from_millis(50),
    beyond: Duration::from_millis(100),
};

/// A host whose clipboard holds the dictation, with its change count.
fn with_dictation() -> (Arc<FakeHost>, Host, i64) {
    let (fake, host) = FakeHost {
        clipboard: Mutex::new(Clip::Text("Hallo Welt".into())),
        ..FakeHost::with_settings(&get_default_settings())
    }
    .host();
    let count = host.clipboard_change_count().expect("counts changes");
    (fake, host, count)
}

/// Takes `lock`'s turn on a thread of its own, saying it may take 100 ms,
/// runs `then` with it and holds it `holds` after that.
fn held(
    lock: &'static PasteLock,
    holds: Duration,
    then: impl FnOnce() + Send + 'static,
) -> std::thread::JoinHandle<()> {
    let (taken, is_taken) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let _turn = lock.take(ms(100), WAITS, &|_| {}).unwrap();
        then();
        taken.send(()).unwrap();
        std::thread::sleep(holds);
    });
    is_taken.recv().unwrap();
    thread
}

fn until_idle(fake: &FakeHost, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    while !fake.pending.is_idle() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(ms(5));
    }
    true
}

// A holder of the pastes' turn that hangs (a typing tool far past its
// limit) keeps the restore waiting no longer than a paste would wait for
// it: then the person's clipboard comes back all the same, since the
// change count says the dictation is still what the clipboard holds.
#[test]
fn a_restore_behind_a_holder_that_hangs_puts_back_after_its_wait() {
    static LOCK: PasteLock = PasteLock::new();
    let (fake, host, count) = with_dictation();
    let holder = held(&LOCK, ms(2500), || {});
    let scheduled = schedule_with(
        &host,
        SavedClipboard::Text("vorher".into()),
        Some(count),
        ms(10),
        &LOCK,
        WAITS,
    );
    assert!(scheduled.is_ok());
    assert!(
        until_idle(&fake, ms(1500)),
        "the restore still waits behind a holder 1.5 s past its limit"
    );
    assert_eq!(fake.clip(), Clip::Text("vorher".into()));
    holder.join().unwrap();
}

// A later paste takes the earlier one's restore over while it waits for the
// turn (`take_saved`, the dictation written as `OwnWrite::PastedOver`) and
// then hangs: the earlier restore gives up its wait, finds the restore
// taken over and puts nothing back over the later dictation.
#[test]
fn a_restore_taken_over_by_a_paste_that_hangs_puts_nothing_back() {
    static LOCK: PasteLock = PasteLock::new();
    let (fake, host, count) = with_dictation();
    let scheduled = schedule_with(
        &host,
        SavedClipboard::Text("vorher".into()),
        Some(count),
        ms(100),
        &LOCK,
        WAITS,
    );
    assert!(scheduled.is_ok());
    let paster = host.clone();
    let holder = held(&LOCK, ms(1500), move || {
        let saved = take_saved(&*paster);
        assert!(saved.taken_over, "the earlier restore is taken over");
        assert_eq!(saved.clipboard, SavedClipboard::Text("vorher".into()));
        paster.clipboard_write_text("Zweiter").unwrap();
    });
    // The earlier restore was due after 100 ms and gave up its wait
    // 150 ms after the holder's 100 ms.
    std::thread::sleep(ms(900));
    assert_eq!(fake.clip(), Clip::Text("Zweiter".into()));
    assert!(
        !fake
            .clipboard_writes
            .lock()
            .unwrap()
            .contains(&Clip::Text("vorher".into())),
        "nothing came back over the later dictation"
    );
    holder.join().unwrap();
    assert_eq!(fake.clip(), Clip::Text("Zweiter".into()));
}
