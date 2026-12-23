//! A change of the settings the window is about to make, handed over before
//! it is made: which layers' workflows, changed by a person, it replaces
//! ([`replaced_by`]), so that the window asks first. Each kind is made here
//! as its own command makes it, on a copy.

use serde::Deserialize;
use serde_json::Value;
use specta::Type;

use super::stored::{self, ReplacedWorkflows};
use super::templates::Template;
use crate::append_text::KeyPlatform;
use crate::profile_layers::{self, Scope};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::AppSettings;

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
    /// Finishing a setup of post-processing (`make_usable`).
    SetUpPostProcessing,
    /// `edit_workflow`.
    EditWorkflow { scope: Scope, edit: Value },
    /// `start_workflow_over`.
    StartOver { scope: Scope },
    /// `apply_workflow_template`.
    ApplyTemplate { scope: Scope, template: Template },
}

impl PlannedChange {
    fn make(&self, settings: &mut AppSettings, platform: KeyPlatform) -> Result<(), String> {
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
            Self::SetUpPostProcessing => crate::post_process_setup::make_usable(settings),
            Self::EditWorkflow { scope, edit } => {
                super::page::edit(settings, scope, edit, platform).map(|_| ())
            }
            Self::StartOver { scope } => {
                super::page::start_over(settings, scope, &super::page::factory_values(), platform)
            }
            Self::ApplyTemplate { scope, template } => {
                super::page::apply_template(settings, scope, *template, platform).map(|_| ())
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
            | Self::ApplyTemplate { scope, .. } => vec![match scope {
                Scope::Defaults => DEFAULT_PROFILE_ID,
                Scope::Profile { id } => id,
            }],
            Self::ResetValues { id, .. }
            | Self::ResetEntry { id, .. }
            | Self::ResetProfile { id } => vec![id],
            Self::UseAsDefault { id, .. } => vec![DEFAULT_PROFILE_ID, id],
            Self::SetUpPostProcessing => vec![DEFAULT_PROFILE_ID],
        }
    }

    /// Whether the change is one of a workflow itself, which its page makes
    /// on purpose or asks about in its own words.
    fn changes_a_workflow(&self) -> bool {
        matches!(
            self,
            Self::EditWorkflow { .. } | Self::StartOver { .. } | Self::ApplyTemplate { .. }
        )
    }
}

/// The layers whose workflow a person changed and the changes `planned`,
/// made one after the other, replace, but for the one a change of a
/// workflow is about itself.
pub fn replaced_by(
    settings: &AppSettings,
    planned: &[PlannedChange],
    platform: KeyPlatform,
) -> ReplacedWorkflows {
    let changes: Vec<&str> = planned.iter().flat_map(PlannedChange::layers).collect();
    let mut replaced = stored::replaced_by(settings, platform, &changes, |settings| {
        planned
            .iter()
            .try_for_each(|change| change.make(settings, platform))
    });
    replaced.layers.retain(|layer| {
        !planned
            .iter()
            .any(|change| change.changes_a_workflow() && change.layers().contains(&layer.as_str()))
    });
    replaced
}
