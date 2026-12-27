//! DanyWhere: deleting a profile and taking that back ("Undo", for the ten
//! seconds the window offers it). Deleting stores at once, so a profile stays
//! deleted when DanyWhere quits meanwhile; what "Undo" needs goes to the
//! window as a [`DeletedProfile`], its keys as marks
//! (`settings::secrets::hide_in_profile`), and comes back with it.
//!
//! "Undo" puts back the profile and its place, never the whole settings from
//! before: whatever else was changed, added or deleted meanwhile stays as it
//! is. What the profile holds as its own is what it was; what it followed
//! follows the defaults as they are now. Only beside a workflow a person
//! changed it keeps, as its own, what they have otherwise by now, unless that
//! is a change of theirs that was taken back; one that is taken back later
//! lets it follow them again ([`RestoredProfile::held`]). It is in use again where it was and
//! nobody chose another one since (the window clears `in_use` when somebody
//! did; the defaults in use again look the same from here). An application
//! given to another profile meanwhile stays there, and a name another one
//! took gets a number.
//!
//! A dictation that runs with the profile (by its application) has its
//! values since its start and goes on with them. While any runs, the
//! profile in use can't be deleted ([`super::delete`]), and one that comes
//! back isn't put in use, so that no dictation mixes two profiles' values;
//! it comes back all the same, since nothing else holds it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use super::{delete, switch_to, Profile, ProfilePorts, DEFAULT_PROFILE_ID};
use crate::back_in_place::{place, with_earlier};
use crate::profile_layers::{
    self,
    taken_back::{
        follow_back, keep_beside, moved_lists, newly_held, take_back_in_restored, ListOrder,
        TakenItem, TakenValues,
    },
};
use crate::profile_transfer::unique_name;
use crate::prompt_library::{normalize_orders, PromptOrderEntry};
use crate::settings::{self, AppSettings};
use crate::settings_access;
use crate::workflow::stored::{hold_as_it_was, KeptLayer};

/// A deleted profile, with what "Undo" needs to put it back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct DeletedProfile {
    /// As it was stored, its workflow too (which the window's types don't
    /// name, but hand back).
    pub profile: Profile,
    /// The ids of the profiles before, in their order, with those of
    /// profiles deleted before it that may still come back.
    pub order: Vec<String>,
    /// It was the profile in use.
    pub in_use: bool,
    /// The states of its workflow kept beside the settings
    /// (`workflow::stored::KeptLayer`), which go with a profile.
    pub kept: Option<Value>,
    /// The order of its prompts with those deleted before it that may still
    /// come back: the window knows them (`src/stores/profileUndoCoupling.ts`).
    #[serde(default)]
    pub prompts: Vec<PromptOrderEntry>,
    /// The changes of its values and the defaults' that were taken back while
    /// it was gone, in that order: its part of them comes back with it, and
    /// what it followed is what the defaults have again. The window adds them.
    #[serde(default)]
    pub taken: Vec<TakenValues>,
}

/// What came of an "Undo".
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, Type)]
pub struct RestoredProfile {
    /// The profile was in use, and isn't again: a dictation runs.
    pub waits_for_dictation: bool,
    /// The values beside its changed workflow it followed the defaults in and
    /// holds as its own now, since they are others by now: `before` that it
    /// followed them, `after` what it holds.
    pub held: Vec<TakenItem>,
    /// Its lists as they stood, where the defaults' entries stand in another
    /// order by now.
    pub moved: Vec<ListOrder>,
}

/// Deletes profile `id` ([`delete`]). `earlier` is the order the deleting
/// before this one remembers (empty: none that can still be taken back), so
/// that both find their places in whichever order they come back.
pub fn delete_to_undo(
    settings: &mut AppSettings,
    id: &str,
    busy: bool,
    earlier: &[String],
) -> Result<DeletedProfile, String> {
    let mut next = settings.clone();
    // What is in use has its latest values in the flat fields.
    profile_layers::route_flat(&mut next);
    let found = next.profiles.iter().find(|profile| profile.id == id);
    let deleted = found.cloned().map(|profile| DeletedProfile {
        profile,
        order: with_earlier(ids(&next), earlier, String::as_str),
        in_use: next.active_profile_id == id,
        kept: None,
        prompts: Vec::new(),
        taken: Vec::new(),
    });
    delete(&mut next, id, busy)?;
    *settings = next;
    deleted.ok_or_else(|| format!("Profile '{id}' not found"))
}

fn ids(settings: &AppSettings) -> Vec<String> {
    let profiles = settings.profiles.iter();
    profiles.map(|profile| profile.id.clone()).collect()
}

/// Takes a [`delete_to_undo`] back. A profile that is there already stays as
/// it is, so that asking twice does no harm.
pub fn restore(
    settings: &mut AppSettings,
    deleted: &DeletedProfile,
    busy: bool,
) -> RestoredProfile {
    let there = ids(settings);
    let id = &deleted.profile.id;
    if there.contains(id) || id == DEFAULT_PROFILE_ID {
        return RestoredProfile::default();
    }
    profile_layers::route_flat(settings);
    let mut profile = deleted.profile.clone();
    let others = &settings.profiles;
    let names: Vec<String> = others.iter().map(|other| other.name.clone()).collect();
    profile.name = unique_name(&profile.name, &names);
    profile
        .apps
        .retain(|app| !others.iter().any(|other| other.apps.contains(app)));
    let order = std::mem::take(&mut profile.values.post_process_prompt_order);
    profile.values.post_process_prompt_order =
        with_earlier(order, &deleted.prompts, |entry| &entry.id);
    let platform = settings::system_platform();
    follow_back(settings, &mut profile, &deleted.taken, platform);
    let followed = profile.clone();
    hold_as_it_was(&mut profile, &super::default_values(settings));
    let held = newly_held(&followed, &profile);

    let then = profile.values.clone();

    let there: Vec<&str> = there.iter().map(String::as_str).collect();
    let order: Vec<&str> = deleted.order.iter().map(String::as_str).collect();
    settings.profiles.insert(place(&there, &order, id), profile);
    normalize_orders(settings);
    profile_layers::propagate(settings);
    keep_beside(settings, id, &then, platform);
    for taken in &deleted.taken {
        if let Err(e) = take_back_in_restored(settings, taken, id, platform) {
            log::warn!("A value profile {id} gave the defaults stays theirs: {e}");
        }
    }

    let mut profiles = settings.profiles.iter();
    let back = profiles.find(|profile| profile.id == *id);
    let moved = back.map_or_else(Vec::new, |back| moved_lists(&deleted.profile, back));

    let was_in_use = deleted.in_use && settings.active_profile_id == DEFAULT_PROFILE_ID;
    let in_use = was_in_use && switch_to(settings, id, busy).is_ok();
    RestoredProfile {
        waits_for_dictation: was_in_use && !in_use,
        held,
        moved,
    }
}

/// Deletes profile `id` from the stored settings; deleting the one in use
/// puts the defaults in use, with everything that goes with it.
pub fn delete_stored<A: ProfilePorts>(
    app: &A,
    id: &str,
    earlier: &[String],
) -> Result<DeletedProfile, String> {
    let busy = app.dictation_in_progress();
    let mut deleted = None;
    let (before, settings) = settings_access::update(app, |settings| {
        let mut taken = delete_to_undo(settings, id, busy, earlier)?;
        let kept = settings::kept_workflows(&*app.settings_file());
        let layer = kept.and_then(|mut kept| kept.layers.remove(id));
        taken.kept = layer.and_then(|layer| serde_json::to_value(layer).ok());
        deleted = Some(taken);
        Ok(())
    })?;
    let deleted = deleted.expect("a deleting that landed");
    follow(app, &before, &settings);
    Ok(deleted)
}

/// Puts a deleted profile back into the stored settings ([`restore`]), with
/// the states of its workflow beside them.
pub fn restore_stored<A: ProfilePorts>(
    app: &A,
    deleted: &DeletedProfile,
) -> Result<RestoredProfile, String> {
    let id = &deleted.profile.id;
    let busy = app.dictation_in_progress();
    let kept = deleted.kept.clone();
    let kept: Option<KeptLayer> = kept.and_then(|kept| serde_json::from_value(kept).ok());
    let mut restored = None;
    let (before, settings) = settings::update_with_kept(
        &*app.settings_file(),
        kept.map(|kept| (id.clone(), kept)),
        |settings| {
            restored = Some(restore(settings, deleted, busy));
            Ok(())
        },
    )?;
    log::info!("Profile {id} is back");
    follow(app, &before, &settings);
    Ok(restored.expect("a restoring that landed"))
}

/// What goes with the change from `before` to `settings`: that of a switch
/// where another profile is in use.
fn follow<A: ProfilePorts>(app: &A, before: &AppSettings, settings: &AppSettings) {
    if before.active_profile_id == settings.active_profile_id {
        crate::profile_effects::apply(app, before, settings);
    } else {
        super::after_switch(app, before, settings);
    }
}

#[cfg(test)]
mod tests;
