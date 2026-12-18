//! The app's log levels: the file log's level (the "Log Level" setting),
//! whether records reach the debug panel's live log viewer, and the
//! console's filter from RUST_LOG (moved out of lib.rs, phase 4 of the
//! backend rework).

use env_filter::Builder as EnvFilterBuilder;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

// Global atomic to store the file log level filter
// We use u8 to store the log::LevelFilter as a number
pub static FILE_LOG_LEVEL: AtomicU8 = AtomicU8::new(log::LevelFilter::Debug as u8);

/// When `true`, log records are also forwarded to the webview via the
/// `log://log` event for the debug panel's live log viewer. Gated on debug
/// mode — the live log viewer is its only consumer and only exists in debug
/// mode — so normal runs never broadcast log records (which can include file
/// paths or transcribed text) onto the frontend event bus. Synced at startup
/// and whenever debug mode is toggled (see `commands::app_settings::change_debug_mode_setting`).
pub static WEBVIEW_LOG_STREAMING: AtomicBool = AtomicBool::new(false);

/// DanyWhere: the level from which the log file takes a library's lines
/// (`danywhere_core::log_origin`): Warn, unless the variable
/// `DANYWHERE_LOG_THIRD_PARTY` names another level at the start
/// ([`init_third_party_level`]).
pub static THIRD_PARTY_LOG_LEVEL: AtomicU8 = AtomicU8::new(log::LevelFilter::Warn as u8);

/// Reads `DANYWHERE_LOG_THIRD_PARTY` once, at the start.
pub(crate) fn init_third_party_level() {
    use danywhere_core::log_origin::{third_party_level_from, THIRD_PARTY_LEVEL_ENV};
    let level =
        third_party_level_from(danywhere_core::env_vars::env_var(THIRD_PARTY_LEVEL_ENV).as_deref());
    THIRD_PARTY_LOG_LEVEL.store(level as u8, Ordering::Relaxed);
}

/// Whether the log file, and the debug panel's live log viewer, take a
/// record with `metadata`: the "Log Level" setting for DanyWhere's own lines,
/// and no line of a library below [`THIRD_PARTY_LOG_LEVEL`]
/// (`danywhere_core::log_origin::file_takes`).
pub(crate) fn file_takes(metadata: &log::Metadata) -> bool {
    !held(metadata)
        && danywhere_core::log_origin::file_takes(
            metadata.level(),
            metadata.target(),
            level_filter_from_u8(FILE_LOG_LEVEL.load(Ordering::Relaxed)),
            level_filter_from_u8(THIRD_PARTY_LOG_LEVEL.load(Ordering::Relaxed)),
        )
}

/// DanyWhere: whether this thread holds a record with `metadata` while a
/// press may be a key typed as such (`danywhere_core::tapped_key_log`): no
/// target takes it, [`keep_if_held`] kept it.
pub(crate) fn held(metadata: &log::Metadata) -> bool {
    danywhere_core::tapped_key_log::holds(metadata.level())
}

/// DanyWhere: keeps `message` of `record` while this thread holds it
/// ([`held`]), to be written out once the press is a hold or forgotten at
/// its tap; called once per record, before the targets filter it.
pub(crate) fn keep_if_held(record: &log::Record, message: &std::fmt::Arguments) {
    if held(record.metadata()) {
        danywhere_core::tapped_key_log::keep(record.level(), record.target(), message.to_string());
    }
}

/// DanyWhere (user, 2026-12-12, 284 a): a line of the log as the log
/// plugin writes it, `[date][time][target][LEVEL] message`, in UTC as
/// before, its time to the millisecond, so that the steps of one dictation
/// can be told apart.
pub(crate) fn line(
    at: chrono::DateTime<chrono::Utc>,
    level: log::Level,
    target: &str,
    message: &std::fmt::Arguments,
) -> String {
    format!(
        "{}[{target}][{level}] {message}",
        at.format("[%Y-%m-%d][%H:%M:%S%.3f]")
    )
}

pub(crate) fn level_filter_from_u8(value: u8) -> log::LevelFilter {
    match value {
        0 => log::LevelFilter::Off,
        1 => log::LevelFilter::Error,
        2 => log::LevelFilter::Warn,
        3 => log::LevelFilter::Info,
        4 => log::LevelFilter::Debug,
        5 => log::LevelFilter::Trace,
        _ => log::LevelFilter::Trace,
    }
}

pub(crate) fn build_console_filter() -> env_filter::Filter {
    let mut builder = EnvFilterBuilder::new();

    match std::env::var("RUST_LOG") {
        Ok(spec) if !spec.trim().is_empty() => {
            if let Err(err) = builder.try_parse(&spec) {
                log::warn!(
                    "Ignoring invalid RUST_LOG value '{}': {}. Falling back to info-level console logging",
                    spec,
                    err
                );
                builder.filter_level(log::LevelFilter::Info);
            }
        }
        _ => {
            builder.filter_level(log::LevelFilter::Info);
        }
    }

    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::{Level, MetadataBuilder};

    /// DanyWhere (user, 2026-12-12, 284 a): the time to the millisecond.
    #[test]
    fn a_line_says_its_time_to_the_millisecond() {
        use chrono::TimeZone;
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 12, 12, 12, 5, 7)
            .unwrap()
            + chrono::Duration::milliseconds(45);
        assert_eq!(
            line(
                at,
                log::Level::Info,
                "danywhere_app_lib::actions",
                &format_args!("Post-processing answered after {} ms", 5676)
            ),
            "[2026-12-12][12:05:07.045][danywhere_app_lib::actions][INFO] Post-processing answered after 5676 ms"
        );
    }

    fn metadata(level: Level, target: &str) -> log::Metadata<'_> {
        MetadataBuilder::new().level(level).target(target).build()
    }

    /// With the factory levels (Debug for the file, Warn for libraries), the
    /// file takes DanyWhere's Debug lines and a library's warnings, never a
    /// library's Debug line, such as the text a typing library logs.
    #[test]
    fn the_file_takes_own_debug_lines_and_no_library_debug_line() {
        assert_eq!(
            FILE_LOG_LEVEL.load(Ordering::Relaxed),
            log::LevelFilter::Debug as u8
        );
        assert_eq!(
            THIRD_PARTY_LOG_LEVEL.load(Ordering::Relaxed),
            log::LevelFilter::Warn as u8
        );
        assert!(file_takes(&metadata(
            Level::Debug,
            "danywhere_app_lib::actions"
        )));
        assert!(file_takes(&metadata(
            Level::Debug,
            "danywhere_core::dictation_flow"
        )));
        assert!(!file_takes(&metadata(
            Level::Trace,
            "danywhere_core::dictation_flow"
        )));
        assert!(!file_takes(&metadata(
            Level::Debug,
            "enigo::platform::linux"
        )));
        assert!(!file_takes(&metadata(
            Level::Info,
            "enigo::platform::win_impl"
        )));
        assert!(file_takes(&metadata(Level::Warn, "enigo")));
        assert!(file_takes(&metadata(Level::Error, "tauri::manager")));
    }

    /// DanyWhere: while this thread holds its lines, a press that may be a
    /// key typed as such, the file takes none below Warn, and the record is
    /// kept to be written out at its hold.
    #[test]
    fn a_held_line_goes_to_no_target() {
        let own = metadata(Level::Info, "danywhere_audio::recorder");
        danywhere_core::tapped_key_log::begin();
        assert!(held(&own));
        assert!(!file_takes(&own));
        assert!(!file_takes(&metadata(
            Level::Debug,
            "danywhere_core::app_profiles"
        )));
        assert!(!held(&metadata(Level::Warn, "danywhere_audio::recorder")));
        assert!(file_takes(&metadata(
            Level::Warn,
            "danywhere_audio::recorder"
        )));
        assert!(file_takes(&metadata(
            Level::Error,
            "danywhere_audio::recorder"
        )));
        danywhere_core::tapped_key_log::forget();
        assert!(!held(&own));
        assert!(file_takes(&own));
    }
}
