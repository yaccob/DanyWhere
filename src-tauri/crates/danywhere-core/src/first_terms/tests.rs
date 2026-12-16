use super::*;
use crate::server_dictation::ServerNeeded;
use crate::word_list_check::testing::{service_offer, service_settings, words};
use crate::word_list_check::ServerSide;

fn local(model: &str) -> DictationPlace {
    DictationPlace::Local {
        model: model.to_string(),
    }
}

fn recognition() -> TermsWay {
    TermsWay {
        help: TermsHelp::Recognition,
        second_try: true,
    }
}

fn check() -> TermsWay {
    TermsWay {
        help: TermsHelp::Check,
        second_try: false,
    }
}

fn nothing() -> TermsWay {
    TermsWay {
        help: TermsHelp::Nothing,
        second_try: false,
    }
}

fn provider() -> CheckAsks {
    CheckAsks::Provider {
        provider_id: "openai".to_string(),
    }
}

fn service() -> CheckAsks {
    CheckAsks::Server {
        name: "api.danywhere.net".to_string(),
        own_service: true,
        provider_id: None,
    }
}

// ---- what recognition does with the terms ---------------------------------

#[test]
fn whisper_here_takes_the_terms_while_it_recognizes() {
    assert_eq!(
        recognition_takes(Some(&local("Whisper Large v3 Turbo")), true, None),
        Some(true)
    );
}

#[test]
fn a_model_here_without_vocabulary_takes_none() {
    assert_eq!(
        recognition_takes(Some(&local("Parakeet Ultra")), false, Some(true)),
        Some(false)
    );
}

#[test]
fn this_computer_while_the_server_is_down_is_this_computers_model() {
    let place = DictationPlace::LocalServerDown {
        model: "Whisper".to_string(),
        reason: ServerNeeded::NotSignedIn,
    };
    assert_eq!(
        recognition_takes(Some(&place), true, Some(false)),
        Some(true)
    );
}

#[test]
fn a_server_takes_them_where_its_model_takes_a_prompt() {
    let service = DictationPlace::DanywhereServer;
    assert_eq!(
        recognition_takes(Some(&service), false, Some(true)),
        Some(true)
    );
    assert_eq!(
        recognition_takes(Some(&service), true, Some(false)),
        Some(false)
    );
    let other = DictationPlace::Server {
        name: "speech.example".to_string(),
    };
    // A DanyWhere server's runs get their language only.
    assert_eq!(recognition_takes(Some(&other), true, None), Some(false));
}

#[test]
fn nothing_transcribes_where_the_dictation_would_wait() {
    for place in [
        DictationPlace::WaitsInHistory {
            reason: ServerNeeded::NotUnlocked,
        },
        DictationPlace::NoServerNoFiles {
            model: "Whisper".to_string(),
        },
        DictationPlace::ServerDoesNotOfferNoFiles {
            model: "Whisper".to_string(),
        },
    ] {
        assert_eq!(recognition_takes(Some(&place), true, Some(true)), None);
    }
    assert_eq!(recognition_takes(None, true, Some(true)), None);
}

// ---- what the setup promises -------------------------------------------------

#[test]
fn recognition_that_takes_the_terms_promises_them_and_offers_a_second_try() {
    for check in [provider(), service(), CheckAsks::Missing, CheckAsks::Never] {
        assert_eq!(way(Some(true), &check), recognition());
    }
}

#[test]
fn the_check_promises_them_when_it_checks_without_a_second_try() {
    assert_eq!(way(Some(false), &provider()), check());
    assert_eq!(way(Some(false), &service()), check());
}

#[test]
fn where_nothing_helps_the_setup_asks_nothing() {
    for asks in [
        CheckAsks::Missing,
        CheckAsks::Never,
        CheckAsks::Unsupported {
            provider_id: "apple_intelligence".to_string(),
        },
    ] {
        assert_eq!(way(Some(false), &asks), nothing());
    }
    // Nothing transcribes: no take shows a name.
    assert_eq!(way(None, &provider()), nothing());
}

#[test]
fn the_service_with_parakeet_checks_with_its_model() {
    let mut settings = service_settings();
    settings.word_list_llm_check = false;
    let asks = CheckAsks::of(
        &settings,
        &ServerSide {
            offer: Some(service_offer(true)),
            heard_there: true,
            shut_out: false,
        },
    );
    assert_eq!(way(Some(false), &asks), check());
}

#[test]
fn a_computer_without_a_gpu_and_without_a_provider_is_asked_nothing() {
    // Parakeet here, the factory's provider without a key, no server.
    let settings = crate::settings::get_default_settings();
    let asks = CheckAsks::of(&settings, &ServerSide::default());
    let help = recognition_takes(Some(&local("Parakeet Ultra")), false, None);
    assert_eq!(way(help, &asks), nothing());
}

// ---- a term as the list keeps it --------------------------------------------

#[test]
fn a_term_is_kept_as_the_page_keeps_it() {
    assert_eq!(
        term("  Sayuri   Okonkwo "),
        Some("Sayuri Okonkwo".to_string())
    );
    assert_eq!(term("\"O'Neil\" <x>"), Some("O'Neil x".to_string()));
    assert_eq!(term("   "), None);
    assert_eq!(term("<>\"'"), None);
    assert_eq!(term(&"a".repeat(MAX_TERM_CHARS)).map(|t| t.len()), Some(50));
    assert_eq!(term(&"a".repeat(MAX_TERM_CHARS + 1)), None);
    // Characters, not bytes.
    assert!(term(&"ä".repeat(MAX_TERM_CHARS)).is_some());
}

#[test]
fn a_term_keeps_its_apostrophes_hyphens_and_dots() {
    for kept in [
        "O'Brien",
        "O\u{2019}Brien",
        "Jean-Luc",
        "St. Pauli",
        "Node.js",
        "D'Artagnan-Müller",
    ] {
        assert_eq!(term(kept).as_deref(), Some(kept), "{kept}");
    }
    // Without a letter or digit it is no term.
    for refused in ["'", "-", ".", "' - ."] {
        assert_eq!(term(refused), None, "{refused}");
    }
}

// ---- the account's name ------------------------------------------------------

#[test]
fn the_accounts_name_is_suggested_with_two_letters_and_no_at() {
    assert_eq!(
        account_suggestion("Sayuri Okonkwo"),
        Some("Sayuri Okonkwo".to_string())
    );
    assert_eq!(account_suggestion("  Jo "), Some("Jo".to_string()));
    assert_eq!(account_suggestion("李明"), Some("李明".to_string()));
    assert_eq!(account_suggestion("محمد"), Some("محمد".to_string()));
    for refused in [
        "",
        "   ",
        "J",
        "J.",
        "12",
        "J 1",
        "sayuri@example.org",
        "@@",
    ] {
        assert_eq!(account_suggestion(refused), None, "{refused:?}");
    }
}

// ---- saving the terms ------------------------------------------------------------

fn fresh() -> AppSettings {
    crate::settings::get_default_settings()
}

#[test]
fn a_corrected_name_stands_in_the_list() {
    let mut settings = fresh();
    let ours = save(&mut settings, &[], &words(&["Okonkwo"]), &recognition());
    assert_eq!(settings.custom_words, words(&["Okonkwo"]));
    assert_eq!(ours, words(&["Okonkwo"]));
}

#[test]
fn a_name_that_came_out_right_adds_nothing() {
    let mut settings = fresh();
    let ours = save(&mut settings, &[], &[], &check());
    assert!(settings.custom_words.is_empty());
    assert!(ours.is_empty());
    // Nothing to check: the switch stays as it was.
    assert!(!settings.word_list_llm_check);
}

#[test]
fn saving_again_adds_nothing_twice() {
    let mut settings = fresh();
    let wanted = words(&["Okonkwo", "Brehmer GmbH"]);
    let ours = save(&mut settings, &[], &wanted, &check());
    let again = save(&mut settings, &ours, &wanted, &check());
    let once_more = save(&mut settings, &[], &wanted, &check());
    assert_eq!(settings.custom_words, wanted);
    assert_eq!(again, wanted);
    // A setup that lost what it put there adds nothing twice either, and
    // takes nothing it doesn't know to be its own.
    assert!(once_more.is_empty());
    let none = save(&mut settings, &once_more, &[], &check());
    assert!(none.is_empty());
    assert_eq!(settings.custom_words, wanted);
}

#[test]
fn the_same_term_twice_in_one_save_is_added_once() {
    let mut settings = fresh();
    let ours = save(
        &mut settings,
        &[],
        &words(&["Okonkwo", " Okonkwo ", "Okonkwo"]),
        &check(),
    );
    assert_eq!(settings.custom_words, words(&["Okonkwo"]));
    assert_eq!(ours, words(&["Okonkwo"]));
}

#[test]
fn a_term_taken_away_in_the_setup_leaves_the_list() {
    let mut settings = fresh();
    let ours = save(
        &mut settings,
        &[],
        &words(&["Okonkwo", "Brehmer GmbH", "Sharplight"]),
        &check(),
    );
    let ours = save(
        &mut settings,
        &ours,
        &words(&["Okonkwo", "Sharplight"]),
        &check(),
    );
    assert_eq!(settings.custom_words, words(&["Okonkwo", "Sharplight"]));
    assert_eq!(ours, words(&["Okonkwo", "Sharplight"]));
}

#[test]
fn terms_the_list_had_before_stay_and_are_not_the_setups() {
    let mut settings = fresh();
    settings.custom_words = words(&["DanyWhere", "Okonkwo"]);
    let ours = save(
        &mut settings,
        &[],
        &words(&["Okonkwo", "Sharplight"]),
        &recognition(),
    );
    assert_eq!(ours, words(&["Sharplight"]));
    assert_eq!(
        settings.custom_words,
        words(&["DanyWhere", "Okonkwo", "Sharplight"])
    );
    save(&mut settings, &ours, &[], &recognition());
    assert_eq!(settings.custom_words, words(&["DanyWhere", "Okonkwo"]));
}

#[test]
fn the_setup_takes_at_most_ten() {
    let mut settings = fresh();
    let many: Vec<String> = (1..=14).map(|n| format!("Term{n}")).collect();
    let ours = save(&mut settings, &[], &many, &check());
    assert_eq!(ours.len(), MAX_TERMS);
    assert_eq!(settings.custom_words, many[..MAX_TERMS].to_vec());
}

#[test]
fn blank_and_overlong_terms_are_left_out() {
    let mut settings = fresh();
    let ours = save(
        &mut settings,
        &[],
        &[" ".to_string(), "x".repeat(60), "Okonkwo".to_string()],
        &check(),
    );
    assert_eq!(ours, words(&["Okonkwo"]));
}

#[test]
fn the_check_is_switched_on_where_it_helps() {
    let mut settings = fresh();
    save(&mut settings, &[], &words(&["Okonkwo"]), &check());
    assert!(settings.word_list_llm_check);
}

#[test]
fn recognition_needs_no_check() {
    let mut settings = fresh();
    save(&mut settings, &[], &words(&["Okonkwo"]), &recognition());
    assert!(!settings.word_list_llm_check);
}

#[test]
fn where_nothing_helps_nothing_is_switched_on() {
    let mut settings = fresh();
    save(&mut settings, &[], &words(&["Okonkwo"]), &nothing());
    assert!(!settings.word_list_llm_check);
}

#[test]
fn neither_a_term_nor_the_name_reaches_the_log() {
    crate::log_capture::start();
    let mut settings = fresh();
    let ours = save(
        &mut settings,
        &[],
        &words(&["Zyxwvut Okonkwo", "Qwertzbrand"]),
        &check(),
    );
    save(&mut settings, &ours, &[], &check());
    account_suggestion("Zyxwvut Okonkwo");
    for line in crate::log_capture::mine() {
        assert!(!line.contains("Zyxwvut"), "{line}");
        assert!(!line.contains("Qwertzbrand"), "{line}");
    }
}

// ---- the check at the end of the setup -------------------------------------

#[test]
fn at_the_end_the_check_is_switched_on_by_the_way_chosen_last() {
    // Names entered with Whisper, which needs no check; then Parakeet.
    let mut settings = fresh();
    let ours = save(&mut settings, &[], &words(&["Okonkwo"]), &recognition());
    assert!(!settings.word_list_llm_check);
    settle(&mut settings, &ours, &check());
    assert!(settings.word_list_llm_check);
}

#[test]
fn at_the_end_without_terms_of_the_setup_nothing_is_switched_on() {
    let mut settings = fresh();
    settings.custom_words = words(&["DanyWhere"]);
    settle(&mut settings, &[], &check());
    assert!(!settings.word_list_llm_check);
}

#[test]
fn at_the_end_recognition_or_nothing_switches_nothing() {
    for way in [recognition(), nothing()] {
        let mut settings = fresh();
        settle(&mut settings, &words(&["Okonkwo"]), &way);
        assert!(!settings.word_list_llm_check, "{way:?}");
    }
}

// ---- terms the check can't find --------------------------------------------

#[test]
fn the_check_finds_names_with_marks_and_in_other_scripts() {
    let list = words(&[
        "Müller",
        "René",
        "Ольга",
        "Δημήτρης",
        "김민수",
        "محمد",
        "O'Brien",
    ]);
    assert!(not_found(&list, &check()).is_empty());
}

#[test]
fn a_term_in_a_script_without_spaces_is_named_where_the_check_is_the_help() {
    let list = words(&["Müller", "王伟", "さくら", "สมชาย"]);
    assert_eq!(
        not_found(&list, &check()),
        words(&["王伟", "さくら", "สมชาย"])
    );
    // Recognition takes the list as it is; where nothing helps, the
    // exercise doesn't show.
    assert!(not_found(&list, &recognition()).is_empty());
    assert!(not_found(&list, &nothing()).is_empty());
}
