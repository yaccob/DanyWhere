//! The persons the pieces of context name, asked where a first name was
//! heard as its beginning and an initial ("Anna B. Vosnyak"): such a first
//! name carries a whole name of the context only where one person there fits
//! it, since a wrong person weighs heavier than one not recognized. Beside
//! "Annabel Wozniak", "Anna Barbara Wozniak" fits it as well, and so does
//! "Franz Zwettnik" beside "Franziska Zwettnik" for "Franz I. Swetnick";
//! then the surname goes alone.
//!
//! A person fits whose surname is near the one heard and whose first name
//! is
//!
//! - the one heard, or near it, alone ("Franz") or before another one that
//!   begins with the initial ("Anna Barbara", "Anna B."); not before one
//!   with another letter only ("Anna Maria");
//! - or one that begins as heard, with the initial as its next letter
//!   ("Annabel", "Annabella").
//!
//! The pieces are read apart from their names ([`super::names_in`]), since
//! how a person is written may be no name that goes: an initial's dot parts
//! a name there ("Anna B. Wozniak"), a surname may belong to several first
//! names ("Franz und Franziska Zwettnik", "Franz, Karl und Franziska
//! Zwettnik") and may stand first ("Zwettnik, Franz", "Familie Zwettnik:
//! Franz, Karl"). A title or a form of address ([`TITLES`]) is no word of a
//! name, and its dot ends no sentence. A first name before a comma or a
//! small word of at most [`LONGEST_LINK`] letters, whichever it is, shares
//! the next surname, unless a whole other name stands between. Where two
//! words before it may be a first and a second name or somebody else's whole
//! name ("Anna Berger und Annabel Wozniak"), they count as the former: too
//! many persons cost a first name, too few bring a wrong one.
//!
//! They are read once and only where such a first name was heard, all words
//! the names are taken from, also where the comparisons run out before
//! every name was looked at. What is counted is each different word looked
//! at for each such first name heard.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

use super::{
    begins_with_initial, ends_a_sentence, is_initial, looks_like_a_name, near_surname,
    surname_forms, word_distance, word_texts, Spoken, LONGEST_RUN, LONGEST_WORD,
};
use crate::transcript_text::letters::{self, Fold};

/// How many letters a small word has at most to stand between first names
/// that share a surname ("und", "and", "y", "og").
const LONGEST_LINK: usize = 3;

/// The titles and forms of address before a name, as they are written: an
/// abbreviation with its dot, the field of a degree in small letters
/// ("Phil" is a first name).
const TITLES: &[&str] = &[
    "Dr.",
    "Prof.",
    "Mag.",
    "Ing.",
    "Dipl.-Ing.",
    "med.",
    "phil.",
    "jur.",
    "iur.",
    "rer.",
    "nat.",
    "techn.",
    "Herr",
    "Herrn",
    "Hr.",
    "Frau",
    "Fr.",
    "Familie",
    "Fam.",
    "Mr.",
    "Mr",
    "Mrs.",
    "Mrs",
    "Ms.",
    "Ms",
    "Miss",
    "Mme",
    "Madame",
    "Monsieur",
    "Sr.",
    "Sra.",
    "Signor",
    "Signora",
    "Pan",
    "Pani",
];

/// A first name heard as its beginning and an initial, with the word after
/// them, each by its key.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct HeardPerson {
    pub(super) first: String,
    pub(super) initial: String,
    pub(super) surname: String,
}

/// Words with a capital letter next to each other, by their places in
/// [`Written::words`].
type Group = Vec<usize>;

/// The pieces' words with a capital letter that stand by others.
struct Written {
    /// Each different word once: its key and how it is compared.
    words: Vec<(String, Spoken)>,
    /// The groups that stand in one sentence, parted by no more than a
    /// comma, a sign or a small word; an empty one stands for a colon.
    chains: Vec<Vec<Group>>,
}

/// How a word of the pieces is the first name heard.
#[derive(Clone, Copy, PartialEq)]
enum Fits {
    No,
    /// As the word heard before the initial.
    Whole,
    /// It begins with that word and the initial.
    Longer,
}

/// The persons of the pieces, see the module's comment.
pub(super) struct Persons<'a> {
    pieces: &'a [&'a str],
    most_words: usize,
    written: OnceCell<Written>,
    /// The first names that fit, for each person heard.
    fitting: RefCell<HashMap<HeardPerson, HashSet<String>>>,
}

impl<'a> Persons<'a> {
    /// The persons in the first `most_words` words of each of `pieces`;
    /// nothing is read yet.
    pub(super) fn of(pieces: &'a [&'a str], most_words: usize) -> Self {
        Persons {
            pieces,
            most_words,
            written: OnceCell::new(),
            fitting: RefCell::new(HashMap::new()),
        }
    }

    /// Whether no person but those with the first name `first` (its key)
    /// fits `heard`; each word looked at counted in `comparisons`.
    pub(super) fn only(&self, first: &str, heard: &HeardPerson, comparisons: &mut usize) -> bool {
        let mut fitting = self.fitting.borrow_mut();
        fitting
            .entry(heard.clone())
            .or_insert_with(|| {
                let written = self
                    .written
                    .get_or_init(|| Written::of(self.pieces, self.most_words));
                *comparisons += written.words.len();
                written.fitting(heard)
            })
            .iter()
            .all(|other| other == first)
    }
}

impl Written {
    fn of(pieces: &[&str], most_words: usize) -> Self {
        let mut written = Written {
            words: Vec::new(),
            chains: Vec::new(),
        };
        let mut places: HashMap<String, usize> = HashMap::new();
        for piece in pieces {
            let mut left = most_words;
            for line in piece.lines() {
                if left == 0 {
                    break;
                }
                let mut chain: Vec<Vec<String>> = Vec::new();
                // Whether the next word begins a group.
                let mut parted = true;
                for token in line
                    .split_whitespace()
                    .take(left)
                    .inspect(|_| left -= 1)
                    // A table's line ("Franz,Zwettnik,0123").
                    .flat_map(|token| token.split_inclusive(','))
                {
                    if TITLES.contains(&token.trim_start_matches(|c: char| !c.is_alphanumeric())) {
                        parted |= token.starts_with(|c: char| !c.is_alphanumeric());
                        continue;
                    }
                    let word = token.trim_matches(|c: char| !c.is_alphanumeric());
                    if looks_like_a_name(word) && word.chars().nth(LONGEST_WORD).is_none() {
                        parted |= token.starts_with(|c: char| !c.is_alphanumeric());
                        for key in
                            word_texts(word).filter_map(|part| letters::key(part, Fold::Plain))
                        {
                            match chain.last_mut() {
                                Some(group) if !parted => group.push(key),
                                _ => chain.push(vec![key]),
                            }
                            parted = false;
                        }
                    } else {
                        // Of the words that are no name only a small one, or
                        // a sign alone, links.
                        parted = true;
                        if !word.chars().all(char::is_alphabetic)
                            || word.chars().nth(LONGEST_LINK).is_some()
                        {
                            written.keep(std::mem::take(&mut chain), &mut places);
                        }
                    }
                    if !is_initial(token) {
                        parted |= token.ends_with(|c: char| !c.is_alphanumeric());
                        if token.ends_with(':') {
                            chain.push(Vec::new());
                        } else if ends_a_sentence(token) {
                            written.keep(std::mem::take(&mut chain), &mut places);
                        }
                    }
                }
                written.keep(chain, &mut places);
            }
        }
        written
    }

    /// Keeps `chain`, the keys of its words, with each word's place in
    /// `places`; not one of a single word, which names no person with a
    /// surname. Most nouns of a long text stand alone, and what a word costs
    /// is its sound.
    fn keep(&mut self, chain: Vec<Vec<String>>, places: &mut HashMap<String, usize>) {
        if chain.iter().map(Vec::len).sum::<usize>() < 2 {
            return;
        }
        let words = &mut self.words;
        let mut place = |key: String| {
            *places.entry(key).or_insert_with_key(|key| {
                words.push((key.clone(), Spoken::of(key)));
                words.len() - 1
            })
        };
        self.chains.push(
            chain
                .into_iter()
                .map(|group| group.into_iter().map(&mut place).collect())
                .collect(),
        );
    }

    /// The first names, by their keys, of the persons that fit `heard`.
    fn fitting(&self, heard: &HeardPerson) -> HashSet<String> {
        let first = Spoken::of(&heard.first);
        let fits: Vec<Fits> = self
            .words
            .iter()
            .map(|(key, spoken)| {
                if word_distance(spoken, &first).is_some() {
                    Fits::Whole
                } else if begins_with_initial(key, &heard.first, &heard.initial) {
                    Fits::Longer
                } else {
                    Fits::No
                }
            })
            .collect();
        let forms = surname_forms(&heard.surname);
        let mut found: HashSet<usize> = HashSet::new();
        for chain in &self.chains {
            if chain.iter().flatten().all(|word| fits[*word] == Fits::No) {
                continue;
            }
            // The first names of the groups before that have no surname yet,
            // whether the group before was the surname alone, and whether
            // its colon stands before a list of first names.
            let mut waiting: Vec<usize> = Vec::new();
            let mut after_surname = false;
            let mut in_list = false;
            for group in chain {
                if group.is_empty() {
                    waiting.clear();
                    in_list = after_surname;
                    continue;
                }
                let whole = if group.len() <= LONGEST_RUN {
                    self.first_names(group, &heard.initial, &fits)
                } else {
                    Vec::new()
                };
                if std::mem::replace(&mut after_surname, in_list) {
                    found.extend(&whole);
                }
                let mut has_surname = false;
                for (start, length) in self.surnames(group, &forms) {
                    has_surname = true;
                    let before = &group[start.saturating_sub(LONGEST_RUN)..start];
                    found.extend(self.first_names(before, &heard.initial, &fits));
                    if start == 0 {
                        let after = &group[length..group.len().min(length + LONGEST_RUN)];
                        found.extend(self.first_names(after, &heard.initial, &fits));
                        after_surname = after.is_empty();
                    }
                }
                if has_surname {
                    found.extend(waiting.drain(..));
                } else {
                    if group.len() > 1 {
                        waiting.clear();
                    }
                    waiting.extend(whole);
                }
            }
        }
        found
            .into_iter()
            .map(|word| self.words[word].0.clone())
            .collect()
    }

    /// The words of `names`, the first names of one person, that are the
    /// first name heard.
    fn first_names(&self, names: &[usize], initial: &str, fits: &[Fits]) -> Vec<usize> {
        names
            .iter()
            .enumerate()
            .filter(|(index, word)| {
                let further = &names[index + 1..];
                match fits[**word] {
                    Fits::No => false,
                    Fits::Longer => true,
                    Fits::Whole => {
                        further.is_empty()
                            || further
                                .iter()
                                .any(|word| self.words[*word].0.starts_with(initial))
                    }
                }
            })
            .map(|(_, word)| *word)
            .collect()
    }

    /// Where a surname near the one heard, `forms` of it, stands in `group`:
    /// its first word and how many words, one, or several of which none is
    /// near by itself ("Van Dyk").
    fn surnames(&self, group: &[usize], forms: &[Spoken]) -> Vec<(usize, usize)> {
        let alone: Vec<bool> = group
            .iter()
            .map(|word| near_surname(&self.words[*word].1, forms))
            .collect();
        let mut found = Vec::new();
        for start in 0..group.len() {
            let mut joined = String::new();
            for length in 1..LONGEST_RUN.min(group.len() - start + 1) {
                let last = start + length - 1;
                joined.push_str(&self.words[group[last]].0);
                if alone[last] {
                    if length == 1 {
                        found.push((start, length));
                    }
                    break;
                }
                if length > 1 && near_surname(&Spoken::of(&joined), forms) {
                    found.push((start, length));
                }
            }
        }
        found
    }
}
