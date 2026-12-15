//! DanyWhere: History's wand with the profile an entry's application has
//! today. Profiles belong to applications: a mail is post-processed as mails
//! are, whichever profile is in use while the person looks through History.
//! The wand's menu offers one more way for an entry whose application is
//! assigned to another profile than the one in use ([`offered`]); a click
//! post-processes the version shown as a dictation into that application
//! would be today ([`resolve`]): that profile's prompts, provider, model,
//! effort, word lists and context limits, and its end shortcut with the id
//! the dictation took, with that end's prompt and boxes (`profile_redo::end_in`).
//! The entry gives what it gives the plain click: the version shown, its
//! spoken instruction, the earlier dictations of its window and the
//! collected pieces it kept. The profile in use, the settings and the
//! assignments don't change. The frontend's twin of [`offered`] is
//! `src/components/settings/history/appProfile.ts`.

use crate::dictation_record::RecordedEnd;
use crate::end_keys::EndKey;
use crate::profiles::Profile;
use crate::settings::{AppSettings, LLMPrompt};

/// The profile the menu offers for an entry dictated into `app`: the one a
/// dictation into `app` would get today, where that is another profile than
/// the one in use. `None` without an application, while choosing the
/// profile by application is off, or where `app` has the profile in use
/// (an application without an assignment has it).
pub fn offered<'a>(settings: &'a AppSettings, app: Option<&str>) -> Option<&'a Profile> {
    let app = app.filter(|app| !app.is_empty())?;
    if !settings.profile_auto_by_app {
        return None;
    }
    crate::app_profiles::dictation_profile(settings, Some(app))
}

/// Why a job with the application's profile doesn't run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRun {
    /// The profile the menu named is gone (deleted since it opened).
    ProfileGone,
}

/// What a job with the application's profile runs with, read from what is
/// stored when it runs.
#[derive(Debug, Clone)]
pub struct AppProfileRun {
    /// The profile the application has now.
    pub profile_id: String,
    /// Its name, for the version's details and a notice.
    pub profile_name: String,
    /// The stored settings with that profile's values in their profile
    /// fields (`app_profiles::with_values`). Never store these.
    pub settings: AppSettings,
    /// The end with the id the dictation took, in that profile
    /// (`end_keys::find_end`); `None`: that profile has none, or the entry
    /// kept no end, and the entry's own applies as for the plain click.
    pub end: Option<EndKey>,
}

/// What a job for an entry dictated into `app`, which ended with
/// `recorded_end`, runs with when the menu named profile `named`: the
/// profile `app` has in `stored` now, also where it was renamed or `app`
/// reassigned since the menu opened; nothing where `named` is gone.
pub fn resolve(
    stored: &AppSettings,
    app: Option<&str>,
    named: &str,
    recorded_end: Option<&RecordedEnd>,
) -> Result<AppProfileRun, NotRun> {
    if !stored.profiles.iter().any(|profile| profile.id == named) {
        return Err(NotRun::ProfileGone);
    }
    let profile_id = crate::app_profiles::profile_for_dictation(
        &stored.profiles,
        &stored.active_profile_id,
        stored.profile_auto_by_app,
        app.filter(|app| !app.is_empty()),
    )
    .to_string();
    let values = crate::profiles::values_of(stored, &profile_id).ok_or(NotRun::ProfileGone)?;
    let profile_name = stored
        .profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .map(|profile| profile.name.clone())
        .unwrap_or_default();
    let end = recorded_end.and_then(|recorded| crate::end_keys::find_end(&values, &recorded.id));
    Ok(AppProfileRun {
        settings: crate::app_profiles::with_values(stored, Some(&values)),
        profile_id,
        profile_name,
        end,
    })
}

impl AppProfileRun {
    /// What goes in a spoken instruction's place for `text` with `spoken`:
    /// the prompt of the profile's end with the dictation's id, where it
    /// has one, as a dictation ending there sends it
    /// (`end_steps::request_instruction`); else the prompt the entry kept
    /// of its end, as the plain click sends it.
    pub fn request_instruction(
        &self,
        recorded: Option<&RecordedEnd>,
        library: &[LLMPrompt],
        text: &str,
        spoken: Option<&str>,
    ) -> Option<String> {
        match &self.end {
            Some(end) => crate::end_steps::request_instruction(end, library, text, spoken),
            None => crate::end_steps::recorded_request_instruction(recorded, library, text, spoken),
        }
    }

    /// Whether earlier dictations and the selection go along: as the
    /// profile's end says, where it has one; else as the entry was
    /// dictated (`entry_requested`).
    pub fn with_context(&self, entry_requested: bool) -> bool {
        self.end
            .as_ref()
            .map_or(entry_requested, |end| end.send_context)
    }

    /// Whether the collected pieces the entry kept go along: as the
    /// profile's end says, where it has one; else they do, as with the
    /// plain click.
    pub fn sends_pieces(&self) -> bool {
        self.end
            .as_ref()
            .is_none_or(|end| end.send_collected_context)
    }
}

#[cfg(test)]
mod tests;
