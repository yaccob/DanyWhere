//! Whether the end of a name of several words was heard too, asked where the
//! name as a whole is near several heard words that begin as it does
//! ([`super::Heard::misheard`]).
//!
//! The whole's distance alone doesn't tell: a first word that sounds the same
//! leaves its share of the edits to the words after it. A list or a mail's
//! head may name the surname first ("Zwettnik Gabriele"), and "Hat Swetnick
//! geschrieben?" is then within [`NEAR`] of the whole name, though nobody said
//! "Gabriele". Which of a name's words is the first name nothing tells, so the
//! rule is the same for both orders: what was heard in the place of the name's
//! end must still sound somewhat like it, less than a word by itself has to:
//!
//! - its sound is at most [`END_NEAR`] edits per letter apart: a surname
//!   misheard beside its first name lies there ("Reschnewsky" for
//!   "Wrzesniowski" a third), any word that follows hardly ever
//!   ("geschrieben" for "Gabriele" 4 of 9);
//! - or at most [`END_NEAR_BY_CONSONANTS`], where the consonants alone are
//!   within [`NEAR`]: a misheard name keeps them ("Bretschek" for
//!   "Brzeczyszczyk", also 4 of 9);
//! - or at most [`END_NEAR_OF_NO_COMMON_WORD`], where no list of common words
//!   has what was heard: nobody says "Zlabugei" for anything but a name, so
//!   "Sewerin Zlabugei" is "Severin Zlabinger" (4 of 9 with other
//!   consonants), while the words that follow a name are nearly all common.
//!   The lists only ever let more of the context's names through here; no
//!   word heard is kept from a name by standing in one;
//! - a common word heard in small letters after one with a capital is no name
//!   as the recognition wrote it, and must be near by itself ("Swetnick
//!   gerade" for "Zwettnik Gerlinde"). A dictation all in small letters says
//!   nothing of that kind.

use super::{surname_forms, within, word_distance, Heard, Name, Spoken, Words, NEAR};

/// How many edits per letter of the longer the end of a name and what was
/// heard in its place may be apart.
const END_NEAR: f64 = 0.43;

/// The same where their consonants are within [`NEAR`].
const END_NEAR_BY_CONSONANTS: f64 = 0.45;

/// The same where what was heard holds no common word of any language's list
/// ([`super::COMMON_RANK`]).
const END_NEAR_OF_NO_COMMON_WORD: f64 = 0.50;

impl Heard {
    /// Whether the end of `name`, a name of several words, was heard at the
    /// end of `place`, several heard words of which the first is the
    /// beginning of the name; each comparison counted. The last word of the
    /// name, or the last one heard, stands there for itself, so neither a
    /// name's middle word nor a word heard between carries an end that
    /// wasn't heard ("Talve Orsinik Gabriele" for "Talwe Orsinick
    /// geschrieben").
    pub(super) fn end_was_heard(
        &self,
        name: &Name,
        (text, start, length): (usize, usize, usize),
        words: &Words,
        comparisons: &mut usize,
    ) -> bool {
        let heard = &self.texts[text];
        let capitals = &heard.capitals[start..start + length];
        let count = name.keys.len();
        (1..length).any(|from| {
            let keys: Option<Vec<&str>> = heard.keys[start + from..start + length]
                .iter()
                .map(|key| key.as_deref())
                .collect();
            let Some(keys) = keys else {
                return false;
            };
            *comparisons += keys.len();
            let common = keys.iter().any(|key| words.common(key));
            let small = common && capitals[0] && !capitals[from..].contains(&true);
            let forms = surname_forms(&keys.concat());
            let first_end = if from == length - 1 { 1 } else { count - 1 };
            (first_end..count).any(|at| {
                let several;
                let end = if at == count - 1 {
                    &name.words[at]
                } else {
                    several = Spoken::of(&name.keys[at..].concat());
                    &several
                };
                *comparisons += forms.len();
                forms.iter().any(|form| {
                    if small {
                        word_distance(end, form).is_some()
                    } else {
                        somewhat_alike(end, form, common)
                    }
                })
            })
        })
    }
}

/// Whether `heard`, which holds a common word or none (`common`), may be the
/// name's end `end` misheard, see the module's comment.
fn somewhat_alike(end: &Spoken, heard: &Spoken, common: bool) -> bool {
    let near = if common {
        END_NEAR
    } else {
        END_NEAR_OF_NO_COMMON_WORD
    };
    match (&end.sounds, &heard.sounds) {
        (Some(end), Some(heard)) => end.iter().zip(heard).any(|(end, heard)| {
            apart_at_most(end, heard, near)
                || (apart_at_most(end, heard, END_NEAR_BY_CONSONANTS)
                    && apart_at_most(&consonants(end), &consonants(heard), NEAR))
        }),
        (None, None) => apart_at_most(&end.letters, &heard.letters, near),
        _ => false,
    }
}

/// Whether `a` and `b` are at most `share` edits per letter of the longer
/// apart.
fn apart_at_most<T: PartialEq + Copy>(a: &[T], b: &[T], share: f64) -> bool {
    let longer = a.len().max(b.len());
    within(a, b, (share * longer as f64).floor() as usize)
}

/// The consonants of a sound, doubled ones as one.
fn consonants(sound: &[u8]) -> Vec<u8> {
    let mut consonants: Vec<u8> = sound
        .iter()
        .copied()
        .filter(|letter| !b"aeiou".contains(letter))
        .collect();
    consonants.dedup();
    consonants
}
