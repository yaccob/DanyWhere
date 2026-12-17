//! DanyWhere: who announces a version found, and when. The window's look
//! hands each answer in ([`Announcer::found`]); the announcer keeps it and
//! announces it once it may ([`super::notice::offer`]): never while a
//! dictation or other work of DanyWhere's runs (History's jobs, a file
//! transcribed), and only after a minute without one ([`Quiet`]). What is
//! due waits, over as many dictations as come, and is announced once: the
//! offer and the note that it was announced are one change of the
//! settings, so two looks at the same moment (the start, the daily look,
//! the window) announce it once between them.
//!
//! An announcement is the system's notification, where the window isn't
//! in front, and the window's bar (the host's [`AnnounceHost::announced`]).
//! Where the system shows no notification (a slim Linux desktop, switched
//! off for DanyWhere, no permission), nothing fails: the tray's dot, its
//! top line and the window's bar are the way, and the version counts as
//! announced all the same, so a "no" is never asked again. DanyWhere never
//! asks for the permission itself: on macOS the system asks once, at the
//! first notification, which comes only when there is something to
//! announce.
//!
//! A click on the notification opens the window with what is new
//! ([`Announcer::clicked`]); where a system doesn't hand the click over,
//! the next time the person opens the app opens it so, once
//! ([`Announcer::app_opened`]).
//!
//! With the setting `never` nothing is announced by itself, also not a
//! version the person found by asking; it shows all the same.

use super::notice::{offer, Moment, UpdatePutOff, QUIET_MS, REMIND_AFTER_MS};
use crate::settings::AppSettings;
use crate::settings_access::{self, SettingsAccess};
use crate::transcription_coordinator::DictationPhase;
use std::sync::{Mutex, PoisonError};

/// While other work runs, whose end nobody tells, the announcer looks
/// again this often.
pub const WORK_LOOK_MS: u64 = 5 * 1000;

/// When dictations and other work last ended, for the minute of rest
/// before an announcement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Quiet {
    idle_since: Option<u64>,
    /// The next end of a recording is a hold shortcut's press released too
    /// soon, which is no dictation.
    short_hold: bool,
}

impl Quiet {
    /// A hold shortcut alone was released before its threshold: the end
    /// of its recording, which comes next, is no dictation's. Whoever
    /// uses that key all the time would otherwise never have a quiet
    /// minute.
    pub fn held_too_short(&mut self) {
        self.short_hold = true;
    }

    /// The dictation's phase changed from `from` to `to` at `now`: a
    /// dictation that went back to idle ended then, unless it was a hold
    /// shortcut's press only tapped (a secret recording dropped, or one
    /// released too soon).
    pub fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase, now: u64) {
        // A recording begins: a short hold told before belongs to no
        // recording any more and never swallows this one's end.
        if from == DictationPhase::Idle && to != DictationPhase::Idle {
            self.short_hold = false;
            return;
        }
        if to != DictationPhase::Idle || from == DictationPhase::Idle {
            return;
        }
        let only_tapped = std::mem::take(&mut self.short_hold)
            || matches!(from, DictationPhase::Recording { shown: false, .. });
        if !only_tapped {
            self.idle_since = Some(now);
        }
    }

    /// Other work (a History job, a file transcribed) was seen running at
    /// `now`.
    pub fn work_seen(&mut self, now: u64) {
        self.idle_since = Some(now);
    }

    /// When the last dictation or other work ended; `None` where none ran.
    pub fn idle_since(&self) -> Option<u64> {
        self.idle_since
    }
}

/// The system's notification of a version, in the app's language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemNotice {
    pub version: String,
    pub title: String,
    pub body: String,
}

impl SystemNotice {
    /// The notification of `version` in `locale`.
    pub fn of(version: &str, locale: &str) -> Self {
        let strings = crate::tray_i18n::get_tray_translations(Some(locale.to_string()));
        Self {
            version: version.to_string(),
            title: strings
                .update_announced_title
                .replace("{{version}}", version),
            body: strings.update_announced_body,
        }
    }
}

/// What the announcer reaches: the settings, the time, the dictation, the
/// system's notifications and whoever shows the version.
pub trait AnnounceHost: SettingsAccess {
    /// Now, in milliseconds of the wall clock.
    fn now(&self) -> u64;
    /// The dictation's phase as the coordinator publishes it.
    fn phase(&self) -> DictationPhase;
    /// Other work of DanyWhere's runs: a History job, a file transcribed.
    fn other_work(&self) -> bool;
    /// The version that runs.
    fn installed(&self) -> String;
    /// The main window is shown and has the focus: its bar says it, and
    /// the system's notification would only repeat it.
    fn window_in_front(&self) -> bool;
    /// Hands the notification to the system; an error where it took none.
    /// Whether the person sees it, the app can't learn.
    fn notify(&self, notice: &SystemNotice) -> Result<(), String>;
    /// `version` was announced: the window shows its bar.
    fn announced(&self, version: &str);
}

#[derive(Debug, Default)]
struct Inner {
    /// The newest version the last look found; `None` where it found none.
    found: Option<String>,
    quiet: Quiet,
    /// The version whose news the next opening of the app shows, where the
    /// click on its notification didn't come.
    open_at_next_opening: Option<String>,
}

/// Announces a version found, once, when it may. One per app.
#[derive(Debug, Default)]
pub struct Announcer(Mutex<Inner>);

impl Announcer {
    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A look for an update answered with `found` (`None`: none): kept, and
    /// announced at once where it may. Gives how long to wait before
    /// looking again ([`Self::look`]), `None` where nothing is due.
    pub fn found(&self, host: &impl AnnounceHost, found: Option<&str>) -> Option<u64> {
        {
            let mut inner = self.inner();
            inner.found = found.map(|version| version.trim().to_string());
            if inner.found.is_none() {
                inner.open_at_next_opening = None;
            }
        }
        self.look(host)
    }

    /// Announces the version found where it is due and quiet now. Gives how
    /// long to wait before looking again, `None` where nothing is due until
    /// the next look for an update or the next dictation's end.
    pub fn look(&self, host: &impl AnnounceHost) -> Option<u64> {
        let now = host.now();
        let work = host.other_work();
        let (found, idle_since) = {
            let mut inner = self.inner();
            if work {
                inner.quiet.work_seen(now);
            }
            (inner.found.clone()?, inner.quiet.idle_since())
        };
        let installed = host.installed();
        let moment = Moment {
            phase: host.phase(),
            idle_since,
            now,
        };
        let due = |settings: &AppSettings| {
            settings.update_checks.looks()
                && offer(&settings.update_notice, &installed, &found, moment)
                    .is_some_and(|offer| offer.announce_now)
        };
        let settings = settings_access::read(host);
        if !due(&settings) {
            return self.wait(&settings, &installed, &found, moment, work);
        }
        // The offer asked again and the note in one change: whoever comes
        // second finds it announced.
        let mut announced = false;
        let stored = settings_access::update(host, |settings| {
            if !due(settings) {
                return Err("not due".to_string());
            }
            settings.update_notice = settings.update_notice.announced(&found);
            announced = true;
            Ok(())
        });
        let Ok((_, after)) = stored else {
            return None;
        };
        if !announced {
            return None;
        }
        // The next opening of the app makes up for a click only where a
        // notification of the system went out: in the window in front the
        // bar said it, and a notification refused can't be clicked.
        let mut notified = false;
        if host.window_in_front() {
            log::info!("Update {found} announced in the window in front");
        } else {
            match host.notify(&SystemNotice::of(&found, &after.app_language)) {
                Ok(()) => {
                    notified = true;
                    log::info!("Update {found} announced by the system's notification")
                }
                Err(error) => log::warn!(
                    "Update {found}: the system took no notification ({error}); the tray and the window show it"
                ),
            }
        }
        self.inner().open_at_next_opening = notified.then(|| found.clone());
        host.announced(&found);
        None
    }

    /// How long to wait before `found` may be due.
    fn wait(
        &self,
        settings: &AppSettings,
        installed: &str,
        found: &str,
        moment: Moment,
        work: bool,
    ) -> Option<u64> {
        if !settings.update_checks.looks() {
            return None;
        }
        let state = settings.update_notice.with_found(found);
        offer(&state, installed, found, moment)?;
        let after_quiet = |due_at: u64| due_at.saturating_sub(moment.now).max(1);
        let quiet_end = || {
            moment
                .idle_since
                .map(|idle| after_quiet(idle.saturating_add(QUIET_MS)))
                .unwrap_or(1)
        };
        match state.put_off {
            UpdatePutOff::Open if !state.told => {}
            UpdatePutOff::Remind { chosen_at } if !state.reminded => {
                let due_at = chosen_at.saturating_add(REMIND_AFTER_MS);
                if moment.now >= chosen_at && moment.now < due_at {
                    return Some(after_quiet(due_at));
                }
            }
            _ => return None,
        }
        if work {
            Some(WORK_LOOK_MS)
        } else if moment.phase != DictationPhase::Idle {
            // The dictation's end wakes the look; a minute at most.
            Some(QUIET_MS)
        } else {
            Some(quiet_end())
        }
    }

    /// A hold shortcut alone was released too soon ([`Quiet::held_too_short`]).
    pub fn held_too_short(&self) {
        self.inner().quiet.held_too_short();
    }

    /// The dictation's phase changed ([`Quiet::phase_changed`]); whether it
    /// went back to idle, when a look is worth waking.
    pub fn phase_changed(&self, from: DictationPhase, to: DictationPhase, now: u64) -> bool {
        self.inner().quiet.phase_changed(from, to, now);
        to == DictationPhase::Idle && from != DictationPhase::Idle
    }

    /// The version the tray's dot and its top line show: the one found,
    /// while it is an update that is neither installed nor skipped.
    pub fn shown(&self, settings: &AppSettings, installed: &str, now: u64) -> Option<String> {
        let found = self.inner().found.clone()?;
        shows(settings, installed, &found, now)
    }

    /// The person clicked the notification (or the menu's line): the window opens with its news, and the next opening of the
    /// app is an ordinary one.
    pub fn clicked(&self) {
        self.inner().open_at_next_opening = None;
    }

    /// The person opened the app (the Dock, a second start, the tray's
    /// icon on Windows): the version whose news to open with, once, where
    /// its notification's click didn't come.
    pub fn app_opened(&self) -> Option<String> {
        self.inner().open_at_next_opening.take()
    }
}

/// `found` as the tray, the menu and the window show it: its version,
/// while it is an update that is neither installed nor skipped.
pub fn shows(settings: &AppSettings, installed: &str, found: &str, now: u64) -> Option<String> {
    let moment = Moment {
        phase: DictationPhase::Idle,
        idle_since: None,
        now,
    };
    offer(&settings.update_notice, installed, found, moment)
        .filter(|offer| offer.shows)
        .map(|offer| offer.version)
}

#[cfg(test)]
mod tests;
