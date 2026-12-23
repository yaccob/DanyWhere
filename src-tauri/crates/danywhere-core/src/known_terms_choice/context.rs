//! The names of the collected context that a post-processing request
//! carries as known terms, beside the word lists' (user, 2026-12-19): a
//! piece of context may hold a name the speech model misheard in the
//! dictation, and a rule that told the model to take such names from the
//! context had it take them in 0 of 20 tries of a real case, while it
//! replaced names heard rightly with a similar one of the context in half
//! of the tries. So the app compares them itself, by the word lists' sound
//! ([`super::fold`]), and only a name near what was heard goes, as a known
//! term; the rest of the context stays context. Near is [`NEAR`], 0.30
//! edits per letter, where a word list's term is 0.25 (`super::NEAR`):
//! measured against our server (user, 2026-12-19), 0.30 brought the case
//! the card was made for in 16 of 20 tries.
//!
//! The context wins (the user, 2026-12-19): a name of the pieces near what
//! was heard goes in the pieces' spelling, first name and surname, however
//! common the name or the word heard in its place is ("Heline Zlabinger"
//! for a heard "Helene Slabinger", "Lechnar" for "Lechner", "Brandt" for
//! "Brand"). Nothing heard is held to a list. The price: a name heard
//! rightly beside a similar one of the pieces gets that one too ("Pichler"
//! for a heard "Bichler", "Lentz" for "Lenz").
//!
//! A name is a word of a piece that begins with a capital letter or has
//! one after a small one ("DanyWhere"), and every run of such words up to
//! [`LONGEST_RUN`] words not parted by a sign ("Ludmila Cvetkova"); never a
//! word right after an article of German ([`ARTICLES`]: "Im März", "die
//! Lieferung"). The first word of a sentence counts too ("Zlabinger hat
//! angerufen."), but a heard word that differs from it only in its last
//! letters is it in another form ([`another_ending`]: "fakturę" for
//! "Faktura", "huomena" for "Huomenna"), since its capital letter may be
//! the sentence's. A sentence starts at a line's start, after a mark that
//! ends one in any script DanyWhere offers ([`ends_a_sentence`]) and after
//! a list's mark. A name goes along where ([`from_context`]):
//!
//! - its words stand, one after the other, in what was heard (the spoken
//!   parts and the spoken instruction, never a selected text), each word
//!   by itself as written or near by sound, and one of them at least only
//!   near: a first name heard rightly carries no surname that is not near
//!   by itself ("Ivo Brannik" isn't sent for "Ivo Brantl"). A name of
//!   several words heard as one word counts too ("Van Dyk" as "Vandyk"),
//!   and so does one word heard as several ("Velmora" as "well Mora",
//!   "Ottokar" as "Otto Kar"), never over the end of a sentence nor with a
//!   word of one letter among them ("Jan a" is no "Jana", "Mark U." no
//!   "Markus"), and not where a heard word at its edge is near by itself
//!   ("Vozniak that" is "Vozniak");
//! - or, where none of its words was heard as written, a name of several
//!   words heard as a whole near it, the distance held for the whole name:
//!   a first name heard as another first name carries the misheard surname
//!   beside it ("Kristof Wrzesniowski" for "Christoph Reschnewsky", whose
//!   surname alone is a third of an edit per letter off). Not for a name
//!   with a common word, nor across the end of a sentence, nor where the
//!   first heard word of that place isn't the name's first word, near
//!   ("Brief an O'Conel" is no "Siobhán O'Connell"), or the first two
//!   aren't it heard as two, together near it ("Hans Jörg Slabinger",
//!   "Otto Kar Slabinger", "Otto Karl Slabinger" and "Otto K. Slabinger"
//!   are "Hansjörg Zlabinger" and "Ottokar Zlabinger"; an initial counts
//!   only as the first name's next letter before a word near the surname by
//!   itself, so another letter, a middle initial and another surname, "Otto
//!   B. Slabinger", "Johan K. Slabinger" for "Johann Zlabinger" and "Elisa
//!   B. Müller" for "Elisabeth Huber", make no first name, and where a second
//!   person of the pieces fits it too, "Anna Barbara Wozniak" beside "Annabel
//!   Wozniak" for "Anna B. Vosnyak", the surname goes alone, [`persons`]).
//!   One heard word stands for a whole name only where it is near none of its
//!   words by itself ("Slabinger" brings "Zlabinger", never "Jens
//!   Zlabinger"). What was heard in the place of the name's end has to sound
//!   somewhat like it, so a surname written first and said alone brings no
//!   first name with the word that follows it ("Swetnick geschrieben" is
//!   "Zwettnik", never "Zwettnik Gabriele"; [`end_of_name`]). Each heard word
//!   may stand there without one of [`NAME_ENDINGS`] as well ("Jakob
//!   Reschnewskys" as "Jakob Reschnewsky");
//! - the word of the name that is only near is no common word of the
//!   pieces ("Vertrag" never goes for "Vortrag", "Morgen" never for
//!   "Morgan"), by the most common [`COMMON_RANK`] words of each list;
//! - not every word of it was heard as written somewhere: then nothing is
//!   misheard. As written is the same spelling by the letters' keys
//!   ("Schmid" is not "Schmidt" as written, and so is near); a common
//!   word counts as written in another form of it too, the same stem with
//!   one of [`ENDINGS`] ("Rechnungen" for "Rechnung"); any word with one
//!   of [`NAME_ENDINGS`] after it ("Quartalsberichts", "Wozniakiem"; never
//!   an ending a name ends with as often, "Mathiu" is no "Mathi" with an
//!   ending and goes for "Mathieu"); a compound whose last word is a
//!   common one in another form of that word ("Lieferantenrechnung" and
//!   "Lieferantenrechnungen", [`is_compound`]); and a word in Cyrillic in
//!   another case ("Ивановым" and "иванова", [`CYRILLIC_ENDINGS`]);
//! - the word lists don't send it already, nor the pieces another way of
//!   writing it, compared by the letters' keys ("Cvetková" and
//!   "Cvetkova", "İzmir" and "Izmir" are one name).
//!
//! A foreign name written the German or the English way goes by its sound
//! ("Schimanski" or "Shimanski" for "Szymański", "Shevchenko" for
//! "Ševčenko", "Zwetkow" for "Cvetkov").
//!
//! Of two names that both go where one holds the other, the longer goes,
//! unless what it has more are common words only: "Ludmila Cvetkova" goes
//! rather than "Cvetkova", "Cecilie" rather than "Hallo Cecilie" and
//! "Cvetkova" rather than "Frau Cvetkova".
//!
//! A word near one by sound is held to more than a word list's term
//! ([`word_distance`]): a word whose sound has fewer than [`SHORT`]
//! letters must sound the same ("Haus" is not "aus"), and an "h" at the
//! start counts ("Herr" is not "er", "Hallo" not "also").
//!
//! All names of all pieces are looked at, and the [`MOST_NAMES`] nearest
//! go, a name that sounds the same before one that is only near; within a
//! limit of work: a word of more than [`LONGEST_WORD`] characters is no
//! name and isn't looked into; at most [`MOST_PIECE_WORDS`] words of the pieces and
//! [`MOST_HEARD_WORDS`] of what was heard are read, each piece and each
//! heard text its share, and once [`MOST_COMPARISONS`] comparisons are
//! made no further name is looked at, what making what was heard, each
//! word of the pieces and each name takes counted among them
//! ([`SPAN_COST`], [`WORD_COST`], [`NAME_COST`]); the pieces' names are
//! made and looked at in turn, one of each piece after the other, so a
//! long first piece doesn't take all of it. Where nothing was heard, or no
//! piece has a word that looks like a name, the list is not read
//! ([`from_context_with_work`]), so a dictation with the word lists' terms
//! and no pieces costs nothing here.
//!
//! The common words are the lists of FrequencyWords (Hermit Dave,
//! <https://github.com/hermitdave/FrequencyWords>, commit 525f9b5, the
//! lists of 2018 made from OpenSubtitles), licensed CC BY-SA 4.0: the
//! 5 000 most frequent words of German and English and the 3 000 most
//! frequent of 18 other languages DanyWhere offers. They are files of their
//! own beside the program, never compiled into it (the user, 2026-12-19,
//! question 554): `src-tauri/resources/common-words/` (its README says how
//! they were made), which every package carries as a resource. The program
//! hands over who reads them, once at its start ([`set_common_words`], a
//! [`CommonWordsSource`]; the app and `danywhere-server` hand over
//! `danywhere-storage`'s reader of the folder their package put them in),
//! since this crate reads no file. The languages are the lists the folder
//! holds, so a list goes, or comes, as a file alone; one that can't be read
//! leaves its language without one, as Finnish has none, said in the log
//! once; where no list at all can be read (a folder that isn't there, a
//! program that hands nothing over) no name of the pieces goes, since
//! every German noun would look like one, said once and looked at again at
//! the next dictation, so a folder that comes later counts without a
//! restart ([`KeptWords`]); a test build reads the source tree's
//! ([`SourceTreeWords`]). They tell the
//! pieces' ordinary words, which no rule without a list could tell
//! from a name in German, whose nouns have a capital letter ("Vertrag",
//! "Morgen", "Lieferung", "Hallo", "Frau"); a name among them ("Martin",
//! "Thomas", "Anna") stays context. Of what was heard they only say where a
//! word none of them has may be further from the end of a name of several
//! words ([`end_of_name`]). They are read once, at the first choice
//! with a name, into a table of 0.5 MB ([`Words`]).
//!
//! A name in a script without spaces between words (Chinese, Japanese,
//! Thai …) can't be compared word by word and never goes; a script without
//! capital letters (Arabic, Hebrew, Devanagari, Georgian …) has no word
//! that looks like a name, so its names never go either, and stay context.
//! Unlike a word list's term, a name of the context in another script
//! than what was heard doesn't go by that alone, since a long text in
//! another script would bring all of its names. A name misheard far from
//! how it is written isn't found.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use super::{fold, joins_parts, within, BOTH};
use crate::transcript_text::letters::{self, Fold};

mod end_of_name;
mod persons;
use persons::{HeardPerson, Persons};

/// How many words a run of names has at most to go as one name.
const LONGEST_RUN: usize = 4;

/// How many characters a word of the pieces has at most to be a name: a
/// longer one (data without white space, a key, a dump) is no name and is
/// not looked into, which is told before anything of it is made, so its
/// length costs nothing beyond this bound ([`names_in`]).
const LONGEST_WORD: usize = 64;

/// How many letters a stem has at least for another form of a word.
const LEAST_STEM: usize = 3;

/// How many letters the first word of a sentence of the pieces shares at
/// least with a heard word, and in how many last letters of the shorter
/// they differ at most, for the heard word to be it in another form
/// ([`another_ending`]).
const LEAST_START_STEM: usize = 3;
const START_ENDING: usize = 2;

/// The endings that make another form of a common word of the same stem,
/// in German and English, as the letters' keys spell them.
const ENDINGS: &[&str] = &[
    "", "e", "n", "en", "er", "ern", "es", "s", "st", "t", "te", "ten", "et", "ung", "ungen", "d",
    "ed", "ing", "ings", "ies", "y", "ly",
];

/// The endings a name takes in a sentence, as the letters' keys spell
/// them: the genitive of German and English ("Bichlers", "Bichler's") and
/// the cases of Polish, Czech and Slovene that end in more than a vowel
/// ("Vozniakiem", "Wozniakowi", "Szymańskiego"); never an ending that is
/// a name's own end as often ("-a", "-u", "-n", "-en", "-ie", "-ow": "Mathiu" is
/// no "Mathi" with "-u", "Nakamuren" no "Nakamure" with "-n").
const NAME_ENDINGS: &[&str] = &[
    "s", "es", "em", "iem", "owi", "ach", "ami", "om", "ego", "emu", "ym", "im", "ej",
];

/// How many letters a name's stem has at least without one of
/// [`NAME_ENDINGS`].
const LEAST_NAME_STEM: usize = 4;

/// The endings of Russian, Ukrainian and Bulgarian words in their cases,
/// as the letters' keys spell them: two forms of one word in Cyrillic
/// ("Ивановым", "иванова") are one word, as a name's cases are.
const CYRILLIC_ENDINGS: &[&str] = &[
    "а", "я", "у", "ю", "е", "и", "ы", "і", "ї", "о", "ом", "ем", "ём", "ой", "ей", "ою", "ею",
    "ым", "им", "ов", "ев", "ам", "ям", "ами", "ями", "ах", "ях", "ого", "его", "ому", "ему", "ую",
    "юю", "ая", "яя", "ий", "ый", "ые", "ие", "ых", "их", "ыми", "ими",
];

/// How many letters a stem in Cyrillic has at least without one of
/// [`CYRILLIC_ENDINGS`].
const LEAST_CYRILLIC_STEM: usize = 3;

/// How many letters the head of a compound has at least, before a common
/// word of at least [`LEAST_TAIL`] letters ends it ("Lieferanten" before
/// "rechnung"); a shorter tail would make a name a compound ("Schmidt" of
/// "midt", a word of Danish).
const LEAST_HEAD: usize = 3;
const LEAST_TAIL: usize = 5;

/// How many edits per letter of the longer of two spellings a word or a
/// whole name of the context and what was heard may be apart and still be
/// near; more than a word list's term (`super::NEAR`, 0.25) is allowed.
const NEAR: f64 = 0.30;

/// The fewest and the most letters a spelling may have to be at most
/// [`NEAR`] edits per letter of the longer apart from one of `length`
/// letters.
fn near_lengths(length: usize) -> (usize, usize) {
    let shortest = length - (NEAR * length as f64).floor() as usize;
    let mut longest = length;
    while longest + 1 - length <= (NEAR * (longest + 1) as f64).floor() as usize {
        longest += 1;
    }
    (shortest, longest)
}

/// A word whose sound has fewer letters than this is near another only
/// where the two sound the same.
const SHORT: usize = 4;

/// How many heard words one word of a name may stand for at most where it
/// is one of several ("Velmo Ra" for "Velmora"), and where it is the
/// name's only word ("Danny Whe Re" for "DanyWhere").
const MOST_SPLIT: usize = 2;
const MOST_SPLIT_ALONE: usize = 3;

/// How many words of the pieces and of what was heard are read at most,
/// how many names go, and how many comparisons of a word with what was
/// heard one request may take.
const MOST_PIECE_WORDS: usize = 50_000;
const MOST_HEARD_WORDS: usize = 1_500;
const MOST_NAMES: usize = 12;
const MOST_COMPARISONS: usize = 150_000;

/// How much making a span of heard words counts for each of its bytes, in
/// comparisons: it is folded by both folds.
const SPAN_COST: usize = 1;

/// How many of the most frequent words of each list count as common words
/// of the context, which never go as a name by sound.
const COMMON_RANK: usize = 5_000;

/// The languages with a list of common words in the source tree, each in
/// its file `<language>.txt`, one word per line, the most frequent first;
/// see the module's comment. A program reads the languages its folder has
/// ([`CommonWordsSource::languages`]), so a list leaves as a file alone.
pub const COMMON_WORD_LANGUAGES: [&str; 20] = [
    "bg", "ca", "cs", "da", "de", "en", "es", "fr", "hu", "id", "it", "nl", "pl", "pt", "ru", "sl",
    "sv", "tr", "uk", "vi",
];

/// Who reads the lists of common words for this program: the port through
/// which this crate, which reads no file, gets them out of the folder the
/// program's package put them in (`danywhere-storage`'s
/// `common_words::Folder`).
pub trait CommonWordsSource: Send + Sync {
    /// The languages it has a list of; else why it has none, naming its
    /// folder and never more of a path.
    fn languages(&self) -> Result<Vec<String>, String>;

    /// The list of `language` as text; else why it can't be read, naming
    /// its file and never more of a path.
    fn read(&self, language: &str) -> Result<String, String>;
}

/// The source this program handed over ([`set_common_words`]).
static SOURCE: OnceLock<Box<dyn CommonWordsSource>> = OnceLock::new();

/// Hands over who reads the lists of common words, once, at the program's
/// start and before its first post-processing: a value set once and read
/// by every request, as `danywhere_llm::http_route::set_system_exceptions`
/// is, since the choice of names runs deep inside every way a dictation is
/// post-processed (the app's flow, a job on a DanyWhere server), none of
/// which holds the program's folders. A second hand-over, or one after the
/// lists were read, changes nothing and says so in the log.
pub fn set_common_words(source: Box<dyn CommonWordsSource>) {
    let read_before = WORDS.is_read();
    if SOURCE.set(source).is_err() || read_before {
        log::warn!(
            "The common words' source was handed over twice, or after they were read; keeping what was there"
        );
    }
}

/// The lists of the source tree, which a build with tests reads where its
/// program handed nothing over: compiled into test builds only.
#[cfg(any(test, feature = "test-support"))]
pub struct SourceTreeWords;

#[cfg(any(test, feature = "test-support"))]
impl CommonWordsSource for SourceTreeWords {
    fn languages(&self) -> Result<Vec<String>, String> {
        Ok(COMMON_WORD_LANGUAGES.map(str::to_string).to_vec())
    }

    fn read(&self, language: &str) -> Result<String, String> {
        macro_rules! lists {
            ($($language:literal),*) => {
                match language {
                    $($language => Ok(include_str!(concat!(
                        "../../../../resources/common-words/",
                        $language,
                        ".txt"
                    ))
                    .to_string()),)*
                    _ => Err(format!("common-words/{language}.txt: no such list")),
                }
            };
        }
        lists!(
            "bg", "ca", "cs", "da", "de", "en", "es", "fr", "hu", "id", "it", "nl", "pl", "pt",
            "ru", "sl", "sv", "tr", "uk", "vi"
        )
    }
}

/// What a program reads without a source handed over: no list.
#[cfg_attr(any(test, feature = "test-support"), allow(dead_code))]
struct NoSource;

impl CommonWordsSource for NoSource {
    fn languages(&self) -> Result<Vec<String>, String> {
        Err("no folder of common words was handed over".to_string())
    }

    fn read(&self, _language: &str) -> Result<String, String> {
        Err("no folder of common words was handed over".to_string())
    }
}

/// The source to read: the one handed over, else, in a build with tests,
/// the source tree's lists, else none.
fn source() -> &'static dyn CommonWordsSource {
    if let Some(source) = SOURCE.get() {
        return source.as_ref();
    }
    #[cfg(any(test, feature = "test-support"))]
    return &SourceTreeWords;
    #[cfg(not(any(test, feature = "test-support")))]
    return &NoSource;
}

/// The keys (`letters::key`) of the common words (every word of each list,
/// the [`COMMON_RANK`] most frequent), kept as each key's hash
/// ([`hash_of`]), sorted: 8 bytes a word and no text, 0.5 MB for the
/// sixty-four thousand words. Two keys with the same 64-bit hash would be
/// one word; among them that happens with a chance of about one in 10^9.
pub(crate) struct Words {
    table: Vec<u64>,
    /// How many languages' lists were read.
    lists: usize,
}

impl Words {
    /// No list of any language: the choice sends no name of the pieces
    /// then, since without a list every noun of a German piece would look
    /// like one ([`from_context_with_work`]).
    const NONE: Words = Words {
        table: Vec::new(),
        lists: 0,
    };

    /// Whether a list of any language was read.
    fn any(&self) -> bool {
        self.lists > 0
    }

    /// Whether `key` is a common word of a language.
    fn common(&self, key: &str) -> bool {
        self.table.binary_search(&hash_of(key)).is_ok()
    }

    /// The lists `source` has, and a line for the log for each list it
    /// can't read, which leaves that language without one; or, where it
    /// can read none at all (no folder, [`NoSource`], no list readable),
    /// the one line that says why.
    fn read(source: &dyn CommonWordsSource) -> (Self, Vec<String>) {
        let none = |why: &str| {
            let line = format!(
                "No list of common words could be read ({why}): no names of the collected context go along as known terms"
            );
            (Self::NONE, vec![line])
        };
        let languages = match source.languages() {
            Ok(languages) => languages,
            Err(why) => return none(&why),
        };
        let mut lines = Vec::new();
        let mut table: Vec<u64> = Vec::new();
        let mut lists = 0;
        for language in &languages {
            match source.read(language) {
                Ok(list) => {
                    lists += 1;
                    table.extend(
                        list.lines()
                            .take(COMMON_RANK)
                            .filter_map(|word| letters::key(word.trim(), Fold::Plain))
                            .map(|key| hash_of(&key)),
                    );
                }
                Err(why) => lines.push(format!(
                    "The common words of {language} couldn't be read ({why}): that language has no list"
                )),
            }
        }
        if lists == 0 {
            return none(&match lines.first() {
                Some(_) => format!("none of the {} lists in its folder", languages.len()),
                None => "its folder holds none".to_string(),
            });
        }
        table.sort_unstable();
        table.dedup();
        table.shrink_to_fit();
        (Self { table, lists }, lines)
    }
}

/// [`Words::NONE`], to be lent out.
static NO_WORDS: Words = Words::NONE;

/// The lists as a program keeps them: read once where any list could be
/// read, and read again at the next ask where none could, so a folder that
/// comes later (put back, a package repaired) counts without a restart;
/// that no list could be read is said once.
pub(crate) struct KeptWords {
    read: OnceLock<Words>,
    none_told: std::sync::atomic::AtomicBool,
}

impl KeptWords {
    pub(crate) const fn new() -> Self {
        Self {
            read: OnceLock::new(),
            none_told: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Whether lists were read and kept.
    fn is_read(&self) -> bool {
        self.read.get().is_some()
    }

    /// The lists out of `source`: those kept, else read now, and kept
    /// where any could be read; what couldn't be read goes to the log, the
    /// lack of every list once.
    fn get(&self, source: &dyn CommonWordsSource) -> &Words {
        if let Some(words) = self.read.get() {
            return words;
        }
        let (words, lines) = Words::read(source);
        if !words.any() {
            if !self
                .none_told
                .swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                for line in lines {
                    log::warn!("{line}");
                }
            }
            return &NO_WORDS;
        }
        let mut kept_now = false;
        let kept = self.read.get_or_init(|| {
            kept_now = true;
            words
        });
        if kept_now {
            for line in lines {
                log::warn!("{line}");
            }
        }
        kept
    }
}

/// The FNV-1a hash of `key`'s bytes, as [`Words`] knows a key by.
fn hash_of(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
thread_local! {
    /// How often this thread asked [`words`].
    static LISTS_ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How often this thread asked the lists of words.
#[cfg(test)]
fn lists_asked() -> usize {
    LISTS_ASKED.with(std::cell::Cell::get)
}

/// [`Words`] out of the [`source`], the same for every request
/// ([`KeptWords`]).
static WORDS: KeptWords = KeptWords::new();

/// [`WORDS`], read at the first ask, with what couldn't be read in the log.
fn words() -> &'static Words {
    #[cfg(test)]
    LISTS_ASKED.with(|asked| asked.set(asked.get() + 1));
    WORDS.get(source())
}

/// The names of the context `pieces` near what was heard, `heard` (the
/// spoken parts of the dictation and the spoken instruction), the
/// [`MOST_NAMES`] nearest, in the order they first stand in the pieces,
/// each once; none that `already` names (the word lists' terms that go
/// along), compared by their letters' keys. See the module's comment.
pub fn from_context(pieces: &[&str], heard: &[&str], already: &[String]) -> Vec<String> {
    from_context_with_work(pieces, heard, already, &words).0
}

/// [`from_context`] with the lists `source` reads, read afresh for this
/// call and only where it needs them, whatever the program handed over:
/// for the tests of the readers.
#[cfg(any(test, feature = "test-support"))]
pub fn from_context_reading(
    source: &dyn CommonWordsSource,
    pieces: &[&str],
    heard: &[&str],
    already: &[String],
) -> Vec<String> {
    let read = std::cell::OnceCell::new();
    from_context_with_work(pieces, heard, already, &|| {
        read.get_or_init(|| Words::read(source).0)
    })
    .0
}

/// What a choice took: how much work, counted as comparisons
/// ([`MOST_COMPARISONS`]).
struct Work {
    comparisons: usize,
}

/// [`from_context`], with how many comparisons it made.
#[cfg(test)]
fn from_context_counted(
    pieces: &[&str],
    heard: &[&str],
    already: &[String],
) -> (Vec<String>, usize) {
    let (went, work) = from_context_with_work(pieces, heard, already, &words);
    (went, work.comparisons)
}

/// [`from_context`], with what it took. The lists of words and names are
/// read only where a piece has a word that looks like a name and something
/// was heard, so a dictation without pieces, or with the word lists'
/// terms only, never reads them.
fn from_context_with_work<'w>(
    pieces: &[&str],
    heard: &[&str],
    already: &[String],
    words: &dyn Fn() -> &'w Words,
) -> (Vec<String>, Work) {
    let mut work = Work { comparisons: 0 };
    let nothing_heard = heard.iter().all(|text| word_texts(text).next().is_none());
    if nothing_heard {
        return (Vec::new(), work);
    }
    let share = MOST_PIECE_WORDS / pieces.len().max(1);
    let candidates: Vec<Vec<(String, bool)>> =
        pieces.iter().map(|piece| names_in(piece, share)).collect();
    if candidates.iter().all(Vec::is_empty) {
        return (Vec::new(), work);
    }
    // A name counts as beginning a sentence only where it does wherever it
    // stands.
    let within_sentences: HashSet<&str> = candidates
        .iter()
        .flatten()
        .filter(|(_, starts)| !starts)
        .map(|(text, _)| text.as_str())
        .collect();
    let heard = Heard::of(heard, &mut work.comparisons);
    if heard.texts.iter().all(|text| text.keys.is_empty()) {
        return (Vec::new(), work);
    }
    let words = words();
    if !words.any() {
        // Without a list the pieces' ordinary nouns would go as names.
        return (Vec::new(), work);
    }
    let persons = Persons::of(pieces, share);
    let comparisons = &mut work.comparisons;
    let mut seen: HashSet<String> = already.iter().filter_map(|term| name_key(term)).collect();
    // In turn: the first name of each piece, then the second, …; each
    // made only when its turn comes, and what making it takes counted.
    let mut next = vec![0usize; candidates.len()];
    let mut made: PieceWords = HashMap::new();
    let mut near: Vec<(Name, Score)> = Vec::new();
    'turns: loop {
        let mut any = false;
        for (piece, texts) in candidates.iter().enumerate() {
            while let Some((text, _)) = texts.get(next[piece]) {
                if *comparisons >= MOST_COMPARISONS {
                    break 'turns;
                }
                let order = (piece, next[piece]);
                next[piece] += 1;
                *comparisons += text.len() * NAME_COST;
                let Some(parts) = Name::words_of(text, &mut made, words, comparisons) else {
                    continue;
                };
                if !seen.insert(Name::key_of(&parts, &made)) {
                    continue;
                }
                let starts = !within_sentences.contains(text.as_str());
                let Some(name) = Name::of(text.clone(), starts, &parts, &made, order) else {
                    continue;
                };
                any = true;
                if name.may_be_misheard(&heard, comparisons) {
                    if let Some(score) = heard.misheard(&name, &persons, words, comparisons) {
                        near.push((name, score));
                    }
                }
                break;
            }
        }
        if !any {
            break;
        }
    }
    let kept: Vec<&(Name, Score)> = near
        .iter()
        .filter(|(name, _)| {
            !near
                .iter()
                .any(|(other, _)| other.order != name.order && gives_way(name, other))
        })
        .collect();
    let mut nearest = kept;
    nearest.sort_by(|(a, score_a), (b, score_b)| {
        score_a.cmp_by_nearness(score_b).then(a.order.cmp(&b.order))
    });
    nearest.truncate(MOST_NAMES);
    nearest.sort_by_key(|(name, _)| name.order);
    let went = nearest
        .into_iter()
        .map(|(name, _)| name.text.clone())
        .collect();
    (went, work)
}

/// Whether `name` gives way to `other`, both near: where one holds the
/// other, the longer, unless what it has more are common words only.
fn gives_way(name: &Name, other: &Name) -> bool {
    let name_is_shorter = name.keys.len() < other.keys.len();
    let (shorter, longer) = match name.keys.len().cmp(&other.keys.len()) {
        std::cmp::Ordering::Less => (name, other),
        std::cmp::Ordering::Greater => (other, name),
        std::cmp::Ordering::Equal => return false,
    };
    let Some(at) = place_of_run(&longer.keys, &shorter.keys) else {
        return false;
    };
    let shorter_goes = (0..longer.keys.len())
        .filter(|index| !(at..at + shorter.keys.len()).contains(index))
        .all(|index| longer.common[index]);
    name_is_shorter != shorter_goes
}

/// How near a name was heard: the edits of its words that are only near,
/// and the letters of the longer of each pair, summed.
#[derive(Clone, Copy)]
struct Score {
    edits: usize,
    letters: usize,
}

impl Score {
    /// The nearer first: fewer edits per letter.
    fn cmp_by_nearness(&self, other: &Self) -> std::cmp::Ordering {
        (self.edits * other.letters.max(1)).cmp(&(other.edits * self.letters.max(1)))
    }

    fn plus(self, edits: usize, letters: usize) -> Self {
        Score {
            edits: self.edits + edits,
            letters: self.letters + letters,
        }
    }

    fn nearer(a: Option<Self>, b: Self) -> Self {
        match a {
            Some(a) if a.cmp_by_nearness(&b).is_le() => a,
            _ => b,
        }
    }
}

/// A name of the pieces with its words.
struct Name {
    text: String,
    /// Where it stands among the names of the pieces: the piece, and its
    /// place among that piece's names.
    order: (usize, usize),
    /// Each word's key (`letters::key`).
    keys: Vec<String>,
    /// Each word as it is compared.
    words: Vec<Spoken>,
    /// Whether each word is a common word ([`COMMON_RANK`]).
    common: Vec<bool>,
    /// Whether each word is a compound ([`is_compound`]).
    compound: Vec<bool>,
    /// Whether its first word begins a sentence wherever it stands in the
    /// pieces ([`another_ending`]).
    starts: bool,
    /// Its words joined, as compared with one heard word, for a name of
    /// several words.
    whole: Option<Spoken>,
}

/// A word of the pieces as its names compare it, made once per word.
struct PieceWord {
    key: String,
    spoken: Spoken,
    common: bool,
    compound: bool,
}

impl PieceWord {
    /// `word`; none for a word of a script that can't be searched.
    fn of(word: &str, words: &Words) -> Option<Self> {
        let key = letters::key(word, Fold::Plain)?;
        Some(PieceWord {
            spoken: Spoken::of(&key),
            common: words.common(&key),
            compound: is_compound(&key, words),
            key,
        })
    }
}

/// How much making a word of the pieces counts for each of its bytes, in
/// comparisons ([`MOST_COMPARISONS`]): it looks each of its tails up as a
/// compound's and spells it in each language's way.
const WORD_COST: usize = 8;

/// How much making a name of its words counts for each of its bytes, in
/// comparisons: it is looked up among the names made, folded as a whole and
/// its words' facts copied.
const NAME_COST: usize = 8;

/// The words of the pieces made so far, by their text.
type PieceWords<'a> = HashMap<&'a str, Option<PieceWord>>;

impl Name {
    /// `text` as a name, made of its words ([`PieceWord`], each made once
    /// in `made`, what that takes counted in `comparisons`); none where a
    /// word is of a script that can't be compared word by word.
    fn words_of<'a>(
        text: &'a str,
        made: &mut PieceWords<'a>,
        words: &Words,
        comparisons: &mut usize,
    ) -> Option<Vec<&'a str>> {
        let parts: Vec<&str> = word_texts(text).collect();
        if parts.is_empty() {
            return None;
        }
        for part in &parts {
            if !made.contains_key(part) {
                *comparisons += part.len() * WORD_COST;
                made.insert(part, PieceWord::of(part, words));
            }
            made[part].as_ref()?;
        }
        Some(parts)
    }

    /// The key a name is known by from its words ([`Self::words_of`]):
    /// their keys, apart, as [`name_key`] gives it.
    fn key_of(parts: &[&str], made: &PieceWords) -> String {
        parts
            .iter()
            .filter_map(|part| made[part].as_ref().map(|word| word.key.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The name of `parts` ([`Self::words_of`]); none where every word is a
    /// common one.
    fn of(
        text: String,
        starts: bool,
        parts: &[&str],
        made: &PieceWords,
        order: (usize, usize),
    ) -> Option<Self> {
        let made: Vec<&PieceWord> = parts
            .iter()
            .map(|part| made[part].as_ref())
            .collect::<Option<_>>()?;
        if made.iter().all(|word| word.common) {
            return None;
        }
        let keys: Vec<String> = made.iter().map(|word| word.key.clone()).collect();
        Some(Name {
            whole: (keys.len() > 1).then(|| Spoken::of(&keys.concat())),
            compound: made.iter().map(|word| word.compound).collect(),
            starts,
            words: made.iter().map(|word| word.spoken.clone()).collect(),
            common: made.iter().map(|word| word.common).collect(),
            text,
            order,
            keys,
        })
    }

    /// Whether a word of it that may be near (no common word) wasn't heard
    /// as written, nor in another form of it ([`heard_in_another_form`]);
    /// else nothing of it is misheard.
    fn may_be_misheard(&self, heard: &Heard, comparisons: &mut usize) -> bool {
        (0..self.keys.len()).any(|index| {
            let key = &self.keys[index];
            !self.common[index]
                && !heard.at.contains_key(key)
                && !heard.in_another_form(
                    key,
                    self.compound[index],
                    index == 0 && self.starts,
                    comparisons,
                )
        })
    }
}

/// A word, or words joined, as compared by sound: by each fold of
/// [`BOTH`], with an "h" at its start kept; by its letters where the folds
/// leave nothing (another script).
#[derive(Clone)]
struct Spoken {
    sounds: Option<[Vec<u8>; 2]>,
    letters: Vec<char>,
}

impl Spoken {
    fn of(key: &str) -> Self {
        let sounds = key.is_ascii().then(|| {
            BOTH.map(|folds| {
                let mut folded = String::new();
                let rest = match key.strip_prefix('h') {
                    Some(rest) => {
                        folded.push('h');
                        rest
                    }
                    None => key,
                };
                folded.push_str(&fold(rest, folds));
                folded.into_bytes()
            })
        });
        let sounds = sounds.filter(|sounds| sounds.iter().all(|folded| !folded.is_empty()));
        Spoken {
            sounds,
            letters: key.chars().collect(),
        }
    }

    /// The length it is compared by in the way `way`: 0 and 1 the folds,
    /// 2 the letters; none where it isn't compared that way.
    fn length(&self, way: usize) -> Option<usize> {
        match (&self.sounds, way) {
            (Some(sounds), 0 | 1) => Some(sounds[way].len()),
            (None, 2) => Some(self.letters.len()),
            _ => None,
        }
    }
}

/// How near `a` and `b` sound, as a word of a name of the context must:
/// the fewest edits per letter by one of the folds, or by their letters
/// where neither has a sound, with the longer one's letters; none where
/// they are further apart than [`NEAR`] allows, or not the same where the
/// shorter has fewer than [`SHORT`] letters.
fn word_distance(a: &Spoken, b: &Spoken) -> Option<(usize, usize)> {
    match (&a.sounds, &b.sounds) {
        (Some(a), Some(b)) => a
            .iter()
            .zip(b)
            .filter_map(|(a, b)| distance(a, b))
            .min_by(|(e1, l1), (e2, l2)| (e1 * l2).cmp(&(e2 * l1))),
        (None, None) => distance(&a.letters, &b.letters),
        _ => None,
    }
}

/// The edits between `a` and `b` and the letters of the longer, where
/// they are at most [`NEAR`] edits per letter of the longer apart and the
/// same where the shorter has fewer than [`SHORT`] letters.
fn distance<T: PartialEq + Copy>(a: &[T], b: &[T]) -> Option<(usize, usize)> {
    let (shorter, longer) = (a.len().min(b.len()), a.len().max(b.len()));
    if shorter < SHORT {
        return (a == b).then_some((0, longer));
    }
    let most = (NEAR * longer as f64).floor() as usize;
    (0..=most)
        .find(|edits| within(a, b, *edits))
        .map(|edits| (edits, longer))
}

/// One text of what was heard.
struct HeardText {
    /// Each word's key (`letters::key`); none in a script without spaces.
    keys: Vec<Option<String>>,
    /// Whether each word ends a sentence ([`ends_a_sentence`]).
    ends: Vec<bool>,
    /// Whether each word is an initial as written: one capital letter, its
    /// dot or none ("K." and "K").
    initials: Vec<bool>,
    /// Whether each word is written as a name is ([`looks_like_a_name`]).
    capitals: Vec<bool>,
}

/// One spelling of one to [`MOST_SPLIT_ALONE`] heard words joined.
struct Span {
    spoken: Spoken,
    /// Where it stands: the text, its first word and how many words.
    places: Vec<(usize, usize, usize)>,
}

/// What was heard, as the names are compared with it.
struct Heard {
    texts: Vec<HeardText>,
    /// Where each word's key stands: the text and the word.
    at: HashMap<String, Vec<(usize, usize)>>,
    /// Each spelling of heard words joined once.
    spans: Vec<Span>,
    span_of: HashMap<String, usize>,
    /// The spans by their length, for each way of [`Spoken::length`].
    by_length: [Vec<(usize, usize)>; 3],
    /// The heard words' keys by their first [`LEAST_STEM`] letters, each
    /// once, for another form of a word ([`Heard::in_another_form`]).
    by_beginning: HashMap<String, Vec<String>>,
}

/// How a word of a name stands at a place of what was heard.
enum Match {
    AsWritten,
    Near(usize, usize),
}

impl Heard {
    /// What was heard in `texts`, what making it takes counted in
    /// `comparisons`: a letter of each word read and each span made.
    fn of(texts: &[&str], comparisons: &mut usize) -> Self {
        let share = MOST_HEARD_WORDS / texts.len().max(1);
        let texts: Vec<HeardText> = texts
            .iter()
            .map(|text| {
                let raw: Vec<&str> = word_texts(text).take(share).collect();
                *comparisons += raw.iter().map(|word| word.len()).sum::<usize>();
                let keys: Vec<Option<String>> = raw
                    .iter()
                    .map(|word| letters::key(word, Fold::Plain))
                    .collect();
                let ends = raw.iter().map(|word| ends_a_sentence(word)).collect();
                let initials = raw.iter().map(|word| is_initial(word)).collect();
                let capitals = raw.iter().map(|word| looks_like_a_name(word)).collect();
                HeardText {
                    keys,
                    ends,
                    initials,
                    capitals,
                }
            })
            .collect();
        let mut at: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        let mut spans: Vec<Span> = Vec::new();
        let mut span_of: HashMap<String, usize> = HashMap::new();
        for (index, text) in texts.iter().enumerate() {
            for start in 0..text.keys.len() {
                if let Some(key) = &text.keys[start] {
                    at.entry(key.clone()).or_default().push((index, start));
                }
                let mut joined = String::new();
                for (length, key) in text.keys[start..].iter().take(MOST_SPLIT_ALONE).enumerate() {
                    let Some(key) = key else { break };
                    let place = (index, start, length + 1);
                    // Several words also with the last one's ending left
                    // out, as a whole name is compared with them: "Jakob
                    // Reschnewskys" as "Jakob Reschnewsky".
                    let stemmed: Vec<String> = if length > 0 {
                        name_stems(key)
                            .map(|stem| format!("{joined}{stem}"))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    joined.push_str(key);
                    for spelled in std::iter::once(joined.clone()).chain(stemmed) {
                        match span_of.get(&spelled) {
                            Some(span) => spans[*span].places.push(place),
                            None => {
                                *comparisons += spelled.len() * SPAN_COST;
                                span_of.insert(spelled.clone(), spans.len());
                                spans.push(Span {
                                    spoken: Spoken::of(&spelled),
                                    places: vec![place],
                                });
                            }
                        }
                    }
                }
            }
        }
        let mut by_beginning: HashMap<String, Vec<String>> = HashMap::new();
        for key in at.keys() {
            let beginning: String = key.chars().take(LEAST_STEM).collect();
            by_beginning.entry(beginning).or_default().push(key.clone());
        }
        let by_length = [0, 1, 2].map(|way| {
            let mut lengths: Vec<(usize, usize)> = spans
                .iter()
                .enumerate()
                .filter_map(|(span, spelled)| Some((spelled.spoken.length(way)?, span)))
                .collect();
            lengths.sort_unstable();
            lengths
        });
        Heard {
            texts,
            at,
            spans,
            span_of,
            by_length,
            by_beginning,
        }
    }

    /// The heard word `key` as compared by sound, as its span keeps it.
    fn spoken(&self, key: &str) -> Option<&Spoken> {
        self.span_of.get(key).map(|span| &self.spans[*span].spoken)
    }

    /// Whether a heard word is the word `key` of a name in another form
    /// ([`heard_in_another_form`]); each heard word looked at counted.
    /// Where `starts`, the word begins a sentence of the pieces, and a
    /// heard word with another ending ([`another_ending`]) is it too.
    fn in_another_form(
        &self,
        key: &str,
        compound: bool,
        starts: bool,
        comparisons: &mut usize,
    ) -> bool {
        let beginning: String = key.chars().take(LEAST_STEM).collect();
        self.by_beginning.get(&beginning).is_some_and(|heard| {
            heard.iter().any(|heard| {
                *comparisons += 1;
                heard_in_another_form(key, heard, compound)
                    || (starts && another_ending(key, heard))
            })
        })
    }

    /// Whether the first or the last heard word of the place is by itself
    /// near `word`; each comparison counted.
    fn edge_is_near(
        &self,
        word: &Spoken,
        (text, start, length): (usize, usize, usize),
        comparisons: &mut usize,
    ) -> bool {
        let heard = &self.texts[text];
        [start, start + length - 1].into_iter().any(|at| {
            let Some(spoken) = heard.keys[at].as_deref().and_then(|key| self.spoken(key)) else {
                return false;
            };
            *comparisons += 1;
            word_distance(word, spoken).is_some()
        })
    }

    /// Whether the heard words of the place go over the end of a sentence.
    fn across_a_sentence_end(&self, (text, start, length): (usize, usize, usize)) -> bool {
        self.texts[text].ends[start..start + length - 1]
            .iter()
            .any(|ends| *ends)
    }

    /// Whether the only end of a sentence within the place is the dot of an
    /// initial right after its first word ("Otto K. Slabinger"), which most
    /// likely ends none.
    fn only_an_initials_dot(&self, (text, start, length): (usize, usize, usize)) -> bool {
        let heard = &self.texts[text];
        (start..start + length - 1)
            .all(|word| !heard.ends[word] || (word == start + 1 && heard.initials[word]))
    }

    /// The spans whose length is near enough `spoken`'s to be near it, each
    /// once; each counted in `comparisons`.
    fn spans_near(&self, spoken: &Spoken, comparisons: &mut usize) -> Vec<usize> {
        let mut found: Vec<usize> = Vec::new();
        for (way, lengths) in self.by_length.iter().enumerate() {
            let Some(length) = spoken.length(way) else {
                continue;
            };
            let (shortest, longest) = near_lengths(length);
            let from = lengths.partition_point(|(length, _)| *length < shortest);
            for (_, span) in lengths[from..]
                .iter()
                .take_while(|(length, _)| *length <= longest)
            {
                *comparisons += 1;
                found.push(*span);
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// How the word `index` of `name` stands at `place`, a place of heard
    /// words; counted as one comparison, and one more where it is compared
    /// by sound.
    fn word_at(
        &self,
        name: &Name,
        index: usize,
        place: (usize, usize, usize),
        comparisons: &mut usize,
    ) -> Option<Match> {
        *comparisons += 1;
        let (text, start, length) = place;
        let keys = &self.texts[text].keys[start..start + length];
        let key = &name.keys[index];
        if length == 1 {
            let heard = keys[0].as_deref()?;
            if heard == key
                || (name.common[index] && other_form(key, heard))
                || heard_in_another_form(key, heard, name.compound[index])
                || (index == 0 && name.starts && another_ending(key, heard))
            {
                return Some(Match::AsWritten);
            }
        }
        // Several heard words for one word of a name never go over the end
        // of a sentence, nor take a word of one letter, an initial or a
        // word as "a", "i", "y" ("Jan a" is no "Jana", "Mark U." no
        // "Markus").
        if name.common[index]
            || (length > 1
                && (self.across_a_sentence_end(place)
                    || keys
                        .iter()
                        .any(|key| key.as_ref().is_some_and(|key| key.chars().count() == 1))))
        {
            return None;
        }
        let joined: Option<String> = keys.iter().map(|key| key.as_deref()).collect();
        let span = self.span_of.get(&joined?)?;
        *comparisons += 1;
        let (edits, letters) = word_distance(&name.words[index], &self.spans[*span].spoken)?;
        // A word near the name's word by itself is that word heard, with a
        // word beside it: "Vozniak that" is "Vozniak" heard, not "Wozniak"
        // heard as two words, while "Otto Kar" may be "Ottokar", since
        // "Otto" alone isn't near it.
        if length > 1 && self.edge_is_near(&name.words[index], place, comparisons) {
            return None;
        }
        Some(Match::Near(edits, letters))
    }

    /// How near `name` was heard at its nearest: its words one after the
    /// other, each as written or near and one at least only near, or the
    /// words of a name of several joined and near one heard word; none
    /// where it wasn't, or the comparisons ran out. Each comparison is
    /// counted in `comparisons`. `persons` are those of the pieces, `words`
    /// the common words ([`Self::end_was_heard`]).
    fn misheard(
        &self,
        name: &Name,
        persons: &Persons,
        words: &Words,
        comparisons: &mut usize,
    ) -> Option<Score> {
        let most_split = if name.words.len() == 1 {
            MOST_SPLIT_ALONE
        } else {
            MOST_SPLIT
        };
        // After each word: where the next one has to stand, and how near
        // the words so far were, without a word only near and with one.
        type Reached = HashMap<(usize, usize), (bool, Option<Score>)>;
        let none = Score {
            edits: 0,
            letters: 0,
        };
        let mut reached: Reached = HashMap::new();
        let mut places: Vec<(usize, usize, usize)> = Vec::new();
        if let Some(at) = self.at.get(&name.keys[0]) {
            places.extend(at.iter().map(|(text, word)| (*text, *word, 1)));
        }
        if !name.common[0] {
            for span in self.spans_near(&name.words[0], comparisons) {
                places.extend(
                    self.spans[span]
                        .places
                        .iter()
                        .filter(|(_, _, length)| *length <= most_split),
                );
            }
        }
        places.sort_unstable();
        places.dedup();
        for place in places {
            if *comparisons >= MOST_COMPARISONS {
                return None;
            }
            let next = (place.0, place.1 + place.2);
            match self.word_at(name, 0, place, comparisons) {
                Some(Match::AsWritten) => reached.entry(next).or_insert((false, None)).0 = true,
                Some(Match::Near(edits, letters)) => {
                    let entry = reached.entry(next).or_insert((false, None));
                    entry.1 = Some(Score::nearer(entry.1, none.plus(edits, letters)));
                }
                None => {}
            }
        }
        for index in 1..name.words.len() {
            let mut further: Reached = HashMap::new();
            for ((text, word), (plain, with_near)) in reached {
                for length in 1..=most_split {
                    if word + length > self.texts[text].keys.len() {
                        break;
                    }
                    if *comparisons >= MOST_COMPARISONS {
                        return None;
                    }
                    let place = (text, word, length);
                    let next = (text, word + length);
                    match self.word_at(name, index, place, comparisons) {
                        Some(Match::AsWritten) => {
                            let entry = further.entry(next).or_insert((false, None));
                            entry.0 |= plain;
                            if let Some(score) = with_near {
                                entry.1 = Some(Score::nearer(entry.1, score));
                            }
                        }
                        Some(Match::Near(edits, letters)) => {
                            let entry = further.entry(next).or_insert((false, None));
                            let mut add = |score: Score| {
                                entry.1 = Some(Score::nearer(entry.1, score.plus(edits, letters)));
                            };
                            if plain {
                                add(none);
                            }
                            if let Some(score) = with_near {
                                add(score);
                            }
                        }
                        None => {}
                    }
                }
            }
            reached = further;
        }
        let mut best = reached
            .values()
            .filter_map(|(_, with_near)| *with_near)
            .reduce(|a, b| Score::nearer(Some(a), b));
        // A name of several words heard as one word ("Vandyk"), or as a
        // whole in words of which none is one of the name as written
        // ("Christoph Reschnewsky" for "Kristof Wrzesniowski").
        if let Some(whole) = &name.whole {
            for span in self.spans_near(whole, comparisons) {
                if *comparisons >= MOST_COMPARISONS {
                    return None;
                }
                let spelled = &self.spans[span];
                let in_place: Vec<(usize, usize, usize)> = spelled
                    .places
                    .iter()
                    .copied()
                    .filter(|place| self.whole_may_stand_at(name, *place, persons, comparisons))
                    .collect();
                if in_place.is_empty() {
                    continue;
                }
                *comparisons += 1;
                let Some((edits, letters)) = word_distance(whole, &spelled.spoken) else {
                    continue;
                };
                // The first word alone, before a word that is none of the
                // name, is that word heard, not the whole name.
                if in_place.iter().any(|place| {
                    place.2 == 1 || self.end_was_heard(name, *place, words, comparisons)
                }) {
                    best = Some(Score::nearer(best, none.plus(edits, letters)));
                }
            }
        }
        best
    }
}

impl Heard {
    /// Whether `name`, a name of several words, may stand as a whole at
    /// `place`: one heard word that isn't a word that exists and is near
    /// none of the name's words by itself; or several heard words, the
    /// first near the name's first word or the first two that first name
    /// heard as two ([`Self::first_name_in_two`]), none of them a word of
    /// the name as written (where one is, each word of the name is
    /// compared by itself: "Ivo Brantl" is no "Ivo Brannik", "Martina
    /// Varnow" no "Martin Varnow"), not all words that exist of one
    /// language ("Martha Keller" is no "Marta Kellner"), no sentence ended
    /// between them (an initial's dot counts as an end unless the initial
    /// is part of the first name), of a name without a common word.
    fn whole_may_stand_at(
        &self,
        name: &Name,
        place: (usize, usize, usize),
        persons: &Persons,
        comparisons: &mut usize,
    ) -> bool {
        let (text, start, length) = place;
        if length == 1 {
            // A word near one of the name's words by itself is that word
            // heard, not the whole: "Slabinger" is "Zlabinger", not "Jens
            // Zlabinger".
            let Some(heard) = self.texts[text].keys[start]
                .as_deref()
                .and_then(|key| self.spoken(key))
            else {
                return false;
            };
            *comparisons += name.words.len();
            return !name
                .words
                .iter()
                .any(|word| word_distance(word, heard).is_some());
        }
        // Never across the end of a sentence: "Gruß an Hans. Jörg
        // Slabinger" has no "Hansjörg Zlabinger".
        let over_a_dot = self.across_a_sentence_end(place);
        if name.common.iter().any(|common| *common)
            || (over_a_dot && !self.only_an_initials_dot(place))
        {
            return false;
        }
        let keys = &self.texts[text].keys[start..start + length];
        if !keys.iter().all(|heard| {
            heard
                .as_ref()
                .is_none_or(|heard| !name.keys.contains(heard))
        }) {
            return false;
        }
        // The first heard word is the name's first word, near: "Brief an
        // O'Conel" is no "Siobhán O'Connell".
        let Some(first) = keys[0].as_deref().and_then(|key| self.spoken(key)) else {
            return false;
        };
        *comparisons += 1;
        if word_distance(&name.words[0], first).is_some() {
            // An initial with its dot after the whole first name is a middle
            // initial: "Johan K. Slabinger" brings "Johann" and "Zlabinger",
            // never "Johann Zlabinger", which has no place for the "K.".
            // Without the dot it may be the first name's next letter too
            // ("Karl A Vosnyak" for "Karla Wozniak"), where no other person
            // of the pieces fits that.
            return !over_a_dot
                && self
                    .beginning_and_initial(name, place)
                    .is_none_or(|heard| persons.only(&name.keys[0], &heard, comparisons));
        }
        // Or the first two heard words are the first name: "Hans Jörg" for
        // "Hansjörg", "Otto Kar" for "Ottokar". Where no surname is heard
        // after them, the whole is too far from what was heard, also of a
        // short surname ("Norv Iel" brings "Norviel", never "Norviel Li").
        self.first_name_in_two(name, place, persons, comparisons)
    }

    /// The person heard at `place` as the beginning of `name`'s first word,
    /// an initial that is its next letter, which may be its last ("Karl A"
    /// for "Karla"), and the word after them.
    fn beginning_and_initial(
        &self,
        name: &Name,
        (text, start, length): (usize, usize, usize),
    ) -> Option<HeardPerson> {
        let heard = &self.texts[text];
        let word = |index: usize| heard.keys.get(start + index)?.as_deref();
        let (first, initial, surname) = (word(0)?, word(1)?, word(2)?);
        (length > 2
            && heard.initials[start + 1]
            && initial_is_next_letter(&name.keys[0], first, initial))
        .then(|| HeardPerson {
            first: first.to_string(),
            initial: initial.to_string(),
            surname: surname.to_string(),
        })
    }

    /// Whether the first two heard words of `place` are the first word of
    /// `name` heard as two (the coordinators' proposal of round nine,
    /// 2026-12-19): together near the name's first word ("Hans Jörg" for
    /// "Hansjörg", "Otto Kar" and "Otto Karl" for "Ottokar"), or a word and
    /// an initial before a word near the surname, the first name's beginning
    /// and its next letter ("Otto K. Slabinger"), where no other person of
    /// the pieces fits that ([`Persons::only`]). A second word that makes
    /// nothing near the first name with the first is none ("Otto und").
    fn first_name_in_two(
        &self,
        name: &Name,
        (text, start, length): (usize, usize, usize),
        persons: &Persons,
        comparisons: &mut usize,
    ) -> bool {
        let keys = &self.texts[text].keys;
        let (Some(first), Some(second)) = (keys[start].as_deref(), keys[start + 1].as_deref())
        else {
            return false;
        };
        *comparisons += 1;
        if second.chars().count() < 2 {
            // An initial: only before the surname ("Otto K." alone is
            // nothing), the first name's beginning with the initial its
            // next letter ("Otto K. Slabinger" for "Ottokar Zlabinger").
            // The first heard word near the whole first name is no
            // beginning, so a middle initial ("Johann K. Huber") stays one.
            // With a second person of the pieces it may be ("Anna Barbara
            // Wozniak" beside "Annabel Wozniak"), it is nobody's name.
            return self
                .beginning_and_initial(name, (text, start, length))
                .is_some_and(|heard| {
                    begins_with_initial(&name.keys[0], &heard.first, &heard.initial)
                        && self.surname_is_near(name, &heard.surname, comparisons)
                        && persons.only(&name.keys[0], &heard, comparisons)
                });
        }
        word_distance(&name.words[0], &Spoken::of(&format!("{first}{second}"))).is_some()
    }

    /// Whether `heard`, the word after an initial, is near what follows the
    /// name's first word, also without one of [`NAME_ENDINGS`]
    /// ("Swetnicks"). The whole name's distance doesn't tell: a long first
    /// name leaves room for another surname ("Elisa B. Müller" is as a
    /// whole near "Elisabeth Huber").
    fn surname_is_near(&self, name: &Name, heard: &str, comparisons: &mut usize) -> bool {
        let joined;
        let surname = match &name.words[1..] {
            [surname] => surname,
            _ => {
                joined = Spoken::of(&name.keys[1..].concat());
                &joined
            }
        };
        let forms = surname_forms(heard);
        *comparisons += forms.len();
        near_surname(surname, &forms)
    }
}

/// Whether the heard word `first` with the initial `initial` is a beginning
/// of the first name `name` ending in the initial's letter, near that
/// beginning. The letter is compared as written, not by its sound: "Otto
/// G." is no "Ottokar".
fn begins_with_initial(name: &str, first: &str, initial: &str) -> bool {
    name.chars().count() > first.chars().count() + initial.chars().count()
        && initial_is_next_letter(name, first, initial)
}

/// [`begins_with_initial`], also where the initial is the last letter of
/// `name`.
fn initial_is_next_letter(name: &str, first: &str, initial: &str) -> bool {
    let joined = format!("{first}{initial}");
    let beginning: String = name.chars().take(joined.chars().count()).collect();
    beginning.ends_with(initial)
        && word_distance(&Spoken::of(&beginning), &Spoken::of(&joined)).is_some()
}

/// The heard word `heard` as a surname is compared with it: as it is, and
/// without each of [`NAME_ENDINGS`] ("Swetnicks").
fn surname_forms(heard: &str) -> Vec<Spoken> {
    std::iter::once(heard)
        .chain(name_stems(heard))
        .map(Spoken::of)
        .collect()
}

/// Whether `surname` is near one of `forms` ([`surname_forms`]).
fn near_surname(surname: &Spoken, forms: &[Spoken]) -> bool {
    forms
        .iter()
        .any(|form| word_distance(surname, form).is_some())
}

/// Whether `word` as written is an initial: one capital letter with its
/// dot or without ("K.", "K").
fn is_initial(word: &str) -> bool {
    let letters = word.strip_suffix('.').unwrap_or(word);
    let mut chars = letters.chars();
    matches!((chars.next(), chars.next()), (Some(letter), None) if letter.is_uppercase())
}

/// `key` without each of [`NAME_ENDINGS`] it ends with, where at least
/// [`LEAST_NAME_STEM`] letters are left; nothing for a key that isn't of
/// Latin letters.
fn name_stems(key: &str) -> impl Iterator<Item = &str> {
    NAME_ENDINGS.iter().filter_map(move |ending| {
        let stem = key.strip_suffix(ending)?;
        (key.is_ascii() && stem.len() >= LEAST_NAME_STEM).then_some(stem)
    })
}

/// Whether the heard word `heard` is the word `key`, the first word of a
/// sentence of the pieces, in another form: the two share their beginning
/// of at least [`LEAST_START_STEM`] letters and differ in no more than the
/// last [`START_ENDING`] letters of the shorter ("fakturę" for "Faktura",
/// "huomena" for "Huomenna", "besprechen" for "Besprechung"), since a word
/// there may be a word of any language with its sentence's capital
/// letter. A name misheard at its end only ("Heline" for "Helene") is
/// near all the same where the shared beginning is shorter.
fn another_ending(key: &str, heard: &str) -> bool {
    let shared = key
        .chars()
        .zip(heard.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let shorter = key.chars().count().min(heard.chars().count());
    shared >= LEAST_START_STEM && shared + START_ENDING >= shorter
}

/// Whether the heard word `heard` is the word `key` of a name of the
/// context in another form, and so heard as written: the word with one
/// of [`NAME_ENDINGS`] ("Lieferantenrechnungen", "Quartalsberichts"); a
/// compound ([`is_compound`]) in another form of its last word
/// ("Lieferantenrechnung" for "Lieferantenrechnungen"); a word in
/// Cyrillic in another case ("иванова" for "Ивановым").
fn heard_in_another_form(key: &str, heard: &str, compound: bool) -> bool {
    if name_stems(heard).any(|stem| stem == key) {
        return true;
    }
    if compound && other_form(key, heard) {
        return true;
    }
    is_cyrillic(key) && is_cyrillic(heard) && {
        let stems = |word: &'_ str| -> Vec<String> {
            let letters: Vec<char> = word.chars().collect();
            let mut stems = vec![word.to_string()];
            for ending in CYRILLIC_ENDINGS {
                let length = ending.chars().count();
                if letters.len() >= LEAST_CYRILLIC_STEM + length && word.ends_with(ending) {
                    stems.push(letters[..letters.len() - length].iter().collect());
                }
            }
            stems
        };
        let of_heard = stems(heard);
        stems(key).iter().any(|stem| of_heard.contains(stem))
    }
}

/// Whether `key` is of Cyrillic letters.
fn is_cyrillic(key: &str) -> bool {
    key.chars().all(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

/// Whether `key`, a word of Latin letters, is a compound whose last word
/// is a common word ([`COMMON_RANK`]): a head of at least [`LEAST_HEAD`]
/// letters before a tail of at least [`LEAST_TAIL`] ("Lieferanten" and
/// "rechnung", "Quartals" and "bericht").
fn is_compound(key: &str, words: &Words) -> bool {
    key.is_ascii()
        && (LEAST_HEAD..=key.len().saturating_sub(LEAST_TAIL)).any(|at| words.common(&key[at..]))
}

/// The words of `text`: split at white space and where [`joins_parts`],
/// without words of punctuation only.
fn word_texts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || joins_parts(c))
        .filter(|word| word.chars().any(char::is_alphanumeric))
}

/// The key a name is known by: its words' keys, apart; none where a word
/// is of a script that can't be searched.
fn name_key(name: &str) -> Option<String> {
    let keys: Vec<String> = word_texts(name)
        .map(|word| letters::key(word, Fold::Plain))
        .collect::<Option<_>>()?;
    (!keys.is_empty()).then(|| keys.join(" "))
}

/// Where `run` stands in `longer` as words next to each other.
fn place_of_run(longer: &[String], run: &[String]) -> Option<usize> {
    if run.is_empty() || run.len() > longer.len() {
        return None;
    }
    longer.windows(run.len()).position(|window| window == run)
}

/// Whether `a` and `b` are one word, or forms of one: a stem of at least
/// [`LEAST_STEM`] letters, each with one of [`ENDINGS`].
fn other_form(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let common = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    (LEAST_STEM..=common).rev().any(|stem| {
        let ending = |word: &str| word.chars().skip(stem).collect::<String>();
        ENDINGS.contains(&ending(a).as_str()) && ENDINGS.contains(&ending(b).as_str())
    })
}

/// Whether `token`, a word with the signs around it, ends a sentence: a
/// closing mark at its end, of Latin, Greek, CJK, Arabic, Devanagari,
/// Ethiopic or Armenian script, also behind closing quotes.
fn ends_a_sentence(token: &str) -> bool {
    token
        .trim_end_matches(['"', '\'', '»', '«', '“', '”', '’', ')'])
        .ends_with([
            '.', '!', '?', '…', ';', ':', '·', '\u{037E}', '\u{0387}', '。', '！', '？', '؟', '۔',
            '।', '॥', '።', '፧', '։', '՝',
        ])
}

/// Whether `word` (without the signs around it) looks like a name: it
/// begins with a capital letter, or has one after a small one.
fn looks_like_a_name(word: &str) -> bool {
    let mut letters = word.chars().filter(|c| c.is_alphabetic());
    let Some(first) = letters.next() else {
        return false;
    };
    if first.is_uppercase() {
        return true;
    }
    let mut after_small = first.is_lowercase();
    for c in letters {
        if c.is_uppercase() && after_small {
            return true;
        }
        after_small = c.is_lowercase();
    }
    false
}

/// The words after which a word with a capital letter is a noun of
/// German, not a name: its articles and the prepositions joined with one
/// ("Im März", "die Lieferung", "beim Bäcker"), as their letters' keys
/// spell them.
const ARTICLES: &[&str] = &[
    "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer", "eines",
    "im", "am", "zum", "zur", "vom", "beim", "ins", "ans", "aufs",
];

/// The names of `piece` in its first `most_words` words, see the module's
/// comment, each with whether its first word begins a sentence: each run
/// of up to [`LONGEST_RUN`] names, every part of it of two words or more,
/// and each word, by where they begin and the longer first. A sentence
/// starts at the start of a line, after a mark that ends one
/// ([`ends_a_sentence`]) and after a list's mark ("-", "•", "1."). A word
/// right after one of [`ARTICLES`] is no name.
fn names_in(piece: &str, most_words: usize) -> Vec<(String, bool)> {
    let mut names = Vec::new();
    let mut run: Vec<&str> = Vec::new();
    let mut run_starts = false;
    let flush = |run: &mut Vec<&str>, run_starts: bool, names: &mut Vec<(String, bool)>| {
        for start in 0..run.len() {
            let most = if run.len() <= LONGEST_RUN {
                run.len() - start
            } else {
                1
            };
            for length in (1..=most).rev() {
                names.push((
                    run[start..start + length].join(" "),
                    start == 0 && run_starts,
                ));
            }
        }
        run.clear();
    };
    let mut taken = 0usize;
    'lines: for line in piece.lines() {
        flush(&mut run, run_starts, &mut names);
        let mut sentence_starts = true;
        let mut after_article = false;
        for token in line.split_whitespace() {
            if taken >= most_words {
                break 'lines;
            }
            taken += 1;
            let word = token.trim_matches(|c: char| !c.is_alphanumeric());
            if word.chars().nth(LONGEST_WORD).is_some() {
                // Too long to be a name: nothing of it is looked into.
                flush(&mut run, run_starts, &mut names);
                sentence_starts = ends_a_sentence(token);
                after_article = false;
                continue;
            }
            if word.is_empty() {
                // A list's mark leaves the sentence's start where it is.
                flush(&mut run, run_starts, &mut names);
                continue;
            }
            let at_start = sentence_starts;
            let noun = after_article;
            sentence_starts = ends_a_sentence(token);
            after_article = token.ends_with(|c: char| c.is_alphanumeric())
                && letters::key(word, Fold::Plain)
                    .is_some_and(|key| ARTICLES.contains(&key.as_str()));
            if !looks_like_a_name(word) || noun {
                flush(&mut run, run_starts, &mut names);
                continue;
            }
            if token.starts_with(|c: char| !c.is_alphanumeric()) {
                flush(&mut run, run_starts, &mut names);
            }
            if run.is_empty() {
                run_starts = at_start;
            }
            run.push(word);
            if token.ends_with(|c: char| !c.is_alphanumeric()) {
                flush(&mut run, run_starts, &mut names);
            }
        }
    }
    flush(&mut run, run_starts, &mut names);
    names
}

#[cfg(test)]
mod tests;
