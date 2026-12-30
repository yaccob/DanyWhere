//! The word lists and translating in a run of the helper's: only where the
//! model decodes with a prompt, and only where the helper says it does.

use super::*;

#[test]
fn a_whisper_model_the_helper_holds_takes_the_word_lists_and_its_runs_carry_them() {
    let test = setup_with(settings_with_words(TURBO));
    test.runs.answer_load(Ok(loaded_by_todays_helper(false)));
    test.manager.load_model(&id(TURBO)).unwrap();

    let info = test.manager.loaded_info().unwrap();
    assert_eq!(
        (info.arch.as_str(), info.variant.as_str()),
        ("whisper", "whisper-large-v3-turbo")
    );
    assert!(info.supports_vocabulary, "the word lists go along");
    assert!(!info.capabilities.supports_translate);

    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
    assert_eq!(
        test.runs.runs(),
        vec![(
            2 * SECOND,
            RunRequest {
                language: Some("de".to_string()),
                vocabulary: words(),
                translate: false,
                // What looks failed is decoded again.
                retry_failed: true,
                only_there: false,
            }
        )]
    );
}

#[test]
fn whisper_translates_through_sharplight_only_where_the_app_and_the_helper_both_say_so() {
    // The user asked for English. What a run is sent, for the model
    // whose id begins with `prefix` and a helper that says the model
    // translates or doesn't; and what the model reads as.
    let asked = |prefix: &str, helper_says: bool| {
        let mut settings = settings_with_words(prefix);
        settings.translate_to_english = true;
        let test = setup_with(settings);
        test.runs
            .answer_load(Ok(loaded_by_todays_helper(helper_says)));
        test.manager.load_model(&id(prefix)).unwrap();
        let reads_as = test
            .manager
            .loaded_info()
            .unwrap()
            .capabilities
            .supports_translate;
        test.dictate(2).unwrap();
        let runs = test.runs.runs();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].1.language.as_deref(), Some("de"));
        (reads_as, runs[0].1.translate)
    };

    // Whisper small translates, by the app's list of models and by the
    // helper.
    assert_eq!(asked(SMALL, true), (true, true));
    // A helper that doesn't pass the wish on isn't asked.
    assert_eq!(asked(SMALL, false), (false, false));
    // Whisper large-v3-turbo doesn't translate, by the app's list: the
    // wish stays here, even if a helper wrongly says the model does.
    // Sharplight would refuse such a run.
    assert_eq!(asked(TURBO, false), (false, false));
    assert_eq!(asked(TURBO, true), (false, false));
}

#[test]
fn a_model_that_takes_no_prompt_gets_no_word_lists_whatever_the_helper_says() {
    // Parakeet takes no prompt and doesn't translate, although today's
    // helper says of every load that it passes word lists on, and even if a
    // helper wrongly said that the model translates.
    let mut settings = settings_with_words(ULTRA);
    settings.translate_to_english = true;
    let test = setup_with(settings);
    test.runs.answer_load(Ok(loaded_by_todays_helper(true)));
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));

    let info = test.manager.loaded_info().unwrap();
    assert!(!info.supports_vocabulary);
    assert!(!info.capabilities.supports_translate);
    test.dictate(2).unwrap();
    assert_eq!(
        test.runs.runs(),
        vec![(
            2 * SECOND,
            RunRequest {
                language: Some("de".to_string()),
                ..Default::default()
            }
        )]
    );
}

#[test]
fn a_helper_that_says_nothing_of_word_lists_gets_none() {
    // An older helper, or another program behind the same protocol: it
    // would drop the words without a word, so they stay here, where the
    // correction after decoding still uses them.
    let test = setup_with(settings_with_words(TURBO));
    test.manager.load_model(&id(TURBO)).unwrap();

    let info = test.manager.loaded_info().unwrap();
    assert!(!info.supports_vocabulary);
    assert!(!info.capabilities.supports_translate);
    test.dictate(2).unwrap();
    let runs = test.runs.runs();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].1.vocabulary.is_empty(), "{:?}", runs[0].1);
    assert!(!runs[0].1.translate);
}

#[test]
fn word_lists_the_helper_reads_back_instead_of_speech_are_dropped() {
    // Whisper answers audio without speech with its prompt now and then.
    let test = setup_with(settings_with_words(TURBO));
    test.runs.answer_load(Ok(loaded_by_todays_helper(false)));
    test.manager.load_model(&id(TURBO)).unwrap();
    test.runs.answer_run(Ok(RunText {
        text: " Okonkwo, Brehmer".to_string(),
        language: None,
        last: None,
    }));
    assert_eq!(test.dictate(2).unwrap(), "");
    // Speech with one of the words in it stays.
    test.runs.answer_run(Ok(RunText {
        text: "Herr Okonkwo kommt morgen.".to_string(),
        language: None,
        last: None,
    }));
    assert_eq!(test.dictate(2).unwrap(), "Herr Okonkwo kommt morgen.");
}

/// What a DanyWhere server's link answers a load with
/// (`server_client`): nothing of word lists and translating, since its
/// protocol gives a run its language and nothing else.
fn loaded_by_a_danywhere_server() -> Loaded {
    Loaded {
        provider: "server".to_string(),
        device: "a test".to_string(),
        ..Default::default()
    }
}

#[test]
fn a_server_that_says_nothing_of_word_lists_gets_none() {
    let mut settings = settings_with_words(SMALL);
    settings.translate_to_english = true;
    let with = with_server_and(settings);
    with.link
        .connected(vec![offered("whisper-small", false, true)]);
    with.remote.answer_load(Ok(loaded_by_a_danywhere_server()));
    with.test.manager.load_model(&id(SMALL)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));

    let info = with.test.manager.loaded_info().unwrap();
    assert!(!info.supports_vocabulary);
    assert!(!info.capabilities.supports_translate);
    with.test.dictate(2).unwrap();
    assert_eq!(
        with.remote.runs(),
        vec![(
            2 * SECOND,
            RunRequest {
                language: Some("de".to_string()),
                ..Default::default()
            }
        )]
    );
}

#[test]
fn a_server_that_takes_word_lists_gets_them_as_the_helper_does() {
    // A Sharplight server says by its map which of its models take a
    // prompt. Translating stays with this computer.
    let mut settings = settings_with_words(SMALL);
    settings.translate_to_english = true;
    let with = with_server_and(settings);
    with.link
        .connected(vec![offered("whisper-small", false, true)]);
    with.remote.answer_load(Ok(loaded_by_todays_helper(true)));
    with.test.manager.load_model(&id(SMALL)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));

    let info = with.test.manager.loaded_info().unwrap();
    assert!(info.supports_vocabulary, "the word lists go along");
    assert!(!info.capabilities.supports_translate);
    with.test.dictate(2).unwrap();
    assert_eq!(
        with.remote.runs(),
        vec![(
            2 * SECOND,
            RunRequest {
                language: Some("de".to_string()),
                vocabulary: words(),
                ..Default::default()
            }
        )]
    );
}

#[test]
fn word_lists_a_server_reads_back_instead_of_speech_are_dropped() {
    let with = with_server_and(settings_with_words(SMALL));
    with.link
        .connected(vec![offered("whisper-small", false, true)]);
    with.remote.answer_load(Ok(loaded_by_todays_helper(false)));
    with.test.manager.load_model(&id(SMALL)).unwrap();
    with.remote.answer_run(Ok(RunText {
        text: " Okonkwo, Brehmer".to_string(),
        language: None,
        last: None,
    }));
    assert_eq!(with.test.dictate(2).unwrap(), "");
}
