//! DanyWhere: a model that corrects itself in the text it gives back (a
//! sentence, its own thoughts in English, the sentence once more with a
//! known term) is told apart from what the person said, their own
//! corrections, quotes and translations of them included
//! (`self_talk::corrects_itself`). Every text here is made up.

use crate::llm_request::self_talk::corrects_itself;

/// What a model gave back in the measurement's form, made up: the
/// sentence with the word as heard, its thoughts, the sentence again.
const SELF_CORRECTED: &str = "Wir stellen das neue Modul auf Kubernetis um. Hmm, wait: the known term is Kubernetes, so it should be spelled that way. Wir stellen das neue Modul auf Kubernetes um.";

/// The dictation [`SELF_CORRECTED`] answered.
const HEARD: &str = "wir stellen das neue modul auf kubernetis um";

/// The known terms the request carried.
fn terms() -> Vec<String> {
    vec!["Kubernetes".to_string(), "Velmora Cloud".to_string()]
}

#[test]
fn a_model_correcting_itself_after_a_known_term_is_found() {
    let terms = terms();
    let found = [
        SELF_CORRECTED,
        // Its thoughts in a paragraph of their own.
        "Wir stellen das neue Modul auf Kubernetis um.\n\nHmm, wait: I wrote the term wrong, the word list has Kubernetes.\n\nWir stellen das neue Modul auf Kubernetes um.",
        // In English, after a translation.
        "We are moving the new module to Kubernetis. Actually, wait — the known term is Kubernetes, I should use that spelling. We are moving the new module to Kubernetes.",
        // A term of two words, the sentence a little changed.
        "Die Daten liegen in der Felmora Cloud. Hmm, wait: the term is Velmora Cloud. Die Daten liegen jetzt in der Velmora Cloud.",
        // Inside a longer text, after another sentence.
        "Guten Morgen. Wir stellen das neue Modul auf Kubernetis um. Oops, the known term is spelled Kubernetes. Wir stellen das neue Modul auf Kubernetes um. Bis morgen.",
    ];
    let missed: Vec<&str> = found
        .iter()
        .copied()
        .filter(|answer| {
            !corrects_itself(
                answer,
                [
                    HEARD,
                    "die daten liegen in der felmora cloud",
                    "guten morgen",
                ],
                &terms,
            )
        })
        .collect();
    assert!(missed.is_empty(), "{missed:#?}");
}

#[test]
fn without_a_known_term_the_model_brings_nothing_is_self_talk() {
    // No known term went along.
    assert!(!corrects_itself(SELF_CORRECTED, [HEARD], &[]));
    // The term stands in what was dictated: the person named it.
    let named = "wir stellen das neue modul auf kubernetis um nein kubernetes";
    assert!(!corrects_itself(SELF_CORRECTED, [named], &terms()));
    // The term stands in the sentence before already.
    let both = "Wir nutzen Kubernetes auf Kubernetis. Hmm, wait: the known term is Kubernetes. Wir nutzen Kubernetes auf Kubernetes.";
    assert!(!corrects_itself(both, [HEARD], &terms()));
    // The repeated sentence changes a word that is no known term.
    let other = "Wir stellen das neue Modul am Montag um. Hmm, wait: I wrote the day wrong, it should be Dienstag. Wir stellen das neue Modul am Dienstag um.";
    assert!(!corrects_itself(
        other,
        ["wir stellen das neue modul am montag um nein dienstag"],
        &terms()
    ));
}

/// A dictation and what a model gave back for it, which goes in as it is:
/// the person's own words, not the model's.
struct Kept {
    heard: &'static str,
    instruction: Option<&'static str>,
    answer: &'static str,
}

const KEPT: [Kept; 12] = [
    // A person's own correction, in German, as one sentence and repeated.
    Kept {
        heard: "ich komme am montag nein warte am dienstag",
        instruction: None,
        answer: "Ich komme am Montag, nein, warte, am Dienstag.",
    },
    Kept {
        heard: "ich schicke es am montag hm nein warte ich schicke es am dienstag",
        instruction: None,
        answer: "Ich schicke es am Montag. Hm, nein, warte: Ich schicke es am Dienstag.",
    },
    // In English, with "Hmm", "wait" and "actually" the person said.
    Kept {
        heard: "the meeting is on monday hmm wait actually the meeting is on tuesday",
        instruction: None,
        answer: "The meeting is on Monday. Hmm, wait, actually: the meeting is on Tuesday.",
    },
    // A person correcting a term out loud, in the very form of a model.
    Kept {
        heard: "i wrote kubernetis hmm wait the term should be spelled kubernetes i wrote kubernetes",
        instruction: None,
        answer: "I wrote Kubernetis. Hmm, wait: the term should be spelled Kubernetes. I wrote Kubernetes.",
    },
    // A quote of what a model wrote.
    Kept {
        heard: "in der antwort stand hmm wait the term is spelled differently",
        instruction: None,
        answer: "In der Antwort stand: „Hmm, wait: the term is spelled differently.“",
    },
    // A dictation about self-corrections.
    Kept {
        heard: "when a model corrects itself it writes a sentence then hmm wait the term should be x then the sentence again",
        instruction: None,
        answer: "When a model corrects itself, it writes a sentence. Then: „Hmm, wait: the term should be X.“ Then it writes the sentence again.",
    },
    // German "also" and "warte".
    Kept {
        heard: "also ich warte noch auf die antwort also gut ich warte",
        instruction: None,
        answer: "Also, ich warte noch auf die Antwort. Also gut, ich warte.",
    },
    // "Actually" twice from the person, with "term" in it.
    Kept {
        heard: "actually the term sheet is ready actually the term sheet is ready now",
        instruction: None,
        answer: "Actually, the term sheet is ready. Actually, the term sheet is ready now.",
    },
    // A person's correction translated: "No, wait" is theirs, in English.
    Kept {
        heard: "ich schicke es am montag nein warte ich schicke es am dienstag",
        instruction: Some("übersetze das ins Englische"),
        answer: "I'll send it on Monday. No, wait: I'll send it on Tuesday.",
    },
    // French.
    Kept {
        heard: "je viens lundi euh attends non mardi",
        instruction: None,
        answer: "Je viens lundi, euh, attends, non, mardi.",
    },
    // "Wait" inside a sentence, beside "term" and "spelling".
    Kept {
        heard: "please wait for the term to end before you correct the spelling please wait",
        instruction: None,
        answer: "Please wait for the term to end before you correct the spelling. Please wait.",
    },
    // Thoughts of the model's without the sentence before them repeated:
    // not the measured form, nothing to tell them from a person's.
    Kept {
        heard: "wir treffen uns am montag",
        instruction: Some("schreib eine kurze Nachricht"),
        answer: "Wir treffen uns am Montag. Let me know if that works.",
    },
];

/// The review's cases: a person's correction, translated into English
/// from German, French and Spanish, with "correct" and "mistake" in it.
const TRANSLATED: [(&str, &str); 4] = [
    (
        "wir treffen uns am montag nein warte das stimmt nicht wir treffen uns am dienstag",
        "We meet on Monday. No, wait, that's not correct: we meet on Tuesday.",
    ),
    (
        "der bericht kommt am freitag moment das war ein fehler der bericht kommt am donnerstag",
        "The report comes on Friday. Wait, that was a mistake, it should be Thursday: the report comes on Thursday.",
    ),
    (
        "je viens lundi non attends je me suis trompé je viens mardi",
        "I'm coming on Monday. No, wait, I made a mistake, let me correct that: I'm coming on Tuesday.",
    ),
    (
        "llego el lunes no espera eso no es correcto llego el martes",
        "I arrive on Monday. Hmm, wait, that's not correct, I should say: I arrive on Tuesday.",
    ),
];

#[test]
fn what_the_person_said_is_no_self_talk() {
    let terms = terms();
    let mut taken: Vec<&str> = KEPT
        .iter()
        .filter(|kept| {
            corrects_itself(
                kept.answer,
                [kept.heard].into_iter().chain(kept.instruction),
                &terms,
            )
        })
        .map(|kept| kept.answer)
        .collect();
    taken.extend(
        TRANSLATED
            .iter()
            .filter(|(heard, answer)| {
                corrects_itself(answer, [*heard, "translate into English"], &terms)
            })
            .map(|(_, answer)| *answer),
    );
    assert!(taken.is_empty(), "{taken:#?}");
}
