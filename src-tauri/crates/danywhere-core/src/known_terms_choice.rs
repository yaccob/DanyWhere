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
//!   coarse fold of their sounds ([`sound`]). The parts of a word joined
//!   by a hyphen, a slash or a dash count as words of their own.
//!
//! The app's own search for similar words (`word_list_candidates`) has no
//! say: it finds terms only remotely alike ("Bildo" for "build"), which the
//! measurement left out.
//!
//! A term in a script that the fold leaves empty (Cyrillic, Greek, Hebrew,
//! Arabic …) or in two scripts ("Яндекс Go") is compared by its letters
//! instead (`transcript_text::letters::key`), with the same distance; one
//! in a script without spaces between words (Chinese, Japanese, Thai …),
//! which can't be compared word by word, always goes along, as every term
//! did before, and so does any term where a text has letters of a script
//! the term has none of, in which it may stand as it was heard
//! ("Дэниуэр" for "DanyWhere", "Kyivstar" for "Київстар"); digits and
//! signs such as "m²", "½" or "1.º" are no script. The rule and its distance were measured with the cases in
//! `llm_request/known_terms_cases.json` and
//! `llm_request/known_terms_cases_unseen.json` (user, 2026-12-16).

use std::collections::HashSet;

use crate::transcript_text::letters::{self, Fold};

mod context;
pub use context::{from_context, set_common_words, CommonWordsSource, COMMON_WORD_LANGUAGES};
#[cfg(any(test, feature = "test-support"))]
pub use context::{from_context_reading, SourceTreeWords};

/// The fold of sounds, in its order: each is replaced everywhere before
/// the next, and doubled letters become one at the end (user, 2026-12-16,
/// as measured).
///
/// What sounds like "ts" or "tsch" is one sound with "z" and "sch": "tsch",
/// "tz", Polish "cz", Slavic "cv", and "c" before e, i and y ("Cecilie" as
/// "Zezilie", "Czeczot" as "Tschetschot", "Cvetkova" as "Zwetkowa"); a
/// name the context names was heard that
/// way and stood just outside the distance without it (user, 2026-12-19).
/// Those are [`ADDED`]; a spelling is compared by both folds, with and
/// without them ([`Folds`]), so the addition takes no term away that the
/// measured fold found ("Ciavan" said with a k, heard as "Kievan").
const SOUNDS: &[(&str, &str)] = &[
    ("ß", "ss"),
    ("tsch", "s"),
    ("sch", "s"),
    ("sh", "s"),
    ("ph", "f"),
    ("th", "t"),
    ("ck", "k"),
    ("tz", "s"),
    ("cz", "s"),
    ("cv", "sv"),
    ("ce", "se"),
    ("ci", "si"),
    ("cy", "si"),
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
    fold(key, Folds::WithAddition)
}

/// The entries of [`SOUNDS`] that came after the measurement (user,
/// 2026-12-19).
const ADDED: &[&str] = &["tsch", "tz", "cz", "cv", "ce", "ci", "cy"];

/// The two folds of sounds: as measured, and with [`ADDED`].
#[derive(Clone, Copy)]
enum Folds {
    AsMeasured,
    WithAddition,
}

/// Both folds, as a spelling is compared by them.
const BOTH: [Folds; 2] = [Folds::AsMeasured, Folds::WithAddition];

/// `key` folded by [`SOUNDS`], with [`ADDED`] where `folds` says so.
fn fold(key: &str, folds: Folds) -> String {
    let mut folded: String = key.chars().filter(char::is_ascii_lowercase).collect();
    for (from, to) in SOUNDS {
        if matches!(folds, Folds::AsMeasured) && ADDED.contains(from) {
            continue;
        }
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

/// A spelling with the count of its letters, in [`BUCKETS`] buckets: two
/// spellings whose counts differ by more than an edit allows are not
/// compared letter by letter ([`Spelling::within`]).
struct Spelling<T> {
    letters: Vec<T>,
    counts: [u16; BUCKETS],
    /// The buckets that hold a letter, one bit each.
    mask: u32,
    /// How many words of a text it stands for; 1 for a term.
    words: usize,
}

/// How many buckets [`Spelling`] counts its letters in.
const BUCKETS: usize = 32;

impl<T: PartialEq + Copy + Into<u32>> Spelling<T> {
    fn new(letters: Vec<T>, words: usize) -> Self {
        let mut counts = [0u16; BUCKETS];
        let mut mask = 0u32;
        for letter in &letters {
            let bucket = (*letter).into() as usize % BUCKETS;
            counts[bucket] = counts[bucket].saturating_add(1);
            mask |= 1 << bucket;
        }
        Spelling {
            letters,
            counts,
            mask,
            words,
        }
    }

    /// Whether the Levenshtein distance of `self` and `other` is at most
    /// `most`. A letter more of a bucket in one takes an edit at least, so
    /// counts further apart than `most` decide without the distance.
    fn within(&self, other: &Self, most: usize) -> bool {
        if self.letters.len().abs_diff(other.letters.len()) > most {
            return false;
        }
        // A bucket only one of the two holds takes an edit at least: the
        // cheapest bound, before the counts.
        let only_here = (self.mask & !other.mask).count_ones() as usize;
        let only_there = (other.mask & !self.mask).count_ones() as usize;
        if only_here.max(only_there) > most {
            return false;
        }
        let (mut more, mut fewer) = (0u32, 0u32);
        for (a, b) in self.counts.iter().zip(&other.counts) {
            more += u32::from(a.saturating_sub(*b));
            fewer += u32::from(b.saturating_sub(*a));
        }
        more.max(fewer) as usize <= most && within(&self.letters, &other.letters, most)
    }

    /// Whether `self` and `other` are at most [`NEAR`] edits per letter of
    /// the longer apart.
    fn near(&self, other: &Self) -> bool {
        let longer = self.letters.len().max(other.letters.len());
        self.within(other, (NEAR * longer as f64).floor() as usize)
    }
}

/// Whether the Levenshtein distance of `a` and `b` is at most `most`,
/// computed only in the band that can still be.
fn within<T: PartialEq + Copy>(a: &[T], b: &[T], most: usize) -> bool {
    if a.len().abs_diff(b.len()) > most {
        return false;
    }
    let beyond = most + 1;
    let mut on_stack = [0usize; 64];
    let mut on_heap = Vec::new();
    let row: &mut [usize] = if b.len() < on_stack.len() {
        &mut on_stack[..=b.len()]
    } else {
        on_heap.resize(b.len() + 1, 0);
        &mut on_heap
    };
    for (j, cell) in row.iter_mut().enumerate() {
        *cell = j.min(beyond);
    }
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

/// The stretches of the texts, each spelling once, by their length.
#[derive(Default)]
struct Stretches {
    /// By sound, as bytes, one list per fold of [`BOTH`].
    sounds: [Vec<Spelling<u8>>; 2],
    /// By letters (`letters::key`).
    letters: Vec<Spelling<char>>,
}

impl Stretches {
    /// Every stretch of one to `longest` words of the texts whose words
    /// have the keys `texts` ([`word_keys`]), never across
    /// two texts nor across a word of a script without spaces; by sound
    /// where `by_sound`, by letters where `by_letters`. A spelling that
    /// stands for several stretches keeps the fewest words.
    fn of(texts: &[Vec<Option<String>>], longest: usize, by_sound: bool, by_letters: bool) -> Self {
        let mut joined_keys: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for keys in texts {
            for start in 0..keys.len() {
                let mut joined = String::new();
                for (offset, key) in keys[start..].iter().take(longest).enumerate() {
                    let Some(key) = key else { break };
                    joined.push_str(key);
                    match joined_keys.get_mut(&joined) {
                        Some(words) => *words = (*words).min(offset + 1),
                        None => {
                            joined_keys.insert(joined.clone(), offset + 1);
                        }
                    }
                }
            }
        }
        let mut stretches = Stretches::default();
        let mut sounds: [std::collections::HashMap<String, usize>; 2] = Default::default();
        for (joined, words) in joined_keys {
            if by_sound {
                for (folds, sounds) in BOTH.iter().zip(sounds.iter_mut()) {
                    let folded = fold(&joined, *folds);
                    if !folded.is_empty() {
                        let least = sounds.entry(folded).or_insert(words);
                        *least = (*least).min(words);
                    }
                }
            }
            if by_letters {
                stretches
                    .letters
                    .push(Spelling::new(joined.chars().collect(), words));
            }
        }
        for (sounds, stretched) in sounds.into_iter().zip(stretches.sounds.iter_mut()) {
            *stretched = sounds
                .into_iter()
                .map(|(folded, words)| Spelling::new(folded.into_bytes(), words))
                .collect();
            stretched.sort_by_key(|spelling| spelling.letters.len());
        }
        stretches
            .letters
            .sort_by_key(|spelling| spelling.letters.len());
        stretches
    }
}

/// Whether one of `stretches` of at most `words` words is near `term`;
/// `stretches` sorted by their length.
fn near_one<T: PartialEq + Copy + Into<u32>>(
    term: &Spelling<T>,
    stretches: &[Spelling<T>],
    words: usize,
) -> bool {
    // A spelling shorter than three quarters of the term's, or longer than
    // four thirds of it, is more than a quarter of the longer apart.
    let length = term.letters.len();
    let shortest = length - length / 4;
    let longest = length * 4 / 3 + 1;
    let from = stretches.partition_point(|spelling| spelling.letters.len() < shortest);
    stretches[from..]
        .iter()
        .take_while(|spelling| spelling.letters.len() <= longest)
        .any(|spelling| spelling.words <= words && term.near(spelling))
}

/// Whether `c` belongs to a script whose words have no key
/// (`letters::key`): one without spaces between words.
fn without_spaces(c: char) -> bool {
    c.is_alphanumeric() && letters::key(c.encode_utf8(&mut [0; 4]), Fold::Plain).is_none()
}

/// A text in lower case with its words: the runs of letters and digits
/// of a script with spaces between words.
struct Lowered {
    text: String,
    words: HashSet<String>,
}

impl Lowered {
    fn of(text: &str) -> Self {
        let text = text.to_lowercase();
        let words = text
            .split(|c: char| !c.is_alphanumeric() || without_spaces(c))
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect();
        Lowered { text, words }
    }

    /// Whether the text holds `term`, in lower case, not as a part of a
    /// longer word. A term that begins with a word holds it whole where it
    /// stands, so a word the text doesn't have decides without a search.
    fn holds(&self, term: &str) -> bool {
        let term = term.trim();
        if term.is_empty() {
            return false;
        }
        let first = term
            .split(|c: char| !c.is_alphanumeric() || without_spaces(c))
            .next()
            .unwrap_or("");
        if !first.is_empty() && !self.words.contains(first) {
            return false;
        }
        let text = self.text.as_str();
        let apart = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() || without_spaces(c));
        text.match_indices(term).any(|(at, _)| {
            apart(text[..at].chars().next_back()) && apart(text[at + term.len()..].chars().next())
        })
    }
}

/// How a term is compared with the texts.
enum Compared {
    /// By its sound, by each fold of [`BOTH`].
    Sound([Spelling<u8>; 2]),
    /// By its letters, where the fold of sounds leaves nothing.
    Letters(Spelling<char>),
    /// Not at all: it goes along.
    Always,
}

/// How `term` is compared: by its sound where its key
/// (`letters::key`) is of Latin letters with one at least, by its letters
/// where it holds another script's ("Яндекс Go") or only digits, and not
/// at all in a script without spaces between words.
fn compared(term: &str) -> Compared {
    match letters::key(term, Fold::Plain) {
        None => Compared::Always,
        Some(key) => {
            let by_sound = BOTH.map(|folds| fold(&key, folds));
            if key.is_ascii() && by_sound.iter().all(|folded| !folded.is_empty()) {
                Compared::Sound(by_sound.map(|folded| Spelling::new(folded.into_bytes(), 1)))
            } else {
                Compared::Letters(Spelling::new(key.chars().collect(), 1))
            }
        }
    }
}

/// Whether `c` joins the parts of one word that also count alone:
/// "Felmora-Rechnung", "Ein/Aus", "Velmora–Bericht".
fn joins_parts(c: char) -> bool {
    matches!(
        c,
        '-' | '/' | '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{2014}'
    )
}

/// The keys of the words of `text` (`letters::key` with `Fold::Plain`),
/// split at white space and where [`joins_parts`]; words of punctuation
/// only are left out, and one of a script that can't be searched is
/// `None`.
fn word_keys(text: &str) -> Vec<Option<String>> {
    text.split(|c: char| c.is_whitespace() || joins_parts(c))
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| letters::key(word, Fold::Plain))
        .collect()
}

/// The scripts of the letters in `text`, each by the first code point of
/// its range ([`script_of`]); digits and signs such as "²" or "½" have
/// none.
fn scripts_of(text: &str) -> HashSet<u32> {
    text.chars()
        .filter(|c| c.is_alphabetic())
        .map(script_of)
        .collect()
}

/// The script of the letter `c`, as the first code point of its range:
/// Latin for everything up to U+02FF (with "º", "ª" and "µ") and Latin's
/// extended ranges; the scripts a name is dictated in by their ranges;
/// any other letter by its block of 256 code points.
fn script_of(c: char) -> u32 {
    const RANGES: &[(u32, u32)] = &[
        (0x0000, 0x02FF),
        (0x1E00, 0x1EFF),
        (0x2C60, 0x2C7F),
        (0xA720, 0xA7FF),
        (0xFF00, 0xFFEF),
        (0x0370, 0x03FF),
        (0x1F00, 0x1FFF),
        (0x0400, 0x052F),
        (0x0530, 0x058F),
        (0x0590, 0x05FF),
        (0x0600, 0x06FF),
        (0x0750, 0x077F),
        (0x0900, 0x097F),
        (0x0E00, 0x0E7F),
        (0x10A0, 0x10FF),
        (0x1100, 0x11FF),
        (0x3040, 0x30FF),
        (0x3130, 0x318F),
        (0x4E00, 0x9FFF),
        (0xAC00, 0xD7AF),
    ];
    let code = c as u32;
    let range = RANGES
        .iter()
        .position(|(from, to)| (*from..=*to).contains(&code));
    match range {
        // Latin's extended ranges and full-width forms are Latin.
        Some(0..=4) => 0,
        // Greek Extended is Greek, Arabic's supplement Arabic.
        Some(6) => 0x0370,
        Some(11) => 0x0600,
        Some(place) => RANGES[place].0,
        None => code & !0xFF,
    }
}

/// How many words `term` has.
fn words_of(term: &str) -> usize {
    term.split(|c: char| c.is_whitespace() || joins_parts(c))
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
    let compared: Vec<Compared> = terms.iter().map(|term| compared(term)).collect();
    let words: Vec<Vec<Option<String>>> = texts.iter().map(|text| word_keys(text)).collect();
    // A text with letters of a script a term has none of, where the term
    // may stand as it was heard ("Дэниуэр" for "DanyWhere", "Kyivstar"
    // for "Київстар"), takes it along, as before the choice.
    let in_texts: HashSet<u32> = texts.iter().flat_map(|text| scripts_of(text)).collect();
    let stretches = Stretches::of(
        &words,
        longest,
        compared.iter().any(|way| matches!(way, Compared::Sound(_))),
        compared
            .iter()
            .any(|way| matches!(way, Compared::Letters(_))),
    );
    let mut goes: Vec<bool> = terms
        .iter()
        .zip(&compared)
        .map(|(term, way)| {
            let words = (words_of(term) + 1).max(LEAST_LONGEST_STRETCH);
            let in_term = scripts_of(term);
            if !in_term.is_empty() && !in_texts.is_subset(&in_term) {
                return true;
            }
            match way {
                Compared::Always => true,
                Compared::Sound(spellings) => spellings
                    .iter()
                    .zip(&stretches.sounds)
                    .any(|(spelling, sounds)| near_one(spelling, sounds, words)),
                Compared::Letters(spelling) => near_one(spelling, &stretches.letters, words),
            }
        })
        .collect();
    let lowered: Vec<Lowered> = texts.iter().map(|text| Lowered::of(text)).collect();
    for (term, goes) in terms.iter().zip(goes.iter_mut()) {
        if !*goes {
            let term = term.to_lowercase();
            *goes = lowered.iter().any(|text| text.holds(&term));
        }
    }
    terms
        .iter()
        .zip(goes)
        .filter(|(_, goes)| *goes)
        .map(|(term, _)| term.clone())
        .collect()
}

#[cfg(test)]
mod tests;
