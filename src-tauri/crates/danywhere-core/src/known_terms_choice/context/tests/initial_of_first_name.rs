//! A first name heard as its beginning and an initial ("Otto K." for
//! "Ottokar") carries the context's whole name; a middle initial never
//! makes a first name.

use super::*;

#[test]
fn a_beginning_and_the_next_letter_as_an_initial_carry_the_whole_name() {
    hold(&[
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto K. Slabinger an.",
            &["Ottokar Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto K Slabinger an.",
            &["Ottokar Zlabinger"],
        ),
        // Also where the beginning is a first name of its own.
        (
            "Rückruf an Johannes Zlabinger.",
            "Bitte ruf Johann E. Slabinger an.",
            &["Johannes Zlabinger"],
        ),
    ]);
}

#[test]
fn a_middle_initial_stays_one() {
    hold(&[
        (
            "Rückruf an Johann Karl Huber.",
            "Bitte ruf Johann K. Huber an.",
            &[],
        ),
        (
            "Rückruf an Johann Karl Huber.",
            "Bitte ruf Johann K. Hubar an.",
            &["Huber"],
        ),
        // The first name itself only near: each word by itself, never the
        // whole name over the initial.
        (
            "Rückruf an Johann Zlabinger.",
            "Bitte ruf Johan K. Slabinger an.",
            &["Johann", "Zlabinger"],
        ),
        (
            "Rückruf an Christoph Reschnewsky.",
            "Bitte ruf Kristof P. Reschnefski an.",
            &["Christoph", "Reschnewsky"],
        ),
    ]);
}

#[test]
fn an_initial_without_a_near_surname_brings_nothing() {
    hold(&[
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto K. Meier an.",
            &[],
        ),
        ("Termin mit Ottokar Zlabinger.", "Termin mit Otto K.", &[]),
    ]);
}

#[test]
fn an_initial_before_another_surname_brings_nothing() {
    hold(&[
        // Near only as a whole, since the first name is long enough to
        // carry the difference: "Müller" by itself is no "Huber".
        (
            "Rückruf an Elisabeth Huber.",
            "Bitte ruf Elisa B. Müller an.",
            &[],
        ),
        (
            "Rückruf an Markus Maier.",
            "Bitte ruf Mark U. Bauer an.",
            &[],
        ),
        (
            "Rückruf an Philipp Wimmer.",
            "Bitte ruf Phil I. Weber an.",
            &[],
        ),
        // A name's ending on the surname heard is none of its letters.
        (
            "Rückruf an Leopold Zwettnik.",
            "Das ist Leo P. Swetnicks Auto.",
            &["Leopold Zwettnik"],
        ),
    ]);
}

#[test]
fn an_initial_never_reaches_across_a_sentence_end() {
    hold(&[
        (
            "Rückruf an Ottokar Zlabinger.",
            "Gruß an Otto. K. Slabinger ruft morgen an.",
            &["Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "Gruß an Otto K. Slabinger ruft morgen an.",
            &["Ottokar Zlabinger"],
        ),
    ]);
}

#[test]
fn another_letter_as_initial_is_no_first_name() {
    hold(&[
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto B. Slabinger an.",
            &["Zlabinger"],
        ),
        // Another letter of the same sound is another letter.
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto G. Slabinger an.",
            &["Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto C. Slabinger an.",
            &["Zlabinger"],
        ),
    ]);
}

#[test]
fn a_small_one_letter_word_is_no_initial() {
    hold(&[(
        "Spotkanie z Emilia Wozniak.",
        "Emil i Vosnyak przyjdą jutro.",
        &["Wozniak"],
    )]);
}
