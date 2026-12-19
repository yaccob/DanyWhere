//! DanyWhere: a text the person asked to have on the clipboard ("Copy Last
//! Transcript" from its shortcut or the tray, a dictation that goes on the
//! clipboard instead of being pasted, History's copy buttons, the copy of
//! the log).
//!
//! A paste through the clipboard puts the dictation there, presses the
//! paste keys and puts the person's clipboard back later
//! (`clipboard_restore`). A copy that fell in between used to be pasted in
//! place of the dictation, or was gone again once the old clipboard came
//! back over it. Every copy now goes through [`copy_now`] or [`Copies`]:
//!
//! - It waits for the paste under way ([`paste_lock`]), in its order among
//!   the pastes that wait for it (after those that began to wait before
//!   it, before those after it), and then for the app
//!   in front to have had its time to pick up a pasted dictation
//!   (`clipboard_restore::PICKUP_WINDOW`, one second), so the copy is never
//!   pasted in the dictation's place.
//! - It waits for each paste before it as long as that paste said it may
//!   hold the clipboard, and [`WAIT_AT_MOST`] at least from the moment it
//!   took it: a paste through the clipboard holds it for "Paste Delay
//!   (Before)" and its keys (about 0.1 s); typing a long text key by key a
//!   few seconds, up to its typing tool's limit; what says nothing (a
//!   restore, another copy) a moment. However many pastes wait before it,
//!   the copy never goes between one's write to the clipboard and its keys.
//!   Only where one holds the clipboard past that (an external script that
//!   hangs) is the copy written all the same, and that paste puts nothing
//!   back over it.
//! - What the person copied last wins: where something else was put on the
//!   clipboard after the copy was asked for (⌘C in another app while
//!   DanyWhere typed), the copy isn't written ([`Copied::Superseded`]). The
//!   clipboard's change count tells, with DanyWhere's own writes meanwhile
//!   left out (`own_changes`). Where the platform has no count of other
//!   programs' copies (GNOME's Wayland, and Linux while another program
//!   held the clipboard at the ask), it can't tell, and the copy is written.
//! - It writes as a dictation left on the clipboard does
//!   (`clipboard::write_text_to_clipboard`: `wl-copy` on Wayland where it is
//!   installed, the clipboard plugin elsewhere), and ends a restore still
//!   due, so what the person copied is what stays.
//!
//! Nobody waits for it but [`Copies`]' own thread and a dictation's paste
//! thread: the main thread, the shortcuts' thread and the window ask and go
//! on, and the copy's sound and "on the clipboard" notice come once the text
//! is there, unless a recording runs by then.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use log::{info, warn};

use crate::clipboard::{paste_lock, Waits as PasteWaits};
use crate::platform_host::Host;

pub(crate) mod own_changes;
pub(crate) use own_changes::{own_write, own_write_as, OwnWrite};
use own_changes::{Mark, Since};

/// How long a copy waits at least for a holder of the pastes' turn, from
/// the moment it took it, and at most for the pick-up after a paste: past
/// that and what the holder said, it is written without waiting longer.
pub const WAIT_AT_MOST: Duration = Duration::from_secs(2);

/// A copy that had its turn within this of its ask didn't wait: nothing
/// came in between, and it doesn't look whether it was superseded.
const POLL: Duration = Duration::from_millis(5);

/// What a copy did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    /// The text is on the clipboard.
    Written,
    /// There was nothing to copy (no text, or white space only): the
    /// clipboard stays as it is.
    NothingToCopy,
    /// Something else was put on the clipboard after the copy was asked
    /// for: that stays, and the copy isn't written.
    Superseded,
}

/// A copy as it was asked for: when, and where the clipboard stood then.
struct Asked {
    host: Host,
    at: Instant,
    mark: Option<Mark>,
}

impl Asked {
    fn now(host: &Host) -> Self {
        let at = Instant::now();
        let mark = host
            .pending_restore()
            .and_then(|pending| pending.own.ask(|| host.clipboard_change_count()));
        Self {
            host: host.clone(),
            at,
            mark,
        }
    }

    /// Whether another program put something on the clipboard since.
    fn superseded(&self) -> bool {
        let (Some(mark), Some(pending)) = (self.mark, self.host.pending_restore()) else {
            return false;
        };
        pending.own.since(mark, self.host.clipboard_change_count()) == Since::Others
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if let Some(pending) = self.host.pending_restore() {
            pending.own.done();
        }
    }
}

/// Puts `text` on the clipboard as the module says: once the pastes that
/// waited before it are done and the pick-up after them is over, unless a
/// holder of the pastes' turn keeps it past [`WAIT_AT_MOST`] and what it
/// said. Blocks meanwhile: call from a worker thread, or through [`Copies`].
pub fn copy_now(host: &Host, text: &str) -> Result<Copied, String> {
    copy_asked(text, Asked::now(host), WAIT_AT_MOST, &|| {})
}

/// [`copy_now`] for a copy `asked` earlier, waiting for each holder of the
/// pastes' turn `wait` at least from its take, and as long as it said it
/// may hold the turn; `waits` runs once when the copy finds that it has to
/// wait.
fn copy_asked(
    text: &str,
    asked: Asked,
    wait: Duration,
    waits: &(dyn Fn() + Sync),
) -> Result<Copied, String> {
    if text.trim().is_empty() {
        return Ok(Copied::NothingToCopy);
    }
    let told = std::cell::Cell::new(false);
    let tell = || {
        if !told.replace(true) {
            waits();
        }
    };
    // In its order among the pastes that wait: after those that waited
    // before it, before those that come after it. A paste that keeps to
    // what it said is waited for however many wait before the copy; only
    // one that keeps the turn past it is gone over.
    let turn = match paste_lock().try_take_plain() {
        Some(turn) => Some(turn),
        None => {
            tell();
            paste_lock().take_plain_within(PasteWaits {
                at_least: wait,
                beyond: Duration::ZERO,
            })
        }
    };
    if turn.is_some() {
        let now = Instant::now();
        // The app in front may still be picking up the last paste's
        // dictation: the copy keeps its turn meanwhile, so nothing comes
        // before it, and the restore then due finds the copy there.
        if let Some(until) =
            crate::clipboard_restore::pickup_until(&*asked.host).filter(|until| *until > now)
        {
            tell();
            thread::sleep(until.min(now + wait) - now);
        }
    }
    let waited = told.get() || Instant::now() >= asked.at + POLL;
    write(text, &asked, turn.is_some(), waited)
}

/// Writes the copy, unless something newer is on the clipboard; `turn`
/// says whether it has the paste lock, else it goes over the paste. A copy
/// that had its turn right when it was asked for (not `waited`) doesn't
/// look: nothing came in between, and a paste with no copy pays nothing.
fn write(text: &str, asked: &Asked, turn: bool, waited: bool) -> Result<Copied, String> {
    let host = &*asked.host;
    if waited && asked.superseded() {
        info!("Something else was copied after the copy was asked for; that stays");
        return Ok(Copied::Superseded);
    }
    if !turn {
        warn!("A paste holds the clipboard past what it said and {WAIT_AT_MOST:?}; copying without waiting for it any longer");
        crate::clipboard_restore::copy_went_over(host);
    }
    crate::clipboard::write_text_to_clipboard(host, text)?;
    crate::clipboard_restore::forget(host);
    Ok(Copied::Written)
}

/// What is to be done once a copy is over.
type Then = Box<dyn FnOnce(Result<Copied, String>) + Send>;
/// Runs when a copy finds that it has to wait (for the tests).
type Waits = Box<dyn Fn() + Send + Sync>;

/// The person's copies, one after the other in the order they were asked
/// for, on a thread of their own. The app keeps one in its state.
pub struct Copies {
    host: Host,
    jobs: mpsc::Sender<(String, Asked, Then)>,
    /// Copies asked for and not over yet: queued, waiting or being
    /// written.
    under_way: Arc<AtomicUsize>,
}

impl Copies {
    /// Copies with `host`'s clipboard; their thread ends with `Copies`.
    pub fn start(host: Host) -> Self {
        Self::start_with(host, WAIT_AT_MOST, Box::new(|| {}))
    }

    fn start_with(host: Host, wait: Duration, waits: Waits) -> Self {
        let (jobs, queue) = mpsc::channel::<(String, Asked, Then)>();
        let under_way = Arc::new(AtomicUsize::new(0));
        let over = under_way.clone();
        let spawned = thread::Builder::new()
            .name("clipboard-copies".into())
            .spawn(move || {
                for (text, asked, then) in queue {
                    // A panic of the copy or of what follows it ends this
                    // copy only: it is over, and the next ones run.
                    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        then(copy_asked(&text, asked, wait, &*waits))
                    }));
                    if ran.is_err() {
                        warn!("A copy failed on its way (a panic); it is over");
                    }
                    over.fetch_sub(1, Ordering::SeqCst);
                }
            });
        if let Err(e) = spawned {
            warn!("The thread for copies didn't start: {e}");
        }
        Self {
            host,
            jobs,
            under_way,
        }
    }

    /// Whether a copy is asked for and not over yet: a restart now would
    /// lose it.
    pub fn at_work(&self) -> bool {
        self.under_way.load(Ordering::SeqCst) > 0
    }

    /// Copies `text` as [`copy_now`] does, counting from now, then runs
    /// `then` with what the copy did, on the copies' thread. Returns at once.
    pub fn copy(&self, text: String, then: impl FnOnce(Result<Copied, String>) + Send + 'static) {
        self.copy_unless_held(text, || false, then);
    }

    /// [`Copies::copy`], unless `held` says DanyWhere starts again or
    /// quits (its starts are held): then nothing is queued, `then` isn't
    /// run, and the caller tells the person. Whether it was queued. The
    /// copy counts as at work before `held` is asked, so a restart that
    /// holds starts and then looks at the work finds it, or the copy finds
    /// the hold, never neither.
    pub fn copy_unless_held(
        &self,
        text: String,
        held: impl FnOnce() -> bool,
        then: impl FnOnce(Result<Copied, String>) + Send + 'static,
    ) -> bool {
        self.under_way.fetch_add(1, Ordering::SeqCst);
        if held() {
            self.under_way.fetch_sub(1, Ordering::SeqCst);
            info!("A copy wasn't made: DanyWhere starts again or quits");
            return false;
        }
        let asked = Asked::now(&self.host);
        if let Err(mpsc::SendError((_, _, then))) = self.jobs.send((text, asked, Box::new(then))) {
            self.under_way.fetch_sub(1, Ordering::SeqCst);
            info!("The copies' thread is gone; nothing copied");
            then(Err("the copies' thread is gone".into()));
        }
        true
    }
}

#[cfg(test)]
mod tests;
