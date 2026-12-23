//! DanyWhere: `terminate:`, as the Dock's Quit and a log-out send it, asks
//! first (`danywhere_platform::terminate`), in a real event loop of tao, the
//! one Tauri runs. Without the test harness, since the event loop needs the
//! main thread; each case is a process of its own, since `terminate:` ends
//! it, with a time limit.
//!
//! The "window" is a thread that asks the main thread for something through
//! tao's proxy, as a page's saving reaches the app (Tauri's commands and
//! `run_on_main_thread`), and answers only once the main thread did it: it
//! would never answer if macOS's wait kept the event loop from running.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::main();
}

#[cfg(target_os = "macos")]
mod macos {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use danywhere_platform::terminate::{ask_first, end_now, NotAsked};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSRunLoop;
    use tao::event::{Event, StartCause};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};

    /// Longer than any case takes.
    const LIMIT: Duration = Duration::from_secs(20);

    /// A case, what the process has to say in this order, and what for.
    const CASES: [(&str, &[&str], &str); 7] = [
        (
            "regular",
            &["asked", "typed text saved", "ends"],
            "with the Dock icon, as with \"always\"",
        ),
        (
            "accessory",
            &["asked", "typed text saved", "ends"],
            "without the Dock icon, the window closed",
        ),
        (
            "twice",
            &["asked", "typed text saved", "ends"],
            "a log-out while the Dock's Quit waits",
        ),
        (
            "at-once",
            &["asked", "ends"],
            "nothing to wait for: it ends at once",
        ),
        (
            "exit-meanwhile",
            &["asked", "ends"],
            "a signal ends the app while the Dock's Quit waits",
        ),
        (
            "panics",
            &["asked", "ends"],
            "whoever is asked panics: the end isn't put off for good",
        ),
        (
            "nobody-asked",
            &["ends"],
            "without the answer `terminate:` ends the app as it is",
        ),
    ];

    pub fn main() {
        let mut arguments = std::env::args().skip(1);
        if arguments.next().as_deref() == Some("--case") {
            run(&arguments.next().expect("a case"));
        }
        let mut failed = 0;
        for (case, says, what) in CASES {
            match said_in(case) {
                Ok(said) if said == says => println!("test {case} ({what}) ... ok"),
                other => {
                    failed += 1;
                    println!("test {case} ({what}) ... FAILED: {other:?}, not {says:?}");
                }
            }
        }
        println!("{} passed; {failed} failed", CASES.len() - failed);
        std::process::exit(i32::from(failed > 0));
    }

    /// What the process of `case` said until it ended by itself.
    fn said_in(case: &str) -> Result<Vec<String>, String> {
        let mut child = Command::new(std::env::current_exe().expect("this program"))
            .args(["--case", case])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let started = Instant::now();
        let ended = loop {
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(status) => break status.success(),
                None if started.elapsed() > LIMIT => {
                    let _ = child.kill();
                    break false;
                }
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        let said: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_string)
            .collect();
        if ended {
            Ok(said)
        } else {
            Err(format!("no end within {LIMIT:?}, or a bad one: {said:?}"))
        }
    }

    fn say(what: &str) {
        println!("{what}");
        let _ = std::io::stdout().flush();
    }

    /// Sends `terminate:` from the main run loop, never from inside one of
    /// tao's handlers, as AppKit does on the Apple Event "quit".
    fn terminate_soon() {
        let send = block2::RcBlock::new(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).terminate(None);
            }
        });
        // SAFETY: the block runs on the main thread, whose run loop this is.
        unsafe { NSRunLoop::mainRunLoop().performBlock(&send) };
    }

    enum Wanted {
        /// The page's saving, on the main thread; told once it was done.
        Save(mpsc::Sender<()>),
        /// The system asks once more.
        TerminateAgain,
        /// The app exits by itself.
        Exit,
    }

    fn run(case: &str) -> ! {
        let mut event_loop = EventLoopBuilder::<Wanted>::with_user_event().build();
        event_loop.set_activation_policy(if case == "accessory" {
            ActivationPolicy::Accessory
        } else {
            ActivationPolicy::Regular
        });
        let mtm = MainThreadMarker::new().expect("runs on the main thread");
        if case != "nobody-asked" {
            let proxy = event_loop.create_proxy();
            let (at_once, twice) = (case == "at-once", case == "twice");
            let (exits, panics) = (case == "exit-meanwhile", case == "panics");
            let asked = ask_first(mtm, move || {
                say("asked");
                if at_once {
                    return false;
                }
                assert!(!panics, "the case");
                let proxy = proxy.clone();
                std::thread::spawn(move || {
                    if exits {
                        let _ = proxy.send_event(Wanted::Exit);
                        std::thread::sleep(Duration::from_millis(300));
                        end_now();
                        return;
                    }
                    if twice {
                        let _ = proxy.send_event(Wanted::TerminateAgain);
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    let (done, saved) = mpsc::channel();
                    let _ = proxy.send_event(Wanted::Save(done));
                    saved.recv().expect("the main thread saves");
                    end_now();
                });
                true
            });
            assert_eq!(asked, Ok(()));
            if at_once {
                assert_eq!(ask_first(mtm, || false), Err(NotAsked::Again));
            }
        }
        assert!(!end_now(), "nothing waits yet");
        event_loop.run(move |event, _, control_flow| {
            *control_flow = ControlFlow::Wait;
            match event {
                Event::NewEvents(StartCause::Init) => terminate_soon(),
                Event::UserEvent(Wanted::Save(done)) => {
                    say("typed text saved");
                    let _ = done.send(());
                }
                Event::UserEvent(Wanted::TerminateAgain) => terminate_soon(),
                Event::UserEvent(Wanted::Exit) => *control_flow = ControlFlow::Exit,
                Event::LoopDestroyed => say("ends"),
                _ => {}
            }
        });
    }
}
