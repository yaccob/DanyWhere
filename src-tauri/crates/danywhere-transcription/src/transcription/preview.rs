//! DanyWhere: a recording's live preview from a model of its own, beside
//! the dictation's model (`danywhere_core::live_preview`). The preview hears
//! what the dictation's model hears (the recorder's voice-passed frames,
//! straight from the stream router, not through the model's worker) and
//! never gives text to the dictation: the inserted text is the model's.
//!
//! DanyWhere: a server shows the words only of a recording that goes to it
//! anyway, to be transcribed there. The recording of a model this computer
//! runs is previewed by this computer's own preview or, where that can't
//! run, by none, as without a server.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use danywhere_core::dictation_place::SelectedModel;
use danywhere_core::live_preview::{
    preview_source, why_no_preview, PreviewEngine, PreviewSource, PreviewStream,
    PreviewUnavailable, PREVIEW_MODEL_ID,
};
use danywhere_core::preview_hint::{preview_hint, PreviewHint, Recording};
use danywhere_core::server_sign::{audio_goes_to_server, Holder};
use danywhere_core::settings::AppSettings;
use log::{debug, info};

use super::stream::emit_stream_text;
use super::TranscriptionManager;

impl TranscriptionManager {
    /// DanyWhere: whether the server transcribes a recording with
    /// `settings`, whose model `holder` holds, so that it gets the audio
    /// anyway: the answer the overlay's cloud gives
    /// (`danywhere_core::server_sign`).
    /// Not one that may end with a step whose model runs here alone: which
    /// end it takes is known only once it is spoken.
    fn server_transcribes(&self, settings: &AppSettings, holder: &Holder) -> bool {
        if danywhere_core::step_models::an_end_stays_here(settings) {
            return false;
        }
        self.host.server.as_deref().is_some_and(|server| {
            audio_goes_to_server(
                settings,
                Some(server.link()),
                &SelectedModel {
                    id: &settings.selected_model,
                    // Only the lines that name the place show it.
                    name: "",
                    files_here: self.runs_here(&settings.selected_model),
                    files_idle: false,
                },
                server.credential(),
                holder,
            )
        })
    }

    /// DanyWhere: the preview for a recording the server transcribes, or
    /// (`by_server`: `false`) for one this computer does, which no server
    /// is asked to show.
    fn preview_engine(&self, by_server: bool) -> Option<&dyn PreviewEngine> {
        let preview = self.host.preview.as_deref()?;
        match preview.on_this_computer() {
            Some(own) if !by_server => Some(own),
            _ => Some(preview),
        }
    }

    /// Where the preview of a dictation with `settings` comes from, as far
    /// as it is known before its model is loaded: what the model registry
    /// says of the model, as the start's plan does (`dictation_start`), so
    /// the overlay and the worker agree. `engine`: who would show it
    /// ([`preview_engine`](Self::preview_engine)).
    fn preview_source(
        &self,
        settings: &AppSettings,
        engine: Option<&dyn PreviewEngine>,
    ) -> PreviewSource {
        let model_streams = self
            .model_manager
            .get_model_info(&settings.selected_model)
            .is_some_and(|model| model.supports_streaming);
        // Asked only where the answer counts: it looks at files.
        let ready = settings.live_preview_beside_model
            && !model_streams
            && engine.is_some_and(|preview| match preview.ready() {
                Ok(()) => true,
                Err(reason) => {
                    debug!(
                        "Live preview: the preview's model can't show this dictation's \
                         words ({reason:?}); the dictation shows what it showed without \
                         the setting"
                    );
                    false
                }
            });
        preview_source(
            settings.live_preview_beside_model,
            settings.overlay_style,
            model_streams,
            &settings.selected_language,
            &settings.spoken_languages,
            ready,
        )
    }

    /// Whether the preview's model shows the words of a dictation with
    /// `settings` beside its model, which then needn't stream itself
    /// (`dictation_start::StartModel::previews_beside_model`). `false`
    /// whenever it can't: the dictation is then planned as without the
    /// setting.
    pub fn previews_beside_model(&self, settings: &AppSettings) -> bool {
        let by_server = self.server_transcribes(settings, &self.dictation_holder());
        matches!(
            self.preview_source(settings, self.preview_engine(by_server)),
            PreviewSource::BesideModel { .. }
        )
    }

    /// Why a dictation in `selected_language`, by a profile that names
    /// `spoken_languages`, gets no words from the preview's model now, for
    /// the settings to say under its switch; `None` when it does. Without
    /// a preview (a headless run) there is no helper. DanyWhere: `settings`
    /// say with which model it would start, so whether a server would show
    /// its words or this computer has to.
    pub fn preview_unavailable(
        &self,
        settings: &AppSettings,
        selected_language: &str,
        spoken_languages: &[String],
    ) -> Option<PreviewUnavailable> {
        let by_server = self.server_transcribes(settings, &self.holder());
        let ready = match self.preview_engine(by_server) {
            Some(preview) => preview.ready(),
            None => Err(PreviewUnavailable::NoHelper),
        };
        why_no_preview(selected_language, spoken_languages, ready)
    }

    /// DanyWhere: what the overlay says of a dictation with `settings` that
    /// shows no words only because the preview's model isn't downloaded
    /// (`danywhere_core::preview_hint`). Asked at its start and again while
    /// it records, since the download may begin and a server may take over.
    pub fn preview_hint(&self, settings: &AppSettings) -> Option<PreviewHint> {
        preview_hint(settings, || {
            let model = |id: &str| self.model_manager.get_model_info(id);
            let by_server = self.server_transcribes(settings, &self.dictation_holder());
            Recording {
                model_streams: model(&settings.selected_model)
                    .is_some_and(|model| model.supports_streaming),
                by_server,
                ready: self
                    .preview_engine(by_server)
                    .map_or(Err(PreviewUnavailable::NoHelper), |preview| preview.ready()),
                downloading: model(PREVIEW_MODEL_ID).is_some_and(|model| model.is_downloading),
            }
        })
    }

    /// DanyWhere: whether the preview of a dictation with `settings`, begun
    /// now, would hand its recording to a server. Starts nothing.
    pub(super) fn preview_goes_to_server(&self, settings: &AppSettings) -> bool {
        let by_server = self.server_transcribes(settings, &self.dictation_holder());
        let engine = self.preview_engine(by_server);
        matches!(
            self.preview_source(settings, engine),
            PreviewSource::BesideModel { .. }
        ) && engine.is_some_and(|preview| preview.goes_to_server())
    }

    /// Begins the preview of a recording with `settings` in the preview's
    /// model, when it shows this dictation's words
    /// ([`previews_beside_model`](Self::previews_beside_model)); its text
    /// goes to the overlay as the live text. While it runs the dictation
    /// counts as streaming, so the overlay keeps its live look until the
    /// dictation ends (the worker's guard takes that back). DanyWhere:
    /// `to_server`: a server may show it, as the worker decided
    /// ([`preview_goes_to_server`](Self::preview_goes_to_server)); without
    /// it none is asked, whatever the link says by now.
    pub(super) fn begin_preview(
        &self,
        settings: &AppSettings,
        to_server: bool,
    ) -> Option<Box<dyn PreviewStream>> {
        let engine = self.preview_engine(to_server)?;
        let PreviewSource::BesideModel { language } = self.preview_source(settings, Some(engine))
        else {
            return None;
        };
        let events = Arc::clone(&self.events);
        // DanyWhere: begun through the gate an unload of the preview's model
        // takes (`unasked_unload`): one under way is waited for, and the
        // model loaded again; one that comes after sees this recording.
        let gate = self.owed_unload();
        let stream = engine.begin(
            language,
            Box::new(move |committed: &str, tentative: &str| {
                // The preview's model confirms a word once the next begins.
                emit_stream_text(events.as_ref(), committed, tentative, true);
            }),
        );
        drop(gate);
        if stream.is_some() {
            info!(
                "Live preview: the preview's model shows this dictation's words \
                 (language '{}') beside model '{}'",
                language.unwrap_or("left to it"),
                danywhere_core::model_choice::for_log(&settings.selected_model)
            );
            self.stream_active.store(true, Ordering::Release);
        } else {
            info!(
                "Live preview: the preview's model can't run now; this dictation shows no \
                 words while it records"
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
    use danywhere_core::live_preview::PreviewUnavailable;
    use danywhere_core::settings::{AppSettings, OverlayStyle};

    use super::super::testing::{manager, manager_with_preview};

    /// None of the catalog's models, so nothing says it streams.
    const MODEL: &str = "a-model-that-does-not-stream";
    /// One frame as the recorder hands them out: 32 ms at 16 kHz.
    const FRAME: [f32; 512] = [0.25; 512];

    /// A German dictation with the setting on, the live overlay and
    /// [`MODEL`].
    fn settings() -> AppSettings {
        let mut settings = danywhere_core::settings::get_default_settings();
        settings.selected_model = MODEL.to_string();
        settings.overlay_style = OverlayStyle::Live;
        settings.selected_language = "de-DE".to_string();
        settings.long_form_chunking = false;
        settings.live_preview_beside_model = true;
        settings
    }

    /// Waits until `done`, two seconds at most; whether it came.
    fn wait_until(done: impl Fn() -> bool) -> bool {
        let limit = Instant::now() + Duration::from_secs(30);
        while !done() {
            if Instant::now() > limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    /// The live texts sent to the frontend since the last look: confirmed,
    /// tentative, and whether their source confirms while it records.
    fn live_texts(events: Vec<CoreEvent>) -> Vec<(String, String, bool)> {
        events
            .into_iter()
            .filter_map(|event| match event {
                CoreEvent::StreamText {
                    committed,
                    tentative,
                    confirms_while_recording,
                } => Some((committed, tentative, confirms_while_recording)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn with_the_setting_a_dictation_in_a_language_of_the_previews_model_with_the_live_overlay_is_previewed(
    ) {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview)));

        assert!(manager.previews_beside_model(&settings()));
        let mut english = settings();
        english.selected_language = "en".to_string();
        assert!(manager.previews_beside_model(&english));

        // Any language the preview's model knows, Spanish too.
        let mut spanish = settings();
        spanish.selected_language = "es".to_string();
        assert!(manager.previews_beside_model(&spanish));
        // Slovenian is none of its languages.
        let mut slovenian = settings();
        slovenian.selected_language = "sl".to_string();
        assert!(!manager.previews_beside_model(&slovenian));
        // Detected, by a profile that has not said what it speaks.
        let mut detected = settings();
        detected.selected_language = "auto".to_string();
        detected.spoken_languages = Vec::new();
        assert!(!manager.previews_beside_model(&detected));
        let mut pill = settings();
        pill.overlay_style = OverlayStyle::Minimal;
        assert!(!manager.previews_beside_model(&pill));
    }

    #[test]
    fn a_dictation_whose_language_is_detected_leaves_it_to_the_previews_model() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));
        let mut detected = settings();
        detected.selected_language = "auto".to_string();
        detected.spoken_languages = vec!["de".to_string(), "en".to_string()];
        assert!(manager.previews_beside_model(&detected));

        manager.start_stream(detected);
        assert!(
            wait_until(|| preview.languages() == vec![None]),
            "the preview is told no language: {:?}",
            preview.languages()
        );
        manager.cancel_stream();
    }

    #[test]
    fn without_the_setting_no_dictation_is_previewed_beside_its_model() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));
        let mut off = settings();
        off.live_preview_beside_model = false;
        assert!(!manager.previews_beside_model(&off));

        // And nothing of the preview starts for it.
        manager.start_stream(off);
        let live = manager
            .finalize_live(0)
            .expect("nothing cancelled the finalize");
        assert!(live.outcome.is_none());
        assert!(preview.languages().is_empty());
    }

    #[test]
    fn a_preview_that_cannot_run_leaves_the_dictation_as_it_was() {
        let data = tempfile::tempdir().unwrap();
        for reason in [
            PreviewUnavailable::NotThisComputer,
            PreviewUnavailable::NoHelper,
            PreviewUnavailable::NoModel,
            PreviewUnavailable::NotPrepared,
            PreviewUnavailable::Failing,
        ] {
            let preview = RecordingPreview::default();
            preview.make_unavailable(reason);
            let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview)));
            // Known before the overlay is chosen: no live overlay without
            // words.
            assert!(!manager.previews_beside_model(&settings()), "{reason:?}");
        }
    }

    #[test]
    fn the_settings_can_ask_why_the_preview_cannot_run() {
        let data = tempfile::tempdir().unwrap();
        let (without, _fakes) = manager(data.path());
        assert_eq!(
            without.preview_unavailable(&settings(), "de", &[]),
            Some(PreviewUnavailable::NoHelper)
        );

        let preview = RecordingPreview::default();
        let (with, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));
        assert_eq!(with.preview_unavailable(&settings(), "de", &[]), None);
        // The scope's language counts: the one the row's page shows.
        assert_eq!(
            with.preview_unavailable(&settings(), "sl", &[]),
            Some(PreviewUnavailable::OtherLanguage)
        );
        preview.make_unavailable(PreviewUnavailable::NoModel);
        assert_eq!(
            with.preview_unavailable(&settings(), "de", &[]),
            Some(PreviewUnavailable::NoModel)
        );
    }

    #[test]
    fn without_a_preview_engine_no_dictation_is_previewed_beside_its_model() {
        let data = tempfile::tempdir().unwrap();
        let (manager, _fakes) = manager(data.path());
        assert!(!manager.previews_beside_model(&settings()));
    }

    #[test]
    fn the_preview_hears_the_recording_and_leaves_the_text_to_the_model() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));

        manager.start_stream(settings());
        assert!(
            wait_until(|| preview.languages() == vec![Some("de".to_string())]),
            "the preview begins with the recording, in its language: {:?}",
            preview.languages()
        );
        let router = manager.stream_router();
        for _ in 0..3 {
            router.feed(&FRAME);
        }
        assert_eq!(
            preview.samples(),
            3 * FRAME.len(),
            "the preview gets every frame as it comes, without waiting for a worker"
        );
        assert!(
            manager.is_streaming(),
            "the overlay keeps its live look until the dictation ends"
        );

        // What the preview shows is the overlay's live text, from a source
        // that confirms while it records.
        fakes.events.take();
        assert!(preview.show("Heute prüfen", " wir"));
        assert_eq!(
            live_texts(fakes.events.take()),
            vec![("Heute prüfen".to_string(), " wir".to_string(), true)]
        );

        // The recording stops: the preview ends before anything else, and
        // there is no live result, so the dictation's model transcribes
        // the recording in batch.
        let live = manager
            .finalize_live(3 * FRAME.len())
            .expect("nothing cancelled the finalize");
        assert!(live.outcome.is_none());
        assert_eq!(preview.ended(), 1);
        assert!(!preview.show("too", "late"));
        assert!(wait_until(|| !manager.is_streaming()));
        // Frames that come after the end go nowhere.
        router.feed(&FRAME);
        assert_eq!(preview.samples(), 3 * FRAME.len());
    }

    #[test]
    fn the_preview_hears_while_the_dictations_model_still_loads() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));

        // The dictation's model is loading: its worker waits for it.
        *manager.is_loading.lock().unwrap() = true;
        manager.start_stream(settings());
        assert!(
            wait_until(|| preview.languages().len() == 1),
            "the preview begins before the model is loaded"
        );
        let router = manager.stream_router();
        router.feed(&FRAME);
        router.feed(&FRAME);
        assert_eq!(
            preview.samples(),
            2 * FRAME.len(),
            "the preview's words don't wait for the dictation's model"
        );

        // The load ends; the recording stops.
        *manager.is_loading.lock().unwrap() = false;
        manager.loading_condvar.notify_all();
        let live = manager
            .finalize_live(2 * FRAME.len())
            .expect("nothing cancelled the finalize");
        assert!(live.outcome.is_none());
        assert_eq!(preview.ended(), 1);
    }

    #[test]
    fn a_cancelled_recording_ends_its_preview() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));

        manager.start_stream(settings());
        assert!(wait_until(|| preview.languages().len() == 1));
        let router = manager.stream_router();
        router.feed(&FRAME);
        assert_eq!(preview.samples(), FRAME.len());

        manager.cancel_stream();
        assert_eq!(preview.ended(), 1, "the preview ends with the recording");
        assert!(!manager.is_streaming());
        // Frames that come after the cancel go nowhere.
        router.feed(&FRAME);
        assert_eq!(preview.samples(), FRAME.len());
    }

    #[test]
    fn letting_the_dictations_model_go_lets_the_previews_model_go() {
        let data = tempfile::tempdir().unwrap();
        let preview = RecordingPreview::default();
        let (manager, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));
        assert_eq!(preview.unloads(), 0);
        // After the time without use, at once after a dictation or by
        // hand: every unload goes this way.
        manager.unload_model().expect("the model unloads");
        assert_eq!(preview.unloads(), 1);
        manager.request_unload();
        assert_eq!(preview.unloads(), 2);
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
        assert!(live.outcome.is_none());
        assert!(live_texts(fakes.events.take()).is_empty());
        assert!(!manager.is_streaming());
    }

    // DanyWhere: History says whether a DanyWhere server got a recording
    // (`danywhere_core::history_versions::VersionStep::server`).
    #[test]
    fn a_recording_previewed_in_a_server_ends_saying_that_the_server_got_it() {
        let data = tempfile::tempdir().unwrap();
        for in_a_server in [true, false] {
            let preview = RecordingPreview::default();
            if in_a_server {
                preview.run_in_a_server();
            }
            let (manager, _fakes) =
                manager_with_preview(data.path(), Some(Arc::new(preview.clone())));

            manager.start_stream(settings());
            let router = manager.stream_router();
            assert!(
                wait_until(|| {
                    router.feed(&FRAME);
                    preview.samples() > 0
                }),
                "the preview hears the recording"
            );
            let live = manager
                .finalize_live(FRAME.len())
                .expect("nothing cancelled the finalize");
            assert_eq!(live.previewed_by_server, in_a_server);
            assert_eq!(preview.ended(), 1);
        }
    }

    // DanyWhere: the overlay's sign says from the recording's start that
    // its audio goes to the server for its words
    // (`danywhere_core::server_sign`).
    #[test]
    fn a_recording_previewed_in_a_server_says_that_its_audio_went_out() {
        let data = tempfile::tempdir().unwrap();
        for in_a_server in [true, false] {
            let preview = RecordingPreview::default();
            if in_a_server {
                preview.run_in_a_server();
            }
            let (manager, _fakes) =
                manager_with_preview(data.path(), Some(Arc::new(preview.clone())));
            manager.dictation_begins();
            assert_eq!(manager.audio_sent(), None);

            manager.start_stream(settings());
            let router = manager.stream_router();
            assert!(
                wait_until(|| {
                    router.feed(&FRAME);
                    preview.samples() > 0
                }),
                "the preview hears the recording"
            );
            assert_eq!(manager.audio_sent().is_some(), in_a_server);
            manager.cancel_stream();
            // The next dictation begins with nothing sent.
            manager.dictation_begins();
            assert_eq!(manager.audio_sent(), None);
        }
    }
}
