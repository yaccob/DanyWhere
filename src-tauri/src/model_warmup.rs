//! DanyWhere: loads a post-processing model that runs on this computer
//! (Ollama, LM Studio, llama-server …) when a dictation starts, so that its
//! cold start falls into the speaking time instead of coming after it.
//!
//! A local server unloads an idle model after a while (Ollama: 5 min), and
//! loading a 12B model again took 31 s on an M1 Pro. A tiny request at the
//! start of the recording has the server load it while the user speaks.
//! The request runs on its own, never holds up the recording, and its errors
//! only go to the log.

use danywhere_core::settings::{
    AppSettings, PostProcessMode, PostProcessProvider, APPLE_INTELLIGENCE_PROVIDER_ID,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a warm-up may take: loading a large model from disk can take
/// well over half a minute.
const WARMUP_TIME_LIMIT: Duration = Duration::from_secs(180);

/// One warm-up at a time; a dictation started while one runs needs no other.
static IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Whether `base_url` points at this computer: `localhost` or a loopback
/// address (`127.0.0.0/8`, `::1`; `proxy_bypass::Reach::ThisComputer`).
/// Anything else, including an address in the local network, counts as
/// leaving the computer: a server there is not warmed up.
pub fn is_local_base_url(base_url: &str) -> bool {
    crate::http_route::reach_of_url(base_url)
        == Some(danywhere_core::proxy_bypass::Reach::ThisComputer)
}

/// What a warm-up loads: the provider, its model and its key (no `Debug`,
/// so the key can't end up in a log line).
#[derive(Clone)]
pub struct Warmup {
    pub provider: PostProcessProvider,
    pub model: String,
    pub api_key: String,
    /// DanyWhere: the fixed start of the request's system prompt
    /// ([`warmup_system`]), so the server reads it while the user speaks.
    pub system: Option<String>,
    /// DanyWhere: the schema the request will ask for, when the provider
    /// takes one (`llm_request::answer_schema`): Sharplight writes
    /// it into the system prompt, so the warm-up sends it too.
    pub json_schema: Option<serde_json::Value>,
}

/// The fixed start of the post-processing request's system prompt for
/// `settings`: the fixed form's beginning (`llm_request::warm_up_system`)
/// with the profile's prompts, without the word lists' terms (only those
/// near the dictation's text go along, `known_terms_choice`), earlier
/// dictations or the spoken instruction, which come after it. A server
/// that keeps its prompt cache (llama-server, Ollama) reads it while the
/// user speaks;
/// on an M1 Pro that is 2.5 s for the factory prompt and 9 s for a long
/// one of one's own (sidecar note `2026-11-28_1346_auftrag-lokales-modell`).
/// `None` for a prompt with `${output}`, which goes in its own form.
/// DanyWhere: the factory prompt in the language a local model will most
/// likely get it in, the dictation's expected language
/// (`prompt_choice::expected_dictation_language`); when the dictation turns
/// out to be in another, the server reads the prompt again after the roles.
pub fn warmup_system(settings: &AppSettings) -> Option<String> {
    use danywhere_core::local_models::prompt_choice;
    let choice = prompt_choice::for_dictation(
        settings,
        danywhere_core::local_models::bundled(),
        prompt_choice::expected_dictation_language(settings).as_deref(),
    );
    let localized = prompt_choice::localized(settings, &choice);
    let settings: &AppSettings = &localized;
    let prompts = danywhere_core::prompt_library::requested(settings);
    let instructions = danywhere_core::prompt_library::request_instructions(&prompts);
    if danywhere_core::prompt_frame::uses_output_placeholder(&instructions) {
        return None;
    }
    let texts: Vec<String> = prompts.iter().map(|prompt| prompt.prompt.clone()).collect();
    Some(danywhere_core::llm_request::warm_up_system(
        danywhere_core::llm_request::id_of(settings),
        &texts,
    ))
}

/// The warm-up a dictation needs: one when it post-processes (`post_process`,
/// as its profile's mode expects, `dictation_start::plan_start`) or may still
/// (the mode "only with an instruction key": the key may come during the
/// recording; user, 2026-11-28), and the profile may (not "never"), with a
/// provider on this computer that has a model.
pub fn warmup_for(settings: &AppSettings, post_process: bool) -> Option<Warmup> {
    if !may_post_process(settings, post_process) {
        return None;
    }
    let provider = settings.active_post_process_provider()?;
    // Apple Intelligence runs in this process, with nothing to load.
    if provider.id == APPLE_INTELLIGENCE_PROVIDER_ID || !is_local_base_url(&provider.base_url) {
        return None;
    }
    let stored = settings.post_process_models.get(&provider.id);
    // DanyWhere: the local provider's id names the model it stands for, the
    // suggested one when it is blank, missing or unknown, as its request
    // runs it (`local_llm::catalog::chosen`); the warm-up's key and the
    // background work's checks go by that model.
    let model = if provider.id == crate::local_llm::PROVIDER_ID {
        crate::local_llm::catalog::stored(stored.map(String::as_str))
            .id
            .to_string()
    } else {
        let model = stored?;
        if model.trim().is_empty() {
            return None;
        }
        model.clone()
    };
    Some(Warmup {
        provider: provider.clone(),
        model,
        api_key: settings
            .post_process_api_keys
            .get(&provider.id)
            .cloned()
            .unwrap_or_default(),
        system: warmup_system(settings),
        // The structured request (`actions`) asks for it whenever the
        // provider takes a schema: the schema of the most usual request,
        // one spoken part without a spoken instruction (`llm_request`).
        json_schema: provider.supports_structured_output.then(|| {
            danywhere_core::llm_request::answer_schema(
                1,
                false,
                danywhere_core::llm_request::counts_at(&provider.id),
            )
        }),
    })
}

/// Whether a dictation that begins now may be post-processed: it
/// post-processes (`post_process`), or may still (the mode "only with an
/// instruction key"), and its profile may (not "never").
fn may_post_process(settings: &AppSettings, post_process: bool) -> bool {
    (post_process || settings.post_process_mode == PostProcessMode::WithInstructionKey)
        && settings.post_process_mode.allows()
}

/// Starts the warm-up for a dictation that begins now, if it needs one,
/// with the DanyWhere server the app holds a session with (`server`;
/// `None`: none). Where the server post-processes the
/// dictation (`post_process_place`), its own model reads ahead instead and
/// nothing is loaded on this computer; where it was to and can't, nothing
/// warms up, unless the user's setting sends the dictation to the
/// profile's provider.
pub fn start_through(
    server: Option<&dyn danywhere_core::post_process_place::ServerPostProcess>,
    settings: &AppSettings,
    post_process: bool,
) {
    if let Some(warmup) = start_with(crate::local_llm::server(), server, settings, post_process) {
        send(warmup);
    }
}

/// [`start_through`] with `local` as the local model's server (`None`:
/// none runs here): tells it whether the recording that begins now will
/// need its model, and gives the warm-up to send, if any.
pub(crate) fn start_with(
    local: Option<&crate::local_llm::server::LocalServer>,
    server: Option<&dyn danywhere_core::post_process_place::ServerPostProcess>,
    settings: &AppSettings,
    post_process: bool,
) -> Option<Warmup> {
    let warmup = if may_post_process(settings, post_process)
        && crate::actions::warm_up_at_server(server, settings) != crate::actions::WarmUp::Here
    {
        None
    } else {
        warmup_for(settings, post_process)
    };
    // DanyWhere: only a recording that will need the local model keeps it
    // loaded while it runs (`local_llm::server`'s idle time); said at its
    // start and again when an instruction key came.
    if let Some(local) = local {
        local.recording_needs(needs_local_model(warmup.as_ref()));
    }
    warmup
}

/// Whether the dictation that `warmup` was made for is post-processed by
/// DanyWhere's local model; `None`: it warms up nothing on this computer.
pub fn needs_local_model(warmup: Option<&Warmup>) -> bool {
    warmup.is_some_and(|warmup| warmup.provider.id == crate::local_llm::PROVIDER_ID)
}

/// Sends `warmup` on its own, unless a warm-up runs already: at a
/// recording's start ([`start_through`]) and, for the local model, earlier
/// (`local_llm::prewarm`).
pub fn send(warmup: Warmup) {
    if IN_FLIGHT.swap(true, Ordering::SeqCst) {
        log::debug!("A warm-up of the post-processing model is already running");
        return;
    }
    log::info!(
        "Warming up the local post-processing model '{}' ({})",
        warmup.model,
        warmup.provider.id
    );
    danywhere_core::runtime::spawn(async move {
        let started = Instant::now();
        // ChatGPT's plan, the one provider asked with its session, is never
        // warmed up: its address isn't on this computer (`warmup_for`).
        match crate::llm_client::send_warmup_with_schema(
            None,
            &warmup.provider,
            &warmup.api_key,
            &warmup.model,
            warmup.system.as_deref(),
            warmup.json_schema.as_ref(),
            WARMUP_TIME_LIMIT,
        )
        .await
        {
            Ok(()) => {
                log::info!(
                    "Local post-processing model '{}' is ready after {:?}",
                    warmup.model,
                    started.elapsed()
                );
                // DanyWhere: the local model's server now holds this prompt;
                // an earlier warm-up skips it (`local_llm::prewarm`).
                if warmup.provider.id == crate::local_llm::PROVIDER_ID {
                    crate::local_llm::note_warmed(
                        &warmup.model,
                        crate::local_llm::prewarm::prompt_key(&warmup),
                    )
                    .await;
                }
            }
            Err(error) => log::warn!(
                "Warming up the local post-processing model '{}' failed after {:?}: {}",
                warmup.model,
                started.elapsed(),
                danywhere_core::log_without_words::error_without_words(&error)
            ),
        }
        IN_FLIGHT.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::settings::get_default_settings;

    #[test]
    fn localhost_and_loopback_addresses_are_on_this_computer() {
        for url in [
            "http://localhost:11434/v1",
            "http://LocalHost:1234/v1/",
            "http://127.0.0.1:1234/v1",
            "http://127.0.0.2:8080",
            "http://[::1]:8080/v1",
            "https://localhost/v1",
            "  http://localhost:11434/v1  ",
        ] {
            assert!(is_local_base_url(url), "{url} should be local");
        }
    }

    #[test]
    fn every_other_address_leaves_this_computer() {
        for url in [
            "https://api.openai.com/v1",
            "https://api.anthropic.com/v1",
            "http://192.168.1.10:11434/v1",
            "http://10.0.0.1:1234/v1",
            "http://localhost.example.com/v1",
            "http://example.com/localhost",
            "http://127.0.0.1.example.com/v1",
            "apple-intelligence://local",
            "localhost:11434",
            "not a url",
            "",
        ] {
            assert!(!is_local_base_url(url), "{url} should not be local");
        }
    }

    /// Default settings with post-processing on, the custom provider at
    /// `base_url` and `model` chosen for it.
    fn custom_settings(base_url: &str, model: &str) -> AppSettings {
        let mut settings = get_default_settings();
        settings.post_process_mode = danywhere_core::settings::PostProcessMode::Always;
        settings.post_process_provider_id = "custom".to_string();
        settings
            .post_process_provider_mut("custom")
            .expect("the custom provider exists")
            .base_url = base_url.to_string();
        settings
            .post_process_models
            .insert("custom".to_string(), model.to_string());
        settings
    }

    #[test]
    fn a_post_processing_dictation_warms_up_a_model_on_this_computer() {
        let settings = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        let warmup = warmup_for(&settings, true).expect("a warm-up");
        assert_eq!(warmup.provider.id, "custom");
        assert_eq!(warmup.provider.base_url, "http://localhost:11434/v1");
        assert_eq!(warmup.model, "gemma4:12b");
    }

    #[test]
    fn the_warmup_carries_the_providers_key() {
        let mut settings = custom_settings("http://127.0.0.1:1234/v1", "local-model");
        settings
            .post_process_api_keys
            .insert("custom".to_string(), "lm-studio-key".to_string());
        let warmup = warmup_for(&settings, true).expect("a warm-up");
        assert_eq!(warmup.api_key, "lm-studio-key");
    }

    #[test]
    fn a_dictation_without_post_processing_warms_up_nothing() {
        let settings = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        assert!(warmup_for(&settings, false).is_none());

        let mut switched_off = settings;
        switched_off.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
        assert!(warmup_for(&switched_off, true).is_none());
    }

    #[test]
    fn a_dictation_that_may_get_an_instruction_warms_up_at_its_start() {
        // "Only with an instruction key" (user, 2026-11-28): the start plans
        // no post-processing, but an instruction key may still come, so a
        // model on this computer loads while the user speaks.
        let mut settings = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        settings.post_process_mode = danywhere_core::settings::PostProcessMode::WithInstructionKey;
        let warmup = warmup_for(&settings, false).expect("a warm-up at the start");
        assert_eq!(warmup.model, "gemma4:12b");

        settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
        assert!(warmup_for(&settings, false).is_none());
    }

    #[test]
    fn a_profile_that_never_post_processes_warms_up_nothing() {
        let mut settings = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
        assert!(warmup_for(&settings, true).is_none());
        settings.post_process_mode = danywhere_core::settings::PostProcessMode::WithInstructionKey;
        assert!(warmup_for(&settings, true).is_some());
    }

    #[test]
    fn a_provider_in_the_cloud_is_never_warmed_up() {
        let mut settings = custom_settings("https://my-server.example.com/v1", "gemma4:12b");
        assert!(warmup_for(&settings, true).is_none());

        settings.post_process_provider_id = "openai".to_string();
        settings
            .post_process_models
            .insert("openai".to_string(), "gpt-5-mini".to_string());
        assert!(warmup_for(&settings, true).is_none());
    }

    /// Default settings with post-processing on and DanyWhere's local
    /// model as the provider.
    fn local_model_settings() -> AppSettings {
        let mut settings = get_default_settings();
        settings.post_process_mode = danywhere_core::settings::PostProcessMode::Always;
        if settings
            .post_process_provider(crate::local_llm::PROVIDER_ID)
            .is_none()
        {
            let mut local = settings
                .post_process_provider("custom")
                .expect("the custom provider exists")
                .clone();
            local.id = crate::local_llm::PROVIDER_ID.to_string();
            local.base_url = crate::local_llm::BASE_URL.to_string();
            settings.post_process_providers.push(local);
        }
        settings.post_process_provider_id = crate::local_llm::PROVIDER_ID.to_string();
        settings
    }

    // Only a dictation that post-processes with DanyWhere's local model
    // needs it: not one with a provider elsewhere, not another model on
    // this computer, not one without post-processing.
    #[test]
    fn only_a_dictation_with_the_local_model_needs_it() {
        let local = local_model_settings();
        assert!(needs_local_model(warmup_for(&local, true).as_ref()));
        assert!(!needs_local_model(warmup_for(&local, false).as_ref()));
        let mut never = local.clone();
        never.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
        assert!(!needs_local_model(warmup_for(&never, true).as_ref()));
        let mut instruction = local.clone();
        instruction.post_process_mode =
            danywhere_core::settings::PostProcessMode::WithInstructionKey;
        assert!(needs_local_model(warmup_for(&instruction, false).as_ref()));

        let ollama = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        assert!(!needs_local_model(warmup_for(&ollama, true).as_ref()));
        let mut cloud = local;
        cloud.post_process_provider_id = "openai".to_string();
        cloud
            .post_process_models
            .insert("openai".to_string(), "gpt-5-mini".to_string());
        assert!(!needs_local_model(warmup_for(&cloud, true).as_ref()));
    }

    // From a dictation's start to the local model's idle time, through the
    // app's own code: the start's warm-up step (`start_with`, which the
    // dictation's start runs through `start_through`) tells the local
    // model's server whether the recording will need the model, and the
    // server keeps it past its idle time while that recording runs. A
    // recording whose profile post-processes elsewhere doesn't keep it.
    #[tokio::test]
    async fn a_dictation_start_tells_the_local_models_idle_time_whether_it_needs_it() {
        use crate::local_llm::server::testing::{server, Behaviour, FakeLauncher, HOST};
        use crate::local_llm::server::IDLE_UNLOAD;
        use std::path::Path;
        use std::sync::atomic::Ordering;

        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let helper_runs = || alive.lock().unwrap()[0].load(Ordering::SeqCst);
        let local = server(launcher, std::time::Duration::from_secs(10));
        local
            .ensure(
                Path::new(HOST),
                Path::new("/m/a.gguf"),
                crate::local_llm::Asker::Request,
            )
            .await
            .expect("the local model loads");
        let idle_ends = Instant::now() + IDLE_UNLOAD;

        let warmup = start_with(Some(&local), None, &local_model_settings(), true);
        assert!(warmup.is_some(), "the local model warms up");
        local.unload_if_idle(idle_ends, true).await;
        assert!(helper_runs(), "the recording keeps the model");

        let mut cloud = local_model_settings();
        cloud.post_process_provider_id = "openai".to_string();
        cloud
            .post_process_models
            .insert("openai".to_string(), "gpt-5-mini".to_string());
        assert!(start_with(Some(&local), None, &cloud, true).is_none());
        // The recording before was a use until the last look.
        local.unload_if_idle(idle_ends + IDLE_UNLOAD, true).await;
        assert!(!helper_runs(), "a recording that won't need it lets it go");
    }

    #[test]
    fn a_local_provider_without_a_model_is_not_warmed_up() {
        assert!(warmup_for(&custom_settings("http://localhost:11434/v1", ""), true).is_none());
        assert!(warmup_for(&custom_settings("http://localhost:11434/v1", "  "), true).is_none());
    }

    #[test]
    fn the_warmup_carries_the_fixed_start_of_the_request() {
        use danywhere_core::llm_request::{self, Answering, Contents, Part, PartKind};
        let settings = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        let warmup = warmup_for(&settings, true).expect("a warm-up");
        let system = warmup.system.expect("the start of the system prompt");
        assert!(system.starts_with("You process a text that is inserted into another program."));
        let prompts: Vec<String> = danywhere_core::prompt_library::requested(&settings)
            .iter()
            .map(|prompt| prompt.prompt.clone())
            .collect();
        let terms = danywhere_core::word_lists::merged_vocabulary(&settings);
        let earlier = vec!["Früher diktiert.".to_string()];
        let parts = [Part {
            kind: PartKind::Spoken,
            text: "heute diktiert",
        }];
        // What the request without a spoken instruction sends starts with
        // it, with or without earlier dictations.
        for earlier in [&[][..], &earlier[..]] {
            let contents = Contents {
                id: llm_request::id_of(&settings),
                prompts: &prompts,
                terms: &terms,
                replaced: &[],
                earlier,
                parts: &parts,
                last_text: &[],
                pieces: &[],
                instruction: None,
            };
            let (request, _) = llm_request::build(&contents, Answering::Entries);
            assert!(request.starts_with(&system), "{earlier:?}");
        }
        // With one, the start is the same up to the roles, which name the
        // command then.
        let contents = Contents {
            id: llm_request::id_of(&settings),
            prompts: &prompts,
            terms: &terms,
            replaced: &[],
            earlier: &earlier,
            parts: &parts,
            last_text: &[],
            pieces: &[],
            instruction: Some("Mach das kürzer."),
        };
        let (request, _) = llm_request::build(&contents, Answering::Entries);
        let roles = system.find("What the roles mean").expect("the roles");
        assert_eq!(request[..roles], system[..roles]);
    }

    #[test]
    fn the_warmup_asks_for_the_schema_the_request_will() {
        let mut settings = custom_settings("http://127.0.0.1:1234/v1", "local-model");
        settings
            .post_process_provider_mut("custom")
            .expect("the custom provider exists")
            .supports_structured_output = true;
        let warmup = warmup_for(&settings, true).expect("a warm-up");
        assert_eq!(
            warmup.json_schema,
            Some(danywhere_core::llm_request::usual_answer_schema())
        );

        // A provider asked without a schema is warmed up without one.
        let plain = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        assert!(
            !plain
                .active_post_process_provider()
                .unwrap()
                .supports_structured_output
        );
        assert_eq!(
            warmup_for(&plain, true).expect("a warm-up").json_schema,
            None
        );
    }

    #[test]
    fn apple_intelligence_is_not_warmed_up() {
        let mut settings = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        settings.post_process_provider_id = APPLE_INTELLIGENCE_PROVIDER_ID.to_string();
        settings
            .post_process_models
            .insert(APPLE_INTELLIGENCE_PROVIDER_ID.to_string(), "0".to_string());
        assert!(warmup_for(&settings, true).is_none());
    }

    /// Settings with DanyWhere's local model `model` and the factory prompt
    /// active.
    fn local_settings(model: &str) -> AppSettings {
        use crate::local_llm::{BASE_URL, PROVIDER_ID};
        let mut settings = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        if settings.post_process_provider(PROVIDER_ID).is_none() {
            settings.post_process_providers.push(PostProcessProvider {
                id: PROVIDER_ID.to_string(),
                label: "DanyWhere".to_string(),
                base_url: BASE_URL.to_string(),
                allow_base_url_edit: false,
                models_endpoint: None,
                supports_structured_output: true,
                api_format: danywhere_core::settings::PostProcessApiFormat::OpenAi,
            });
        }
        settings.post_process_provider_id = PROVIDER_ID.to_string();
        settings
            .post_process_models
            .insert(PROVIDER_ID.to_string(), model.to_string());
        settings.post_process_prompt_order =
            vec![danywhere_core::prompt_library::PromptOrderEntry::new(
                "default_improve_transcriptions",
                true,
            )];
        settings
    }

    /// DanyWhere: the warm-up reads the factory prompt in the language the
    /// dictation's request will most likely carry it in: the language set
    /// for the transcription, else the first one picked in the setup
    /// (`prompt_choice::expected_dictation_language`).
    #[test]
    fn the_warmup_reads_the_factory_prompt_in_the_expected_language() {
        use danywhere_core::factory_prompts::in_language;
        use danywhere_core::prompt_frame::IMPROVE_TRANSCRIPTIONS;
        let spanish = in_language("es").expect("Spanish");

        let mut settings = local_settings("gemma-4-12b");
        settings.selected_language = "es".to_string();
        let system = warmup_system(&settings).expect("a system prompt");
        assert!(system.contains(spanish), "{system}");
        assert!(!system.contains(IMPROVE_TRANSCRIPTIONS));

        settings.selected_language = "auto".to_string();
        settings.spoken_languages = vec!["es".to_string(), "de".to_string()];
        assert!(warmup_system(&settings).unwrap().contains(spanish));

        // Nothing to expect: the English text.
        settings.spoken_languages.clear();
        assert!(warmup_system(&settings)
            .unwrap()
            .contains(IMPROVE_TRANSCRIPTIONS));

        // Gemma 4 12B did as well with the English text in German.
        let mut german = local_settings("gemma-4-12b");
        german.selected_language = "de".to_string();
        assert!(warmup_system(&german)
            .unwrap()
            .contains(IMPROVE_TRANSCRIPTIONS));

        // Another server on this computer gets the English text.
        let mut other = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        other.selected_language = "es".to_string();
        other.post_process_prompt_order = settings.post_process_prompt_order.clone();
        assert!(warmup_system(&other)
            .unwrap()
            .contains(IMPROVE_TRANSCRIPTIONS));
    }

    // Review of feat/more-local-models, finding 1: for DanyWhere's own model
    // an id the catalog lacks, a blank one or none stands for the suggested
    // model, so the warm-up names that model, as its request runs it, and
    // its key and the background work's checks go by that model.
    #[test]
    fn the_local_provider_warms_up_the_model_its_stored_id_stands_for() {
        use crate::local_llm::{catalog, BASE_URL, PROVIDER_ID};
        let mut settings = custom_settings("http://localhost:11434/v1", "gemma4:12b");
        if settings.post_process_provider(PROVIDER_ID).is_none() {
            settings.post_process_providers.push(PostProcessProvider {
                id: PROVIDER_ID.to_string(),
                label: "DanyWhere".to_string(),
                base_url: BASE_URL.to_string(),
                allow_base_url_edit: false,
                models_endpoint: None,
                supports_structured_output: true,
                api_format: danywhere_core::settings::PostProcessApiFormat::OpenAi,
            });
        }
        settings.post_process_provider_id = PROVIDER_ID.to_string();
        let suggested = catalog::suggested().id;
        for stored in [suggested, "gemma-3-12b-old", "", "  "] {
            settings
                .post_process_models
                .insert(PROVIDER_ID.to_string(), stored.to_string());
            let warmup = warmup_for(&settings, true);
            assert_eq!(
                warmup.map(|warmup| warmup.model),
                Some(suggested.to_string()),
                "{stored:?}"
            );
        }
        settings.post_process_models.remove(PROVIDER_ID);
        assert_eq!(
            warmup_for(&settings, true).map(|warmup| warmup.model),
            Some(suggested.to_string()),
            "nothing stored"
        );
    }
}
