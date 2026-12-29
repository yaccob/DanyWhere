//! Which of the two runs decides a dictation, chosen once, as the app starts:
//! never while one runs. [`DecidedBy::BY_DEFAULT`] is the one line that says
//! it for every build; `DANYWHERE_BY_RULES` says otherwise for one start, in
//! an installed release too, which is the way back without a new build.
//!
//! The core reads no variable: the app hands over what it chose
//! ([`DecidedBy::decides`]) before anything reads the settings, since a
//! workflow is read complete where the rules decide
//! (`workflow::complete::switched_on`), and the page, the checks and the
//! picture then have the one that runs.

use std::ffi::OsStr;
use std::sync::OnceLock;

use crate::test_audio::TEST_BUILD_IDENTIFIERS;

/// Who decides what a key does to a dictation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecidedBy {
    /// The coordinator alone.
    Coordinator,
    /// The coordinator, and the run by the workflow's rules reckons beside
    /// it and says in the log where it would have gone otherwise.
    CoordinatorBesideRules,
    /// The run by the workflow's rules.
    Rules,
}

static CHOSEN: OnceLock<DecidedBy> = OnceLock::new();

impl DecidedBy {
    /// Who decides where nobody says otherwise, in every build: the one line
    /// that hands the dictations to the other run.
    pub const BY_DEFAULT: Self = Self::Rules;

    /// The variable that says otherwise for one start: `1` the rules, `0`
    /// the coordinator.
    pub const VARIABLE: &str = "DANYWHERE_BY_RULES";

    /// What a build with the bundle identifier `identifier`, a debug build
    /// or not (`debug`), makes of the variable's `value`.
    pub fn choose(identifier: &str, debug: bool, value: Option<&OsStr>) -> Self {
        Self::choose_from(Self::BY_DEFAULT, identifier, debug, value)
    }

    /// [`Self::choose`] with `by_default` for [`Self::BY_DEFAULT`]. Where
    /// that is the coordinator, a test build has the rules reckon beside it.
    fn choose_from(by_default: Self, identifier: &str, debug: bool, value: Option<&OsStr>) -> Self {
        match value.and_then(OsStr::to_str).map(str::trim) {
            Some("1") => Self::Rules,
            Some("0") => Self::Coordinator,
            _ if by_default == Self::Coordinator
                && (debug || TEST_BUILD_IDENTIFIERS.contains(&identifier)) =>
            {
                Self::CoordinatorBesideRules
            }
            _ => by_default,
        }
    }

    /// Hands over that this one decides, once, at the app's start before the
    /// settings are first read.
    pub fn decides(self) {
        if CHOSEN.set(self).is_err() {
            log::warn!("Who decides a dictation was handed over twice; keeping the first");
        }
    }

    /// Who decides since the start; where nobody handed it over (tests, the
    /// server program), [`Self::BY_DEFAULT`].
    pub fn chosen() -> Self {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(chosen) = testing::on_this_thread() {
            return chosen;
        }
        CHOSEN.get().copied().unwrap_or(Self::BY_DEFAULT)
    }
}

/// Another choice for one test.
#[cfg(any(test, feature = "test-support"))]
mod testing {
    use std::cell::Cell;

    use super::DecidedBy;

    thread_local!(static CHOSEN: Cell<Option<DecidedBy>> = const { Cell::new(None) });

    pub(super) fn on_this_thread() -> Option<DecidedBy> {
        CHOSEN.get()
    }

    /// Whoever decided on this thread before does again once this goes, after
    /// a test that panics, too.
    pub struct Back(Option<DecidedBy>);

    impl Drop for Back {
        fn drop(&mut self) {
            CHOSEN.set(self.0);
        }
    }

    impl DecidedBy {
        /// It is on this thread as where this one was chosen, until what this
        /// gives back goes.
        #[must_use]
        pub fn decides_here(self) -> Back {
            Back(CHOSEN.replace(Some(self)))
        }

        /// Runs `check` on this thread as it is where this one was chosen.
        pub fn while_it_decides<T>(self, check: impl FnOnce() -> T) -> T {
            let _back = self.decides_here();
            check()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DecidedBy::*;
    use super::*;

    const INSTALLED: &str = "net.example.release";

    fn choose(by_default: DecidedBy, build: (&str, bool), value: Option<&str>) -> DecidedBy {
        DecidedBy::choose_from(by_default, build.0, build.1, value.map(OsStr::new))
    }

    #[test]
    fn an_installed_release_goes_by_the_variable_else_by_the_default() {
        let installed =
            |value: Option<&str>| DecidedBy::choose(INSTALLED, false, value.map(OsStr::new));
        assert_eq!(installed(Some("1")), Rules);
        assert_eq!(installed(Some(" 1 ")), Rules);
        assert_eq!(installed(Some("0")), Coordinator);
        for value in [None, Some(""), Some("yes"), Some("2")] {
            assert_eq!(installed(value), DecidedBy::BY_DEFAULT, "{value:?}");
        }
    }

    #[test]
    fn a_test_build_has_the_rules_reckon_beside_the_coordinator() {
        for build in [(TEST_BUILD_IDENTIFIERS[0], false), (INSTALLED, true)] {
            assert_eq!(choose(Coordinator, build, Some("1")), Rules);
            assert_eq!(choose(Coordinator, build, Some("0")), Coordinator);
            assert_eq!(choose(Coordinator, build, None), CoordinatorBesideRules);
        }
    }

    #[test]
    fn with_the_rules_as_the_default_every_build_goes_by_them_and_back() {
        let dev = TEST_BUILD_IDENTIFIERS[0];
        for build in [(INSTALLED, false), (dev, false), (INSTALLED, true)] {
            assert_eq!(choose(Rules, build, None), Rules, "{build:?}");
            assert_eq!(choose(Rules, build, Some("1")), Rules, "{build:?}");
            assert_eq!(choose(Rules, build, Some("0")), Coordinator, "{build:?}");
        }
    }
}
