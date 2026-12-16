//! Optional user hook: `<app data dir>/hooks/transcription` receives the text
//! about to be pasted on stdin, and its stdout is pasted instead.

use anyhow::Context;
use log::error;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Hung hooks are killed so they can't leave the pipeline stuck in "transcribing".
const HOOK_TIMEOUT: Duration = Duration::from_secs(30);

/// Returns the hook's output, or `text` unchanged if there's no hook or it
/// fails. Dropping the future kills the hook, so callers can cancel it.
/// DanyWhere: `data_dir` is the app data dir (`AppPaths::data_dir`),
/// `None` when it can't be resolved; the caller resolves it.
pub async fn apply(data_dir: Option<PathBuf>, text: String) -> String {
    let Some(dir) = data_dir else {
        return text;
    };
    let hook = dir.join("hooks").join("transcription");
    if text.is_empty() || !hook.is_file() {
        return text;
    }

    run(&hook, &text).await.unwrap_or_else(|e| {
        error!("Transcription hook failed, using original text: {:#}", e);
        text
    })
}

async fn run(hook: &Path, text: &str) -> anyhow::Result<String> {
    let mut child = Command::new(hook)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

    // Write input while reading output so neither side blocks on a full pipe.
    // Write errors are ignored: a hook may exit without reading its input.
    let mut stdin = child.stdin.take().context("stdin not piped")?;
    let write = async move {
        let _ = stdin.write_all(text.as_bytes()).await;
    };
    let (_, output) = tokio::time::timeout(HOOK_TIMEOUT, async {
        tokio::join!(write, child.wait_with_output())
    })
    .await
    .context("timed out")?;
    let output = output?;

    // DanyWhere: what the hook wrote may repeat the text it was given, so
    // the error, which goes to the log, says how much and never the words
    // (`log_without_words`).
    let stderr = String::from_utf8_lossy(&output.stderr);
    anyhow::ensure!(
        output.status.success(),
        "exited with {}, its error output {}",
        output.status,
        danywhere_core::log_without_words::words_left_out(stderr.trim())
    );

    // Drop one trailing newline so `echo` output doesn't submit a terminal line.
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.strip_suffix('\n').unwrap_or(&stdout).to_string())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Writing a script and starting it from several test threads at once
    /// can fail with "text file busy"; the tests here take turns.
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// A data dir whose hook is the shell script `body`.
    fn with_hook(body: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temp dir");
        let hooks = dir.path().join("hooks");
        std::fs::create_dir(&hooks).expect("the hooks folder");
        let hook = hooks.join("transcription");
        std::fs::write(&hook, format!("#!/bin/sh\n{body}\n")).expect("the hook");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
            .expect("an executable hook");
        dir
    }

    fn dir_of(dir: &tempfile::TempDir) -> Option<PathBuf> {
        Some(dir.path().to_path_buf())
    }

    /// Long enough for a hook that wasn't killed to write its marker.
    fn wait_past_the_hooks_sleep() {
        std::thread::sleep(Duration::from_millis(1500));
    }

    #[tokio::test]
    async fn without_a_data_dir_the_text_stays() {
        assert_eq!(apply(None, "hello".to_string()).await, "hello");
    }

    #[tokio::test]
    async fn without_a_hook_the_text_stays() {
        let dir = tempfile::tempdir().expect("a temp dir");
        assert_eq!(apply(dir_of(&dir), "hello".to_string()).await, "hello");
    }

    #[tokio::test]
    async fn a_hook_folder_entry_that_is_no_file_is_no_hook() {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::create_dir_all(dir.path().join("hooks").join("transcription")).expect("a folder");
        assert_eq!(apply(dir_of(&dir), "hello".to_string()).await, "hello");
    }

    #[tokio::test]
    async fn the_hooks_output_replaces_the_text_without_one_trailing_newline() {
        let _turn = ONE_AT_A_TIME.lock().await;
        let dir = with_hook("tr a-z A-Z; echo; echo");
        assert_eq!(apply(dir_of(&dir), "hello".to_string()).await, "HELLO\n");
    }

    #[tokio::test]
    async fn an_empty_text_never_reaches_the_hook() {
        let _turn = ONE_AT_A_TIME.lock().await;
        let dir = with_hook(r#"touch "$(dirname "$0")/ran"; echo replaced"#);
        assert_eq!(apply(dir_of(&dir), String::new()).await, "");
        assert!(!dir.path().join("hooks").join("ran").exists());
    }

    #[tokio::test]
    async fn a_hook_that_fails_leaves_the_text() {
        let _turn = ONE_AT_A_TIME.lock().await;
        let dir = with_hook("echo replaced; echo why >&2; exit 3");
        assert_eq!(apply(dir_of(&dir), "hello".to_string()).await, "hello");
    }

    /// DanyWhere: what a failing hook wrote may repeat the dictation; the
    /// log says how much and how it ended, never the words
    /// (`log_without_words`).
    #[tokio::test]
    async fn a_failing_hook_s_output_stays_out_of_the_log() {
        let _turn = ONE_AT_A_TIME.lock().await;
        danywhere_core::log_capture::start();
        let before = danywhere_core::log_capture::mine().len();
        let dir = with_hook("cat >&2; exit 3");
        let dictated = "Die Zitronenfalter tanzen um Mitternacht";
        assert_eq!(apply(dir_of(&dir), dictated.to_string()).await, dictated);
        let lines = danywhere_core::log_capture::mine().split_off(before);
        assert!(
            lines
                .iter()
                .any(|line| line.contains("exit status: 3")
                    && line.contains("40 characters left out")),
            "{lines:#?}"
        );
        assert!(
            lines.iter().all(|line| !line.contains("Zitronenfalter")),
            "{lines:#?}"
        );
    }

    #[tokio::test]
    async fn a_hook_that_cannot_start_leaves_the_text() {
        let _turn = ONE_AT_A_TIME.lock().await;
        let dir = with_hook("echo replaced");
        let hook = dir.path().join("hooks").join("transcription");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o644))
            .expect("a hook that can't run");
        assert_eq!(apply(dir_of(&dir), "hello".to_string()).await, "hello");
    }

    #[tokio::test]
    async fn a_hook_that_ignores_its_input_still_gives_its_output() {
        let _turn = ONE_AT_A_TIME.lock().await;
        let dir = with_hook("echo replaced");
        let long = "x".repeat(1024 * 1024);
        assert_eq!(apply(dir_of(&dir), long).await, "replaced");
    }

    #[tokio::test]
    async fn a_text_larger_than_a_pipe_goes_through_whole() {
        let _turn = ONE_AT_A_TIME.lock().await;
        let dir = with_hook("cat");
        let long = "y".repeat(1024 * 1024);
        assert_eq!(apply(dir_of(&dir), long.clone()).await, long);
    }

    /// The clock stands still and jumps to the next timer whenever the test
    /// waits, so the 30 s pass at once; the hook's `sleep` is real time.
    #[tokio::test(start_paused = true)]
    async fn a_hook_that_hangs_is_killed_after_30_seconds_and_leaves_the_text() {
        let _turn = ONE_AT_A_TIME.lock().await;
        let dir = with_hook(r#"sleep 1; touch "$(dirname "$0")/finished"; echo replaced"#);
        let started = tokio::time::Instant::now();
        assert_eq!(apply(dir_of(&dir), "hello".to_string()).await, "hello");
        let waited = started.elapsed();
        assert!(
            (HOOK_TIMEOUT..HOOK_TIMEOUT + Duration::from_secs(1)).contains(&waited),
            "{waited:?}"
        );
        assert_eq!(HOOK_TIMEOUT, Duration::from_secs(30));
        wait_past_the_hooks_sleep();
        assert!(!dir.path().join("hooks").join("finished").exists());
    }

    #[tokio::test]
    async fn dropping_the_future_kills_the_hook() {
        let _turn = ONE_AT_A_TIME.lock().await;
        let dir = with_hook(
            r#"touch "$(dirname "$0")/started"; sleep 1; touch "$(dirname "$0")/finished"; echo replaced"#,
        );
        let hooks = dir.path().join("hooks");
        let mut applying = Box::pin(apply(dir_of(&dir), "hello".to_string()));
        let until_started = async {
            while !hooks.join("started").exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            _ = &mut applying => panic!("the hook finished before it was cancelled"),
            _ = until_started => {}
        }
        drop(applying);
        wait_past_the_hooks_sleep();
        assert!(!hooks.join("finished").exists());
    }
}
