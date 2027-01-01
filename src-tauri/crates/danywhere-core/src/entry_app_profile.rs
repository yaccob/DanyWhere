//! DanyWhere: History's wand with the profile an entry's application has
//! today. Profiles belong to applications: a mail is post-processed as mails
//! are, whichever profile is in use while the person looks through History.
//! The wand's menu offers one more way for an entry whose application is
//! assigned to another profile than the one in use ([`offered`]); a click
//! post-processes the version shown as a dictation into that application
//! would be today ([`resolve`]): that profile's prompts, provider, model,
//! effort, word lists and context limits, and its end shortcut with the id
//! the dictation took, with that end's prompt and boxes (`profile_redo::end_in`),
//! in a workflow a person changed those of its exit, with the workflow's own
//! defaults where the exit says nothing itself.
//! The entry gives what it gives the plain click: the version shown, its
//! spoken instruction, the earlier dictations of its window and the
//! collected pieces it kept. The profile in use, the settings and the
//! assignments don't change. The frontend's twin of [`offered`] is
//! `src/components/settings/history/appProfile.ts`.
//!
//! Whom the end of the dictation names itself for its post-processing, that one
//! is asked again on every way of History's ([`ask_as_its_end`]); and where the
//! end says its recording is recognized, there it is transcribed again
//! ([`hear_as_its_end`]).

use crate::dictation_record::RecordedEnd;
use crate::end_keys::{choice_of_id, find_end_taken, EndChoice, EndKey};
use crate::history_entry::HistoryEntry;
use crate::profiles::{values_of, Profile, ProfileValues};
use crate::settings::{AppSettings, LLMPrompt};
use crate::workflow::stored::{followed, model_at_end, TakenExit};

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
    /// The end the dictation took, in that profile
    /// (`end_keys::find_end_taken`); `None`: that profile has none, a box's own
    /// lies in the defaults' workflow, which that profile follows, or the entry
    /// kept no end, and the entry's own applies as for the plain click.
    pub end: Option<EndKey>,
}

/// What a job for an entry dictated into `app`, which ended with
/// `recorded_end`, runs with when the menu named profile `named`: the
/// profile `app` has in `stored` now, also where it was renamed or `app`
/// reassigned since the menu opened; nothing where `named` is gone.
/// `spoken`: the entry has a spoken instruction, so its end is the exit out
/// of the instruction's circle.
pub fn resolve(
    stored: &AppSettings,
    app: Option<&str>,
    named: &str,
    recorded_end: Option<&RecordedEnd>,
    spoken: bool,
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
    let end = recorded_end.and_then(|recorded| {
        let taken = recorded.ended_through.as_ref();
        let end = find_end_taken(&values, &recorded.id, &recorded.shortcut, taken)?;
        Some(end_there(stored, &values, end, spoken, taken))
    });
    Ok(AppProfileRun {
        settings: crate::app_profiles::with_values(stored, Some(&values)),
        profile_id,
        profile_name,
        end,
    })
}

/// `end`, the end of a dictation in the profile with `values`, with its
/// prompt and what goes along as its exit says in that profile's workflow
/// (`dictation_snapshot::changed_exit`), else as its entry and the workflow's
/// own defaults do. Whether it post-processes isn't asked: the click does.
/// `taken`: the exit the dictation ended through, where its entry says it.
fn end_there(
    stored: &AppSettings,
    values: &ProfileValues,
    end: EndKey,
    spoken: bool,
    taken: Option<&TakenExit>,
) -> EndKey {
    let defaults = crate::workflow::stored::defaults_for(stored, values);
    let listed = crate::end_steps::ExitSteps::of_end(&end, values.post_process_mode);
    let choice = crate::end_keys::choice_of_id(values, &end.id);
    let changed = crate::dictation_snapshot::changed_exit(stored, values, &choice, spoken, taken);
    let asks = |exit: &crate::end_steps::ExitSteps| {
        exit.steps
            .iter()
            .any(|step| crate::workflow::step_values::post_processes(&step.action))
    };
    match changed {
        Some(exit) if asks(&exit) => {
            let taken = exit.over(listed).values_in(values, &defaults);
            crate::dictation_snapshot::end_as_exit(end, &taken, true)
        }
        // An exit without post-processing says nothing of its prompt and of
        // earlier dictations: the entry does, as before.
        changed => {
            let read = crate::end_steps::ExitSteps {
                pieces: changed.and_then(|exit| exit.pieces).or(listed.pieces),
                steps: listed.steps,
            };
            let taken = read.values_in(values, &defaults);
            crate::dictation_snapshot::end_taking_along(end, &taken)
        }
    }
}

/// The end `entry`'s dictation took, as `stored` has it now in `picked`, the
/// profile the person picked for the job, else in the one it was dictated with:
/// that profile's values with the workflow it follows, the end there and the exit
/// the dictation took. The one place History's ways ask for it, for a text and for
/// a recording. An end that isn't there any more (`end_keys::find_end_taken`) is
/// [`EndChoice::AsSpoken`], one nobody chose; with its profile gone as well, in the
/// profile in use. `None` for an entry that doesn't say its end, as that of a
/// transcribed file.
fn its_end<'a>(
    stored: &AppSettings,
    entry: &'a HistoryEntry,
    picked: Option<&str>,
) -> Option<(ProfileValues, EndChoice, Option<&'a TakenExit>)> {
    let record = entry.dictation.as_ref()?;
    let (dictated_with, end) = (record.profile.as_ref(), record.end.as_ref()?);
    let taken = end.ended_through.as_ref();
    let profile = picked.or(dictated_with.map(|profile| profile.id.as_str()));
    let its = profile.and_then(|profile| values_of(stored, profile));
    let (gone, in_use) = (its.is_none(), || ProfileValues::from_settings(stored));
    let values = followed(stored, its.unwrap_or_else(in_use));
    let there = find_end_taken(&values, &end.id, &end.shortcut, taken).filter(|_| !gone);
    let choice = there.map_or(EndChoice::AsSpoken, |it| choice_of_id(&values, &it.id));
    Some((values, choice, taken))
}

/// Has `run`, the settings `entry`'s recording is transcribed again with, its
/// spoken instruction too, recognize it where the entry's end says now
/// (`workflow::stored::model_at_end`), as a dictation that ends so today. `run`
/// stays as it is, and `None` comes back, where no box names a speech model: the
/// one in use counts, which the person may have chosen for this very job.
pub fn hear_as_its_end(run: &mut AppSettings, entry: &HistoryEntry) -> Option<()> {
    let (mut values, choice, taken) = its_end(run, entry, None)?;
    values.selected_model.clone_from(&run.selected_model);
    let spoken = entry.spoken_instruction.is_some();
    run.selected_model = model_at_end(run, &values, &choice, spoken, taken)?;
    Some(())
}

/// Has `run`, the settings a job of History post-processes `entry` with, ask
/// whom the entry's dictation asked where its end names a provider of its own at
/// its step: that one, with the model, the effort, the address and the key it has
/// in `picked`, the profile the person picked for the job, else in the one it was
/// dictated with, as `stored` has them now. The wand, its item for the
/// application's profile (`picked`) and "Transcribe Again" all go by it, so a
/// text whose end keeps it on this computer stays here on each of them. `run`
/// stays as it is, and `None` comes back, where the end names no provider or is gone
/// (`end_keys::find_end_taken`), and for an entry that doesn't say its end.
pub fn ask_as_its_end(
    run: &mut AppSettings,
    stored: &AppSettings,
    entry: &HistoryEntry,
    picked: Option<&str>,
) -> Option<()> {
    let (values, choice, taken) = its_end(stored, entry, picked)?;
    let spoken = entry.spoken_instruction.is_some();
    let exit = crate::dictation_snapshot::changed_exit(stored, &values, &choice, spoken, taken)?;
    let mut steps = exit.steps.iter();
    steps.find(|step| step.values.contains_key("post_process_provider_id"))?;
    let asked = exit.values_in(&values, &crate::workflow::Defaults::factory());
    run.post_process_provider_id = asked.values.post_process_provider_id;
    run.post_process_providers = asked.values.post_process_providers;
    run.post_process_api_keys = asked.values.post_process_api_keys;
    run.post_process_models = asked.values.post_process_models;
    run.post_process_efforts = asked.values.post_process_efforts;
    Some(())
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
