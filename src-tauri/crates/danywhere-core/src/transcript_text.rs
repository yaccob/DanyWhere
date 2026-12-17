//! The transcript's text: word list matching (custom words, the word list
//! check's candidates) and filler word removal. Pure text, no audio; moved
//! here from `audio_toolkit::text`, which still names it.

use natural::phonetics::soundex;
use once_cell::sync::Lazy;
use regex::Regex;
use strsim::levenshtein;

pub(crate) mod letters;
use letters::Fold;

/// Builds an n-gram key by cleaning and concatenating words
///
/// Folds each word's letters (`letters::key`) and joins them without
/// spaces. This allows matching "Charge B" against "ChargeBee". `None`
/// when a word holds a letter of a script that can't be searched.
fn build_ngram(words: &[&str]) -> Option<String> {
    let mut key = String::new();
    for word in words {
        // A word of punctuation only adds nothing.
        if word.chars().any(char::is_alphanumeric) {
            key.push_str(&letters::key(word, Fold::Plain)?);
        }
    }
    (!key.is_empty()).then_some(key)
}

struct CustomWordMatchKey {
    word_index: usize,
    key: String,
    /// The term has letters outside ASCII ([`folded`]).
    folded: bool,
}

/// Whether `text` has a letter or digit outside ASCII, which its key
/// folds (`letters`). Soundex was made for English names; on a word
/// whose marks were folded away its three consonants agree by chance too
/// often (German "früh muss" and "Françoise"), so such a pair gets the
/// phonetic boost only when its spelling is close as well
/// ([`FOLDED_SOUND_LIMIT`]). A pair of ASCII words is scored as it always
/// was.
fn folded(text: &str) -> bool {
    text.chars().any(|c| c.is_alphanumeric() && !c.is_ascii())
}

/// The largest share of letters a pair with a folded word may differ in
/// and still be boosted for its sound (see [`folded`]): a third, which
/// keeps "Łukasz" for "Lukasch" and leaves Czech "tři" to "Tauri".
const FOLDED_SOUND_LIMIT: f64 = 0.34;

fn build_custom_word_match_keys(word: &str, word_index: usize) -> Vec<CustomWordMatchKey> {
    // Each fold of the term's letters is a key of its own: "Müller" is
    // found as "Muller" and as "Mueller". A term with a letter of a script
    // that doesn't put spaces between words (Chinese, Japanese, Thai …)
    // has none: whitespace tokenization can't find it. Such custom words
    // remain available to models that accept them as native decode
    // prompts; they are simply skipped by this fallback.
    let mut keys: Vec<CustomWordMatchKey> = Vec::with_capacity(2);
    let mut add = |key: String| {
        if !keys.iter().any(|known| known.key == key) {
            keys.push(CustomWordMatchKey {
                word_index,
                key,
                folded: folded(word),
            });
        }
    };
    for key in letters::keys(word) {
        add(key);
    }
    if word.contains('&') {
        for key in letters::keys(&word.replace('&', " and ")) {
            add(key);
        }
    }
    keys
}

/// Whether the search ([`word_list_candidates`]) can find `term` in a
/// transcript at all: not where it is blank or holds a letter of a script
/// that doesn't put spaces between words (`letters`).
pub fn term_searchable(term: &str) -> bool {
    letters::key(term, Fold::Plain).is_some()
}

fn supports_soundex(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphabetic())
}

/// Finds the best matching custom word for a candidate string
///
/// Uses Levenshtein distance and Soundex phonetic matching to find
/// the best match above the given threshold.
///
/// # Arguments
/// * `candidate` - The cleaned/lowercased candidate string to match
/// * `custom_words` - Original custom words (for returning the replacement)
/// * `custom_word_match_keys` - Normalized custom-word keys for comparison
/// * `threshold` - Maximum similarity score to accept
///
/// # Returns
/// The best matching custom word and its score, if any match was found
fn find_best_match<'a>(
    candidate: &str,
    candidate_folded: bool,
    custom_words: &'a [String],
    custom_word_match_keys: &[CustomWordMatchKey],
    threshold: f64,
) -> Option<(&'a String, f64)> {
    if candidate.chars().count() > 50 {
        return None;
    }

    let mut best_match: Option<&String> = None;
    let mut best_score = f64::MAX;

    for custom_word_key in custom_word_match_keys {
        // Skip if lengths are too different (optimization + prevents over-matching)
        // Use percentage-based check: max 25% length difference (prevents n-grams from
        // matching significantly shorter custom words, e.g., "openaigpt" vs "openai")
        let candidate_len = candidate.chars().count();
        let custom_word_len = custom_word_key.key.chars().count();
        let len_diff = candidate_len.abs_diff(custom_word_len) as f64;
        let max_len = candidate_len.max(custom_word_len) as f64;
        let max_allowed_diff = (max_len * 0.25).max(2.0); // At least 2 chars difference allowed
        if len_diff > max_allowed_diff {
            continue;
        }

        // Calculate Levenshtein distance (normalized by length)
        let levenshtein_dist = levenshtein(candidate, &custom_word_key.key);
        let levenshtein_score = if max_len > 0.0 {
            levenshtein_dist as f64 / max_len
        } else {
            1.0
        };

        // Soundex is an English/ASCII phonetic algorithm. Numeric terms can
        // still use edit distance, but must not receive a phonetic boost.
        let phonetic_match = supports_soundex(candidate)
            && supports_soundex(&custom_word_key.key)
            && (!(candidate_folded || custom_word_key.folded)
                || levenshtein_score < FOLDED_SOUND_LIMIT)
            && soundex(candidate, &custom_word_key.key);

        // Combine scores: favor phonetic matches, but also consider string similarity
        let combined_score = if phonetic_match {
            levenshtein_score * 0.3 // Give significant boost to phonetic matches
        } else {
            levenshtein_score
        };

        // Accept if the score is good enough (configurable threshold)
        if combined_score < threshold && combined_score < best_score {
            best_match = Some(&custom_words[custom_word_key.word_index]);
            best_score = combined_score;
        }
    }

    best_match.map(|m| (m, best_score))
}

/// Applies custom word corrections to transcribed text using fuzzy matching
///
/// This function corrects words in the input text by finding the best matches
/// from a list of custom words using a combination of:
/// - Levenshtein distance for string similarity
/// - Soundex phonetic matching for pronunciation similarity
/// - N-gram matching for multi-word speech artifacts (e.g., "Charge B" -> "ChargeBee")
///
/// # Arguments
/// * `text` - The input text to correct
/// * `custom_words` - List of custom words to match against
/// * `threshold` - Maximum similarity score to accept (0.0 = exact match, 1.0 = any match)
///
/// # Returns
/// The corrected text with custom words applied
pub fn apply_custom_words(text: &str, custom_words: &[String], threshold: f64) -> String {
    apply_custom_words_with_replacements(text, custom_words, threshold).0
}

/// DanyWhere: [`apply_custom_words`], also reporting what it replaced as
/// `(original, replacement)` without punctuation, each once and only when
/// more than the case changed. Post-processing tells the LLM about them
/// (`dictation_context`), since the list can turn a right word into a wrong
/// one ("Bild" into "Build").
pub fn apply_custom_words_with_replacements(
    text: &str,
    custom_words: &[String],
    threshold: f64,
) -> (String, Vec<(String, String)>) {
    let (text, replacements, _) = match_custom_words(text, custom_words, threshold, &|_| true);
    (text, replacements)
}

/// The fuzzy match behind [`apply_custom_words_with_replacements`]: each
/// match `accept`s is replaced; returns the text, what was replaced and
/// every match found that changes more than the case (each once), replaced
/// or not. A match it doesn't accept keeps its words as they were.
fn match_custom_words(
    text: &str,
    custom_words: &[String],
    threshold: f64,
    accept: &dyn Fn(&WordListMatch) -> bool,
) -> (String, Vec<(String, String)>, Vec<WordListMatch>) {
    let mut replacements: Vec<(String, String)> = Vec::new();
    let mut found: Vec<WordListMatch> = Vec::new();
    if custom_words.is_empty() {
        return (text.to_string(), replacements, found);
    }

    // Pre-compute normalized comparison keys to avoid repeated allocations.
    let custom_word_match_keys: Vec<CustomWordMatchKey> = custom_words
        .iter()
        .enumerate()
        .flat_map(|(index, word)| build_custom_word_match_keys(word, index))
        .collect();

    let words: Vec<&str> = text.split_whitespace().collect();
    let mut result = Vec::new();
    let mut i = 0;

    // The closest match among the n-grams that start at word `start`.
    let best_at = |start: usize| -> Option<(usize, &String, f64)> {
        let mut best_match: Option<(usize, &String, f64)> = None;

        // Consider n-grams up to three words and choose the closest match. A
        // longest-first match can consume a following ordinary word when both
        // candidates happen to share a Soundex code (for example,
        // "Charge B, che" matching "ChargeBee").
        for n in (1..=3).rev() {
            if start + n > words.len() {
                continue;
            }

            let ngram_words = &words[start..start + n];
            // Do not consume across a punctuation boundary. In
            // "Charge B, che", the comma closes the candidate at "B,".
            if ngram_words[..n.saturating_sub(1)]
                .iter()
                .any(|word| !extract_punctuation(word).1.is_empty())
            {
                continue;
            }
            let Some(ngram) = build_ngram(ngram_words) else {
                continue;
            };

            if let Some((replacement, score)) = find_best_match(
                &ngram,
                ngram_words.iter().any(|word| folded(word)),
                custom_words,
                &custom_word_match_keys,
                threshold,
            ) {
                let is_better = best_match
                    .as_ref()
                    .is_none_or(|(_, _, best_score)| score < *best_score);
                if is_better {
                    best_match = Some((n, replacement, score));
                }
            }
        }
        best_match
    };

    while i < words.len() {
        let mut best_match = best_at(i);
        // DanyWhere: a short word before a term doesn't take it along when
        // the term alone is closer: in Greek "ο Δημητρης" the article
        // would make the whole a candidate for "Δημήτρης".
        if let Some((n, _, score)) = best_match {
            if n > 1 && best_at(i + 1).is_some_and(|(_, _, next)| next < score) {
                best_match = None;
            }
        }

        if let Some((n, replacement, _)) = best_match {
            let ngram_words = &words[i..i + n];
            // Extract punctuation from first and last words of the n-gram.
            let (prefix, _) = extract_punctuation(ngram_words[0]);
            let (_, suffix) = extract_punctuation(ngram_words[n - 1]);

            // Preserve case from first word.
            let corrected = preserve_case_pattern(ngram_words[0], replacement);

            // DanyWhere: report what was replaced, without its punctuation.
            let spoken = ngram_words.join(" ");
            let original = if prefix.len() + suffix.len() <= spoken.len() {
                spoken[prefix.len()..spoken.len() - suffix.len()].to_string()
            } else {
                spoken.clone()
            };
            let candidate = WordListMatch {
                heard: original.clone(),
                term: replacement.clone(),
            };
            let changes = original.to_lowercase() != corrected.to_lowercase();
            if changes && !found.contains(&candidate) {
                found.push(candidate.clone());
            }
            if !accept(&candidate) {
                result.extend(ngram_words.iter().map(|word| word.to_string()));
                i += n;
                continue;
            }
            if changes
                && !replacements
                    .iter()
                    .any(|(o, r)| o == &original && r == &corrected)
            {
                replacements.push((original, corrected.clone()));
            }

            result.push(format!("{}{}{}", prefix, corrected, suffix));
            i += n;
        } else {
            result.push(words[i].to_string());
            i += 1;
        }
    }

    (result.join(" "), replacements, found)
}

/// DanyWhere: words of a transcription that resemble a word list's term
/// without being it: `heard` as the transcription has it (without
/// punctuation), `term` as the list writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordListMatch {
    pub heard: String,
    pub term: String,
}

/// DanyWhere: what the fuzzy match of [`apply_custom_words`] would replace
/// in `text`, each pair once, without replacing anything. A model without
/// vocabulary hears names wrong, but the match alone also turns right
/// words into terms ("Bild" into "Build"), so these are only candidates
/// for a check that sees the sentence (`word_list_check`).
pub fn word_list_candidates(text: &str, terms: &[String], threshold: f64) -> Vec<WordListMatch> {
    let mut found = match_custom_words(text, terms, threshold, &|_| false).2;
    // The match reads up to three words from the left, so at a loose
    // threshold "von DanyWhere" or "Claude.md" match a term that is already
    // there; only the same letters with other spacing or punctuation stay.
    found.retain(|m| {
        let heard = letters::keys(&m.heard);
        let term = letters::keys(&m.term);
        let same = heard.iter().any(|h| term.contains(h));
        same || !heard
            .iter()
            .any(|h| term.iter().any(|t| h.contains(t.as_str())))
    });
    found
}

/// DanyWhere: `text` with only the `confirmed` candidates replaced by their
/// terms (in the case pattern of what was heard), and what was replaced as
/// [`apply_custom_words_with_replacements`] reports it.
pub fn apply_word_list_matches(
    text: &str,
    terms: &[String],
    threshold: f64,
    confirmed: &[WordListMatch],
) -> (String, Vec<(String, String)>) {
    if confirmed.is_empty() {
        return (text.to_string(), Vec::new());
    }
    let (text, replacements, _) =
        match_custom_words(text, terms, threshold, &|m| confirmed.contains(m));
    (text, replacements)
}

/// Preserves the case pattern of the original word when applying a replacement
fn preserve_case_pattern(original: &str, replacement: &str) -> String {
    if original.chars().all(|c| c.is_uppercase()) {
        replacement.to_uppercase()
    } else if original.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars: Vec<char> = replacement.chars().collect();
        if let Some(first_char) = chars.get_mut(0) {
            *first_char = first_char.to_uppercase().next().unwrap_or(*first_char);
        }
        chars.into_iter().collect()
    } else {
        replacement.to_string()
    }
}

/// Extracts punctuation prefix and suffix from a word
fn extract_punctuation(word: &str) -> (&str, &str) {
    // String slices use byte offsets. Derive both boundaries from char_indices
    // so multibyte punctuation such as `。` and `「」` can never be split.
    let prefix_end = word
        .char_indices()
        .find(|(_, c)| c.is_alphanumeric())
        .map(|(index, _)| index)
        .unwrap_or(word.len());
    let suffix_start = word
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_alphanumeric())
        .map(|(index, c)| index + c.len_utf8())
        .unwrap_or(0);

    let prefix = if prefix_end > 0 {
        &word[..prefix_end]
    } else {
        ""
    };

    let suffix = if suffix_start < word.len() {
        &word[suffix_start..]
    } else {
        ""
    };

    (prefix, suffix)
}

/// Evidence for the language of the text being cleaned.
///
/// This intentionally describes the transcription output, not Handy's UI
/// language. Unknown output languages fail closed: built-in filler removal is
/// skipped rather than applying a language profile speculatively.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputLanguageEvidence {
    UserSelected(String),
    ModelConstrained(String),
    /// The transcription model itself identified the language (audio-based
    /// LID, e.g. Whisper in auto mode).
    ModelDetected(String),
    /// Handy's spoken-language detector picked it, and the model ran with it.
    Detected(String),
    /// Detected from the transcribed text with high confidence, constrained to
    /// the model's supported languages. Weakest accepted evidence.
    TextDetected(String),
    TranslatedToEnglish,
    Unknown,
}

impl OutputLanguageEvidence {
    pub fn language(&self) -> Option<&str> {
        match self {
            Self::UserSelected(language)
            | Self::ModelConstrained(language)
            | Self::ModelDetected(language)
            | Self::Detected(language)
            | Self::TextDetected(language) => Some(language),
            Self::TranslatedToEnglish => Some("en"),
            Self::Unknown => None,
        }
    }
}

/// Filler tokens that are not lexical words in any language Handy's models can
/// output, so removing them cannot corrupt text regardless of the (possibly
/// unknown) output language. Kept deliberately conservative: anything that is a
/// real word somewhere ("um" pt/de, "ha" es, "ah"/"eh" interjections, "mm"
/// millimetres) belongs in the language-gated lists instead.
const UNIVERSAL_FILLER_WORDS: &[&str] = &[
    "uh", "uhm", "umm", "uhh", "uhhh", "ehh", "ehm", "ahm", "hmm", "hm", "mmm", "хм", "ммм",
];

/// Filler words that are only safe to remove with evidence for the output
/// language, because the same token is a real word elsewhere (e.g. Portuguese
/// "um" = "a/an", German "um" = "at/around", Spanish "ha" = "has").
fn gated_filler_words_for_language(lang: &str) -> &'static [&'static str] {
    let base_lang = lang.split(&['-', '_'][..]).next().unwrap_or(lang);

    match base_lang {
        "en" => &["um", "ah", "eh"],
        "de" => &["äh", "ähm"],
        "fr" => &["euh"],
        _ => &[],
    }
}

static MULTI_SPACE_PATTERN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s{2,}").unwrap());

/// Collapses repeated words (3+ repetitions) to a single instance.
/// E.g., "wh wh wh wh" -> "wh", "I I I I" -> "I"
fn collapse_stutters(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return text.to_string();
    }

    let mut result: Vec<&str> = Vec::new();
    let mut i = 0;

    while i < words.len() {
        let word = words[i];
        let word_lower = word.to_lowercase();

        if word_lower.chars().all(|c| c.is_alphabetic()) {
            // Count consecutive repetitions (case-insensitive)
            let mut count = 1;
            while i + count < words.len() && words[i + count].to_lowercase() == word_lower {
                count += 1;
            }

            // If 3+ repetitions, collapse to single instance
            if count >= 3 {
                result.push(word);
                i += count;
            } else {
                result.push(word);
                i += 1;
            }
        } else {
            result.push(word);
            i += 1;
        }
    }

    result.join(" ")
}

/// Whether a word appended to `kept` would open a sentence: nothing but
/// whitespace so far, or the last visible character ends a sentence.
fn opens_sentence(kept: &str) -> bool {
    kept.trim_end()
        .chars()
        .next_back()
        .is_none_or(|c| matches!(c, '.' | '!' | '?' | '…'))
}

/// Appends `segment` to `kept`. While `capital_owed` is set, the first
/// alphanumeric character of `segment` is uppercased and the debt is settled.
fn push_restoring_capital(kept: &mut String, segment: &str, capital_owed: &mut bool) {
    if *capital_owed {
        if let Some((index, first)) = segment.char_indices().find(|(_, c)| c.is_alphanumeric()) {
            *capital_owed = false;
            kept.push_str(&segment[..index]);
            kept.extend(first.to_uppercase());
            kept.push_str(&segment[index + first.len_utf8()..]);
            return;
        }
    }
    kept.push_str(segment);
}

/// Deletes every match of one filler pattern. A capitalized filler that opened
/// a sentence hands its capital to the word that takes its place, so
/// "Um, so I think" becomes "So I think" rather than "so I think".
fn remove_filler_matches(text: &str, pattern: &Regex) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut resume = 0;
    let mut capital_owed = false;

    for filler in pattern.find_iter(text) {
        push_restoring_capital(&mut kept, &text[resume..filler.start()], &mut capital_owed);
        let capitalized = filler.as_str().starts_with(char::is_uppercase);
        capital_owed |= capitalized && opens_sentence(&kept);
        resume = filler.end();
    }
    push_restoring_capital(&mut kept, &text[resume..], &mut capital_owed);

    kept
}

/// Removes filler words from transcription output when enabled.
///
/// Built-in removal is two-tiered: [`UNIVERSAL_FILLER_WORDS`] apply regardless
/// of language evidence, while [`gated_filler_words_for_language`] tokens are
/// only removed when the output language is known. A custom list is an
/// explicit user override and replaces both tiers without requiring language
/// evidence. `Some(empty vec)` disables removal, preserving the legacy
/// power-user setting. The master toggle takes precedence over both built-in
/// and custom lists.
///
/// # Arguments
/// * `text` - The raw transcription text to filter
/// * `language` - Evidence for the language of the transcription output
/// * `custom_filler_words` - Optional user-provided filler word list. `Some(vec)` overrides
///   language defaults; `Some(empty vec)` disables filtering; `None` uses language defaults.
/// * `enabled` - Whether filler-word removal is enabled
///
/// # Returns
/// The text with configured filler words removed
pub fn remove_filler_words(
    text: &str,
    language: &OutputLanguageEvidence,
    custom_filler_words: &Option<Vec<String>>,
    enabled: bool,
) -> String {
    if !enabled {
        return text.to_string();
    }

    // Build filler patterns from custom list or the built-in tiers
    let patterns: Vec<Regex> = match custom_filler_words {
        Some(words) => words
            .iter()
            .filter_map(|word| Regex::new(&format!(r"(?i)\b{}\b[,.]?", regex::escape(word))).ok())
            .collect(),
        None => UNIVERSAL_FILLER_WORDS
            .iter()
            .chain(
                language
                    .language()
                    .map(gated_filler_words_for_language)
                    .unwrap_or_default(),
            )
            .map(|word| Regex::new(&format!(r"(?i)\b{}\b[,.]?", regex::escape(word))).unwrap())
            .collect(),
    };

    // Remove filler words
    let mut filtered = text.to_string();
    for pattern in &patterns {
        filtered = remove_filler_matches(&filtered, pattern);
    }

    filtered
}

/// Applies non-filler transcription cleanup.
///
/// Kept separate from [`remove_filler_words`] so disabling filler deletion
/// does not also disable the existing repeated-word and whitespace cleanup.
pub fn normalize_transcription_output(text: &str) -> String {
    let mut normalized = collapse_stutters(text);

    // Clean up multiple spaces to single space
    normalized = MULTI_SPACE_PATTERN
        .replace_all(&normalized, " ")
        .to_string();

    // Trim leading/trailing whitespace
    normalized.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercise the complete cleanup sequence with an explicitly selected
    /// language. Individual tests below predate the split between filler
    /// removal and non-filler normalization.
    fn filter_transcription_output(
        text: &str,
        language: &str,
        custom_filler_words: &Option<Vec<String>>,
    ) -> String {
        let language = OutputLanguageEvidence::UserSelected(language.to_string());
        let filtered = remove_filler_words(text, &language, custom_filler_words, true);
        normalize_transcription_output(&filtered)
    }

    fn pair(heard: &str, term: &str) -> WordListMatch {
        WordListMatch {
            heard: heard.to_string(),
            term: term.to_string(),
        }
    }

    fn terms(list: &[&str]) -> Vec<String> {
        list.iter().map(|term| term.to_string()).collect()
    }

    /// The word list check's threshold (`word_list_check::CANDIDATE_THRESHOLD`).
    const CHECK: f64 = 0.22;

    #[test]
    fn a_name_with_an_umlaut_is_found_written_without_it() {
        let list = terms(&["Müller"]);
        for (text, heard) in [
            ("Ich habe mit Herrn Mueller gesprochen.", "Mueller"),
            ("Ich habe mit Herrn Muller gesprochen.", "Muller"),
            ("Ich habe mit Herrn Miller gesprochen.", "Miller"),
        ] {
            assert_eq!(
                word_list_candidates(text, &list, CHECK),
                vec![pair(heard, "Müller")],
                "{text}"
            );
        }
    }

    #[test]
    fn a_name_with_its_marks_heard_right_is_no_candidate() {
        let list = terms(&["Müller", "René", "Ольга", "Δημήτρης"]);
        let text = "Herr Müller, René, Ольга und Δημήτρης kommen.";
        assert!(word_list_candidates(text, &list, CHECK).is_empty());
    }

    #[test]
    fn latin_letters_with_marks_are_compared_by_their_sound() {
        for (term, heard) in [
            ("René", "Rene"),
            ("Strauß", "Strauss"),
            ("Søren", "Soren"),
            ("Łukasz", "Lukasch"),
            ("Françoise", "Francoise"),
            ("Núñez", "Nunez"),
            ("Dvořák", "Dvorak"),
            ("Jürgen", "Jurgen"),
            ("Šárka", "Sarka"),
            ("Ærø", "Aero"),
        ] {
            let text = format!("Heute kommt {heard} vorbei.");
            assert_eq!(
                word_list_candidates(&text, &terms(&[term]), CHECK),
                vec![pair(heard, term)],
                "{term}"
            );
        }
    }

    #[test]
    fn a_name_without_marks_is_found_written_with_them() {
        let found = word_list_candidates("Heute kommt Müller vorbei.", &terms(&["Mueller"]), CHECK);
        assert_eq!(found, vec![pair("Müller", "Mueller")]);
    }

    #[test]
    fn cyrillic_and_greek_are_compared_by_their_spelling() {
        for (term, text, heard) in [
            ("Ольга", "Вчера пришла Олга с работы.", "Олга"),
            ("Владимир", "Вчера звонил Владимер.", "Владимер"),
            ("Δημήτρης", "Ήρθε ο Δημητρης χθες.", "Δημητρης"),
        ] {
            assert_eq!(
                word_list_candidates(text, &terms(&[term]), CHECK),
                vec![pair(heard, term)],
                "{term}"
            );
        }
    }

    #[test]
    fn hangul_arabic_hebrew_and_devanagari_are_compared_by_their_spelling() {
        for (term, text, heard) in [
            ("김민수", "어제 김민주 씨를 만났어요.", "김민주"),
            ("محمد", "رأيت محمّد أمس.", "محمّد"),
            ("אברהם", "פגשתי את אַבְרָהָם אתמול.", "אַבְרָהָם"),
            ("अनुराधा", "कल अनुरधा आई थी।", "अनुरधा"),
        ] {
            assert_eq!(
                word_list_candidates(text, &terms(&[term]), CHECK),
                vec![pair(heard, term)],
                "{term}"
            );
        }
    }

    #[test]
    fn only_scripts_without_spaces_between_words_cant_be_searched() {
        for term in [
            "Müller",
            "René",
            "O'Brien",
            "Ольга",
            "Δημήτρης",
            "김민수",
            "محمد",
            "אברהם",
            "अनुराधा",
            "DanyWhere",
            "R2D2",
        ] {
            assert!(term_searchable(term), "{term}");
        }
        for term in ["王伟", "さくら", "サクラ", "สมชาย", "", "!!"] {
            assert!(!term_searchable(term), "{term}");
        }
    }

    #[test]
    fn a_confirmed_name_with_marks_is_put_in() {
        let list = terms(&["Müller"]);
        let text = "Herr Mueller kommt.";
        let confirmed = word_list_candidates(text, &list, CHECK);
        let (fixed, replaced) = apply_word_list_matches(text, &list, CHECK, &confirmed);
        assert_eq!(fixed, "Herr Müller kommt.");
        assert_eq!(
            replaced,
            vec![("Mueller".to_string(), "Müller".to_string())]
        );
    }

    /// The names and terms the false candidates in ordinary text are
    /// counted against: words people put into a word list, with and
    /// without marks and in other scripts.
    const MEASURED_TERMS: &[&str] = &[
        "DanyWhere",
        "Parakeet",
        "Whisper",
        "Claude",
        "GitHub",
        "Kubernetes",
        "Jakob",
        "Tauri",
        "Sharplight",
        "Okonkwo",
        "Brehmer",
        "Eilert",
        "Myokard",
        "Anna",
        "Peter",
        "Marek",
        "Ivan",
        "Müller",
        "René",
        "Ольга",
        "Dvořák",
        "Łukasz",
        "Françoise",
        "Søren",
        "Jürgen",
        "Šárka",
        "Núñez",
        "Δημήτρης",
        "Владимир",
        "Žofie",
        "Hélène",
        "Groß",
        "Čapek",
        "Ярослав",
        "Себастьян",
    ];

    /// Ordinary text without any of [`MEASURED_TERMS`], in four languages:
    /// whatever the search finds there is a false candidate.
    const ORDINARY: &[(&str, &str)] = &[
        ("de", include_str!("transcript_text/ordinary/de.txt")),
        ("fr", include_str!("transcript_text/ordinary/fr.txt")),
        ("cs", include_str!("transcript_text/ordinary/cs.txt")),
        ("ru", include_str!("transcript_text/ordinary/ru.txt")),
    ];

    /// The false candidates each language's text had before the search
    /// took letters with marks and other scripts (measured at the commit
    /// before, with the same texts and terms).
    const FALSE_BEFORE: &[(&str, usize)] = &[("de", 3), ("fr", 2), ("cs", 1), ("ru", 0)];

    #[test]
    fn ordinary_text_has_no_more_false_candidates_than_before() {
        let list = terms(MEASURED_TERMS);
        for (language, text) in ORDINARY {
            let found = word_list_candidates(text, &list, CHECK);
            let before = FALSE_BEFORE
                .iter()
                .find(|(l, _)| l == language)
                .map(|(_, n)| *n)
                .unwrap_or(0);
            println!("{language}: {} false candidates {found:?}", found.len());
            assert!(
                found.len() <= before,
                "{language}: {} false candidates, {before} before: {found:?}",
                found.len()
            );
        }
    }

    #[test]
    fn candidates_are_what_the_fuzzy_match_finds_and_nothing_is_replaced() {
        let terms = vec!["DanyWhere".to_string(), "Build".to_string()];
        let found = word_list_candidates("Ich teste Deniware und das Bild.", &terms, 0.18);
        assert_eq!(
            found,
            vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")]
        );
    }

    #[test]
    fn a_term_heard_right_is_no_candidate() {
        let terms = vec!["DanyWhere".to_string(), "GitHub".to_string()];
        assert!(word_list_candidates("DanyWhere auf github.", &terms, 0.18).is_empty());
    }

    #[test]
    fn a_term_already_standing_among_the_words_is_no_candidate() {
        // At a loose threshold the match takes "von DanyWhere" as one
        // candidate for "DanyWhere", and "Claude.md" for "Claude".
        let terms = vec!["DanyWhere".to_string(), "Claude".to_string()];
        let text = "Das kommt von DanyWhere und steht in Claude.md.";
        assert!(word_list_candidates(text, &terms, 0.30).is_empty());
    }

    #[test]
    fn a_term_heard_with_other_spacing_stays_a_candidate() {
        let terms = vec!["claude-alert".to_string()];
        let found = word_list_candidates("Starte Claude Alert neu.", &terms, 0.18);
        assert_eq!(found, vec![pair("Claude Alert", "claude-alert")]);
    }

    #[test]
    fn each_candidate_is_listed_once() {
        let terms = vec!["Build".to_string()];
        let found = word_list_candidates("Bild und Bild, Bild.", &terms, 0.18);
        assert_eq!(found, vec![pair("Bild", "Build")]);
    }

    #[test]
    fn only_confirmed_candidates_are_replaced() {
        let terms = vec!["DanyWhere".to_string(), "Build".to_string()];
        let (text, replaced) = apply_word_list_matches(
            "Deniware zeigt das Bild, deniware!",
            &terms,
            0.18,
            &[pair("Deniware", "DanyWhere"), pair("deniware", "DanyWhere")],
        );
        assert_eq!(text, "DanyWhere zeigt das Bild, DanyWhere!");
        assert_eq!(
            replaced,
            vec![
                ("Deniware".to_string(), "DanyWhere".to_string()),
                ("deniware".to_string(), "DanyWhere".to_string()),
            ]
        );
    }

    #[test]
    fn nothing_confirmed_leaves_the_text_as_heard() {
        let terms = vec!["Build".to_string()];
        let (text, replaced) = apply_word_list_matches("Schau dir das Bild an.", &terms, 0.18, &[]);
        assert_eq!(text, "Schau dir das Bild an.");
        assert!(replaced.is_empty());
    }

    #[test]
    fn replacements_are_reported_without_punctuation() {
        let words = vec!["Build".to_string()];
        let (text, replaced) =
            apply_custom_words_with_replacements("Schau dir das Bild an.", &words, 0.18);
        assert_eq!(text, "Schau dir das Build an.");
        assert_eq!(replaced, vec![("Bild".to_string(), "Build".to_string())]);
    }

    #[test]
    fn a_change_of_case_is_no_replacement() {
        let words = vec!["GitHub".to_string()];
        let (text, replaced) = apply_custom_words_with_replacements("auf github", &words, 0.18);
        assert_eq!(text, "auf GitHub");
        assert!(replaced.is_empty());
    }

    #[test]
    fn each_replacement_is_reported_once() {
        let words = vec!["Build".to_string()];
        let (_, replaced) =
            apply_custom_words_with_replacements("Bild und Bild, Bild.", &words, 0.18);
        assert_eq!(replaced, vec![("Bild".to_string(), "Build".to_string())]);
    }

    #[test]
    fn test_apply_custom_words_exact_match() {
        let text = "hello world";
        let custom_words = vec!["Hello".to_string(), "World".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "Hello World");
    }

    #[test]
    fn test_apply_custom_words_fuzzy_match() {
        let text = "helo wrold";
        let custom_words = vec!["hello".to_string(), "world".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "hello world");
    }

    #[test]
    fn test_preserve_case_pattern() {
        assert_eq!(preserve_case_pattern("HELLO", "world"), "WORLD");
        assert_eq!(preserve_case_pattern("Hello", "world"), "World");
        assert_eq!(preserve_case_pattern("hello", "WORLD"), "WORLD");
    }

    #[test]
    fn test_extract_punctuation() {
        assert_eq!(extract_punctuation("hello"), ("", ""));
        assert_eq!(extract_punctuation("!hello?"), ("!", "?"));
        assert_eq!(extract_punctuation("...hello..."), ("...", "..."));
    }

    #[test]
    fn test_extract_punctuation_uses_unicode_boundaries() {
        assert_eq!(extract_punctuation("你好。"), ("", "。"));
        assert_eq!(extract_punctuation("「你好」"), ("「", "」"));
        assert_eq!(extract_punctuation("你好！"), ("", "！"));
    }

    #[test]
    fn test_empty_custom_words() {
        let text = "hello world";
        let custom_words = vec![];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "hello world");
    }

    #[test]
    fn test_filter_filler_words() {
        let text = "So uhm I was thinking uh about this";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "So I was thinking about this");
    }

    #[test]
    fn test_filter_filler_words_case_insensitive() {
        let text = "UHM this is UH a test";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "This is a test");
    }

    #[test]
    fn test_filter_filler_words_with_punctuation() {
        let text = "Well, uhm, I think, uh. that's right";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "Well, I think, that's right");
    }

    #[test]
    fn test_filter_cleans_whitespace() {
        let text = "Hello    world   test";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "Hello world test");
    }

    #[test]
    fn test_filter_trims() {
        let text = "  Hello world  ";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "Hello world");
    }

    #[test]
    fn test_filter_combined() {
        let text = "  Uhm, so I was, uh, thinking about this  ";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "So I was, thinking about this");
    }

    #[test]
    fn test_filter_leading_filler_keeps_sentence_capital() {
        let result = filter_transcription_output("Um, so I think we should ship it.", "en", &None);
        assert_eq!(result, "So I think we should ship it.");

        let result = filter_transcription_output("That works. Um, let me check.", "en", &None);
        assert_eq!(result, "That works. Let me check.");

        // Mid-sentence there is no capital to hand over.
        let result = filter_transcription_output("He said, Um, not today.", "en", &None);
        assert_eq!(result, "He said, not today.");
    }

    #[test]
    fn test_filter_preserves_valid_text() {
        let text = "This is a completely normal sentence.";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "This is a completely normal sentence.");
    }

    #[test]
    fn test_filter_stutter_collapse() {
        let text = "w wh wh wh wh wh wh wh wh wh why";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "w wh why");
    }

    #[test]
    fn test_filter_stutter_short_words() {
        let text = "I I I I think so so so so";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "I think so");
    }

    #[test]
    fn test_filter_stutter_longer_words() {
        let text = "Check data doc doc doc doc documentation.";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "Check data doc documentation.");
    }

    #[test]
    fn test_filter_stutter_mixed_case() {
        let text = "No NO no NO no";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "No");
    }

    #[test]
    fn test_filter_stutter_preserves_two_repetitions() {
        let text = "no no is fine";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "no no is fine");
    }

    #[test]
    fn test_filter_english_removes_um() {
        let text = "um I think um this is good";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "I think this is good");
    }

    #[test]
    fn test_filter_portuguese_preserves_um() {
        // "um" means "a/an" in Portuguese
        let text = "um gato bonito";
        let result = filter_transcription_output(text, "pt", &None);
        assert_eq!(result, "um gato bonito");
    }

    #[test]
    fn test_filter_spanish_preserves_ha() {
        // "ha" means "has" in Spanish
        let text = "ha sido un buen día";
        let result = filter_transcription_output(text, "es", &None);
        assert_eq!(result, "ha sido un buen día");
    }

    #[test]
    fn test_filter_language_code_with_region() {
        // "pt-BR" should normalize to "pt"
        let text = "um gato bonito";
        let result = filter_transcription_output(text, "pt-BR", &None);
        assert_eq!(result, "um gato bonito");
    }

    #[test]
    fn test_filter_custom_filler_words_override() {
        let custom = Some(vec!["okay".to_string(), "right".to_string()]);
        let text = "okay so I think right this works";
        let result = filter_transcription_output(text, "en", &custom);
        assert_eq!(result, "so I think this works");
    }

    #[test]
    fn test_filter_custom_filler_words_empty_disables() {
        let custom = Some(vec![]);
        let text = "So uhm I was thinking uh about this";
        let result = filter_transcription_output(text, "en", &custom);
        // No filler words removed since custom list is empty
        assert_eq!(result, "So uhm I was thinking uh about this");
    }

    #[test]
    fn test_filter_unknown_language_still_removes_universal_fillers() {
        let text = "uh I think uhm this works";
        let result = filter_transcription_output(text, "xx", &None);
        assert_eq!(result, "I think this works");
    }

    #[test]
    fn test_filter_unknown_language_does_not_remove_um() {
        let text = "um I think this works";
        let result = filter_transcription_output(text, "xx", &None);
        assert_eq!(result, "um I think this works");
    }

    #[test]
    fn test_filter_unknown_evidence_removes_universal_keeps_gated() {
        let filtered = remove_filler_words(
            "uhh bueno hmm creo que um ha llegado",
            &OutputLanguageEvidence::Unknown,
            &None,
            true,
        );
        assert_eq!(
            normalize_transcription_output(&filtered),
            "bueno creo que um ha llegado"
        );

        let cyrillic = remove_filler_words(
            "хм я думаю ммм это работает",
            &OutputLanguageEvidence::Unknown,
            &None,
            true,
        );
        assert_eq!(
            normalize_transcription_output(&cyrillic),
            "я думаю это работает"
        );
    }

    #[test]
    fn test_filter_german_gated_fillers_require_evidence() {
        let text = "äh ich glaube ähm das passt";

        let unknown = remove_filler_words(text, &OutputLanguageEvidence::Unknown, &None, true);
        assert_eq!(normalize_transcription_output(&unknown), text);

        let result = filter_transcription_output(text, "de", &None);
        assert_eq!(result, "ich glaube das passt");
    }

    #[test]
    fn test_filter_preserves_millimetre_unit() {
        // "mm" was removed from the filler lists because it eats units.
        let text = "the screw is 5 mm long";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "the screw is 5 mm long");
    }

    #[test]
    fn test_filter_detected_evidence_unlocks_gated_fillers() {
        let model = remove_filler_words(
            "um I think this works",
            &OutputLanguageEvidence::ModelDetected("en".to_string()),
            &None,
            true,
        );
        assert_eq!(normalize_transcription_output(&model), "I think this works");

        let text = remove_filler_words(
            "euh je pense que ça marche",
            &OutputLanguageEvidence::TextDetected("fr".to_string()),
            &None,
            true,
        );
        assert_eq!(
            normalize_transcription_output(&text),
            "je pense que ça marche"
        );
    }

    #[test]
    fn test_filter_master_toggle_disables_custom_and_builtin_removal() {
        let text = "um customword I think";
        let language = OutputLanguageEvidence::UserSelected("en".to_string());
        let custom = Some(vec!["customword".to_string()]);

        let result = remove_filler_words(text, &language, &custom, false);

        assert_eq!(result, text);
    }

    #[test]
    fn test_filter_custom_words_apply_without_language_evidence() {
        let custom = Some(vec!["customword".to_string()]);
        let text = "customword should be removed but um should remain";

        let filtered = remove_filler_words(text, &OutputLanguageEvidence::Unknown, &custom, true);
        let result = normalize_transcription_output(&filtered);

        assert_eq!(result, "should be removed but um should remain");
    }

    #[test]
    fn test_apply_custom_words_ngram_two_words() {
        let text = "il cui nome è Charge B, che permette";
        let custom_words = vec!["ChargeBee".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert!(result.contains("ChargeBee,"), "unexpected result: {result}");
        assert!(!result.contains("Charge B"));
    }

    #[test]
    fn test_apply_custom_words_ngram_three_words() {
        let text = "use Chat G P T for this";
        let custom_words = vec!["ChatGPT".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert!(result.contains("ChatGPT"));
    }

    #[test]
    fn test_apply_custom_words_prefers_longer_ngram() {
        let text = "Open AI GPT model";
        let custom_words = vec!["OpenAI".to_string(), "GPT".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "OpenAI GPT model");
    }

    #[test]
    fn test_apply_custom_words_ngram_preserves_case() {
        let text = "CHARGE B is great";
        let custom_words = vec!["ChargeBee".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert!(result.contains("CHARGEBEE"));
    }

    #[test]
    fn test_apply_custom_words_ngram_with_spaces_in_custom() {
        // Custom word with space should also match against split words
        let text = "using Mac Book Pro";
        let custom_words = vec!["MacBook Pro".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "using MacBook Pro");
    }

    #[test]
    fn test_apply_custom_words_trailing_number_not_doubled() {
        // Verify that trailing non-alpha chars (like numbers) aren't double-counted
        // between build_ngram stripping them and extract_punctuation capturing them
        let text = "use GPT4 for this";
        let custom_words = vec!["GPT-4".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        // Should NOT produce "GPT-44" (double-counting the trailing 4)
        assert!(
            !result.contains("GPT-44"),
            "got double-counted result: {}",
            result
        );
    }

    #[test]
    fn test_apply_custom_words_matches_ampersand_word() {
        let text = "send it to RD for review";
        let custom_words = vec!["R&D".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.18);
        assert_eq!(result, "send it to R&D for review");
    }

    #[test]
    fn test_apply_custom_words_matches_spoken_ampersand_word() {
        let text = "send it to R and D for review";
        let custom_words = vec!["R&D".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.18);
        assert_eq!(result, "send it to R&D for review");
    }

    #[test]
    fn test_apply_custom_words_preserves_ampersand_word() {
        let text = "send it to R&D for review";
        let custom_words = vec!["R&D".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.18);
        assert_eq!(result, "send it to R&D for review");
    }

    #[test]
    fn test_apply_custom_words_handles_unicode_punctuation() {
        let text = "「Handee。」";
        let custom_words = vec!["Handy".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "「Handy。」");
    }

    #[test]
    fn test_apply_custom_words_skips_cjk_fuzzy_matching() {
        let text = "你好。";
        let custom_words = vec!["你号".to_string()];
        let result = apply_custom_words(text, &custom_words, 1.0);
        assert_eq!(result, text);
    }
}
