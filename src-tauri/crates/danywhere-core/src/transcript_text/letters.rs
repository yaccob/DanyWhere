//! The letters of a word as the word list search compares them
//! (`transcript_text::word_list_candidates`): lowercase, without
//! punctuation, and folded so that a name written with or without its
//! marks is the same word.
//!
//! - Latin letters lose their marks (é as e, ø as o, ł as l, ç as c, ñ as
//!   n), ß is ss, æ and œ are ae and oe; [`Fold::German`] writes ä, ö and ü
//!   as ae, oe and ue, as German does without them. What is left is ASCII,
//!   which the search also compares by its sound (Soundex).
//! - Cyrillic (ё as е), Greek (without its accents, ς as σ), Armenian,
//!   Georgian, Hebrew (without its points, final forms as the others),
//!   Arabic (without its vowel marks and tatweel, the forms of alef as
//!   alef, ى as ي) and Devanagari are compared by their spelling.
//! - Hangul syllables are compared by their jamo, so that one sound in a
//!   syllable is one letter of difference, not a whole syllable.
//! - Scripts that don't put spaces between words (Chinese, Japanese,
//!   Thai, Lao, Khmer, Myanmar, Tibetan …) can't be searched word by word:
//!   a word with a letter of them has no key ([`key`] gives `None`).

/// How ä, ö and ü are written in a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fold {
    /// Without their marks: ä as a.
    Plain,
    /// As German writes them without the marks: ä as ae.
    German,
}

/// Latin letters with marks, by the letter they are without them.
const LATIN_MARKED: &[(char, &str)] = &[
    ('a', "àáâãäåāăąǎǟǡǻȁȃȧạảấầẩẫậắằẳẵặ"),
    ('b', "ḃḅḇ"),
    ('c', "çćĉċčḉ"),
    ('d', "ďđðḋḍḏḑḓ"),
    ('e', "èéêëēĕėęěȅȇȩẹẻẽếềểễệḕḗḙḛḝ"),
    ('f', "ḟ"),
    ('g', "ĝğġģǧǵḡ"),
    ('h', "ĥħȟḣḥḧḩḫẖ"),
    ('i', "ìíîïĩīĭįıǐȉȋịỉḭḯ"),
    ('j', "ĵǰ"),
    ('k', "ķǩḱḳḵ"),
    ('l', "ĺļľŀłḷḹḻḽ"),
    ('m', "ḿṁṃ"),
    ('n', "ñńņňŉǹṅṇṉṋ"),
    ('o', "òóôõöøōŏőǒǫǭǿȍȏȫȭȯȱọỏốồổỗộớờởỡợơṍṏṑṓ"),
    ('p', "ṕṗ"),
    ('r', "ŕŗřȑȓṙṛṝṟ"),
    ('s', "śŝşšșṡṣṥṧṩ"),
    ('t', "ţťŧțṫṭṯṱẗ"),
    ('u', "ùúûüũūŭůűųǔǖǘǚǜȕȗụủứừửữựưṳṵṷṹṻ"),
    ('v', "ṽṿ"),
    ('w', "ŵẁẃẅẇẉẘ"),
    ('x', "ẋẍ"),
    ('y', "ýÿŷȳỳỵỷỹẏẙ"),
    ('z', "źżžƶẑẓẕ"),
];

/// Latin letters written as more than one without marks.
const LATIN_SEVERAL: &[(char, &str)] = &[
    ('ß', "ss"),
    ('æ', "ae"),
    ('ǽ', "ae"),
    ('œ', "oe"),
    ('þ', "th"),
    ('ĳ', "ij"),
    ('ŋ', "ng"),
];

/// What German writes for ä, ö and ü without the marks.
const GERMAN: &[(char, &str)] = &[('ä', "ae"), ('ö', "oe"), ('ü', "ue")];

/// Greek letters with accents, and the final sigma.
const GREEK: &[(char, char)] = &[
    ('ά', 'α'),
    ('έ', 'ε'),
    ('ή', 'η'),
    ('ί', 'ι'),
    ('ϊ', 'ι'),
    ('ΐ', 'ι'),
    ('ό', 'ο'),
    ('ύ', 'υ'),
    ('ϋ', 'υ'),
    ('ΰ', 'υ'),
    ('ώ', 'ω'),
    ('ς', 'σ'),
];

/// Hebrew final forms, as the letter is written elsewhere in a word.
const HEBREW_FINAL: &[(char, char)] = &[('ך', 'כ'), ('ם', 'מ'), ('ן', 'נ'), ('ף', 'פ'), ('ץ', 'צ')];

/// The forms of alef, and alef maksura as ya.
const ARABIC: &[(char, char)] = &[('آ', 'ا'), ('أ', 'ا'), ('إ', 'ا'), ('ٱ', 'ا'), ('ى', 'ي')];

fn in_ranges(c: char, ranges: &[(u32, u32)]) -> bool {
    let code = c as u32;
    ranges
        .iter()
        .any(|(from, to)| (*from..=*to).contains(&code))
}

const LATIN: &[(u32, u32)] = &[
    (0x00C0, 0x024F),
    (0x1E00, 0x1EFF),
    (0x2C60, 0x2C7F),
    (0xA720, 0xA7FF),
];
const CYRILLIC: &[(u32, u32)] = &[(0x0400, 0x052F), (0x1C80, 0x1C8F), (0xA640, 0xA69F)];
const GREEK_RANGE: &[(u32, u32)] = &[(0x0370, 0x03FF), (0x1F00, 0x1FFF)];
const ARMENIAN_GEORGIAN: &[(u32, u32)] = &[(0x0530, 0x058F), (0x10A0, 0x10FF), (0x1C90, 0x1CBF)];
const HEBREW: &[(u32, u32)] = &[(0x05D0, 0x05F2)];
const ARABIC_LETTERS: &[(u32, u32)] = &[
    (0x0620, 0x063F),
    (0x0641, 0x064A),
    (0x066E, 0x066F),
    (0x0671, 0x06D3),
    (0x06D5, 0x06D5),
    (0x06EE, 0x06EF),
    (0x06FA, 0x06FC),
    (0x06FF, 0x06FF),
];
/// Hebrew points and Arabic vowel marks and tatweel: left out.
const LEFT_OUT: &[(u32, u32)] = &[
    (0x0591, 0x05C7),
    (0x0610, 0x061A),
    (0x0640, 0x0640),
    (0x064B, 0x065F),
    (0x0670, 0x0670),
    (0x06D6, 0x06ED),
];
const DEVANAGARI: &[(u32, u32)] = &[(0x0900, 0x097F), (0xA8E0, 0xA8FF)];
const HANGUL_JAMO: &[(u32, u32)] = &[(0x1100, 0x11FF), (0x3130, 0x318F), (0xA960, 0xA97F)];
/// Digits of scripts that are searched, each with the value it has.
const DIGITS: &[(u32, u32)] = &[(0x0660, 0x0669), (0x06F0, 0x06F9), (0x0966, 0x096F)];

/// Puts the jamo of the Hangul syllable `c` into `key`; false when `c`
/// isn't one.
fn hangul_syllable(c: char, key: &mut String) -> bool {
    let code = c as u32;
    if !(0xAC00..=0xD7A3).contains(&code) {
        return false;
    }
    let index = code - 0xAC00;
    let parts = [
        Some(0x1100 + index / 588),
        Some(0x1161 + (index % 588) / 28),
        (!index.is_multiple_of(28)).then_some(0x11A7 + index % 28),
    ];
    key.extend(parts.into_iter().flatten().filter_map(char::from_u32));
    true
}

/// Puts the folded letter `c` (already lowercase) into `key`; false for a
/// letter of a script that can't be searched.
fn push_letter(c: char, fold: Fold, key: &mut String) -> bool {
    if c.is_ascii_alphanumeric() {
        key.push(c);
        return true;
    }
    if in_ranges(c, DIGITS) {
        let zero = DIGITS
            .iter()
            .find(|(from, to)| (*from..=*to).contains(&(c as u32)))
            .map_or(0, |(from, _)| *from);
        key.extend(char::from_digit(c as u32 - zero, 10));
        return true;
    }
    if in_ranges(c, LEFT_OUT) {
        return true;
    }
    if fold == Fold::German {
        if let Some((_, written)) = GERMAN.iter().find(|(letter, _)| *letter == c) {
            key.push_str(written);
            return true;
        }
    }
    if let Some((base, _)) = LATIN_MARKED.iter().find(|(_, marked)| marked.contains(c)) {
        key.push(*base);
        return true;
    }
    if let Some((_, written)) = LATIN_SEVERAL.iter().find(|(letter, _)| *letter == c) {
        key.push_str(written);
        return true;
    }
    let mapped = |table: &[(char, char)]| {
        table
            .iter()
            .find(|(from, _)| *from == c)
            .map_or(c, |(_, to)| *to)
    };
    if in_ranges(c, LATIN) || in_ranges(c, ARMENIAN_GEORGIAN) || in_ranges(c, DEVANAGARI) {
        key.push(c);
        return true;
    }
    if in_ranges(c, CYRILLIC) {
        key.push(if c == 'ё' { 'е' } else { c });
        return true;
    }
    if in_ranges(c, GREEK_RANGE) {
        key.push(mapped(GREEK));
        return true;
    }
    if in_ranges(c, HEBREW) {
        key.push(mapped(HEBREW_FINAL));
        return true;
    }
    if in_ranges(c, ARABIC_LETTERS) {
        key.push(mapped(ARABIC));
        return true;
    }
    if in_ranges(c, HANGUL_JAMO) {
        key.push(c);
        return true;
    }
    hangul_syllable(c, key)
}

/// The key of `word` as the search compares it: its letters and digits
/// folded by `fold`, everything else left out; `None` when it holds a
/// letter of a script that can't be searched, or nothing at all.
pub(super) fn key(word: &str, fold: Fold) -> Option<String> {
    let mut key = String::with_capacity(word.len());
    for c in word.chars().flat_map(char::to_lowercase) {
        // Marks of their own (a decomposed é) and punctuation are left out;
        // the points and vowel marks some scripts count as letters too.
        if !c.is_alphanumeric() {
            continue;
        }
        if !push_letter(c, fold, &mut key) {
            return None;
        }
    }
    (!key.is_empty()).then_some(key)
}

/// The keys of `word` by both folds, each once.
pub(super) fn keys(word: &str) -> Vec<String> {
    let mut keys = Vec::with_capacity(2);
    for fold in [Fold::Plain, Fold::German] {
        if let Some(key) = key(word, fold) {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_letters_lose_their_marks() {
        assert_eq!(key("Dvořák", Fold::Plain).as_deref(), Some("dvorak"));
        assert_eq!(
            key("Łukasz Søren", Fold::Plain).as_deref(),
            Some("lukaszsoren")
        );
        assert_eq!(key("Strauß", Fold::Plain).as_deref(), Some("strauss"));
        assert_eq!(key("Ærø", Fold::Plain).as_deref(), Some("aero"));
        assert_eq!(key("Nguyễn", Fold::Plain).as_deref(), Some("nguyen"));
        // A decomposed é (e and U+0301) as the composed one.
        assert_eq!(key("Rene\u{301}", Fold::Plain).as_deref(), Some("rene"));
    }

    #[test]
    fn german_writes_umlauts_with_an_e() {
        assert_eq!(key("Müller", Fold::Plain).as_deref(), Some("muller"));
        assert_eq!(key("Müller", Fold::German).as_deref(), Some("mueller"));
        assert_eq!(keys("Müller"), vec!["muller", "mueller"]);
        assert_eq!(keys("René"), vec!["rene"]);
    }

    #[test]
    fn other_scripts_keep_their_letters_folded() {
        assert_eq!(key("Фёдор", Fold::Plain).as_deref(), Some("федор"));
        assert_eq!(key("Δημήτρης", Fold::Plain).as_deref(), Some("δημητρησ"));
        assert_eq!(key("אַבְרָהָם", Fold::Plain).as_deref(), Some("אברהמ"));
        assert_eq!(key("مُحَمَّد", Fold::Plain).as_deref(), Some("محمد"));
        assert_eq!(key("أحمد", Fold::Plain).as_deref(), Some("احمد"));
        assert_eq!(
            key("김", Fold::Plain).as_deref(),
            Some("\u{1100}\u{1175}\u{11B7}")
        );
        assert_eq!(key("٢٠٢٦", Fold::Plain).as_deref(), Some("2026"));
    }

    #[test]
    fn scripts_without_spaces_between_words_have_no_key() {
        for word in [
            "王伟",
            "さくら",
            "サクラ",
            "สมชาย",
            "ສົມ",
            "ခ",
            "ཀ",
            "Müller王",
        ] {
            assert_eq!(key(word, Fold::Plain), None, "{word}");
        }
        assert_eq!(key("!!", Fold::Plain), None);
    }
}
