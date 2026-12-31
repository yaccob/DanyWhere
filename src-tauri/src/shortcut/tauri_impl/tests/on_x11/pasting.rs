//! A dictation's text on its way into the application in front while the
//! person holds a shortcut's key, at a real X server: the paste, the shortcut
//! library, the keyboard's state and the ways a key leaves by are the app's
//! own; the clipboard and the application are played.

use std::thread::JoinHandle;

use super::*;
use danywhere_core::insertion::{InsertError, PasteOutcome};
use danywhere_core::own_keys::{After, KeyWay};
use danywhere_core::settings::testing::MemoryFile;
use danywhere_core::settings::{AppSettings, KeyboardImplementation, PasteMethod, SettingsFile};
use danywhere_core::settings_access::SettingsAccess;
use danywhere_platform::clipboard::{paste_with_values, press_keys};
use danywhere_platform::input::{self, EnigoState};
use danywhere_platform::platform_host::{ClipboardImage, Host, PendingRestore, PlatformHost};

/// Linux' factory combination to start, to hold and to end.
pub(crate) const KEYS: &str = "ctrl+alt+space";
/// What the person had on the clipboard.
const BEFORE: &str = "before";
const TEXT: &str = "Hallo";
/// Longer than a paste takes, from its first look at the keys to the
/// clipboard back in its old state.
const PASTED: Duration = Duration::from_millis(1500);

/// DanyWhere as its paste meets it.
pub(crate) struct AtX11 {
    settings: AppSettings,
    enigo: EnigoState,
    clipboard: Mutex<String>,
    way: KeyWay,
    /// The shortcuts whose keys the person may hold, once there are any.
    shortcuts: Mutex<Option<MainKeyReleases>>,
}

impl AtX11 {
    pub(crate) fn pasting_with(method: PasteMethod, way: KeyWay) -> Arc<Self> {
        let mut settings = danywhere_core::settings::get_default_settings();
        settings.keyboard_implementation = KeyboardImplementation::Tauri;
        settings.paste_method = method;
        settings.paste_delay_after_ms = 200;
        Arc::new(Self {
            settings,
            enigo: EnigoState::new().expect("an X server (DISPLAY)"),
            clipboard: Mutex::new(BEFORE.to_string()),
            way,
            shortcuts: Mutex::default(),
        })
    }

    fn with(self: Arc<Self>, change: impl FnOnce(&mut Self)) -> Arc<Self> {
        let mut one = Arc::into_inner(self).expect("nobody has it yet");
        change(&mut one);
        Arc::new(one)
    }

    fn clipboard(&self) -> String {
        self.clipboard.lock().unwrap().clone()
    }

    pub(crate) fn paste(self: &Arc<Self>, text: &str) -> Result<PasteOutcome, InsertError> {
        paste_with_values(text.to_string(), self.clone(), None, "", &|_| {})
    }

    fn pastes(
        self: &Arc<Self>,
        text: &'static str,
    ) -> JoinHandle<Result<PasteOutcome, InsertError>> {
        let host = self.clone();
        std::thread::spawn(move || host.paste(text))
    }
}

impl SettingsAccess for AtX11 {
    fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
        let stored = serde_json::to_value(&self.settings).unwrap();
        Box::new(MemoryFile::holding(stored))
    }
}

impl PlatformHost for AtX11 {
    fn run_on_main_thread(&self, task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), String> {
        task();
        Ok(())
    }
    fn enigo(&self) -> Option<&EnigoState> {
        Some(&self.enigo)
    }
    fn clipboard_read_text(&self) -> Result<String, String> {
        Ok(self.clipboard())
    }
    fn clipboard_write_text(&self, text: &str) -> Result<(), String> {
        *self.clipboard.lock().unwrap() = text.to_string();
        Ok(())
    }
    fn clipboard_read_image(&self) -> Result<ClipboardImage, String> {
        Err("no images here".into())
    }
    fn clipboard_write_image(&self, _image: &ClipboardImage) -> Result<(), String> {
        Err("no images here".into())
    }
    fn clipboard_clear(&self) -> Result<(), String> {
        self.clipboard_write_text("")
    }
    fn clipboard_is_empty(&self) -> Result<bool, String> {
        Ok(self.clipboard().is_empty())
    }
    fn clipboard_marks(&self) -> Option<Vec<String>> {
        Some(Vec::new())
    }
    fn clipboard_write_marked_text(&self, text: &str, _marks: &[String]) -> Result<(), String> {
        self.clipboard_write_text(text)
    }
    fn clipboard_change_count(&self) -> Option<i64> {
        None
    }
    fn pending_restore(&self) -> Option<&PendingRestore> {
        None
    }
    fn app_identifier(&self) -> String {
        "com.example.danywhere-test".into()
    }
    fn own_keys(&self) -> Option<OwnKeys> {
        None
    }
    fn key_ways(&self) -> Vec<KeyWay> {
        vec![self.way]
    }
    fn step_aside(&self) -> Box<dyn StepAside + '_> {
        Box::new(Shortcuts(self.shortcuts.lock().unwrap().clone()))
    }
    fn front_window(&self) -> Option<FrontWindow> {
        Some(FrontWindow::named("chat"))
    }
}

/// The shortcuts there, as the app asks them (`ShortcutsAside`); none lies on
/// a key DanyWhere sends here.
struct Shortcuts(Option<MainKeyReleases>);

impl StepAside for Shortcuts {
    fn held(&mut self, going: Going) -> bool {
        let modifier_held = danywhere_platform::own_keys_out::modifiers_held;
        let releases = self.0.as_ref();
        releases.is_some_and(|held| held_down(held, going, &on_x11(), modifier_held))
    }
    fn take_off(&mut self, _key: AppendKey) -> Result<bool, String> {
        Ok(false)
    }
    fn put_back(&mut self) {}
}

/// The person at that X server, with a shortcut on [`KEYS`] and an
/// application in front that inserts what the clipboard holds on Shift+Insert
/// and Ctrl+V.
pub(crate) struct Desk<'a> {
    app: Window1,
    host: &'a Arc<AtX11>,
    shortcut: &'a Shortcut,
    pub(crate) inserted: Vec<String>,
    /// Every other key that arrived but Ctrl and Alt, by its code and the
    /// modifiers with it.
    pub(crate) other: Vec<(u8, u16)>,
}

const SHIFT: u16 = 1;
const CONTROL: u16 = 4;

impl<'a> Desk<'a> {
    pub(crate) fn with(host: &'a Arc<AtX11>, shortcut: &'a Shortcut) -> Self {
        let app = Window1::open();
        shortcut.register();
        *host.shortcuts.lock().unwrap() = Some(shortcut.releases.clone());
        Self {
            app,
            host,
            shortcut,
            inserted: Vec::new(),
            other: Vec::new(),
        }
    }

    /// The key codes of Ctrl, Alt and Space.
    fn codes(&self) -> [u8; 3] {
        [0xffe3, 0xffe9, 0x20].map(|keysym| self.app.code_of(keysym))
    }

    pub(crate) fn holds_the_keys(&self) {
        for code in self.codes() {
            self.app.hold(code);
        }
    }

    pub(crate) fn lets_go_of_space(&self) {
        self.app.let_go(self.codes()[2]);
    }

    pub(crate) fn lets_go_of_the_modifiers(&self) {
        let [control, alt, _] = self.codes();
        self.app.let_go(alt);
        self.app.let_go(control);
    }

    /// `time` passes: the shortcut's edges and the application's keys arrive.
    pub(crate) fn passes(&mut self, time: Duration) {
        let until = Instant::now() + time;
        let (insert, v) = (self.app.code_of(0xff63), self.app.code_of(0x76));
        let [control, alt, _] = self.codes();
        while Instant::now() < until {
            self.shortcut.told_after(Duration::from_millis(5));
            while let Some(press) = self.app.next_press() {
                match (press.detail, u16::from(press.state)) {
                    (code, SHIFT) if code == insert => self.inserted.push(self.host.clipboard()),
                    (code, CONTROL) if code == v => self.inserted.push(self.host.clipboard()),
                    (code, _) if code == control || code == alt => {}
                    other => self.other.push(other),
                }
            }
        }
    }

    /// Whether `done` within ten seconds.
    pub(crate) fn passes_until(&mut self, done: impl Fn(&Self) -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            if done(self) {
                return true;
            }
            self.passes(Duration::from_millis(5));
        }
        false
    }
}

/// xdotool only where this machine has it.
fn ways() -> Vec<KeyWay> {
    let xdotool = std::process::Command::new("xdotool")
        .arg("version")
        .output();
    let mut ways = vec![KeyWay::Enigo];
    ways.extend(xdotool.is_ok().then_some(KeyWay::Xdotool));
    ways
}

/// Why a text waits: while a shortcut's key is down, X11 hands every key to
/// the shortcut's program, the paste's too, and nothing says so. A modifier
/// still held after it joins the paste's keys, which paste nothing then.
#[test]
#[ignore = "needs an X server"]
fn the_pastes_keys_reach_nobody_while_a_shortcuts_key_is_down() {
    let host = AtX11::pasting_with(PasteMethod::ShiftInsert, KeyWay::Enigo);
    let shortcut = Shortcut::on(KEYS);
    let mut desk = Desk::with(&host, &shortcut);
    let send = |desk: &mut Desk| {
        input::send_paste_shift_insert(&mut host.enigo.0.lock().unwrap(), 50).unwrap();
        input::send_paste_ctrl_v(&mut host.enigo.0.lock().unwrap(), 50).unwrap();
        desk.passes(MOMENT);
        (
            std::mem::take(&mut desk.inserted).len(),
            std::mem::take(&mut desk.other).len(),
        )
    };
    assert_eq!(send(&mut desk).0, 2, "nothing held");
    desk.other.clear();
    desk.holds_the_keys();
    assert_eq!(send(&mut desk), (0, 0), "the shortcut's keys held");
    desk.lets_go_of_the_modifiers();
    assert_eq!(send(&mut desk), (0, 0), "its main key held on");
    desk.lets_go_of_space();
    desk.holds_the_keys();
    desk.lets_go_of_space();
    desk.passes(MOMENT);
    desk.other.clear();
    assert_eq!(send(&mut desk).0, 0, "its modifiers held on");
}

/// The end key held longer than the recognition takes: the text goes in once
/// it is up, by whichever way, and the clipboard is the person's until then.
#[test]
#[ignore = "needs an X server"]
fn a_text_that_is_ready_while_the_key_is_held_goes_in_once_it_is_up() {
    for way in ways() {
        for heard_of in [true, false] {
            let host = AtX11::pasting_with(PasteMethod::ShiftInsert, way);
            let shortcut = Shortcut::on(KEYS);
            let mut desk = Desk::with(&host, &shortcut);
            desk.holds_the_keys();
            if heard_of {
                assert_eq!(shortcut.told_after(MOMENT), ["down"]);
            }
            let pasting = host.pastes(TEXT);
            desk.passes(PASTED);
            assert_eq!(desk.inserted, [""; 0], "{way:?}: still held");
            assert!(!pasting.is_finished(), "{way:?}: nobody says it is in");
            assert_eq!(host.clipboard(), BEFORE, "{way:?}");
            desk.lets_go_of_space();
            desk.passes(MOMENT);
            assert_eq!(desk.inserted, [""; 0], "{way:?}: Ctrl and Alt held on");
            desk.other.clear();
            desk.lets_go_of_the_modifiers();
            desk.passes(PASTED);
            assert_eq!(desk.inserted, [TEXT], "{way:?}, heard of: {heard_of}");
            assert_eq!(pasting.join().unwrap(), Ok(PasteOutcome::Pasted));
            assert_eq!(host.clipboard(), BEFORE, "{way:?}");
        }
    }
}

/// The key goes down between the clipboard and the paste's keys.
#[test]
#[ignore = "needs an X server"]
fn a_key_pressed_in_the_delay_before_the_paste_keeps_the_text_for_later() {
    let host = AtX11::pasting_with(PasteMethod::CtrlV, KeyWay::Enigo)
        .with(|host| host.settings.paste_delay_ms = 500);
    let shortcut = Shortcut::on(KEYS);
    let mut desk = Desk::with(&host, &shortcut);
    let pasting = host.pastes(TEXT);
    assert!(desk.passes_until(|desk| desk.host.clipboard() == TEXT));
    desk.holds_the_keys();
    desk.passes(PASTED);
    assert_eq!(desk.inserted, [""; 0]);
    assert_eq!(host.clipboard(), BEFORE, "the person's again meanwhile");
    desk.lets_go_of_space();
    desk.lets_go_of_the_modifiers();
    desk.passes(PASTED);
    assert_eq!(desk.inserted, [TEXT], "once");
    assert_eq!(pasting.join().unwrap(), Ok(PasteOutcome::Pasted));
}

/// A text typed key by key, and a key of a workflow's: neither goes out while
/// another shortcut's key is held.
#[test]
#[ignore = "needs an X server"]
fn a_typed_text_and_a_key_of_ours_wait_too() {
    let host = AtX11::pasting_with(PasteMethod::Direct, KeyWay::Enigo);
    let shortcut = Shortcut::on(KEYS);
    let mut desk = Desk::with(&host, &shortcut);
    let (h, a, enter) = (
        desk.app.code_of(0x68),
        desk.app.code_of(0x61),
        desk.app.enter,
    );
    desk.holds_the_keys();
    let typing = host.pastes("ha");
    desk.passes(PASTED);
    assert_eq!(desk.other, [], "nothing typed");
    desk.lets_go_of_the_modifiers();
    desk.lets_go_of_space();
    desk.passes(PASTED);
    assert_eq!(desk.other, [(h, 0), (a, 0)]);
    assert_eq!(typing.join().unwrap(), Ok(PasteOutcome::Pasted));

    desk.other.clear();
    desk.holds_the_keys();
    let pressing = std::thread::spawn({
        let host: Host = host.clone();
        let chat = Some(FrontWindow::named("chat"));
        move || press_keys(&host, vec![AppendKey::Enter], chat, After::Text, &|_| {})
    });
    desk.passes(PASTED);
    assert_eq!(desk.other, [], "no Enter");
    desk.lets_go_of_the_modifiers();
    desk.lets_go_of_space();
    desk.passes(PASTED);
    assert_eq!(desk.other, [(enter, 0)]);
    assert_eq!(pressing.join().unwrap(), Ok(()));
}
