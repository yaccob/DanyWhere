//! DanyWhere: a recording's live preview from an engine of its own, beside
//! the dictation's model (a trial, 2026-12-06: `danywhere_core::live_preview`).
//! The stream worker feeds the preview the frames it gets and never takes
//! text from it: the inserted text is still the model's.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use danywhere_core::live_preview::{preview_source, PreviewChoice, PreviewSource, PreviewStream};
use danywhere_core::settings::AppSettings;
use log::info;

use super::{emit_stream_text, TranscriptionManager};

impl TranscriptionManager {
    /// Where the preview of a dictation with `settings` comes from, as far
    /// as it is known before its model is loaded: what the model registry
    /// says of the model, as the start's plan does (`dictation_start`), so
    /// the overlay and the worker agree.
    fn preview_source(&self, settings: &AppSettings) -> PreviewSource {
        let choice = if self.host.preview.is_some() {
            PreviewChoice::Helper
        } else {
            PreviewChoice::OwnModel
        };
        let model_streams = self
            .model_manager
            .get_model_info(&settings.selected_model)
            .is_some_and(|model| model.supports_streaming);
        preview_source(
            choice,
            settings.overlay_style,
            model_streams,
            &settings.selected_language,
        )
    }

    /// Whether the preview engine shows the words of a dictation with
    /// `settings` beside its model, which then needn't stream itself
    /// (`dictation_start::StartModel::previews_beside_model`).
    pub fn previews_beside_model(&self, settings: &AppSettings) -> bool {
        matches!(self.preview_source(settings), PreviewSource::Helper { .. })
    }

    /// Begins the preview of a recording with `settings` in the engine of
    /// its own, when it shows this dictation's words
    /// ([`previews_beside_model`](Self::previews_beside_model)); its text
    /// goes to the overlay as the live text. While it runs the dictation
    /// counts as streaming, so the overlay keeps its live look until the
    /// dictation ends (the worker's guard takes that back).
    pub(super) fn begin_preview(&self, settings: &AppSettings) -> Option<Box<dyn PreviewStream>> {
        let PreviewSource::Helper { language } = self.preview_source(settings) else {
            return None;
        };
        let engine = self.host.preview.as_ref()?;
        let events = Arc::clone(&self.events);
        let stream = engine.begin(
            language,
            Box::new(move |committed: &str, tentative: &str| {
                emit_stream_text(events.as_ref(), committed, tentative);
            }),
        );
        if stream.is_some() {
            info!(
                "Live preview: an engine of its own shows this dictation's words \
                 (language '{}') beside model '{}'",
                language, settings.selected_model
            );
            self.stream_active.store(true, Ordering::Release);
        } else {
            info!(
                "Live preview: the engine beside the model can't run now; \
                 this dictation shows no words while it records"
            );
        }
        stream
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use danywhere_core::audio_stream::LiveFrames;
    use danywhere_core::events::CoreEvent;
    use danywhere_core::live_preview::testing::RecordingPreview;
    use danywhere_core::settings::{AppSettings, OverlayStyle};

    use super::super::testing::{manager, manager_with_preview};

    /// None of the catalog's models, so nothing says it streams.
    const MODEL: &str = "a-model-that-does-not-stream";
    /// One frame as the recorder hands them out: 32 ms at 16 kHz.
    const FRAME: [f32; 512] = [0.25; 512];

    /// A German dictation with the live overlay and [`MODEL`].
    fn settings() -> AppSettings {
        let mut settings = danywhere_core::settings::get_default_settings();
        settings.selected_model = MODEL.to_string();
        settings.overlay_style = OverlayStyle::Live;
        settings.selected_language = "de-DE".to_string();
        settings.long_form_chunking = false;
        settings
    }

    /// Waits until `done`, two seconds at most; whether it came.
    fn wait_until(done: impl Fn() -> bool) -> bool {
        let limit = Instant::now() + Duration::from_secs(2);
        while !done() {
            if Instant::now() > limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    /// The live texts sent to the frontend since the last look.
    fn live_texts(events: Vec<CoreEvent>) -> Vec<(String, String)> {
        events
            .into_iter()
            .filter_map(|event| match event {
                CoreEvent::StreamText {
                    committed,
                    tentative,
                } => Some((committed, tentative)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_engine_previews_a_german_or_english_dictation_with_the_live_overlay() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview)));

        assert!(manager.previews_beside_model(&settings()));
        let mut english = settings();
        english.selected_language = "en".to_string();
        assert!(manager.previews_beside_model(&english));

        let mut french = settings();
        french.selected_language = "fr".to_string();
        assert!(!manager.previews_beside_model(&french));
        let mut detected = settings();
        detected.selected_language = "auto".to_string();
        assert!(!manager.previews_beside_model(&detected));
        let mut pill = settings();
        pill.overlay_style = OverlayStyle::Minimal;
        assert!(!manager.previews_beside_model(&pill));
    }

    #[test]
    fn without_a_preview_engine_no_dictation_is_previewed_beside_its_model() {
        let data = tempfile::tempdir().unwrap();
        let (manager, _fakes) = manager(data.path());
        assert!(!manager.previews_beside_model(&settings()));
    }

    #[test]
    fn the_worker_feeds_the_preview_and_leaves_the_text_to_the_model() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));

        manager.start_stream(settings());
        let router = manager.stream_router();
        for _ in 0..3 {
            router.feed(&FRAME);
        }
        assert!(
            wait_until(|| preview.samples() == 3 * FRAME.len()),
            "the preview got {} of {} samples",
            preview.samples(),
            3 * FRAME.len()
        );
        assert_eq!(preview.languages(), vec!["de".to_string()]);
        assert!(
            manager.is_streaming(),
            "the overlay keeps its live look until the dictation ends"
        );

        // What the engine shows is the overlay's live text.
        fakes.events.take();
        assert!(preview.show("Heute prüfen", " wir"));
        assert_eq!(
            live_texts(fakes.events.take()),
            vec![("Heute prüfen".to_string(), " wir".to_string())]
        );

        // The recording stops: the preview ends before anything else, and
        // there is no live result, so the dictation's model transcribes
        // the recording in batch.
        let live = manager
            .finalize_live(3 * FRAME.len())
            .expect("nothing cancelled the finalize");
        assert!(live.is_none());
        assert_eq!(preview.ended(), 1);
        assert!(!preview.show("too", "late"));
        assert!(wait_until(|| !manager.is_streaming()));
    }

    #[test]
    fn a_cancelled_recording_ends_its_preview() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));

        manager.start_stream(settings());
        let router = manager.stream_router();
        router.feed(&FRAME);
        assert!(
            wait_until(|| preview.samples() == FRAME.len()),
            "the preview got {} samples",
            preview.samples()
        );

        manager.cancel_stream();
        assert!(
            wait_until(|| preview.ended() == 1),
            "the preview ends with the recording"
        );
        assert!(!manager.is_streaming());
        // Frames that come after the cancel go nowhere.
        router.feed(&FRAME);
        assert_eq!(preview.samples(), FRAME.len());
    }

    #[test]
    fn without_a_preview_engine_the_worker_is_as_it_was() {
        let data = tempfile::tempdir().unwrap();
        let (manager, fakes) = manager(data.path());

        manager.start_stream(settings());
        let router = manager.stream_router();
        fakes.events.take();
        router.feed(&FRAME);
        assert!(!manager.is_streaming());
        let live = manager
            .finalize_live(FRAME.len())
            .expect("nothing cancelled the finalize");
        assert!(live.is_none());
        assert!(live_texts(fakes.events.take()).is_empty());
        assert!(!manager.is_streaming());
    }
}
