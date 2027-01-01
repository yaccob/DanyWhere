//! The shortcuts' thread against the main thread, which Tauri's plugin
//! waits for at each registration: the main thread is played by a thread of
//! the test's that runs what is handed to it, and the plugin by a backend
//! that hands it each registration and waits for it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Duration;

use super::ShortcutWork;
use crate::shortcut::backend::ShortcutBackend;
use crate::shortcut::profile_sync::{self, Following, Registered, Target};
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};

type Task = Box<dyn FnOnce() + Send>;

/// How long a test waits for a thread that should go on.
const PATIENCE: Duration = Duration::from_secs(3);

fn binding(id: &str, keys: &str) -> ShortcutBinding {
    ShortcutBinding {
        id: id.to_string(),
        name: String::new(),
        description: String::new(),
        default_binding: keys.to_string(),
        current_binding: keys.to_string(),
    }
}

fn set(bindings: &[(&str, &str)]) -> Registered {
    bindings
        .iter()
        .map(|(id, keys)| (id.to_string(), binding(id, keys)))
        .collect::<BTreeMap<_, _>>()
}

fn target(bindings: &[(&str, &str)]) -> Target {
    Target {
        how: Default::default(),
        wanted: set(bindings),
        frozen: Vec::new(),
        held: Vec::new(),
        label: "the active profile".to_string(),
    }
}

/// The plugin: each registration runs on the main thread, and the caller
/// waits for it without a limit, as `run_main_thread!` does; on the main
/// thread itself at once.
struct OnMain {
    main: ThreadId,
    tasks: Mutex<Sender<Task>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl OnMain {
    fn on_main(&self, call: String) -> Result<(), String> {
        let calls = self.calls.clone();
        if std::thread::current().id() == self.main {
            calls.lock().unwrap().push(call);
            return Ok(());
        }
        let (done, wait) = mpsc::channel();
        self.tasks
            .lock()
            .unwrap()
            .send(Box::new(move || {
                calls.lock().unwrap().push(call);
                let _ = done.send(());
            }))
            .map_err(|_| "the main thread is gone".to_string())?;
        wait.recv()
            .map_err(|_| "the main thread is gone".to_string())
    }
}

impl ShortcutBackend for OnMain {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::Tauri
    }
    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.on_main(format!("register {}", binding.id))
    }
    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.on_main(format!("unregister {}", binding.id))
    }
}

/// The played main thread serves `tasks` until the test says it is `done`,
/// however long the work takes under load.
fn serve_until(tasks: &Receiver<Task>, done: &AtomicBool) {
    loop {
        match tasks.recv_timeout(Duration::from_millis(20)) {
            Ok(task) => task(),
            Err(mpsc::RecvTimeoutError::Timeout) if !done.load(Ordering::SeqCst) => {}
            Err(_) => return,
        }
    }
}

/// The app's table, its thread, the plugin and the main thread's queue.
struct Setup {
    work: Arc<ShortcutWork>,
    following: &'static Mutex<Following>,
    plugin: Arc<OnMain>,
    tasks: Receiver<Task>,
    calls: Arc<Mutex<Vec<String>>>,
}

/// `main` plays the main thread.
fn setup(main: ThreadId) -> Setup {
    let work = Arc::new(ShortcutWork::start("test-shortcuts").unwrap());
    work.never_waits(main);
    let (sender, tasks) = mpsc::channel();
    let calls = Arc::new(Mutex::new(Vec::new()));
    Setup {
        work,
        following: Box::leak(Box::new(Mutex::new(Following::new()))),
        plugin: Arc::new(OnMain {
            main,
            tasks: Mutex::new(sender),
            calls: calls.clone(),
        }),
        tasks,
        calls,
    }
}

/// A pass that follows the profile that wants `wanted` (`profile_sync`'s
/// own [`profile_sync::in_order`] and [`Following::sync`]).
fn follow(
    work: &ShortcutWork,
    following: &'static Mutex<Following>,
    plugin: Arc<OnMain>,
    wanted: &'static [(&'static str, &'static str)],
) {
    profile_sync::in_order(work, following, "follow the profile", move |following| {
        following
            .lock()
            .unwrap()
            .sync(plugin.as_ref(), || target(wanted));
    });
}

const PROFILE_A: &[(&str, &str)] = &[("transcribe", "ctrl+space")];
const PROFILE_B: &[(&str, &str)] = &[("transcribe", "ctrl+alt+space")];

/// A recording begins on a worker, whose pass registers through the plugin
/// and so waits for the main thread; the main thread, busy until then,
/// chooses a profile in the tray, whose pass wants the same table. Before
/// the shortcuts had a thread of their own, the main thread waited for the
/// worker's lock, the worker for the main thread.
#[test]
fn a_profile_chosen_on_the_main_thread_never_waits_for_a_pass_that_waits_for_it() {
    let (main_id, main_id_known) = mpsc::channel();
    let (handed, handed_over) = mpsc::channel::<Setup>();
    let (chosen, chosen_seen) = mpsc::channel();
    let done = Arc::new(AtomicBool::new(false));
    let main_done = done.clone();
    let main = std::thread::spawn(move || {
        main_id.send(std::thread::current().id()).unwrap();
        let setup = handed_over.recv().unwrap();
        // Busy until the worker's registration is asked of it.
        let first = setup
            .tasks
            .recv_timeout(PATIENCE)
            .expect("the worker registers");
        // The tray: another profile.
        follow(
            &setup.work,
            setup.following,
            setup.plugin.clone(),
            PROFILE_B,
        );
        let _ = chosen.send(());
        first();
        serve_until(&setup.tasks, &main_done);
    });
    let setup = setup(main_id_known.recv().unwrap());
    let (work, following, calls) = (setup.work.clone(), setup.following, setup.calls.clone());
    // A recording begins: the worker's pass.
    {
        let (work, plugin) = (work.clone(), setup.plugin.clone());
        std::thread::spawn(move || follow(&work, following, plugin, PROFILE_A));
    }
    handed.send(setup).ok().unwrap();

    assert!(
        chosen_seen.recv_timeout(PATIENCE).is_ok(),
        "the main thread waited for the shortcuts' table"
    );
    // A press right after: what is registered is the new profile's, the
    // passes in the order they were asked for.
    assert_eq!(work.ask("look", PATIENCE, || ()), Some(()));
    done.store(true, Ordering::SeqCst);
    main.join().unwrap();
    assert_eq!(
        *calls.lock().unwrap(),
        [
            "register transcribe",
            "unregister transcribe",
            "register transcribe"
        ]
    );
    let registered: Vec<String> = following
        .lock()
        .unwrap()
        .take_all()
        .into_iter()
        .map(|binding| binding.current_binding)
        .collect();
    assert_eq!(registered, ["ctrl+alt+space"]);
}

/// The main thread never waits for the shortcuts' thread, even where it
/// asks for an answer: the work runs all the same.
#[test]
fn the_main_thread_gets_no_answer_and_the_work_runs_all_the_same() {
    let work = ShortcutWork::start("test-shortcuts").unwrap();
    work.never_waits(std::thread::current().id());
    let (ran, ran_seen) = mpsc::channel();
    assert_eq!(
        work.ask("a job", PATIENCE, move || {
            let _ = ran.send(());
            1
        }),
        None
    );
    assert!(ran_seen.recv_timeout(PATIENCE).is_ok());
}

/// A thread that waits for an answer gives up after its limit and says so;
/// the work asked for after it still runs in its turn.
#[test]
fn a_wait_ends_with_its_limit_and_the_queue_keeps_its_order() {
    let work = Arc::new(ShortcutWork::start("test-shortcuts").unwrap());
    let (release, released) = mpsc::channel::<()>();
    let order = Arc::new(Mutex::new(Vec::new()));
    {
        let order = order.clone();
        work.send("a slow job", move || {
            let _ = released.recv_timeout(PATIENCE);
            order.lock().unwrap().push("slow");
        });
    }
    let asked = {
        let order = order.clone();
        work.ask("a quick job", Duration::from_millis(100), move || {
            order.lock().unwrap().push("quick");
        })
    };
    assert_eq!(asked, None, "gave up after 100 ms");
    release.send(()).unwrap();
    assert_eq!(work.ask("look", PATIENCE, || ()), Some(()));
    assert_eq!(*order.lock().unwrap(), ["slow", "quick"]);
}

/// Work asked for from the thread itself runs at once, before what was
/// asked for after the job that asks.
#[test]
fn work_asked_for_on_the_thread_itself_runs_at_once() {
    let work = Arc::new(ShortcutWork::start("test-shortcuts").unwrap());
    let order = Arc::new(Mutex::new(Vec::new()));
    {
        let inner = work.clone();
        let order = order.clone();
        work.send("outer", move || {
            let o = order.clone();
            inner.send("inner", move || o.lock().unwrap().push("inner"));
            assert_eq!(inner.ask("answer", PATIENCE, || 7), Some(7));
            order.lock().unwrap().push("outer");
        });
    }
    assert_eq!(work.ask("look", PATIENCE, || ()), Some(()));
    assert_eq!(*order.lock().unwrap(), ["inner", "outer"]);
}

/// Against a real X server: the passes register through global-hotkey as
/// Tauri's plugin does, each on the main thread; a press right after the
/// main thread chose another profile does what the new profile says. Run
/// with an X server (BUILD.md, "The tests that need a display"):
/// `xvfb-run -a cargo test -p danywhere --lib shortcut::work::tests::on_x11 -- --include-ignored --test-threads=1`.
#[cfg(target_os = "linux")]
mod on_x11 {
    use super::*;
    use crate::shortcut::tauri_impl::tests::on_x11::Window1;
    use global_hotkey::hotkey::{Code, HotKey};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

    fn hot_key(keys: &str) -> HotKey {
        match keys {
            "enter" => HotKey::new(None, Code::Enter),
            "f6" => HotKey::new(None, Code::F6),
            other => panic!("no hot key for {other}"),
        }
    }

    /// The plugin: global-hotkey's registrations, each run on the main
    /// thread, which the caller waits for.
    struct Plugin {
        main: ThreadId,
        tasks: Mutex<Sender<Task>>,
        manager: Arc<GlobalHotKeyManager>,
    }

    impl Plugin {
        fn on_main(
            &self,
            call: impl FnOnce(&GlobalHotKeyManager) -> Result<(), String> + Send + 'static,
        ) -> Result<(), String> {
            if std::thread::current().id() == self.main {
                return call(&self.manager);
            }
            let manager = self.manager.clone();
            let (done, wait) = mpsc::channel();
            self.tasks
                .lock()
                .unwrap()
                .send(Box::new(move || {
                    let _ = done.send(call(&manager));
                }))
                .map_err(|_| "the main thread is gone".to_string())?;
            wait.recv()
                .map_err(|_| "the main thread is gone".to_string())?
        }
    }

    impl ShortcutBackend for Plugin {
        fn implementation(&self) -> KeyboardImplementation {
            KeyboardImplementation::Tauri
        }
        fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
            let key = hot_key(&binding.current_binding);
            self.on_main(move |manager| manager.register(key).map_err(|e| e.to_string()))
        }
        fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
            let key = hot_key(&binding.current_binding);
            self.on_main(move |manager| manager.unregister(key).map_err(|e| e.to_string()))
        }
        fn let_go(&self, last: &ShortcutBinding) {
            let key = hot_key(&last.current_binding);
            let _ = self.on_main(move |manager| {
                crate::shortcut::tauri_impl::let_go(|| manager.unregister(key));
                Ok(())
            });
        }
    }

    /// The id of the shortcut that heard a press within `time`.
    fn shortcut_heard(time: Duration) -> Option<u32> {
        let heard = loop {
            match GlobalHotKeyEvent::receiver().recv_timeout(time) {
                Ok(event) if event.state == HotKeyState::Pressed => break Some(event.id),
                Ok(_) => {}
                Err(_) => break None,
            }
        };
        while GlobalHotKeyEvent::receiver().try_recv().is_ok() {}
        heard
    }

    const ENTER: &[(&str, &str)] = &[("transcribe", "enter")];
    const F6: &[(&str, &str)] = &[("transcribe", "f6")];

    #[test]
    #[ignore = "needs an X server"]
    fn a_press_right_after_a_profile_chosen_on_the_main_thread_is_the_new_profiles() {
        let window = Window1::open();
        let f6 = window.code_of(0xffc3);
        let manager = Arc::new(GlobalHotKeyManager::new().unwrap());
        let (main_id, main_id_known) = mpsc::channel();
        let (handed, handed_over) = mpsc::channel::<(
            Arc<ShortcutWork>,
            &'static Mutex<Following>,
            Arc<Plugin>,
            Receiver<Task>,
        )>();
        let (chosen, chosen_seen) = mpsc::channel();
        let done = Arc::new(AtomicBool::new(false));
        let main_done = done.clone();
        let main = std::thread::spawn(move || {
            main_id.send(std::thread::current().id()).unwrap();
            let (work, following, plugin, tasks) = handed_over.recv().unwrap();
            let first = tasks.recv_timeout(PATIENCE).expect("the worker registers");
            follow_through(&work, following, plugin, F6);
            let _ = chosen.send(());
            first();
            super::serve_until(&tasks, &main_done);
        });
        let main_id = main_id_known.recv().unwrap();
        let work = Arc::new(ShortcutWork::start("test-shortcuts").unwrap());
        work.never_waits(main_id);
        let following: &'static Mutex<Following> =
            Box::leak(Box::new(Mutex::new(Following::new())));
        let (sender, tasks) = mpsc::channel();
        let plugin = Arc::new(Plugin {
            main: main_id,
            tasks: Mutex::new(sender),
            manager,
        });
        {
            let (work, plugin) = (work.clone(), plugin.clone());
            std::thread::spawn(move || follow_through(&work, following, plugin, ENTER));
        }
        handed
            .send((work.clone(), following, plugin, tasks))
            .ok()
            .unwrap();

        assert!(
            chosen_seen.recv_timeout(PATIENCE).is_ok(),
            "the main thread waited for the shortcuts' table"
        );
        assert_eq!(work.ask("look", PATIENCE, || ()), Some(()));
        window.press(f6);
        assert_eq!(
            shortcut_heard(Duration::from_secs(2)),
            Some(hot_key("f6").id()),
            "the new profile's shortcut hears its key"
        );
        window.press(window.enter);
        assert!(
            window.heard_enter(Duration::from_millis(500)),
            "the old profile's key reaches the window"
        );
        assert_eq!(shortcut_heard(Duration::from_millis(200)), None);
        done.store(true, Ordering::SeqCst);
        main.join().unwrap();
    }

    fn follow_through(
        work: &ShortcutWork,
        following: &'static Mutex<Following>,
        plugin: Arc<Plugin>,
        wanted: &'static [(&'static str, &'static str)],
    ) {
        profile_sync::in_order(work, following, "follow the profile", move |following| {
            following
                .lock()
                .unwrap()
                .sync(plugin.as_ref(), || target(wanted));
        });
    }
}

/// A changed shortcut whose registration the shortcuts' thread answers
/// only after the caller stopped waiting: the check and the putting back
/// run on that thread all the same, so a refused key doesn't stay in the
/// settings behind a window that was told nothing.
#[test]
fn a_change_answered_late_is_still_put_back_where_it_failed() {
    let work = ShortcutWork::start("test-shortcuts").unwrap();
    let following: &'static Mutex<Following> = Box::leak(Box::new(Mutex::new(Following::new())));
    // The thread is busy with what was asked before.
    let (open, gate) = mpsc::channel::<()>();
    work.send("busy", move || {
        let _ = gate.recv_timeout(PATIENCE);
    });
    let put_back = Arc::new(Mutex::new(None::<String>));
    let outcome = {
        let put_back = put_back.clone();
        profile_sync::changed_in_order(
            &work,
            following,
            Duration::from_millis(100),
            "transcribe".to_string(),
            |_| vec![("transcribe".to_string(), "taken".to_string())],
            move |_, e| *put_back.lock().unwrap() = Some(e.to_string()),
        )
    };
    assert_eq!(outcome, profile_sync::ChangeOutcome::NotKnownYet);
    open.send(()).unwrap();
    assert_eq!(work.ask("look", PATIENCE, || ()), Some(()));
    assert_eq!(put_back.lock().unwrap().as_deref(), Some("taken"));
}

/// Answered in time, a change says what became of it.
#[test]
fn a_change_answered_in_time_says_its_outcome() {
    let work = ShortcutWork::start("test-shortcuts").unwrap();
    let following: &'static Mutex<Following> = Box::leak(Box::new(Mutex::new(Following::new())));
    let refused = profile_sync::changed_in_order(
        &work,
        following,
        PATIENCE,
        "transcribe".to_string(),
        |_| vec![("transcribe".to_string(), "taken".to_string())],
        |_, _| {},
    );
    assert_eq!(
        refused,
        profile_sync::ChangeOutcome::Failed("taken".to_string())
    );
    let other_failed = profile_sync::changed_in_order(
        &work,
        following,
        PATIENCE,
        "transcribe".to_string(),
        |_| vec![("cancel".to_string(), "taken".to_string())],
        |_, _| panic!("nothing to put back"),
    );
    assert_eq!(other_failed, profile_sync::ChangeOutcome::Registered);
}
