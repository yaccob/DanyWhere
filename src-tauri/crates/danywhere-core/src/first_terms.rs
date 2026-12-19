//! DanyWhere: the names and terms the first setup asks for, in its step
//! "Try it out!" (decided by the user on 2026-12-15).
//! After holding and tapping, the person says their name, sees what the
//! speech model wrote, and corrects it; more terms can be typed. They go
//! into the word list of the defaults (`custom_words`).
//!
//! What the setup may promise for them is one answer ([`way`]), which the
//! app acts by too: the dictation's speech model takes the word list while
//! it recognizes (Whisper, here or on a Sharplight server,
//! [`recognition_takes`]), or the word list check
//! (`word_list_check::whom`) or post-processing gets them, or nothing
//! helps, and the setup doesn't ask. Where the check helps, saving the
//! terms switches it on (`word_list_check::switch_on`), and so does the
//! end of the setup with the way chosen last ([`settle`]): names entered
//! with Whisper and a change to Parakeet afterwards are checked all the
//! same. Where the check is the help, a term its search can't find (a
//! script without spaces between words) is named ([`not_found`]).
//!
//! The account's full name is offered as a suggestion only
//! ([`account_suggestion`]); it reaches the list only by the person's
//! press. Nothing here logs a term or a name.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dictation_place::DictationPlace;
use crate::settings::AppSettings;
use crate::word_list_check::CheckAsks;

/// At most this many terms come from the setup; more on the page Word
/// Lists.
pub const MAX_TERMS: usize = 10;

/// The longest term the word lists take (`MAX_WORD_LENGTH` of the page,
/// `src/lib/utils/wordLists.ts`).
pub const MAX_TERM_CHARS: usize = 50;

/// What helps a term of the word list in a dictation as it would go now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TermsHelp {
    /// The speech model takes the word list while it recognizes (Whisper):
    /// "From now on DanyWhere spells them right."
    Recognition,
    /// The word list check or post-processing corrects a term the model
    /// wrote wrong: "DanyWhere spells them right when it checks your
    /// text."
    Check,
    /// Nothing does: the setup doesn't ask.
    Nothing,
}

/// What the setup's names exercise does on this computer now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TermsWay {
    pub help: TermsHelp,
    /// A second take of the name is offered: only where it will show the
    /// term spelled right, which recognition with the word list does
    /// itself; a check corrects only what sounds close enough.
    pub second_try: bool,
}

/// Whether the speech model of a dictation at `place` takes the word list
/// while it recognizes: `here`, what the model does on this computer
/// (`model_spec::vocabulary_by_architecture`); `server`, what the server's
/// model does (a Sharplight server's `takes_prompt`; `None` or `false` for
/// a DanyWhere server, whose protocol gives a run its language only).
/// `None` where nothing transcribes a dictation now.
pub fn recognition_takes(
    place: Option<&DictationPlace>,
    here: bool,
    server: Option<bool>,
) -> Option<bool> {
    match place? {
        DictationPlace::Local { .. } | DictationPlace::LocalServerDown { .. } => Some(here),
        DictationPlace::DanywhereServer | DictationPlace::Server { .. } => {
            Some(server.unwrap_or(false))
        }
        DictationPlace::WaitsInHistory { .. }
        | DictationPlace::NoServerNoFiles { .. }
        | DictationPlace::NoServerDoesNotRunHere { .. }
        | DictationPlace::ServerDoesNotOfferNoFiles { .. } => None,
    }
}

/// What the setup may promise for terms, from whether the dictation's
/// recognition takes them ([`recognition_takes`]) and whom the word list
/// check would ask (`CheckAsks::of`, whatever its switch says).
pub fn way(recognition: Option<bool>, check: &CheckAsks) -> TermsWay {
    let help = match recognition {
        None => TermsHelp::Nothing,
        Some(true) => TermsHelp::Recognition,
        Some(false) => match check {
            CheckAsks::Provider { .. } | CheckAsks::Server { .. } => TermsHelp::Check,
            CheckAsks::Never
            | CheckAsks::Unsupported { .. }
            | CheckAsks::Missing
            | CheckAsks::ServerCantCheck { .. } => TermsHelp::Nothing,
        },
    };
    TermsWay {
        help,
        second_try: help == TermsHelp::Recognition,
    }
}

/// `input` as the word lists keep a term: without the characters that
/// would break a model's prompt's tags and quotes (`<>"`), white space
/// collapsed, trimmed, as the page Word Lists does (`normalizeWord`); an
/// apostrophe (' and ’), a hyphen and a dot stay ("O'Brien"). `None`
/// without a letter or digit, or longer than [`MAX_TERM_CHARS`].
pub fn term(input: &str) -> Option<String> {
    let kept: String = input
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | '"'))
        .collect();
    let term = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let length = term.chars().count();
    (term.chars().any(char::is_alphanumeric) && length <= MAX_TERM_CHARS).then_some(term)
}

/// The account's full name as the setup suggests it: only a name with at
/// least two letters and without "@", as a term ([`term`]); `None`
/// otherwise.
pub fn account_suggestion(full_name: &str) -> Option<String> {
    if full_name.contains('@') {
        return None;
    }
    let name = term(full_name)?;
    (name.chars().filter(|c| c.is_alphabetic()).count() >= 2).then_some(name)
}

/// Puts the setup's `wanted` terms into the defaults' word list
/// (`custom_words`), call it inside `update_settings`. `ours` are the
/// terms the setup put there before: those no longer wanted go, those
/// still wanted stay where they are, new ones are appended, and a term the
/// list had before the setup is neither added again nor taken away. At
/// most [`MAX_TERMS`] are taken. Where the check helps (`way`), it is
/// switched on. Returns the terms the setup has in the list now, for the
/// next call's `ours`.
pub fn save(
    settings: &mut AppSettings,
    ours: &[String],
    wanted: &[String],
    way: &TermsWay,
) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for wanted in wanted.iter().filter_map(|wanted| term(wanted)) {
        if terms.len() == MAX_TERMS {
            break;
        }
        if !terms.contains(&wanted) {
            terms.push(wanted);
        }
    }
    settings
        .custom_words
        .retain(|word| terms.contains(word) || !ours.contains(word));
    let mut now = Vec::new();
    for term in terms.iter() {
        if !settings.custom_words.contains(term) {
            settings.custom_words.push(term.clone());
            now.push(term.clone());
        } else if ours.contains(term) {
            now.push(term.clone());
        }
    }
    if way.help == TermsHelp::Check && !terms.is_empty() {
        crate::word_list_check::switch_on(settings);
    }
    now
}

/// At the end of the setup: where the check helps with the way chosen
/// last, and the setup put terms into the list (`ours`), the check is
/// switched on; else nothing changes. Call it inside `update_settings`.
pub fn settle(settings: &mut AppSettings, ours: &[String], way: &TermsWay) {
    if way.help == TermsHelp::Check && !ours.is_empty() {
        crate::word_list_check::switch_on(settings);
    }
}

/// The `terms` the setup's promise doesn't hold for with `way`: where the
/// check is the help, those its search can't find in a transcript
/// (`transcript_text::term_searchable`: a script without spaces between
/// words, Chinese, Japanese, Thai …); none where recognition takes the
/// list, which it does in any script, or where nothing helps.
pub fn not_found(terms: &[String], way: &TermsWay) -> Vec<String> {
    if way.help != TermsHelp::Check {
        return Vec::new();
    }
    terms
        .iter()
        .filter(|term| !crate::transcript_text::term_searchable(term))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests;
