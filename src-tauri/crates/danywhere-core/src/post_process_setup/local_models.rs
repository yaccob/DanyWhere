//! Whether a model of DanyWhere's own is on this computer, as the
//! post-processing's readiness asks it ([`super::post_process_ready`]).

/// Whether a model of DanyWhere's own is on this computer: the port through
/// which the core asks it, so that it asks no file system and names no
/// engine (`local_llm::model_on_disk` in the app; strand W4c).
pub trait LocalModelProbe: Send + Sync {
    /// Whether the local model `model` (a blank id: the suggested one) has
    /// its file here.
    fn model_on_disk(&self, model: &str) -> bool;
}

/// The [`LocalModelProbe`] a settings value carries
/// (`AppSettings::local_models`): `settings::load` hands it the one of the
/// settings' file (`SettingsFile::local_models`), so that every value the
/// app reads asks this computer, and a clone or a layer of it too. Without
/// one, as a value read from JSON or a test's, no model is on disk.
#[derive(Clone, Default)]
pub struct LocalModels(Option<std::sync::Arc<dyn LocalModelProbe>>);

impl LocalModels {
    /// Asks `probe`.
    pub fn asking(probe: std::sync::Arc<dyn LocalModelProbe>) -> Self {
        Self(Some(probe))
    }

    /// Whether the local model `model` is on this computer: what the probe
    /// says, and no without one.
    pub fn on_disk(&self, model: &str) -> bool {
        self.0
            .as_ref()
            .is_some_and(|probe| probe.model_on_disk(model))
    }
}

/// A probe that gives the same answer for every model, for tests.
#[cfg(any(test, feature = "test-support"))]
struct Fixed(bool);

#[cfg(any(test, feature = "test-support"))]
impl LocalModelProbe for Fixed {
    fn model_on_disk(&self, _model: &str) -> bool {
        self.0
    }
}

#[cfg(any(test, feature = "test-support"))]
impl LocalModels {
    /// For tests: every local model is on this computer, or none.
    pub fn fixed(on_disk: bool) -> Self {
        Self::asking(std::sync::Arc::new(Fixed(on_disk)))
    }
}

impl std::fmt::Debug for LocalModels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Some(_) => "LocalModels(asks this computer)",
            None => "LocalModels(none)",
        })
    }
}

#[cfg(test)]
mod tests;
