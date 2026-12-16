//! Writing a text with `wl-copy` (wl-clipboard), the clipboard's and the
//! primary selection's tool on Wayland.
//!
//! The text goes on the tool's standard input, never as an argument: Linux
//! takes at most 128 KiB per argument (`MAX_ARG_STRLEN`), and a longer one
//! keeps the tool from starting at all ("Copy Log", a long History entry).
//! Its type is named, as wl-copy gave a text from an argument, rather than
//! inferred from the input.

use std::io::Write;
use std::process::{Command, Stdio};

/// Puts `text` where `wl-copy` with `args` puts it (`--primary` for the
/// primary selection, nothing for the clipboard).
pub(crate) fn write(args: &[&str], text: &str) -> Result<(), String> {
    write_with("wl-copy", args, text)
}

/// [`write`] with the program named, so tests can hand it one of their own.
fn write_with(program: &str, args: &[&str], text: &str) -> Result<(), String> {
    // Stdout and stderr to null: wl-copy forks a server that would keep
    // piped fds open, and a wait for them would last until the next copy.
    // Its standard input is read to the end before it forks.
    // The type named: from its input, unlike from an argument, wl-copy
    // infers the type with xdg-mime, a process more per write, and may
    // offer a text as something other than text (its man page, BUGS).
    let mut child = Command::new(program)
        .args(args)
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to execute {program}: {e}"))?;
    let written = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(text.as_bytes()))
        .unwrap_or(Ok(()));
    // The pipe closes here (`stdin` dropped above), which ends its input.
    let status = child
        .wait()
        .map_err(|e| format!("Failed to wait for {program}: {e}"))?;
    if let Err(e) = written {
        return Err(format!("Failed to hand the text to {program}: {e}"));
    }
    if !status.success() {
        return Err(format!(
            "{program} failed with exit code {:?}",
            status.code()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for wl-copy that keeps its arguments and its input in
    /// `dir`, and exits with `code`.
    fn fake_tool(dir: &std::path::Path, code: i32) -> String {
        let path = dir.join("wl-copy");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{args}'\ncat > '{input}'\nexit {code}\n",
            args = dir.join("args").display(),
            input = dir.join("input").display(),
        );
        danywhere_core::test_program::write(&path, &script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_text_past_the_limit_of_an_argument_is_copied_whole() {
        let dir = tempfile::tempdir().unwrap();
        let tool = fake_tool(dir.path(), 0);
        // 200 KiB, past Linux's 128 KiB per argument, with lines and
        // characters a shell or a tool's options would take apart.
        let line = "-- 'Zeile' mit \"Anführung\", $HOME und ä😀\n";
        let text = line.repeat(200 * 1024 / line.len() + 1);
        assert!(text.len() > 200 * 1024);

        assert_eq!(write_with(&tool, &[], &text), Ok(()));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("input")).unwrap(),
            text,
            "the tool got the text whole on its input"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("args")).unwrap(),
            "--type\ntext/plain;charset=utf-8\n",
            "and no argument but its type"
        );
    }

    #[test]
    fn the_primary_selection_gets_its_argument_and_the_text_on_the_input() {
        let dir = tempfile::tempdir().unwrap();
        let tool = fake_tool(dir.path(), 0);
        assert_eq!(write_with(&tool, &["--primary"], "-n kurz"), Ok(()));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("args")).unwrap(),
            "--primary\n--type\ntext/plain;charset=utf-8\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("input")).unwrap(),
            "-n kurz"
        );
    }

    #[test]
    fn a_tool_that_fails_or_is_missing_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let tool = fake_tool(dir.path(), 1);
        assert!(write_with(&tool, &[], "Text").is_err());
        let missing = dir.path().join("missing");
        assert!(write_with(missing.to_str().unwrap(), &[], "Text").is_err());
    }
}
