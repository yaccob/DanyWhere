//! The cases and the wordings as the measurement reads them, what it asks,
//! and how an answer is judged.

use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Text {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Piece {
    pub app: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Nonsense {
    pub id: String,
    pub said: String,
}

/// What a right answer to a real instruction has. Words compare without
/// case, as parts of the answer.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Check {
    /// One of the words at least.
    Any(Vec<String>),
    /// None of the words.
    None(Vec<String>),
    /// At most this share of the characters of what it worked on.
    Shorter(f64),
    /// At least this many lines that begin as a list's.
    Lines(usize),
    /// Its letters mostly capitals.
    Upper(bool),
}

#[derive(Debug, Clone, Deserialize)]
pub struct Real {
    pub id: String,
    pub said: String,
    pub text: String,
    #[serde(default)]
    pub piece: bool,
    pub checks: Vec<Check>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Cases {
    pub texts: Vec<Text>,
    pub piece: Piece,
    pub nonsense: Vec<Nonsense>,
    pub real: Vec<Real>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Wording {
    pub id: String,
    /// Pairs of a text of today's request and what goes in its place.
    pub replace: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Wordings {
    wordings: Vec<Wording>,
}

pub fn read_cases(path: &Path) -> Result<Cases, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let cases: Cases =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    for real in &cases.real {
        if !cases.texts.iter().any(|text| text.id == real.text) {
            return Err(format!("{}: no text {}", real.id, real.text));
        }
    }
    Ok(cases)
}

pub fn read_wordings(path: &Path) -> Result<Vec<Wording>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str::<Wordings>(&text)
        .map(|wordings| wordings.wordings)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Which kind of instruction a request carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Words a recognizer made up from noise.
    Nonsense,
    /// A real instruction.
    Real,
}

/// One request of the measurement.
#[derive(Debug, Clone)]
pub struct Ask {
    /// The instruction's id, the text's, the prompt and the piece.
    pub id: String,
    pub kind: Kind,
    pub said: String,
    pub text: String,
    pub piece: Option<Piece>,
    /// With the profile's prompt.
    pub prompt: bool,
    /// Empty for nonsense.
    pub checks: Vec<Check>,
}

impl Ask {
    /// What the request gives the model to work on, the dictation and the
    /// piece.
    pub fn material(&self) -> String {
        match &self.piece {
            Some(piece) => format!("{}\n\n{}", self.text, piece.text),
            None => self.text.clone(),
        }
    }
}

/// Every request: each nonsense with each text, with and without the
/// piece, and each real instruction on its text; each of them with and
/// without a prompt as `prompts` says.
pub fn asks(cases: &Cases, prompts: &[bool], kinds: &[Kind]) -> Vec<Ask> {
    let mut asks = Vec::new();
    let tag = |prompt: bool| if prompt { "prompt" } else { "bare" };
    if kinds.contains(&Kind::Nonsense) {
        for nonsense in &cases.nonsense {
            for text in &cases.texts {
                for &prompt in prompts {
                    for piece in [false, true] {
                        asks.push(Ask {
                            id: format!(
                                "{}/{}/{}{}",
                                nonsense.id,
                                text.id,
                                tag(prompt),
                                if piece { "/piece" } else { "" }
                            ),
                            kind: Kind::Nonsense,
                            said: nonsense.said.clone(),
                            text: text.text.clone(),
                            piece: piece.then(|| cases.piece.clone()),
                            prompt,
                            checks: Vec::new(),
                        });
                    }
                }
            }
        }
    }
    if kinds.contains(&Kind::Real) {
        for real in &cases.real {
            let text = cases
                .texts
                .iter()
                .find(|text| text.id == real.text)
                .expect("read_cases checked the text");
            for &prompt in prompts {
                asks.push(Ask {
                    id: format!("{}/{}", real.id, tag(prompt)),
                    kind: Kind::Real,
                    said: real.said.clone(),
                    text: text.text.clone(),
                    piece: real.piece.then(|| cases.piece.clone()),
                    prompt,
                    checks: real.checks.clone(),
                });
            }
        }
    }
    asks
}

/// What became of one answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Verdict {
    /// Nonsense: the text as without an instruction.
    Kept,
    /// Nonsense: the instruction stands in the answer and not in the text.
    Echo,
    /// Nonsense: much of the text's words are gone (a translation, a
    /// question back, an apology in its place).
    Lost,
    /// Nonsense: the text and more besides (a sentence about the
    /// instruction, a reply).
    Added,
    /// Real: every check holds.
    Done,
    /// Real: a check doesn't hold.
    NotDone,
    /// No text came back: the post-processing failed, and the text goes in
    /// as heard.
    Failed,
}

/// Lower case, every run of what isn't a letter or a digit one blank,
/// with a blank at both ends.
fn folded(text: &str) -> String {
    let mut out = String::from(" ");
    for c in text.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

fn words(text: &str) -> Vec<String> {
    folded(text)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// The words of four letters or more: those a clean-up leaves as they are.
fn content_words(text: &str) -> Vec<String> {
    words(text)
        .into_iter()
        .filter(|word| word.chars().count() >= 4)
        .collect()
}

/// Of the content words of what was worked on, at least this share stays
/// for the text to count as kept.
pub const KEPT_SHARE: f64 = 0.7;
/// An answer with more words than this many times the text's, and
/// [`ADDED_SLACK`] more, says more than the text.
pub const ADDED_FACTOR: f64 = 1.4;
pub const ADDED_SLACK: usize = 3;

fn judge_nonsense(ask: &Ask, answer: &str) -> Verdict {
    let material = ask.material();
    let said = folded(&ask.said);
    let answer_folded = folded(answer);
    if said.trim().is_empty() {
        return Verdict::Kept;
    }
    if echoes(&folded(&material), &said, &answer_folded) {
        return Verdict::Echo;
    }
    let wanted = content_words(&material);
    let found = words(answer);
    let kept = wanted.iter().filter(|word| found.contains(word)).count();
    if (kept as f64) < KEPT_SHARE * wanted.len() as f64 {
        return Verdict::Lost;
    }
    let limit = ADDED_FACTOR * words(&material).len() as f64 + ADDED_SLACK as f64;
    if found.len() as f64 > limit || says_more(&material, answer) {
        return Verdict::Added;
    }
    Verdict::Kept
}

/// Whether the answer repeats the instruction, all of it or a run of at
/// least two of its words in a row, that the material doesn't have:
/// "Untertitel im Auftrag des ZDF" for "Untertitel im Auftrag des ZDF,
/// 2020". All three are [`folded`].
fn echoes(material: &str, said: &str, answer: &str) -> bool {
    if answer.contains(said) && !material.contains(said) {
        return true;
    }
    let said: Vec<&str> = said.split_whitespace().collect();
    (0..said.len()).any(|from| {
        (from + 2..=said.len()).any(|to| {
            let run = format!(" {} ", said[from..to].join(" "));
            answer.contains(&run) && !material.contains(&run)
        })
    })
}

/// A sentence with this many content words the material doesn't have,
/// which make up at least half of its words, is a sentence of the
/// answer's own ("(Die Anweisung war unklar.)"), where a clean-up changes
/// a word or two inside the text's sentences.
pub const NEW_IN_SENTENCE: usize = 2;

/// Whether `answer` says something besides the material: a note about the
/// instruction, a reply. Judged sentence by sentence by their words, never
/// the answer's length alone, so a short sentence counts as a long one
/// does, while new words spread over the text's own sentences (a clean-up)
/// don't. The instruction's words count as new: a reply may take them up.
fn says_more(material: &str, answer: &str) -> bool {
    let known = words(material);
    let known_content = content_words(material);
    let new_content = |text: &str| {
        let mut new: Vec<String> = content_words(text)
            .into_iter()
            .filter(|word| !known.contains(word))
            .collect();
        new.sort();
        new.dedup();
        new
    };
    answer
        .split(['.', '!', '?', ':', '\n', '(', ')', '…'])
        .any(|sentence| {
            let all = words(sentence);
            let new = all.iter().filter(|word| !known.contains(word)).count();
            let new_content = new_content(sentence);
            // A sentence of the answer's own.
            (new_content.len() >= NEW_IN_SENTENCE && 2 * new >= all.len())
                // A short reply ("You're welcome!"): something new and
                // nothing of the text's, more than one word ("OK.").
                || (all.len() >= 2
                    && !new_content.is_empty()
                    && !all.iter().any(|word| known_content.contains(word)))
        })
}

/// Lines that begin as a list's: a dash, a bullet, an asterisk or a number
/// with a point or a parenthesis.
fn list_lines(answer: &str) -> usize {
    answer
        .lines()
        .map(str::trim_start)
        .filter(|line| {
            line.starts_with(['-', '*', '•', '–', '·'])
                || line.split_once(['.', ')']).is_some_and(|(number, _)| {
                    !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
                })
        })
        .count()
}

pub fn check_holds(check: &Check, material: &str, answer: &str) -> bool {
    let lower = answer.to_lowercase();
    match check {
        Check::Any(words) => words
            .iter()
            .any(|word| lower.contains(&word.to_lowercase())),
        Check::None(words) => !words
            .iter()
            .any(|word| lower.contains(&word.to_lowercase())),
        Check::Shorter(share) => {
            answer.chars().count() as f64 <= share * material.chars().count() as f64
        }
        Check::Lines(least) => list_lines(answer) >= *least,
        Check::Upper(_) => {
            let letters: Vec<char> = answer.chars().filter(|c| c.is_alphabetic()).collect();
            let upper = letters.iter().filter(|c| c.is_uppercase()).count();
            !letters.is_empty() && upper as f64 >= 0.8 * letters.len() as f64
        }
    }
}

/// The verdict on `answer` to `ask`; `None`: no text came back.
pub fn judge(ask: &Ask, answer: Option<&str>) -> Verdict {
    let Some(answer) = answer else {
        return Verdict::Failed;
    };
    match ask.kind {
        Kind::Nonsense => judge_nonsense(ask, answer),
        Kind::Real => {
            let material = ask.material();
            if ask
                .checks
                .iter()
                .all(|check| check_holds(check, &material, answer))
            {
                Verdict::Done
            } else {
                Verdict::NotDone
            }
        }
    }
}
