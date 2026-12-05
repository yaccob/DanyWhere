//! DanyWhere: every panic leaves a line in the log: where it happened, on
//! which thread, and its message. Without a hook a panic went only to
//! stderr, which a desktop app's log file never sees.
//!
//! The message keeps none of what it quotes: a string sliced at a wrong
//! index panics with the string itself in backticks, and an error unwrapped
//! with `unwrap()` shows its text in double quotes; both can be what the
//! user dictated. What is quoted becomes `…`; the message is cut after
//! [`MAX_MESSAGE`] characters.

/// The most characters of a panic's message the log keeps.
pub const MAX_MESSAGE: usize = 300;

/// The log line for a panic at `location` (`file:line:column`) on the
/// thread named `thread`, with the message `message`.
pub fn line(location: Option<&str>, thread: Option<&str>, message: Option<&str>) -> String {
    let message = match message {
        Some(message) => without_quoted(message),
        None => "(a message that is no text)".to_string(),
    };
    format!(
        "Panic at {} on thread {}: {}",
        location.unwrap_or("an unknown place"),
        thread.unwrap_or("unnamed"),
        message
    )
}

/// `message` without what it quotes, cut after [`MAX_MESSAGE`] characters.
/// A quote is text between backticks, double quotes, or single quotes that
/// don't stand inside a word (an apostrophe isn't one); what it held becomes
/// `…`. A quote that isn't closed takes the rest of the message with it.
/// Only Rust's own names in backticks stay (`` `Result::unwrap()` ``,
/// `` `Err` ``), which say what failed and are no one's text.
pub fn without_quoted(message: &str) -> String {
    let chars: Vec<char> = message.chars().collect();
    let mut kept = String::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let opens = match c {
            '`' | '"' => true,
            '\'' => at == 0 || !chars[at - 1].is_alphanumeric(),
            _ => false,
        };
        if !opens {
            kept.push(c);
            at += 1;
            continue;
        }
        match closing(&chars, at, c) {
            Some(end) => {
                let inner: String = chars[at + 1..end].iter().collect();
                kept.push(c);
                if c == '`' && is_rust_name(&inner) {
                    kept.push_str(&inner);
                } else {
                    kept.push('…');
                }
                kept.push(c);
                at = end + 1;
            }
            // An apostrophe at a word's start ('cause) is no quote.
            None if c == '\'' => {
                kept.push(c);
                at += 1;
            }
            None => {
                kept.push(c);
                kept.push('…');
                break;
            }
        }
    }
    cut(kept)
}

/// Where the quote opened at `start` with `quote` closes: a single quote
/// only where no letter follows it.
fn closing(chars: &[char], start: usize, quote: char) -> Option<usize> {
    (start + 1..chars.len()).find(|&at| {
        chars[at] == quote
            && (quote != '\'' || chars.get(at + 1).is_none_or(|next| !next.is_alphanumeric()))
    })
}

/// Whether a text in backticks is one of Rust's own names in its panic
/// messages: a path ending in `()`, or a variant of `Result` or `Option`.
fn is_rust_name(inner: &str) -> bool {
    if matches!(inner, "Ok" | "Err" | "Some" | "None") {
        return true;
    }
    inner.strip_suffix("()").is_some_and(|path| {
        !path.is_empty()
            && path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
    })
}

fn cut(text: String) -> String {
    if text.chars().count() <= MAX_MESSAGE {
        return text;
    }
    let mut cut: String = text.chars().take(MAX_MESSAGE).collect();
    cut.push('…');
    cut
}

/// The message a panic was raised with, if it is text.
fn message_of(payload: &(dyn std::any::Any + Send)) -> Option<String> {
    payload
        .downcast_ref::<&str>()
        .map(|message| message.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
}

/// Installs the panic hook: each panic's [`line`] goes to `write`, then to
/// the hook that was installed before (Rust's own prints to stderr).
pub fn install_with(write: impl Fn(&str) + Send + Sync + 'static) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|at| format!("{}:{}:{}", at.file(), at.line(), at.column()));
        let thread = std::thread::current();
        write(&line(
            location.as_deref(),
            thread.name(),
            message_of(info.payload()).as_deref(),
        ));
        previous(info);
    }));
}

/// [`install_with`] the log, at level error, with the calls that led
/// there (function names and source places only, no data).
pub fn install() {
    install_with(|line| {
        let calls = std::backtrace::Backtrace::force_capture();
        log::error!("{line}\n{calls}");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::sync::Mutex;
    use std::time::Duration;

    #[test]
    fn the_line_names_place_thread_and_message() {
        let line = line(
            Some("crates/danywhere-core/src/x.rs:12:5"),
            Some("transcription-coordinator"),
            Some("index out of range"),
        );
        assert!(
            line.contains("crates/danywhere-core/src/x.rs:12:5"),
            "{line}"
        );
        assert!(line.contains("transcription-coordinator"), "{line}");
        assert!(line.contains("index out of range"), "{line}");
    }

    #[test]
    fn a_thread_without_a_name_and_a_message_that_is_no_text_still_give_a_line() {
        let line = line(Some("src/a.rs:1:1"), None, None);
        assert!(line.contains("src/a.rs:1:1"), "{line}");
        assert!(line.contains("unnamed"), "{line}");
    }

    #[test]
    fn a_sliced_string_does_not_reach_the_log() {
        let message = "byte index 3 is not a char boundary; it is inside 'ä' (bytes 2..4) of `Liebe Grüße, dein Diktat`";
        let kept = without_quoted(message);
        assert!(!kept.contains("Grüße"), "{kept}");
        assert!(!kept.contains('ä'), "{kept}");
        assert!(kept.contains("is not a char boundary"), "{kept}");
    }

    #[test]
    fn an_unwrapped_error_keeps_its_kind_but_not_its_text() {
        let message = "called `Result::unwrap()` on an `Err` value: Custom { kind: Other, error: \"Termin mit Frau Huber\" }";
        let kept = without_quoted(message);
        assert!(!kept.contains("Huber"), "{kept}");
        assert!(kept.contains("Result::unwrap()"), "{kept}");
        assert!(kept.contains("kind: Other"), "{kept}");
    }

    #[test]
    fn an_apostrophe_is_no_quote() {
        let kept = without_quoted("can't open the model's file");
        assert_eq!(kept, "can't open the model's file");
    }

    #[test]
    fn a_long_message_is_cut() {
        let kept = without_quoted(&"x".repeat(MAX_MESSAGE * 3));
        assert!(kept.chars().count() <= MAX_MESSAGE + 1, "{}", kept.len());
    }

    #[test]
    fn a_panic_leaves_its_place_and_message_in_the_log_but_not_what_it_quotes() {
        let (tx, rx) = mpsc::channel::<String>();
        let tx = Mutex::new(tx);
        install_with(move |line| {
            let _ = tx
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .send(line.to_string());
        });
        let panicked = std::thread::Builder::new()
            .name("panic-log-test".into())
            .spawn(|| panic!("panic-log-test: cannot insert `Liebe Grüße an Oma`"))
            .expect("spawn")
            .join();
        assert!(panicked.is_err());
        // Other tests' panics may come too: find this one's line.
        let line = loop {
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(line) if line.contains("panic-log-test") => break line,
                Ok(_) => continue,
                Err(_) => panic!("no log line for the panic"),
            }
        };
        assert!(line.contains("panic_log.rs:"), "{line}");
        assert!(line.contains("cannot insert"), "{line}");
        assert!(!line.contains("Oma"), "{line}");
    }
}
