use super::*;
use crate::model_spec::vocabulary_by_architecture;
use crate::server_dictation::ServerNeeded;

fn local(model: &str) -> DictationPlace {
    DictationPlace::Local {
        model: model.to_string(),
    }
}

fn server() -> DictationPlace {
    DictationPlace::Server {
        name: "speech.example".to_string(),
    }
}

const SHARPLIGHT_TAKES: ServerFacts = ServerFacts::Sharplight {
    takes_prompt: Some(true),
};
const SHARPLIGHT_TAKES_NOT: ServerFacts = ServerFacts::Sharplight {
    takes_prompt: Some(false),
};
const SHARPLIGHT_SAYS_NOTHING: ServerFacts = ServerFacts::Sharplight { takes_prompt: None };

fn answer(gets: RecognitionGets, by: WordListRecognizer) -> Option<WordListRecognition> {
    Some(WordListRecognition {
        gets,
        by,
        has_words: true,
    })
}

#[test]
fn whisper_on_this_computer_gets_them() {
    let here = vocabulary_by_architecture("whisper").unwrap_or(false);
    assert_eq!(
        of(
            Some(&local("Whisper Large v3 Turbo")),
            here,
            ServerFacts::Danywhere,
            true
        ),
        answer(RecognitionGets::Yes, WordListRecognizer::ThisComputer)
    );
}

#[test]
fn parakeet_on_this_computer_gets_none() {
    let here = vocabulary_by_architecture("parakeet").unwrap_or(false);
    assert_eq!(
        of(Some(&local("Parakeet Ultra")), here, SHARPLIGHT_TAKES, true),
        answer(RecognitionGets::No, WordListRecognizer::ThisComputer)
    );
}

/// A file of an architecture the app doesn't know: the app hands it no
/// words (`ModelInfo::supports_vocabulary` is false for it, and the helper
/// takes them only for Whisper), so the answer is no, not unknown.
#[test]
fn an_own_model_of_an_unknown_architecture_gets_none() {
    assert_eq!(vocabulary_by_architecture("my-own-arch"), None);
    let here = vocabulary_by_architecture("my-own-arch").unwrap_or(false);
    assert_eq!(
        of(
            Some(&local("my-model.gguf")),
            here,
            ServerFacts::Danywhere,
            true
        ),
        answer(RecognitionGets::No, WordListRecognizer::ThisComputer)
    );
}

#[test]
fn this_computer_while_the_server_is_down_asks_the_model_here() {
    let place = DictationPlace::LocalServerDown {
        model: "Parakeet Ultra".to_string(),
        reason: ServerNeeded::Unreachable,
    };
    assert_eq!(
        of(Some(&place), false, SHARPLIGHT_TAKES, true),
        answer(RecognitionGets::No, WordListRecognizer::ThisComputer)
    );
}

#[test]
fn a_sharplight_server_by_its_maps_takes_prompt() {
    assert_eq!(
        of(Some(&server()), false, SHARPLIGHT_TAKES, true),
        answer(RecognitionGets::Yes, WordListRecognizer::SharplightServer)
    );
    assert_eq!(
        of(Some(&server()), true, SHARPLIGHT_TAKES_NOT, true),
        answer(RecognitionGets::No, WordListRecognizer::SharplightServer)
    );
}

#[test]
fn danywhere_s_own_service_is_a_sharplight_server() {
    assert_eq!(
        of(
            Some(&DictationPlace::DanywhereServer),
            false,
            SHARPLIGHT_TAKES,
            true
        ),
        answer(RecognitionGets::Yes, WordListRecognizer::SharplightServer)
    );
    assert_eq!(
        of(
            Some(&DictationPlace::DanywhereServer),
            true,
            SHARPLIGHT_TAKES_NOT,
            true
        ),
        answer(RecognitionGets::No, WordListRecognizer::SharplightServer)
    );
}

#[test]
fn a_sharplight_server_whose_map_says_nothing_is_unknown() {
    assert_eq!(
        of(Some(&server()), true, SHARPLIGHT_SAYS_NOTHING, true),
        answer(
            RecognitionGets::Unknown,
            WordListRecognizer::SharplightServer
        )
    );
}

/// Whatever the model does on this computer: the server's protocol gives a
/// run its language only.
#[test]
fn a_danywhere_server_never_gets_them() {
    assert_eq!(
        of(Some(&server()), true, ServerFacts::Danywhere, true),
        answer(RecognitionGets::No, WordListRecognizer::DanywhereServer)
    );
}

#[test]
fn nothing_where_nothing_transcribes() {
    let places = [
        DictationPlace::WaitsInHistory {
            reason: ServerNeeded::NotSignedIn,
        },
        DictationPlace::NoServerNoFiles {
            model: "Whisper".to_string(),
        },
        DictationPlace::NoServerDoesNotRunHere {
            model: "Whisper".to_string(),
        },
        DictationPlace::ServerDoesNotOfferNoFiles {
            model: "Whisper".to_string(),
        },
    ];
    for place in places {
        assert_eq!(
            of(Some(&place), true, SHARPLIGHT_TAKES, true),
            None,
            "{place:?}"
        );
    }
    assert_eq!(of(None, true, SHARPLIGHT_TAKES, true), None);
}

#[test]
fn the_hint_shows_only_for_no_with_words() {
    for (gets, has_words, warns) in [
        (RecognitionGets::No, true, true),
        (RecognitionGets::No, false, false),
        (RecognitionGets::Yes, true, false),
        (RecognitionGets::Yes, false, false),
        (RecognitionGets::Unknown, true, false),
        (RecognitionGets::Unknown, false, false),
    ] {
        let answer = WordListRecognition {
            gets,
            by: WordListRecognizer::ThisComputer,
            has_words,
        };
        assert_eq!(answer.warns(), warns, "{gets:?} with words: {has_words}");
    }
}

#[test]
fn has_words_is_handed_through() {
    assert_eq!(
        of(
            Some(&local("Parakeet Ultra")),
            false,
            ServerFacts::Danywhere,
            false
        )
        .map(|answer| answer.has_words),
        Some(false)
    );
}
