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
