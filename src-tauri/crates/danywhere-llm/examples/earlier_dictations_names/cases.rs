//! The cases (`cases.json`) and how an answer to one is judged.

use std::path::Path;

use serde::Deserialize;

/// One case.
#[derive(Debug, Clone, Deserialize)]
pub struct Case {
    pub id: String,
    /// One of the cases one comes upon at once: a rare name, misheard,
    /// written rightly in the earlier dictation.
    pub obvious: bool,
    /// Why it is hard, in one sentence.
    pub why: String,
    /// The word lists' terms the dictation carries.
    #[serde(default)]
    pub terms: Vec<String>,
    /// Earlier dictations from the same place, oldest first.
    pub earlier: Vec<String>,
    /// The new dictation as the recognizer gave it.
    pub heard: String,
    /// What should come out, for the reader.
    pub expected: String,
    /// What the answer must hold.
    pub must: Vec<String>,
    /// What it must not hold.
    pub must_not: Vec<String>,
    /// One of these it must hold, where given.
    #[serde(default)]
    pub any_of: Vec<String>,
}

#[derive(Deserialize)]
struct File {
    cases: Vec<Case>,
}

/// The cases of `path`.
pub fn read(path: &Path) -> Result<Vec<Case>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The cases of a file's `text`.
pub fn parse(text: &str) -> Result<Vec<Case>, String> {
    let file: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
    Ok(file.cases)
}

/// What became of a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    AsExpected,
    Different,
    /// The flow gave no text: the request failed, timed out or its answer
    /// was no text.
    Error,
    /// Nothing was sent.
    DryRun,
}

impl Verdict {
    pub fn word(self) -> &'static str {
        match self {
            Verdict::AsExpected => "as expected",
            Verdict::Different => "different",
            Verdict::Error => "error",
            Verdict::DryRun => "dry run",
        }
    }
}

/// The verdict on `answer` to `case`.
pub fn judge(case: &Case, answer: &str) -> Verdict {
    let holds = |text: &String| answer.contains(text.as_str());
    let right = case.must.iter().all(holds)
        && !case.must_not.iter().any(holds)
        && (case.any_of.is_empty() || case.any_of.iter().any(holds));
    if right {
        Verdict::AsExpected
    } else {
        Verdict::Different
    }
}
