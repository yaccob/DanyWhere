//! The relauncher with the system's shell, a program the test compiles
//! with `cc` as the app's program in a bundle of its own (a copy of the
//! system's `sleep` or `bash` doesn't do: macOS kills a copy of its own
//! programs, and some Linux systems ship `sleep` as one program for all of
//! coreutils that answers to its name only), and an `open` of the test's own in
//! place of LaunchServices. Runs on macOS and Linux alike.

use super::*;

use std::process::Child;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

static NEXT: AtomicU32 = AtomicU32::new(0);

/// The app's arguments for a direct start: the program sleeps 30 s.
const RUNS_ARGS: &[&str] = &["30"];

/// A program that sleeps as many seconds as its first argument says, made
/// once per test run.
fn program() -> &'static Path {
    static MADE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap().keep();
        let source = dir.join("sleeps.c");
        std::fs::write(
            &source,
            "#include <stdlib.h>\n#include <unistd.h>\n\
             int main(int argc, char **argv) { sleep(argc > 1 ? atoi(argv[1]) : 0); return 0; }\n",
        )
        .unwrap();
        let program = dir.join("sleeps");
        let made = Command::new("cc")
            .arg("-o")
            .arg(&program)
            .arg(&source)
            .status()
            .expect("a C compiler, cc");
        assert!(made.success(), "cc made the program");
        program
    })
}

/// A bundle whose program is [`program`] under a name no other
/// process has (at most 15 characters, as Linux keeps a process's name).
struct Bundle {
    _dir: tempfile::TempDir,
    root: PathBuf,
    bundle: PathBuf,
    exe: String,
}

impl Bundle {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let bundle = root.join("Apps").join("DanyWhere.app");
        let macos = bundle.join("Contents").join("MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let exe = format!(
            "dwr{}x{}",
            std::process::id() % 100_000,
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        // `cp`, never a copy this process holds open for writing: another
        // test's start could inherit it, and Linux wouldn't run the file.
        let copied = Command::new("cp")
            .arg(program())
            .arg(macos.join(&exe))
            .status()
            .unwrap();
        assert!(copied.success());
        Self {
            _dir: dir,
            root,
            bundle,
            exe,
        }
    }

    /// An `open` that notes whether the old process still ran and what it
    /// was asked, then runs `then`.
    fn open(&self, old: u32, then: &str) -> PathBuf {
        let path = self.root.join("open");
        let record = self.root.join("open.txt");
        danywhere_core::test_program::write(
            &path,
            &format!(
                "#!/bin/sh\nif kill -0 {old} 2>/dev/null; then s=alive; else s=gone; fi\n\
                 printf '%s %s\\n' \"$s\" \"$*\" >> '{record}'\n\
                 exe='{program}'\n{then}\n",
                record = record.display(),
                program = self.bundle.join("Contents/MacOS").join(&self.exe).display(),
            ),
        );
        path
    }

    fn opened(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join("open.txt"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn relaunch(&self, old: u32, open: PathBuf, args: &[&str]) -> Relaunch {
        Relaunch {
            old_pid: old,
            bundle: self.bundle.clone(),
            executable: self.exe.clone(),
            args: args.iter().map(OsString::from).collect(),
            note: self.root.join(NOTE_FILE),
            open,
            old_ends_within: Duration::from_secs(20),
            new_runs_within: Duration::from_secs(5),
            new_stays: Duration::from_millis(800),
            stop: None,
        }
    }

    /// The ids of the processes with the program's name.
    fn running(&self) -> Vec<u32> {
        let out = Command::new("pgrep")
            .arg("-x")
            .arg(&self.exe)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect()
    }

    /// Waits until the relauncher wrote `line` into its note.
    fn note_says(&self, line: &str) -> String {
        let begun = Instant::now();
        loop {
            let note = std::fs::read_to_string(self.root.join(NOTE_FILE)).unwrap_or_default();
            if note.contains(line) {
                return note;
            }
            assert!(
                begun.elapsed() < Duration::from_secs(30),
                "no {line:?} within 30 s; the note: {note}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits until a process of the program's name runs, and gives its id.
    fn comes(&self) -> u32 {
        let begun = Instant::now();
        loop {
            if let Some(pid) = self.running().first() {
                return *pid;
            }
            let note = std::fs::read_to_string(self.root.join(NOTE_FILE)).unwrap_or_default();
            assert!(
                begun.elapsed() < Duration::from_secs(30),
                "nothing ran within 30 s; the note: {note}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        let _ = Command::new("pkill").arg("-x").arg(&self.exe).status();
    }
}

/// A process that ends after `seconds`, reaped as soon as it ends (a
/// zombie would still answer `kill -0`).
fn old_process(seconds: &str) -> (u32, std::thread::JoinHandle<()>) {
    let mut child: Child = Command::new("sleep").arg(seconds).spawn().unwrap();
    let pid = child.id();
    (
        pid,
        std::thread::spawn(move || {
            let _ = child.wait();
        }),
    )
}

/// Starts the relauncher and reaps it.
fn start(relaunch: &Relaunch) {
    let mut child = relaunch.command().spawn().unwrap();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

#[test]
fn the_new_version_is_started_only_once_the_old_process_ended() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("1.5");
    let open = bundle.open(old, r#""$exe" 30 >/dev/null 2>&1 </dev/null &"#);
    start(&bundle.relaunch(old, open, &[]));
    let new = bundle.comes();
    ended.join().unwrap();
    assert_eq!(bundle.opened().len(), 1, "{:?}", bundle.opened());
    assert!(
        bundle.opened()[0].starts_with("gone "),
        "LaunchServices was asked while the old process still ran: {:?}",
        bundle.opened()
    );
    let note = bundle.note_says("runs as pid");
    assert!(
        note.contains(&format!("the old process {old} ended after")),
        "{note}"
    );
    assert!(
        note.contains("LaunchServices (open -n -g) answered 0"),
        "{note}"
    );
    assert!(note.contains(&format!("runs as pid {new}")), "{note}");
    // It stays the one LaunchServices started: nothing else is started.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(bundle.running(), vec![new]);
    let note = std::fs::read_to_string(bundle.root.join(NOTE_FILE)).unwrap();
    assert!(!note.contains("directly"), "{note}");
}

/// Homebrew moves the old bundle away and the new one into its place while
/// the old process runs: what starts is what lies at the path then.
#[test]
fn a_bundle_replaced_while_the_old_process_runs_starts_as_the_new_one() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("1.5");
    // LaunchServices starts nothing, so the program starts directly.
    let open = bundle.open(old, "exit 0");
    let said = bundle.root.join("said.txt");
    start(&bundle.relaunch(old, open, &["--show-window"]));
    let new = bundle.root.join("new.app");
    std::fs::create_dir_all(new.join("Contents/MacOS")).unwrap();
    danywhere_core::test_program::write(
        &new.join("Contents/MacOS").join(&bundle.exe),
        &format!("#!/bin/sh\necho \"new $*\" > '{}'\n", said.display()),
    );
    std::fs::rename(&bundle.bundle, bundle.root.join("old.app")).unwrap();
    std::fs::rename(&new, &bundle.bundle).unwrap();
    ended.join().unwrap();
    let waited = std::time::Instant::now();
    while !std::fs::read_to_string(&said).is_ok_and(|text| text.ends_with('\n')) {
        assert!(
            waited.elapsed() < Duration::from_secs(20),
            "the new version never started"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        std::fs::read_to_string(&said).unwrap().trim(),
        "new --show-window"
    );
    assert!(bundle.opened()[0].contains("--args --show-window"));
}

#[test]
fn launch_services_gets_the_bundle_in_the_background_with_the_apps_arguments() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("0.2");
    let open = bundle.open(old, r#""$exe" 30 >/dev/null 2>&1 </dev/null &"#);
    start(&bundle.relaunch(old, open, &["--start-hidden", "two words"]));
    bundle.comes();
    ended.join().unwrap();
    assert_eq!(
        bundle.opened(),
        vec![format!(
            "gone -n -g {} --args --start-hidden two words",
            bundle.bundle.display()
        )]
    );
}

#[test]
fn where_launch_services_starts_nothing_the_program_is_started_directly() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("0.2");
    let open = bundle.open(old, "exit 0");
    let mut relaunch = bundle.relaunch(old, open, RUNS_ARGS);
    relaunch.new_runs_within = Duration::from_secs(1);
    start(&relaunch);
    let new = bundle.comes();
    ended.join().unwrap();
    let note = bundle.note_says("starting");
    assert!(
        note.contains("no ") && note.contains("ran within 10 tenths"),
        "{note}"
    );
    assert!(
        note.contains(&format!("starting {} directly", bundle.exe)),
        "{note}"
    );
    assert_eq!(bundle.running(), vec![new]);
}

#[test]
fn where_launch_services_fails_the_program_is_started_directly_and_the_note_says_why() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("0.2");
    let open = bundle.open(
        old,
        "echo 'LSOpenURLsWithRole() failed with error -10810' >&2; exit 1",
    );
    start(&bundle.relaunch(old, open, RUNS_ARGS));
    bundle.comes();
    ended.join().unwrap();
    let note = bundle.note_says("directly");
    assert!(
        note.contains(
            "LaunchServices (open -n -g) failed: LSOpenURLsWithRole() failed with error -10810"
        ),
        "{note}"
    );
}

#[test]
fn a_new_process_that_ends_at_once_is_followed_by_a_direct_start() {
    // As a start the old process's single-instance socket takes over ends.
    let bundle = Bundle::new();
    let (old, ended) = old_process("0.2");
    let open = bundle.open(old, r#""$exe" 1 >/dev/null 2>&1 </dev/null &"#);
    let mut relaunch = bundle.relaunch(old, open, RUNS_ARGS);
    relaunch.new_stays = Duration::from_secs(3);
    start(&relaunch);
    let note = bundle.note_says("directly");
    ended.join().unwrap();
    assert!(
        note.contains("ended within 30 tenths of a second"),
        "{note}"
    );
    bundle.comes();
}

#[test]
fn an_old_process_that_doesnt_end_holds_the_new_version_back_only_so_long() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("30");
    let open = bundle.open(old, r#""$exe" 30 >/dev/null 2>&1 </dev/null &"#);
    let mut relaunch = bundle.relaunch(old, open, &[]);
    relaunch.old_ends_within = Duration::from_secs(1);
    start(&relaunch);
    bundle.comes();
    let note = bundle.note_says("runs as pid");
    assert!(
        note.contains(&format!("the old process {old} still runs after 10 tenths")),
        "{note}"
    );
    let _ = Command::new("kill").arg(old.to_string()).status();
    ended.join().unwrap();
}

#[test]
fn the_bundle_and_the_programs_name_come_from_its_path() {
    assert_eq!(
        bundle_of(Path::new(
            "/Applications/DanyWhere.app/Contents/MacOS/danywhere"
        )),
        Some((
            PathBuf::from("/Applications/DanyWhere.app"),
            "danywhere".to_owned()
        ))
    );
    assert_eq!(bundle_of(Path::new("/usr/bin/danywhere")), None);
    assert_eq!(
        bundle_of(Path::new("/x/DanyWhere.app/Contents/Resources/danywhere")),
        None
    );
    assert_eq!(bundle_of(Path::new("/x/MacOS/danywhere")), None);
}

#[test]
fn the_note_goes_into_the_log_once() {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join(NOTE_FILE);
    std::fs::write(
        &note,
        "the old process 7 ended after 3 tenths of a second\n\n  b  \n",
    )
    .unwrap();
    assert_eq!(
        told(&note),
        vec![
            "the old process 7 ended after 3 tenths of a second".to_owned(),
            "b".to_owned()
        ]
    );
    assert!(!note.exists());
    assert!(told(&note).is_empty());
}

/// The person quit while a restart for a replaced package was under way
/// (or the restart was given up): its word to stop lies there once the
/// old process ended, and nothing is started, neither through
/// LaunchServices nor directly; the word goes.
#[test]
fn a_word_to_stop_starts_nothing() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("0.5");
    let open = bundle.open(old, r#""$exe" 30 >/dev/null 2>&1 </dev/null &"#);
    let stop = bundle.root.join("stop");
    std::fs::write(&stop, "").unwrap();
    let mut relaunch = bundle.relaunch(old, open, RUNS_ARGS);
    relaunch.stop = Some(stop.clone());
    let status = relaunch.command().status().unwrap();
    ended.join().unwrap();
    assert!(status.success(), "{status:?}");
    assert!(bundle.opened().is_empty(), "{:?}", bundle.opened());
    assert!(bundle.running().is_empty(), "{:?}", bundle.running());
    assert!(!stop.exists(), "the word goes");
    let note = std::fs::read_to_string(bundle.root.join(NOTE_FILE)).unwrap();
    assert!(note.contains("nothing started"), "{note}");
}

/// The word to stop comes while the old process still runs (the person
/// quit with an install at the Quit that takes longer than the wait): the
/// relauncher ends at once and starts nothing, neither the new version
/// beside the old one after its wait nor later.
#[test]
fn a_word_to_stop_while_the_old_process_runs_starts_nothing() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("3");
    let open = bundle.open(old, r#""$exe" 30 >/dev/null 2>&1 </dev/null &"#);
    let stop = bundle.root.join("stop");
    let mut relaunch = bundle.relaunch(old, open, RUNS_ARGS);
    relaunch.old_ends_within = Duration::from_secs(1);
    relaunch.stop = Some(stop.clone());
    let word = stop.clone();
    let quit = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(word, "").unwrap();
    });
    let began = std::time::Instant::now();
    let status = relaunch.command().status().unwrap();
    let took = began.elapsed();
    quit.join().unwrap();
    assert!(status.success(), "{status:?}");
    assert!(took < Duration::from_millis(900), "ends at once: {took:?}");
    assert!(bundle.opened().is_empty(), "{:?}", bundle.opened());
    assert!(bundle.running().is_empty(), "{:?}", bundle.running());
    assert!(!stop.exists(), "the word goes");
    ended.join().unwrap();
}

/// Another signed-in user's DanyWhere has the same name: the relauncher
/// counts only a process of this user as the new one. Run with the
/// script's own `others` against a process of another user (root's) whose
/// name no process of this user has, which every system runs. Where it
/// can't tell them apart (no such process: run as root, or `pgrep` lists
/// nothing), it fails rather than pass without having looked.
#[test]
fn only_a_process_of_this_user_counts_as_the_new_one() {
    let ours = String::from_utf8(Command::new("id").arg("-u").output().unwrap().stdout).unwrap();
    let ours = ours.trim();
    // `pgrep`, as the script asks: `ps` is setuid on macOS, and a sandbox
    // may not start it.
    let names_of = |uid: &str| -> Vec<String> {
        let out = Command::new("pgrep")
            .args(["-l", "-U", uid, "."])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                line.trim()
                    .split_once(' ')
                    .map(|(_, name)| name.trim().to_owned())
            })
            .collect()
    };
    let mine = names_of(ours);
    assert!(
        !mine.is_empty(),
        "pgrep lists no process of this user, not even this test's"
    );
    let processes: Vec<(String, String)> = names_of("0")
        .into_iter()
        .map(|name| ("0".to_owned(), name))
        .chain(mine.into_iter().map(|name| (ours.to_owned(), name)))
        .collect();
    let theirs = processes.iter().find(|(uid, name)| {
        uid == "0"
            && name.len() <= 15
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            && !processes
                .iter()
                .any(|(other, same)| other == ours && same == name)
    });
    let Some((_, name)) = theirs else {
        panic!(
            "no process of root's whose name none of user {ours}'s has: nothing to tell \
             apart (run as another user than root)"
        );
    };
    let others = super::SCRIPT
        .lines()
        .find(|line| line.starts_with("others()"))
        .expect("the script's others");
    let found = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("pid=0; exe=$1; {others}\nothers"))
        .arg("others")
        .arg(name)
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&found.stdout).trim().is_empty(),
        "root's {name} counted as the new process: {:?}",
        String::from_utf8_lossy(&found.stdout)
    );
    // The same look without this user's limit finds it: the test sees
    // what the limit keeps out.
    let unlimited = Command::new("pgrep").arg("-x").arg(name).output().unwrap();
    assert!(
        !String::from_utf8_lossy(&unlimited.stdout).trim().is_empty(),
        "pgrep finds {name} without the limit"
    );
}

/// The log folder is gone or can't be written: the relauncher can't keep
/// its note and starts the new version all the same (a failed redirection
/// of a special builtin such as `:` or `exec` would end the shell).
#[test]
fn a_note_that_cant_be_kept_still_starts_the_new_version() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("0.2");
    let open = bundle.open(old, "exit 0");
    let mut relaunch = bundle.relaunch(old, open, RUNS_ARGS);
    relaunch.new_runs_within = Duration::from_secs(1);
    relaunch.note = bundle.root.join("no-such-folder").join(NOTE_FILE);
    start(&relaunch);
    let begun = Instant::now();
    while bundle.running().is_empty() {
        assert!(begun.elapsed() < Duration::from_secs(15), "nothing started");
        std::thread::sleep(Duration::from_millis(50));
    }
    ended.join().unwrap();
}

/// The log folder goes while the relauncher waits for the old
/// process (its note was made at first): the direct start's own
/// redirection into the note (`exec … 2>>"$note"`) fails then, and `exec`
/// is a special builtin, whose failed redirection ends the shell: nothing
/// starts. The new version has to start all the same.
#[test]
fn a_note_whose_folder_goes_while_it_waits_still_starts_the_new_version() {
    let bundle = Bundle::new();
    let (old, ended) = old_process("0.6");
    let open = bundle.open(old, "exit 0");
    let mut relaunch = bundle.relaunch(old, open, RUNS_ARGS);
    relaunch.new_runs_within = Duration::from_secs(1);
    let logs = bundle.root.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    relaunch.note = logs.join(NOTE_FILE);
    start(&relaunch);
    let begun = Instant::now();
    while !relaunch.note.exists() {
        assert!(begun.elapsed() < Duration::from_secs(5), "no note at first");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_dir_all(&logs).unwrap();
    ended.join().unwrap();
    let begun = Instant::now();
    while bundle.running().is_empty() {
        assert!(begun.elapsed() < Duration::from_secs(10), "nothing started");
        std::thread::sleep(Duration::from_millis(50));
    }
}
