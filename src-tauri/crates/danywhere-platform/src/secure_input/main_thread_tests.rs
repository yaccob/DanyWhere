use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::imp::{self, SecureInputState};
use super::*;
use crate::platform_host::testing::FakeHost;
use danywhere_core::settings::{get_default_settings, SettingsFile};
use danywhere_core::settings_access::SettingsAccess;

type Task = Box<dyn FnOnce() + Send>;

/// The app whose Carbon registrations run on the main thread, as Tauri's
/// plugin runs them: the caller waits until the main thread did it.
struct OnMain {
    settings: FakeHost,
    main: Mutex<Sender<Task>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl SettingsAccess for OnMain {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        self.settings.settings_file()
    }
}

impl SecureInputHost for OnMain {
    fn shortcuts_initialized(&self) -> bool {
        true
    }
    fn shadows(&self, _recording: bool) -> Vec<ShortcutBinding> {
        vec![ShortcutBinding {
            id: "start_key:front".to_string(),
            name: String::new(),
            description: String::new(),
            default_binding: "ctrl+space".to_string(),
            current_binding: "ctrl+space".to_string(),
        }]
    }
    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        let (done, wait) = mpsc::channel();
        let calls = self.calls.clone();
        let call = format!("+{}", binding.id);
        self.main
            .lock()
            .unwrap()
            .send(Box::new(move || {
                calls.lock().unwrap().push(call);
                let _ = done.send(());
            }))
            .unwrap();
        // The plugin waits without a limit.
        wait.recv()
            .map_err(|_| "the main thread is gone".to_string())
    }
    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("-{}", binding.id));
        Ok(())
    }
    fn publish(&self, _status: SecureInputStatus, _recording: bool) {}
    fn refresh_tray(&self) {}
}

fn held() -> (
    Arc<SecureInputState>,
    Receiver<Task>,
    Arc<Mutex<Vec<String>>>,
) {
    let mut settings = get_default_settings();
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    let (main, tasks) = mpsc::channel();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::new(SecureInputState::new(Box::new(OnMain {
        settings: FakeHost::with_settings(&settings),
        main: Mutex::new(main),
        calls: calls.clone(),
    })));
    state.hold_for_test();
    (state, tasks, calls)
}

#[test]
fn the_main_thread_never_waits_for_a_reconciliation_that_waits_for_it() {
    let (state, tasks, calls) = held();
    // The monitor's thread: Secure Input held long enough, the fallback
    // registers, and the plugin waits for the main thread.
    let monitor = {
        let state = state.clone();
        std::thread::spawn(move || imp::reconcile_fallback(&state))
    };
    // The main thread, played by a thread of the test's: busy until the
    // registration is asked of it, then a shortcut changed in the
    // settings asks for a reconciliation of its own.
    let (asked, answered) = mpsc::channel();
    let main = {
        let state = state.clone();
        std::thread::spawn(move || {
            let first = tasks
                .recv_timeout(Duration::from_secs(3))
                .expect("the registration reaches the main thread");
            imp::reconcile_fallback(&state);
            let _ = asked.send(());
            first();
            // Serves the plugin until nobody asks any more.
            while let Ok(task) = tasks.recv_timeout(Duration::from_millis(500)) {
                task();
            }
        })
    };
    assert!(
        answered.recv_timeout(Duration::from_secs(3)).is_ok(),
        "the main thread waited for the fallback's lock"
    );
    monitor.join().unwrap();
    main.join().unwrap();
    // The shadow is registered once: the second ask found it in place.
    assert_eq!(*calls.lock().unwrap(), ["+start_key:front"]);
    assert_eq!(imp::status(&state).covered_bindings, ["start_key:front"]);
}

#[test]
fn an_ask_while_another_reconciles_is_run_by_that_one() {
    let (state, tasks, calls) = held();
    let monitor = {
        let state = state.clone();
        std::thread::spawn(move || imp::reconcile_fallback(&state))
    };
    let first = tasks
        .recv_timeout(Duration::from_secs(3))
        .expect("the registration reaches the main thread");
    // Meanwhile the recording ends: nothing is wanted any more.
    state.release_for_test();
    let (asked, answered) = mpsc::channel();
    {
        let state = state.clone();
        std::thread::spawn(move || {
            imp::reconcile_fallback(&state);
            let _ = asked.send(());
        });
    }
    assert!(
        answered.recv_timeout(Duration::from_secs(3)).is_ok(),
        "the ask waited for the reconciliation under way"
    );
    first();
    monitor.join().unwrap();
    // The holder ran the ask: the shadow it registered is gone again.
    assert_eq!(
        *calls.lock().unwrap(),
        ["+start_key:front", "-start_key:front"]
    );
    assert!(!imp::holds_hot_keys(&state));
}
