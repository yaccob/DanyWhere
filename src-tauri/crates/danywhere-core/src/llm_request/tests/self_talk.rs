//! DanyWhere: a model that corrects itself in the text it gives back (a
//! sentence, its own thoughts in English, the sentence once more) gives
//! no answer to insert, in a list's entry and without a schema alike;
//! what the person said, their own corrections and quotes included, stays
//! as it came back. Every text here is made up.

use super::*;

/// What a model gave back in the measurement's form, made up: the
/// sentence with the word as heard, its thoughts, the sentence again.
const SELF_CORRECTED: &str = "Wir stellen das neue Modul auf Kubernetis um. Hmm, wait: the known term is Kubernetes, so it should be spelled that way. Wir stellen das neue Modul auf Kubernetes um.";

/// The dictation [`SELF_CORRECTED`] answered.
const HEARD: &str = "wir stellen das neue modul auf kubernetis um";

/// `text` as the one entry of a list.
fn as_list(text: &str) -> String {
    serde_json::json!({ "parts": [text] }).to_string()
}

/// Whether an answer was refused as a model's talk to itself.
fn refused_as_self_talk(read: &Result<String, Malformed>) -> bool {
    *read == Err(Malformed::SelfTalk)
}

#[test]
fn a_model_correcting_itself_in_a_list_s_entry_gives_no_text() {
    let parts = [spoken(HEARD)];
    let read = read_answer(&as_list(SELF_CORRECTED), &parts, false);
    assert!(refused_as_self_talk(&read), "{read:?}");
    // The same with the thoughts in a paragraph of their own, and with the
    // request's instruction beside it.
    let apart = "Wir stellen das neue Modul auf Kubernetis um.\n\nHmm, wait: I wrote the term wrong, the word list has Kubernetes.\n\nWir stellen das neue Modul auf Kubernetes um.";
    let read = read_answer_beside(&as_list(apart), &parts, None, Counts::InSchema);
    assert!(refused_as_self_talk(&read), "{read:?}");
    let read = read_answer_beside(
        &as_list(SELF_CORRECTED),
        &parts,
        Some("mach daraus eine E-Mail"),
        Counts::InSchema,
    );
    assert!(refused_as_self_talk(&read), "{read:?}");
}

#[test]
fn a_model_correcting_itself_in_one_of_several_entries_gives_no_text() {
    let parts = [
        spoken("wir stellen das neue modul auf kubernetis um"),
        selected("Termin: Freitag"),
    ];
    let answer = serde_json::json!({ "parts": [SELF_CORRECTED, "Termin: Freitag"] }).to_string();
    let read = read_answer(&answer, &parts, false);
    assert!(refused_as_self_talk(&read), "{read:?}");
}

#[test]
fn a_model_correcting_itself_without_a_schema_gives_no_text() {
    let one = [spoken(HEARD)];
    let read = read_text_answer(SELF_CORRECTED, &one, false);
    assert!(refused_as_self_talk(&read), "{read:?}");
    let english = "We are moving the new module to Kubernetis. Actually, wait — the known term is Kubernetes, I should use that spelling. We are moving the new module to Kubernetes.";
    let read = read_text_answer_beside(english, &one, Some("translate into English"));
    assert!(refused_as_self_talk(&read), "{read:?}");
    // Several parts, the thoughts inside the first one's paragraph.
    let two = [spoken(HEARD), selected("Termin: Freitag")];
    let answer = format!("{SELF_CORRECTED}\n\nTermin: Freitag");
    let read = read_text_answer(&answer, &two, false);
    assert!(refused_as_self_talk(&read), "{read:?}");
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

#[test]
fn what_the_person_said_goes_in_as_it_came_back() {
    for kept in &KEPT {
        let parts = [spoken(kept.heard)];
        for counts in [Counts::InSchema, Counts::LeftOut] {
            assert_eq!(
                read_answer_beside(&as_list(kept.answer), &parts, kept.instruction, counts),
                Ok(kept.answer.to_string()),
                "list: {}",
                kept.answer
            );
        }
        assert_eq!(
            read_text_answer_beside(kept.answer, &parts, kept.instruction),
            Ok(kept.answer.to_string()),
            "text: {}",
            kept.answer
        );
    }
}
