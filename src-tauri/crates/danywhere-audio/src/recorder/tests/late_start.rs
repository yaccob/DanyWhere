//! DanyWhere: the window behind the flaky
//! `a_microphone_that_fails_while_recording_keeps_the_audio_before_it_and_opens_again`
//! (red on Linux CI now and then with `left: Some([])`, 2026-12-01/02).
//!
//! handy-recorder applies a start on its delivery thread, after `start` has
//! returned. A failure recorded before that ends the recording at once
//! (`Processor::begin`: "a failure that raced `start`"), and the audio
//! queued for it is drained as idle audio: the recording comes back empty.
//! These tests hold the delivery thread at the first thing it does for a
//! start, its log line "start processed …", so the order is fixed instead of
//! left to the scheduler.
//!
//! Ignored: the hold is a process-wide logger, which would also hold the
//! recorders of tests running beside them. Run them on their own:
//! `cargo test -p danywhere-audio --lib late_start -- --ignored --test-threads=1`

use super::*;
use log::{LevelFilter, Log, Metadata, Record};
use std::sync::{Condvar, Once};

/// The name handy-recorder gives the thread that runs the sink.
const DELIVERY_THREAD: &str = "handy-recorder-delivery";
/// What that thread logs first when it applies a start.
const START_LINE: &str = "start processed";

/// A logger that holds the next start a delivery thread applies, once armed.
struct StartHold {
    state: Mutex<HoldState>,
    changed: Condvar,
}

struct HoldState {
    armed: bool,
    released: bool,
    /// Starts held since the hold was armed.
    held: u32,
    /// How long a start is held at most.
    limit: Duration,
}

static HOLD: StartHold = StartHold {
    state: Mutex::new(HoldState {
        armed: false,
        released: false,
        held: 0,
        limit: Duration::ZERO,
    }),
    changed: Condvar::new(),
};

impl Log for StartHold {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.target().starts_with("handy_recorder")
    }

    fn log(&self, record: &Record) {
        if std::thread::current().name() != Some(DELIVERY_THREAD)
            || !self.enabled(record.metadata())
            || !record.args().to_string().starts_with(START_LINE)
        {
            return;
        }
        let mut state = self.state.lock().unwrap();
        if !state.armed {
            return;
        }
        state.armed = false;
        state.held += 1;
        let limit = state.limit;
        let _ = self
            .changed
            .wait_timeout_while(state, limit, |state| !state.released)
            .unwrap();
    }

    fn flush(&self) {}
}

/// Holds the next start a delivery thread applies until [`release_start`],
/// or for `limit` at most.
fn hold_next_start(limit: Duration) {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&HOLD).expect("no other logger in this test binary");
        log::set_max_level(LevelFilter::Debug);
    });
    *HOLD.state.lock().unwrap() = HoldState {
        armed: true,
        released: false,
        held: 0,
        limit,
    };
}

fn release_start() {
    HOLD.state.lock().unwrap().released = true;
    HOLD.changed.notify_all();
}

fn starts_held() -> u32 {
    HOLD.state.lock().unwrap().held
}

/// What the flaky test did until 2026-12-02: the failure right after the
/// audio, without waiting for the recording to take it. With the start held
/// until the failure is recorded, the recording comes back empty every time
/// (on CI: whenever the delivery thread was slower than the device thread).
#[test]
#[ignore = "holds handy-recorder's delivery thread through a process-wide logger; run on its own"]
fn a_failure_before_the_start_is_applied_leaves_the_recording_empty() {
    let (microphones, _, usb) = built_in_and_usb();
    let rm = always_on_usb(&microphones);
    hold_next_start(Duration::from_secs(5));
    start(&rm);
    fake_microphone::play(&usb, &fake_microphone::speech(24_000));
    assert!(usb.report_error(FakeError::DeviceNotAvailable));
    wait_until("the failed stream is released", || !usb.is_streaming());
    release_start();
    assert_eq!(
        fake_microphone::stop(&rm, &usb, "transcribe"),
        Some(Vec::new())
    );
    assert_eq!(starts_held(), 1, "the start was held");
}

/// `fail_while_recording` waits for the recording's first audio before the
/// failure, so a start applied late only makes it wait longer.
#[test]
#[ignore = "holds handy-recorder's delivery thread through a process-wide logger; run on its own"]
fn the_audio_before_a_failure_is_kept_when_the_start_is_applied_late() {
    let (microphones, _, usb) = built_in_and_usb();
    let rm = always_on_usb(&microphones);
    // Released by its limit only: the start is applied 200 ms late.
    hold_next_start(Duration::from_millis(200));
    assert_eq!(
        fail_while_recording(&rm, &usb),
        Some(fake_microphone::speech(24_000))
    );
    assert_eq!(starts_held(), 1, "the start was held");
}
