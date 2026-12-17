//! When the link asks its server by itself ([`Rhythm`]): how long it waits
//! after an ask, and when it forgets a failure nothing asks about any more.

use std::time::{Duration, Instant};

use super::{
    Status, ASK_GAP, FRESH_FOR_USE, MAP_EVERY, MODELS_LIMIT, RETRY_AFTER_USE, RETRY_FIRST,
    RETRY_MAX,
};

/// When the link asks the server for its model list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rhythm {
    /// How often it asks by itself a server that answered, refused the key
    /// or ended the sign-in, or whose offer it knows; `None`, the app's:
    /// never, only with a reason.
    pub every: Option<Duration>,
    /// How long it waits after an ask that failed; each failure in a row
    /// doubles the wait, up to [`retry_max`](Self::retry_max).
    pub retry_first: Duration,
    /// The longest wait between two asks while it reaches no server.
    pub retry_max: Duration,
    /// The least time between two asks that a look asked for
    /// ([`SharplightClient::look`], the same server set again).
    pub gap: Duration,
    /// How old the last ask may be for a dictation that is about to use the
    /// server ([`SharplightClient::before_use`]): older, and the link asks
    /// at once, which opens a connection the dictation then finds open.
    pub fresh_for_use: Duration,
    /// How often it reads the map again while the server answers
    /// ([`MAP_EVERY`]).
    pub map_every: Duration,
    /// How long after one look a next one still belongs to it
    /// ([`LOOK_SPAN`]).
    pub look_span: Duration,
    /// How often the link looks at the sign-in's dates
    /// ([`SIGN_IN_CHECK`]).
    pub sign_in_check: Duration,
    /// The longest wait between two asks while somebody looks in front and
    /// the server doesn't let the person in yet ([`UNLOCK_LOOK_EVERY`]).
    pub unlock_look: Duration,
    /// How long one ask for the model list may take ([`MODELS_LIMIT`]).
    pub models_limit: Duration,
    /// How long after a dictation's start the link retries by itself a
    /// server that wasn't reached or was busy ([`RETRY_AFTER_USE`]).
    pub after_use: Duration,
}

/// The longest wait between two asks while somebody looks at the page
/// Server or the onboarding in front and the server doesn't let the person
/// in yet (`BearerFault::NotUnlocked`): the sign-in asks the identity
/// provider again after its own pause of a minute (`REFUSED_PAUSE` in the
/// app), so the person who waits in front of the page hears "You're in"
/// within about a minute, not after the retry rhythm's five.
pub const UNLOCK_LOOK_EVERY: Duration = Duration::from_secs(60);

/// How long after one look ([`SharplightClient::look`]) a next one still
/// belongs to it: the page Server and the onboarding ask every two or three
/// seconds while they are shown.
pub const LOOK_SPAN: Duration = Duration::from_secs(15);

/// How often the link looks whether a sign-in has run its time, from its
/// dates alone ([`BearerSource::ended`]).
pub const SIGN_IN_CHECK: Duration = Duration::from_secs(60 * 60);

impl Rhythm {
    /// The app's rhythm.
    pub const APP: Self = Self {
        every: None,
        retry_first: RETRY_FIRST,
        retry_max: RETRY_MAX,
        gap: ASK_GAP,
        fresh_for_use: FRESH_FOR_USE,
        map_every: MAP_EVERY,
        look_span: LOOK_SPAN,
        sign_in_check: SIGN_IN_CHECK,
        unlock_look: UNLOCK_LOOK_EVERY,
        models_limit: MODELS_LIMIT,
        after_use: RETRY_AFTER_USE,
    };

    /// How long to wait after `failures` asks in a row that failed (at
    /// least one): the first wait, doubled for each failure after the first,
    /// and never longer than the longest.
    pub(super) fn retry_after(&self, failures: u32) -> Duration {
        let doublings = failures.saturating_sub(1).min(16);
        self.retry_first
            .saturating_mul(1 << doublings)
            .min(self.retry_max.max(self.retry_first))
    }

    /// Every wait `every`, for the tests.
    #[cfg(test)]
    pub(super) fn every(every: Duration) -> Self {
        Self {
            every: Some(every),
            retry_first: every,
            retry_max: every,
            gap: Duration::ZERO,
            fresh_for_use: every,
            map_every: MAP_EVERY,
            look_span: LOOK_SPAN,
            sign_in_check: every,
            unlock_look: every,
            models_limit: MODELS_LIMIT,
            after_use: RETRY_AFTER_USE,
        }
    }

    /// This rhythm `factor` times faster, for the tests: the app's five
    /// minutes are 300 ms at a factor of 1000. The model list's limit stays
    /// as it is.
    #[cfg(any(test, feature = "test-support"))]
    pub fn faster(self, factor: u32) -> Self {
        Self {
            every: self.every.map(|every| every / factor),
            retry_first: self.retry_first / factor,
            retry_max: self.retry_max / factor,
            gap: self.gap / factor,
            fresh_for_use: self.fresh_for_use / factor,
            map_every: self.map_every / factor,
            look_span: self.look_span / factor,
            sign_in_check: self.sign_in_check / factor,
            unlock_look: self.unlock_look / factor,
            // A model list on this computer's own stub takes a few
            // milliseconds already: a test that wants it shorter says so.
            models_limit: self.models_limit,
            after_use: self.after_use / factor,
        }
    }
}

/// How long the link waits after an ask that left it in `status`, before it
/// asks again by itself (`None`: only with a reason), with or without a
/// `known` offer of its target, and `used` when a dictation's start last
/// said it is about to use the server: a server that start didn't reach or
/// found busy is retried until the rhythm's `after_use` from it is over.
pub(super) fn wait_after(
    rhythm: &Rhythm,
    status: &Status,
    known: bool,
    used: Option<Instant>,
) -> Option<Duration> {
    if !known && status.retries() {
        return Some(rhythm.retry_after(status.failures));
    }
    if let (true, Some(used), Some(asked)) = (status.away(), used, status.asked_at) {
        let retry = rhythm.retry_after(status.failures);
        if asked + retry <= used + rhythm.after_use {
            return Some(retry);
        }
    }
    rhythm.every
}

/// When the link, left in `status` by its last ask, forgets that the server
/// wasn't reached or was busy, where the server's offer is `known` (`None`:
/// nothing to forget): the rhythm's `after_use` after the dictation's start
/// that ask was made for (`used`), when the retries end, else as long after
/// the ask. Nothing asks from then on, so the failure says nothing of the
/// server any more, and a line that went on warning would keep a person from
/// dictating long after the server is back. A refused key and an ended
/// sign-in stay.
pub(super) fn forgotten_at(
    rhythm: &Rhythm,
    status: &Status,
    known: bool,
    used: Option<Instant>,
) -> Option<Instant> {
    let asked = status.asked_at.filter(|_| known && status.away())?;
    // An ask made once the retries ended (a look's, at their end) is
    // forgotten as long after itself. On the computer's clock every ask
    // ends after the moment it began at; on a clock that stands still
    // while it is under way, as a test's does, `<=` would have it asked
    // again at once, for ever.
    let retries_end = used
        .map(|used| used + rhythm.after_use)
        .filter(|ends| asked < *ends);
    Some(retries_end.unwrap_or(asked + rhythm.after_use))
}
