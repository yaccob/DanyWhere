//! DanyWhere: a model file that is none of the catalog's default files (one
//! the person put into the models folder, or another quantization) while the
//! helper holds it. The catalog doesn't know its family; its header does, so
//! that a Whisper of the person's own is run as the catalog's Whisper is:
//! whole, with the word lists, and once more where it looks failed.

use super::*;

const OWN: &str = "my-whisper";

fn push_str(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u64).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

/// A GGUF header that names `architecture` and nothing else.
fn gguf_of(architecture: &str) -> Vec<u8> {
    let mut out = b"GGUF".to_vec();
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&1u64.to_le_bytes());
    push_str(&mut out, "general.architecture");
    out.extend_from_slice(&8u32.to_le_bytes());
    push_str(&mut out, architecture);
    out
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
