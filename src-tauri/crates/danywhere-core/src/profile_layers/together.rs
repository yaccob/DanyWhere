//! Several fields of the defaults changed in one step.

use serde_json::Value;

use super::{check_field, commit, defaults_fields, from_fields, validate};
use crate::settings::AppSettings;

/// Sets several `fields` of the defaults at once, each checked as
/// [`super::set_value`] checks it but against the others' new values, so
/// lists that only fit together (a start and the end on its keys) change
/// in one step; nothing changes where one is refused.
pub fn set_default_values(
    settings: &mut AppSettings,
    changes: &[(&str, Value)],
) -> Result<(), String> {
    for (field, _) in changes {
        check_field(field)?;
    }
    commit(settings, |s| set_in_defaults(s, changes))
}

/// Puts `changes` into the defaults of `settings` and checks each field
/// against the values with all of them, inside a `commit`.
pub(super) fn set_in_defaults(
    settings: &mut AppSettings,
    changes: &[(&str, Value)],
) -> Result<(), String> {
    let mut fields = defaults_fields(settings);
    for (field, value) in changes {
        fields.insert(field.to_string(), value.clone());
    }
    let mut values = from_fields(fields)?;
    for (field, _) in changes {
        validate(settings, &mut values, field, None)?;
    }
    settings.default_values = Some(values);
    Ok(())
}
