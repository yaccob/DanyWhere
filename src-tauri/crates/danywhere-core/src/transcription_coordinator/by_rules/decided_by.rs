//! Which of the two runs decides a dictation, chosen once, as the app starts:
//! never while one runs. The way back is the variable left out.

use std::ffi::OsStr;

use crate::test_audio::TEST_BUILD_IDENTIFIERS;

/// Who decides what a key does to a dictation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DecidedBy {
    /// The coordinator alone.
    #[default]
    Coordinator,
    /// The coordinator, and the run by the workflow's rules reckons beside
    /// it and says in the log where it would have gone otherwise.
    CoordinatorBesideRules,
    /// The run by the workflow's rules.
    Rules,
}

impl DecidedBy {
    /// The variable a test build is told by that the rules decide.
    pub const VARIABLE: &str = "DANYWHERE_BY_RULES";

    /// What a build with the bundle identifier `identifier`, a debug build
    /// or not (`debug`), makes of the variable's `value`. An installed
    /// release goes by the coordinator, whatever is set.
    pub fn choose(identifier: &str, debug: bool, value: Option<&OsStr>) -> Self {
        if !debug && !TEST_BUILD_IDENTIFIERS.contains(&identifier) {
            return Self::Coordinator;
        }
        match value.and_then(OsStr::to_str).map(str::trim) {
            Some("1") => Self::Rules,
            Some("0") => Self::Coordinator,
            _ => Self::CoordinatorBesideRules,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_test_build_lets_the_rules_decide() {
        let choose = |identifier, debug, value: Option<&str>| {
            DecidedBy::choose(identifier, debug, value.map(OsStr::new))
        };
        let dev = TEST_BUILD_IDENTIFIERS[0];
        for value in [None, Some("1"), Some("0"), Some("")] {
            let release = choose("net.example.release", false, value);
            assert_eq!(release, DecidedBy::Coordinator, "{value:?}");
        }
        for (identifier, debug) in [(dev, false), ("net.example.release", true)] {
            assert_eq!(choose(identifier, debug, Some("1")), DecidedBy::Rules);
            assert_eq!(choose(identifier, debug, Some("0")), DecidedBy::Coordinator);
            let left_out = choose(identifier, debug, None);
            assert_eq!(left_out, DecidedBy::CoordinatorBesideRules);
        }
    }
}
