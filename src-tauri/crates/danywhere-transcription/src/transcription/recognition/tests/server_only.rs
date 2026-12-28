//! DanyWhere: a computer that runs no speech models
//! (`danywhere_core::speech_here`: an Intel Mac, an x86_64 processor without
//! AVX2), with models on it from before. Its files count for nothing: a
//! dictation goes to the server in use as for a model without files, and
//! where that doesn't take it, the error says what helps.

use super::*;
use danywhere_core::server_dictation::ServerNeededForModel;

/// Dictations on such a computer, Parakeet Ultra's files on it; no server is
/// set yet.
fn server_only() -> WithServer {
    let with = with_server();
    with.test.host.on_another_computer();
    with
}

/// Whether `result` failed because the server is needed.
fn needs_server<T: std::fmt::Debug>(result: &anyhow::Result<T>) -> bool {
    result
        .as_ref()
        .err()
        .and_then(|error| error.downcast_ref::<ServerNeededForModel>())
        .is_some_and(|needed| needed.model == id(ULTRA))
}

#[test]
fn a_model_on_such_a_computer_is_the_servers_alone() {
    let with = server_only();
    with.server_is_there();

    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    assert_eq!(with.test.dictate(2).unwrap(), SERVER_TEXT);
    // The start asks the server whether it still takes the model.
    assert_eq!(with.test.manager.loaded_for_start(), None);

    // A run it fails isn't run here.
    with.server_notices();
    with.remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));
    assert!(needs_server(&with.test.dictate(3)));
    assert!(with.test.runs.loads().is_empty());
    assert_eq!(
        with.server_notices(),
        Vec::new(),
        "nothing transcribed here"
    );
}

#[test]
fn without_a_server_a_dictation_there_needs_one_and_the_helper_is_not_asked() {
    let with = server_only();

    assert!(!with.test.manager.initiate_model_load(&id(ULTRA), true));

    assert!(needs_server(&with.test.dictate(2)));
    assert!(with.test.runs.loads().is_empty());
}

#[test]
fn a_file_of_the_persons_own_says_that_this_computer_runs_no_speech_models() {
    let with = server_only();
    with.server_is_there();
    let file = with.test.data.path().join("models").join("mine.gguf");
    std::fs::write(file, own_files::gguf_of("canary")).unwrap();
    let models = &with.test.manager.model_manager;
    models.rescan_local_models().unwrap();
    assert!(models
        .get_model_info("mine")
        .is_some_and(|m| m.is_downloaded));

    let failed = with.test.manager.load_model("mine");

    assert_eq!(
        speech_failure(&failed),
        Some(SpeechFailure::NotThisComputer)
    );
    assert!(with.remote.loads().is_empty(), "no server knows it");
    assert!(with.test.runs.loads().is_empty());
}

/// So does a model of the catalog chosen for this computer.
#[test]
fn a_model_chosen_here_says_that_this_computer_runs_no_speech_models() {
    let with = server_only();
    with.server_is_there();
    let here = danywhere_core::model_choice::on_this_computer(&id(ULTRA));
    let failed = with.test.manager.load_model(&here);
    assert_eq!(
        speech_failure(&failed),
        Some(SpeechFailure::NotThisComputer)
    );
    assert!(with.remote.loads().is_empty(), "no server is asked");
}
