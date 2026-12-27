//! DanyWhere: taking back that a prompt was deleted or changed ("Undo", for
//! the ten seconds the window offers it). Both store at once, so what was
//! deleted or changed stays so when DanyWhere quits meanwhile; what "Undo"
//! needs goes to the window ([`DeletedPrompt`], [`UpdatedPrompt`]) and comes
//! back with it.
//!
//! "Undo" puts back the prompt and its place, active or not, in the defaults
//! and in each profile, never the whole settings from before: whatever else
//! was changed, added or deleted meanwhile stays as it is. A step of a
//! workflow that names the prompt keeps its id while the prompt is gone
//! (`end_steps::step_request_instruction` goes without it), so there it is
//! back by itself.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    every_order, name_taken, names_in, normalize_orders, unique_id, PromptOrderEntry,
    ERROR_NOT_FOUND,
};
use crate::back_in_place::{place, with_earlier};
use crate::profile_layers::own_where_different;
use crate::profile_transfer::unique_name;
use crate::profiles::{self, Profile, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, LLMPrompt};

const ORDER: &str = "post_process_prompt_order";

/// The library's order and everyone's before a deleting, with the prompts
/// deleted before it that may still come back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct PromptOrders {
    /// The ids of the library's prompts.
    pub library: Vec<String>,
    pub defaults: Vec<PromptOrderEntry>,
    /// Each profile's by its id, also of one that follows the defaults; one
    /// imported since has none of the deleted prompt (`follows_without`).
    pub profiles: BTreeMap<String, Vec<PromptOrderEntry>>,
}

/// A deleted prompt, with what [`restore`] needs to put it back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct DeletedPrompt {
    pub prompt: LLMPrompt,
    pub before: PromptOrders,
}

/// A changed prompt, before and after, for [`take_back_update`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct UpdatedPrompt {
    pub before: LLMPrompt,
    pub after: LLMPrompt,
}

fn entry_id(entry: &PromptOrderEntry) -> &str {
    &entry.id
}

impl PromptOrders {
    /// Those of `settings`, with the prompts `earlier` remembers at their
    /// places among them.
    pub(super) fn of(settings: &AppSettings, earlier: Option<&Self>) -> Self {
        let whole = |now: Vec<PromptOrderEntry>, before: Option<&Vec<PromptOrderEntry>>| {
            with_earlier(now, before.map_or(&[], Vec::as_slice), entry_id)
        };
        let library = &settings.post_process_prompts;
        let library = library.iter().map(|prompt| prompt.id.clone()).collect();
        let defaults = profiles::default_values(settings).post_process_prompt_order;
        let of_profile = |profile: &Profile| {
            let before = earlier.and_then(|earlier| earlier.profiles.get(&profile.id));
            let now = profile.values.post_process_prompt_order.clone();
            (profile.id.clone(), whole(now, before))
        };
        Self {
            library: with_earlier(
                library,
                earlier.map_or(&[], |earlier| &earlier.library),
                String::as_str,
            ),
            defaults: whole(defaults, earlier.map(|earlier| &earlier.defaults)),
            profiles: settings.profiles.iter().map(of_profile).collect(),
        }
    }

    /// `id`'s entry in the defaults and the order it stood in.
    fn in_defaults(&self, id: &str) -> (PromptOrderEntry, &[PromptOrderEntry]) {
        (entry_of(&self.defaults, id), &self.defaults)
    }

    /// Whether `profile` follows the defaults only because the prompt `id`,
    /// active there, was gone as the profile was imported: the window names
    /// it with an order without the prompt (`src/stores/promptOrderCoupling.ts`),
    /// while that of a profile there was at the deleting always has it.
    fn follows_without(&self, id: &str, profile: &Profile) -> bool {
        !profile.own.contains(ORDER)
            && entry_of(&self.defaults, id).active
            && self.imported_since(id, profile)
    }

    /// Whether `profile` was imported after the prompt `id` was deleted.
    fn imported_since(&self, id: &str, profile: &Profile) -> bool {
        let order = self.profiles.get(&profile.id);
        order.is_some_and(|order| order.iter().all(|entry| entry.id != id))
    }

    /// `id`'s entry in `profile` and the order it stood in: the defaults'
    /// where the profile follows them now. One made since never used the
    /// prompt.
    fn in_profile(&self, id: &str, profile: &Profile) -> (PromptOrderEntry, &[PromptOrderEntry]) {
        if !profile.own.contains(ORDER) {
            return self.in_defaults(id);
        }
        match self.profiles.get(&profile.id) {
            Some(order) if order.iter().any(|entry| entry.id == id) => (entry_of(order, id), order),
            _ => (PromptOrderEntry::new(id, false), &self.defaults),
        }
    }
}

fn entry_of(order: &[PromptOrderEntry], id: &str) -> PromptOrderEntry {
    let found = order.iter().find(|entry| entry.id == id);
    found
        .cloned()
        .unwrap_or_else(|| PromptOrderEntry::new(id, false))
}

/// Puts an entry into `order` where it stood in the order before.
fn put_back(
    order: &mut Vec<PromptOrderEntry>,
    (entry, before): (PromptOrderEntry, &[PromptOrderEntry]),
) {
    order.retain(|other| other.id != entry.id);
    let there: Vec<&str> = order.iter().map(entry_id).collect();
    let before: Vec<&str> = before.iter().map(entry_id).collect();
    let at = place(&there, &before, &entry.id);
    order.insert(at, entry);
}

/// `prompt` under a name no other prompt of the library has: its own, but
/// where another one took it meanwhile.
fn with_free_name(library: &[LLMPrompt], mut prompt: LLMPrompt) -> LLMPrompt {
    if name_taken(library, &prompt.name, Some(&prompt.id)) {
        let others = library.iter().filter(|other| other.id != prompt.id);
        let taken: Vec<String> = others.map(|other| other.name.clone()).collect();
        prompt.name = unique_name(&prompt.name, &taken);
    }
    prompt
}

/// Whether `name` is `given`, or `given` with the number [`with_free_name`]
/// gave it as it came back ("Mail (2)").
fn is_named(name: &str, given: &str) -> bool {
    let Some(rest) = name.strip_prefix(given) else {
        return false;
    };
    let number = rest.strip_prefix(" (").and_then(|n| n.strip_suffix(')'));
    rest.is_empty() || number.is_some_and(|n| n.parse::<u32>().is_ok())
}

/// Gives the prompt that has the id `id` now another one, everywhere: it
/// belongs to the one that comes back, whose id the steps of the workflows
/// and the "Undo" of its earlier changes name; those of a profile imported
/// since name the one its file brought.
fn make_room(settings: &mut AppSettings, before: &PromptOrders, id: &str) {
    let free = unique_id(&settings.post_process_prompts, id);
    let library = settings.post_process_prompts.iter_mut();
    for prompt in library.filter(|prompt| prompt.id == id) {
        prompt.id.clone_from(&free);
    }
    for entry in every_order(settings).flatten() {
        if entry.id == id {
            entry.id.clone_from(&free);
        }
    }
    let defaults = profiles::default_values(settings);
    let imported = settings.profiles.iter_mut();
    for profile in imported.filter(|profile| before.imported_since(id, profile)) {
        names_in(&mut profile.values, &mut |named| {
            if named.trim() == id {
                named.clone_from(&free);
            }
        });
        for list in ["end_keys", "hold_keys", "instruction_keys"] {
            own_where_different(profile, &defaults, list);
        }
    }
}

/// Takes a [`super::delete`] back. A prompt that is there already stays as
/// it is, so that asking twice does no harm; another one that got its id
/// meanwhile (an imported profile's, or the factory's by "Reset All
/// Settings") gets a new one ([`make_room`]).
pub fn restore(settings: &mut AppSettings, deleted: &DeletedPrompt) {
    let DeletedPrompt { prompt, before } = deleted;
    let mut library = settings.post_process_prompts.iter();
    if let Some(there) = library.find(|there| there.id == prompt.id) {
        if there.prompt == prompt.prompt {
            return;
        }
        make_room(settings, before, &prompt.id);
    }
    let library = &settings.post_process_prompts;
    let there: Vec<&str> = library.iter().map(|there| there.id.as_str()).collect();
    let order: Vec<&str> = before.library.iter().map(String::as_str).collect();
    let at = place(&there, &order, &prompt.id);
    let prompt = with_free_name(library, prompt.clone());
    let id = prompt.id.clone();
    settings.post_process_prompts.insert(at, prompt);

    // The prompts of an imported profile that differ from the defaults' again
    // are its own, as they would have been from the import on.
    for profile in &mut settings.profiles {
        if before.follows_without(&id, profile) {
            profile.own.insert(ORDER.to_string());
        }
    }

    // The flat order is a copy of the one in use.
    let in_use = settings
        .profiles
        .iter()
        .find(|profile| profile.id == settings.active_profile_id);
    let flat = match in_use {
        Some(profile) => before.in_profile(&id, profile),
        None => before.in_defaults(&id),
    };
    put_back(&mut settings.post_process_prompt_order, flat);
    if let Some(values) = &mut settings.default_values {
        put_back(
            &mut values.post_process_prompt_order,
            before.in_defaults(&id),
        );
    }
    for profile in &mut settings.profiles {
        debug_assert_ne!(profile.id, DEFAULT_PROFILE_ID);
        let entry = before.in_profile(&id, profile);
        put_back(&mut profile.values.post_process_prompt_order, entry);
    }
    normalize_orders(settings);
}

/// Takes an [`super::update`] back: the name and the text from before it, as
/// far as nothing else changed them since. Fails where the prompt is gone.
pub fn take_back_update(settings: &mut AppSettings, updated: &UpdatedPrompt) -> Result<(), String> {
    let UpdatedPrompt { before, after } = updated;
    let library = &settings.post_process_prompts;
    let index = library.iter().position(|prompt| prompt.id == before.id);
    let index = index.ok_or_else(|| ERROR_NOT_FOUND.to_string())?;
    let mut prompt = library[index].clone();
    if prompt.prompt == after.prompt {
        prompt.prompt = before.prompt.clone();
    }
    if is_named(&prompt.name, &after.name) && after.name != before.name {
        prompt.name = before.name.clone();
        prompt = with_free_name(library, prompt);
    }
    settings.post_process_prompts[index] = prompt;
    Ok(())
}

#[cfg(test)]
mod tests;
