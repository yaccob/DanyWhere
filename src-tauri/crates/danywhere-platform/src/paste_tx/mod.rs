//! Receipt-sequenced clipboard paste ("reliable paste", debug-gated).
//!
//! The legacy clipboard paste (`clipboard::paste_via_clipboard`) restores the
//! previous clipboard after a fixed delay. The paste keystroke is only
//! *enqueued* at that point — the target application reads the clipboard
//! whenever its event loop gets to it, so any fixed delay can lose the race
//! and the user gets their old clipboard pasted back (#502).
//!
//! This module instead publishes the transcript as a *lazy promise* and waits
//! for the operating system to tell us that a consumer actually read the
//! clipboard — a "receipt" — before restoring:
//!
//! - Windows: delayed rendering (`SetClipboardData(CF_UNICODETEXT, NULL)`),
//!   the owner window receives `WM_RENDERFORMAT` on read.
//! - macOS: `declareTypes:owner:` with an owner object, the pasteboard calls
//!   `pasteboard:provideDataForType:` on read.
//!
//! Two rules make the receipt trustworthy:
//!
//! 1. Only receipts observed *after* the paste chord was injected count. A
//!    read before that is an eager third party (clipboard manager, antivirus)
//!    reacting to the clipboard change itself.
//! 2. Restoration only happens while we still own the clipboard
//!    (sequence number / changeCount unchanged, no ownership-lost event). If
//!    the user copied something else in the meantime, their action wins.
//!
//! The restore is additionally gated on a short quiet period after the *last*
//! receipt, because some applications read the clipboard several times per
//! paste (Chromium probes, then reads). A bounded timeout caps how long the
//! transcript may occupy the clipboard; the failure mode is always "the
//! transcript stays on the clipboard a bit longer", never "stale content gets
//! pasted".

// The shared transaction state is compiled on all platforms (for the unit
// tests), but only the macOS/Windows platform modules consume all of it.
#![cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]

use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
use windows as platform;

/// How long after the *last* observed read the transcript stays on the
/// clipboard before restoring. Covers applications that read the clipboard
/// several times per paste (e.g. Chromium probe-then-read).
pub const QUIET_PERIOD: Duration = Duration::from_millis(200);

/// Upper bound on how long the transcript may occupy the clipboard before we
/// restore regardless of receipts. Long enough that a realistically loaded
/// target always gets to read first; short enough that a lost keystroke does
/// not strand the transcript on the clipboard for long.
pub const RESTORE_TIMEOUT: Duration = Duration::from_secs(8);

/// When the chord could not be injected at all, no legitimate receipt can
/// arrive, so restore quickly instead of waiting out the full timeout.
pub const FAILED_INJECTION_TIMEOUT: Duration = Duration::from_millis(500);

/// Shared, cross-thread record of one paste transaction.
#[derive(Debug)]
pub struct TxState {
    /// When the transcript was published to the clipboard.
    pub published_at: Instant,
    /// When the paste chord was injected. Only receipts *after* this count as
    /// evidence the target read the transcript — earlier reads are eager third
    /// parties reacting to the clipboard change itself.
    pub injected_at: Option<Instant>,
    /// The chord could not be sent; short-circuit the wait.
    pub injection_failed: bool,
    /// DanyWhere: it couldn't because DanyWhere's own way of pressing keys
    /// broke ([`InsertError::ours`](danywhere_core::insertion::InsertError)).
    pub injection_ours: bool,
    /// Times at which a consumer requested the clipboard data.
    pub receipts: Vec<Instant>,
    /// Someone else took clipboard ownership (user copied elsewhere, ...).
    pub ownership_lost: bool,
    /// A newer paste transaction settled this one early (see flush logic in
    /// the platform modules).
    pub cancelled: bool,
    /// The post-paste Enter (auto-submit) has been sent for this transaction.
    /// (Read on Windows; the macOS path settles via `MacPending::settled`.)
    #[allow(dead_code)]
    pub auto_submit_sent: bool,
    /// First post-injection receipt has been logged.
    pub logged_receipt: bool,
}

impl Default for TxState {
    fn default() -> Self {
        Self::new()
    }
}

impl TxState {
    pub fn new() -> Self {
        Self {
            published_at: Instant::now(),
            injected_at: None,
            injection_failed: false,
            injection_ours: false,
            receipts: Vec::new(),
            ownership_lost: false,
            cancelled: false,
            auto_submit_sent: false,
            logged_receipt: false,
        }
    }

    /// Records a read receipt, logging the first one that counts as evidence.
    pub fn record_receipt(&mut self, at: Instant) {
        self.receipts.push(at);
        if !self.logged_receipt {
            if let Some(injected) = self.injected_at {
                if at >= injected {
                    self.logged_receipt = true;
                    log::info!(
                        "[reliable-paste] clipboard read {}ms after chord",
                        at.duration_since(injected).as_millis()
                    );
                }
            }
        }
    }

    pub fn last_receipt_after_injection(&self) -> Option<Instant> {
        let injected = self.injected_at?;
        self.receipts.iter().copied().rev().find(|t| *t >= injected)
    }

    pub fn any_receipt_after_injection(&self) -> bool {
        self.last_receipt_after_injection().is_some()
    }
}

pub enum WaitDecision {
    KeepWaiting,
    /// Stop waiting; settle the transaction (auto-submit + guarded restore).
    Finish,
}

/// Pure decision: given the current transaction state, keep waiting for the
/// target to read, or finish now. Both platform event loops call this.
pub fn evaluate(state: &TxState, now: Instant) -> WaitDecision {
    if state.ownership_lost || state.cancelled {
        return WaitDecision::Finish;
    }
    if let Some(last) = state.last_receipt_after_injection() {
        if now.duration_since(last) >= QUIET_PERIOD {
            return WaitDecision::Finish;
        }
    }
    let deadline = if state.injection_failed {
        FAILED_INJECTION_TIMEOUT
    } else {
        RESTORE_TIMEOUT
    };
    if now.duration_since(state.published_at) >= deadline {
        return WaitDecision::Finish;
    }
    WaitDecision::KeepWaiting
}

/// Modifier hold for the receipt-sequenced chord, kept at parity with the
/// legacy path (100ms) for the beta: that hold was added in #165 because real
/// users' systems dropped chords released too quickly, and the beta should
/// validate the receipt mechanism without changing a second variable. On
/// Windows the keys are up by then and only the time passes
/// (`input::send_paste_ctrl_v`).
///
/// Once receipts are proven in the field this becomes a safe tuning knob — a
/// chord the target never recognizes produces no receipt and is logged ("no
/// read within timeout") rather than failing silently, so a shorter hold
/// (measured working at 10ms on a fast machine, cutting visible latency from
/// ~110ms to ~20ms) can be tried as its own experiment later.
const CHORD_HOLD_MS: u64 = 100;

/// Sends the platform paste chord for the configured method.
pub fn send_chord(
    enigo: &mut enigo::Enigo,
    paste_method: &danywhere_core::settings::PasteMethod,
) -> Result<(), danywhere_core::insertion::InsertError> {
    use danywhere_core::insertion::InsertError;
    use danywhere_core::settings::PasteMethod;
    match paste_method {
        PasteMethod::CtrlV => crate::input::send_paste_ctrl_v(enigo, CHORD_HOLD_MS),
        PasteMethod::CtrlShiftV => crate::input::send_paste_ctrl_shift_v(enigo, CHORD_HOLD_MS),
        PasteMethod::ShiftInsert => crate::input::send_paste_shift_insert(enigo, CHORD_HOLD_MS),
        // DanyWhere: a paste method it doesn't know is DanyWhere's own.
        other => {
            return Err(InsertError::ours(format!(
                "Invalid paste method for clipboard paste: {:?}",
                other
            )))
        }
    }
    .map_err(InsertError::from)
}

/// DanyWhere: how a reliable paste ended, as its "Append" keys see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settled {
    /// The target read the text after the paste keys.
    pub receipt: bool,
    /// The paste keys themselves couldn't be sent
    /// (`TxState::injection_failed`).
    pub chord_failed: bool,
    /// DanyWhere: because DanyWhere's own way of pressing keys broke
    /// (`TxState::injection_ours`).
    pub chord_ours: bool,
}

impl Settled {
    pub(crate) fn of(state: &TxState) -> Self {
        Self {
            receipt: state.any_receipt_after_injection(),
            chord_failed: state.injection_failed,
            chord_ours: state.injection_ours,
        }
    }
}

/// DanyWhere: the "Append" field's keys once a reliable paste settles.
/// They go out only after the target read the text (`receipt`): `send`
/// sends them on the main thread (`own_keys_out::send_on_main_thread`,
/// which tells the host what came of them) into `window`, the place taken
/// right before the paste, with the wait for the reads since counted as a
/// pause (`own_keys::Place::before_a_pause`), or says why it couldn't reach
/// Enigo, which the host is told as keys not sent. Where the paste keys
/// couldn't be sent at all, the text isn't in: the keys aren't sent, even
/// where something read the clipboard meanwhile, and the host is told the
/// paste failed (`Why::PasteFailed`), not that the text is in. Without a
/// receipt otherwise the paste itself may have failed and the text may not
/// be in, so nothing is said of the keys; the log has it.
pub(crate) fn keys_at_settle(
    host: &dyn crate::platform_host::PlatformHost,
    keys: &[danywhere_core::append_text::AppendKey],
    window: Option<danywhere_core::own_keys::FrontWindow>,
    settled: Settled,
    send: impl FnOnce(danywhere_core::own_keys::Place) -> Result<(), String>,
) {
    use danywhere_core::own_keys::{Place, Why};
    if keys.is_empty() {
        return;
    }
    if settled.chord_failed {
        log::warn!("[reliable-paste] The keys after the text are not sent: the paste keys couldn't be sent");
        crate::own_keys_out::not_sent(
            host,
            keys,
            Why::PasteFailed(
                settled
                    .chord_ours
                    .then_some(danywhere_core::notices::NoticeOrigin::KeysInside),
            ),
        );
        return;
    }
    if !settled.receipt {
        log::info!(
            "[reliable-paste] The keys after the text are not sent: the target never read the text"
        );
        return;
    }
    if let Err(why) = send(Place::before_a_pause(window)) {
        log::warn!("[reliable-paste] The keys after the text are not sent: {why}");
        crate::own_keys_out::not_sent(host, keys, Why::Failed(why));
    }
}

/// DanyWhere: waits until no receipt-sequenced paste holds the clipboard
/// any more, which is when it sent the "Append" field's keys it owes
/// (`keys_at_settle`) and put the clipboard back; `false` where one still
/// did after `limit`. "Forward typed keys" lets the keys held go only then,
/// so they come after those keys (`typed_keys::TypedKeys::wait_until_in`).
/// Where there is none, on Linux or with the setting off, it returns at
/// once. Never call it on the main thread, which settles the paste.
pub fn settled_within(limit: Duration) -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let until = Instant::now() + limit;
        while platform::pending() {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = limit;
        true
    }
}

/// Attempts the receipt-sequenced paste. Returns `Err` before anything has
/// been published when the platform transaction cannot start, in which case
/// the caller should fall back to the legacy paste path. On `Ok`, publishing
/// and chord injection have completed and the guarded restore (plus
/// auto-submit) finishes asynchronously.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn try_reliable_paste(
    text: &str,
    host: &crate::platform_host::Host,
    paste_method: &danywhere_core::settings::PasteMethod,
    enigo: &mut enigo::Enigo,
    // DanyWhere: the "Append" field's key presses instead of auto submit,
    // and the window in front right before the paste, the only one they
    // may go to (`own_keys_out`).
    append_keys: Vec<danywhere_core::append_text::AppendKey>,
    window: Option<danywhere_core::own_keys::FrontWindow>,
    clipboard_handling: danywhere_core::settings::ClipboardHandling,
) -> Result<(), String> {
    platform::run(
        text,
        host,
        paste_method,
        enigo,
        append_keys,
        window,
        clipboard_handling,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    mod keys_at_settle {
        use danywhere_core::append_text::AppendKey;
        use danywhere_core::own_keys::{FrontWindow, Place, Unsent, Why};
        use danywhere_core::settings::get_default_settings;

        use super::super::Settled;
        use crate::platform_host::testing::FakeHost;

        const READ: Settled = Settled {
            receipt: true,
            chord_failed: false,
            chord_ours: false,
        };

        /// What the host was told of the keys after a settle as `settled`
        /// says, with `send` answering, and the place `send` got, if it
        /// was called.
        fn settle(
            settled: Settled,
            send: Result<(), String>,
        ) -> (Vec<Result<(), Unsent>>, Option<Place>) {
            let host = FakeHost::with_settings(&get_default_settings());
            let mut got = None;
            super::super::keys_at_settle(
                &host,
                &[AppendKey::Enter],
                Some(FrontWindow::named("chat")),
                settled,
                |place| {
                    got = Some(place);
                    send
                },
            );
            let told = host.keys_told.lock().unwrap().clone();
            (told, got)
        }

        #[test]
        fn keys_the_target_read_the_text_for_are_sent() {
            let (told, got) = settle(READ, Ok(()));
            assert_eq!(told, Vec::new());
            assert!(got.is_some(), "sent");
        }

        #[test]
        fn the_wait_for_the_reads_counts_as_a_pause_before_the_place_taken_before_the_paste() {
            // The keys go out 200 ms and more after the paste: whoever
            // switched windows meanwhile doesn't get them.
            let (_, got) = settle(READ, Ok(()));
            let place = got.expect("sent");
            assert!(place.paused, "{place:?}");
            assert_eq!(
                place.window.map(|window| window.front),
                Some("chat".to_string())
            );
        }

        #[test]
        fn keys_that_cant_reach_enigo_are_told_as_not_sent() {
            let (told, got) = settle(READ, Err("input state busy".into()));
            assert_eq!(
                told,
                vec![Err(Unsent {
                    keys: vec![AppendKey::Enter],
                    why: Why::Failed("input state busy".into())
                })]
            );
            assert!(got.is_some());
        }

        #[test]
        fn without_a_receipt_nothing_is_sent_and_nothing_is_said_of_the_keys() {
            // The paste may have failed and the text may not be in: the
            // notice "text inserted, key not sent" would be untrue.
            let (told, got) = settle(
                Settled {
                    receipt: false,
                    chord_failed: false,
                    chord_ours: false,
                },
                Ok(()),
            );
            assert_eq!(told, Vec::new());
            assert!(got.is_none());
        }

        #[test]
        fn paste_keys_that_couldnt_be_sent_are_told_as_a_failed_paste_and_no_key_goes() {
            // Something read the clipboard meanwhile (a clipboard manager)
            // or nothing did: either way the text isn't in.
            // DanyWhere: where the paste keys broke inside DanyWhere (a
            // paste method it doesn't know), it says so, as the dictation's
            // own paste does (`InsertError::origin`).
            for (receipt, ours) in [(true, false), (false, false), (true, true), (false, true)] {
                let (told, got) = settle(
                    Settled {
                        receipt,
                        chord_failed: true,
                        chord_ours: ours,
                    },
                    Ok(()),
                );
                assert_eq!(
                    told,
                    vec![Err(Unsent {
                        keys: vec![AppendKey::Enter],
                        why: Why::PasteFailed(
                            ours.then_some(danywhere_core::notices::NoticeOrigin::KeysInside)
                        )
                    })],
                    "receipt {receipt}, ours {ours}"
                );
                assert!(got.is_none(), "receipt {receipt}: nothing sent");
            }
        }

        #[test]
        fn the_settle_reads_a_failed_chord_from_the_transaction() {
            let mut state = super::super::TxState::new();
            state.injection_failed = true;
            assert_eq!(
                Settled::of(&state),
                Settled {
                    receipt: false,
                    chord_failed: true,
                    chord_ours: false,
                }
            );
            state.injection_ours = true;
            assert!(Settled::of(&state).chord_ours);
        }

        #[test]
        fn a_paste_method_it_doesn_t_know_is_ours_a_refused_chord_not() {
            use danywhere_core::settings::PasteMethod;
            let mut enigo = match enigo::Enigo::new(&enigo::Settings::default()) {
                Ok(enigo) => enigo,
                // No display or no Accessibility here: nothing to send with.
                Err(_) => return,
            };
            let error = super::super::send_chord(&mut enigo, &PasteMethod::Direct)
                .expect_err("Direct is no chord");
            assert!(error.ours, "{error}");
        }

        #[test]
        fn without_keys_nothing_happens() {
            let host = FakeHost::with_settings(&get_default_settings());
            let mut called = false;
            super::super::keys_at_settle(&host, &[], None, READ, |_| {
                called = true;
                Ok(())
            });
            assert!(!called);
            assert!(host.keys_told.lock().unwrap().is_empty());
        }
    }

    fn state_after_publish(published_ago: Duration) -> TxState {
        let mut s = TxState::new();
        s.published_at = Instant::now() - published_ago;
        s
    }

    #[test]
    fn keeps_waiting_without_receipt_within_timeout() {
        let s = state_after_publish(Duration::from_millis(100));
        assert!(matches!(
            evaluate(&s, Instant::now()),
            WaitDecision::KeepWaiting
        ));
    }

    #[test]
    fn finishes_after_quiet_period_once_read() {
        let mut s = state_after_publish(Duration::from_millis(300));
        s.injected_at = Some(Instant::now() - Duration::from_millis(250));
        s.receipts.push(Instant::now() - QUIET_PERIOD);
        assert!(matches!(evaluate(&s, Instant::now()), WaitDecision::Finish));
    }

    #[test]
    fn waits_through_quiet_period_after_recent_read() {
        let mut s = state_after_publish(Duration::from_millis(300));
        s.injected_at = Some(Instant::now() - Duration::from_millis(100));
        s.receipts.push(Instant::now() - Duration::from_millis(50));
        assert!(matches!(
            evaluate(&s, Instant::now()),
            WaitDecision::KeepWaiting
        ));
    }

    #[test]
    fn pre_injection_receipt_does_not_count() {
        let mut s = state_after_publish(Duration::from_millis(300));
        s.receipts.push(Instant::now() - Duration::from_millis(200));
        s.injected_at = Some(Instant::now() - Duration::from_millis(100));
        assert!(!s.any_receipt_after_injection());
        assert!(matches!(
            evaluate(&s, Instant::now()),
            WaitDecision::KeepWaiting
        ));
    }

    #[test]
    fn finishes_on_timeout_without_receipt() {
        let s = state_after_publish(RESTORE_TIMEOUT);
        assert!(matches!(evaluate(&s, Instant::now()), WaitDecision::Finish));
    }

    #[test]
    fn failed_injection_uses_short_timeout() {
        let mut s = state_after_publish(FAILED_INJECTION_TIMEOUT);
        s.injection_failed = true;
        assert!(matches!(evaluate(&s, Instant::now()), WaitDecision::Finish));
    }

    #[test]
    fn ownership_loss_finishes_immediately() {
        let mut s = state_after_publish(Duration::from_millis(10));
        s.ownership_lost = true;
        assert!(matches!(evaluate(&s, Instant::now()), WaitDecision::Finish));
    }
}
