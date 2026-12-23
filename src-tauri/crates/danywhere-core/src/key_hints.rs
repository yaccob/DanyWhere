//! DanyWhere: what the overlay says when a press of a shortcut comes to
//! nothing and DanyWhere knows why (decided
//! by the user on 2026-12-16):
//!
//! - **Held too short** ([`tell_too_short`]): a hold shortcut alone,
//!   released before its threshold, drops its recording. The overlay says
//!   so the first [`TOO_SHORT_TOLD_TIMES`] times, counted in the settings
//!   (`too_short_hold_told`), then never again. The coordinator tells the
//!   app only of such a press (`EffectRunner::held_too_short`): not of a
//!   shortcut that also starts by tapping, whose short press records on,
//!   not of a cancel, and not of a tap-through key's tap on macOS, which
//!   goes to the application in front on purpose.
//! - **A program that runs as administrator** ([`ElevatedFront`], Windows):
//!   Windows tells DanyWhere of no key typed into it. Once for each program,
//!   by its file (`elevated_programs_told`), the overlay says so when it
//!   comes to the front, at most once every [`ELEVATED_AT_MOST_EVERY`], never
//!   while a dictation has the overlay (a recording says it its own way,
//!   `key_lock::KeyLockHint::Elevated`), and never where DanyWhere runs as
//!   administrator itself.
//!
//! With the overlay switched off nothing is said and nothing counted.
//!
//! The same pill says once that DanyWhere keeps running with its window
//! closed ([`KeyHint::KeepsRunningInTray`]); when, and what happens without
//! the overlay, is `window_close`'s.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::settings::AppSettings;

/// How often the overlay says that a hold was too short.
pub const TOO_SHORT_TOLD_TIMES: u8 = 3;

/// At most one sentence of a program run as administrator in this time.
pub const ELEVATED_AT_MOST_EVERY: Duration = Duration::from_secs(60);

/// How many programs the settings remember as told; the oldest go first.
pub const ELEVATED_PROGRAMS_KEPT: usize = 200;

/// What the overlay says for a moment.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum KeyHint {
    /// "Too short – hold to dictate".
    TooShort,
    /// "DanyWhere can't hear your keys here: this program runs as
    /// administrator."
    Elevated,
    /// The last window was closed: "DanyWhere keeps running in the tray. …"
    /// (`window_close`).
    KeepsRunningInTray,
    /// The same where no tray icon shows: starting it again brings the
    /// window back.
    KeepsRunning,
}

impl KeyHint {
    /// How long the overlay shows it.
    pub fn shown_for(self) -> Duration {
        match self {
            Self::TooShort => Duration::from_secs(3),
            Self::Elevated => Duration::from_secs(6),
            Self::KeepsRunningInTray | Self::KeepsRunning => Duration::from_secs(8),
        }
    }
}

/// A hold shortcut alone was released too soon: whether the overlay, which
/// `overlay_shows` or not, says so now. Counts it in `settings` when it does.
pub fn tell_too_short(settings: &mut AppSettings, overlay_shows: bool) -> bool {
    if !overlay_shows || settings.too_short_hold_told >= TOO_SHORT_TOLD_TIMES {
        return false;
    }
    settings.too_short_hold_told += 1;
    true
}

/// What the platform answers about the window in front.
pub trait FrontWindow {
    /// Whether it keeps the keys typed into it from DanyWhere.
    fn takes_keys(&self) -> bool;
    /// Its program's file, as the system names it.
    fn program(&self) -> Option<String>;
    /// Whether DanyWhere itself runs as administrator.
    fn danywhere_elevated(&self) -> bool;
}

/// The overlay at the moment the window in front changed.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    /// The overlay is switched on.
    pub overlay_shows: bool,
    /// A recording or a dictation has it.
    pub overlay_busy: bool,
    pub now: Instant,
}

/// The sentence of a program that runs as administrator, between two
/// changes of the window in front. One per app.
#[derive(Debug, Default)]
pub struct ElevatedFront {
    last_told: Option<Instant>,
}

impl ElevatedFront {
    /// Another window came to the front; `told` are the programs told
    /// before. The program to tell of now, which the caller notes as told
    /// ([`note_told`]) and the overlay says ([`KeyHint::Elevated`]).
    pub fn front_changed(
        &mut self,
        front: &dyn FrontWindow,
        told: &[String],
        moment: Moment,
    ) -> Option<String> {
        if !moment.overlay_shows || moment.overlay_busy || !front.takes_keys() {
            return None;
        }
        if front.danywhere_elevated() {
            return None;
        }
        let program = program_key(&front.program()?);
        if told.iter().any(|known| program_key(known) == program) {
            return None;
        }
        if self
            .last_told
            .is_some_and(|last| moment.now.saturating_duration_since(last) < ELEVATED_AT_MOST_EVERY)
        {
            return None;
        }
        self.last_told = Some(moment.now);
        Some(program)
    }
}

/// The name a program is remembered by: its file, in lower case (Windows
/// doesn't tell `C:\Tools` from `c:\tools`).
pub fn program_key(program: &str) -> String {
    program.to_lowercase()
}

/// Notes `program` in `settings` as told; whether it wasn't yet.
pub fn note_told(settings: &mut AppSettings, program: &str) -> bool {
    let program = program_key(program);
    let told = &mut settings.elevated_programs_told;
    if told.iter().any(|known| program_key(known) == program) {
        return false;
    }
    told.push(program);
    let over = told.len().saturating_sub(ELEVATED_PROGRAMS_KEPT);
    told.drain(..over);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn settings() -> AppSettings {
        crate::settings::get_default_settings()
    }

    /// A start and its settings file read again.
    fn restarted(settings: &AppSettings) -> AppSettings {
        let file = serde_json::to_string(settings).expect("written");
        serde_json::from_str(&file).expect("read")
    }

    #[test]
    fn too_short_is_told_the_first_three_times_then_never() {
        let mut settings = settings();
        let told: Vec<bool> = (0..5)
            .map(|_| tell_too_short(&mut settings, true))
            .collect();
        assert_eq!(told, [true, true, true, false, false]);
        assert_eq!(settings.too_short_hold_told, TOO_SHORT_TOLD_TIMES);
    }

    #[test]
    fn the_count_of_too_short_outlives_a_restart() {
        let mut settings = settings();
        assert!(tell_too_short(&mut settings, true));
        assert!(tell_too_short(&mut settings, true));
        let mut settings = restarted(&settings);
        assert!(tell_too_short(&mut settings, true), "the third");
        let mut settings = restarted(&settings);
        assert!(!tell_too_short(&mut settings, true), "never again");
    }

    #[test]
    fn a_store_from_before_has_told_nothing_yet() {
        let mut stored = serde_json::to_value(settings()).expect("written");
        let fields = stored.as_object_mut().expect("an object");
        fields.remove("too_short_hold_told");
        fields.remove("elevated_programs_told");
        let settings: AppSettings = serde_json::from_value(stored).expect("read");
        assert_eq!(settings.too_short_hold_told, 0);
        assert!(settings.elevated_programs_told.is_empty());
    }

    #[test]
    fn with_the_overlay_off_too_short_is_neither_told_nor_counted() {
        let mut settings = settings();
        for _ in 0..5 {
            assert!(!tell_too_short(&mut settings, false));
        }
        assert_eq!(settings.too_short_hold_told, 0);
        assert!(tell_too_short(&mut settings, true), "once it is on");
    }

    /// The window in front as a test sets it; counts how often its program
    /// was asked for.
    struct FakeFront {
        takes_keys: bool,
        program: Option<&'static str>,
        danywhere_elevated: bool,
        asked: Cell<usize>,
    }

    impl FrontWindow for FakeFront {
        fn takes_keys(&self) -> bool {
            self.takes_keys
        }
        fn program(&self) -> Option<String> {
            self.asked.set(self.asked.get() + 1);
            self.program.map(str::to_string)
        }
        fn danywhere_elevated(&self) -> bool {
            self.danywhere_elevated
        }
    }

    const REGEDIT: &str = r"C:\Windows\regedit.exe";
    const TOOL: &str = r"C:\Tools\Admin Tool.exe";

    fn elevated(program: &'static str) -> FakeFront {
        FakeFront {
            takes_keys: true,
            program: Some(program),
            danywhere_elevated: false,
            asked: Cell::new(0),
        }
    }

    fn ordinary(program: &'static str) -> FakeFront {
        FakeFront {
            takes_keys: false,
            ..elevated(program)
        }
    }

    fn at(now: Instant) -> Moment {
        Moment {
            overlay_shows: true,
            overlay_busy: false,
            now,
        }
    }

    /// The app as it runs: the sentence, and the settings it notes it in.
    struct App {
        teller: ElevatedFront,
        settings: AppSettings,
    }

    impl App {
        fn new() -> Self {
            Self {
                teller: ElevatedFront::default(),
                settings: settings(),
            }
        }

        fn front(&mut self, window: &FakeFront, moment: Moment) -> Option<String> {
            let told = self.settings.elevated_programs_told.clone();
            let program = self.teller.front_changed(window, &told, moment)?;
            assert!(note_told(&mut self.settings, &program), "noted once");
            Some(program)
        }
    }

    fn told(program: &str) -> Option<String> {
        Some(program_key(program))
    }

    #[test]
    fn a_program_run_as_administrator_is_told_once_when_it_comes_to_the_front() {
        let mut app = App::new();
        let t0 = Instant::now();
        assert_eq!(app.front(&elevated(REGEDIT), at(t0)), told(REGEDIT));
        let later = t0 + Duration::from_secs(3600);
        assert_eq!(
            app.front(&elevated(REGEDIT), at(later)),
            None,
            "second time"
        );
    }

    #[test]
    fn the_programs_told_outlive_a_restart_whatever_the_case_of_their_path() {
        let mut app = App::new();
        let t0 = Instant::now();
        assert!(app.front(&elevated(REGEDIT), at(t0)).is_some());
        let mut app = App {
            teller: ElevatedFront::default(),
            settings: restarted(&app.settings),
        };
        assert_eq!(app.front(&elevated(REGEDIT), at(t0)), None);
        let upper = elevated(r"C:\WINDOWS\REGEDIT.EXE");
        assert_eq!(app.front(&upper, at(t0)), None, "the same file");
    }

    #[test]
    fn two_programs_are_told_each_once_and_not_within_the_same_minute() {
        let mut app = App::new();
        let t0 = Instant::now();
        assert_eq!(app.front(&elevated(REGEDIT), at(t0)), told(REGEDIT));
        let soon = t0 + Duration::from_secs(20);
        assert_eq!(app.front(&elevated(TOOL), at(soon)), None, "one a minute");
        let minute = t0 + ELEVATED_AT_MOST_EVERY;
        assert_eq!(app.front(&elevated(TOOL), at(minute)), told(TOOL));
        assert_eq!(
            app.settings.elevated_programs_told,
            vec![program_key(REGEDIT), program_key(TOOL)]
        );
    }

    #[test]
    fn nothing_is_told_while_a_dictation_has_the_overlay_and_it_comes_later() {
        let mut app = App::new();
        let t0 = Instant::now();
        let recording = Moment {
            overlay_busy: true,
            ..at(t0)
        };
        assert_eq!(app.front(&elevated(REGEDIT), recording), None);
        assert!(app.settings.elevated_programs_told.is_empty());
        let after = t0 + Duration::from_secs(5);
        assert_eq!(app.front(&elevated(REGEDIT), at(after)), told(REGEDIT));
    }

    #[test]
    fn danywhere_run_as_administrator_itself_says_nothing() {
        let mut app = App::new();
        let window = FakeFront {
            danywhere_elevated: true,
            ..elevated(REGEDIT)
        };
        assert_eq!(app.front(&window, at(Instant::now())), None);
        assert!(app.settings.elevated_programs_told.is_empty());
    }

    #[test]
    fn an_ordinary_window_says_nothing_and_its_program_is_not_asked_for() {
        let mut app = App::new();
        let window = ordinary(REGEDIT);
        assert_eq!(app.front(&window, at(Instant::now())), None);
        assert_eq!(window.asked.get(), 0, "no question beyond the first");
    }

    #[test]
    fn a_window_whose_program_is_unknown_says_nothing() {
        let mut app = App::new();
        let window = FakeFront {
            program: None,
            ..elevated(REGEDIT)
        };
        assert_eq!(app.front(&window, at(Instant::now())), None);
    }

    #[test]
    fn with_the_overlay_off_no_program_is_told_or_noted() {
        let mut app = App::new();
        let t0 = Instant::now();
        let off = Moment {
            overlay_shows: false,
            ..at(t0)
        };
        assert_eq!(app.front(&elevated(REGEDIT), off), None);
        assert!(app.settings.elevated_programs_told.is_empty());
        assert_eq!(app.front(&elevated(REGEDIT), at(t0)), told(REGEDIT));
    }

    #[test]
    fn the_settings_keep_the_newest_programs_only() {
        let mut settings = settings();
        for n in 0..ELEVATED_PROGRAMS_KEPT + 5 {
            assert!(note_told(&mut settings, &format!(r"C:\P{n}.exe")));
        }
        let kept = &settings.elevated_programs_told;
        assert_eq!(kept.len(), ELEVATED_PROGRAMS_KEPT);
        assert_eq!(kept.first().map(String::as_str), Some(r"c:\p5.exe"));
        assert!(!note_told(&mut settings, r"C:\P9.EXE"), "known");
    }
}
