//! A change of the settings the window is about to make, handed over before
//! it is made: which layers' workflows, changed by a person, it replaces,
//! and which profiles follow the defaults' from then on ([`replaced_by`]), so
//! that the window asks first; and which profiles' own workflows get a box's
//! new key too. Each kind is made here as its own command makes it, on a copy.

use serde::Deserialize;
use serde_json::Value;
use specta::Type;

use super::edit::Edit;
use super::stored::{self, Kept, ReplacedWorkflows};
use super::templates::Template;
use crate::append_text::KeyPlatform;
use crate::post_process_setup::SetupChoice;
use crate::profile_layers::taken_back::{self, TakenValues};
use crate::profile_layers::{self, Scope};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, PostProcessMode};

/// One planned change, by the command that makes it.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlannedChange {
    /// `set_profile_value`.
    SetValue {
        scope: Scope,
        field: String,
        value: Value,
    },
    /// `set_profile_entry`.
    SetEntry {
        scope: Scope,
        field: String,
        entry_id: String,
        entry: Value,
    },
    /// `remove_profile_entry`.
    RemoveEntry {
        scope: Scope,
        field: String,
        entry_id: String,
    },
    /// `reset_profile_values`.
    ResetValues { id: String, fields: Vec<String> },
    /// `reset_profile_entry`.
    ResetEntry {
        id: String,
        field: String,
        entry_id: String,
    },
    /// `reset_whole_profile`.
    ResetProfile { id: String },
    /// `use_profile_value_as_default`.
    UseAsDefault { id: String, field: String },
    /// `take_back_profile_values`.
    TakeBackValues { taken: Vec<TakenValues> },
    /// Finishing a setup of post-processing (`make_usable`).
    SetUpPostProcessing,
    /// `apply_post_process_choice`, also the one that takes a key away.
    ApplyPostProcessChoice { choice: SetupChoice },
    /// `edit_workflow`.
    EditWorkflow { scope: Scope, edit: Value },
    /// `start_workflow_over`.
    StartOver { scope: Scope },
    /// `apply_workflow_template`.
    ApplyTemplate { scope: Scope, template: Template },
    /// `restore_previous_workflow`.
    RestorePrevious { scope: Scope, state: String },
}

impl PlannedChange {
    fn make(
        &self,
        settings: &mut AppSettings,
        kept: Option<&Kept>,
        platform: KeyPlatform,
    ) -> Result<(), String> {
        match self {
            Self::SetValue {
                scope,
                field,
                value,
            } => profile_layers::set_value(settings, scope, field, value.clone()),
            Self::SetEntry {
                scope,
                field,
                entry_id,
                entry,
            } => profile_layers::set_entry(settings, scope, field, entry_id, entry.clone()),
            Self::RemoveEntry {
                scope,
                field,
                entry_id,
            } => profile_layers::remove_entry(settings, scope, field, entry_id),
            Self::ResetValues { id, fields } => profile_layers::reset_values(settings, id, fields),
            Self::ResetEntry {
                id,
                field,
                entry_id,
            } => profile_layers::reset_entry(settings, id, field, entry_id),
            Self::ResetProfile { id } => profile_layers::reset_profile(settings, id),
            Self::UseAsDefault { id, field } => {
                profile_layers::adopt_as_default(settings, id, field)
            }
            Self::TakeBackValues { taken } => {
                taken_back::take_all_back(settings, taken, &[], platform)
            }
            Self::SetUpPostProcessing => crate::post_process_setup::make_usable(settings),
            Self::ApplyPostProcessChoice { choice } => {
                crate::post_process_setup::apply_setup_choice(settings, choice)
            }
            Self::EditWorkflow { scope, edit } => {
                super::page::edit(settings, scope, edit, platform).map(|_| ())
            }
            Self::StartOver { scope } => {
                super::page::start_over(settings, scope, &super::page::factory_values(), platform)
            }
            Self::ApplyTemplate { scope, template } => {
                super::page::apply_template(settings, scope, *template, platform).map(|_| ())
            }
            Self::RestorePrevious { scope, state } => {
                super::page::previous::restore(settings, kept, scope, state, platform).map(|_| ())
            }
        }
    }

    /// The layers the change is made in.
    fn layers(&self) -> Vec<&str> {
        match self {
            Self::SetValue { scope, .. }
            | Self::SetEntry { scope, .. }
            | Self::RemoveEntry { scope, .. }
            | Self::EditWorkflow { scope, .. }
            | Self::StartOver { scope }
            | Self::ApplyTemplate { scope, .. }
            | Self::RestorePrevious { scope, .. } => vec![match scope {
                Scope::Defaults => DEFAULT_PROFILE_ID,
                Scope::Profile { id } => id,
            }],
            Self::ResetValues { id, .. }
            | Self::ResetEntry { id, .. }
            | Self::ResetProfile { id } => vec![id],
            Self::UseAsDefault { id, .. } => vec![DEFAULT_PROFILE_ID, id],
            Self::TakeBackValues { taken } => taken.iter().flat_map(TakenValues::layers).collect(),
            Self::SetUpPostProcessing | Self::ApplyPostProcessChoice { .. } => {
                vec![DEFAULT_PROFILE_ID]
            }
        }
    }

    /// Whether the change is one of a workflow itself, which its page makes
    /// on purpose or asks about in its own words.
    fn changes_a_workflow(&self) -> bool {
        matches!(
            self,
            Self::EditWorkflow { .. }
                | Self::StartOver { .. }
                | Self::ApplyTemplate { .. }
                | Self::RestorePrevious { .. }
        )
    }

    /// Whether the change gives another key to boxes of the defaults: a
    /// profile's own workflow gets it too where the lists take it, whose
    /// entries that profile shares. An undo takes the key back unasked.
    fn gives_a_key(&self) -> bool {
        let Self::EditWorkflow {
            scope: Scope::Defaults,
            edit,
        } = self
        else {
            return false;
        };
        matches!(
            serde_json::from_value(edit.clone()),
            Ok(Edit::ChangeKey { .. } | Edit::RenameKey { .. } | Edit::RenameInstead { .. })
        )
    }
}

/// The layers whose workflow a person changed and the changes `planned`,
/// made one after the other, replace, or which can't take them, and the
/// profiles that follow the defaults' with them, but for the one a change of
/// a workflow is about itself; of a box's new key, the profiles whose own
/// workflow gets it too; `kept` are the workflows kept beside the settings,
/// which hold a previous state.
pub fn replaced_by(
    settings: &AppSettings,
    kept: Option<&Kept>,
    planned: &[PlannedChange],
    platform: KeyPlatform,
) -> ReplacedWorkflows {
    let changes: Vec<&str> = planned.iter().flat_map(PlannedChange::layers).collect();
    let steps = planned
        .iter()
        .map(|change| |settings: &mut AppSettings| change.make(settings, kept, platform));
    let mut replaced = stored::replaced_by_steps(settings, platform, &changes, steps);
    let meant = |layer: &str| {
        planned
            .iter()
            .any(|change| change.changes_a_workflow() && change.layers().contains(&layer))
    };
    replaced.layers.retain(|layer| !meant(layer));
    replaced.follows.retain(|follows| !meant(&follows.profile));
    if !planned.iter().any(PlannedChange::gives_a_key) {
        replaced.keys.clear();
    }
    replaced
}

/// The choices when a dictation is post-processed that the workflow of
/// `scope` can't take, since a person changed it in a way they don't fit
/// into (`stored::refusal`): the page doesn't offer them and says where it is
/// changed instead. None where it is what the lists make.
pub fn modes_not_fitting(
    settings: &AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
) -> Vec<PostProcessMode> {
    use PostProcessMode::{Always, Never, WithInstructionKey};
    let fits = |mode: &PostProcessMode| {
        let mut next = settings.clone();
        let value = serde_json::to_value(mode).unwrap_or(Value::Null);
        // One refused otherwise says so itself.
        profile_layers::set_value(&mut next, scope, "post_process_mode", value).is_err()
            || stored::refusal(settings, &next, platform).is_none()
    };
    let choices = [Never, WithInstructionKey, Always];
    choices.into_iter().filter(|mode| !fits(mode)).collect()
}
