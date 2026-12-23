//! The one bounded read of a whole clipboard, the same on every platform:
//! the platform's reader runs on a thread of its own and asks its
//! [`Budget`] before every type whether it may go on and whether the bytes it
//! read still fit; the caller waits for it [`Limits::time`] at most. A
//! program that never answers holds up that thread only, which notices that
//! it was given up before it asks for the next type.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use super::{ClipboardSnapshot, Limits, TypedData};

/// What a reader may still spend: time and bytes.
pub struct Budget {
    limits: Limits,
    started: Instant,
    abandoned: Arc<AtomicBool>,
    taken: usize,
}

impl Budget {
    fn new(limits: Limits, abandoned: Arc<AtomicBool>) -> Self {
        Self {
            limits,
            started: Instant::now(),
            abandoned,
            taken: 0,
        }
    }

    /// The time left for the read; none once it is over or the caller gave
    /// the read up.
    pub fn left(&self) -> Option<Duration> {
        if self.abandoned.load(Ordering::SeqCst) {
            return None;
        }
        self.limits
            .time
            .checked_sub(self.started.elapsed())
            .filter(|left| !left.is_zero())
    }

    /// When the read's time is over: the caller has given it up then, or is
    /// about to.
    #[cfg(target_os = "macos")]
    pub fn ends(&self) -> Instant {
        self.started + self.limits.time
    }

    /// Counts `bytes` more read; false once the read holds more than
    /// [`Limits::bytes`].
    pub fn take(&mut self, bytes: usize) -> bool {
        self.taken = self.taken.saturating_add(bytes);
        if self.taken > self.limits.bytes {
            log::info!("The clipboard holds more than {} bytes", self.limits.bytes);
            return false;
        }
        true
    }

    /// The bytes the read may still hold.
    pub fn bytes_left(&self) -> usize {
        self.limits.bytes.saturating_sub(self.taken)
    }
}

/// Runs `read` on a thread of its own with a [`Budget`] of `limits`, and
/// gives what it read, or none when it read none or didn't finish within
/// [`Limits::time`].
pub fn read_within<F>(limits: Limits, read: F) -> Option<ClipboardSnapshot>
where
    F: FnOnce(&mut Budget) -> Option<ClipboardSnapshot> + Send + 'static,
{
    match run_within("clipboard-snapshot", limits, read) {
        Ok(snapshot) => snapshot,
        Err(OutOfTime) => {
            log::info!(
                "Reading the whole clipboard took longer than {:?}; saving text or an image only",
                limits.time
            );
            None
        }
    }
}

/// A read that didn't finish within its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfTime;

/// Runs `read` on a thread named `name` with a [`Budget`] of `limits`; what
/// it gave, or [`OutOfTime`] when it didn't finish within [`Limits::time`]
/// (or its thread couldn't start), and then its budget tells it that it was
/// given up.
pub fn run_within<T, F>(name: &str, limits: Limits, read: F) -> Result<Option<T>, OutOfTime>
where
    T: Send + 'static,
    F: FnOnce(&mut Budget) -> Option<T> + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    let abandoned = Arc::new(AtomicBool::new(false));
    let mut budget = Budget::new(limits, abandoned.clone());
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _ = tx.send(read(&mut budget));
        })
        .map_err(|_| OutOfTime)?;
    rx.recv_timeout(limits.time).map_err(|_| {
        abandoned.store(true, Ordering::SeqCst);
        OutOfTime
    })
}

/// The snapshot of a clipboard that offered `offered` types of which the
/// read kept `kept`, as one item. An empty clipboard is an empty snapshot;
/// one that offered types of which none could be read is none, so that the
/// paste keeps the dictation there rather than empty a clipboard that held
/// something.
pub fn one_item(offered: usize, kept: Vec<TypedData>) -> Option<ClipboardSnapshot> {
    match (offered, kept.is_empty()) {
        (0, _) => Some(ClipboardSnapshot::default()),
        (_, true) => {
            log::info!("The clipboard offers {offered} types, none of which could be read");
            None
        }
        (_, false) => Some(ClipboardSnapshot { items: vec![kept] }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        time: Duration::from_millis(200),
        bytes: 10,
    };

    fn text(data: &[u8]) -> ClipboardSnapshot {
        ClipboardSnapshot {
            items: vec![vec![("text/plain".into(), data.to_vec())]],
        }
    }

    #[test]
    fn a_read_within_its_limits_gives_what_it_read() {
        let roomy = Limits {
            time: Duration::from_secs(5),
            ..LIMITS
        };
        let read = read_within(roomy, |budget| {
            let fits = budget.left().is_some() && budget.take(4) && budget.bytes_left() == 6;
            fits.then(|| text(b"fett"))
        });
        assert_eq!(read, Some(text(b"fett")));
    }

    #[test]
    fn take_says_when_the_bytes_are_passed() {
        let (tx, rx) = mpsc::channel();
        let read = read_within(LIMITS, move |budget| {
            let _ = tx.send((budget.take(10), budget.take(1)));
            Some(text(b"zu viel"))
        });
        // The reader gives what it read; the caller stops at the bytes.
        assert_eq!(read, Some(text(b"zu viel")));
        assert_eq!(rx.recv().unwrap(), (true, false));
    }

    // A program that never answers the read of a type it promised.
    #[test]
    fn a_read_that_hangs_is_given_up_after_its_time() {
        let started = Instant::now();
        let read = read_within(LIMITS, |_| {
            std::thread::sleep(Duration::from_secs(5));
            Some(text(b"spaet"))
        });
        let took = started.elapsed();
        assert_eq!(read, None);
        // Far below the reader's 5 s, also on a busy machine.
        assert!(took < Duration::from_secs(2), "took {took:?}");
    }

    // The reader's thread learns that it was given up, and reads no
    // further type.
    #[test]
    fn a_reader_that_was_given_up_is_told_so() {
        let (tx, rx) = mpsc::channel();
        let read = read_within(LIMITS, move |budget| {
            std::thread::sleep(Duration::from_millis(400));
            let _ = tx.send(budget.left());
            None
        });
        assert_eq!(read, None);
        let told = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(told, None);
    }

    // The reader asserts nothing itself: a panic on its thread would only
    // show as a read that gave none.
    #[test]
    fn the_time_left_shrinks() {
        let roomy = Limits {
            time: Duration::from_secs(5),
            bytes: 10,
        };
        let (tx, rx) = mpsc::channel();
        let read = read_within(roomy, move |budget| {
            let first = budget.left();
            std::thread::sleep(Duration::from_millis(50));
            let _ = tx.send((first, budget.left()));
            Some(ClipboardSnapshot::default())
        });
        assert_eq!(read, Some(ClipboardSnapshot::default()));
        let (first, second) = rx.recv().unwrap();
        let (first, second) = (first.unwrap(), second.unwrap());
        assert!(second < first, "{first:?} → {second:?}");
        assert!(first <= roomy.time);
    }

    #[test]
    fn an_empty_clipboard_is_an_empty_snapshot_and_an_unreadable_one_none() {
        assert_eq!(one_item(0, Vec::new()), Some(ClipboardSnapshot::default()));
        assert_eq!(one_item(3, Vec::new()), None);
        assert_eq!(
            one_item(2, vec![("text/plain".into(), b"fett".to_vec())]),
            Some(text(b"fett"))
        );
    }
}
