//! How audio is decoded: the decisions live in the core (`decode_policy`)
//! since the dictation ports were cleaned; here the loaded model's traits.

use crate::engine_supervisor::LoadedInfo;

use danywhere_core::decode_policy::ModelTraits;

/// The loaded model's own traits: the authority once a model is loaded.
pub fn traits_of(info: &LoadedInfo) -> ModelTraits {
    ModelTraits {
        streaming: info.capabilities.supports_streaming,
        long_form: info.supports_long_form,
    }
}
