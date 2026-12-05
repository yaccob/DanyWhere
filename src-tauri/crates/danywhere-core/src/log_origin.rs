//! DanyWhere: which log records the log file takes, by where they come from.
//!
//! The log file is what a user attaches to a bug report, so it must hold no
//! dictated text, no prompt and no word list. DanyWhere's own lines see to
//! that themselves (`redaction`); a library's lines don't: one that types
//! text for DanyWhere may log that text at Debug. So the file takes Debug and
//! Trace only from DanyWhere's own crates and a library's lines from
//! [`THIRD_PARTY_LEVEL`] up, whatever the "Log Level" setting says.

use log::{Level, LevelFilter};

/// The level from which the log file takes a library's lines.
pub const THIRD_PARTY_LEVEL: LevelFilter = LevelFilter::Warn;

/// DanyWhere's variable that lets libraries' lines into the log file from
/// another level (`debug`, `trace`, …), for a search that needs them. Such a
/// file may hold dictated text and is not for sharing.
pub const THIRD_PARTY_LEVEL_ENV: &str = "DANYWHERE_LOG_THIRD_PARTY";

/// The target under which the app logs again what the transcription worker
/// process logged; the worker's own target follows after `::`
/// ([`worker_target`]). A line of the worker's native libraries has the
/// target alone.
pub const WORKER_TARGET: &str = "transcribe_worker";

/// Where a log record comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// One of DanyWhere's own crates.
    Own,
    /// A library, or anything else that isn't DanyWhere's own code.
    ThirdParty,
}

/// The target of a record the worker logged under `target`, as the app logs
/// it again.
pub fn worker_target(target: &str) -> String {
    format!("{WORKER_TARGET}::{target}")
}

/// Where a record with `target` comes from. A record's target is its module
/// path unless the call names one, so it starts with the crate's name;
/// DanyWhere's crates are `danywhere` and those named `danywhere_…`.
pub fn origin_of(target: &str) -> Origin {
    // The worker's records carry their own target after the worker's.
    let target = match target.strip_prefix(WORKER_TARGET) {
        Some(rest) => match rest.strip_prefix("::") {
            Some(own_target) => own_target,
            None => return Origin::ThirdParty,
        },
        None => target,
    };
    let krate = target.split("::").next().unwrap_or_default();
    if krate == "danywhere" || krate.starts_with("danywhere_") {
        Origin::Own
    } else {
        Origin::ThirdParty
    }
}

/// Whether the log file takes a record of `level` with `target`, while the
/// "Log Level" setting is `file_level` and libraries are let in from
/// `third_party_level` ([`THIRD_PARTY_LEVEL`] unless the user asked for
/// more, [`third_party_level_from`]).
pub fn file_takes(
    level: Level,
    target: &str,
    file_level: LevelFilter,
    third_party_level: LevelFilter,
) -> bool {
    level <= file_level
        && match origin_of(target) {
            Origin::Own => true,
            Origin::ThirdParty => level <= third_party_level,
        }
}

/// The level libraries are let in from, given the value of
/// [`THIRD_PARTY_LEVEL_ENV`]: the level it names, else [`THIRD_PARTY_LEVEL`].
pub fn third_party_level_from(value: Option<&str>) -> LevelFilter {
    value
        .and_then(|value| value.trim().parse::<LevelFilter>().ok())
        .unwrap_or(THIRD_PARTY_LEVEL)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DanyWhere's seven crates and the binary, as their records name them.
    const OWN_TARGETS: [&str; 9] = [
        "danywhere",
        "danywhere::main",
        "danywhere_app_lib",
        "danywhere_app_lib::actions",
        "danywhere_core::dictation_flow",
        "danywhere_platform::input",
        "danywhere_audio::recorder",
        "danywhere_transcription::engine_supervisor::supervisor",
        "danywhere_storage::history",
    ];

    /// Libraries DanyWhere uses, among them the one that logs typed text.
    const THIRD_PARTY_TARGETS: [&str; 12] = [
        "enigo",
        "enigo::platform::win_impl",
        "enigo::platform::linux",
        "reqwest::connect",
        "hyper_util::client::legacy::pool",
        "tauri::manager",
        "tauri_plugin_updater::updater",
        "arboard::platform::linux",
        "webview",
        "webview:log@http://localhost/assets/index.js:1:1",
        "",
        "danywhereelse::imitation",
    ];

    #[test]
    fn danywheres_own_crates_are_own() {
        for target in OWN_TARGETS {
            assert_eq!(origin_of(target), Origin::Own, "{target}");
        }
    }

    #[test]
    fn libraries_are_third_party() {
        for target in THIRD_PARTY_TARGETS {
            assert_eq!(origin_of(target), Origin::ThirdParty, "{target}");
        }
    }

    /// The worker's records keep their origin on the way through the app: its
    /// own code stays own, its libraries and its native output don't.
    #[test]
    fn a_worker_record_has_the_origin_of_its_own_target() {
        assert_eq!(
            origin_of(&worker_target("danywhere_transcription::worker")),
            Origin::Own
        );
        assert_eq!(
            origin_of(&worker_target("transcribe_cpp::engine")),
            Origin::ThirdParty
        );
        assert_eq!(origin_of(WORKER_TARGET), Origin::ThirdParty);
        assert_eq!(origin_of("transcribe_worker::"), Origin::ThirdParty);
    }

    /// The fault of 0.9.0: with the factory log level, Debug, the library
    /// that types a dictation wrote it into the file.
    #[test]
    fn the_file_takes_no_debug_line_of_a_library_at_the_factory_level() {
        for target in THIRD_PARTY_TARGETS {
            for level in [Level::Trace, Level::Debug, Level::Info] {
                assert!(
                    !file_takes(level, target, LevelFilter::Debug, THIRD_PARTY_LEVEL),
                    "{target} at {level}"
                );
            }
        }
    }

    #[test]
    fn the_file_takes_no_library_line_below_warn_at_any_log_level() {
        for file_level in [
            LevelFilter::Trace,
            LevelFilter::Debug,
            LevelFilter::Info,
            LevelFilter::Warn,
            LevelFilter::Error,
        ] {
            for level in [Level::Trace, Level::Debug, Level::Info] {
                assert!(
                    !file_takes(level, "enigo", file_level, THIRD_PARTY_LEVEL),
                    "{level} at file level {file_level}"
                );
            }
        }
    }

    #[test]
    fn the_file_takes_a_librarys_warnings_and_errors() {
        for level in [Level::Warn, Level::Error] {
            assert!(file_takes(
                level,
                "enigo",
                LevelFilter::Debug,
                THIRD_PARTY_LEVEL
            ));
        }
        // The "Log Level" setting still caps them.
        assert!(!file_takes(
            Level::Warn,
            "enigo",
            LevelFilter::Error,
            THIRD_PARTY_LEVEL
        ));
        assert!(!file_takes(
            Level::Error,
            "enigo",
            LevelFilter::Off,
            THIRD_PARTY_LEVEL
        ));
    }

    /// The user's search for a fault loses nothing of DanyWhere's own lines.
    #[test]
    fn the_file_takes_danywheres_own_lines_as_the_log_level_says() {
        for target in OWN_TARGETS {
            assert!(file_takes(
                Level::Debug,
                target,
                LevelFilter::Debug,
                THIRD_PARTY_LEVEL
            ));
            assert!(file_takes(
                Level::Trace,
                target,
                LevelFilter::Trace,
                THIRD_PARTY_LEVEL
            ));
            assert!(!file_takes(
                Level::Trace,
                target,
                LevelFilter::Debug,
                THIRD_PARTY_LEVEL
            ));
            assert!(!file_takes(
                Level::Debug,
                target,
                LevelFilter::Info,
                THIRD_PARTY_LEVEL
            ));
        }
    }

    /// Asked for with [`THIRD_PARTY_LEVEL_ENV`], libraries get in from a
    /// lower level, never past the "Log Level" setting.
    #[test]
    fn a_library_gets_in_from_the_level_the_user_asked_for() {
        assert!(file_takes(
            Level::Debug,
            "enigo",
            LevelFilter::Debug,
            LevelFilter::Debug
        ));
        assert!(!file_takes(
            Level::Trace,
            "enigo",
            LevelFilter::Trace,
            LevelFilter::Debug
        ));
        assert!(!file_takes(
            Level::Debug,
            "enigo",
            LevelFilter::Info,
            LevelFilter::Trace
        ));
    }

    #[test]
    fn libraries_get_in_from_warn_unless_the_variable_names_a_level() {
        assert_eq!(THIRD_PARTY_LEVEL, LevelFilter::Warn);
        for value in [
            None,
            Some(""),
            Some("  "),
            Some("1"),
            Some("yes"),
            Some("all"),
        ] {
            assert_eq!(
                third_party_level_from(value),
                LevelFilter::Warn,
                "{value:?}"
            );
        }
        for (value, level) in [
            ("trace", LevelFilter::Trace),
            ("debug", LevelFilter::Debug),
            (" Debug ", LevelFilter::Debug),
            ("INFO", LevelFilter::Info),
            ("warn", LevelFilter::Warn),
            ("error", LevelFilter::Error),
            ("off", LevelFilter::Off),
        ] {
            assert_eq!(third_party_level_from(Some(value)), level, "{value}");
        }
    }
}
