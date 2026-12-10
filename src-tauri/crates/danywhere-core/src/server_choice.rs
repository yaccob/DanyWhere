//! DanyWhere: the server the settings choose, of the kinds the app knows (a
//! DanyWhere server, a Sharplight server, `sharplight_server`). Each kind has
//! its own link and engine; the settings set at most one of them at a time
//! (`speech_server::server_in_use`, `sharplight_server::sharplight_in_use`),
//! and [`ChosenServer`] is that one for whoever asks: the same
//! [`ServerLink`] and [`RunEngine`] as before there were two kinds, so
//! nothing that asks a server changes with the kind.
//!
//! A run goes to the engine that loaded the model, also when the settings
//! chose another kind since: that engine answers it, and fails it where it
//! can't, which hands the audio back to this computer as any failed run
//! does.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::recognition::{LoadRequest, Loaded, RunEngine, RunError, RunRequest, RunText};
use crate::server_protocol::OfferedModel;
use crate::speech_server::{ServerLink, ServerRecognition};

/// One kind of server: its engine for whole recordings and its link.
struct Kind {
    engine: Arc<dyn RunEngine>,
    link: Arc<dyn ServerLink>,
}

/// The server the settings choose among `kinds`: the first whose link says
/// that the settings name it.
pub struct ChosenServer {
    kinds: Vec<Kind>,
    /// The kind whose engine loaded the model last, by its place in `kinds`.
    loaded: Mutex<Option<usize>>,
}

impl ChosenServer {
    /// The choice among `kinds`, each an engine with its link.
    pub fn new(kinds: Vec<(Arc<dyn RunEngine>, Arc<dyn ServerLink>)>) -> Arc<Self> {
        Arc::new(Self {
            kinds: kinds
                .into_iter()
                .map(|(engine, link)| Kind { engine, link })
                .collect(),
            loaded: Mutex::new(None),
        })
    }

    /// The recognition of whole recordings with whichever server is chosen.
    pub fn recognition(self: &Arc<Self>) -> ServerRecognition {
        ServerRecognition::new(self.clone(), self.clone())
    }

    /// The chosen kind's place in `kinds`.
    fn chosen(&self) -> Option<usize> {
        self.kinds.iter().position(|kind| kind.link.wanted())
    }

    fn loaded(&self) -> std::sync::MutexGuard<'_, Option<usize>> {
        self.loaded.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ServerLink for ChosenServer {
    fn wanted(&self) -> bool {
        self.chosen().is_some()
    }

    fn offer(&self) -> Option<Vec<OfferedModel>> {
        self.chosen().and_then(|kind| self.kinds[kind].link.offer())
    }

    fn name(&self) -> Option<String> {
        self.chosen().and_then(|kind| self.kinds[kind].link.name())
    }
}

impl RunEngine for ChosenServer {
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, String> {
        let Some(kind) = self.chosen() else {
            return Err("no server is set".to_string());
        };
        let loaded = self.kinds[kind].engine.load(request, limit)?;
        *self.loaded() = Some(kind);
        Ok(loaded)
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        let Some(kind) = *self.loaded() else {
            return Err(RunError::Failed("no server holds a model".to_string()));
        };
        self.kinds[kind].engine.run(pcm, request, limit)
    }

    fn cancel(&self) {
        for kind in &self.kinds {
            kind.engine.cancel();
        }
    }

    fn unload(&self) {
        *self.loaded() = None;
        for kind in &self.kinds {
            kind.engine.unload();
        }
    }

    fn failing(&self) -> bool {
        self.chosen()
            .is_some_and(|kind| self.kinds[kind].engine.failing())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognition::testing::RecordingRuns;
    use crate::speech_server::testing::{offered, FakeLink, SERVER_NAME};
    use std::path::PathBuf;

    struct Rig {
        danywhere: (RecordingRuns, FakeLink),
        sharplight: (RecordingRuns, FakeLink),
        chosen: Arc<ChosenServer>,
    }

    fn rig() -> Rig {
        let danywhere = (RecordingRuns::default(), FakeLink::default());
        let sharplight = (RecordingRuns::default(), FakeLink::default());
        let chosen = ChosenServer::new(vec![
            (
                Arc::new(danywhere.0.clone()) as Arc<dyn RunEngine>,
                Arc::new(danywhere.1.clone()) as Arc<dyn ServerLink>,
            ),
            (
                Arc::new(sharplight.0.clone()) as Arc<dyn RunEngine>,
                Arc::new(sharplight.1.clone()) as Arc<dyn ServerLink>,
            ),
        ]);
        Rig {
            danywhere,
            sharplight,
            chosen,
        }
    }

    fn request() -> LoadRequest {
        LoadRequest {
            model: PathBuf::from("/models/parakeet-ultra.gguf"),
            cpu_only: false,
        }
    }

    const LIMIT: Duration = Duration::from_secs(1);

    #[test]
    fn without_a_server_set_nothing_is_offered_and_nothing_loads() {
        let rig = rig();
        assert!(!rig.chosen.wanted());
        assert_eq!(rig.chosen.offer(), None);
        assert_eq!(rig.chosen.name(), None);
        assert!(rig.chosen.load(&request(), LIMIT).is_err());
        assert!(rig.danywhere.0.loads().is_empty());
        assert!(rig.sharplight.0.loads().is_empty());
    }

    #[test]
    fn the_kind_the_settings_name_offers_and_loads_and_the_other_is_not_asked() {
        let rig = rig();
        rig.sharplight
            .1
            .connected(vec![offered("parakeet-ultra", false, true)]);
        assert!(rig.chosen.wanted());
        assert_eq!(
            rig.chosen.offer(),
            Some(vec![offered("parakeet-ultra", false, true)])
        );
        assert_eq!(rig.chosen.name(), Some(SERVER_NAME.to_string()));
        assert!(rig.chosen.recognition().takes(Some("parakeet-ultra")));

        assert!(rig.chosen.load(&request(), LIMIT).is_ok());
        assert_eq!(rig.sharplight.0.loads(), vec![request()]);
        assert!(rig.danywhere.0.loads().is_empty());

        let text = rig
            .chosen
            .run(&[0.0; 160], &RunRequest::default(), LIMIT)
            .unwrap();
        assert_eq!(text.text, RecordingRuns::TEXT);
        assert_eq!(rig.sharplight.0.runs().len(), 1);
        assert!(rig.danywhere.0.runs().is_empty());
    }

    #[test]
    fn a_run_goes_to_the_engine_that_loaded_even_after_the_kind_changed() {
        let rig = rig();
        rig.danywhere
            .1
            .connected(vec![offered("parakeet-ultra", false, true)]);
        rig.chosen.load(&request(), LIMIT).unwrap();
        // The user switches to Sharplight between the load and the run.
        rig.danywhere.1.off();
        rig.sharplight
            .1
            .connected(vec![offered("parakeet-ultra", false, true)]);
        rig.chosen
            .run(&[0.0; 160], &RunRequest::default(), LIMIT)
            .unwrap();
        assert_eq!(rig.danywhere.0.runs().len(), 1);
        assert!(rig.sharplight.0.runs().is_empty());
    }

    #[test]
    fn a_run_before_any_load_fails_and_reaches_no_engine() {
        let rig = rig();
        rig.sharplight.1.connected(vec![]);
        let run = rig.chosen.run(&[0.0; 160], &RunRequest::default(), LIMIT);
        assert!(matches!(run, Err(RunError::Failed(_))), "{run:?}");
        assert!(rig.sharplight.0.runs().is_empty());
    }

    #[test]
    fn a_cancel_and_a_let_go_reach_every_kind_and_failing_is_the_chosen_ones() {
        let rig = rig();
        rig.sharplight.1.set();
        rig.chosen.cancel();
        rig.chosen.unload();
        assert_eq!(rig.danywhere.0.cancels(), 1);
        assert_eq!(rig.sharplight.0.cancels(), 1);
        assert_eq!(rig.danywhere.0.unloads(), 1);
        assert_eq!(rig.sharplight.0.unloads(), 1);

        rig.danywhere.0.fail();
        assert!(!rig.chosen.failing());
        rig.sharplight.0.fail();
        assert!(rig.chosen.failing());
    }
}
