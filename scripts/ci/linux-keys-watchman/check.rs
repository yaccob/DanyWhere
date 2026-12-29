//! Checks that the keyboard comes back when a program that uses the library stands still, and that the program takes it
//! again: `check run [pattern]`, as root in a throwaway virtual machine only.
//!
//! A virtual keyboard (uinput) types. The "desktop" reads that keyboard and the library's clone of it, and opens new
//! ones as they come, as libinput does. The library runs in a process of its own (`check app`), used as DanyWhere uses
//! it. Built with `--cfg watchman` for a library that has one, and without for one that hasn't: there the cases that
//! need it have to fail.
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, Device, EventType, InputEvent, KeyCode, MiscCode};
use handy_keys::HotkeyManager;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

const KB: &str = "measure keyboard";
const CLONES: &str = "handy-keys passthrough: measure keyboard";
const CG: &str = "/sys/fs/cgroup/measure";
const CTRL: u16 = 29;
const ALT: u16 = 56;
const SPACE: u16 = 57;
const J: u16 = 36;
const A: u16 = 30;
/// Typed while waiting for the keyboard to come back; not in `TEXT`.
const PROBE: u16 = 53;
/// thequickbrownfoxjumpsoverthelazydogandruns
const TEXT: [u16; 42] = [
    20, 35, 18, 16, 22, 23, 46, 37, 48, 19, 24, 17, 49, 33, 24, 45, 36, 22, 50, 25, 31, 24, 47, 18, 19, 20, 35, 18, 38,
    30, 44, 21, 32, 24, 34, 30, 49, 32, 19, 22, 49, 31,
];
/// So long the desktop takes to open a new keyboard, as udev and libinput do.
const DESKTOP_OPENS: u64 = 150;
/// The watchman's 1.5 s and the half second it may take on top.
const FREE_WITHIN: u64 = 2000;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn app() {
    let m = HotkeyManager::new_with_blocking().expect("manager");
    let id = m.register("Ctrl+Alt+Space".parse().unwrap()).expect("register");
    println!("ready");
    loop {
        while let Some(e) = m.try_recv() {
            if e.id == id {
                println!("hotkey {:?}", e.state);
            }
        }
        sleep(ms(10));
    }
}

struct Keyboard(VirtualDevice);
impl Keyboard {
    fn new(name: &str) -> Self {
        let mut keys = AttributeSet::<KeyCode>::new();
        (1..128).for_each(|c| keys.insert(KeyCode::new(c)));
        let mut misc = AttributeSet::<MiscCode>::new();
        misc.insert(MiscCode::MSC_SCAN);
        let dev = VirtualDevice::builder().unwrap().name(name).with_keys(&keys).unwrap().with_msc(&misc).unwrap();
        let k = Keyboard(dev.build().unwrap());
        sleep(ms(500));
        k
    }
    /// As a real keyboard: the scan code, the key, the end of the frame.
    fn key(&mut self, code: u16, value: i32) {
        let scan = InputEvent::new(EventType::MISC.0, MiscCode::MSC_SCAN.0, code as i32);
        self.0.emit(&[scan, InputEvent::new(EventType::KEY.0, code, value)]).unwrap();
    }
    fn tap(&mut self, code: u16, pause: u64) {
        self.key(code, 1);
        sleep(ms(pause));
        self.key(code, 0);
        sleep(ms(pause));
    }
    fn text(&mut self, letters: usize) {
        TEXT[..letters].iter().for_each(|c| self.tap(*c, 20));
    }
    fn chord(&mut self) {
        for c in [CTRL, ALT, SPACE] {
            self.key(c, 1);
            sleep(ms(20));
        }
        for c in [SPACE, ALT, CTRL] {
            self.key(c, 0);
            sleep(ms(20));
        }
    }
}

fn find(name: &str) -> Option<PathBuf> {
    evdev::enumerate().find(|(_, d)| d.name() == Some(name)).map(|(p, _)| p)
}
/// Whether somebody else holds the keyboard for itself.
fn grabbed(name: &str) -> bool {
    let Some(mut d) = find(name).and_then(|p| Device::open(p).ok()) else { return false };
    let r = d.grab().is_err();
    if !r {
        let _ = d.ungrab();
    }
    r
}
/// Until the app has the keyboard, for so long at most. Asking takes the keyboard for a moment, and the app must not
/// find it taken just then, so nothing is asked before the clone is there for a while.
fn until_grabbed(name: &str, limit: u64) -> Option<u64> {
    let clone = format!("handy-keys passthrough: {name}");
    let t = Instant::now();
    while t.elapsed() < ms(limit) {
        if find(&clone).is_some() {
            sleep(ms(700));
            if grabbed(name) {
                return Some(t.elapsed().as_millis() as u64);
            }
        }
        sleep(ms(50));
    }
    None
}

/// What reaches the desktop, and which keys each of its keyboards has down.
#[derive(Default)]
struct Seen {
    /// When, which key, down or up, and whether it came from the keyboard itself and not through a clone.
    events: Vec<(Instant, u16, i32, bool)>,
    down: BTreeMap<PathBuf, HashSet<u16>>,
}
struct Desktop {
    seen: Arc<Mutex<Seen>>,
    on: Arc<AtomicBool>,
}
impl Desktop {
    fn open() -> Self {
        let seen: Arc<Mutex<Seen>> = Default::default();
        let on = Arc::new(AtomicBool::new(true));
        let (s, o) = (Arc::clone(&seen), Arc::clone(&on));
        std::thread::spawn(move || {
            let mut known: HashSet<PathBuf> = HashSet::new();
            let mut first = true;
            while o.load(Ordering::SeqCst) {
                let there: HashSet<PathBuf> = fs::read_dir("/dev/input").unwrap().flatten().map(|e| e.path()).collect();
                known.retain(|p| there.contains(p));
                for p in there {
                    let node = p.to_string_lossy().contains("/event");
                    if !node || known.contains(&p) {
                        continue;
                    }
                    if !first {
                        sleep(ms(DESKTOP_OPENS));
                    }
                    // Opened too early: again next time.
                    let Ok(d) = Device::open(&p) else { continue };
                    known.insert(p.clone());
                    let name = d.name().unwrap_or_default().to_string();
                    if name.starts_with(KB) || name.starts_with(CLONES) {
                        Self::read(d, p, Arc::clone(&s));
                    }
                }
                first = false;
                sleep(ms(5));
            }
        });
        sleep(ms(500));
        Desktop { seen, on }
    }
    fn read(mut d: Device, path: PathBuf, seen: Arc<Mutex<Seen>>) {
        let direct = d.name().is_some_and(|n| n.starts_with(KB));
        std::thread::spawn(move || {
            while let Ok(events) = d.fetch_events() {
                let t = Instant::now();
                let mut s = seen.lock().unwrap();
                for e in events.filter(|e| e.event_type() == EventType::KEY) {
                    let down = s.down.entry(path.clone()).or_default();
                    // As libinput: a key-up of a key that isn't down here is nothing.
                    match e.value() {
                        1 => down.insert(e.code()),
                        0 => down.remove(&e.code()),
                        _ => continue,
                    };
                    s.events.push((t, e.code(), e.value(), direct));
                }
            }
            // A keyboard that goes lets go of its keys.
            seen.lock().unwrap().down.remove(&path);
        });
    }
    fn presses(&self, since: Instant) -> Vec<u16> {
        let seen = self.seen.lock().unwrap();
        seen.events.iter().filter(|e| e.0 >= since && e.2 == 1).map(|e| e.1).collect()
    }
    fn down(&self) -> Vec<u16> {
        let seen = self.seen.lock().unwrap();
        let all: HashSet<u16> = seen.down.values().flatten().copied().collect();
        let mut all: Vec<u16> = all.into_iter().collect();
        all.sort();
        all
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        self.on.store(false, Ordering::SeqCst);
    }
}

struct App {
    child: Child,
    out: Arc<Mutex<Vec<(Instant, String)>>>,
}
impl App {
    fn start() -> Self {
        let mut child = Command::new("/proc/self/exe")
            .arg("app")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            // A job of its own, as a shell starts it.
            .process_group(0)
            .spawn()
            .unwrap();
        let out: Arc<Mutex<Vec<(Instant, String)>>> = Default::default();
        let (o, pipe) = (Arc::clone(&out), child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for l in BufReader::new(pipe).lines().map_while(Result::ok) {
                o.lock().unwrap().push((Instant::now(), l));
            }
        });
        App { child, out }
    }
    fn pid(&self) -> i32 {
        self.child.id() as i32
    }
    fn hotkeys(&self, since: Instant) -> usize {
        self.out.lock().unwrap().iter().filter(|(t, l)| *t >= since && l.contains("Pressed")).count()
    }
    fn threads(&self) -> Vec<i32> {
        let tasks = fs::read_dir(format!("/proc/{}/task", self.pid())).unwrap().flatten();
        tasks.filter_map(|e| e.file_name().to_str()?.parse().ok()).collect()
    }
    /// The library's thread that reads the keyboard: the only one that waits in poll(2).
    fn reader(&self) -> Vec<i32> {
        for _ in 0..200 {
            for t in self.threads() {
                let s = fs::read_to_string(format!("/proc/{}/task/{t}/syscall", self.pid())).unwrap_or_default();
                if s.starts_with("7 ") || s.starts_with("271 ") {
                    return vec![t];
                }
            }
            sleep(ms(5));
        }
        panic!("no thread in poll");
    }
    /// The app's child of that name.
    fn watchman(&self) -> Option<i32> {
        let parent = format!("PPid:\t{}", self.pid());
        fs::read_dir("/proc").unwrap().flatten().find_map(|e| {
            let status = fs::read_to_string(e.path().join("status")).ok()?;
            let ours = status.starts_with("Name:\tkeys-watchman") && status.lines().any(|l| l == parent);
            ours.then(|| e.file_name().to_str()?.parse().ok()).flatten()
        })
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `(read calls, bytes read)` of a process, by the kernel's count.
fn reads(pid: i32) -> Option<String> {
    let io = fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
    let lines: Vec<&str> = io.lines().filter(|l| l.starts_with("syscr") || l.starts_with("rchar")).collect();
    Some(lines.join(" "))
}

/// Stop single threads as a debugger does.
fn seize(tids: &[i32]) {
    for &t in tids {
        unsafe {
            let how = libc::PTRACE_O_TRACESYSGOOD;
            assert_eq!(libc::ptrace(libc::PTRACE_SEIZE, t, 0, how), 0, "{}", std::io::Error::last_os_error());
            assert_eq!(libc::ptrace(libc::PTRACE_INTERRUPT, t, 0, 0), 0);
            libc::waitpid(t, std::ptr::null_mut(), libc::__WALL);
        }
    }
}

/// Let a seized thread run until it is about to make its next write, or has just made it.
fn run_to_write(t: i32, made: bool) {
    let begin = Instant::now();
    // Stopped just before a write, the end of that one is next; from anywhere else a call begins first and says it anew.
    let mut writing = true;
    while begin.elapsed() < ms(5000) {
        let mut status = 0;
        // Of `struct ptrace_syscall_info`: byte 0 says entry (1) or exit (2), the number of the call is at 24.
        let mut info = [0u8; 88];
        unsafe {
            assert_eq!(libc::ptrace(libc::PTRACE_SYSCALL, t, 0, 0), 0, "{}", std::io::Error::last_os_error());
            assert_eq!(libc::waitpid(t, &mut status, libc::__WALL), t);
            assert!(libc::WIFSTOPPED(status), "the thread ended");
            if libc::WSTOPSIG(status) != libc::SIGTRAP | 0x80 {
                continue;
            }
            assert!(libc::ptrace(libc::PTRACE_GET_SYSCALL_INFO, t, info.len(), info.as_mut_ptr()) > 0);
        }
        let call = u64::from_ne_bytes(info[24..32].try_into().unwrap()) as i64;
        match info[0] {
            1 => {
                writing = call == libc::SYS_write || call == libc::SYS_writev;
                if writing && !made {
                    return;
                }
            }
            2 if writing && made => return,
            _ => {}
        }
    }
    panic!("no write within 5 s");
}

fn put(path: &str, s: &str) -> bool {
    fs::write(path, s).inspect_err(|e| println!("    {path} <- {s}: {e}")).is_ok()
}

/// How the app is made to stand still, and to go on.
struct Standstill<'a> {
    how: &'a str,
    pid: i32,
    seized: Vec<i32>,
}
impl<'a> Standstill<'a> {
    fn begin(how: &'a str, app: &App) -> Self {
        let pid = app.pid();
        let mut seized = vec![];
        let sig = |pid, s| unsafe { assert_eq!(libc::kill(pid, s), 0) };
        match how {
            "SIGSTOP" => sig(pid, libc::SIGSTOP),
            // A terminal's Ctrl+Z goes to the whole job.
            "SIGTSTP" => sig(-pid, libc::SIGTSTP),
            "debugger" => seized = app.threads(),
            "reader" => seized = app.reader(),
            "cgroup-freeze" | "cpu-1-percent" => {
                let _ = fs::create_dir(CG);
                put(&format!("{CG}/cgroup.procs"), &pid.to_string());
                if how == "cgroup-freeze" {
                    put(&format!("{CG}/cgroup.freeze"), "1");
                } else {
                    put(&format!("{CG}/cpu.max"), "1000 100000");
                }
            }
            "crash-dump" => {
                // The system's program for crashes takes 5 s to read the dump.
                put("/tmp/slow", "#!/bin/sh\nsleep 5\ncat > /dev/null\n");
                let _ = Command::new("chmod").args(["755", "/tmp/slow"]).status();
                put("/proc/sys/kernel/core_pattern", "|/tmp/slow");
                // Not SIGSEGV: the Rust runtime catches it, and a sent one leaves the program running.
                sig(pid, libc::SIGABRT);
            }
            "kill" => sig(pid, libc::SIGKILL),
            "both" => {
                sig(app.watchman().unwrap_or(pid), libc::SIGSTOP);
                sig(pid, libc::SIGSTOP);
            }
            other => panic!("{other}"),
        }
        seize(&seized);
        Standstill { how, pid, seized }
    }
    fn end(self, watchman: Option<i32>) {
        match self.how {
            "SIGSTOP" | "SIGTSTP" => unsafe {
                libc::kill(self.pid, libc::SIGCONT);
            },
            "both" => unsafe {
                libc::kill(self.pid, libc::SIGCONT);
                libc::kill(watchman.unwrap_or(self.pid), libc::SIGCONT);
            },
            "cgroup-freeze" => {
                put(&format!("{CG}/cgroup.freeze"), "0");
            }
            "cpu-1-percent" => {
                put(&format!("{CG}/cpu.max"), "max 100000");
            }
            _ => {}
        }
        for t in self.seized {
            unsafe { libc::ptrace(libc::PTRACE_DETACH, t, 0, 0) };
        }
    }
}

/// What one case found: facts for the table, and what is wrong.
struct Case {
    name: String,
    facts: Vec<String>,
    wrong: Vec<String>,
}
impl Case {
    fn new(name: impl Into<String>) -> Self {
        Case { name: name.into(), facts: vec![], wrong: vec![] }
    }
    fn fact(&mut self, s: impl Into<String>) {
        self.facts.push(s.into());
    }
    fn must(&mut self, ok: bool, otherwise: impl Into<String>) {
        if !ok {
            self.wrong.push(otherwise.into());
        }
    }
    /// The row; whether the case is good.
    fn row(self) -> bool {
        let good = self.wrong.is_empty();
        let verdict = if good { "good".into() } else { format!("**BAD**: {}", self.wrong.join("; ")) };
        println!("| {} | {verdict} | {} |", self.name, self.facts.join("; "));
        good
    }
}

struct Scene {
    kb: Keyboard,
    app: App,
    desk: Desktop,
}
impl Scene {
    fn new(case: &mut Case) -> Self {
        let kb = Keyboard::new(KB);
        let app = App::start();
        case.must(until_grabbed(KB, 5000).is_some(), "never grabbed at the start");
        let desk = Desktop::open();
        let mut scene = Scene { kb, app, desk };
        scene.works(case, "before");
        scene
    }
    /// A letter comes once, the shortcut acts, and its main key doesn't come.
    fn works(&mut self, case: &mut Case, when: &str) {
        let t = Instant::now();
        self.kb.tap(A, 20);
        self.kb.chord();
        sleep(ms(400));
        let (keys, hot) = (self.desk.presses(t), self.app.hotkeys(t));
        case.must(keys == [A, CTRL, ALT], format!("{when}: letter and shortcut came as {keys:?}"));
        case.must(hot == 1, format!("{when}: the shortcut acted {hot} times"));
    }
    /// Type until a key arrives from the keyboard itself. One that came through the clone doesn't count: the app may
    /// send it on just before all of its threads stand still, for `kill` returns before they do.
    fn until_free(&mut self, since: Instant, limit: u64) -> Option<u64> {
        while since.elapsed() < ms(limit) {
            self.kb.tap(PROBE, 10);
            let seen = self.desk.seen.lock().unwrap();
            if let Some(e) = seen.events.iter().find(|e| e.0 >= since && e.1 == PROBE && e.2 == 1 && e.3) {
                return Some((e.0 - since).as_millis() as u64);
            }
        }
        None
    }
    fn text_comes_once(&mut self, case: &mut Case, when: &str) {
        let t = Instant::now();
        self.kb.text(42);
        sleep(ms(200));
        let keys = self.desk.presses(t);
        case.must(keys == TEXT, format!("{when}: {} of 42 letters came, or not as typed", keys.len()));
    }
    /// The app runs again: it takes the keyboard within 4 s, and all is as before.
    fn as_before(&mut self, case: &mut Case) {
        match until_grabbed(KB, 6000) {
            Some(after) => case.fact(format!("taken again after {after} ms")),
            None => case.must(false, "never taken again"),
        }
        sleep(ms(300));
        self.works(case, "afterwards");
        self.text_comes_once(case, "afterwards");
        let down = self.desk.down();
        case.must(down.is_empty(), format!("down in the end: {down:?}"));
    }
}

/// The app stands still for 5 s, or for good, with `held` down as it begins.
fn standstill(how: &str, held: &[u16]) -> bool {
    let mut case = Case::new(format!("{how}{}", match held {
        [CTRL] => " held Ctrl",
        [J] => " held J",
        _ => "",
    }));
    let mut s = Scene::new(&mut case);
    let watchman = s.app.watchman();
    let before = watchman.and_then(reads);
    held.iter().for_each(|&c| s.kb.key(c, 1));
    sleep(ms(200));

    let t = Instant::now();
    let still = Standstill::begin(how, &s.app);
    let dies = how == "kill";
    match s.until_free(t, 4000) {
        Some(after) => {
            case.fact(format!("free after {after} ms"));
            case.must(after <= if dies { 500 } else { FREE_WITHIN }, format!("free only after {after} ms"));
        }
        None => case.must(false, "no key came for 4 s"),
    }
    held.iter().for_each(|&c| s.kb.key(c, 0));
    sleep(ms(50));
    s.text_comes_once(&mut case, "meanwhile");
    let down = s.desk.down();
    case.must(down.is_empty(), format!("down meanwhile: {down:?}"));
    if let (Some(pid), Some(before), false) = (watchman, before, dies || how == "crash-dump") {
        let after = reads(pid);
        case.must(after.as_ref() == Some(&before), format!("the watchman read: {before} then {after:?}"));
    }
    sleep(ms(5000).saturating_sub(t.elapsed()));
    if how == "crash-dump" {
        sleep(ms(3000));
        put("/proc/sys/kernel/core_pattern", "core");
    }

    if !dies && how != "crash-dump" {
        let c = Instant::now();
        still.end(watchman);
        sleep(ms(300));
        let late = s.desk.presses(c);
        case.must(late.is_empty(), format!("came after it went on: {late:?}"));
        s.as_before(&mut case);
    } else {
        sleep(ms(300));
        let clones = evdev::enumerate().filter(|(_, d)| d.name().is_some_and(|n| n.starts_with(CLONES))).count();
        case.must(clones == 0, format!("{clones} clones left"));
        let left = watchman.is_some_and(|w| fs::metadata(format!("/proc/{w}")).is_ok());
        case.must(!left, "the watchman is still there");
        case.must(!grabbed(KB), "still grabbed");
    }
    drop(s);
    let _ = fs::remove_dir(CG);
    sleep(ms(300));
    case.row()
}

/// The app has read a key and stands still just before it sends it on: the key never comes, neither when the keyboard is
/// free nor once the app goes on, and nothing stays down of it.
fn read_and_not_sent(key: u16) -> bool {
    let name = if key == CTRL { "Ctrl" } else { "J" };
    let mut case = Case::new(format!("{name} is read, then the app stands still before it sends it on"));
    let mut s = Scene::new(&mut case);
    let reader = s.app.reader();
    seize(&reader);
    s.kb.key(key, 1);
    run_to_write(reader[0], false);
    let t = Instant::now();
    match s.until_free(t, 4000) {
        Some(after) => {
            case.fact(format!("free after {after} ms"));
            case.must(after <= FREE_WITHIN, format!("free only after {after} ms"));
        }
        None => case.must(false, "no key came for 4 s"),
    }
    s.kb.key(key, 0);
    sleep(ms(50));
    s.text_comes_once(&mut case, "meanwhile");

    // It goes on, and stands still once more when it has sent the key and the end of its frame (or has been refused,
    // and says so): the desktop gets the time to read what came.
    let on = Instant::now();
    run_to_write(reader[0], true);
    run_to_write(reader[0], true);
    sleep(ms(200));
    let late = s.desk.presses(on);
    case.must(late.is_empty(), format!("came after it went on: {late:?}"));
    unsafe { libc::ptrace(libc::PTRACE_DETACH, reader[0], 0, 0) };
    sleep(ms(300));
    let down = s.desk.down();
    case.must(down.is_empty(), format!("down after it went on: {down:?}"));
    s.as_before(&mut case);
    case.row()
}

/// Shorter than the watchman's time, with more typed than the kernel keeps and Ctrl let go of meanwhile.
fn hiccup() -> bool {
    let mut case = Case::new("SIGSTOP for 0.9 s, 42 letters, Ctrl let go of meanwhile");
    let mut s = Scene::new(&mut case);
    s.kb.key(CTRL, 1);
    sleep(ms(200));
    let t = Instant::now();
    let still = Standstill::begin("SIGSTOP", &s.app);
    TEXT.iter().for_each(|c| s.kb.tap(*c, 4));
    s.kb.key(CTRL, 0);
    sleep(ms(900).saturating_sub(t.elapsed()));
    still.end(None);
    sleep(ms(500));
    case.fact(format!("{} of 42 came afterwards", s.desk.presses(t).len()));
    let down = s.desk.down();
    case.must(down.is_empty(), format!("down afterwards: {down:?}"));
    case.must(grabbed(KB), "taken away although it was short");
    s.as_before(&mut case);
    case.row()
}

/// Three keys typed in a standstill shorter than the watchman's time all come: nobody else took one from the queue.
fn nobody_reads() -> bool {
    let mut case = Case::new("SIGSTOP for 0.8 s, three letters");
    let mut s = Scene::new(&mut case);
    let t = Instant::now();
    let still = Standstill::begin("SIGSTOP", &s.app);
    s.kb.text(3);
    sleep(ms(800).saturating_sub(t.elapsed()));
    still.end(None);
    sleep(ms(300));
    let keys = s.desk.presses(t);
    case.must(keys == TEXT[..3], format!("came: {keys:?}"));
    s.as_before(&mut case);
    case.row()
}

/// Standing still again and again leads back to the same state.
fn again_and_again() -> bool {
    let mut case = Case::new("SIGSTOP 2.2 s, three times");
    let mut s = Scene::new(&mut case);
    for _ in 0..3 {
        let t = Instant::now();
        let still = Standstill::begin("SIGSTOP", &s.app);
        case.must(s.until_free(t, FREE_WITHIN).is_some(), "not free in time");
        sleep(ms(2200).saturating_sub(t.elapsed()));
        still.end(None);
        sleep(ms(700));
    }
    s.as_before(&mut case);
    case.row()
}

/// 1 % of a processor for 8 s: what comes then is told, not judged; afterwards all is as before.
fn starved() -> bool {
    let mut case = Case::new("1 percent of a processor for 8 s");
    let mut s = Scene::new(&mut case);
    let t = Instant::now();
    let still = Standstill::begin("cpu-1-percent", &s.app);
    s.kb.text(42);
    s.kb.text(42);
    sleep(ms(8000).saturating_sub(t.elapsed()));
    case.fact(format!("{} of 84 came", s.desk.presses(t).len()));
    still.end(None);
    s.as_before(&mut case);
    drop(s);
    let _ = fs::remove_dir(CG);
    case.row()
}

/// Typed on while the app takes the keyboard again: how much of it comes, and nothing twice.
fn typed_through() -> bool {
    let mut case = Case::new("typed on while it takes the keyboard again");
    let mut s = Scene::new(&mut case);
    let t = Instant::now();
    let still = Standstill::begin("SIGSTOP", &s.app);
    case.must(s.until_free(t, FREE_WITHIN).is_some(), "not free in time");
    still.end(None);
    let t = Instant::now();
    (0..3).for_each(|_| s.kb.text(42));
    sleep(ms(300));
    let keys = s.desk.presses(t);
    case.fact(format!("{} of 126 came", keys.len()));
    // Each letter that came follows in the order typed, none twice.
    let mut typed = TEXT.iter().chain(&TEXT).chain(&TEXT);
    case.must(keys.iter().all(|k| typed.any(|t| t == k)), "not in the order typed, or twice");
    case.must(keys.len() >= 120, "more than six letters lost");
    s.as_before(&mut case);
    case.row()
}

/// The watchman is killed: no key is lost to it, and the app gets a new one.
fn watchman_killed() -> bool {
    let mut case = Case::new("the watchman is killed, Ctrl held");
    let mut s = Scene::new(&mut case);
    let Some(first) = s.app.watchman() else {
        case.must(false, "no watchman");
        return case.row();
    };
    s.kb.key(CTRL, 1);
    sleep(ms(100));
    unsafe { libc::kill(first, libc::SIGKILL) };
    sleep(ms(200));
    s.kb.key(CTRL, 0);
    sleep(ms(50));
    s.text_comes_once(&mut case, "at once");
    s.as_before(&mut case);
    let second = s.app.watchman();
    case.must(second.is_some_and(|p| p != first), "no new watchman");
    case.row()
}

/// A keyboard plugged in later is given back too.
fn plugged_in_later() -> bool {
    let mut case = Case::new("a keyboard plugged in later");
    let mut s = Scene::new(&mut case);
    let name = format!("{KB} two");
    let mut second = Keyboard::new(&name);
    case.must(until_grabbed(&name, 3000).is_some(), "the second one is never grabbed");
    let t = Instant::now();
    let still = Standstill::begin("SIGSTOP", &s.app);
    sleep(ms(FREE_WITHIN));
    let typed = Instant::now();
    second.text(10);
    s.kb.text(10);
    sleep(ms(200));
    let both: Vec<u16> = TEXT[..10].iter().chain(&TEXT[..10]).copied().collect();
    let keys = s.desk.presses(typed);
    case.must(keys == both, format!("{} of 20 came", keys.len()));
    case.fact(format!("stood still {} ms", t.elapsed().as_millis()));
    still.end(None);
    case.must(until_grabbed(&name, 6000).is_some(), "the second one is never taken again");
    // Unplugged, nothing of it stays, and the first goes on.
    drop(second);
    sleep(ms(500));
    let clone = format!("{CLONES} two");
    case.must(find(&clone).is_none(), "its clone stays");
    s.as_before(&mut case);
    case.row()
}

/// The app ends the ordinary way, by SIGTERM.
fn ends() -> bool {
    let mut case = Case::new("SIGTERM");
    let s = Scene::new(&mut case);
    let watchman = s.app.watchman();
    unsafe { libc::kill(s.app.pid(), libc::SIGTERM) };
    sleep(ms(300));
    case.must(!grabbed(KB), "still grabbed");
    let left = watchman.is_some_and(|w| fs::metadata(format!("/proc/{w}")).is_ok());
    case.must(!left, "the watchman is still there");
    case.row()
}

/// Every process stops and goes on, as around a sleep of the computer, by the kernel's own test, which freezes the
/// processes for 5 s and does not sleep. A real sleep isn't played: the virtual machine never wakes from it.
fn asleep(state: &str, held: &[u16]) -> bool {
    let held_too = if held.is_empty() { "" } else { " held Ctrl" };
    let mut case = Case::new(format!("frozen as for a sleep ({state}){held_too}"));
    let mut s = Scene::new(&mut case);
    held.iter().for_each(|&c| s.kb.key(c, 1));
    sleep(ms(200));
    if !put("/sys/power/pm_test", "freezer") {
        case.must(false, "not playable: no pm_test");
        return case.row();
    }
    let wall = std::time::SystemTime::now();
    let slept = put("/sys/power/state", state);
    case.fact(format!("away {} ms", wall.elapsed().unwrap_or_default().as_millis()));
    case.must(slept, "not playable: the processes were not frozen");
    put("/sys/power/pm_test", "none");
    held.iter().for_each(|&c| s.kb.key(c, 0));
    let t = Instant::now();
    s.kb.text(42);
    sleep(ms(200));
    case.fact(format!("{} of 42 came at once", s.desk.presses(t).len()));
    s.as_before(&mut case);
    case.row()
}

/// Both processes stand still, the limit of this way: told, not judged.
fn both_stand() -> bool {
    let mut case = Case::new("app and watchman both stopped (the limit)");
    let mut s = Scene::new(&mut case);
    let watchman = s.app.watchman();
    let t = Instant::now();
    let still = Standstill::begin("both", &s.app);
    case.fact(format!("free after {:?} ms", s.until_free(t, 4000)));
    still.end(watchman);
    s.as_before(&mut case);
    case.row()
}

fn main() -> ExitCode {
    #[cfg(watchman)]
    handy_keys::run_watchman_if_asked();
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("app") => {
            app();
            return ExitCode::SUCCESS;
        }
        Some("run") => {}
        _ => panic!("check run [pattern]"),
    }
    let only = args.get(2).cloned().unwrap_or_default();
    // The app needs the controllers for the 1 percent.
    let _ = fs::write("/sys/fs/cgroup/cgroup.subtree_control", "+cpu");
    println!("| case | verdict | facts |\n|---|---|---|");
    let mut cases: Vec<(String, Box<dyn Fn() -> bool>)> = vec![];
    for how in ["SIGSTOP", "SIGTSTP", "debugger", "reader", "cgroup-freeze", "crash-dump", "kill"] {
        for held in [&[][..], &[CTRL], &[J]] {
            cases.push((how.into(), Box::new(move || standstill(how, held))));
        }
    }
    // Where the app stands when the signal comes is chance, so these two are played often.
    for how in ["SIGSTOP", "crash-dump"] {
        for held in [&[][..], &[CTRL], &[J]].repeat(10) {
            cases.push((format!("thirty-{how}"), Box::new(move || standstill(how, held))));
        }
    }
    for key in [J, CTRL] {
        cases.push(("read-and-not-sent".into(), Box::new(move || read_and_not_sent(key))));
    }
    cases.push(("hiccup".into(), Box::new(hiccup)));
    cases.push(("nobody-reads".into(), Box::new(nobody_reads)));
    cases.push(("again".into(), Box::new(again_and_again)));
    cases.push(("starved".into(), Box::new(starved)));
    cases.push(("typed-through".into(), Box::new(typed_through)));
    cases.push(("watchman-killed".into(), Box::new(watchman_killed)));
    cases.push(("plugged-in".into(), Box::new(plugged_in_later)));
    cases.push(("ends".into(), Box::new(ends)));
    cases.push(("both".into(), Box::new(both_stand)));
    for state in ["freeze", "mem"] {
        cases.push((format!("frozen-{state}"), Box::new(move || asleep(state, &[]))));
        cases.push((format!("frozen-{state}"), Box::new(move || asleep(state, &[CTRL]))));
    }
    let results: Vec<bool> = cases.iter().filter(|(n, _)| n.starts_with(&only)).map(|(_, case)| case()).collect();
    let bad = results.iter().filter(|good| !**good).count();
    println!("\n{} cases, {bad} bad", results.len());
    if bad == 0 && !results.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
