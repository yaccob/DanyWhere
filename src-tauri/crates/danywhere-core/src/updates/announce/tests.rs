//! The announcer with a fake notifier, a clock handed in and the settings
//! in memory.

use super::*;
use crate::settings::testing::MemoryFile;
use crate::settings::{AppSettings, SettingsFile};
use crate::transcription_coordinator::FlowStep;
use crate::updates::notice::{UpdateChoice, UpdateNotice};
use crate::updates::UpdateChecks;
use std::cell::{Cell, RefCell};

/// 2026-12-17 09:00 UTC.
const T: u64 = 1_797_498_000_000;
const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const DAY: u64 = 24 * 60 * MINUTE;

const RECORDING: DictationPhase = DictationPhase::Recording {
    locked: false,
    shown: true,
};
const SECRET: DictationPhase = DictationPhase::Recording {
    locked: false,
    shown: false,
};
const TRANSCRIBING: DictationPhase = DictationPhase::Processing {
    step: FlowStep::Transcribing,
    cancelled: false,
};

/// The app as the announcer reaches it.
struct Host {
    file: MemoryFile,
    now: Cell<u64>,
    phase: Cell<DictationPhase>,
    work: Cell<bool>,
    window_in_front: Cell<bool>,
    /// The system refuses notifications (no permission, none shown here).
    refuses: Cell<bool>,
    /// What went to the system's notifications, refused or not.
    notified: RefCell<Vec<SystemNotice>>,
    /// The versions the window was told were announced.
    announced: RefCell<Vec<String>>,
}

impl Host {
    fn with(settings: &AppSettings) -> Self {
        Self {
            file: MemoryFile::holding(serde_json::to_value(settings).unwrap()),
            now: Cell::new(T),
            phase: Cell::new(DictationPhase::Idle),
            work: Cell::new(false),
            window_in_front: Cell::new(false),
            refuses: Cell::new(false),
            notified: RefCell::default(),
            announced: RefCell::default(),
        }
    }

    fn new() -> Self {
        Self::with(&AppSettings::default())
    }

    fn notified(&self) -> Vec<String> {
        self.notified
            .borrow()
            .iter()
            .map(|notice| notice.version.clone())
            .collect()
    }

    fn announced(&self) -> Vec<String> {
        self.announced.borrow().clone()
    }

    fn settings(&self) -> AppSettings {
        settings_access::read(self)
    }

    fn change(&self, change: impl FnOnce(&mut AppSettings)) {
        settings_access::update(self, |settings| {
            change(settings);
            Ok(())
        })
        .unwrap();
    }

    /// A dictation from `now` on, `length` long, told as the coordinator
    /// tells it.
    fn dictation(&self, announcer: &Announcer, length: u64) {
        let start = self.now.get();
        self.go(announcer, RECORDING, start);
        self.go(announcer, TRANSCRIBING, start + length / 2);
        self.go(announcer, DictationPhase::Inserting, start + length - 10);
        self.go(announcer, DictationPhase::Idle, start + length);
        announcer.look(self);
    }

    fn go(&self, announcer: &Announcer, to: DictationPhase, at: u64) {
        let from = self.phase.replace(to);
        self.now.set(at);
        announcer.phase_changed(from, to, at);
        announcer.look(self);
    }
}

struct Lent<'a>(&'a MemoryFile);

impl SettingsFile for Lent<'_> {
    fn read(&self) -> Option<serde_json::Value> {
        self.0.read()
    }
    fn write(&self, value: serde_json::Value) {
        self.0.write(value);
    }
}

impl SettingsAccess for Host {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        Box::new(Lent(&self.file))
    }
}

impl AnnounceHost for Host {
    fn now(&self) -> u64 {
        self.now.get()
    }
    fn phase(&self) -> DictationPhase {
        self.phase.get()
    }
    fn other_work(&self) -> bool {
        self.work.get()
    }
    fn installed(&self) -> String {
        "0.11.0".to_string()
    }
    fn window_in_front(&self) -> bool {
        self.window_in_front.get()
    }
    fn notify(&self, notice: &SystemNotice) -> Result<(), String> {
        self.notified.borrow_mut().push(notice.clone());
        if self.refuses.get() {
            Err("no permission".to_string())
        } else {
            Ok(())
        }
    }
    fn announced(&self, version: &str) {
        self.announced.borrow_mut().push(version.to_string());
    }
}

#[test]
fn a_start_without_a_window_announces_through_the_system() {
    let host = Host::new();
    let announcer = Announcer::default();
    assert_eq!(announcer.found(&host, Some("0.12.0")), None);
    assert_eq!(host.notified(), ["0.12.0"]);
    assert_eq!(host.announced(), ["0.12.0"]);
    let notice = &host.notified.borrow()[0];
    assert_eq!(notice.title, "DanyWhere 0.12.0 is available");
    assert_eq!(notice.body, "Click here to see what's new.");
    assert!(host.settings().update_notice.told);
    assert_eq!(host.settings().update_notice.version, "0.12.0");
}

#[test]
fn the_notification_speaks_the_apps_language() {
    let settings = AppSettings {
        app_language: "de".to_string(),
        ..AppSettings::default()
    };
    let host = Host::with(&settings);
    Announcer::default().found(&host, Some("0.12.0"));
    let notice = &host.notified.borrow()[0];
    assert_eq!(notice.title, "DanyWhere 0.12.0 ist da");
    assert_eq!(notice.body, "Klicke hier, um zu sehen, was neu ist.");
}

#[test]
fn a_start_with_the_window_in_front_announces_in_the_window_only() {
    let host = Host::new();
    host.window_in_front.set(true);
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    assert!(host.notified().is_empty());
    assert_eq!(host.announced(), ["0.12.0"]);
    assert!(host.settings().update_notice.told);
    // And not once more through the system once the window is closed.
    host.window_in_front.set(false);
    announcer.found(&host, Some("0.12.0"));
    assert!(host.notified().is_empty());
}

#[test]
fn a_version_found_during_a_dictation_waits_for_its_end_and_a_minute() {
    let host = Host::new();
    let announcer = Announcer::default();
    host.go(&announcer, RECORDING, T);
    assert_eq!(announcer.found(&host, Some("0.12.0")), Some(QUIET_MS));
    host.go(&announcer, TRANSCRIBING, T + 5 * SECOND);
    host.go(&announcer, DictationPhase::Inserting, T + 8 * SECOND);
    assert!(host.notified().is_empty());
    host.go(&announcer, DictationPhase::Idle, T + 9 * SECOND);
    assert!(host.notified().is_empty());
    // The wait the look asks for ends with the quiet minute.
    host.now.set(T + 30 * SECOND);
    assert_eq!(announcer.look(&host), Some(39 * SECOND));
    host.now.set(T + 9 * SECOND + MINUTE - 1);
    announcer.look(&host);
    assert!(host.notified().is_empty());
    host.now.set(T + 9 * SECOND + MINUTE);
    assert_eq!(announcer.look(&host), None);
    assert_eq!(host.notified(), ["0.12.0"]);
}

#[test]
fn three_dictations_in_a_row_hold_it_off_and_it_comes_once() {
    let host = Host::new();
    let announcer = Announcer::default();
    host.go(&announcer, RECORDING, T);
    announcer.found(&host, Some("0.12.0"));
    host.go(&announcer, DictationPhase::Idle, T + 10 * SECOND);
    // Two more, each within the minute after the one before.
    host.now.set(T + 40 * SECOND);
    host.dictation(&announcer, 20 * SECOND);
    host.now.set(T + 100 * SECOND);
    host.dictation(&announcer, 20 * SECOND);
    assert!(host.notified().is_empty());
    for at in [T + 120 * SECOND + MINUTE, T + 3 * MINUTE, T + DAY] {
        host.now.set(at);
        announcer.look(&host);
    }
    assert_eq!(host.notified(), ["0.12.0"]);
    assert_eq!(host.announced(), ["0.12.0"]);
}

#[test]
fn a_hold_shortcut_only_tapped_is_no_dictations_end() {
    let host = Host::new();
    let announcer = Announcer::default();
    host.dictation(&announcer, 10 * SECOND);
    let quiet_from = T + 10 * SECOND;
    // Tapped every few seconds: released too soon, and a secret start the
    // tap dropped.
    for k in 1..=10 {
        let at = T + 10 * SECOND + k * 5 * SECOND;
        host.go(&announcer, RECORDING, at);
        announcer.held_too_short();
        host.go(&announcer, DictationPhase::Idle, at + 100);
        host.go(&announcer, SECRET, at + 2 * SECOND);
        host.go(&announcer, DictationPhase::Idle, at + 2 * SECOND + 100);
    }
    host.now.set(quiet_from + MINUTE - 1);
    announcer.found(&host, Some("0.12.0"));
    assert!(host.notified().is_empty());
    host.now.set(quiet_from + MINUTE);
    announcer.look(&host);
    assert_eq!(host.notified(), ["0.12.0"]);
}

#[test]
fn a_cancelled_dictation_is_one() {
    let host = Host::new();
    let announcer = Announcer::default();
    host.go(&announcer, RECORDING, T);
    host.go(
        &announcer,
        DictationPhase::Processing {
            step: FlowStep::Transcribing,
            cancelled: true,
        },
        T + 5 * SECOND,
    );
    host.go(&announcer, DictationPhase::Idle, T + 6 * SECOND);
    host.now.set(T + 30 * SECOND);
    announcer.found(&host, Some("0.12.0"));
    assert!(host.notified().is_empty());
    host.now.set(T + 6 * SECOND + MINUTE);
    announcer.look(&host);
    assert_eq!(host.notified(), ["0.12.0"]);
}

#[test]
fn history_jobs_and_files_are_work_too() {
    let host = Host::new();
    let announcer = Announcer::default();
    host.work.set(true);
    assert_eq!(announcer.found(&host, Some("0.12.0")), Some(WORK_LOOK_MS));
    host.now.set(T + 10 * MINUTE);
    assert_eq!(announcer.look(&host), Some(WORK_LOOK_MS));
    host.work.set(false);
    host.now.set(T + 10 * MINUTE + 5 * SECOND);
    assert_eq!(announcer.look(&host), Some(55 * SECOND));
    assert!(host.notified().is_empty());
    host.now.set(T + 11 * MINUTE);
    announcer.look(&host);
    assert_eq!(host.notified(), ["0.12.0"]);
}

#[test]
fn the_same_version_the_next_day_is_not_announced_again() {
    let host = Host::new();
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    host.now.set(T + DAY);
    assert_eq!(announcer.found(&host, Some("0.12.0")), None);
    // A new run (the app started again) knows it from the settings.
    let next_run = Announcer::default();
    host.now.set(T + 2 * DAY);
    next_run.found(&host, Some("0.12.0"));
    assert_eq!(host.notified(), ["0.12.0"]);
    assert_eq!(host.announced(), ["0.12.0"]);
    // It still shows.
    assert_eq!(
        next_run.shown(&host.settings(), "0.11.0", T + 2 * DAY),
        Some("0.12.0".to_string())
    );
}

#[test]
fn a_reminder_after_a_week_comes_once_and_not_during_a_dictation() {
    let host = Host::new();
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    host.change(|settings| {
        settings.update_notice =
            settings
                .update_notice
                .chose("0.12.0", UpdateChoice::RemindInAWeek, T + MINUTE);
    });
    host.now.set(T + 2 * DAY);
    assert_eq!(
        announcer.found(&host, Some("0.12.0")),
        Some(7 * DAY + MINUTE - 2 * DAY)
    );
    // The week is over during a dictation: after it, and a minute.
    let week = T + MINUTE + 7 * DAY;
    host.go(&announcer, RECORDING, week - SECOND);
    host.go(&announcer, DictationPhase::Idle, week + 20 * SECOND);
    assert_eq!(host.notified(), ["0.12.0"]);
    host.now.set(week + 20 * SECOND + MINUTE);
    announcer.look(&host);
    assert_eq!(host.notified(), ["0.12.0", "0.12.0"]);
    assert!(host.settings().update_notice.reminded);
    // Then never again.
    host.now.set(week + 30 * DAY);
    announcer.found(&host, Some("0.12.0"));
    assert_eq!(host.notified().len(), 2);
}

#[test]
fn a_skipped_version_is_neither_announced_nor_shown() {
    let host = Host::new();
    host.change(|settings| {
        settings.update_notice = UpdateNotice::default().chose("0.12.0", UpdateChoice::Skip, T);
    });
    let announcer = Announcer::default();
    assert_eq!(announcer.found(&host, Some("0.12.0")), None);
    assert!(host.notified().is_empty());
    assert!(host.announced().is_empty());
    assert_eq!(announcer.shown(&host.settings(), "0.11.0", T), None);
}

#[test]
fn a_newer_version_is_announced_anew() {
    let host = Host::new();
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    host.change(|settings| {
        settings.update_notice = settings
            .update_notice
            .chose("0.12.0", UpdateChoice::Skip, T);
    });
    host.now.set(T + DAY);
    announcer.found(&host, Some("0.12.1"));
    assert_eq!(host.notified(), ["0.12.0", "0.12.1"]);
    assert_eq!(
        announcer.shown(&host.settings(), "0.11.0", T + DAY),
        Some("0.12.1".to_string())
    );
}

#[test]
fn a_refused_permission_fails_nothing_and_is_not_asked_again() {
    let host = Host::new();
    host.refuses.set(true);
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    // The window and the tray show it all the same.
    assert_eq!(host.announced(), ["0.12.0"]);
    assert_eq!(
        announcer.shown(&host.settings(), "0.11.0", T),
        Some("0.12.0".to_string())
    );
    // It counts as announced: no second try.
    host.now.set(T + DAY);
    announcer.found(&host, Some("0.12.0"));
    assert_eq!(host.notified(), ["0.12.0"]);
}

#[test]
fn never_announces_nothing_by_itself_not_even_a_version_found_by_hand() {
    let settings = AppSettings {
        update_checks: UpdateChecks::Never,
        ..AppSettings::default()
    };
    let host = Host::with(&settings);
    let announcer = Announcer::default();
    assert_eq!(announcer.found(&host, Some("0.12.0")), None);
    assert!(host.notified().is_empty());
    assert!(host.announced().is_empty());
    assert!(!host.settings().update_notice.told);
    // Shown where the person looks.
    assert_eq!(
        announcer.shown(&host.settings(), "0.11.0", T),
        Some("0.12.0".to_string())
    );
}

#[test]
fn only_at_the_start_announces_what_it_finds() {
    let settings = AppSettings {
        update_checks: UpdateChecks::Start,
        ..AppSettings::default()
    };
    let host = Host::with(&settings);
    Announcer::default().found(&host, Some("0.12.0"));
    assert_eq!(host.notified(), ["0.12.0"]);
}

#[test]
fn two_looks_at_the_same_moment_announce_once() {
    let host = Host::new();
    // Another look announces it between this one's read and its change.
    host.file.change_at_next_read(|stored| {
        stored["update_notice"] =
            serde_json::to_value(UpdateNotice::default().announced("0.12.0")).unwrap();
    });
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    assert!(host.notified().is_empty());
    assert!(host.announced().is_empty());
}

#[test]
fn no_update_and_none_found_announce_nothing() {
    let host = Host::new();
    let announcer = Announcer::default();
    assert_eq!(announcer.found(&host, Some("0.11.0")), None);
    assert_eq!(announcer.found(&host, Some("0.10.9")), None);
    assert_eq!(announcer.found(&host, None), None);
    assert!(host.notified().is_empty());
    assert_eq!(announcer.shown(&host.settings(), "0.11.0", T), None);
    // A version found, then none any more (withdrawn): the dot goes.
    announcer.found(&host, Some("0.12.0"));
    announcer.found(&host, None);
    assert_eq!(announcer.shown(&host.settings(), "0.11.0", T), None);
}

#[test]
fn the_dot_goes_once_the_version_is_installed() {
    let host = Host::new();
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    assert_eq!(announcer.shown(&host.settings(), "0.12.0", T), None);
}

#[test]
fn a_click_on_the_app_opens_the_news_once_where_the_notification_gave_none() {
    let host = Host::new();
    let announcer = Announcer::default();
    assert_eq!(announcer.app_opened(), None);
    announcer.found(&host, Some("0.12.0"));
    assert_eq!(announcer.app_opened(), Some("0.12.0".to_string()));
    assert_eq!(announcer.app_opened(), None);
    // The notification's click came: the app opens as ever.
    let host = Host::new();
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    announcer.clicked();
    assert_eq!(announcer.app_opened(), None);
}

#[test]
fn nothing_is_announced_while_the_coordinator_works() {
    for phase in [
        DictationPhase::Starting,
        RECORDING,
        TRANSCRIBING,
        DictationPhase::Processing {
            step: FlowStep::PostProcessing,
            cancelled: false,
        },
        DictationPhase::Inserting,
    ] {
        let host = Host::new();
        host.phase.set(phase);
        Announcer::default().found(&host, Some("0.12.0"));
        assert!(host.notified().is_empty(), "{phase:?}");
    }
}

#[test]
fn the_app_opens_the_news_only_where_a_notification_of_the_system_went_out() {
    // In the window in front: its bar said it, nothing to make up for.
    let host = Host::new();
    host.window_in_front.set(true);
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    assert_eq!(host.announced(), ["0.12.0"]);
    assert_eq!(announcer.app_opened(), None);
    // The system took no notification: no click can come, the bar, the
    // dot and the menu's line are the way.
    let host = Host::new();
    host.refuses.set(true);
    let announcer = Announcer::default();
    announcer.found(&host, Some("0.12.0"));
    assert_eq!(host.announced(), ["0.12.0"]);
    assert_eq!(announcer.app_opened(), None);
}

#[test]
fn a_short_hold_told_without_its_end_doesnt_swallow_the_next_dictations_end() {
    let host = Host::new();
    let announcer = Announcer::default();
    // Told while nothing records (its recording's end came first, or never).
    announcer.held_too_short();
    host.now.set(T + SECOND);
    host.dictation(&announcer, 10 * SECOND);
    let ended = T + 11 * SECOND;
    host.now.set(ended + MINUTE - 1);
    announcer.found(&host, Some("0.12.0"));
    assert!(host.notified().is_empty(), "the dictation's end counts");
    host.now.set(ended + MINUTE);
    announcer.look(&host);
    assert_eq!(host.notified(), ["0.12.0"]);
}
