//! Measures what the keyboard does while the library, or one of its threads, stands still.
//! Runs as root in a throwaway virtual machine only: `hang all [pattern]`.
//!
//! A virtual keyboard (uinput) types; the "desktop" is a second reader that opens the keyboard and the library's
//! clone of it, as libinput does. The library runs in a process of its own (`hang app`), used as DanyWhere uses it.
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, Device, EventType, InputEvent, KeyCode, MiscCode};
use handy_keys::HotkeyManager;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

const KB: &str = "measure keyboard";
const CLONE: &str = "handy-keys passthrough: measure keyboard";
const CG: &str = "/sys/fs/cgroup/measure";
const EVIOCGRAB: u64 = 0x4004_4590;
const EVIOCREVOKE: u64 = 0x4004_4591;
const CTRL: u16 = 29;
const ALT: u16 = 56;
const SPACE: u16 = 57;
const J: u16 = 36;
/// thequickbrownfoxjumpsoverthelazydogandruns
const TEXT: [u16; 42] = [
    20, 35, 18, 16, 22, 23, 46, 37, 48, 19, 24, 17, 49, 33, 24, 45, 36, 22, 50, 25, 31, 24, 47, 18, 19, 20, 35, 18, 38,
    30, 44, 21, 32, 24, 34, 30, 49, 32, 19, 22, 49, 31,
];
fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn app(blocking: bool) {
    let m = if blocking { HotkeyManager::new_with_blocking() } else { HotkeyManager::new() }.expect("manager");
    let id = m.register("Ctrl+Alt+Space".parse().unwrap()).expect("register");
    println!("ready");
    let hang = Arc::new(Mutex::new(false));
    let h = Arc::clone(&hang);
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            match line.as_deref() {
                Ok("hang") => *h.lock().unwrap() = true,
                Ok("go") => *h.lock().unwrap() = false,
                _ => std::process::exit(0),
            }
        }
        std::process::exit(0);
    });
    loop {
        if !*hang.lock().unwrap() {
            while let Some(e) = m.try_recv() {
                if e.id == id {
                    println!("hotkey {:?}", e.state);
                }
            }
        }
        sleep(ms(10));
    }
}

struct Keyboard(VirtualDevice);
impl Keyboard {
    fn new() -> Self {
        let mut keys = AttributeSet::<KeyCode>::new();
        (1..128).for_each(|c| keys.insert(KeyCode::new(c)));
        let mut misc = AttributeSet::<MiscCode>::new();
        misc.insert(MiscCode::MSC_SCAN);
        let dev = VirtualDevice::builder().unwrap().name(KB).with_keys(&keys).unwrap().with_msc(&misc).unwrap();
        let k = Keyboard(dev.build().unwrap());
        sleep(ms(500));
        k
    }
    /// As a real keyboard: the scan code, the key, the end of the frame.
    fn key(&mut self, code: u16, value: i32) {
        let scan = InputEvent::new(EventType::MISC.0, MiscCode::MSC_SCAN.0, code as i32);
        self.0.emit(&[scan, InputEvent::new(EventType::KEY.0, code, value)]).unwrap();
    }
    fn tap(&mut self, code: u16) {
        self.key(code, 1);
        sleep(ms(20));
        self.key(code, 0);
        sleep(ms(20));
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
fn grabbed() -> bool {
    let Some(p) = find(KB) else { return false };
    let mut d = Device::open(p).unwrap();
    let r = d.grab().is_err();
    if !r {
        let _ = d.ungrab();
    }
    r
}

type Seen = Arc<Mutex<Vec<(Instant, u16, i32)>>>;
struct Desktop {
    seen: Seen,
}
impl Desktop {
    fn open() -> Self {
        let seen: Seen = Default::default();
        let paths: Vec<_> = [KB, CLONE].iter().filter_map(|n| find(n)).collect();
        for p in &paths {
            let mut d = Device::open(p).unwrap();
            let s = Arc::clone(&seen);
            std::thread::spawn(move || {
                while let Ok(events) = d.fetch_events() {
                    let t = Instant::now();
                    let mut s = s.lock().unwrap();
                    s.extend(events.filter(|e| e.event_type() == EventType::KEY).map(|e| (t, e.code(), e.value())));
                }
            });
        }
        Desktop { seen }
    }
    fn presses(&self, since: Instant) -> Vec<u16> {
        self.seen.lock().unwrap().iter().filter(|e| e.0 >= since && e.2 == 1).map(|e| e.1).collect()
    }
    fn first(&self, since: Instant) -> Option<u64> {
        self.seen.lock().unwrap().iter().find(|e| e.0 >= since).map(|e| (e.0 - since).as_millis() as u64)
    }
    /// The keys the desktop has down: the clone's, and the keyboard's own while nobody holds it for itself.
    fn down(&self) -> Vec<u16> {
        let own = if grabbed() { None } else { find(KB) };
        let mut down: Vec<u16> = find(CLONE)
            .into_iter()
            .chain(own)
            .filter_map(|p| Device::open(p).ok()?.get_key_state().ok())
            .flat_map(|k| k.iter().map(|c| c.code()).collect::<Vec<_>>())
            .collect();
        down.sort();
        down.dedup();
        down
    }
}

struct App {
    child: Child,
    out: Arc<Mutex<Vec<(Instant, String)>>>,
}
impl App {
    fn start(blocking: bool) -> Self {
        let mut child = Command::new("/proc/self/exe")
            .args(["app", if blocking { "blocking" } else { "listening" }])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // A job of its own, as a shell starts it: Ctrl+Z stops no orphaned job.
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
        for _ in 0..100 {
            if !out.lock().unwrap().is_empty() {
                break;
            }
            sleep(ms(50));
        }
        sleep(ms(700));
        App { child, out }
    }
    fn pid(&self) -> i32 {
        self.child.id() as i32
    }
    fn say(&mut self, s: &str) {
        let _ = writeln!(self.child.stdin.as_mut().unwrap(), "{s}");
    }
    fn hotkeys(&self, since: Instant) -> usize {
        self.out.lock().unwrap().iter().filter(|(t, l)| *t >= since && l.contains("Pressed")).count()
    }
    fn threads(&self) -> Vec<i32> {
        let mut t: Vec<i32> = fs::read_dir(format!("/proc/{}/task", self.pid()))
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect();
        t.sort();
        t
    }
    /// The library's thread that reads the keyboard: the only one that waits in poll(2).
    fn reader(&self) -> i32 {
        for _ in 0..200 {
            for t in self.threads() {
                let s = fs::read_to_string(format!("/proc/{}/task/{t}/syscall", self.pid())).unwrap_or_default();
                if s.starts_with("7 ") || s.starts_with("271 ") {
                    return t;
                }
            }
            sleep(ms(5));
        }
        panic!("no thread in poll");
    }
}
/// Stop single threads as a debugger does.
fn seize(tids: &[i32]) {
    for &t in tids {
        unsafe {
            assert_eq!(libc::ptrace(libc::PTRACE_SEIZE, t, 0, 0), 0, "{}", std::io::Error::last_os_error());
            assert_eq!(libc::ptrace(libc::PTRACE_INTERRUPT, t, 0, 0), 0);
            libc::waitpid(t, std::ptr::null_mut(), libc::__WALL);
        }
    }
}
fn detach(tids: &[i32]) {
    for &t in tids {
        unsafe { libc::ptrace(libc::PTRACE_DETACH, t, 0, 0) };
    }
}

/// Copies of the app's open devices, as a watchman would hold them: (keyboards, uinput clones, pidfd).
fn copies(pid: i32) -> (Vec<i32>, Vec<i32>, i32) {
    unsafe {
        let pidfd = libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32;
        let (mut kb, mut clone) = (vec![], vec![]);
        for e in fs::read_dir(format!("/proc/{pid}/fd")).unwrap().flatten() {
            let to = fs::read_link(e.path()).unwrap_or_default();
            let to = to.to_string_lossy().to_string();
            let n: i32 = e.file_name().to_str().unwrap().parse().unwrap();
            if to.starts_with("/dev/input/event") {
                kb.push(libc::syscall(libc::SYS_pidfd_getfd, pidfd, n, 0) as i32);
            } else if to == "/dev/uinput" {
                clone.push(libc::syscall(libc::SYS_pidfd_getfd, pidfd, n, 0) as i32);
            }
        }
        (kb, clone, pidfd)
    }
}

/// What a watchman process with copies of the app's open devices can do. `watchman-revoke`: hand on what waits in the
/// queue, then take the keyboard from the app for good; `watchman-blind`: take it without ever reading a key;
/// `watchman-ungrab`: only end the grab.
fn watchman(pid: i32, how: &str) {
    let (kb, clone, pidfd) = copies(pid);
    unsafe {
        for &fd in &kb {
            if how == "watchman-revoke" {
                let mut buf = [0u8; 24 * 64];
                loop {
                    let n = libc::read(fd, buf.as_mut_ptr().cast(), buf.len());
                    if n <= 0 {
                        break;
                    }
                    // Every clone gets it; only the measured keyboard types, and only its clone is read.
                    for &c in &clone {
                        libc::write(c, buf.as_ptr().cast(), n as usize);
                    }
                }
                libc::ioctl(fd, EVIOCREVOKE as _, 0);
            } else if how == "watchman-blind" {
                libc::ioctl(fd, EVIOCREVOKE as _, 0);
            } else {
                libc::ioctl(fd, EVIOCGRAB as _, 0);
            }
        }
        for &c in &clone {
            for code in (1..128u16).chain([0]) {
                let mut ev = [0u8; 24];
                ev[16] = (code != 0) as u8;
                ev[18..20].copy_from_slice(&code.to_ne_bytes());
                libc::write(c, ev.as_ptr().cast(), 24);
            }
        }
        for fd in kb.into_iter().chain(clone).chain([pidfd]) {
            libc::close(fd);
        }
    }
}

fn put(path: &str, s: &str) -> bool {
    let r = fs::write(path, s);
    if let Err(e) = &r {
        println!("    {path} <- {s}: {e}");
    }
    r.is_ok()
}

/// One case: who stands still, what is held down as it begins, how many letters are typed meanwhile.
fn case(name: &str, how: &str, blocking: bool, held: &[u16], letters: usize) {
    let mut kb = Keyboard::new();
    let mut app = App::start(blocking);
    let desk = Desktop::open();
    sleep(ms(300));
    let t = Instant::now();
    kb.tap(30);
    kb.chord();
    sleep(ms(300));
    let before = format!("{}/{}", desk.presses(t).len(), app.hotkeys(t));
    let was = grabbed();
    let reader = app.reader();
    let pid = app.pid();
    for &c in held {
        kb.key(c, 1);
        sleep(ms(30));
    }
    sleep(ms(200));
    let sig = |s| unsafe {
        libc::kill(pid, s);
    };
    let mut stopped = vec![];
    match how {
        "nothing" => {}
        "SIGSTOP" | "watchman-ungrab" | "watchman-revoke" | "watchman-blind" => sig(libc::SIGSTOP),
        "SIGTSTP" => sig(libc::SIGTSTP),
        "reader" => stopped = vec![reader],
        "all-others" => stopped = app.threads().into_iter().filter(|t| *t != reader).collect(),
        "debugger" => stopped = app.threads(),
        "app-thread" => app.say("hang"),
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
            sig(libc::SIGABRT);
        }
        "kill" => sig(libc::SIGKILL),
        other => panic!("{other}"),
    }
    seize(&stopped);
    sleep(ms(300));
    if how.starts_with("watchman") {
        // Typed before the watchman notices.
        let early = Instant::now();
        for c in &TEXT[..5] {
            kb.tap(*c);
        }
        sleep(ms(1000));
        watchman(pid, how);
        sleep(ms(500));
        println!("typed before the watchman acted ({name}): {} of 5 came", desk.presses(early).len());
    }
    let t = Instant::now();
    for &c in held.iter().rev() {
        kb.key(c, 0);
        sleep(ms(20));
    }
    for c in &TEXT[..letters] {
        kb.tap(*c);
    }
    sleep(ms(500));
    let during = desk.presses(t).len();
    let first = desk.first(t);
    let down = desk.down();
    let still = grabbed();
    let mut free = None;
    if how == "crash-dump" {
        while t.elapsed() < Duration::from_secs(30) {
            if !grabbed() {
                free = Some(t.elapsed().as_millis());
                break;
            }
            sleep(ms(50));
        }
        put("/proc/sys/kernel/core_pattern", "core");
    }
    while t.elapsed() < ms(4000) {
        sleep(ms(50));
    }
    let c = Instant::now();
    match how {
        "SIGSTOP" | "SIGTSTP" | "watchman-ungrab" | "watchman-revoke" | "watchman-blind" => sig(libc::SIGCONT),
        "app-thread" => app.say("go"),
        "cgroup-freeze" => {
            put(&format!("{CG}/cgroup.freeze"), "0");
        }
        "cpu-1-percent" => {
            put(&format!("{CG}/cpu.max"), "max 100000");
        }
        _ => {}
    }
    detach(&stopped);
    sleep(ms(1500));
    let late = desk.presses(c).len();
    let hot_late = app.hotkeys(c);
    let down_after = desk.down();
    let t = Instant::now();
    kb.tap(30);
    kb.chord();
    sleep(ms(500));
    println!(
        "| {name} | {before} | {was} | {still} | {during} of {letters} | {} | {down:?} | {late} | {hot_late} | {down_after:?} | {}/{} | {} |",
        first.map_or("-".into(), |m| format!("{m} ms")),
        desk.presses(t).len(),
        app.hotkeys(t),
        free.map_or("-".into(), |m| format!("{m} ms")),
    );
    let _ = app.child.kill();
    let _ = app.child.wait();
    let _ = fs::remove_dir(CG);
    drop(kb);
    sleep(ms(500));
}

/// The computer sleeps with the app running, and wakes by its clock.
fn sleep_case(name: &str, state: &str, held: &[u16]) {
    let mut kb = Keyboard::new();
    let mut app = App::start(true);
    let desk = Desktop::open();
    for &c in held {
        kb.key(c, 1);
        sleep(ms(30));
    }
    sleep(ms(200));
    let wall = std::time::SystemTime::now();
    put("/sys/class/rtc/rtc0/wakealarm", "0");
    put("/sys/class/rtc/rtc0/wakealarm", "+6");
    let slept = put("/sys/power/state", state);
    let away = wall.elapsed().unwrap().as_millis();
    let t = Instant::now();
    for &c in held {
        kb.key(c, 0);
        sleep(ms(20));
    }
    for c in &TEXT {
        kb.tap(*c);
    }
    kb.chord();
    sleep(ms(500));
    println!(
        "| {name} | slept {slept}, {away} ms | {} of 42 (and Ctrl, Alt) | first after {:?} ms | hotkeys {} | down {:?} | grabbed {} |",
        desk.presses(t).iter().filter(|c| ![CTRL, ALT].contains(c)).count(),
        desk.first(t),
        app.hotkeys(t),
        desk.down(),
        grabbed()
    );
    let _ = app.child.kill();
    let _ = app.child.wait();
}

/// The app is killed while a watchman still holds its copies, so the watchman is the last to hold the devices.
/// What the keyboard does then, and after the watchman lets go (ungrab and close; it reads nothing).
fn last(name: &str, held: &[u16]) {
    let mut kb = Keyboard::new();
    let mut app = App::start(true);
    let desk = Desktop::open();
    sleep(ms(300));
    for &c in held {
        kb.key(c, 1);
        sleep(ms(30));
    }
    sleep(ms(200));
    let (fds, clones, pidfd) = copies(app.pid());
    let _ = app.child.kill();
    let _ = app.child.wait();
    sleep(ms(500));
    let was = grabbed();
    let t = Instant::now();
    for &c in held {
        kb.key(c, 0);
        sleep(ms(20));
    }
    for c in &TEXT[..10] {
        kb.tap(*c);
    }
    sleep(ms(500));
    let during = desk.presses(t).len();
    let down = desk.down();
    for fd in fds.iter().copied() {
        unsafe {
            libc::ioctl(fd, EVIOCGRAB as _, 0);
        }
    }
    for fd in fds.iter().chain(clones.iter()).copied().chain([pidfd]) {
        unsafe {
            libc::close(fd);
        }
    }
    sleep(ms(700));
    let still = grabbed();
    let t = Instant::now();
    for c in &TEXT[..10] {
        kb.tap(*c);
    }
    sleep(ms(500));
    println!(
        "| {name} | copies {}/{} | grabbed after kill {was} | {during} of 10 came | down {down:?} | after letting go: grabbed {still}, {} of 10 came, down {:?} |",
        fds.len(),
        clones.len(),
        desk.presses(t).len(),
        desk.down()
    );
}

/// How many keys typed during a standstill survive it.
fn limit() {
    for n in [5, 8, 9, 10, 11, 12, 15, 20] {
        let mut kb = Keyboard::new();
        let mut app = App::start(true);
        let desk = Desktop::open();
        unsafe { libc::kill(app.pid(), libc::SIGSTOP) };
        for c in &TEXT[..n] {
            kb.tap(*c);
        }
        let c = Instant::now();
        unsafe { libc::kill(app.pid(), libc::SIGCONT) };
        sleep(ms(700));
        println!("| limit | {n} typed | {} came |", desk.presses(c).len());
        let _ = app.child.kill();
        let _ = app.child.wait();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("app") => return app(args[2] == "blocking"),
        Some("all") => {}
        _ => panic!("hang all [pattern]"),
    }
    let only = args.get(2).cloned().unwrap_or_default();
    // The app needs the controllers for the 1 percent.
    let _ = fs::write("/sys/fs/cgroup/cgroup.subtree_control", "+cpu");
    println!("| case | before: keys/hotkeys (3/1 with the grab, 4/1 without) | grabbed | grabbed meanwhile | letters that came meanwhile | first | down meanwhile | came afterwards | hotkeys afterwards | down afterwards | last try keys/hotkeys | freed after |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
    type C = (&'static str, bool, &'static [u16], usize);
    let mut cases: Vec<C> = vec![];
    for how in ["nothing", "SIGSTOP", "SIGTSTP", "reader", "all-others", "debugger", "app-thread", "cgroup-freeze"] {
        cases.push((how, true, &[], 10));
        cases.push((how, true, &[CTRL], 42));
        cases.push((how, true, &[J], 42));
    }
    cases.push(("SIGSTOP", true, &[CTRL], 5));
    cases.push(("cpu-1-percent", true, &[], 42));
    cases.push(("cpu-1-percent", true, &[CTRL], 42));
    cases.push(("crash-dump", true, &[], 10));
    cases.push(("crash-dump", true, &[J], 10));
    cases.push(("kill", true, &[J], 10));
    for how in ["watchman-ungrab", "watchman-revoke", "watchman-blind"] {
        cases.push((how, true, &[], 10));
        cases.push((how, true, &[CTRL], 42));
    }
    for how in ["nothing", "SIGSTOP", "reader", "crash-dump", "kill"] {
        cases.push((how, false, &[CTRL], 42));
    }
    for (how, blocking, held, n) in cases {
        let name = format!("{how}{} held={held:?} n={n}", if blocking { "" } else { " (listening only)" });
        if name.contains(&only) {
            case(&name, how, blocking, held, n);
        }
    }
    if "limit".contains(&only) {
        limit();
    }
    if "watchman-last".contains(&only) {
        last("watchman-last", &[]);
        last("watchman-last held J", &[J]);
    }
    for state in ["freeze", "mem"] {
        let name = format!("sleep-{state}");
        if name.contains(&only) {
            sleep_case(&name, state, &[]);
            sleep_case(&format!("{name} held Ctrl"), state, &[CTRL]);
        }
    }
    println!("done");
}
