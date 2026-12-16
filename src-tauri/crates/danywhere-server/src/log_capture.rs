//! The log of this crate's tests, kept: every line of every test, with its
//! level, for the tests that say what the server's log never holds.
//!
//! A process has one logger, so the tests that read the log share this one
//! and tell their lines apart by what is in them (a session's label, a word
//! of their own).

use std::sync::{Mutex, Once, PoisonError};

use danywhere_core::collected_context::ContextPiece;
use danywhere_core::dictation_context::WordReplacement;
use danywhere_core::openrouter_way::OpenRouterWay;
use danywhere_core::post_process_job::{Job, JobContext, JobMisheard, JobPrompt, JobSelection};
use danywhere_core::prompt_frame::SelectionUse;
use log::{Level, LevelFilter, Log, Metadata, Record};

static LINES: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());

/// Keeps every line of the log, of every test of this crate.
struct Capture;

impl Log for Capture {
    fn enabled(&self, _: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        LINES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((record.level(), record.args().to_string()));
    }

    fn flush(&self) {}
}

static CAPTURE: Capture = Capture;

/// Keeps the log from now on, down to its lowest level.
pub(crate) fn capture_the_log() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        log::set_logger(&CAPTURE).expect("no other logger in this crate's tests");
        log::set_max_level(LevelFilter::Trace);
    });
}

/// Every line kept so far, of every level.
pub(crate) fn lines() -> Vec<String> {
    let lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    lines.iter().map(|(_, line)| line.clone()).collect()
}

/// The lines kept so far that the program's own log would hold: from the
/// level Info up (`program::StderrLog`).
pub(crate) fn lines_of_the_program() -> Vec<String> {
    let lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    lines
        .iter()
        .filter(|(level, _)| *level <= Level::Info)
        .map(|(_, line)| line.clone())
        .collect()
}

/// A word of its own in each thing a job carries, for the tests of the
/// two runners: what [`marked_job`] holds, none of which a line of the log
/// may hold. (Other words than the session's test of the same kind uses:
/// each test finds only its own.)
pub(crate) const IN_A_JOB: [&str; 10] = [
    "Ringelblume",
    "Kornblume",
    "Akelei",
    "Fingerhut",
    "Rittersporn",
    "Storchschnabel",
    "Frauenmantel",
    "Kuhschelle",
    "Lichtnelke",
    "Wegwarte",
];

/// The key that comes with a job handed on, with a word of its own.
pub(crate) const MARKED_KEY: &str = "sk-Wiesenschaumkraut";

/// The word of its own in [`MARKED_FALLBACK`].
pub(crate) const IN_THE_WAY: &str = "Natternkopf";

/// The free model a marked job falls back on at OpenRouter. It is no
/// content of a dictation, and no line of the log holds it all the same.
pub(crate) const MARKED_FALLBACK: &str = "wiese/Natternkopf:free";

/// What of [`IN_A_JOB`] goes out with a request: everything but the
/// prompt's name.
pub(crate) fn sent_of_a_job() -> impl Iterator<Item = &'static str> {
    IN_A_JOB.into_iter().filter(|word| *word != IN_A_JOB[2])
}

/// A job with one of [`IN_A_JOB`] in each thing it carries: its text, its
/// spoken instruction, a prompt's name and text, a term, a misheard word,
/// an earlier dictation, what the word list replaced, the selection, and a
/// piece of collected context.
/// Handed on to OpenRouter it takes the way to the free models, with
/// [`MARKED_FALLBACK`] to fall back on; any other runner makes nothing of
/// that.
pub(crate) fn marked_job() -> Job {
    let [text, instruction, prompt_name, prompt, term, heard, earlier, replaced, selection, piece] =
        IN_A_JOB;
    Job {
        text: format!("die {text} blüht"),
        instruction: Some(format!("schreib es der {instruction}")),
        // Two prompts, each a section of its own. Their names stay here:
        // the request's form has none (`llm_request`).
        prompts: vec![
            JobPrompt {
                name: prompt_name.to_string(),
                text: format!("Write like {prompt}."),
            },
            JobPrompt {
                name: "Short".to_string(),
                text: "Keep it short.".to_string(),
            },
        ],
        known_terms: vec![term.to_string()],
        misheard: vec![JobMisheard {
            heard: heard.to_string(),
            term: term.to_string(),
        }],
        context: Some(JobContext {
            parts: Vec::new(),
            earlier: vec![format!("Gestern blühte der {earlier}.")],
            word_replacements: vec![WordReplacement {
                original: replaced.to_string(),
                replacement: term.to_string(),
            }],
            selection: Some(JobSelection {
                text: format!("der Satz mit {selection}"),
                used: SelectionUse::Context,
                app: None,
            }),
            pieces: vec![ContextPiece {
                text: format!("Ein Strauß {piece} auf dem Tisch."),
                app: Some("Mail".to_string()),
            }],
        }),
        // An effort makes the client try the request with it first, and
        // log what an endpoint that refuses it answered.
        effort: Some("low".to_string()),
        openrouter_way: Some(OpenRouterWay::Free {
            models: vec![MARKED_FALLBACK.to_string()],
        }),
        time_limit_ms: 30_000,
        name_check: None,
        request_id: Some(MARKED_ID.to_string()),
    }
}

/// The computer's id a [`marked_job`] carries (`llm_request`): never in
/// the log either.
pub(crate) const MARKED_ID: &str = "r1tt3r";

/// An error answer that repeats everything a marked job carried and its
/// key, as a provider or the helper may.
pub(crate) fn echo_of_a_marked_job() -> String {
    format!(
        "{{\"error\":{{\"message\":\"invalid request, it said: {} with the key {MARKED_KEY}\"}}}}",
        IN_A_JOB.join(" ")
    )
}

/// Fails if a line the program's log would hold has one of `words`.
pub(crate) fn no_line_of_the_program_holds(words: &[&str]) {
    for line in lines_of_the_program() {
        for word in words {
            assert!(
                !line.contains(word),
                "a line of the log holds {word}, which a job carried: {line}"
            );
        }
    }
}
