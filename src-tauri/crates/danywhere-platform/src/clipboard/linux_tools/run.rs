//! Running a typing or key tool with a time limit: a tool that hangs
//! (wtype on a compositor that doesn't answer, ydotool waiting for its
//! daemon, xdotool for its X server) is ended after its limit, so the paste's
//! lock and the shortcuts that stepped aside for a key don't wait for it.

use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long a key tool may take for one key press with its modifiers: it
/// takes a few milliseconds, dotool up to a few hundred for its device to
/// appear.
pub(crate) const KEY_LIMIT: Duration = Duration::from_secs(5);

/// How long `ydotool key --help` may take.
pub(crate) const PROBE_LIMIT: Duration = Duration::from_secs(5);

/// How long a tool may take to let go of keys it may have left down.
pub(crate) const RELEASE_LIMIT: Duration = Duration::from_secs(2);

/// How long a typing tool may take for `text`: a start, and per character
/// more than the slowest tool's default pace (ydotool 1.x presses each key
/// for 20 ms and waits 12 ms after it; a character may need Shift too).
pub(crate) fn typing_limit(text: &str) -> Duration {
    Duration::from_secs(10) + Duration::from_millis(50) * text.chars().count() as u32
}

/// How often a run looks whether its tool has ended.
const LOOK_EVERY: Duration = Duration::from_millis(5);

/// How long a run may take before its tool counts as hung and is ended.
#[derive(Debug, Clone)]
pub(crate) struct Limit {
    after: Duration,
    /// Tests: the folder in which a stand-in says that it hangs now, by a
    /// file `hangs.<its process id>` ([`Limit::hangs_in`]).
    #[cfg(test)]
    marks: Option<std::path::PathBuf>,
}

impl From<Duration> for Limit {
    fn from(after: Duration) -> Self {
        Self {
            after,
            #[cfg(test)]
            marks: None,
        }
    }
}

impl Limit {
    /// Tests: a limit of `after` that a tool reaches only once it said
    /// that it hangs, with a file `hangs.<its process id>` in `marks`,
    /// however slowly a loaded computer starts it, so that what it did
    /// before is always done. A tool that never says so is ended after
    /// [`Limit::UNSAID`] past `after`.
    #[cfg(test)]
    pub(crate) fn hangs_in(after: Duration, marks: &std::path::Path) -> Self {
        Self {
            after,
            marks: Some(marks.to_path_buf()),
        }
    }

    /// Tests: how long past its limit a tool that never says it hangs may
    /// run.
    #[cfg(test)]
    const UNSAID: Duration = Duration::from_secs(30);

    /// Whether the tool `pid` reached the limit `elapsed` after its start.
    fn reached(&self, elapsed: Duration, pid: u32) -> bool {
        if elapsed < self.after {
            return false;
        }
        #[cfg(test)]
        if let Some(marks) = &self.marks {
            return marks.join(format!("hangs.{pid}")).exists()
                || elapsed >= self.after + Self::UNSAID;
        }
        let _ = pid;
        true
    }
}

/// How a run of a tool ended.
#[derive(Debug)]
pub(crate) enum Ran {
    /// The tool ended by itself, with what it wrote.
    Ended(Output),
    /// It still ran at its limit and was ended. `unread` is how many bytes
    /// of its standard input it had not read then (`None` without input).
    Hung { unread: Option<usize> },
}

/// Runs `command` with `input` on its standard input (closed after it, so
/// the tool sees its end), and ends it once `limit` has passed. Its output
/// is read meanwhile, so a tool that writes much doesn't stop on a full
/// pipe. An error only where it can't be started.
pub(crate) fn run(
    command: &mut Command,
    input: Option<&[u8]>,
    limit: impl Into<Limit>,
) -> io::Result<Ran> {
    let limit = limit.into();
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // The read end stays open here too, so what the tool never read can be
    // counted once it is ended; the tool still sees the input's end, which
    // depends on the write end alone.
    let pipe = match input {
        Some(_) => {
            let (read, write) = pipe()?;
            let kept = read.try_clone()?;
            command.stdin(Stdio::from(read));
            Some((kept, write))
        }
        None => {
            command.stdin(Stdio::null());
            None
        }
    };
    let spawned = command.spawn();
    // The command keeps what it was handed for the tool's standard input
    // until it is dropped: its read end, which would keep a write the tool
    // never reads waiting after the tool ended.
    command.stdin(Stdio::null());
    let mut child = spawned?;
    let (kept, writer) = match (pipe, input) {
        (Some((kept, write)), Some(input)) => {
            // On a thread of its own: an input longer than the pipe holds
            // waits for the tool, which may never read it.
            let input = input.to_vec();
            let writer = std::thread::spawn(move || {
                let mut write = std::fs::File::from(write);
                // A tool that ends without reading closes nothing we wait
                // for: the write fails once nobody can read (`kept` gone).
                let _ = write.write_all(&input);
            });
            (Some(kept), Some(writer))
        }
        _ => (None, None),
    };
    let stdout = read_on_a_thread(child.stdout.take());
    let stderr = read_on_a_thread(child.stderr.take());

    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        let elapsed = started.elapsed();
        if limit.reached(elapsed, child.id()) {
            break None;
        }
        std::thread::sleep(
            LOOK_EVERY.min(
                limit
                    .after
                    .saturating_sub(elapsed)
                    .max(Duration::from_millis(1)),
            ),
        );
    };
    match status {
        Some(status) => {
            // Ended: the writer is done or fails once `kept` goes.
            drop(kept);
            if let Some(writer) = writer {
                let _ = writer.join();
            }
            Ok(Ran::Ended(Output {
                status,
                stdout: collected(stdout),
                stderr: collected(stderr),
            }))
        }
        None => {
            let _ = child.kill();
            let _ = child.wait();
            let unread = kept.as_ref().map(unread_bytes);
            // Nobody reads any more: a writer still waiting fails now. Its
            // thread and the readers aren't waited for, since something the
            // tool started may still hold their pipes.
            drop(kept);
            drop(writer);
            Ok(Ran::Hung { unread })
        }
    }
}

/// A pipe whose ends close on exec, so no other process started meanwhile
/// keeps them.
fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: `fds` has room for the two descriptors pipe2 writes.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: pipe2 just opened them, and nothing else owns them.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

/// How many bytes wait in the pipe whose read end `fd` is.
fn unread_bytes(fd: &OwnedFd) -> usize {
    let mut count: libc::c_int = 0;
    // SAFETY: FIONREAD writes one int, into `count`.
    let result = unsafe { libc::ioctl(fd.as_raw_fd(), libc::FIONREAD, &mut count) };
    if result == 0 {
        count.max(0) as usize
    } else {
        0
    }
}

/// Reads `stream` to its end on a thread of its own.
fn read_on_a_thread(stream: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    if let Some(mut stream) = stream {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stream.read_to_end(&mut bytes);
            let _ = sender.send(bytes);
        });
    }
    receiver
}

/// What a reader got, once the tool ended: a moment at most, since
/// something the tool started may keep the pipe open.
fn collected(receiver: mpsc::Receiver<Vec<u8>>) -> Vec<u8> {
    receiver
        .recv_timeout(Duration::from_millis(200))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::test_program;

    /// A stand-in in `dir` named `name` with the shell commands `body`.
    fn stand_in(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        test_program::write(&path, &format!("#!/bin/sh\n{body}\n"));
        path
    }

    /// What a stand-in runs to hang: it says so in `dir` first
    /// ([`Limit::hangs_in`]).
    fn hang(dir: &std::path::Path) -> String {
        format!(": > '{}/hangs.'$$\nexec sleep 30", dir.display())
    }

    fn alive(pid: i32) -> bool {
        // SAFETY: signal 0 only asks whether the process is there.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    #[test]
    fn a_tool_that_hangs_is_ended_at_its_limit() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let tool = stand_in(
            dir.path(),
            "tool",
            &format!("echo $$ > '{}'\n{}", pid_file.display(), hang(dir.path())),
        );
        let started = Instant::now();
        let ran = run(
            &mut Command::new(&tool),
            None,
            Limit::hangs_in(Duration::from_millis(300), dir.path()),
        )
        .unwrap();
        let took = started.elapsed();
        assert!(matches!(ran, Ran::Hung { unread: None }), "{ran:?}");
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
        let pid: i32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(!alive(pid), "the tool is ended");
    }

    #[test]
    fn a_tool_that_ends_gives_its_status_and_output() {
        let dir = tempfile::tempdir().unwrap();
        let tool = stand_in(dir.path(), "tool", "cat\necho oops >&2\nexit 3");
        let ran = run(
            &mut Command::new(&tool),
            Some(b"key enter\n"),
            Duration::from_secs(10),
        )
        .unwrap();
        let Ran::Ended(output) = ran else {
            panic!("{ran:?}");
        };
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(output.stdout, b"key enter\n");
        assert_eq!(output.stderr, b"oops\n");
    }

    /// Whether a hung tool read its input tells whether it can have sent
    /// what the input asked for.
    #[test]
    fn a_hung_tool_says_how_much_of_its_input_it_left_unread() {
        let dir = tempfile::tempdir().unwrap();
        let never_reads = stand_in(dir.path(), "never", &hang(dir.path()));
        let ran = run(
            &mut Command::new(&never_reads),
            Some(b"key ctrl+enter\n"),
            Limit::hangs_in(Duration::from_millis(200), dir.path()),
        )
        .unwrap();
        assert!(matches!(ran, Ran::Hung { unread: Some(15) }), "{ran:?}");

        let reads = stand_in(
            dir.path(),
            "reads",
            &format!("read line\n{}", hang(dir.path())),
        );
        let ran = run(
            &mut Command::new(&reads),
            Some(b"key ctrl+enter\n"),
            Limit::hangs_in(Duration::from_millis(200), dir.path()),
        )
        .unwrap();
        assert!(matches!(ran, Ran::Hung { unread: Some(0) }), "{ran:?}");
    }

    /// An input longer than a pipe holds, to a tool that never reads it:
    /// the run still ends at its limit.
    #[test]
    fn a_long_input_to_a_tool_that_never_reads_ends_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let tool = stand_in(dir.path(), "tool", &hang(dir.path()));
        let input = vec![b'a'; 1 << 20];
        let started = Instant::now();
        let ran = run(
            &mut Command::new(&tool),
            Some(&input),
            Limit::hangs_in(Duration::from_millis(200), dir.path()),
        )
        .unwrap();
        assert!(matches!(ran, Ran::Hung { .. }), "{ran:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// A tool that ends without reading a long input: the run ends with it.
    #[test]
    fn a_tool_that_ends_without_reading_a_long_input_ends_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let tool = stand_in(dir.path(), "tool", "exit 1");
        let input = vec![b'a'; 1 << 20];
        let started = Instant::now();
        let ran = run(
            &mut Command::new(&tool),
            Some(&input),
            Duration::from_secs(20),
        )
        .unwrap();
        assert!(matches!(ran, Ran::Ended(_)), "{ran:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// A loaded computer may take longer to start a stand-in than its
    /// limit: it is ended only once it got to where it hangs, so what it
    /// did before is always done.
    #[test]
    fn a_stand_in_slow_to_start_is_ended_only_where_it_hangs() {
        let dir = tempfile::tempdir().unwrap();
        let done = dir.path().join("done");
        let tool = stand_in(
            dir.path(),
            "tool",
            &format!("sleep 1\n: > '{}'\n{}", done.display(), hang(dir.path())),
        );
        let ran = run(
            &mut Command::new(&tool),
            None,
            Limit::hangs_in(Duration::from_millis(100), dir.path()),
        )
        .unwrap();
        assert!(matches!(ran, Ran::Hung { unread: None }), "{ran:?}");
        assert!(done.exists(), "what it did before it hung is done");
    }

    #[test]
    fn a_tool_that_isnt_there_is_an_error() {
        assert!(run(
            &mut Command::new("/nonexistent/danywhere-tool"),
            None,
            Duration::from_secs(1)
        )
        .is_err());
    }

    #[test]
    fn typing_may_take_longer_the_longer_the_text() {
        assert_eq!(typing_limit(""), Duration::from_secs(10));
        assert_eq!(typing_limit("äb"), Duration::from_millis(10_100));
        assert!(typing_limit(&"x".repeat(5000)) >= Duration::from_secs(250));
    }
}
