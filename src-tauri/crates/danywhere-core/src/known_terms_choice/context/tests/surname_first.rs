//! A name written with the surname first and no comma ("Zwettnik Gabriele",
//! as in a list or a mail's head) goes whole only where both its words were
//! said.

use super::*;

/// What follows the misheard surname in each case: verbs, nouns, small words,
/// also in English.
const AFTER: &[&str] = &[
    "geschrieben",
    "gestern geschrieben",
    "gearbeitet",
    "gerade angerufen",
    "gefragt",
    "gebracht",
    "die Rechnung",
    "Geschenke bekommen",
    "Grüße bestellt",
    "Bericht erstattet",
    "written to you",
    "already agreed",
];

#[test]
fn a_surname_said_alone_brings_no_first_name_written_after_it() {
    hold(&[
        (
            "Zwettnik Gabriele",
            "Hat Swetnick geschrieben?",
            &["Zwettnik"],
        ),
        (
            "Zwettnik Gabriele",
            "hat swetnick geschrieben",
            &["Zwettnik"],
        ),
        (
            "An: Zwettnik Gabriele; Kopie: Brannik Roswitha",
            "Hat Swetnick geschrieben?",
            &["Zwettnik"],
        ),
        (
            "Teilnehmer: Velmorek Leopold, Zwettnik Gabriele, Brannik Roswitha",
            "Hat Swetnick geschrieben?",
            &["Zwettnik"],
        ),
        (
            "Velmorek Leopold\nZwettnik Gabriele\nBrannik Roswitha",
            "Swetnick geschrieben hat noch niemand.",
            &["Zwettnik"],
        ),
        // The surname itself heard as two words.
        (
            "Zwettnik Gabriele",
            "Hat Swet Nick geschrieben?",
            &["Zwettnik"],
        ),
    ]);
}

#[test]
fn whatever_follows_the_surname_brings_no_first_name() {
    let mut wrong = Vec::new();
    for (surname, misheard) in [
        ("Zwettnik", "Swetnick"),
        ("Zlabinger", "Slabinger"),
        ("Velmorek", "Welmoreck"),
        ("Dworschak", "Tworschak"),
    ] {
        for first in ["Gabriele", "Gerlinde", "Gernot", "Heline", "Friederike"] {
            for after in AFTER {
                for piece in [
                    format!("{surname} {first}"),
                    format!("Brannik Roswitha, {surname} {first}, Cvetkova Ludmila"),
                ] {
                    let heard = format!("Hat {misheard} {after}?");
                    let went = from_context(&[&piece], &[&heard], &[]);
                    if went != names(&[surname]) {
                        wrong.push(format!("{piece:?} / {heard:?}: {went:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_surname_of_two_words_said_alone_brings_no_first_name_either() {
    hold(&[(
        "Talve Orsinik Gabriele",
        "Hat Talwe Orsinick geschrieben?",
        &["Talve Orsinik"],
    )]);
}

#[test]
fn both_words_said_in_either_order_bring_both() {
    hold(&[
        (
            "Zwettnik Gabriele",
            "Hat Swetnick Gabriela geschrieben?",
            &["Zwettnik Gabriele"],
        ),
        (
            "Zwettnik Gabriele",
            "Hat Swetnick Gabriele geschrieben?",
            &["Zwettnik Gabriele"],
        ),
        (
            "Zwettnik Gabriele",
            "hat swetnick gabriela geschrieben",
            &["Zwettnik Gabriele"],
        ),
        (
            "Zwettnik Gabriele",
            "Hat Gabriela Swetnick geschrieben?",
            &["Zwettnik", "Gabriele"],
        ),
        // The first name further off than near by itself, still like it.
        (
            "Zwettnik Hrdlicka",
            "Hat Swetnick Herlitschka geschrieben?",
            &["Zwettnik Hrdlicka"],
        ),
    ]);
}

#[test]
fn a_first_name_before_a_far_misheard_surname_still_carries_it() {
    for (first, first_heard) in [("Kristof", "Christoph"), ("Gabriele", "Gabriela")] {
        for (surname, misheard) in [
            ("Wrzesniowski", "Reschnewsky"),
            ("Wrzesniowska", "Wischnofka"),
            ("Brzeczyszczyk", "Bretschek"),
            ("Hrdlicka", "Herlitschka"),
            ("Skrzypek", "Schipek"),
        ] {
            let whole = format!("{first} {surname}");
            let piece = format!("Die Freigabe kommt von {whole}.");
            for heard in [
                format!("Hat {first_heard} {misheard} geschrieben?"),
                format!("hat {first_heard} {misheard} geschrieben").to_lowercase(),
                format!("Das ist {first_heard} {misheard}s Auto."),
            ] {
                assert_eq!(
                    from_context(&[&piece], &[&heard], &[]),
                    names(&[&whole]),
                    "{heard}"
                );
            }
        }
    }
}

#[test]
fn the_end_of_a_name_heard_as_no_common_word_may_be_further_off() {
    // Up to half an edit per letter, more than a common word after a name
    // may be: nobody says "Zlabugei" for something else.
    let mut wrong = Vec::new();
    for (whole, said) in [
        ("Severin Zlabinger", "Sewerin Zlabugei"),
        ("Kristof Djordjevic", "Christoph Georgewitsch"),
        ("Gabriele Kjaergaard", "Gabriela Kergor"),
        ("Bozena Chatterjee", "Boschena Tschatterdschi"),
        // The surname first.
        ("Zwettnik Youssef", "Swetnick Jussuf"),
        // Two surnames.
        ("Kristof Zwettnik Kjaergaard", "Christoph Swetnick Kergor"),
    ] {
        let piece = format!("Die Freigabe kommt von {whole}.");
        for heard in [
            format!("Hat {said} geschrieben?"),
            format!("hat {said} geschrieben").to_lowercase(),
            format!("{said} kommt morgen vorbei."),
        ] {
            let went = from_context(&[&piece], &[&heard], &[]);
            if went != names(&[whole]) {
                wrong.push(format!("{piece:?} / {heard:?}: {went:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_surname_that_is_no_common_word_may_be_written_small_after_its_first_name() {
    hold(&[
        (
            "Rückruf an Kristof Wrzesniowski.",
            "Hat Christoph reschnewsky geschrieben?",
            &["Kristof Wrzesniowski"],
        ),
        (
            "Rückruf an Gabriele Skrzypek.",
            "Bitte ruf Gabriela schipek an.",
            &["Gabriele Skrzypek"],
        ),
    ]);
}

#[test]
fn a_word_in_small_letters_after_a_name_with_a_capital_is_no_first_name() {
    // "gerade" sounds somewhat like "Gerlinde", which only the way it is
    // written tells apart; all in small letters nothing does.
    hold(&[
        ("Zwettnik Gerlinde", "Kommt Swetnick gerade?", &["Zwettnik"]),
        (
            "Zwettnik Gerlinde",
            "kommt swetnick gerade",
            &["Zwettnik Gerlinde"],
        ),
    ]);
}
