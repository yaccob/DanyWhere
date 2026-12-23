//! DanyWhere: the app's side of a redo's ports (`profile_redo::RedoPorts`,
//! layer rework, strand W6): the stored settings, the application in front,
//! the overlay and the tray, the notices, the last dictation, the
//! post-processing with the app's providers, History and the speech model,
//! on [`AppSide`] as the core's other ports (N11).

use std::sync::Arc;

use tauri::Manager;

use crate::app_ports::AppSide;
use danywhere_core::app_profiles::FrontmostApp;
use danywhere_core::dictation_context::{ContextQuery, EntryContextOutcome, WordReplacement};
use danywhere_core::history_entry::{HistoryEntry, TranscribedWith};
use danywhere_core::history_versions::{PostProcessTarget, PostProcessed};
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::profile_redo::{MadeWith, RedoPorts};
use danywhere_core::settings::AppSettings;
use danywhere_core::surface::Surface;
use danywhere_core::transcription_result::Transcription;
use danywhere_storage::history::HistoryManager;
use danywhere_storage::save_queue::BesideTheText;
use danywhere_transcription::transcription::TranscriptionManager;

impl AppSide {
    fn history(&self) -> tauri::State<'_, Arc<HistoryManager>> {
        self.0.state::<Arc<HistoryManager>>()
    }
}

impl RedoPorts for AppSide {
    fn stored_settings(&self) -> AppSettings {
        crate::settings_store::get_settings(&self.0)
    }

    fn frontmost(&self) -> &dyn FrontmostApp {
        &danywhere_platform::window_capture::SystemFrontmost
    }

    fn dictation_look(&self, stored: &AppSettings) -> AppSettings {
        self.0
            .state::<danywhere_core::app_profiles::CurrentDictation>()
            .settings(stored)
    }

    fn surface(&self) -> &dyn Surface {
        self
    }

    fn notices(&self) -> &dyn NoticeBoard {
        self
    }

    fn made_with(&self, entry_id: i64) -> Option<MadeWith> {
        super::dictation_state(&self.0)
            .last_dictation()
            .made_with(entry_id)
    }

    fn recording_session(&self) -> u64 {
        super::dictation_state(&self.0).sessions().current()
    }

    fn name_check_decided(
        &self,
        sign: danywhere_core::server_sign::RedoSign,
        asks: bool,
        written: Option<&danywhere_core::history_versions::StepServer>,
    ) {
        crate::dictation_place::redo_name_check(&self.0, sign, asks, written);
    }

    fn remember(&self, made: MadeWith) {
        super::dictation_state(&self.0)
            .last_dictation()
            .remember(made);
    }

    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        query: &ContextQuery,
        instruction: Option<&str>,
        sign: danywhere_core::server_sign::RedoSign,
    ) -> ProcessedTranscription {
        // As a dictation's own post-processing tells it
        // (`app_ports::dictation_flow`): the redo's ➤ names the profile's
        // provider once it takes over from the server.
        // DanyWhere: "Forward typed keys" holds as long as it may take
        // where a dictation waits for it (the redo for the application in
        // front at its end); History's jobs post-process here too, and hold
        // nothing (`TranscriptionManager::work_step`).
        if post_process {
            self.0.state::<Arc<TranscriptionManager>>().work_step(
                danywhere_core::llm_timeouts::post_process_step(
                    settings,
                    transcription,
                    instruction,
                    danywhere_core::collected_context::text_bytes(&query.pieces),
                    danywhere_core::dictation_context::earlier_bytes_at_most(
                        &settings.dictation_context,
                    ),
                ),
            );
        }
        let app = self.0.clone();
        let way_back = Some(
            Box::new(move || crate::dictation_place::redo_fell_back(&app, sign))
                as crate::actions::WayBack,
        );
        // DanyWhere: a text waits for what a redo makes, so it never waits
        // for History's database.
        let history = BesideTheText(Arc::clone(&self.history()));
        danywhere_core::runtime::block_on(crate::actions::process_transcription_output_with(
            &self.0,
            Some(&history),
            settings,
            transcription,
            post_process,
            query,
            None,
            instruction,
            way_back,
        ))
    }

    fn store_post_processing(
        &self,
        entry_id: i64,
        target: PostProcessTarget,
        result: PostProcessed,
    ) -> anyhow::Result<()> {
        self.history()
            .store_post_processing(entry_id, target, result)
            .map(|_| ())
    }

    fn record_entry_context(
        &self,
        entry_id: i64,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> anyhow::Result<()> {
        self.history()
            .record_entry_context(entry_id, None, word_replacements, context_entry_ids)
    }

    fn record_context_outcome(
        &self,
        entry_id: i64,
        outcome: Option<&EntryContextOutcome>,
    ) -> anyhow::Result<()> {
        self.history().record_context_outcome(entry_id, outcome)
    }

    fn mark_selection_sent(&self, entry_id: i64) -> anyhow::Result<()> {
        self.history().mark_selection_sent(entry_id)
    }

    fn add_failed_request(
        &self,
        entry_id: i64,
        request: &danywhere_core::failed_request::FailedRequest,
    ) -> anyhow::Result<()> {
        self.history().add_failed_request(entry_id, request)
    }

    fn keep_failed_step(
        &self,
        entry_id: i64,
        step: &danywhere_core::failed_step::FailedStep,
    ) -> anyhow::Result<()> {
        self.history().keep_failed_step(entry_id, step)
    }

    fn entry_pieces(&self, entry_id: i64) -> Vec<danywhere_core::collected_context::ContextPiece> {
        self.history().entry_pieces_or_none(entry_id)
    }

    fn entry_text_pieces(&self, entry_id: i64) -> danywhere_core::history_entry::EntryTextPieces {
        self.history().entry_text_pieces_or_none(entry_id)
    }

    fn record_entry_text_pieces(
        &self,
        entry_id: i64,
        pieces: &danywhere_core::history_entry::EntryTextPieces,
    ) -> anyhow::Result<()> {
        self.history().record_entry_text_pieces(entry_id, pieces)
    }

    fn recording_samples(&self, entry: &HistoryEntry) -> anyhow::Result<Vec<f32>> {
        HistoryManager::recording_samples_in(entry, self.history().recordings_dir())
    }

    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        let transcription = self.0.state::<Arc<TranscriptionManager>>();
        transcription.load_wanted_model_after_current(&settings.selected_model, false);
        transcription.transcribe_batch(samples, settings)
    }

    fn update_transcription(
        &self,
        entry_id: i64,
        transcription: String,
        post_processed: Option<String>,
        prompt: Option<String>,
        made_with: TranscribedWith,
        post_process_requested: bool,
        text_pieces: usize,
    ) -> anyhow::Result<()> {
        self.history()
            .update_transcription(
                entry_id,
                transcription,
                post_processed,
                prompt,
                made_with,
                post_process_requested,
            )
            .and_then(|_| {
                if text_pieces == 0 {
                    return Ok(());
                }
                self.history()
                    .count_text_pieces_on_top(entry_id, text_pieces)
                    .map(|_| ())
            })
    }
}

#[cfg(test)]
mod tests {
    /// DanyWhere (review of 2026-11-26, finding 1), the app's half: a redo
    /// that asks for no post-processing (`profile_redo`'s
    /// `transcribing_again_for_a_profile_set_to_never_sends_nothing`) sends
    /// nothing to the provider, the entry's spoken instruction neither.
    #[test]
    fn a_redo_without_post_processing_sends_nothing_with_an_instruction() {
        use danywhere_core::llm_test_server::{llm_server, POLISHED};
        let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
        let mut settings = danywhere_core::settings::get_default_settings();
        settings.selected_model = "whisper".to_string();
        settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
        settings.post_process_provider_id = "openai".to_string();
        let provider = settings
            .post_process_providers
            .iter_mut()
            .find(|provider| provider.id == "openai")
            .expect("the provider exists");
        provider.base_url = url;
        provider.supports_structured_output = false;
        settings
            .post_process_models
            .insert("openai".to_string(), "model".to_string());
        // The provider needs a key (`post_process_setup`).
        settings
            .post_process_api_keys
            .insert("openai".to_string(), "sk-test".to_string());
        let processed =
            danywhere_core::runtime::block_on(crate::actions::process_transcription_with_settings(
                None,
                &settings,
                "hallo",
                Some("translate it into Polish"),
                false,
                None,
                |_| None,
            ));
        assert_eq!(processed.final_text, "hallo");
        assert_eq!(processed.post_processed_text, None);
        assert_eq!(processed.post_process_failure, None);
        assert!(
            requests
                .recv_timeout(std::time::Duration::from_millis(500))
                .is_err(),
            "no request left the computer"
        );
    }
}
