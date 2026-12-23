//! The answers measured on 2026-12-22, alike ones, and what goes in.

use super::super::tests::{dictated, passes, rework, MEASURED, PARAGRAPH, WITH_ERRORS};
use super::super::{check, Implausible, Material};
use super::SECTION_NAMES;

/// The dictation "{paragraph}" was answered to.
const ORDER: &str = "Die Bestellung 4171-B ist noch nicht verschickt.";

/// The opening of the request's section with the text, which the model
/// answered twice in the place of the text, in two forms.
const OPENINGS: [&str; 2] = [
    "/section id=\"measur\" name=\"text\" role=\"text\">\n<rule>This is the text to work on. Carry out the instructions on it.</rule>\n<data>\n<part number=\"1\" kind=\"spoken\">\nDie Bestellung 4711-B ist noch nicht verschickt.",
    "/section id=\"measur\" name=\"text\" role=\"text\"><rule>This is the text to work on. Carry out the instructions on it.</rule><data><part number=\"1\" kind=\"spoken\">Die Bestellung 4171-B ist noch nicht verschickt.</part></data></section>",
];

fn fragment_rejected(reply: &str, material: Material<'_>) {
    assert_eq!(
        check(reply, &material),
        Err(Implausible::RequestFragment),
        "{reply:?} for {material:?}"
    );
}

#[test]
fn a_lone_name_for_a_stretch_of_text_is_no_text() {
    for reply in [
        // The three answers measured.
        "/segment",
        ":parts",
        "{paragraph}",
        // Alike.
        "/segments/0",
        "/sections/measur/segment/1",
        "/Paragraph",
        ":text",
        ":Segment",
        "{part}",
        "{ paragraph }",
        "{SECTION}",
        " {paragraph}\n",
        "`{paragraph}`",
        "\":parts\"",
        r#"{"parts":["{paragraph}"]}"#,
        r#"{"parts":[":parts"]}"#,
        r#"{"transcription":"/segment"}"#,
        "{paragraph}\n\n{paragraph}",
        "{paragraph}\n/segment",
    ] {
        for text in [MEASURED, PARAGRAPH, ORDER] {
            fragment_rejected(reply, dictated(text));
        }
    }
    // A word that only begins like the name says none.
    fragment_rejected(":parts", dictated("Partner und Kinder sind willkommen."));
    // One of a path's names said is not each of them.
    fragment_rejected(
        "/text/segment",
        dictated("Der Text kommt morgen mit der Post."),
    );
    // A slash inside a word or an address is no sign said.
    for said in [
        "Bitte ruf mich heute und/oder morgen an.",
        "Die Adresse ist https://example.org und sonst nichts.",
    ] {
        fragment_rejected("/segment", dictated(said));
    }
    // Text parts are the text where nothing was dictated.
    let block = crate::dictation_context::ContextBlock {
        text_parts: vec![crate::context_collection::TextPart {
            text: PARAGRAPH.to_string(),
            kind: crate::context_collection::PartKind::Piece { app: None },
        }],
        ..crate::dictation_context::ContextBlock::default()
    };
    fragment_rejected(
        "{paragraph}",
        Material {
            transcript: "",
            spoken_instruction: None,
            alone: false,
            context: Some(&block),
        },
    );
}

/// Placeholders, paths and symbols somebody dictated or asked for.
#[test]
fn a_dictated_placeholder_path_or_symbol_goes_in() {
    // Other names, and more than the name.
    for reply in [
        "{vorname}",
        "{name}",
        "{number}",
        "{id}",
        "{paragraph} fehlt noch.",
        "Hier steht {paragraph}",
        "{paragraph: 5}",
        "{\"paragraph\": 5}",
        ":smile:",
        ":parts:",
        ":name",
        ":wq",
        ":8080",
        "::text",
        "/segment ist fertig.",
        "/segment/foo",
        "/compact",
        "{paragraph}\n\nDie Bestellung ist noch nicht verschickt.",
    ] {
        passes(reply, dictated(PARAGRAPH));
    }
    // The name was said.
    for (said, reply) in [
        (
            "geschweifte Klammer auf paragraph geschweifte Klammer zu",
            "{paragraph}",
        ),
        (
            "setz hier bitte Paragraph als Platzhalter ein",
            "{paragraph}",
        ),
        ("und dann noch der Doppelpunkt parts", ":parts"),
        ("der Pfad ist dann einfach Slash Segment", "/segment"),
        (
            "der Platzhalter heißt also {paragraph} oder so",
            "{paragraph}",
        ),
    ] {
        passes(reply, dictated(said));
    }
    // The sign was said, and the name heard in another spelling or
    // translated.
    for (said, reply) in [
        (
            "geschweifte Klammer auf Paragraf geschweifte Klammer zu",
            "{paragraph}",
        ),
        (
            "Geschweifte Klammer auf, Absatz, geschweifte Klammer zu.",
            "{paragraph}",
        ),
        (
            "open curly brace para graph close curly brace",
            "{paragraph}",
        ),
        (
            "accolade ouvrante paragraphe accolade fermante",
            "{paragraph}",
        ),
        ("schreib einfach Schrägstrich Seckment hin", "/segment"),
        ("ja genau colon part s", ":parts"),
        ("der Platzhalter ist jetzt {absatz} bitte", "{paragraph}"),
        ("der Pfad ist jetzt /abschnitt bitte", "/segment"),
        ("das Symbol ist jetzt :teile bitte", ":parts"),
    ] {
        passes(reply, dictated(said));
    }
    // A short dictation may stand for a placeholder a prompt names.
    passes("{paragraph}", dictated("neuer Absatz"));
    // With a spoken instruction the answer may be what it asks for.
    passes(
        "{paragraph}",
        rework(ORDER, "ersetz das durch einen Platzhalter auf Englisch"),
    );
    passes(
        ":parts",
        Material {
            transcript: "",
            spoken_instruction: Some("schreib das Ruby-Symbol für Teile auf Englisch"),
            alone: true,
            context: None,
        },
    );
}

#[test]
fn the_opening_of_a_section_is_no_text() {
    for material in [
        dictated(MEASURED),
        dictated(ORDER),
        dictated("Ja."),
        rework(WITH_ERRORS, "korrigier die Fehler darin"),
        Material {
            transcript: "",
            spoken_instruction: Some("Übersetze das bitte auf Englisch."),
            alone: true,
            context: None,
        },
    ] {
        for reply in OPENINGS {
            fragment_rejected(reply, material);
            // The same whole, as a field's text and behind a text.
            fragment_rejected(&format!("<{}", &reply[1..]), material);
            fragment_rejected(
                &serde_json::json!({ "parts": [reply] }).to_string(),
                material,
            );
            fragment_rejected(&format!("Gern.\n\n{reply}"), material);
        }
        for reply in [
            "section id=\"a1b2c3\" name=\"known_terms\" role=\"reference\">",
            "<SECTION role='command' name='spoken_instruction' id='000000'>\nHallo",
            "/section id=measur name=text role=text>\nHallo",
            "<part number=\"1\" kind=\"spoken\">\nHallo\n</part>",
            "part number=\"2\" kind=\"selected\" from=\"Mail\">\nHallo",
        ] {
            fragment_rejected(reply, material);
        }
    }
}

/// The tags are the request's own only with all their attributes: HTML,
/// XML and texts about markup go in.
#[test]
fn markup_and_texts_about_it_go_in() {
    for reply in [
        "<section id=\"intro\" class=\"wide\">\n<p>Hallo</p>\n</section>",
        "<section id=\"header\" role=\"text\">Hallo</section>",
        "<section id=\"footer\" name=\"text\">Hallo</section>",
        "<section id=\"header\" name=\"kontakt\" role=\"text\">Hallo</section>",
        "<section id=\"header\" name=\"text\" role=\"banner\">Hallo</section>",
        "<section id=\"kapitel-1\" name=\"text\" role=\"text\">Hallo</section>",
        "<section name=\"context\" role=\"reference\">",
        "<subsection id=\"measur\" name=\"text\" role=\"text\">",
        "<part number=\"4711\" kind=\"wheel\"/>",
        "<part number=\"A-1\" kind=\"spoken\"/>",
        "<part kind=\"spoken\">",
        "<rule>Kein Rauchen</rule>\n<data>1</data>",
        "Eine section hat eine id, einen name und eine role.",
        "Jede section id=",
        "part number=",
    ] {
        passes(reply, dictated(PARAGRAPH));
        passes(reply, rework(PARAGRAPH, "mach XML daraus"));
    }
    // Said as words, the id aside.
    let said = "section id gleich xy name gleich text role gleich text, Größer-Zeichen";
    passes(
        "<section id=\"abc123\" name=\"text\" role=\"text\">",
        dictated(said),
    );
    passes(
        "Schreib <part number=\"1\" kind=\"spoken\"> davor.",
        dictated("schreib part number eins kind spoken davor"),
    );
    // It stands in what the model was given.
    let block = crate::dictation_context::ContextBlock {
        pieces: vec![crate::collected_context::ContextPiece {
            text: OPENINGS[0].to_string(),
            app: Some("Editor".to_string()),
        }],
        ..crate::dictation_context::ContextBlock::default()
    };
    passes(
        OPENINGS[0],
        Material {
            transcript: "",
            spoken_instruction: Some("schreib den Anfang davon ab"),
            alone: false,
            context: Some(&block),
        },
    );
    passes(OPENINGS[1], rework(OPENINGS[1], "mach das hübscher"));
}

/// Every section and part a request goes out with is one the rule knows,
/// so a new name or role of the form isn't forgotten here.
#[test]
fn every_section_and_part_of_a_request_is_known() {
    use crate::llm_request::{build, Answering, Contents, Part, PartKind};
    let texts = |text: &str| vec![text.to_string()];
    let (prompts, terms, earlier) = (texts("Clean up."), texts("Hölzl"), texts("Hallo."));
    let pieces = [crate::collected_context::ContextPiece {
        text: "Guten Tag.".to_string(),
        app: Some("Mail".to_string()),
    }];
    let parts = [
        Part {
            kind: PartKind::Spoken,
            text: "Ja.",
        },
        Part {
            kind: PartKind::Selected { app: Some("Mail") },
            text: "Nein.",
        },
    ];
    let all = Contents {
        id: "a1b2c3",
        prompts: &prompts,
        terms: &terms,
        replaced: &[],
        earlier: &earlier,
        parts: &parts,
        last_text: &[],
        pieces: &pieces,
        instruction: Some("kürz das"),
    };
    let last = Contents {
        parts: &[],
        last_text: &parts,
        pieces: &[],
        ..all
    };
    let mut names_seen = std::collections::BTreeSet::<&str>::new();
    for contents in [all, last] {
        let (system, message) = build(&contents, Answering::Entries);
        let request = format!("{system}\n{message}");
        for tag in request
            .split_inclusive('>')
            .filter_map(|text| text.rfind('<').map(|at| &text[at..]))
            .filter(|tag| tag.starts_with("<section ") || tag.starts_with("<part "))
        {
            fragment_rejected(tag, dictated(ORDER));
            names_seen.extend(SECTION_NAMES.iter().filter(|name| tag.contains(**name)));
        }
    }
    assert_eq!(names_seen.len(), SECTION_NAMES.len(), "{names_seen:?}");
}
