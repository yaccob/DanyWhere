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
//! - a word heard in small letters after one with a capital is no name as the
//!   recognition wrote it, and must be near by itself ("Swetnick gerade" for
//!   "Zwettnik Gerlinde"). A dictation all in small letters says nothing of
//!   that kind.

use super::{surname_forms, within, word_distance, Heard, Name, Spoken, NEAR};

/// How many edits per letter of the longer the end of a name and what was
/// heard in its place may be apart.
const END_NEAR: f64 = 0.43;

/// The same where their consonants are within [`NEAR`].
const END_NEAR_BY_CONSONANTS: f64 = 0.45;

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
        comparisons: &mut usize,
    ) -> bool {
        let heard = &self.texts[text];
        let capitals = &heard.capitals[start..start + length];
        let words = name.keys.len();
        (1..length).any(|from| {
            let joined: Option<String> = heard.keys[start + from..start + length]
                .iter()
                .map(|key| key.as_deref())
                .collect();
            let Some(joined) = joined else {
                return false;
            };
            let small = capitals[0] && !capitals[from..].contains(&true);
            let forms = surname_forms(&joined);
            let first_end = if from == length - 1 { 1 } else { words - 1 };
            (first_end..words).any(|at| {
                let several;
                let end = if at == words - 1 {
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
                        somewhat_alike(end, form)
                    }
                })
            })
        })
    }
}

/// Whether `heard` may be the name's end `end` misheard, see the module's
/// comment.
fn somewhat_alike(end: &Spoken, heard: &Spoken) -> bool {
    match (&end.sounds, &heard.sounds) {
        (Some(end), Some(heard)) => end.iter().zip(heard).any(|(end, heard)| {
            apart_at_most(end, heard, END_NEAR)
                || (apart_at_most(end, heard, END_NEAR_BY_CONSONANTS)
                    && apart_at_most(&consonants(end), &consonants(heard), NEAR))
        }),
        (None, None) => apart_at_most(&end.letters, &heard.letters, END_NEAR),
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
