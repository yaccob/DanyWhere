//! Where the text goes for the check of the word lists' names, by the end of
//! a workflow a person changed.

use super::*;

/// In a workflow a person changed, the ends say who checks the names: the
/// line names whom the check asks where the end of an ordinary press has
/// the step, "on request" where only another one has it, and nobody where
/// none has, whatever the switch says; the sign asks about the end the
/// recording is expected to take.
#[test]
fn the_line_and_the_sign_name_the_check_by_the_end_a_dictation_would_take() {
    use crate::workflow::stored::check_names::testing::checking_at;
    let server = ServerSide::default();
    for switch in [false, true] {
        let mut settings = crate::end_keys::with_two_ends(checked(openai()));
        settings.word_list_llm_check = switch;
        crate::profiles::ensure_profiles(&mut settings);
        let values = crate::profiles::ProfileValues::from_settings(&settings);
        let ordinary = crate::end_keys::expected_end(&values, &ordinary_start(&values)).id;
        let other = values
            .end_keys
            .iter()
            .map(|end| end.id.clone())
            .find(|id| *id != ordinary)
            .expect("another end");
        let id = crate::profiles::DEFAULT_PROFILE_ID;
        for (ends, named, on_request) in [
            (vec![], false, false),
            (vec![ordinary.as_str()], true, false),
            (vec![other.as_str()], true, true),
            (vec![ordinary.as_str(), other.as_str()], true, false),
        ] {
            let mut settings = settings.clone();
            checking_at(&mut settings, id, &ends);
            let case = format!("{switch} {ends:?}");
            let text = text_goes(&settings, &server, NOW);
            // The hold shortcuts' ends keep the switch's word.
            let elsewhere = switch && !named;
            let provider = TextTo::Provider {
                provider: openai_recipient(),
            };
            assert_eq!(
                text.name_check,
                (named || elsewhere).then_some(provider),
                "{case}"
            );
            assert_eq!(
                text.name_check_on_request,
                on_request || elsewhere,
                "{case}"
            );
            // The page's sentence and the sign ask for the end itself.
            for (end, checks) in [
                (&ordinary, ends.contains(&ordinary.as_str())),
                (&other, ends.contains(&other.as_str())),
            ] {
                let as_it_ends = with_end_s_check(&settings, End::Id(end));
                assert_eq!(as_it_ends.word_list_llm_check, checks, "{case} {end}");
                let sign = crate::words_go::sign::text_of_run(
                    &as_it_ends,
                    None,
                    false,
                    false,
                    None,
                    false,
                    false,
                );
                assert_eq!(sign.name_check.is_some(), checks, "{case} {end}");
            }
            // A model that takes the word lists asks nobody.
            let whisper = Asked::Now {
                takes_vocabulary: true,
            };
            assert_eq!(text_goes(&settings, &server, whisper).name_check, None);
        }
    }
}

/// The line says "on request" of a check only another end runs, and names
/// the recipient plainly where an ordinary dictation's text goes anyway.
#[test]
fn a_check_at_another_end_is_named_on_request() {
    let here = DictationPlace::Local {
        model: "Parakeet".to_string(),
    };
    let mut text = checks(openai_recipient());
    let named = LineRecipient::Provider {
        name: "OpenAI".to_string(),
    };
    assert_eq!(line_recipients(&here, &text), vec![named.clone()]);
    text.name_check_on_request = true;
    let on_request = LineRecipient::OnRequest {
        to: Box::new(named.clone()),
    };
    assert_eq!(line_recipients(&here, &text), vec![on_request]);
    text.post_processing = text.name_check.clone();
    assert_eq!(line_recipients(&here, &text), vec![named]);
}
