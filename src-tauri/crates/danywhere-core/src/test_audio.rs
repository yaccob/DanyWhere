//! DanyWhere: a switch of the local test builds (Dev and NoAX): a dictation
//! takes its audio from a file instead of the microphone, so a scripted
//! check needs neither the microphone nor quiet in the room (user,
//! 2026-12-04). This module only decides whether the switch is honoured;
//! the audio adapter plays the file (`danywhere_audio::test_audio`).
//!
//! Only the test builds honour it. They are told apart by the bundle
//! identifiers the sidecar's `tools/branding/build.sh` gives them; the
//! release and every other build ignore the switch.
//!
//! Once a test build has the switch set, the microphone is never opened:
//! a value that can't name a file makes every recording fail instead. A
//! fallback to the microphone would record the room, a plausible but wrong
//! result for a check that counts on the file.

use std::ffi::OsString;
use std::path::PathBuf;

/// The environment variable: the absolute path of an audio file in any
/// format the decoder reads (WAV, Opus, …).
pub const TEST_AUDIO_FILE_ENV: &str = "DANYWHERE_TEST_AUDIO_FILE";

/// The bundle identifiers of the builds that honour the switch: DanyWhere
/// Dev and DanyWhere NoAX.
pub const TEST_BUILD_IDENTIFIERS: [&str; 2] = ["com.pais.handy.dev", "com.pais.handy.noax"];

/// Where a build's dictations take their audio from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestAudio {
    /// The switch isn't set, or is empty: the microphone.
    Off,
    /// The switch is set in a build that is no test build: ignored, the
    /// microphone.
    Ignored,
    /// A test build with an absolute path: that file, never the microphone.
    File(PathBuf),
    /// A test build with a value that names no file (a relative path, which
    /// an app started by `open` would look up in `/`): no audio at all,
    /// never the microphone. `value` is what was set.
    Unusable { value: String },
}

impl TestAudio {
    /// What a build with `identifier` does with the switch's `value`.
    pub fn choose(identifier: &str, value: Option<OsString>) -> TestAudio {
        let Some(value) = value.filter(|value| !value.is_empty()) else {
            return TestAudio::Off;
        };
        if !TEST_BUILD_IDENTIFIERS.contains(&identifier) {
            return TestAudio::Ignored;
        }
        let path = PathBuf::from(&value);
        if path.is_absolute() {
            TestAudio::File(path)
        } else {
            TestAudio::Unusable {
                value: value.to_string_lossy().into_owned(),
            }
        }
    }

    /// Whether recordings may open the microphone: not once a test build
    /// has the switch set.
    pub fn uses_microphone(&self) -> bool {
        matches!(self, TestAudio::Off | TestAudio::Ignored)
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

    /// An absolute path on the system the tests run on (on Windows a path
    /// without a drive letter is not absolute).
    fn absolute(file: &str) -> String {
        if cfg!(windows) {
            format!(r"C:\tmp\{file}")
        } else {
            format!("/tmp/{file}")
        }
    }

    #[test]
    fn without_the_switch_every_build_records_the_microphone() {
        for identifier in [DEV, NOAX, RELEASE] {
            assert_eq!(TestAudio::choose(identifier, None), TestAudio::Off);
            assert_eq!(TestAudio::choose(identifier, set("")), TestAudio::Off);
        }
        assert!(TestAudio::Off.uses_microphone());
    }

    #[test]
    fn dev_takes_the_file_instead_of_the_microphone() {
        let path = absolute("dictation.wav");
        let choice = TestAudio::choose(DEV, set(&path));
        assert_eq!(choice, TestAudio::File(PathBuf::from(&path)));
        assert!(!choice.uses_microphone());
    }

    #[test]
    fn noax_takes_the_file_instead_of_the_microphone() {
        let path = absolute("dictation.opus");
        assert_eq!(
            TestAudio::choose(NOAX, set(&path)),
            TestAudio::File(PathBuf::from(&path))
        );
    }

    #[test]
    fn the_release_ignores_the_switch() {
        let choice = TestAudio::choose(RELEASE, set("/tmp/dictation.wav"));
        assert_eq!(choice, TestAudio::Ignored);
        assert!(choice.uses_microphone());
    }

    #[test]
    fn builds_that_are_not_test_builds_ignore_the_switch() {
        // Handy's own identifier, a Dev identifier with something added,
        // and none at all.
        for identifier in ["com.pais.handy", "com.pais.handy.dev.x", ""] {
            assert_eq!(
                TestAudio::choose(identifier, set("/tmp/dictation.wav")),
                TestAudio::Ignored,
                "{identifier:?}"
            );
        }
    }

    #[test]
    fn a_relative_path_never_falls_back_to_the_microphone() {
        let choice = TestAudio::choose(DEV, set("dictation.wav"));
        assert_eq!(
            choice,
            TestAudio::Unusable {
                value: "dictation.wav".to_string()
            }
        );
        assert!(!choice.uses_microphone());
    }
}
