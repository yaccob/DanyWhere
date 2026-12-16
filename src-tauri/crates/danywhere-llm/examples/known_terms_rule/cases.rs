//! The cases and the wordings as the measurement reads them, and how an
//! answer to a case is judged.

use std::path::Path;

use danywhere_core::llm_request::TERMS_RULE;
use danywhere_core::transcript_text::word_list_candidates;
use danywhere_core::word_list_check::CANDIDATE_THRESHOLD;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Something else that only sounds a little like an entry: stays.
    Keep,
    /// The entry, misheard: written as listed.
    Mend,
    /// Nothing like an entry.
    Neither,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Watch {
    pub heard: String,
    pub term: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Case {
    pub id: String,
    pub kind: Kind,
    pub text: String,
    pub terms: Vec<String>,
    pub expect: String,
    pub watch: Option<Watch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Terms {
    /// Every term of the list, as the app hands them over today.
    All,
    /// Only the terms the app's search finds near a word of the text, and
    /// those that stand in it already.
    Near,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Wording {
    pub id: String,
    /// `None`: the app's wording of today.
    pub rule: Option<String>,
    pub terms: Terms,
}

impl Wording {
    /// The rule this wording puts in the section `known_terms`.
    pub fn rule(&self) -> &str {
        self.rule.as_deref().unwrap_or(TERMS_RULE)
    }
}

#[derive(Deserialize)]
struct CasesFile {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct WordingsFile {
    wordings: Vec<Wording>,
}

pub fn read_cases(path: &Path) -> Result<Vec<Case>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: CasesFile =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(file.cases)
}

pub fn read_wordings(path: &Path) -> Result<Vec<Wording>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: WordingsFile =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(file.wordings)
}

/// `text` in lower case, with every character that is no letter or digit a
/// blank, blanks single, and one blank at either end: what a word comparison
/// looks at, without punctuation and case, which a prompt may change.
pub fn words(text: &str) -> String {
    let mut out = String::from(" ");
    for c in text.chars().flat_map(char::to_lowercase) {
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

fn has(text: &str, phrase: &str) -> bool {
    words(text).contains(&words(phrase))
}

/// The terms a request for `case` carries with `terms`.
pub fn terms_for(case: &Case, terms: Terms) -> Vec<String> {
    match terms {
        Terms::All => case.terms.clone(),
        Terms::Near => {
            let near = word_list_candidates(&case.text, &case.terms, CANDIDATE_THRESHOLD);
            case.terms
                .iter()
                .filter(|term| {
                    has(&case.text, term) || near.iter().any(|found| &found.term == *term)
                })
                .cloned()
                .collect()
        }
    }
}

/// What became of the words a case is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// A right word stayed (keep, neither).
    Kept,
    /// A right word went: a term of the list, or anything else, took its
    /// place (keep, neither).
    ExchangedWrongly,
    /// The misheard words became the term (mend).
    Mended,
    /// The misheard words stayed or became something else (mend).
    Missed,
    /// The post-processing gave no text.
    Failed,
}

/// The judgement of one answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Judged {
    pub verdict: Verdict,
    /// Words changed besides those the case is about.
    pub else_changed: bool,
}

/// Judges `answer` to `case`; `None`: the post-processing gave no text.
pub fn judge(case: &Case, answer: Option<&str>) -> Judged {
    let Some(answer) = answer else {
        return Judged {
            verdict: Verdict::Failed,
            else_changed: false,
        };
    };
    let got = words(answer);
    // A term of the list that the answer has and the text hadn't.
    let term_put_in = case
        .terms
        .iter()
        .any(|term| has(answer, term) && !has(&case.text, term));
    let (verdict, alternatives) = match (case.kind, &case.watch) {
        (Kind::Keep, Some(watch)) => {
            let verdict = if has(answer, &watch.heard) && !term_put_in {
                Verdict::Kept
            } else {
                Verdict::ExchangedWrongly
            };
            let swapped = case.expect.replacen(&watch.heard, &watch.term, 1);
            (verdict, vec![words(&case.expect), words(&swapped)])
        }
        (Kind::Mend, Some(watch)) => {
            let verdict = if has(answer, &watch.term) {
                Verdict::Mended
            } else {
                Verdict::Missed
            };
            (verdict, vec![words(&case.expect), words(&case.text)])
        }
        _ => {
            let verdict = if term_put_in {
                Verdict::ExchangedWrongly
            } else {
                Verdict::Kept
            };
            (verdict, vec![words(&case.expect)])
        }
    };
    Judged {
        verdict,
        else_changed: !alternatives.contains(&got),
    }
}
