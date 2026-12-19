//! Round ten: the context wins (the user, 2026-12-19). A name of the
//! collected context near what was heard goes, in the context's spelling,
//! however common the name or word heard in its place is. Every name here
//! is invented, or a common surname.

use super::*;

#[test]
fn an_invented_name_goes_whole_for_a_common_one_heard() {
    hold(&[
        (
            "Die Freigabe kommt von Heline Zlabinger aus dem Einkauf.",
            "Bitte ruf Helene Slabinger morgen an.",
            &["Heline Zlabinger"],
        ),
        (
            "Die Freigabe kommt von Heline Zlabinger aus dem Einkauf.",
            "bitte ruf helene slabinger morgen an",
            &["Heline Zlabinger"],
        ),
        // Both heard words are names people have.
        (
            "Die Freigabe kommt von Heline Lechnar aus dem Einkauf.",
            "Bitte ruf Helene Lechner morgen an.",
            &["Heline Lechnar"],
        ),
    ]);
}

#[test]
fn an_invented_first_name_alone_goes_for_a_common_first_name_heard() {
    hold(&[
        (
            "Die Unterlagen bringt Heline am Montag.",
            "Sag Helene bitte Bescheid.",
            &["Heline"],
        ),
        (
            "Die Unterlagen bringt Heline am Montag.",
            "sag helene bitte bescheid",
            &["Heline"],
        ),
    ]);
}

#[test]
fn an_invented_surname_goes_for_a_common_surname_heard() {
    hold(&[
        (
            "Kopie an Herrn Lechnar im Einkauf.",
            "Ruf Herrn Lechner morgen an.",
            &["Lechnar"],
        ),
        (
            "Kopie an Herrn Lechnar im Einkauf.",
            "ruf herrn lechner morgen an",
            &["Lechnar"],
        ),
    ]);
}

#[test]
fn a_name_heard_as_a_word_that_exists_still_goes() {
    hold(&[
        (
            "Der Vertrag geht an Herrn Brandt.",
            "Schick es an Herrn Brand.",
            &["Brandt"],
        ),
        (
            "Kopie an Frau Lauberova im Einkauf.",
            "Ruf Frau Lauber Ova an.",
            &["Lauberova"],
        ),
    ]);
}

#[test]
fn german_spellings_of_one_name_are_near_again() {
    hold(&[
        (
            "Termin mit Herrn Eichinger am Montag.",
            "Ruf Herrn Aichinger an.",
            &["Eichinger"],
        ),
        (
            "Kopie an Frau Krämer im Einkauf.",
            "Ruf Frau Kremer an.",
            &["Krämer"],
        ),
        (
            "Kopie an Herrn Lorentz im Einkauf.",
            "Ruf Herrn Lorenz an.",
            &["Lorentz"],
        ),
    ]);
}

#[test]
fn a_name_after_a_title_a_colon_or_at_a_line_s_start_still_counts() {
    hold(&[
        (
            "Sehr geehrter Herr Dr. Zlabinger,",
            "Ruf Herrn Slabinger an.",
            &["Zlabinger"],
        ),
        (
            "Anwesend: Zlabinger, Huber",
            "Ruf Herrn Slabinger an.",
            &["Zlabinger"],
        ),
        (
            "Zlabinger hat angerufen.",
            "Ruf Herrn Slabinger an.",
            &["Zlabinger"],
        ),
        (
            "Grüße\nHeline Zlabinger\nEinkauf",
            "Bitte ruf Helene Slabinger an.",
            &["Heline Zlabinger"],
        ),
    ]);
}

#[test]
fn a_word_at_a_sentence_s_start_heard_with_another_ending_is_no_misheard_name() {
    hold(&[
        ("Faktura została wysłana.", "wyślij fakturę jutro", &[]),
        ("Huomenna on kokous.", "huomena on kokous", &[]),
        ("Besprechung ist morgen.", "wir besprechen das morgen", &[]),
    ]);
}

#[test]
fn a_german_noun_after_an_article_is_no_name() {
    hold(&[
        (
            "Im März kommt die Lieferung.",
            "Ruf Herrn Merz morgen an.",
            &[],
        ),
        ("Der Sänger kommt morgen.", "Herr Senger kommt morgen.", &[]),
        ("Die Bänder sind da.", "Herr Bender ist da.", &[]),
    ]);
}

#[test]
fn the_list_of_names_people_have_is_gone() {
    // A heard word is asked about no list at all: the lists are read for
    // the pieces' words only.
    let heard = "Ruf Herrn Lechner an. ".repeat(50);
    let before = lists_asked();
    from_context(&["Kopie an Herrn Lechnar."], &[&heard], &[]);
    let asked = lists_asked() - before;
    assert!(asked <= 1, "{asked}");
}

#[test]
fn a_name_late_in_a_long_dictation_with_an_instruction_still_goes() {
    // The dictation's words read are bounded (`MOST_HEARD_WORDS`, shared
    // with the spoken instruction); a name inside that bound goes.
    let words = MOST_HEARD_WORDS / 2 - 50;
    let mut dictation = "wir haben das gestern besprochen und ".repeat(words / 6);
    dictation.push_str("bitte ruf frau zwetkowa an");
    assert!(word_texts(&dictation).count() < MOST_HEARD_WORDS / 2);
    assert_eq!(
        from_context(&[PIECE], &[&dictation, "antworte höflich"], &[]),
        names(&["Cvetkova"])
    );
}
