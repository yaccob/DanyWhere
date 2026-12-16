//! DanyWhere: a text the person asked to have on the clipboard ("Copy Last
//! Transcript" from its shortcut or the tray, a dictation that goes on the
//! clipboard instead of being pasted, History's copy buttons, the copy of
//! the log).
//!
//! A paste through the clipboard puts the dictation there, presses the
//! paste keys and puts the person's clipboard back later
//! (`clipboard_restore`). A copy that fell in between used to be pasted in
//! place of the dictation, or was gone again once the old clipboard came
//! back over it. Every copy now goes through [`copy_now`]: it waits for the
//! paste under way ([`paste_lock`]), writes, and ends a restore still due,
//! so what the person copied last is what stays.
//!
//! The wait can be as long as the slowest paste: a paste through the
//! clipboard holds the lock for "Paste Delay (Before)" and its keys (about
//! 0.1 s), typing a long text key by key a few seconds, an external script
//! as long as it runs. Nobody waits for it but [`Copies`]' own thread: the
//! main thread, the shortcuts' thread and the window ask and go on, and the
//! copy's sound and "on the clipboard" notice come once the text is there.

use std::sync::{mpsc, PoisonError};
use std::thread;

use log::{info, warn};

use crate::clipboard::paste_lock;
use crate::platform_host::{Host, PlatformHost};

/// What a copy did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    /// The text is on the clipboard.
    Written,
    /// There was nothing to copy (no text, or white space only): the
    /// clipboard stays as it is.
    NothingToCopy,
}

/// Puts `text` on the clipboard once no paste is under way, and makes it
/// the clipboard that stays: a restore of an earlier paste that is still
/// due doesn't come. Blocks while a paste runs: call from a worker thread,
/// or through [`Copies`].
pub fn copy_now(host: &dyn PlatformHost, text: &str) -> Result<Copied, String> {
    if text.trim().is_empty() {
        return Ok(Copied::NothingToCopy);
    }
    let _paste = paste_lock().lock().unwrap_or_else(PoisonError::into_inner);
    host.clipboard_write_text(text)?;
    crate::clipboard_restore::forget(host);
    Ok(Copied::Written)
}

/// What is to be done once a copy is over.
type Then = Box<dyn FnOnce(Result<Copied, String>) + Send>;

/// The person's copies, one after the other in the order they were asked
/// for, on a thread of their own. The app keeps one in its state.
pub struct Copies {
    jobs: mpsc::Sender<(String, Then)>,
}

impl Copies {
    /// Copies with `host`'s clipboard; their thread ends with `Copies`.
    pub fn start(host: Host) -> Self {
        let (jobs, queue) = mpsc::channel::<(String, Then)>();
        let spawned = thread::Builder::new()
            .name("clipboard-copies".into())
            .spawn(move || {
                for (text, then) in queue {
                    then(copy_now(&*host, &text));
                }
            });
        if let Err(e) = spawned {
            warn!("The thread for copies didn't start: {e}");
        }
        Self { jobs }
    }

    /// Copies `text` once no paste is under way, then runs `then` with what
    /// the copy did, on the copies' thread. Returns at once.
    pub fn copy(&self, text: String, then: impl FnOnce(Result<Copied, String>) + Send + 'static) {
        if let Err(mpsc::SendError((_, then))) = self.jobs.send((text, Box::new(then))) {
            info!("The copies' thread is gone; nothing copied");
            then(Err("the copies' thread is gone".into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::{paste_lock, paste_via_clipboard_with};
    use crate::platform_host::testing::{Clip, FakeHost};
    use danywhere_core::settings::{get_default_settings, PasteMethod};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    /// How long a test waits for something that is due at once.
    const AT_MOST: Duration = Duration::from_secs(5);

    fn host_holding(clip: Clip, counts_changes: bool) -> (Arc<FakeHost>, Host) {
        FakeHost {
            clipboard: Mutex::new(clip),
            counts_changes,
            ..FakeHost::with_settings(&get_default_settings())
        }
        .host()
    }

    /// A copy's end, as a receiver of what it did.
    fn copy(copies: &Copies, text: &str) -> mpsc::Receiver<Result<Copied, String>> {
        let (tx, rx) = mpsc::channel();
        copies.copy(text.to_string(), move |copied| {
            let _ = tx.send(copied);
        });
        rx
    }

    /// A paste of "Hallo Welt" as `paste_with_values` runs one, with the
    /// paste lock held, whose keys go out after `meanwhile` ran: what the
    /// window got, the clipboard at the moment of the paste keys.
    fn paste_with(
        host: &Host,
        fake: &FakeHost,
        pickup: Duration,
        meanwhile: impl FnOnce(),
    ) -> Clip {
        let mut window = None;
        {
            let _paste = paste_lock().lock().unwrap_or_else(PoisonError::into_inner);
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
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(fake.pending.is_idle(), "a restore is still pending");
        fake.clip()
    }

    fn done(rx: &mpsc::Receiver<Result<Copied, String>>) -> Result<Copied, String> {
        rx.recv_timeout(AT_MOST).expect("the copy ended")
    }

    #[test]
    fn a_copy_in_the_middle_of_a_paste_waits_for_it_and_stays() {
        // With a change count (macOS, Windows, most of Linux), the restore
        // comes later in the background; without (GNOME's Wayland), the
        // paste puts the clipboard back itself before it returns.
        for counts_changes in [true, false] {
            let (fake, host) = host_holding(Clip::Text("vorher".into()), counts_changes);
            let copies = Copies::start(host.clone());
            let mut copied = None;
            let window = paste_with(&host, &fake, Duration::from_millis(20), || {
                copied = Some(copy(&copies, "kopiert"));
            });
            assert_eq!(
                window,
                Clip::Text("Hallo Welt".into()),
                "the window gets the dictation (change count: {counts_changes})"
            );
            assert_eq!(done(&copied.unwrap()), Ok(Copied::Written));
            assert_eq!(
                settled(&fake),
                Clip::Text("kopiert".into()),
                "the copy stays (change count: {counts_changes})"
            );
            assert_eq!(
                fake.clipboard_writes.lock().unwrap().last(),
                Some(&Clip::Text("kopiert".into()))
            );
        }
    }

    #[test]
    fn a_copy_right_before_the_restore_is_not_overwritten_by_it() {
        let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
        let copies = Arc::new(Copies::start(host.clone()));
        // The paste's own look at the change count is over once it
        // returns; the next look is the restore's, right before its write.
        let window = paste_with(&host, &fake, Duration::from_millis(20), || {});
        let (tx, rx) = mpsc::channel();
        let hook_copies = copies.clone();
        *fake.after_change_count.lock().unwrap() = Some(Box::new(move || {
            let _ = tx.send(copy(&hook_copies, "kopiert"));
        }));
        let copied = rx.recv_timeout(AT_MOST).expect("the restore looked");
        assert_eq!(done(&copied), Ok(Copied::Written));
        assert_eq!(window, Clip::Text("Hallo Welt".into()));
        assert_eq!(settled(&fake), Clip::Text("kopiert".into()));
    }

    #[test]
    fn a_copy_ends_the_restore_still_due() {
        let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
        let copies = Copies::start(host.clone());
        paste_with(&host, &fake, Duration::from_secs(30), || {});
        assert!(!fake.pending.is_idle(), "the restore is due in 30 s");
        assert_eq!(done(&copy(&copies, "kopiert")), Ok(Copied::Written));
        assert!(fake.pending.is_idle(), "the copy is what stays");
        assert_eq!(fake.clip(), Clip::Text("kopiert".into()));
    }

    // A dictation that is to stay on the clipboard (paste method "None",
    // "Copy to Clipboard") is a copy the person wanted as well.
    #[test]
    fn a_dictation_left_on_the_clipboard_ends_the_restore_still_due() {
        let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
        paste_with(&host, &fake, Duration::from_secs(30), || {});
        crate::clipboard::leave_on_clipboard(&*host, "Diktat").unwrap();
        assert!(fake.pending.is_idle());
        assert_eq!(fake.clip(), Clip::Text("Diktat".into()));
    }

    #[test]
    fn two_copies_in_a_row_during_a_paste_end_with_the_second() {
        let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
        let copies = Copies::start(host.clone());
        let mut copied = Vec::new();
        let window = paste_with(&host, &fake, Duration::from_millis(20), || {
            copied.push(copy(&copies, "eins"));
            copied.push(copy(&copies, "zwei"));
        });
        assert_eq!(window, Clip::Text("Hallo Welt".into()));
        for rx in &copied {
            assert_eq!(done(rx), Ok(Copied::Written));
        }
        assert_eq!(settled(&fake), Clip::Text("zwei".into()));
        let writes = fake.clipboard_writes.lock().unwrap().clone();
        assert_eq!(
            writes[writes.len() - 2..],
            [Clip::Text("eins".into()), Clip::Text("zwei".into())],
            "in the order they were asked for: {writes:?}"
        );
    }

    #[test]
    fn a_copy_with_nothing_to_copy_leaves_the_clipboard_to_the_paste() {
        let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
        let copies = Copies::start(host.clone());
        let mut copied = None;
        let window = paste_with(&host, &fake, Duration::from_millis(20), || {
            copied = Some(copy(&copies, " \n "));
        });
        assert_eq!(window, Clip::Text("Hallo Welt".into()));
        assert_eq!(done(&copied.unwrap()), Ok(Copied::NothingToCopy));
        assert_eq!(settled(&fake), Clip::Text("vorher".into()));
        assert!(
            !fake
                .clipboard_writes
                .lock()
                .unwrap()
                .contains(&Clip::Text(" \n ".into())),
            "nothing was written for it"
        );
    }

    #[test]
    fn asking_for_a_copy_never_waits_for_a_paste() {
        let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
        let copies = Copies::start(host);
        let rx;
        {
            // A paste holds the lock; the caller (the main thread, a
            // shortcut's thread) goes on at once.
            let _paste = paste_lock().lock().unwrap_or_else(PoisonError::into_inner);
            rx = copy(&copies, "kopiert");
            assert!(rx.try_recv().is_err(), "the copy waits for the paste");
            assert_eq!(fake.clip(), Clip::Text("vorher".into()));
        }
        assert_eq!(done(&rx), Ok(Copied::Written));
        assert_eq!(fake.clip(), Clip::Text("kopiert".into()));
    }

    #[test]
    fn a_copy_without_a_paste_is_written_at_once() {
        let (fake, host) = host_holding(Clip::Empty, true);
        assert_eq!(copy_now(&*host, "kopiert"), Ok(Copied::Written));
        assert_eq!(fake.clip(), Clip::Text("kopiert".into()));
        assert_eq!(copy_now(&*host, ""), Ok(Copied::NothingToCopy));
        assert_eq!(fake.clip(), Clip::Text("kopiert".into()));
    }
}
