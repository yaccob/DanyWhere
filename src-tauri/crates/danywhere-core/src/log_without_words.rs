//! What a log line says of a text that came from outside or that a person
//! wrote: what happened, never the words.
//!
//! People send their log when something doesn't work. A provider's or a
//! server's answer to a request it refused may repeat the request: the
//! transcript, the selected text, context from other windows; a helper's
//! output may hold what it was given. So a log line holds such a text only
//! as [`words_left_out`] gives it, its length and a known error code, and
//! an error the clients built from an answer only as [`error_without_words`]
//! gives it: their own part (the status, the kind of failure) with the
//! answer's words left out. The window keeps showing the words where it
//! did: they help there and don't leave the computer.
//!
//! A code counts as known only where it has the form of an identifier
//! (letters, digits, `_`, `-`, `.`, at most 64 characters), as
//! `rate_limit_exceeded` or `invalid_request_error` have: a code an answer
//! names in its JSON (`error.code`, `error.type`, `code`, `type`, `error`,
//! `status`); an answer of one word that is no JSON names none, since the
//! word may be one that was dictated.

use std::fmt;

use crate::post_process_failure::{
    INCOMPLETE_PREFIX, PLAN_NOT_ELIGIBLE_PREFIX, SIGN_IN_EXPIRED_PREFIX, STATUS_ERROR_PREFIX,
    STREAM_FAILED_PREFIX, TRUNCATED_ERROR_PREFIX,
};

/// The longest code a log line names.
pub const MAX_CODE_CHARS: usize = 64;

/// `text` as a log line may hold it: `[412 characters left out]`, with the
/// code it names (`[412 characters left out, code rate_limit_exceeded]`).
pub fn words_left_out(text: &str) -> WordsLeftOut<'_> {
    WordsLeftOut(text)
}

/// A text as a log line holds it ([`words_left_out`]).
#[derive(Clone, Copy)]
pub struct WordsLeftOut<'a>(&'a str);

impl fmt::Display for WordsLeftOut<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let length = self.0.chars().count();
        if length == 0 {
            return formatter.write_str("[nothing]");
        }
        let unit = if length == 1 {
            "character"
        } else {
            "characters"
        };
        match known_code(self.0) {
            Some(code) => write!(formatter, "[{length} {unit} left out, code {code}]"),
            None => write!(formatter, "[{length} {unit} left out]"),
        }
    }
}

impl fmt::Debug for WordsLeftOut<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

/// `error`, a failure as the clients write it (`STATUS_ERROR_PREFIX`, a
/// sign-in's prefixes, the kinds of a failed request), as a log line may
/// hold it: the status line, the prefix and the kinds stay, the answer's
/// words don't ([`words_left_out`]).
///
/// - `API request failed with status 429 Too Many Requests: {…}` gives
///   `API request failed with status 429 Too Many Requests: [96 characters
///   left out, code rate_limit_exceeded]`;
/// - `sign-in-expired: …` gives `sign-in-expired: [… left out]`;
/// - a failure in the stream of ChatGPT's plan keeps its code
///   (`Response failed: server_error: [… left out]`), one that ended
///   incomplete its reason (`Response incomplete: content_filter`), each
///   only where it has the form of a code ([`is_code`]);
/// - an empty answer after a status keeps the status (`…502 Bad Gateway:
///   [nothing]`);
/// - an error that names the kinds of a failed request gives them
///   (`[87 characters left out] (kind: connect)`);
/// - anything else is left out as a whole: whose words it holds can't be
///   told.
pub fn error_without_words(error: &str) -> String {
    let error = error.trim();
    if let Some(answer) = error.strip_prefix(STATUS_ERROR_PREFIX) {
        // An empty answer: the blank after the colon went with the trim.
        let (status, body) = answer
            .split_once(": ")
            .unwrap_or((answer.strip_suffix(':').unwrap_or(answer), ""));
        if is_status_line(status) {
            return format!("{STATUS_ERROR_PREFIX}{status}: {}", words_left_out(body));
        }
    }
    if let Some(failure) = error.strip_prefix(STREAM_FAILED_PREFIX.trim_end()) {
        let failure = failure.trim_start();
        let (code, message) = failure.split_once(": ").unwrap_or((failure, ""));
        if is_code(code) {
            return format!("{STREAM_FAILED_PREFIX}{code}: {}", words_left_out(message));
        }
        return format!("{STREAM_FAILED_PREFIX}{}", words_left_out(failure));
    }
    if let Some(reason) = error.strip_prefix(INCOMPLETE_PREFIX.trim_end()) {
        let reason = reason.trim_start();
        if is_code(reason) {
            return format!("{INCOMPLETE_PREFIX}{reason}");
        }
        return format!("{INCOMPLETE_PREFIX}{}", words_left_out(reason));
    }
    for prefix in [
        SIGN_IN_EXPIRED_PREFIX,
        PLAN_NOT_ELIGIBLE_PREFIX,
        TRUNCATED_ERROR_PREFIX,
    ] {
        if let Some(rest) = error.strip_prefix(prefix) {
            return format!("{prefix} {}", words_left_out(rest.trim()));
        }
    }
    let kinds = request_kinds(error);
    if kinds.is_empty() {
        words_left_out(error).to_string()
    } else {
        format!("{} (kind: {})", words_left_out(error), kinds.join(", "))
    }
}

/// `output`, what a program printed after it was given `given` (a typing
/// tool given the dictation), as a log line may hold it: its first line
/// where that line holds none of `given`'s words nor the beginning of one
/// ([`MIN_BEGINNING_CHARS`] letters or more: a word the program cut off),
/// whatever their case, and no two neighbouring letters outside ASCII that
/// stand side by side in `given` too (a part of a Chinese or Japanese
/// sentence), else [`words_left_out`] of the whole output. A program that
/// repeats what it was given shows nothing of it; one that complains in its
/// own words keeps its complaint.
pub fn line_without_words(output: &str, given: &str) -> String {
    let output = output.trim();
    let first = output.lines().next().unwrap_or_default().trim();
    let given_words: Vec<String> = words_of(given).collect();
    let given_pairs: std::collections::HashSet<(char, char)> = wide_pairs_of(given).collect();
    let repeats = |word: String| {
        given_words.iter().any(|given| {
            *given == word
                || (word.chars().count() >= MIN_BEGINNING_CHARS && given.starts_with(&word))
        })
    };
    if first.is_empty()
        || words_of(first).any(repeats)
        || wide_pairs_of(first).any(|pair| given_pairs.contains(&pair))
    {
        return words_left_out(output).to_string();
    }
    first.to_string()
}

/// How long the beginning of a given word must be for a line that holds it
/// to count as repeating it: shorter ones are as likely a program's own
/// short words ("tan", "use").
const MIN_BEGINNING_CHARS: usize = 4;

/// `text`'s neighbouring letters outside ASCII, lowercase, two by two: in
/// scripts without spaces (Chinese, Japanese) a whole sentence is one word,
/// so a line that repeats part of it shares such a pair with it.
fn wide_pairs_of(text: &str) -> impl Iterator<Item = (char, char)> + '_ {
    words_of(text).flat_map(|word| {
        let chars: Vec<char> = word.chars().collect();
        chars
            .windows(2)
            .filter(|pair| !pair[0].is_ascii() && !pair[1].is_ascii())
            .map(|pair| (pair[0], pair[1]))
            .collect::<Vec<_>>()
    })
}

/// `text`'s words, lowercase: its runs of letters and digits.
fn words_of(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

/// Whether `text` has the form of an identifier a log line may name:
/// letters, digits, `_`, `-` and `.`, one to [`MAX_CODE_CHARS`] of them.
pub fn is_code(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_CODE_CHARS
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// The code `answer` names in its JSON, if it names one ([`is_code`]):
/// OpenAI's `error.code` before `error.type`, Anthropic's `error.type`, a
/// speech server's `code`, `type`, `error` or `status`. An answer that is a
/// single word and no JSON names none: the word may be one that was
/// dictated.
pub fn known_code(answer: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(answer).ok()?;
    let error = json.get("error");
    let code = [
        error.and_then(|e| e.get("code")),
        error.and_then(|e| e.get("type")),
        error.and_then(|e| e.get("status")),
        json.get("code"),
        json.get("type")
            .filter(|kind| kind.as_str() != Some("error")),
        error,
        json.get("status"),
    ]
    .into_iter()
    .flatten()
    .find_map(code_of);
    code
}

fn code_of(value: &serde_json::Value) -> Option<String> {
    let text = match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => number.to_string(),
        _ => return None,
    };
    is_code(&text).then_some(text)
}

/// The reason phrases of HTTP's status codes as `reqwest` writes them
/// after a status ("429 Too Many Requests").
const REASON_PHRASES: &[&str] = &[
    "OK",
    "Bad Request",
    "Unauthorized",
    "Payment Required",
    "Forbidden",
    "Not Found",
    "Method Not Allowed",
    "Not Acceptable",
    "Proxy Authentication Required",
    "Request Timeout",
    "Conflict",
    "Gone",
    "Length Required",
    "Precondition Failed",
    "Payload Too Large",
    "URI Too Long",
    "Unsupported Media Type",
    "Range Not Satisfiable",
    "Expectation Failed",
    "I'm a teapot",
    "Misdirected Request",
    "Unprocessable Entity",
    "Locked",
    "Failed Dependency",
    "Too Early",
    "Upgrade Required",
    "Precondition Required",
    "Too Many Requests",
    "Request Header Fields Too Large",
    "Unavailable For Legal Reasons",
    "Internal Server Error",
    "Not Implemented",
    "Bad Gateway",
    "Service Unavailable",
    "Gateway Timeout",
    "HTTP Version Not Supported",
    "Variant Also Negotiates",
    "Insufficient Storage",
    "Loop Detected",
    "Not Extended",
    "Network Authentication Required",
    "<unknown status code>",
];

/// "429 Too Many Requests": three digits and a known reason phrase, or the
/// digits alone.
fn is_status_line(status: &str) -> bool {
    let (digits, phrase) = status.split_once(' ').unwrap_or((status, ""));
    digits.len() == 3
        && digits.chars().all(|c| c.is_ascii_digit())
        && (phrase.is_empty() || REASON_PHRASES.contains(&phrase))
}

/// The kinds `report_reqwest_error` names ("(kind: connect, timeout"), each
/// a word of lowercase letters.
fn request_kinds(error: &str) -> Vec<&str> {
    const MARKER: &str = "(kind: ";
    let Some(start) = error.find(MARKER) else {
        return Vec::new();
    };
    let rest = &error[start + MARKER.len()..];
    let rest = rest.split(", url: ").next().unwrap_or_default();
    let end = rest
        .find(|c: char| !(c.is_ascii_lowercase() || c == ',' || c == ' '))
        .unwrap_or(rest.len());
    rest[..end]
        .split(", ")
        .map(str::trim)
        .filter(|kind| !kind.is_empty() && kind.chars().all(|c| c.is_ascii_lowercase()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARK: &str = "Der Zitronenfalter faltet keine Zitronen";

    #[test]
    fn a_text_is_its_length_and_its_code() {
        assert_eq!(words_left_out("").to_string(), "[nothing]");
        assert_eq!(words_left_out("x").to_string(), "[1 character left out]");
        assert_eq!(words_left_out(MARK).to_string(), "[40 characters left out]");
        // Not ASCII: no code, counted in characters.
        assert_eq!(
            words_left_out("überall").to_string(),
            "[7 characters left out]"
        );
    }

    #[test]
    fn the_codes_of_openai_anthropic_and_a_speech_server() {
        let openai = format!(
            r#"{{"error":{{"message":"{MARK}","type":"requests","code":"rate_limit_exceeded"}}}}"#
        );
        assert_eq!(known_code(&openai).as_deref(), Some("rate_limit_exceeded"));
        let anthropic = format!(
            r#"{{"type":"error","error":{{"type":"invalid_request_error","message":"{MARK}"}}}}"#
        );
        assert_eq!(
            known_code(&anthropic).as_deref(),
            Some("invalid_request_error")
        );
        let openrouter = format!(r#"{{"error":{{"message":"{MARK}","code":429}}}}"#);
        assert_eq!(known_code(&openrouter).as_deref(), Some("429"));
        let server = format!(r#"{{"error":"model_not_loaded","detail":"{MARK}"}}"#);
        assert_eq!(known_code(&server).as_deref(), Some("model_not_loaded"));
        // One word alone may have been dictated: no code.
        assert_eq!(known_code("Zitronenfalter"), None);
        assert_eq!(known_code(r#""Zitronenfalter""#), None);
    }

    #[test]
    fn no_code_holds_words() {
        // A code with a blank, a quote, a colon or too long is words.
        for answer in [
            format!(r#"{{"error":{{"code":"{MARK}"}}}}"#),
            r#"{"error":{"code":"a:b"}}"#.to_string(),
            format!(r#"{{"code":"{}"}}"#, "a".repeat(65)),
            format!("<html><body><h1>502 Bad Gateway</h1><p>{MARK}</p></body></html>"),
            MARK.to_string(),
        ] {
            assert_eq!(known_code(&answer), None, "{answer}");
            assert!(!words_left_out(&answer).to_string().contains("Zitronen"));
        }
        let code = |code: &str| format!(r#"{{"error":{{"code":"{code}"}}}}"#);
        assert_eq!(known_code(&code(&"a".repeat(64))), Some("a".repeat(64)));
        assert_eq!(known_code(&code(&"a".repeat(65))), None);
        assert_eq!(
            known_code(&code("model.v1-b_2")).as_deref(),
            Some("model.v1-b_2")
        );
    }

    #[test]
    fn a_program_s_first_line_stays_unless_it_holds_a_word_it_was_given() {
        assert_eq!(
            line_without_words("cannot open display\nsecond", MARK),
            "cannot open display"
        );
        assert_eq!(
            line_without_words("can't type: zitronen\n", MARK),
            "[20 characters left out]"
        );
        // Only the first line is shown, so a later one may hold anything.
        assert_eq!(line_without_words("busy\nZitronen", MARK), "busy");
        assert_eq!(line_without_words("  \n", MARK), "[nothing]");
        // Other scripts and digits are words too.
        assert_eq!(
            line_without_words("échec 42", "échec"),
            "[8 characters left out]"
        );
        assert_eq!(
            line_without_words("error 42", "um 42 Uhr"),
            "[8 characters left out]"
        );
    }

    #[test]
    fn a_line_that_repeats_part_of_a_text_without_spaces_is_left_out() {
        // Chinese and Japanese have no spaces: the whole dictation is one
        // "word", and a tool that repeats part of it would pass the word rule.
        assert_eq!(
            line_without_words("can't type 我爱你", "我爱你中国"),
            "[14 characters left out]"
        );
        assert_eq!(
            line_without_words("入力できません: 東京", "今日は東京へ行きます"),
            "[11 characters left out]"
        );
        // One shared character is no repetition: a tool's own message in the
        // same script stays.
        assert_eq!(line_without_words("错误 42", "我爱你中国错"), "错误 42");
        // Two letters of a Latin word shared are no repetition either.
        assert_eq!(
            line_without_words("cannot open display", "Zitronenfalter"),
            "cannot open display"
        );
    }

    #[test]
    fn a_line_that_repeats_the_beginning_of_a_word_is_left_out() {
        // A tool that cut a word off shows its beginning.
        assert_eq!(
            line_without_words("can't type Zitronenfa", "Die Zitronenfalter tanzen"),
            "[21 characters left out]"
        );
        assert_eq!(
            line_without_words("TANZ failed", "Die Zitronenfalter tanzen"),
            "[11 characters left out]"
        );
        // Three letters are no repetition: a tool's own short word stays.
        assert_eq!(
            line_without_words("can't use tan", "Die Zitronenfalter tanzen"),
            "can't use tan"
        );
        // A word of the line that only begins like one of its own stays.
        assert_eq!(
            line_without_words("Compositor refused", "Computer"),
            "Compositor refused"
        );
    }

    #[test]
    fn an_empty_error_answer_keeps_its_status() {
        assert_eq!(
            error_without_words(&format!("{STATUS_ERROR_PREFIX}502 Bad Gateway: ")),
            format!("{STATUS_ERROR_PREFIX}502 Bad Gateway: [nothing]")
        );
        assert_eq!(
            error_without_words(&format!("{STATUS_ERROR_PREFIX}503 Service Unavailable")),
            format!("{STATUS_ERROR_PREFIX}503 Service Unavailable: [nothing]")
        );
    }

    #[test]
    fn a_failure_in_the_plan_s_stream_keeps_its_code_and_reason() {
        let failed = format!("{STREAM_FAILED_PREFIX}server_error: You said: {MARK}");
        assert_eq!(
            error_without_words(&failed),
            format!("{STREAM_FAILED_PREFIX}server_error: [50 characters left out]")
        );
        // A code that isn't one is words.
        let forged = format!("{STREAM_FAILED_PREFIX}{MARK}: x");
        let logged = error_without_words(&forged);
        assert!(!logged.contains("Zitronen"), "{logged}");
        assert!(logged.starts_with(STREAM_FAILED_PREFIX), "{logged}");

        assert_eq!(
            error_without_words(&format!("{INCOMPLETE_PREFIX}content_filter")),
            format!("{INCOMPLETE_PREFIX}content_filter")
        );
        let logged = error_without_words(&format!("{INCOMPLETE_PREFIX}{MARK}"));
        assert_eq!(
            logged,
            format!("{INCOMPLETE_PREFIX}[40 characters left out]")
        );
    }

    #[test]
    fn an_error_keeps_its_status_and_kinds_without_the_words() {
        let body =
            format!(r#"{{"error":{{"message":"You said: {MARK}","code":"rate_limit_exceeded"}}}}"#);
        let error = format!("{STATUS_ERROR_PREFIX}429 Too Many Requests: {body}");
        assert_eq!(
            error_without_words(&error),
            format!(
                "{STATUS_ERROR_PREFIX}429 Too Many Requests: [{} characters left out, code rate_limit_exceeded]",
                body.chars().count()
            )
        );
        let html = format!("<html><title>{MARK}</title></html>");
        let error = format!("{STATUS_ERROR_PREFIX}500 Internal Server Error: {html}");
        let logged = error_without_words(&error);
        assert!(logged.starts_with(&format!(
            "{STATUS_ERROR_PREFIX}500 Internal Server Error: ["
        )));
        assert!(!logged.contains("Zitronen"), "{logged}");

        let refused = format!("{SIGN_IN_EXPIRED_PREFIX} {MARK}");
        assert_eq!(
            error_without_words(&refused),
            format!("{SIGN_IN_EXPIRED_PREFIX} [40 characters left out]")
        );

        let connect = "HTTP request failed (kind: connect, url: https://api.example/v1/chat): caused by: dns error";
        let logged = error_without_words(connect);
        assert!(logged.ends_with("left out] (kind: connect)"), "{logged}");

        // A status line that holds more than a status is words too.
        let forged = format!("{STATUS_ERROR_PREFIX}400 {MARK}: x");
        assert!(!error_without_words(&forged).contains("Zitronen"));
        // Anything else is left out as a whole.
        assert_eq!(
            error_without_words(MARK),
            "[40 characters left out]".to_string()
        );
    }
}
