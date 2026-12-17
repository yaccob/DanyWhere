//! The clock the link's rhythm runs on: when it asks again, when a failure
//! is forgotten, how old its last ask is. In the app it is the computer's;
//! a test of this module's link moves it itself ([`LinkClock::moved`]), so
//! what the link does after five minutes of the app's time doesn't depend
//! on how punctually a busy machine wakes a sleeping thread. What a request
//! may take (the model list's limit, a run's) stays on the computer's
//! clock: that is time the server takes, not the rhythm.

use std::time::Instant;

#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;
#[cfg(test)]
use tokio::sync::watch;

/// The link's clock: the computer's, or in this module's tests one the test
/// moves. Cheap to clone; every clone is the same clock.
#[derive(Clone, Default)]
pub(crate) struct LinkClock {
    #[cfg(test)]
    moved: Option<Arc<Moved>>,
}

impl LinkClock {
    /// Now, by this clock.
    pub(crate) fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(moved) = &self.moved {
            return moved.now();
        }
        Instant::now()
    }

    /// Now, by this clock, as the moment of an ask: on the computer's clock
    /// no two asks share one, and whoever waits for the next ask waits for
    /// another moment than the last one's. A clock the test moves stands
    /// still while a request is under way; there each such moment lies a
    /// nanosecond after the one before at the least.
    pub(crate) fn stamp(&self) -> Instant {
        #[cfg(test)]
        if let Some(moved) = &self.moved {
            let mut last = moved
                .stamped
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = last.map_or(moved.now(), |last| {
                moved.now().max(last + Duration::from_nanos(1))
            });
            *last = Some(now);
            return now;
        }
        Instant::now()
    }

    /// How long ago `at` was, by this clock; nothing for a moment to come.
    pub(crate) fn since(&self, at: Instant) -> std::time::Duration {
        self.now().saturating_duration_since(at)
    }

    /// Waits until `due` by this clock.
    pub(crate) async fn sleep_until(&self, due: Instant) {
        #[cfg(test)]
        if let Some(moved) = &self.moved {
            let mut offset = moved.offset.subscribe();
            if offset
                .wait_for(|offset| moved.base + *offset >= due)
                .await
                .is_err()
            {
                std::future::pending::<()>().await;
            }
            return;
        }
        tokio::time::sleep_until(tokio::time::Instant::from_std(due)).await;
    }

    /// The link's task waits for nothing but this clock until `next` (`None`:
    /// not for it at all), its target `target` and what somebody wishes,
    /// having taken in every poke before `pokes`
    /// ([`pokes`](Self::pokes)). Nothing on the computer's clock.
    pub(crate) fn rests(
        &self,
        pokes: u64,
        next: Option<Instant>,
        target: Option<&super::SharplightTarget>,
    ) {
        #[cfg(test)]
        if let Some(moved) = &self.moved {
            moved.rest.send_replace(Some(Rest {
                pokes,
                next,
                target: target.map(super::SharplightTarget::fingerprint),
            }));
        }
        #[cfg(not(test))]
        let _ = (pokes, next, target);
    }

    /// The link's task is at work: it rests no more.
    pub(crate) fn wakes(&self) {
        #[cfg(test)]
        if let Some(moved) = &self.moved {
            moved.rest.send_replace(None);
        }
    }

    /// How many times somebody gave the link's task something to take in
    /// (a target, a wish, a move of this clock); read by the task before it
    /// looks whether anything came. Always 0 on the computer's clock.
    pub(crate) fn pokes(&self) -> u64 {
        #[cfg(test)]
        if let Some(moved) = &self.moved {
            return *moved.pokes.borrow();
        }
        0
    }

    /// Somebody gave the link's task something to take in, after handing
    /// it over.
    pub(crate) fn poked(&self) {
        #[cfg(test)]
        if let Some(moved) = &self.moved {
            moved.pokes.send_modify(|pokes| *pokes += 1);
        }
    }

    /// Waits until somebody pokes the link's task after the `pokes` it took
    /// in, so that it rests anew with what it took in since: the task may
    /// take in what was handed over before the poke that told of it. For
    /// ever on the computer's clock.
    pub(crate) async fn poked_after(&self, pokes: u64) {
        #[cfg(test)]
        if let Some(moved) = &self.moved {
            let mut seen = moved.pokes.subscribe();
            if seen.wait_for(|now| *now != pokes).await.is_ok() {
                return;
            }
        }
        let _ = pokes;
        std::future::pending::<()>().await;
    }
}

/// What the link's task said when it last began to wait.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rest {
    /// The pokes it had taken in.
    pub pokes: u64,
    /// The next moment it waits for on the clock.
    pub next: Option<Instant>,
    /// The target it waits with, by its fingerprint.
    pub target: Option<String>,
}

#[cfg(test)]
struct Moved {
    /// The computer's moment the clock began at.
    base: Instant,
    /// How far the test moved it.
    offset: watch::Sender<Duration>,
    rest: watch::Sender<Option<Rest>>,
    pokes: watch::Sender<u64>,
    /// The last moment [`LinkClock::stamp`] gave.
    stamped: std::sync::Mutex<Option<Instant>>,
}

#[cfg(test)]
impl Moved {
    fn now(&self) -> Instant {
        self.base + *self.offset.borrow()
    }
}

#[cfg(test)]
impl LinkClock {
    /// A clock that stands still until the test moves it.
    pub(crate) fn moved() -> Self {
        Self {
            moved: Some(Arc::new(Moved {
                base: Instant::now(),
                offset: watch::channel(Duration::ZERO).0,
                rest: watch::channel(None).0,
                pokes: watch::channel(0).0,
                stamped: std::sync::Mutex::new(None),
            })),
        }
    }

    fn moved_one(&self) -> &Moved {
        self.moved.as_deref().expect("a clock the test moves")
    }

    /// Moves the clock to `at`; never back.
    pub(crate) fn move_to(&self, at: Instant) {
        let moved = self.moved_one();
        moved.offset.send_modify(|offset| {
            *offset = (*offset).max(at.saturating_duration_since(moved.base));
        });
        self.poked();
    }

    /// What the link's task said when it last began to wait, if it waits.
    pub(crate) fn rest(&self) -> Option<Rest> {
        self.moved_one().rest.borrow().clone()
    }
}
