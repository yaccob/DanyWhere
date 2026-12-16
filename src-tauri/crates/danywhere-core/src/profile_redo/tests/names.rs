//! DanyWhere: the word lists' names when the last dictation is transcribed
//! again for another application's profile (`word_list_check::Names`): the
//! check where it is wanted, else the candidates as post-processing's hint,
//! as a dictation treats them.

use super::*;
use crate::profile_redo::testing::{FakeRedo, RedoCall};
use crate::settings::PostProcessMode;
use crate::word_list_check::testing::{
    check_settings, pair, way_cases, FakeProvider, FIRST_CONFIRMED, HEARD, HEARD_HINT,
};

/// The application whose profile, "mail", the redo goes to.
const MAIL: &str = "com.apple.mail";

/// `target` stored as the flat values and the defaults, and "mail", a copy
/// of them assigned to Mail, chosen by application.
fn stored_with_mail(target: AppSettings) -> AppSettings {
    let mut settings = target;
    settings.profile_auto_by_app = true;
    ensure_profiles(&mut settings);
    let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |_| {});
    mail.apps = strings(&[MAIL]);
    settings.profiles.push(mail);
    settings
}

/// The last dictation, entry `entry_id`, made in the defaults of `stored`
/// changed by `made`, ending with the first end that doesn't post-process;
/// its transcript had a candidate as `misheard` says.
fn made_before(
    stored: &AppSettings,
    entry_id: i64,
    made: impl FnOnce(&mut ProfileValues),
    misheard: bool,
) -> MadeWith {
    let mut values = default_values(stored);
    made(&mut values);
    let mut end = crate::end_keys::fallback_end(&values);
    end.post_processes = false;
    MadeWith {
        entry_id,
        profile_id: DEFAULT_PROFILE_ID.to_string(),
        values,
        end,
        instruction_key: false,
        misheard,
        session: None,
        pause: false,
    }
}

/// A redo whose target has the values of `target`, of a dictation made
/// with another model, so that it is transcribed again; what transcribing
/// again hears is `heard`, after a model that takes the word lists as
/// vocabulary or not, and the check's provider answers `answers`.
fn transcribing_again(
    target: AppSettings,
    heard: &str,
    takes_vocabulary: bool,
    provider: FakeProvider,
) -> (FakeRedo, HistoryEntry) {
    let stored = stored_with_mail(target);
    let e = entry(vec![transcription("old words")]);
    let made = made_before(
        &stored,
        e.id,
        |values| values.selected_model = "made-with-another-model".to_string(),
        false,
    );
    let mut ports = FakeRedo::new(stored, Some(MAIL), Some(made));
    ports.heard = heard.to_string();
    ports.heard_takes_vocabulary = takes_vocabulary;
    ports.provider = provider;
    (ports, e)
}

/// The redo of `e`: its text, and what the overlay was told.
fn redo_of(ports: &FakeRedo, e: &HistoryEntry) -> (Option<String>, Vec<Working>) {
    let look = ports.settings.clone();
    let mut insert = None;
    let shown = shown_while(|show| insert = for_insert(ports, e, &look, show));
    (insert.expect("choosing by application").text, shown)
}

/// The transcription the redo stored in place of the entry's.
fn stored_transcription(calls: &[RedoCall]) -> String {
    calls
        .iter()
        .find_map(|call| match call {
            RedoCall::UpdateTranscription { transcription, .. } => Some(transcription.clone()),
            _ => None,
        })
        .expect("the redo stored a transcription")
}

fn replacement(original: &str, replacement: &str) -> WordReplacement {
    WordReplacement {
        original: original.to_string(),
        replacement: replacement.to_string(),
    }
}

#[test]
fn the_check_replaces_what_the_provider_confirms_and_stores_it() {
    let (ports, e) = transcribing_again(
        check_settings("http://localhost", true),
        HEARD,
        false,
        FakeProvider::answering(vec![Ok(Some(FIRST_CONFIRMED.to_string()))]),
    );
    let (text, shown) = redo_of(&ports, &e);

    assert_eq!(text.as_deref(), Some("DanyWhere zeigt das Bild."));
    // The check shows as post-processing does, as in a dictation.
    assert_eq!(shown, vec![Working::Transcribing, Working::PostProcessing]);
    let calls = ports.take();
    assert_eq!(stored_transcription(&calls), "DanyWhere zeigt das Bild.");
    assert_eq!(
        ports.replacements_kept(),
        vec![vec![replacement("Deniware", "DanyWhere")]]
    );
    let asked = ports.provider.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(
        asked[0].user,
        crate::word_list_check::user_content(
            HEARD,
            &[pair("Deniware", "DanyWhere"), pair("Bild", "Build")]
        )
    );
}

#[test]
fn a_check_that_confirms_none_fails_or_cant_be_read_keeps_the_text_as_heard() {
    let cases = [
        (
            "none confirmed",
            FakeProvider::answering(vec![Ok(Some("{\"replace\": []}".to_string()))]),
            1,
        ),
        (
            // Asked once more in one message, as post-processing does.
            "the provider fails",
            FakeProvider::answering(vec![
                Err("the provider can't be reached".to_string()),
                Err("the provider can't be reached".to_string()),
            ]),
            2,
        ),
        (
            "an answer that can't be read",
            FakeProvider::answering(vec![Ok(Some("Deniware means DanyWhere".to_string()))]),
            1,
        ),
    ];
    for (case, provider, asks) in cases {
        let (ports, e) = transcribing_again(
            check_settings("http://localhost", true),
            HEARD,
            false,
            provider,
        );
        let (text, _) = redo_of(&ports, &e);
        assert_eq!(text.as_deref(), Some(HEARD), "{case}");
        assert_eq!(stored_transcription(&ports.take()), HEARD, "{case}");
        assert_eq!(ports.replacements_kept(), vec![Vec::new()], "{case}");
        assert_eq!(ports.provider.asked().len(), asks, "{case}");
    }
}

/// The provider never answers: the check gives up at its limit, the
/// shortest post-processing takes (5 s), and the text stays as heard.
#[test]
fn a_provider_that_never_answers_keeps_the_text_as_heard_after_its_limit() {
    let mut settings = check_settings("http://localhost", true);
    settings.post_process_timeout_secs = crate::llm_timeouts::MIN_SECS;
    let (ports, e) = transcribing_again(settings, HEARD, false, FakeProvider::silent());
    let started = std::time::Instant::now();
    let (text, _) = redo_of(&ports, &e);
    let waited = started.elapsed();

    assert_eq!(text.as_deref(), Some(HEARD));
    assert_eq!(ports.replacements_kept(), vec![Vec::new()]);
    assert_eq!(ports.provider.asked().len(), 1);
    assert!(
        waited >= std::time::Duration::from_secs(5) && waited < std::time::Duration::from_secs(7),
        "the redo waited {waited:?}"
    );
}

#[test]
fn the_provider_is_not_asked_where_the_check_isnt_wanted_or_has_nothing_to_check() {
    let ready = || check_settings("http://localhost", true);
    let cases: Vec<(&str, AppSettings, &str, bool)> = vec![
        (
            "the switch off",
            AppSettings {
                word_list_llm_check: false,
                ..ready()
            },
            HEARD,
            false,
        ),
        (
            "post-processing never",
            AppSettings {
                post_process_mode: PostProcessMode::Never,
                ..ready()
            },
            HEARD,
            false,
        ),
        (
            "post-processing not set up",
            {
                let mut settings = ready();
                settings.post_process_api_keys.clear();
                settings
            },
            HEARD,
            false,
        ),
        ("a model with vocabulary", ready(), HEARD, true),
        (
            "no word list",
            AppSettings {
                custom_words: Vec::new(),
                ..ready()
            },
            HEARD,
            false,
        ),
        ("no candidate", ready(), "Das zeigt ein Foto.", false),
    ];
    for (case, settings, heard, takes_vocabulary) in cases {
        let (ports, e) = transcribing_again(
            settings,
            heard,
            takes_vocabulary,
            FakeProvider::answering(vec![Ok(Some(FIRST_CONFIRMED.to_string()))]),
        );
        let (text, shown) = redo_of(&ports, &e);
        assert_eq!(text.as_deref(), Some(heard), "{case}");
        assert_eq!(shown, vec![Working::Transcribing], "{case}");
        assert!(ports.provider.asked().is_empty(), "{case}");
        assert_eq!(ports.replacements_kept(), vec![Vec::new()], "{case}");
    }
}

/// Post-processed in the target: no check, the candidates go along as the
/// hint, which reads word for word as a dictation's.
#[test]
fn post_processing_gets_the_candidates_as_the_hint_and_no_check() {
    let settings = AppSettings {
        post_process_mode: PostProcessMode::Always,
        ..check_settings("http://localhost", true)
    };
    let (ports, e) = transcribing_again(
        settings.clone(),
        HEARD,
        false,
        FakeProvider::answering(vec![Ok(Some(FIRST_CONFIRMED.to_string()))]),
    );
    let (text, shown) = redo_of(&ports, &e);

    assert_eq!(text.as_deref(), Some("POLISHED"));
    assert_eq!(shown, vec![Working::Transcribing, Working::PostProcessing]);
    assert!(ports.provider.asked().is_empty());
    let misheard = ports.misheard_sent();
    assert_eq!(
        misheard,
        vec![vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")]]
    );
    let hint = crate::prompt_frame::with_known_terms("", &settings, &misheard[0]);
    assert!(hint.ends_with(HEARD_HINT), "{hint}");
    assert_eq!(stored_transcription(&ports.take()), HEARD);
}

/// The table every way to a transcript runs through
/// (`word_list_check::testing::way_cases`).
#[test]
fn the_redo_gives_the_text_every_way_gives() {
    for case in way_cases() {
        let checker = case.checker();
        let (mut ports, e) = transcribing_again(
            case.settings("http://localhost"),
            case.heard,
            case.takes_vocabulary,
            checker.provider,
        );
        ports.server = checker.server;
        ports.heard_by = case.heard_by();
        let target = values_of(&ports.settings, "mail").expect("mail");
        let made = ports.made_with(e.id).expect("the last dictation");
        assert_eq!(
            post_processes_in(&ports.settings, &target, false, &end_in(&target, &made.end)),
            case.post_processed(),
            "{}",
            case.name
        );
        redo_of(&ports, &e);
        assert_eq!(
            stored_transcription(&ports.take()),
            case.text,
            "{}",
            case.name
        );
        assert_eq!(
            !ports.provider.asked().is_empty() || !ports.server.ran().is_empty(),
            case.asked,
            "{}",
            case.name
        );
    }
}

/// History's line "Sent" names whom the redo's check asked: the provider,
/// or the server in use (user, 2026-12-15).
#[test]
fn the_redo_keeps_whom_its_word_list_check_asked() {
    use crate::failed_request::RequestKind;
    for case in way_cases() {
        let checker = case.checker();
        let (mut ports, e) = transcribing_again(
            case.settings("http://localhost"),
            case.heard,
            case.takes_vocabulary,
            checker.provider,
        );
        ports.server = checker.server;
        ports.heard_by = case.heard_by();
        redo_of(&ports, &e);
        let kept: Vec<_> = ports
            .failed_requests_kept()
            .into_iter()
            .map(|(_, request)| request)
            .filter(|request| request.kind == RequestKind::WordCheck)
            .collect();
        assert_eq!(
            kept.len(),
            usize::from(case.asked),
            "{}: {kept:?}",
            case.name
        );
        for request in kept {
            assert_eq!(
                request.server.is_some(),
                case.server.is_some(),
                "{}: {request:?}",
                case.name
            );
            if let Some(server) = &request.server {
                assert_eq!(
                    server.name.as_deref(),
                    Some(crate::word_list_check::testing::SERVICE),
                    "{}",
                    case.name
                );
            }
        }
    }
}

// ---- Profiles that differ only in the switch ---------------------------

/// The redo of a dictation made in the defaults with the switch as
/// `made_switch`, into Mail with it the other way and as `mode` says, of a
/// transcript that had a candidate as `misheard` says: what it did.
fn only_the_switch_differs(
    made_switch: bool,
    mode: PostProcessMode,
    misheard: bool,
) -> (Option<String>, Vec<RedoCall>, usize) {
    let mut target = check_settings("http://localhost", true);
    target.word_list_llm_check = !made_switch;
    target.post_process_mode = mode;
    let stored = stored_with_mail(target);
    let e = entry(vec![transcription(HEARD)]);
    // Made where it wasn't post-processed.
    let made = made_before(
        &stored,
        e.id,
        |values| {
            values.word_list_llm_check = made_switch;
            values.post_process_mode = PostProcessMode::WithInstructionKey;
        },
        misheard,
    );
    let mut ports = FakeRedo::new(stored, Some(MAIL), Some(made));
    ports.heard = HEARD.to_string();
    ports.provider = FakeProvider::answering(vec![Ok(Some(FIRST_CONFIRMED.to_string()))]);
    let (text, _) = redo_of(&ports, &e);
    let asked = ports.provider.asked().len();
    (text, ports.take(), asked)
}

/// Not post-processed in the target and a candidate in the transcript:
/// the switch changes the text, so the dictation is transcribed again and
/// checked as the target says.
#[test]
fn the_switch_alone_transcribes_again_where_it_can_change_the_text() {
    let (text, calls, asked) =
        only_the_switch_differs(false, PostProcessMode::WithInstructionKey, true);
    assert_eq!(text.as_deref(), Some("DanyWhere zeigt das Bild."));
    assert!(
        calls
            .iter()
            .any(|call| matches!(call, RedoCall::Transcribe(_))),
        "{calls:?}"
    );
    assert_eq!(asked, 1);

    // Switched off in the target: the text goes back to what was heard.
    let (text, calls, asked) =
        only_the_switch_differs(true, PostProcessMode::WithInstructionKey, true);
    assert_eq!(text.as_deref(), Some(HEARD));
    assert_eq!(stored_transcription(&calls), HEARD);
    assert_eq!(asked, 0);
}

/// The other three combinations of "has a candidate" and "is
/// post-processed in the target" redo what they redo today.
#[test]
fn the_switch_alone_redoes_nothing_more_elsewhere() {
    // No candidate, not post-processed: nothing to redo.
    assert_eq!(
        only_the_switch_differs(false, PostProcessMode::WithInstructionKey, false),
        (None, Vec::new(), 0)
    );
    // Post-processed in the target, with or without a candidate: the hint
    // goes along switch or not, so the switch changes nothing. The
    // dictation wasn't post-processed, the target does: post-processed
    // again, as today, and not transcribed again.
    for misheard in [true, false] {
        let (text, calls, asked) =
            only_the_switch_differs(false, PostProcessMode::Always, misheard);
        assert_eq!(text.as_deref(), Some("POLISHED"), "{misheard}");
        assert!(
            !calls
                .iter()
                .any(|call| matches!(call, RedoCall::Transcribe(_))),
            "{misheard}: {calls:?}"
        );
        assert_eq!(asked, 0, "{misheard}");
    }
}

/// What the redo remembers says whether its transcript had a candidate,
/// for the next insert.
#[test]
fn a_redo_remembers_whether_its_transcript_had_a_candidate() {
    for (heard, misheard) in [(HEARD, true), ("Das zeigt ein Foto.", false)] {
        let (ports, e) = transcribing_again(
            check_settings("http://localhost", true),
            heard,
            false,
            FakeProvider::answering(vec![Ok(Some("{\"replace\": []}".to_string()))]),
        );
        redo_of(&ports, &e);
        assert_eq!(
            ports.made_with(e.id).map(|made| made.misheard),
            Some(misheard),
            "{heard}"
        );
    }
}
