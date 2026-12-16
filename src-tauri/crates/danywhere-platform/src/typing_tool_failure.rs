//! What a typing tool's failure says (wtype, xdotool, kwtype, dotool,
//! ydotool on Linux): these tools get the dictation itself, as an argument
//! or on their input, and what they print when they fail may repeat it.
//! The error, which the log holds, names the tool and its exit code, and
//! the first line of what it printed only where that line holds none of
//! the dictation's words (`log_without_words::line_without_words`).

use danywhere_core::log_without_words::line_without_words;

/// The error of `tool`, which was given `text` and ended with `exit_code`
/// (none after a signal), printing `stderr` and `stdout`.
pub fn typing_tool_failure(
    tool: &str,
    exit_code: Option<i32>,
    stderr: &[u8],
    stdout: &[u8],
    text: &str,
) -> String {
    let printed = [stderr, stdout]
        .iter()
        .map(|bytes| String::from_utf8_lossy(bytes).trim().to_string())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let code = exit_code
        .map(|code| format!("exit code {code}"))
        .unwrap_or_else(|| "no exit code".to_string());
    format!(
        "{tool} failed ({code}): {}",
        line_without_words(&printed, text)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARK: &str = "Der Zitronenfalter faltet keine Zitronen";

    #[test]
    fn a_tool_that_repeats_the_dictation_leaves_only_its_name_code_and_length() {
        let stderr = format!("wtype: cannot type 'Zitronenfalter' here\nsecond line {MARK}\n");
        let error = typing_tool_failure("wtype", Some(1), stderr.as_bytes(), b"", MARK);
        assert!(!error.contains("Zitronen"), "{error}");
        assert!(
            error.starts_with("wtype failed (exit code 1): ["),
            "{error}"
        );
        assert!(error.contains("characters left out]"), "{error}");
    }

    #[test]
    fn a_tool_s_own_complaint_stays_whole_in_its_first_line() {
        let stderr = b"Compositor does not support the virtual keyboard protocol\nmore\n";
        assert_eq!(
            typing_tool_failure("wtype", Some(1), stderr, b"", MARK),
            "wtype failed (exit code 1): Compositor does not support the virtual keyboard protocol"
        );
        // ydotool prints its errors on stdout.
        assert_eq!(
            typing_tool_failure(
                "ydotool",
                Some(2),
                b"",
                b"failed to connect socket `/tmp/.ydotool_socket'",
                MARK
            ),
            "ydotool failed (exit code 2): failed to connect socket `/tmp/.ydotool_socket'"
        );
    }

    #[test]
    fn a_word_of_the_dictation_counts_whatever_its_case() {
        let error = typing_tool_failure("kwtype", Some(1), b"bad input: FALTET", b"", MARK);
        assert_eq!(
            error,
            "kwtype failed (exit code 1): [17 characters left out]"
        );
    }

    #[test]
    fn a_tool_ended_by_a_signal_or_without_output_says_so() {
        assert_eq!(
            typing_tool_failure("xdotool", None, b"", b"", MARK),
            "xdotool failed (no exit code): [nothing]"
        );
    }
}
