//! Salvaging a stored settings value that doesn't deserialize as a whole.

use super::*;

/// What a salvage made of a stored value.
pub(super) struct Salvaged {
    pub settings: AppSettings,
    pub json: serde_json::Value,
}

/// Pass-through to today's salvage (tests first).
pub(super) fn salvage(facts: &SystemFacts, stored: &serde_json::Value) -> Salvaged {
    Salvaged {
        settings: salvage_settings_with(facts, stored),
        json: stored.clone(),
    }
}

#[cfg(test)]
mod tests;
