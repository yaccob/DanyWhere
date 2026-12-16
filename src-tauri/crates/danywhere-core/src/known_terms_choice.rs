//! Which of the word lists' terms a post-processing request carries in its
//! section `known_terms` (`llm_request`, `prompt_frame::append_known_terms`):
//! only those near something in what goes to the model, so that a model
//! never sees an entry that only looks a little like a right name of the
//! text and writes it in that name's place (user, 2026-12-16: "Best Sign",
//! heard rightly, became the entry "BeThLi" in three dictations of four).
//!
//! A term goes along where one of these holds ([`chosen`]):
//!
//! - it stands in a text already, in any case;
//! - a stretch of a text of one word up to the term's words and one more,
//!   and at least up to three words, sounds nearly like it: at most a
//!   quarter of an edit per letter of the longer of the two, after the
//!   coarse fold of their sounds ([`sound`]);
//! - the app's own search for similar words finds it
//!   (`transcript_text::word_list_candidates` at the word list check's
//!   threshold).
//!
//! A term in a script that the fold leaves empty (Cyrillic, Greek, Hebrew,
//! Arabic …) is compared by its letters instead
//! (`transcript_text::letters::key`), with the same distance; one in a
//! script without spaces between words (Chinese, Japanese, Thai …), which
//! can't be compared word by word, always goes along, as every term did
//! before. The rule and its distance were measured with the cases in
//! `llm_request/known_terms_cases.json` and
//! `llm_request/known_terms_cases_unseen.json` (user, 2026-12-16).

use std::collections::HashSet;

use crate::transcript_text::letters::{self, Fold};
use crate::transcript_text::word_list_candidates;
use crate::word_list_check::CANDIDATE_THRESHOLD;

/// The fold of sounds, in its order: each is replaced everywhere before
/// the next, and doubled letters become one at the end (user, 2026-12-16,
/// as measured).
const SOUNDS: &[(&str, &str)] = &[
    ("ß", "ss"),
    ("sch", "s"),
    ("sh", "s"),
    ("ph", "f"),
    ("th", "t"),
    ("ck", "k"),
    ("qu", "kw"),
    ("wh", "w"),
    ("gh", ""),
    ("y", "i"),
    ("v", "f"),
    ("w", "f"),
    ("c", "k"),
    ("z", "s"),
    ("ei", "ai"),
    ("ey", "ai"),
    ("bh", "f"),
    ("h", ""),
    ("d", "t"),
    ("b", "p"),
    ("g", "k"),
];

/// How many edits per letter of the longer of two folded spellings they
/// may be apart and still sound nearly alike.
const NEAR: f64 = 0.25;

/// How many words a stretch of a text compared with a term has at least at
/// its longest.
const LEAST_LONGEST_STRETCH: usize = 3;

/// `key` (a word's letters as `letters::key` gives them: lowercase,
/// without marks, ß as ss) folded by its sound: Latin letters only, through
/// [`SOUNDS`], doubled letters as one. Empty for a word without a Latin
/// letter.
pub fn sound(key: &str) -> String {
    let mut folded: String = key.chars().filter(char::is_ascii_lowercase).collect();
    for (from, to) in SOUNDS {
        if folded.contains(from) {
            folded = folded.replace(from, to);
        }
    }
    let mut out = String::with_capacity(folded.len());
    for c in folded.chars() {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

/// Whether `a` and `b` are at most [`NEAR`] edits per letter of the longer
/// apart (Levenshtein).
fn near<T: PartialEq + Copy>(a: &[T], b: &[T]) -> bool {
    let longer = a.len().max(b.len());
    if longer == 0 {
        return true;
    }
    let most = (NEAR * longer as f64).floor() as usize;
    within(a, b, most)
}

/// Whether the Levenshtein distance of `a` and `b` is at most `most`,
/// computed only in the band that can still be.
fn within<T: PartialEq + Copy>(a: &[T], b: &[T], most: usize) -> bool {
    if a.len().abs_diff(b.len()) > most {
        return false;
    }
    let beyond = most + 1;
    let mut row: Vec<usize> = (0..=b.len()).map(|j| j.min(beyond)).collect();
    for (i, x) in a.iter().enumerate() {
        let from = (i + 1).saturating_sub(most).max(1);
        let to = (i + 1 + most).min(b.len());
        let mut diagonal = row[from - 1];
        row[from - 1] = if from == 1 {
            (i + 1).min(beyond)
        } else {
            beyond
        };
        let mut least = row[from - 1];
        for j in from..=to {
            let above = row[j];
            let cost = usize::from(*x != b[j - 1]);
            let value = (diagonal + cost)
                .min(above + 1)
                .min(row[j - 1] + 1)
                .min(beyond);
            diagonal = above;
            row[j] = value;
            least = least.min(value);
        }
        if to < b.len() {
            row[to + 1] = beyond;
        }
        if least > most {
            return false;
        }
    }
    row[b.len()] <= most
}

/// The stretches of the texts, each spelling once.
#[derive(Default)]
struct Stretches {
    /// By sound ([`sound`]), as bytes, with the stretch's number of words.
    sounds: Vec<(Vec<u8>, usize)>,
    /// By letters (`letters::key`), with the stretch's number of words.
    letters: Vec<(Vec<char>, usize)>,
}

impl Stretches {
    /// Every stretch of one to `longest` words of `texts`, never across
    /// two texts nor across a word of a script without spaces.
    fn of(texts: &[&str], longest: usize) -> Self {
        let mut seen_sounds = HashSet::new();
        let mut seen_letters = HashSet::new();
        let mut stretches = Stretches::default();
        for text in texts {
            let keys: Vec<Option<String>> = text
                .split_whitespace()
                .filter(|word| word.chars().any(char::is_alphanumeric))
                .map(|word| letters::key(word, Fold::Plain))
                .collect();
            for start in 0..keys.len() {
                let mut joined = String::new();
                for (offset, key) in keys[start..].iter().take(longest).enumerate() {
                    let Some(key) = key else { break };
                    joined.push_str(key);
                    let words = offset + 1;
                    let by_sound = sound(&joined);
                    if !by_sound.is_empty() && seen_sounds.insert((by_sound.clone(), words)) {
                        stretches.sounds.push((by_sound.into_bytes(), words));
                    }
                    if seen_letters.insert((joined.clone(), words)) {
                        stretches.letters.push((joined.chars().collect(), words));
                    }
                }
            }
        }
        stretches.sounds.sort_by_key(|(spelling, _)| spelling.len());
        stretches
            .letters
            .sort_by_key(|(spelling, _)| spelling.len());
        stretches
    }
}

/// Whether one of `stretches` of at most `words` words is near `term`;
/// `stretches` sorted by their length.
fn near_one<T: PartialEq + Copy>(term: &[T], stretches: &[(Vec<T>, usize)], words: usize) -> bool {
    // A spelling shorter than three quarters of the term's, or longer than
    // four thirds of it, is more than a quarter of the longer apart.
    let shortest = term.len() - term.len() / 4;
    let longest = term.len() * 4 / 3 + 1;
    let from = stretches.partition_point(|(spelling, _)| spelling.len() < shortest);
    stretches[from..]
        .iter()
        .take_while(|(spelling, _)| spelling.len() <= longest)
        .any(|(spelling, stretch_words)| *stretch_words <= words && near(term, spelling))
}

/// Whether `c` belongs to a script whose words have no key
/// (`letters::key`): one without spaces between words.
fn without_spaces(c: char) -> bool {
    c.is_alphanumeric() && letters::key(c.encode_utf8(&mut [0; 4]), Fold::Plain).is_none()
}

/// Whether `text`, in lower case, holds `term`, in any case, not as a part
/// of a longer word.
fn stands_in(text: &str, term: &str) -> bool {
    let term = term.trim().to_lowercase();
    if term.is_empty() {
        return false;
    }
    let apart = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() || without_spaces(c));
    text.match_indices(&term).any(|(at, _)| {
        apart(text[..at].chars().next_back()) && apart(text[at + term.len()..].chars().next())
    })
}

/// How a term is compared with the texts.
enum Compared {
    /// By its sound ([`sound`]).
    Sound(Vec<u8>),
    /// By its letters, where the fold of sounds leaves nothing.
    Letters(Vec<char>),
    /// Not at all: it goes along.
    Always,
}

fn compared(term: &str) -> Compared {
    match letters::key(term, Fold::Plain) {
        None => Compared::Always,
        Some(key) => {
            let by_sound = sound(&key);
            if by_sound.is_empty() {
                Compared::Letters(key.chars().collect())
            } else {
                Compared::Sound(by_sound.into_bytes())
            }
        }
    }
}

/// How many words `term` has.
fn words_of(term: &str) -> usize {
    term.split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count()
        .max(1)
}

/// The terms of `terms` a request carries whose texts to work on are
/// `texts` (the dictation, the text pieces and the spoken instruction), in
/// their order; see the module's comment. None, where nothing in the texts
/// is near a term: then the request has no section `known_terms` and is
/// what a request without word lists is, byte for byte.
pub fn chosen(terms: &[String], texts: &[&str]) -> Vec<String> {
    let longest = terms
        .iter()
        .map(|term| (words_of(term) + 1).max(LEAST_LONGEST_STRETCH))
        .max()
        .unwrap_or(0);
    let stretches = Stretches::of(texts, longest);
    let mut goes: Vec<bool> = terms
        .iter()
        .map(|term| {
            let words = (words_of(term) + 1).max(LEAST_LONGEST_STRETCH);
            match compared(term) {
                Compared::Always => true,
                Compared::Sound(spelling) => near_one(&spelling, &stretches.sounds, words),
                Compared::Letters(spelling) => near_one(&spelling, &stretches.letters, words),
            }
        })
        .collect();
    let lowered: Vec<String> = texts.iter().map(|text| text.to_lowercase()).collect();
    for (term, goes) in terms.iter().zip(goes.iter_mut()) {
        if !*goes {
            *goes = lowered.iter().any(|text| stands_in(text, term));
        }
    }
    if goes.iter().any(|goes| !goes) {
        let found = found_by_the_search(terms, texts);
        for (term, goes) in terms.iter().zip(goes.iter_mut()) {
            *goes = *goes || found.contains(term);
        }
    }
    terms
        .iter()
        .zip(goes)
        .filter(|(_, goes)| *goes)
        .map(|(term, _)| term.clone())
        .collect()
}

/// The terms `word_list_candidates` finds in `texts` with all of
/// `terms`. It compares every stretch of up to three words with every
/// term, which takes too long for a long list, so it gets only the terms
/// that could be a match of some stretch at all ([`could_match`]): one that
/// can't never is any stretch's best match, so leaving it out changes
/// nothing of what the search finds.
fn found_by_the_search(terms: &[String], texts: &[&str]) -> HashSet<String> {
    let mut found = HashSet::new();
    for text in texts {
        let grams = Grams::of(text);
        let possible: Vec<String> = terms
            .iter()
            .filter(|term| could_match(term, &grams))
            .cloned()
            .collect();
        if possible.is_empty() {
            continue;
        }
        found.extend(
            word_list_candidates(text, &possible, CANDIDATE_THRESHOLD)
                .into_iter()
                .map(|found| found.term),
        );
    }
    found
}

/// The stretches the search compares (`transcript_text::build_ngram`):
/// one to three words, their letters folded and joined, here also across
/// punctuation, which the search doesn't cross; each spelling once.
struct Grams {
    /// By their length in letters.
    by_length: Vec<Vec<char>>,
    /// The Soundex codes of those of ASCII letters only, each with the
    /// lengths of the spellings that have it.
    codes: std::collections::HashMap<[u8; 4], Vec<usize>>,
}

impl Grams {
    fn of(text: &str) -> Self {
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut seen = HashSet::new();
        let mut grams = Grams {
            by_length: Vec::new(),
            codes: std::collections::HashMap::new(),
        };
        for start in 0..words.len() {
            let mut joined = String::new();
            for word in words[start..].iter().take(3) {
                if word.chars().any(char::is_alphanumeric) {
                    let Some(key) = letters::key(word, Fold::Plain) else {
                        break;
                    };
                    joined.push_str(&key);
                }
                if joined.is_empty() || !seen.insert(joined.clone()) {
                    continue;
                }
                let spelling: Vec<char> = joined.chars().collect();
                if let Some(code) = soundex_code(&joined) {
                    grams.codes.entry(code).or_default().push(spelling.len());
                }
                grams.by_length.push(spelling);
            }
        }
        grams.by_length.sort_by_key(Vec::len);
        grams
    }
}

/// The share of letters a stretch and a term may differ in and still be
/// a match of the search without the boost for their sound
/// (`word_list_check::CANDIDATE_THRESHOLD`).
const SEARCH_SHARE: f64 = CANDIDATE_THRESHOLD;

/// Whether the lengths `a` and `b` pass the search's first test
/// (`transcript_text::find_best_match`): at most a quarter of the longer
/// apart, and at least two letters.
fn lengths_pass(a: usize, b: usize) -> bool {
    a.abs_diff(b) as f64 <= (a.max(b) as f64 * 0.25).max(2.0)
}

/// Whether `term` could be a match of one of `grams` for the search: a
/// key of it (`letters::keys`, and with "and" for "&", as the search makes
/// them) passes the lengths' test with a stretch and either has its
/// Soundex code or is less than [`SEARCH_SHARE`] of the longer apart. The
/// search asks more of a match than this, never less.
fn could_match(term: &str, grams: &Grams) -> bool {
    let mut keys = letters::keys(term);
    if term.contains('&') {
        keys.extend(letters::keys(&term.replace('&', " and ")));
    }
    keys.iter().any(|key| {
        let key: Vec<char> = key.chars().collect();
        let text: String = key.iter().collect();
        let by_code = soundex_code(&text).is_some_and(|code| {
            grams.codes.get(&code).is_some_and(|lengths| {
                lengths
                    .iter()
                    .any(|length| lengths_pass(*length, key.len()))
            })
        });
        by_code
            || grams.by_length.iter().any(|gram| {
                lengths_pass(gram.len(), key.len()) && {
                    let most = (SEARCH_SHARE * gram.len().max(key.len()) as f64).floor() as usize;
                    within(&key, gram, most)
                }
            })
    })
}

/// The Soundex code `natural::phonetics::soundex` compares, for a key of
/// ASCII letters only (as the search boosts only such pairs), else `None`.
fn soundex_code(key: &str) -> Option<[u8; 4]> {
    let bytes = key.as_bytes();
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_alphabetic) {
        return None;
    }
    let digit = |c: u8| match c {
        b'b' | b'f' | b'p' | b'v' => b'1',
        b'c' | b'g' | b'j' | b'k' | b'q' | b's' | b'x' | b'z' => b'2',
        b'd' | b't' => b'3',
        b'l' => b'4',
        b'm' | b'n' => b'5',
        b'r' => b'6',
        b'h' | b'w' => b'9',
        _ => b'0',
    };
    let mut coded: Vec<u8> = std::iter::once(bytes[0])
        .chain(bytes[1..].iter().map(|c| digit(*c)))
        .filter(|c| *c != b'9')
        .collect();
    coded.dedup();
    coded.retain(|c| *c != b'0');
    let mut code = [b'0'; 4];
    for (place, c) in code.iter_mut().zip(coded) {
        *place = c;
    }
    Some(code)
}

#[cfg(test)]
mod tests;
