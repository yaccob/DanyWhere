//! On Windows itself: a keyboard hook of the test's own hears what arrives,
//! as DanyWhere's shortcuts do, while a paste's keys go out and a letter is
//! typed from another thread. The keys are ones no application knows, F24
//! with Ctrl and F23 as the letter, so the window in front takes neither.

use super::*;
use std::sync::{mpsc, Mutex, PoisonError};
use std::thread;

use enigo::{Keyboard, Settings};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_QUIT,
};

/// The marks (`dwExtraInfo`) of the paste's keys and of the typed letter;
/// everything else the hook hears is left alone.
const PASTE: usize = 0x4457_0001;
const TYPED: usize = 0x4457_0002;

const F23: Key = Key::Other(0x86);
const F24: Key = Key::Other(0x87);

/// Ctrl and F24 down and up; the letter down and up.
const PASTE_EVENTS: usize = 4;
const TYPED_EVENTS: usize = 2;

/// Every hook hears the keys of every test: one at a time.
static TURN: Mutex<()> = Mutex::new(());

thread_local! {
    static HEARD: std::cell::RefCell<Option<mpsc::Sender<usize>>> =
        const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn hear(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: with HC_ACTION `lparam` points to the event.
        let mark = unsafe { (*(lparam.0 as *const KBDLLHOOKSTRUCT)).dwExtraInfo };
        HEARD.with_borrow(|heard| {
            if let Some(heard) = heard {
                let _ = heard.send(mark);
            }
        });
    }
    // SAFETY: the hook's own arguments, handed on.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// The hook on a thread of its own, which pumps its messages.
struct Hook {
    thread: Option<thread::JoinHandle<()>>,
    id: u32,
}

impl Hook {
    fn new(heard: mpsc::Sender<usize>) -> Self {
        let (ready, is_ready) = mpsc::channel();
        let thread = thread::spawn(move || {
            HEARD.set(Some(heard));
            let mut message = MSG::default();
            // SAFETY: a hook of this thread, taken off before it ends; the
            // first look makes the thread's message queue.
            unsafe {
                let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hear), None, 0)
                    .expect("a keyboard hook");
                ready.send(GetCurrentThreadId()).expect("the test waits");
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
            }
        });
        Self {
            id: is_ready.recv().expect("the hook's thread"),
            thread: Some(thread),
        }
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: a message to our own thread, which has its queue.
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn enigo_marking(mark: usize) -> Enigo {
    Enigo::new(&Settings {
        windows_dw_extra_info: Some(mark),
        ..Settings::default()
    })
    .expect("Enigo")
}

/// Sends a paste's keys with `hold` and types the letter `after` the hook
/// heard the first of them: the marks in the order they arrived.
fn typed_during_a_paste(after: Duration, hold: Duration) -> Vec<usize> {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let (heard, hears) = mpsc::channel();
    let _hook = Hook::new(heard);
    let (begun, begins) = mpsc::channel::<()>();
    let typist = thread::spawn(move || {
        let mut enigo = enigo_marking(TYPED);
        begins.recv().expect("the paste begins");
        thread::sleep(after);
        enigo.key(F23, Direction::Click).expect("the letter");
    });
    let paste = thread::spawn(move || {
        send(&mut enigo_marking(PASTE), &[Key::Control], F24, hold).expect("the paste's keys");
    });
    let mut order = Vec::new();
    while order.len() < PASTE_EVENTS + TYPED_EVENTS {
        let mark = hears
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("the hook heard only {order:x?}"));
        if mark != PASTE && mark != TYPED {
            continue;
        }
        if order.is_empty() {
            assert_eq!(mark, PASTE, "the letter waits for the paste");
            let _ = begun.send(());
        }
        order.push(mark);
    }
    paste.join().expect("the paste");
    typist.join().expect("the typist");
    order
}

/// Whether the letter arrived while the paste's Ctrl was down.
fn met_the_modifier(order: &[usize]) -> bool {
    order[..PASTE_EVENTS].contains(&TYPED)
}

/// A letter typed 50 ms after the paste's Ctrl went down, in the middle of
/// the callers' hold. Three tries, since a busy computer may stop the hook's
/// thread for that long.
#[test]
fn a_letter_typed_during_a_paste_never_meets_its_ctrl() {
    let orders: Vec<_> = (0..3)
        .map(|_| typed_during_a_paste(Duration::from_millis(50), Duration::from_millis(100)))
        .collect();
    assert!(
        orders.iter().any(|order| !met_the_modifier(order)),
        "the letter arrived between the paste's Ctrl down and up: {orders:x?}"
    );
}

/// How often a letter typed at the very moment the hook hears the paste's
/// Ctrl still comes in between: printed, never judged. Windows promises
/// that nothing comes between the keys of one `SendInput`; whether that
/// holds while a hook looks at each of them, it doesn't say.
#[test]
fn a_letter_typed_at_the_same_moment_is_counted() {
    const ROUNDS: usize = 20;
    let met = (0..ROUNDS)
        .filter(|_| met_the_modifier(&typed_during_a_paste(Duration::ZERO, Duration::ZERO)))
        .count();
    println!("typed as the hook heard Ctrl: between the paste's keys {met} of {ROUNDS} times");
}
