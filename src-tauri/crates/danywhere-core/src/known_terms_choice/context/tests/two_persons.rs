//! A first name heard as its beginning and an initial ("Anna B.") carries a
//! whole name of the context only where one person there fits it.

use super::*;

/// The names that go for `heard` with the pieces `pieces`.
fn went(pieces: &[&str], heard: &str) -> Vec<String> {
    from_context(pieces, &[heard], &[])
}

#[test]
fn a_second_person_whose_first_names_fit_the_initial_leaves_the_surname_alone() {
    hold(&[
        (
            "Annabel Wozniak und Anna Barbara Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Wozniak"],
        ),
        (
            "Anna Barbara Wozniak und Annabel Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Wozniak"],
        ),
        // The second first name joined by a hyphen, or an initial itself.
        (
            "Annabel Wozniak und Anna-Barbara Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Wozniak"],
        ),
        (
            "Annabel Wozniak und Anna B. Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Wozniak"],
        ),
        (
            "Annabel Wozniak und Anna Maria Barbara Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Wozniak"],
        ),
    ]);
}

#[test]
fn a_second_person_with_the_heard_first_name_leaves_the_surname_alone() {
    hold(&[
        (
            "Franz Zwettnik und Franziska Zwettnik kommen.",
            "Bitte ruf Franz I. Swetnick an.",
            &["Zwettnik"],
        ),
        (
            "Franziska Zwettnik und Franz Zwettnik kommen.",
            "Bitte ruf Franz I. Swetnick an.",
            &["Zwettnik"],
        ),
        // The first name heard is near the second person's.
        (
            "Franziska Zwettnik und Franz Zwettnik kommen.",
            "Bitte ruf Frans I. Swetnick an.",
            &["Zwettnik"],
        ),
        // Without the initial's dot.
        (
            "Franziska Zwettnik und Franz Zwettnik kommen.",
            "Bitte ruf Franz I Swetnick an.",
            &["Zwettnik"],
        ),
        // The surname with an ending, there and in what was heard.
        (
            "Franziska Zwettnik fährt mit Franz Zwettniks Auto.",
            "Das ist Franz I. Swetnicks Auto.",
            &["Zwettnik", "Zwettniks"],
        ),
    ]);
}

#[test]
fn a_second_person_in_another_piece_counts_too() {
    let heard = "Bitte ruf Anna B. Vosnyak an.";
    let one = "Rückruf an Annabel Wozniak.";
    let other = "Anna Barbara Wozniak ist im Urlaub.";
    assert_eq!(went(&[one, other], heard), names(&["Wozniak"]));
    assert_eq!(went(&[other, one], heard), names(&["Wozniak"]));
}

#[test]
fn a_second_longer_first_name_with_the_same_beginning_leaves_the_surname_alone() {
    hold(&[(
        "Annabel Wozniak und Annabella Wozniak kommen.",
        "Bitte ruf Anna B. Vosnyak an.",
        &["Wozniak"],
    )]);
}

#[test]
fn a_surname_that_several_first_names_share_is_each_one_s() {
    hold(&[
        (
            "Franz und Franziska Zwettnik kommen.",
            "Bitte ruf Franz I. Swetnick an.",
            &["Zwettnik"],
        ),
        (
            "Franz, Karl und Franziska Zwettnik kommen.",
            "Bitte ruf Franz I. Swetnick an.",
            &["Zwettnik"],
        ),
        (
            "Franziska & Franz Zwettnik",
            "Bitte ruf Franz I. Swetnick an.",
            &["Zwettnik"],
        ),
        // Written with the surname first.
        (
            "Rückruf an Franziska Zwettnik.\nZwettnik, Franz",
            "Bitte ruf Franz I. Swetnick an.",
            &["Zwettnik"],
        ),
        (
            "Rückruf an Franziska Zwettnik.\nZwettnik Franz",
            "Bitte ruf Franz I. Swetnick an.",
            &["Zwettnik"],
        ),
        // A first name before somebody else's whole name is that one's.
        (
            "Franz, Karl Huber und Franziska Zwettnik kommen.",
            "Bitte ruf Franz I. Swetnick an.",
            &["Franziska Zwettnik"],
        ),
    ]);
}

#[test]
fn an_initial_without_its_dot_after_a_first_name_near_the_whole_one_asks_too() {
    // "Karl" is near "Karla" by itself, so both words may go, each for the
    // word heard, as with the dot; the whole name goes for one person only.
    for (longer, first, initial) in [
        ("Karla", "Karl", "A"),
        ("Christiane", "Christian", "E"),
        ("Marianne", "Maria", "N"),
        ("Björnar", "Björn", "A"),
    ] {
        let heard = format!("Hat {first} {initial} Vosnyak geschrieben?");
        let with_dot = format!("Hat {first} {initial}. Vosnyak geschrieben?");
        let one = format!("Rückruf an {longer} Wozniak.");
        let other = format!("{first} Wozniak ist im Urlaub.");
        let whole = format!("{longer} Wozniak");
        for pieces in [[&*one, &*other], [&*other, &*one]] {
            let went_for = went(&pieces, &heard);
            assert!(!went_for.contains(&whole), "{pieces:?}: {went_for:?}");
            assert!(went_for.contains(&"Wozniak".to_string()), "{went_for:?}");
            assert_eq!(went_for, went(&pieces, &with_dot), "{pieces:?}");
        }
        assert_eq!(went(&[&one], &heard), names(&[&whole]));
    }
}

/// What goes for "Franz I. Swetnick" where the pieces name Franziska
/// Zwettnik and hold `line`.
fn beside_franziska(line: &str) -> Vec<String> {
    let piece = format!("Rückruf an Franziska Zwettnik.\n{line}");
    went(&[&piece], "Bitte ruf Franz I. Swetnick an.")
}

#[test]
fn a_second_person_written_with_a_title_or_in_a_list_counts_too() {
    for line in [
        "Zwettnik, Dr. Franz",
        "Zwettnik, Prof. Dr. med. Franz",
        "Zwettnik Dipl.-Ing. Franz",
        "Herr Zwettnik, Franz",
        "Herrn Dr. Zwettnik, Franz",
        "Mr. Zwettnik, Franz",
        "Franz und Dr. Karl Zwettnik kommen.",
        "Familie Zwettnik: Franz, Karl",
        "Familie Zwettnik: Karl, Franz und Franziska",
        "Familie Zwettnik: Karl-Heinz, Franz Ignaz",
        "Franz,Zwettnik,0123",
    ] {
        assert_eq!(beside_franziska(line), names(&["Zwettnik"]), "{line}");
    }
}

#[test]
fn a_first_name_that_is_a_degree_s_field_too_is_a_person_s() {
    for other in ["Phil Zwettnik kommt.", "Zwettnik, Phil"] {
        assert_eq!(
            went(
                &["Rückruf an Philip Zwettnik.", other],
                "Bitte ruf Phil I. Swetnick an."
            ),
            names(&["Zwettnik"]),
            "{other}"
        );
    }
}

#[test]
fn a_first_name_beside_somebody_else_s_surname_is_no_second_person() {
    for line in [
        "Herr Huber, Franz",
        "Familie Huber: Franz, Karl",
        "Zwettnik, Karl; Huber, Franz",
        "Familie Zwettnik: Karl, Franz Huber",
        "Huber, Dr. Franz",
        "Franz,Huber,0123",
        "Karl Zwettnik (Dr. Franz Huber)",
        // Who writes, not whom the line names.
        "Franz: Franziska Zwettnik kommt morgen.",
        "Das war Franz. Dr. Franziska Zwettnik kommt.",
    ] {
        assert_eq!(
            beside_franziska(line),
            names(&["Franziska Zwettnik"]),
            "{line}"
        );
    }
}

#[test]
fn a_second_person_whose_surname_is_only_near_counts_too() {
    // Both surnames are near what was heard, so both go, and neither
    // person's first name.
    hold(&[(
        "Annabel Wozniak und Anna Barbara Vosniek kommen.",
        "Bitte ruf Anna B. Vosnyak an.",
        &["Wozniak", "Vosniek"],
    )]);
}

#[test]
fn a_person_who_does_not_fit_changes_nothing() {
    hold(&[
        // Another surname.
        (
            "Annabel Wozniak und Anna Barbara Huber kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Annabel Wozniak"],
        ),
        (
            "Franziska Zwettnik und Franz Huber kommen.",
            "Bitte ruf Franz I. Swetnick an.",
            &["Franziska Zwettnik"],
        ),
        // Another first name.
        (
            "Annabel Wozniak und Karl Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Annabel Wozniak"],
        ),
        // A second first name with another letter.
        (
            "Annabel Wozniak und Anna Maria Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Annabel Wozniak"],
        ),
        // The same person again, also with a second first name.
        (
            "Annabel Wozniak ruft an. Annabel Karla Wozniak ist da.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Annabel Wozniak"],
        ),
        // A first name of a sentence of its own.
        (
            "Das war Franz. Franziska Zwettnik kommt.",
            "Bitte ruf Franz I. Swetnick an.",
            &["Franziska Zwettnik"],
        ),
    ]);
}

#[test]
fn the_whole_name_heard_elsewhere_still_goes() {
    // The rule for the initial falls away, not the name heard as itself.
    hold(&[(
        "Annabel Wozniak und Anna Barbara Wozniak kommen.",
        "Ruf Annabell Vosnyak an, nicht Anna B. Vosnyak.",
        &["Annabel Wozniak"],
    )]);
}

#[test]
fn a_second_person_behind_everything_that_is_compared_counts() {
    // The comparisons run out long before the last name of the piece.
    let filler: Vec<String> = (0..5000).map(made_up).collect();
    let piece = format!(
        "Rückruf an Annabel Wozniak. {}. Anna Barbara Wozniak kommt.",
        filler.join(" und ")
    );
    let (names, comparisons) =
        from_context_counted(&[&piece], &["Bitte ruf Anna B. Vosnyak an."], &[]);
    assert!(comparisons >= MOST_COMPARISONS, "{comparisons}");
    assert_eq!(names, vec!["Wozniak".to_string()]);
}

#[test]
fn two_words_before_a_shared_surname_count_as_first_names() {
    // "Anna Barbara" or somebody called Berger: which, nothing tells, and a
    // wrong person weighs heavier than one not recognized.
    hold(&[
        (
            "Anna Barbara und Annabel Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Wozniak"],
        ),
        (
            "Anna Berger und Annabel Wozniak kommen.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Wozniak"],
        ),
    ]);
}

/// Each first name with another person's beside it that fits the same
/// beginning and initial, in each way the two may be written, with each
/// surname and how it was heard: never the wrong person.
#[test]
fn no_pair_of_persons_brings_the_one_that_was_not_meant() {
    let first_names = [
        ("Annabel", "Anna", "B", "Barbara"),
        ("Franziska", "Franz", "I", "Ignaz"),
        ("Ottokar", "Otto", "K", "Karl"),
        ("Markus", "Mark", "U", "Ulrich"),
        ("Leopold", "Leo", "P", "Peter"),
        ("Johannes", "Johann", "E", "Emil"),
        ("Theodor", "Theo", "D", "David"),
        ("Rosalinde", "Rosa", "L", "Lena"),
    ];
    let surnames = [
        ("Wozniak", "Vosnyak"),
        ("Zwettnik", "Swetnick"),
        ("Zlabinger", "Slabinger"),
        ("Velmorek", "Welmoreck"),
    ];
    let mut wrong = Vec::new();
    for (longer, first, initial, second) in first_names {
        for (surname, misheard) in surnames {
            let heard = format!("Bitte ruf {first} {initial}. {misheard} an.");
            let one = format!("Rückruf an {longer} {surname}.");
            assert_eq!(
                went(&[&one], &heard),
                names(&[&format!("{longer} {surname}")])
            );
            for other in [
                format!("{first} {surname} kommt."),
                format!("{surname}, {first}"),
                format!("{first} und Karl {surname} kommen."),
                format!("{first} {second} {surname} kommt."),
                format!("{first}-{second} {surname} kommt."),
                format!("{first} {initial}. {surname} kommt."),
            ] {
                for pieces in [[&*one, &*other], [&*other, &*one]] {
                    let went = went(&pieces, &heard);
                    if went != names(&[surname]) {
                        wrong.push(format!("{pieces:?} / {heard:?}: {went:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}
