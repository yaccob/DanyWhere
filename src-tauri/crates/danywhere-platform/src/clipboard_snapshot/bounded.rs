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
    let (tx, rx) = mpsc::channel();
    let abandoned = Arc::new(AtomicBool::new(false));
    let mut budget = Budget::new(limits, abandoned.clone());
    std::thread::Builder::new()
        .name("clipboard-snapshot".into())
        .spawn(move || {
            let _ = tx.send(read(&mut budget));
        })
        .ok()?;
    match rx.recv_timeout(limits.time) {
        Ok(snapshot) => snapshot,
        Err(_) => {
            abandoned.store(true, Ordering::SeqCst);
            log::info!(
                "Reading the whole clipboard took longer than {:?}; saving text or an image only",
                limits.time
            );
            None
        }
    }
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
        let read = read_within(LIMITS, |budget| {
            assert!(budget.left().is_some());
            assert!(budget.take(4));
            assert_eq!(budget.bytes_left(), 6);
            Some(text(b"fett"))
        });
        assert_eq!(read, Some(text(b"fett")));
    }

    #[test]
    fn a_read_past_its_bytes_gives_none() {
        let read = read_within(LIMITS, |budget| {
            assert!(budget.take(10));
            if !budget.take(1) {
                return None;
            }
            Some(text(b"zu viel"))
        });
        assert_eq!(read, None);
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
        assert!(took < Duration::from_millis(600), "took {took:?}");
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

    #[test]
    fn the_time_left_shrinks_and_runs_out() {
        let read = read_within(LIMITS, |budget| {
            let first = budget.left().unwrap();
            std::thread::sleep(Duration::from_millis(50));
            let second = budget.left().unwrap();
            assert!(second < first, "{first:?} → {second:?}");
            assert!(first <= LIMITS.time);
            Some(ClipboardSnapshot::default())
        });
        assert_eq!(read, Some(ClipboardSnapshot::default()));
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
