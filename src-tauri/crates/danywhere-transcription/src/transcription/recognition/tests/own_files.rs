//! DanyWhere: a model file that is none of the catalog's default files (one
//! the person put into the models folder, or another quantization) while the
//! helper holds it. The catalog doesn't know its family; its header does, so
//! that a Whisper of the person's own is run as the catalog's Whisper is:
//! whole, with the word lists, and once more where it looks failed.

use super::*;
use danywhere_core::recognition::FileFamily;

const OWN: &str = "my-whisper";

fn push_str(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u64).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

/// A GGUF header that names `architecture` and nothing else.
fn gguf_of(architecture: &str) -> Vec<u8> {
    gguf_with(&[("general.architecture", architecture)], false)
}

/// A GGUF header with these texts; `streams`: and with the key that says
/// that the model streams.
fn gguf_with(texts: &[(&str, &str)], streams: bool) -> Vec<u8> {
    let mut out = b"GGUF".to_vec();
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&(texts.len() as u64 + u64::from(streams)).to_le_bytes());
    for (key, value) in texts {
        push_str(&mut out, key);
        out.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut out, value);
    }
    if streams {
        push_str(&mut out, "stt.capability.streaming");
        out.extend_from_slice(&7u32.to_le_bytes());
        out.push(1);
    }
    out
}

/// The helper holds the file `name` with the header `header`, which the app
/// knows as `model_id`: a run without a window names Sharplight.
fn file_in_the_helper(name: &str, model_id: &str, header: &[u8]) -> Setup {
    let mut settings = settings(false);
    settings.selected_model = model_id.to_string();
    let test = setup_with(settings);
    std::fs::write(test.data.path().join("models").join(name), header).unwrap();
    test.manager.model_manager.rescan_local_models().unwrap();
    test.manager.force_engine(Some(Engine::Sharplight));
    test.manager.load_model(model_id).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    test
}

/// The helper holds the person's own file [`OWN`] of the family
/// `architecture`: a run without a window names Sharplight (`--engine`).
fn own_file_in_the_helper(architecture: &str) -> Setup {
    let mut settings = settings_with_words(ULTRA);
    settings.selected_model = OWN.to_string();
    let test = setup_with(settings);
    let file = test.data.path().join("models").join(format!("{OWN}.gguf"));
    std::fs::write(&file, gguf_of(architecture)).unwrap();
    test.manager.model_manager.rescan_local_models().unwrap();
    test.runs.answer_load(Ok(loaded_by_todays_helper(false)));
    test.manager.force_engine(Some(Engine::Sharplight));
    test.manager.load_model(OWN).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    test
}

#[test]
fn a_whisper_file_of_the_persons_own_runs_in_the_helper_as_the_catalogs_does() {
    let test = own_file_in_the_helper("whisper");

    let info = test.manager.loaded_info().unwrap();
    assert_eq!((info.arch.as_str(), info.variant.as_str()), ("whisper", ""));
    assert!(info.supports_vocabulary, "the word lists go along");
    assert_eq!(test.manager.piece_limits(), PieceLimits::SHARPLIGHT_WHISPER);

    test.dictate(100).unwrap();

    let runs = test.runs.runs();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let (samples, request) = &runs[0];
    assert_eq!(*samples, 100 * SECOND);
    assert_eq!(request.vocabulary, words());
    assert!(request.retry_failed);
}

#[test]
fn an_own_file_of_another_family_keeps_its_pieces_and_gets_no_word_lists() {
    let test = own_file_in_the_helper("canary");

    let info = test.manager.loaded_info().unwrap();
    assert_eq!(info.arch, "canary");
    assert!(!info.supports_vocabulary);
    assert_eq!(test.manager.piece_limits(), PieceLimits::SHARPLIGHT);
}

#[test]
fn another_quantization_of_a_model_that_streams_streams_in_the_helper_as_the_model_does() {
    let nemotron = [
        ("general.architecture", "parakeet"),
        ("stt.parakeet.head_kind", "rnnt"),
    ];
    let name = "nemotron-3.5-asr-streaming-0.6b-Q4_K_M.gguf";
    let test = file_in_the_helper(
        name,
        &format!("handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/{name}"),
        &gguf_with(&nemotron, true),
    );
    assert!(test.runs.loads()[0].live, "loaded with its live path");
    let info = test.manager.loaded_info().unwrap();
    assert!(info.capabilities.supports_streaming);
    assert_eq!(info.variant, "nemotron-3.5-asr-streaming-0.6b");

    let name = "parakeet-ultra-Q4_K_M.gguf";
    let test = file_in_the_helper(
        name,
        &format!("handy-computer/parakeet-ultra-gguf/{name}"),
        &gguf_of("parakeet"),
    );
    assert!(!test.runs.loads()[0].live);
    let info = test.manager.loaded_info().unwrap();
    assert!(!info.capabilities.supports_streaming);
}

#[test]
fn a_file_under_another_name_is_known_by_the_variant_its_header_names() {
    let unified = [
        ("general.architecture", "parakeet"),
        ("stt.parakeet.head_kind", "rnnt"),
        ("stt.variant", "unified-en-0.6b"),
    ];
    let test = file_in_the_helper("mine.gguf", "mine", &gguf_with(&unified, true));
    assert!(test.runs.loads()[0].live, "loaded with its live path");
    let info = test.manager.loaded_info().unwrap();
    assert!(info.capabilities.supports_streaming);

    // One that says it streams, and that nobody has run in the helper's
    // live path: its recordings are run whole.
    let other = [
        ("general.architecture", "parakeet"),
        ("stt.parakeet.head_kind", "rnnt"),
        ("stt.variant", "nobodys-streaming-0.6b"),
    ];
    let test = file_in_the_helper("other.gguf", "other", &gguf_with(&other, true));
    assert!(!test.runs.loads()[0].live);
    let info = test.manager.loaded_info().unwrap();
    assert!(!info.capabilities.supports_streaming);
}

/// Dictations with the person's own file [`OWN`] of the family
/// `architecture`, with the setting for the tables' models on and no engine
/// named.
fn dictating_with_an_own_file(architecture: &str) -> Setup {
    let mut settings = settings(true);
    settings.selected_model = OWN.to_string();
    let test = setup_with(settings);
    let file = test.data.path().join("models").join(format!("{OWN}.gguf"));
    // NVIDIA's own files name their head, and only Nemotron's stays.
    let header = match architecture {
        "asr" => gguf_with(
            &[("general.architecture", "asr"), ("asr.head_type", "rnnt")],
            false,
        ),
        _ => gguf_of(architecture),
    };
    std::fs::write(&file, header).unwrap();
    test.manager.model_manager.rescan_local_models().unwrap();
    test.host.of_family(FileFamily {
        architecture: Some(architecture.to_string()),
        head: (architecture == "asr").then(|| "rnnt".to_string()),
    });
    test
}

#[test]
fn a_dictation_with_an_own_file_is_sharplights_once_the_helper_is_prepared_for_it() {
    let test = dictating_with_an_own_file("canary");
    test.host.not_prepared();
    test.manager.load_model(OWN).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);

    test.host.prepared_now();
    test.manager.load_model(OWN).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
    assert_eq!(test.helper.load_limits(), vec![PREPARED_LOAD_LIMIT]);

    // Whisper waits for its own setting.
    let test = dictating_with_an_own_file("whisper");
    test.manager.load_model(OWN).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
}

#[test]
fn a_file_only_sharplight_reads_is_loaded_there_at_once_and_may_take_its_time() {
    let test = dictating_with_an_own_file("asr");
    test.host.not_prepared();
    test.manager.load_model(OWN).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(test.helper.load_limits(), vec![LOAD_LIMIT]);
    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
}

#[test]
fn a_file_the_helper_refused_is_the_workers_without_asking_the_helper() {
    let test = dictating_with_an_own_file("canary");
    let recognition = test.manager.host.recognition.clone().unwrap();
    let file = test.manager.model_manager.get_model_path(OWN).unwrap();
    recognition.file_refused(&file, "no provider loads the model");
    test.manager.load_model(OWN).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    assert!(test.runs.loads().is_empty(), "the helper isn't asked");
    assert_eq!(
        test.manager.recognition_state(OWN).unavailable,
        Some(Unavailable::FileRefused)
    );
    assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);
}

#[test]
fn a_file_the_helper_refuses_in_a_dictation_is_remembered() {
    let test = dictating_with_an_own_file("canary");
    let refusal = "no provider loads the model (metal: a; cpu: a)".to_string();
    test.runs.answer_load(Err(refusal.clone().into()));
    test.manager.load_model(OWN).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    let file = test.manager.model_manager.get_model_path(OWN).unwrap();
    assert_eq!(test.host.refusals(), [(file, refusal)]);

    let asked = test.runs.loads().len();
    test.manager.load_model(OWN).unwrap();
    assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);
    assert_eq!(test.runs.loads().len(), asked, "the helper isn't asked");
}

#[test]
fn a_file_only_sharplight_reads_is_never_the_workers() {
    let test = dictating_with_an_own_file("asr");
    test.manager.load_model(OWN).unwrap();
    test.runs
        .answer_load(Err("no such tensor".to_string().into()));
    let error = test.manager.load_model(OWN).expect_err("nothing loads it");
    assert!(error.to_string().contains("no such tensor"), "{error}");
    assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
}
