//! "At once" or "at the next start", asked at any moment and in any order:
//! what the person chose last is what happens. The orders are made up at
//! random and held against a second description of what they lead to
//! ([`Expected`]), which knows no thread, no lock and no run.

use super::*;

/// What a person, the net and the releases do, one after the other.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// The view shows the newest version, and one of its buttons is pressed.
    Ask(InstallWhen),
    /// A button of the version that is at work or waits, where one is.
    AskSame(InstallWhen),
    DictationBegins,
    DictationEnds,
    /// The package came in, or its loading failed.
    LoadingEnds(bool),
    NewerRelease,
}

/// Where the versions stand, in a person's words.
#[derive(Debug, Clone, PartialEq)]
enum Stands {
    Nothing,
    Loads(String, InstallWhen),
    /// Loaded, to be installed at the dictation's end.
    WaitsForDictation(String),
    /// Loaded, to be installed at the Quit.
    WaitsForQuit(String),
    LoadingFailed(String),
    /// Installed; DanyWhere starts again.
    StartedAgain(String),
}

struct Expected {
    stands: Stands,
    newest: u32,
    dictating: bool,
}

fn version(newest: u32) -> String {
    format!("0.{newest}.0")
}

impl Expected {
    /// The version the window speaks of beside the newest one.
    fn at_hand(&self) -> Option<String> {
        match &self.stands {
            Stands::Loads(version, _)
            | Stands::WaitsForDictation(version)
            | Stands::WaitsForQuit(version) => Some(version.clone()),
            _ => None,
        }
    }

    fn install_now(&mut self, version: String) {
        self.stands = if self.dictating {
            Stands::WaitsForDictation(version)
        } else {
            Stands::StartedAgain(version)
        };
    }

    fn ask(&mut self, when: InstallWhen, shown: String) {
        match (self.stands.clone(), when) {
            (Stands::StartedAgain(_), _) => {}
            // One at a time: what loads goes on, for the choice made last.
            (Stands::Loads(version, _), when) => self.stands = Stands::Loads(version, when),
            (Stands::WaitsForDictation(version), InstallWhen::AtQuit) => {
                self.stands = Stands::WaitsForQuit(version)
            }
            (Stands::WaitsForDictation(_), InstallWhen::AfterDictation) => {}
            (Stands::WaitsForQuit(version), InstallWhen::AtQuit) if version == shown => {}
            (Stands::WaitsForQuit(version), InstallWhen::AfterDictation) if version == shown => {
                self.install_now(version)
            }
            // Only the newest can be loaded; one that waited gives way to it.
            _ if shown == version(self.newest) => self.stands = Stands::Loads(shown, when),
            _ => self.stands = Stands::Nothing,
        }
    }

    fn step(&mut self, step: Step) {
        match step {
            Step::Ask(when) => self.ask(when, version(self.newest)),
            Step::AskSame(when) => {
                if let Some(at_hand) = self.at_hand() {
                    self.ask(when, at_hand);
                }
            }
            Step::DictationBegins => self.dictating = true,
            Step::DictationEnds => {
                self.dictating = false;
                if let Stands::WaitsForDictation(version) = self.stands.clone() {
                    self.stands = Stands::StartedAgain(version);
                }
            }
            Step::LoadingEnds(whole) => {
                if let Stands::Loads(version, when) = self.stands.clone() {
                    match (whole, when) {
                        (false, _) => self.stands = Stands::LoadingFailed(version),
                        (true, InstallWhen::AtQuit) => self.stands = Stands::WaitsForQuit(version),
                        (true, InstallWhen::AfterDictation) => self.install_now(version),
                    }
                }
            }
            Step::NewerRelease => self.newest += 1,
        }
    }

    /// Whether the installer's state says the same.
    fn told_as(&self, load: &UpdateLoad) -> bool {
        match (&self.stands, load) {
            (Stands::Nothing, UpdateLoad::Idle | UpdateLoad::NewerThanShown { .. }) => true,
            (
                Stands::Loads(version, when),
                UpdateLoad::Loading {
                    version: told,
                    when: told_when,
                    ..
                },
            ) => version == told && when == told_when,
            (
                Stands::WaitsForDictation(version),
                UpdateLoad::WaitingForDictation {
                    version: told,
                    installed: false,
                },
            ) => version == told,
            (
                Stands::WaitsForQuit(version),
                UpdateLoad::Loaded {
                    version: told,
                    when: InstallWhen::AtQuit,
                    ..
                },
            ) => version == told,
            (Stands::LoadingFailed(version), UpdateLoad::Failed { version: told, .. }) => {
                Some(version) == told.as_ref()
            }
            (
                Stands::StartedAgain(version),
                UpdateLoad::Restarting {
                    version: told,
                    when: InstallWhen::AfterDictation,
                },
            ) => version == told,
            _ => false,
        }
    }
}

/// xorshift64*, so that a failure's seed plays the same order again.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) % sides
    }

    fn when(&mut self) -> InstallWhen {
        if self.roll(2) == 0 {
            InstallWhen::AfterDictation
        } else {
            InstallWhen::AtQuit
        }
    }

    fn step(&mut self) -> Step {
        match self.roll(10) {
            0..=2 => Step::Ask(self.when()),
            3..=4 => Step::AskSame(self.when()),
            5 => Step::DictationBegins,
            6 => Step::DictationEnds,
            7 => Step::NewerRelease,
            8 => Step::LoadingEnds(true),
            _ => Step::LoadingEnds(self.roll(3) > 0),
        }
    }
}

fn installs(calls: &[String]) -> Vec<&str> {
    calls
        .iter()
        .map(String::as_str)
        .filter(|call| call.starts_with("install") || *call == "restart")
        .collect()
}

#[test]
fn whatever_the_order_the_choice_made_last_is_what_happens() {
    for seed in 1..=400u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let run = run_with(
            Script {
                found: Ok(Some(version(11))),
                chunks: vec![(1024, Some(1024))],
                ends_process: seed % 2 == 0,
                ..Script::default()
            },
            true,
        );
        let mut expected = Expected {
            stands: Stands::Nothing,
            newest: 11,
            dictating: false,
        };
        let mut steps = Vec::new();
        for _ in 0..14 {
            let step = dice.step();
            // The app is gone once it started again.
            if matches!(expected.stands, Stands::StartedAgain(_)) {
                break;
            }
            steps.push(step);
            let at_hand = expected.at_hand();
            let loads = matches!(expected.stands, Stands::Loads(..));
            expected.step(step);
            match step {
                Step::Ask(when) => {
                    let newest = Some(version(expected.newest));
                    run.installer.begin(when, newest);
                }
                Step::AskSame(when) => {
                    if at_hand.is_some() {
                        run.installer.begin(when, at_hand);
                    }
                }
                Step::DictationBegins => run.phase(RECORDING),
                Step::DictationEnds => {
                    run.phase(DictationPhase::Idle);
                    run.installer.dictation_ended();
                }
                Step::LoadingEnds(whole) => {
                    if loads {
                        run.script.lock().unwrap().loaded = if whole {
                            Ok(())
                        } else {
                            Err(Failure::new(InstallFailure::Offline, "no connection"))
                        };
                        run.next_chunk.as_ref().unwrap().send(()).unwrap();
                    }
                }
                Step::NewerRelease => {
                    run.script.lock().unwrap().found = Ok(Some(version(expected.newest)));
                }
            }
            run.until(
                &format!("{:?} after {steps:?} (seed {seed})", expected.stands),
                |load| expected.told_as(load),
            );
            if !matches!(expected.stands, Stands::StartedAgain(_)) {
                assert_eq!(
                    installs(&run.calls()),
                    Vec::<&str>::new(),
                    "{steps:?} (seed {seed})"
                );
            }
        }
        // A Quit also installs what only waited for the dictation's end.
        let quits_with_one = matches!(
            expected.stands,
            Stands::WaitsForQuit(_) | Stands::WaitsForDictation(_)
        );
        if matches!(expected.stands, Stands::StartedAgain(_)) {
            let start = Instant::now();
            while installs(&run.calls()) != ["install restart_after=true", "restart"] {
                assert!(
                    start.elapsed() < WITHIN,
                    "{:?} after {steps:?} (seed {seed})",
                    run.calls()
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        } else {
            assert_eq!(
                run.installer.at_quit(),
                quits_with_one,
                "{steps:?} (seed {seed})"
            );
            let done = run.calls();
            let wanted: &[&str] = if quits_with_one {
                &["install restart_after=false"]
            } else {
                &[]
            };
            assert_eq!(installs(&done), wanted, "{steps:?} (seed {seed})");
        }
    }
}

/// A gate at which something happens while the installer asks whether it
/// may begin, then answers `ready`.
struct GateWith {
    ready: AtomicBool,
    held: Arc<AtomicBool>,
    meanwhile: Arc<Mutex<Option<Hook>>>,
}

impl StartsGate for GateWith {
    fn idle(&self) -> bool {
        let hook = self.meanwhile.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        self.ready.load(Ordering::SeqCst)
    }
    fn hold_if_idle(&self) -> bool {
        let idle = self.idle();
        if idle {
            self.held.store(true, Ordering::SeqCst);
        }
        idle
    }
    fn hold(&self) {
        self.held.store(true, Ordering::SeqCst);
    }
    fn release(&self) {
        self.held.store(false, Ordering::SeqCst);
    }
}

/// The next start is chosen in the very moment in which the installer looks
/// whether a dictation runs: it is kept for the Quit, told as that, and "at
/// once" still works after it.
#[test]
fn the_next_start_chosen_while_it_looks_for_a_dictation_stays_chosen() {
    for ends_process in [false, true] {
        for ready in [false, true] {
            let case = format!("ends_process {ends_process}, ready {ready}");
            let calls = Arc::new(Mutex::new(Vec::new()));
            let remembered = Arc::new(Mutex::new(Vec::new()));
            let held = Arc::new(AtomicBool::new(false));
            let meanwhile = Arc::new(Mutex::new(None::<Hook>));
            let installer = UpdateInstaller::new(
                FakePackage {
                    script: Arc::new(Mutex::new(Script {
                        ends_process,
                        ..Script::default()
                    })),
                    calls: calls.clone(),
                    saved_after: Arc::default(),
                    remembered: remembered.clone(),
                    chunk_gate: Mutex::new(None),
                },
                GateWith {
                    ready: AtomicBool::new(ready),
                    held: held.clone(),
                    meanwhile: meanwhile.clone(),
                },
                Told::default(),
            );
            let (asked, was_asked) = mpsc::channel();
            let of_hook = installer.clone();
            *meanwhile.lock().unwrap() = Some(Box::new(move || {
                of_hook.begin(InstallWhen::AtQuit, Some(SHOWN.into()));
                let _ = asked.send(());
            }));
            installer.begin(InstallWhen::AfterDictation, Some(SHOWN.into()));
            was_asked.recv_timeout(WITHIN).expect("looked at the gate");
            // Longer than the wait looks again by itself.
            std::thread::sleep(LOOK_AGAIN + Duration::from_millis(100));
            assert_eq!(
                installer.now(),
                UpdateLoad::Loaded {
                    version: SHOWN.into(),
                    when: InstallWhen::AtQuit,
                    failed_before: None,
                },
                "{case}"
            );
            assert!(!held.load(Ordering::SeqCst), "dictations go on: {case}");
            assert_eq!(
                remembered.lock().unwrap().last().cloned().flatten(),
                Some(QuitWish::new(SHOWN)),
                "{case}"
            );
            assert_eq!(
                installer.begin(InstallWhen::AfterDictation, Some(SHOWN.into())),
                Begun::Started,
                "at once after all: {case}"
            );
        }
    }
}
