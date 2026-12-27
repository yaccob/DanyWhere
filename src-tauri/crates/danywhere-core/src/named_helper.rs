//! DanyWhere: a helper program somebody names in an environment variable,
//! to try one they built: `DANYWHERE_LLM_HOST` (the local model's) and
//! `DANYWHERE_LIVE_HOST` (the speech helper's). An installed DanyWhere
//! starts only the helpers it came with (user, 2026-12-05): whoever can set
//! a variable for it must not choose what it runs with its permissions
//! (microphone, Accessibility). So a variable counts only in a debug build
//! and in the test builds Dev and NoAX
//! ([`TEST_BUILD_IDENTIFIERS`]). This module only
//! decides that; where a helper is looked for beside it is
//! `local_llm::engine::sharplight_locations` and
//! `app_managers::live_host_locations` in the app.

use crate::test_audio::TEST_BUILD_IDENTIFIERS;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What a build makes of such a variable. The places a helper is looked for
/// take this and no bare path, so that none gets past [`Self::choose`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamedHelper {
    /// The variable isn't set, or is empty.
    NotSet,
    /// It is set in a build that starts only its own helpers.
    Ignored,
    /// The program to try, before the build's own.
    Program(PathBuf),
}

impl NamedHelper {
    /// What a build with the bundle identifier `identifier`, a debug build
    /// or not (`debug`), makes of the variable's `value`.
    pub fn choose(identifier: &str, debug: bool, value: Option<OsString>) -> NamedHelper {
        let Some(value) = value.filter(|value| !value.is_empty()) else {
            return NamedHelper::NotSet;
        };
        if debug || TEST_BUILD_IDENTIFIERS.contains(&identifier) {
            NamedHelper::Program(PathBuf::from(value))
        } else {
            NamedHelper::Ignored
        }
    }

    /// [`Self::choose`] for `variable` as this process has it, by its name
    /// or its old one; a variable that doesn't count is named in the log, by
    /// the name it is set by.
    pub fn read(identifier: &str, debug: bool, variable: &str) -> NamedHelper {
        let named = Self::choose(identifier, debug, crate::env_vars::env_var_os(variable));
        if named == NamedHelper::Ignored {
            let set_as = crate::env_vars::name_set(variable);
            log::warn!(
                "{set_as} is set but doesn't count: only a debug build and the test builds \
                 Dev and NoAX start a helper it names; this one starts its own"
            );
        }
        named
    }

    /// The program to look at before the build's own.
    pub fn program(&self) -> Option<&Path> {
        match self {
            NamedHelper::Program(program) => Some(program),
            NamedHelper::NotSet | NamedHelper::Ignored => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: &str = "com.pais.handy.dev";
    const NOAX: &str = "com.pais.handy.noax";
    const RELEASE: &str = "com.yaccob.danywhere";

    fn set(value: &str) -> Option<OsString> {
        Some(OsString::from(value))
    }

    #[test]
    fn a_release_ignores_the_variable() {
        // Handy's own identifier, one that only begins or ends like a test
        // build's, one in capitals and none at all are no test builds either.
        for identifier in [
            RELEASE,
            "com.pais.handy",
            "com.pais.handy.dev.x",
            "x.com.pais.handy.noax",
            "COM.PAIS.HANDY.DEV",
            "",
        ] {
            let named = NamedHelper::choose(identifier, false, set("/tmp/try/helper"));
            assert_eq!(named, NamedHelper::Ignored, "{identifier:?}");
            assert_eq!(named.program(), None, "{identifier:?}");
        }
    }

    #[test]
    fn a_debug_build_and_the_test_builds_take_the_program_it_names() {
        for (identifier, debug) in [
            (RELEASE, true),
            (DEV, true),
            (NOAX, true),
            (DEV, false),
            (NOAX, false),
        ] {
            let named = NamedHelper::choose(identifier, debug, set("/tmp/try/helper"));
            assert_eq!(
                named.program(),
                Some(Path::new("/tmp/try/helper")),
                "{identifier}, debug: {debug}"
            );
        }
    }

    #[test]
    fn a_variable_not_set_or_empty_names_nothing_in_any_build() {
        for identifier in [RELEASE, DEV, NOAX] {
            for debug in [false, true] {
                for value in [None, set("")] {
                    assert_eq!(
                        NamedHelper::choose(identifier, debug, value),
                        NamedHelper::NotSet
                    );
                }
            }
        }
    }

    /// What `read` logs for a variable of this test's own.
    fn logged(identifier: &str, debug: bool, variable: &str) -> Vec<(log::Level, String)> {
        crate::log_capture::start();
        let before = crate::log_capture::mine_with_level().len();
        NamedHelper::read(identifier, debug, variable);
        crate::log_capture::mine_with_level().split_off(before)
    }

    #[test]
    fn a_release_says_in_the_log_that_the_variable_does_not_count() {
        // Set by its old name too, the one the person finds where they set it.
        for (variable, set_as) in [
            ("DANYWHERE_TEST_NAMED_HELPER", "DANYWHERE_TEST_NAMED_HELPER"),
            ("DANYWHERE_TEST_OLD_HELPER", "HANDY_TEST_OLD_HELPER"),
        ] {
            std::env::set_var(set_as, "/tmp/try/helper");
            let release = logged(RELEASE, false, variable);
            let dev = logged(DEV, false, variable);
            std::env::remove_var(set_as);
            assert_eq!(release.len(), 1, "{release:?}");
            let (level, line) = &release[0];
            assert_eq!(*level, log::Level::Warn);
            assert!(
                line.starts_with(&format!("{set_as} is set but doesn't count")),
                "{line}"
            );
            assert!(!line.contains("/tmp/try"), "no path in the log: {line}");
            assert_eq!(dev, vec![], "a build it counts in has nothing to say");
        }
        assert_eq!(
            logged(RELEASE, false, "DANYWHERE_TEST_HELPER_UNSET"),
            vec![]
        );
    }
}
