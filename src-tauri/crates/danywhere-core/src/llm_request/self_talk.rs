//! DanyWhere: a model's talk to itself in the text it gives back, which
//! no answer to insert may hold.
//!
//! A model asked to mend a word after the word lists' terms was seen to
//! write the sentence with the word as heard, then its thoughts in English
//! ("Hmm, wait: the known term is …"), then the sentence once more with
//! the term. All three would go in. Only that form counts here, and only
//! where each of its signs holds, so that nothing the person said is
//! taken for it, in whatever language they said it and whatever the
//! prompt made of it (a translation too):
//!
//! - a sentence begins with an opener a model thinks aloud with
//!   ([`OPENERS`]: "Hmm", "Wait", "Actually", …), whose words the
//!   request's material doesn't hold: a person who said "hmm, wait", a
//!   quote of a model and a dictation about self-corrections keep it;
//! - the thoughts from that sentence on speak of what was written
//!   ([`ABOUT_THE_WRITING`]: a term, its spelling, what "I wrote");
//! - a sentence before them stands after them once more, nearly the same
//!   ([`nearly_the_same`]);
//! - and that sentence brings a known term the request carried, which the
//!   sentence before didn't have and the material doesn't hold
//!   ([`brings_a_term`]): what the model changed is its own mending after
//!   the word lists, not a correction the person made. A person's "No,
//!   wait, that's not correct: … Tuesday", translated into English from
//!   any language, changes a word that is no known term, and a person who
//!   names the term themselves holds it in the material.
//!
//! Such an answer can't be used: what the model wrote last is its own
//! correction, which may be wrong (a right name it was not to replace),
//! so nothing is cut out of it; the post-processing fails, the text goes
//! in as dictated, and History keeps what came back. The flow asks it of
//! every answer on every way (`danywhere_llm::flow`), whatever form the
//! request had.

use std::collections::HashSet;

/// Openers of a model's thoughts, each as its words in lower case, "hmm"
/// standing for every "hm" with more letters ([`word_of`]). Several may
/// follow each other ("Hmm, wait", "Actually, wait").
const OPENERS: [&[&str]; 10] = [
    &["hmm"],
    &["wait"],
    &["actually"],
    &["oops"],
    &["hold", "on"],
    &["on", "second", "thought"],
    &["let", "me", "check"],
    &["correction"],
    &["oh", "wait"],
    &["no", "wait"],
];

/// What thoughts about the written text say, as words or as two words in
/// a row, in lower case.
const ABOUT_THE_WRITING: [&[&str]; 26] = [
    &["term"],
    &["terms"],
    &["spelled"],
    &["spelling"],
    &["spell"],
    &["misspelled"],
    &["typo"],
    &["transcript"],
    &["transcription"],
    &["dictation"],
    &["correct"],
    &["corrected"],
    &["mistake"],
    &["known"],
    &["glossary"],
    &["wrote"],
    &["written"],
    &["word", "list"],
    &["should", "be"],
    &["should", "read"],
    &["i", "should"],
    &["i", "used"],
    &["i", "meant"],
    &["i'll"],
    &["let", "me"],
    &["the", "user"],
];

/// Of the words of two sentences, the share both have at least, of the
/// larger one's, for them to be the same sentence written twice.
const SAME_SHARE: f64 = 0.6;

/// The fewest words a sentence written twice has.
const FEWEST_WORDS: usize = 3;

/// Whether `text`, a model's answer to a request whose material is
/// `material` (the text's parts and the spoken instruction) and whose
/// known terms are `terms`, holds the model's talk to itself in the form
/// the module names. Without known terms it never does.
pub fn corrects_itself<'a>(
    text: &str,
    material: impl IntoIterator<Item = &'a str>,
    terms: &[String],
) -> bool {
    let terms: Vec<HashSet<String>> = terms
        .iter()
        .map(|term| words(term).collect::<HashSet<String>>())
        .filter(|term| !term.is_empty())
        .collect();
    if terms.is_empty() {
        return false;
    }
    let sentences: Vec<Vec<String>> = sentences(text).map(|s| words(s).collect()).collect();
    if sentences.len() < 3 {
        return false;
    }
    let said: HashSet<String> = material.into_iter().flat_map(words).collect();
    for at in 1..sentences.len() - 1 {
        let Some(opener) = opener_of(&sentences[at]) else {
            continue;
        };
        if opener.iter().all(|word| said.contains(*word)) {
            continue;
        }
        let before = &sentences[..at];
        for after in at + 1..sentences.len() {
            let thoughts: Vec<&str> = sentences[at..after]
                .iter()
                .flatten()
                .skip(opener.len())
                .map(String::as_str)
                .collect();
            if about_the_writing(&thoughts)
                && before.iter().any(|first| {
                    nearly_the_same(first, &sentences[after])
                        && brings_a_term(first, &sentences[after], &terms, &said)
                })
            {
                return true;
            }
        }
    }
    false
}

/// Whether `again`, a sentence written once more after `first`, holds a
/// known term (all of its words) that `first` doesn't and the material
/// (`said`) doesn't either.
fn brings_a_term(
    first: &[String],
    again: &[String],
    terms: &[HashSet<String>],
    said: &HashSet<String>,
) -> bool {
    let holds =
        |words: &[String], term: &HashSet<String>| term.iter().all(|word| words.contains(word));
    terms.iter().any(|term| {
        holds(again, term) && !holds(first, term) && !term.iter().all(|word| said.contains(word))
    })
}

/// The opener's words `sentence` begins with, all of them where several
/// follow each other, or `None`.
fn opener_of(sentence: &[String]) -> Option<Vec<&'static str>> {
    let mut found: Vec<&'static str> = Vec::new();
    'more: loop {
        let rest = &sentence[found.len()..];
        for opener in OPENERS {
            if rest.len() >= opener.len() && rest.iter().zip(opener).all(|(word, o)| word == o) {
                found.extend_from_slice(opener);
                continue 'more;
            }
        }
        break;
    }
    (!found.is_empty()).then_some(found)
}

/// Whether `words` say something of [`ABOUT_THE_WRITING`].
fn about_the_writing(words: &[&str]) -> bool {
    ABOUT_THE_WRITING.iter().any(|sign| {
        words
            .windows(sign.len())
            .any(|run| run.iter().zip(sign.iter()).all(|(word, s)| word == s))
    })
}

/// Whether two sentences' words are nearly the same ([`SAME_SHARE`]).
fn nearly_the_same(first: &[String], second: &[String]) -> bool {
    let first: HashSet<&str> = first.iter().map(String::as_str).collect();
    let second: HashSet<&str> = second.iter().map(String::as_str).collect();
    let larger = first.len().max(second.len());
    if first.len().min(second.len()) < FEWEST_WORDS {
        return false;
    }
    let both = first.intersection(&second).count();
    both as f64 >= SAME_SHARE * larger as f64
}

/// The sentences of `text`: what ends with a mark that ends a sentence,
/// a colon or a line's end, each without the mark.
fn sentences(text: &str) -> impl Iterator<Item = &str> {
    text.split(['.', '!', '?', '…', ':', ';', '\n', '。', '！', '？'])
        .filter(|sentence| sentence.chars().any(char::is_alphanumeric))
}

/// The words of `text` in lower case, an apostrophe inside a word kept
/// ("i'll"), as [`word_of`] reads them.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '’'))
        .map(|word| word.trim_matches(['\'', '’']))
        .filter(|word| !word.is_empty())
        .map(word_of)
}

/// `word` in lower case, its apostrophe straight, and every "hm" with
/// more letters ("hmm", "hmmm", "hhm") as "hmm".
fn word_of(word: &str) -> String {
    let word = word.to_lowercase().replace('’', "'");
    let hums = word.starts_with('h')
        && word.ends_with('m')
        && word.trim_start_matches('h').chars().all(|c| c == 'm');
    if hums {
        "hmm".to_string()
    } else {
        word
    }
}
