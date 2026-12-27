//! DanyWhere: what the overlay says while a recording shows no words only
//! because the preview's model isn't downloaded (user, 2026-12-27, question
//! 678): [`preview_hint`] decides it, and [`HintTeller`] keeps it to the one
//! recording it was said of and takes it back when it no longer holds. Every
//! other reason for missing words is said in the settings alone
//! (`live_preview::why_no_preview`).

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::live_preview::{why_no_preview, PreviewUnavailable, PREVIEW_MODEL_ID};
use crate::settings::{AppSettings, OverlayStyle};

/// The preview's model is missing, so the recording shows no words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PreviewHint {
    /// The model's name, as the settings and the models' page call it.
    pub model: String,
}

impl PreviewHint {
    /// The hint, with the name the catalog has for the preview's model.
    fn new() -> Option<Self> {
        crate::catalog::CATALOG
            .iter()
            .find(|descriptor| descriptor.id == PREVIEW_MODEL_ID)
            .map(|descriptor| Self {
                model: descriptor.name.clone(),
            })
    }
}

/// How a recording stands that might show words.
#[derive(Debug, Clone, Copy)]
pub struct Recording {
    /// Its model shows its words itself.
    pub model_streams: bool,
    /// A server transcribes it, and shows its words or doesn't.
    pub by_server: bool,
    /// The answer of this computer's preview
    /// (`live_preview::PreviewEngine::ready`).
    pub ready: Result<(), PreviewUnavailable>,
    /// The preview's model is being downloaded.
    pub downloading: bool,
}

/// What the overlay says of a recording with `settings`: the hint where the
/// person switched the preview on, has the live overlay, dictates on this
/// computer in a language the preview knows with a model that shows nothing
/// itself, and nothing but the download is missing. The switch comes first,
/// so `recording`, which looks at files, is asked only with it on.
pub fn preview_hint(
    settings: &AppSettings,
    recording: impl FnOnce() -> Recording,
) -> Option<PreviewHint> {
    if !settings.live_preview_beside_model || settings.overlay_style != OverlayStyle::Live {
        return None;
    }
    let recording = recording();
    if recording.model_streams || recording.by_server || recording.downloading {
        return None;
    }
    let reason = why_no_preview(
        &settings.selected_language,
        &settings.spoken_languages,
        recording.ready,
    );
    match reason {
        Some(PreviewUnavailable::NoModel) => PreviewHint::new(),
        _ => None,
    }
}

/// Which recording the overlay says the hint of. What it tells goes out
/// under its lock, so that two changes arrive in their order; whoever is
/// told must not wait for another thread.
#[derive(Debug, Default)]
pub struct HintTeller {
    now: Mutex<Now>,
}

#[derive(Debug, Default)]
struct Now {
    /// Counts the recordings, so that a look that ends late says nothing of
    /// the next one.
    recording: u64,
    shown: bool,
}

impl HintTeller {
    /// A recording begins, before its overlay shows. The count to look
    /// again with ([`again`](Self::again)), where `hint` is said.
    pub fn begin(
        &self,
        hint: Option<PreviewHint>,
        tell: impl FnOnce(Option<PreviewHint>),
    ) -> Option<u64> {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        now.recording += 1;
        let said = hint.is_some();
        if said || now.shown {
            tell(hint);
        }
        now.shown = said;
        said.then_some(now.recording)
    }

    /// A look while `recording` runs, `holds` being whether its hint still
    /// does. Once taken back it stays away until the next recording, so the
    /// overlay shrinks once and never grows while one speaks. Whether to
    /// look again.
    pub fn again(
        &self,
        recording: u64,
        holds: bool,
        tell: impl FnOnce(Option<PreviewHint>),
    ) -> bool {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        if now.recording != recording || !now.shown {
            return false;
        }
        if !holds {
            now.shown = false;
            tell(None);
        }
        holds
    }

    /// The recording ended, however it did, or never began.
    pub fn end(&self, tell: impl FnOnce(Option<PreviewHint>)) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        now.recording += 1;
        if std::mem::take(&mut now.shown) {
            tell(None);
        }
    }
}

#[cfg(test)]
mod tests;
