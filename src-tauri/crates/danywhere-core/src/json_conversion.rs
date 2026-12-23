//! How a load of the settings turns stored JSON into the settings' types and
//! back: through a value it is handed ([`JsonConversion`]), so that a test
//! can count what a load reads and writes instead of timing it
//! (`settings::salvage`'s tests). The app hands over [`Serde`], which holds
//! nothing and is serde_json itself once compiled. A load that calls
//! serde_json beside it does work those tests don't see, so whatever a load
//! does for each profile or value converts through this.

use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;

/// Turns JSON into a type and a type into JSON.
pub(crate) trait JsonConversion: Copy {
    fn read<T: DeserializeOwned>(self, value: Value) -> serde_json::Result<T>;
    fn write<T: Serialize>(self, value: &T) -> serde_json::Result<Value>;
}

/// serde_json, as the app converts.
#[derive(Clone, Copy)]
pub(crate) struct Serde;

impl JsonConversion for Serde {
    #[inline]
    fn read<T: DeserializeOwned>(self, value: Value) -> serde_json::Result<T> {
        serde_json::from_value(value)
    }

    #[inline]
    fn write<T: Serialize>(self, value: &T) -> serde_json::Result<Value> {
        serde_json::to_value(value)
    }
}
