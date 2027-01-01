//! Whether "Transcribe Again" in History checks the names of the word lists
//! ([`checked_again`]): by the end its entry was dictated through.

use super::names_checked;
use crate::dictation_record::DictationRecord;
use crate::end_keys::{find_end_taken, OF_BOX_PREFIX};
use crate::profiles::{values_of, ProfileValues};
use crate::settings::AppSettings;
use crate::workflow::stored::check_names::{at_any_end, at_end, End, MadeBy};
use crate::workflow::stored::followed;

/// Whether the entry `record` tells of, transcribed again with the stored
/// settings `stored`, has its names checked where it isn't post-processed:
/// where the end it was dictated through checks them, in the profile it
/// was dictated with and, where another one is in use, which the job runs
/// with, in that one too, so that no text goes out that either keeps here.
/// Where that end is gone (`end_keys::find_end_taken`), also where another has
/// its number now, the switch says it while every end checks.
/// `spoken`: a spoken instruction belongs to it. An entry that doesn't say
/// its end (one from before, a recording without a dictation) goes by the
/// switch of the profile in use, as before there was the step; where a
/// person changed that profile's workflow, only while an end of it still
/// checks.
pub fn checked_again(stored: &AppSettings, record: Option<&DictationRecord>, spoken: bool) -> bool {
    let by = MadeBy::of(stored);
    let in_use = followed(stored, ProfileValues::from_settings(stored));
    let Some(end) = record.and_then(|record| record.end.as_ref()) else {
        return in_use.word_list_llm_check && at_any_end(&in_use, &by).unwrap_or(true);
    };
    let checks = |values: &ProfileValues| {
        let taken = end.ended_through.as_ref();
        let there = find_end_taken(values, &end.id, &end.shortcut, taken);
        // One that is gone is asked for by a number no box has.
        let id = there.map_or(OF_BOX_PREFIX, |_| end.id.as_str());
        let step = at_end(values, End::Id(id), spoken, taken, &by);
        names_checked(step, values.word_list_llm_check)
    };
    let dictated_with = record
        .and_then(|record| record.profile.as_ref())
        .filter(|profile| profile.id != stored.active_profile_id)
        .and_then(|profile| values_of(stored, &profile.id))
        .map(|values| followed(stored, values));
    checks(&in_use) && dictated_with.is_none_or(|values| checks(&values))
}

/// `stored` as [`checked_again`] has the job run it.
pub fn settings_again(
    stored: &AppSettings,
    record: Option<&DictationRecord>,
    spoken: bool,
) -> AppSettings {
    let mut settings = stored.clone();
    settings.word_list_llm_check = checked_again(stored, record, spoken);
    settings
}

#[cfg(test)]
mod tests;
