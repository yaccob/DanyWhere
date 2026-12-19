//! DanyWhere: the keys the person holds down now, read from the keyboards
//! themselves, for the core's `own_keys::Keyboards`: whether a hold the
//! person began is still held, where DanyWhere's own modifiers made the
//! shortcut backend report its release (handy-keys on Linux with dotool or
//! ydotool, the only place where such a release is held back).
//!
//! Linux reads the kernel's key state of each input device (`EVIOCGKEY`
//! on `/dev/input/event*`, which handy-keys reads already and so can be
//! opened), keeps the devices open between the reads until the core lets
//! go of them (`Kept`), and leaves out the devices DanyWhere's own keys go through
//! (dotool's, ydotoold's) and handy-keys' copies of the keyboards it grabs,
//! which repeat a keyboard's keys. A keyboard handy-keys grabbed still has
//! its state read: a grab changes where the events go, not the state.
//! macOS and Windows hold nothing back and read nothing ([`keyboards`]).

use std::sync::Arc;

use danywhere_core::own_keys::Keyboards;
#[cfg(any(test, target_os = "linux"))]
use danywhere_core::{
    key_combo::{Key, Modifiers},
    own_keys::HeldKeys,
};

/// The person's keyboards where they can be read: Linux; elsewhere `None`.
pub fn keyboards() -> Option<Arc<dyn Keyboards>> {
    #[cfg(target_os = "linux")]
    {
        Some(Arc::new(Kept::new(linux::EventNodes)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// The beginnings of the names of the input devices that carry
/// DanyWhere's own keys on Linux: dotool's ("dotool keyboard") and
/// ydotoold's ("ydotoold virtual device"). "Forward typed keys" lets them
/// pass handy-keys' sluice.
pub const OWN_KEYBOARDS: [&str; 2] = ["dotool", "ydotoold"];

/// Whether the input device named `name` carries DanyWhere's own keys or
/// repeats another keyboard's: dotool's devices ("dotool keyboard"),
/// ydotoold's ("ydotoold virtual device") and handy-keys' copies of the
/// keyboards it grabs ("handy-keys passthrough: …", `CLONE_NAME_PREFIX` in
/// its `src/platform/linux/listener.rs`).
#[cfg(any(test, target_os = "linux"))]
fn left_out(name: &str) -> bool {
    OWN_KEYBOARDS
        .iter()
        .chain(&["handy-keys passthrough: "])
        .any(|prefix| name.starts_with(prefix))
}

/// The keys `codes` (the kernel's key codes,
/// `include/uapi/linux/input-event-codes.h`) hold down, as handy-keys
/// names them (`src/platform/linux/keycode.rs` of the pinned fork); a code
/// it doesn't name is left out.
#[cfg(any(test, target_os = "linux"))]
fn held_of(codes: impl IntoIterator<Item = u16>) -> HeldKeys {
    let mut held = HeldKeys::default();
    for code in codes {
        if let Some(modifier) = modifier_of(code) {
            held.modifiers |= modifier;
        } else if let Some(key) = key_of(code) {
            if !held.keys.contains(&key) {
                held.keys.push(key);
            }
        }
    }
    held
}

#[cfg(any(test, target_os = "linux"))]
fn modifier_of(code: u16) -> Option<Modifiers> {
    Some(match code {
        42 => Modifiers::SHIFT_LEFT,
        54 => Modifiers::SHIFT_RIGHT,
        29 => Modifiers::CTRL_LEFT,
        97 => Modifiers::CTRL_RIGHT,
        56 => Modifiers::OPT_LEFT,
        100 => Modifiers::OPT_RIGHT,
        125 => Modifiers::CMD_LEFT,
        126 => Modifiers::CMD_RIGHT,
        _ => return None,
    })
}

#[cfg(any(test, target_os = "linux"))]
fn key_of(code: u16) -> Option<Key> {
    use Key::*;
    const LETTERS: [(u16, Key); 26] = [
        (30, A),
        (48, B),
        (46, C),
        (32, D),
        (18, E),
        (33, F),
        (34, G),
        (35, H),
        (23, I),
        (36, J),
        (37, K),
        (38, L),
        (50, M),
        (49, N),
        (24, O),
        (25, P),
        (16, Q),
        (19, R),
        (31, S),
        (20, T),
        (22, U),
        (47, V),
        (17, W),
        (45, X),
        (21, Y),
        (44, Z),
    ];
    if let Some((_, key)) = LETTERS.iter().find(|(letter, _)| *letter == code) {
        return Some(*key);
    }
    Some(match code {
        2 => Num1,
        3 => Num2,
        4 => Num3,
        5 => Num4,
        6 => Num5,
        7 => Num6,
        8 => Num7,
        9 => Num8,
        10 => Num9,
        11 => Num0,
        59 => F1,
        60 => F2,
        61 => F3,
        62 => F4,
        63 => F5,
        64 => F6,
        65 => F7,
        66 => F8,
        67 => F9,
        68 => F10,
        87 => F11,
        88 => F12,
        183 => F13,
        184 => F14,
        185 => F15,
        186 => F16,
        187 => F17,
        188 => F18,
        189 => F19,
        190 => F20,
        191 => F21,
        192 => F22,
        193 => F23,
        194 => F24,
        57 => Space,
        28 => Return,
        15 => Tab,
        1 => Escape,
        14 => Delete,
        111 => ForwardDelete,
        110 => Insert,
        119 => Pause,
        102 => Home,
        107 => End,
        104 => PageUp,
        109 => PageDown,
        105 => LeftArrow,
        106 => RightArrow,
        103 => UpArrow,
        108 => DownArrow,
        12 => Minus,
        13 => Equal,
        26 => LeftBracket,
        27 => RightBracket,
        43 => Backslash,
        39 => Semicolon,
        40 => Quote,
        51 => Comma,
        52 => Period,
        53 => Slash,
        41 => Grave,
        86 => Section,
        124 => JisYen,
        89 => JisUnderscore,
        82 => Keypad0,
        79 => Keypad1,
        80 => Keypad2,
        81 => Keypad3,
        75 => Keypad4,
        76 => Keypad5,
        77 => Keypad6,
        71 => Keypad7,
        72 => Keypad8,
        73 => Keypad9,
        83 => KeypadDecimal,
        55 => KeypadMultiply,
        78 => KeypadPlus,
        98 => KeypadDivide,
        96 => KeypadEnter,
        74 => KeypadMinus,
        117 => KeypadEquals,
        121 | 95 => KeypadComma,
        58 => CapsLock,
        70 => ScrollLock,
        69 => NumLock,
        99 => PrintScreen,
        127 => ContextMenu,
        0x110 => MouseLeft,
        0x111 => MouseRight,
        0x112 => MouseMiddle,
        0x113 => MouseX1,
        0x114 => MouseX2,
        _ => return None,
    })
}

/// The input devices as [`Kept`] reads them: which there are, opening
/// one, its name and the key codes it holds down.
#[cfg(any(test, target_os = "linux"))]
trait DeviceDir: Send + Sync {
    type Device: Send;
    /// The device nodes there are now; `None` where they can't be listed.
    fn list(&self) -> Option<Vec<std::path::PathBuf>>;
    fn open(&self, path: &std::path::Path) -> Option<Self::Device>;
    fn name(&self, device: &Self::Device) -> Option<String>;
    /// The key codes `device` holds down; `None` where it can't be read
    /// (gone, say).
    fn keys_down(&self, device: &Self::Device) -> Option<Vec<u16>>;
}

/// The keyboards of a [`DeviceDir`], read for the core's `Keyboards`.
/// The devices stay open between the reads, which come every 20 ms while
/// a release waits for the person to let go (`own_keys::held_back`), until
/// the ledger lets go of them ([`Keyboards::let_go`]): each look reads the
/// device nodes' names and the key state of those open, and opens only a
/// node that came. A node that went is closed, and so is one that can't be
/// read any more; DanyWhere's own devices and handy-keys' copies are
/// closed once their name is read, and remembered as left out.
#[cfg(any(test, target_os = "linux"))]
struct Kept<D: DeviceDir> {
    dir: D,
    /// The nodes looked at so far: open, or `None` where left out.
    open: std::sync::Mutex<std::collections::BTreeMap<std::path::PathBuf, Option<D::Device>>>,
}

#[cfg(any(test, target_os = "linux"))]
impl<D: DeviceDir> Kept<D> {
    fn new(dir: D) -> Self {
        Self {
            dir,
            open: std::sync::Mutex::default(),
        }
    }
}

#[cfg(any(test, target_os = "linux"))]
impl<D: DeviceDir> Keyboards for Kept<D> {
    /// `None` where no device could be read: no right to open them, or
    /// none there.
    fn held(&self) -> Option<HeldKeys> {
        let nodes = self.dir.list()?;
        let mut open = self
            .open
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        open.retain(|node, _| nodes.contains(node));
        for node in &nodes {
            if open.contains_key(node) {
                continue;
            }
            // One that can't be opened is tried again at the next look.
            let Some(device) = self.dir.open(node) else {
                continue;
            };
            let kept = !self.dir.name(&device).is_some_and(|name| left_out(&name));
            open.insert(node.clone(), kept.then_some(device));
        }
        let mut codes = Vec::new();
        let mut read_any = false;
        let mut unreadable = Vec::new();
        for (node, device) in open.iter() {
            let Some(device) = device else {
                continue;
            };
            match self.dir.keys_down(device) {
                Some(down) => {
                    read_any = true;
                    codes.extend(down);
                }
                None => unreadable.push(node.clone()),
            }
        }
        for node in unreadable {
            open.remove(&node);
        }
        read_any.then(|| held_of(codes))
    }

    fn let_go(&self) {
        self.open
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::os::fd::AsRawFd;
    use std::path::{Path, PathBuf};

    use super::DeviceDir;

    /// The highest key code (`KEY_MAX`).
    const KEY_MAX: usize = 0x2ff;

    /// `_IOC(_IOC_READ, 'E', nr, len)` of linux/input.h.
    const fn evioc_read(nr: u64, len: usize) -> u64 {
        (2 << 30) | ((len as u64) << 16) | ((b'E' as u64) << 8) | nr
    }

    /// The input devices under `/dev/input`.
    pub(super) struct EventNodes;

    impl DeviceDir for EventNodes {
        type Device = File;

        fn list(&self) -> Option<Vec<PathBuf>> {
            let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/input")
                .ok()?
                .flatten()
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.starts_with("event"))
                })
                .map(|entry| entry.path())
                .collect();
            nodes.sort();
            Some(nodes)
        }

        fn open(&self, path: &Path) -> Option<File> {
            File::open(path).ok()
        }

        fn name(&self, device: &File) -> Option<String> {
            name_of(device)
        }

        fn keys_down(&self, device: &File) -> Option<Vec<u16>> {
            keys_down(device)
        }
    }

    /// The device's name (`EVIOCGNAME`).
    fn name_of(device: &File) -> Option<String> {
        let mut name = [0u8; 256];
        // SAFETY: EVIOCGNAME writes at most `name.len()` bytes into `name`.
        let length = unsafe {
            libc::ioctl(
                device.as_raw_fd(),
                evioc_read(0x06, name.len()) as _,
                name.as_mut_ptr(),
            )
        };
        if length < 0 {
            return None;
        }
        let end = name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(name.len());
        Some(String::from_utf8_lossy(&name[..end]).into_owned())
    }

    /// The key codes the device holds down (`EVIOCGKEY`).
    fn keys_down(device: &File) -> Option<Vec<u16>> {
        let mut bits = [0u8; KEY_MAX / 8 + 1];
        // SAFETY: EVIOCGKEY writes at most `bits.len()` bytes into `bits`.
        let result = unsafe {
            libc::ioctl(
                device.as_raw_fd(),
                evioc_read(0x18, bits.len()) as _,
                bits.as_mut_ptr(),
            )
        };
        if result < 0 {
            return None;
        }
        Some(
            (0..=KEY_MAX)
                .filter(|code| bits[code / 8] & (1 << (code % 8)) != 0)
                .map(|code| code as u16)
                .collect(),
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_ioctl_numbers_are_the_kernels() {
            // EVIOCGNAME(256) and EVIOCGKEY(96) as linux/input.h builds them.
            assert_eq!(evioc_read(0x06, 256), 0x8100_4506);
            assert_eq!(evioc_read(0x18, KEY_MAX / 8 + 1), 0x8060_4518);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    #[test]
    fn our_own_devices_and_handy_keys_copies_are_left_out() {
        assert!(left_out("dotool keyboard"));
        assert!(left_out("ydotoold virtual device"));
        assert!(left_out(
            "handy-keys passthrough: AT Translated Set 2 keyboard"
        ));
        assert!(!left_out("AT Translated Set 2 keyboard"));
        assert!(!left_out("keyd virtual keyboard"));
        assert!(!left_out("Logitech USB Receiver"));
    }

    #[test]
    fn the_codes_held_are_named_as_handy_keys_names_them() {
        let held = held_of([29, 57, 54, 0x2ff]);
        assert_eq!(
            held.modifiers,
            Modifiers::CTRL_LEFT | Modifiers::SHIFT_RIGHT
        );
        assert_eq!(held.keys, [Key::Space]);
        assert!(held.hold(&"ctrl+shift+space".parse().unwrap()));
        // An extra Shift holds nothing up: only the combination's own keys
        // have to be down.
        assert!(held.hold(&"ctrl+space".parse().unwrap()));
        assert!(!held.hold(&"ctrl+alt+space".parse().unwrap()));

        let held = held_of([97, 183]);
        assert!(held.hold(&"ctrl+f13".parse().unwrap()));
        assert!(held.hold(&"ctrl_right".parse().unwrap()));
        assert!(!held.hold(&"ctrl_left+f13".parse().unwrap()));
        assert_eq!(held_of([]), HeldKeys::default());
    }

    /// A device node: its path, its name and the codes it holds.
    type Node = (String, String, Option<Vec<u16>>);

    /// Devices that count how often they are opened and how many are open.
    #[derive(Clone, Default)]
    struct Devices {
        /// Each node with its name and the codes it holds; `None` codes:
        /// it can't be read.
        nodes: Arc<Mutex<Vec<Node>>>,
        opened: Arc<AtomicUsize>,
        open_now: Arc<AtomicUsize>,
    }

    struct Device {
        node: String,
        open_now: Arc<AtomicUsize>,
    }

    impl Drop for Device {
        fn drop(&mut self) {
            self.open_now.fetch_sub(1, Ordering::SeqCst);
        }
    }

    impl Devices {
        fn add(&self, node: &str, name: &str, codes: Option<Vec<u16>>) {
            let mut nodes = self.nodes.lock().unwrap();
            nodes.retain(|(n, _, _)| n != node);
            nodes.push((node.into(), name.into(), codes));
        }
        fn remove(&self, node: &str) {
            self.nodes.lock().unwrap().retain(|(n, _, _)| n != node);
        }
        fn entry(&self, node: &str) -> Option<Node> {
            self.nodes
                .lock()
                .unwrap()
                .iter()
                .find(|(n, _, _)| n == node)
                .cloned()
        }
    }

    impl DeviceDir for Devices {
        type Device = Device;
        fn list(&self) -> Option<Vec<PathBuf>> {
            Some(
                self.nodes
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|(node, _, _)| PathBuf::from(node))
                    .collect(),
            )
        }
        fn open(&self, path: &Path) -> Option<Device> {
            let node = path.to_str()?.to_string();
            self.entry(&node)?;
            self.opened.fetch_add(1, Ordering::SeqCst);
            self.open_now.fetch_add(1, Ordering::SeqCst);
            Some(Device {
                node,
                open_now: self.open_now.clone(),
            })
        }
        fn name(&self, device: &Device) -> Option<String> {
            self.entry(&device.node).map(|(_, name, _)| name)
        }
        fn keys_down(&self, device: &Device) -> Option<Vec<u16>> {
            self.entry(&device.node).and_then(|(_, _, codes)| codes)
        }
    }

    /// A hold the person keeps for seconds is looked at every 20 ms: each
    /// device is opened once for all those looks, not at each, and a
    /// device that went or came is followed. Measured: 3 devices over 50
    /// looks (a second of holding) open 3 times here, 150 times when every
    /// look opened every device.
    #[test]
    fn the_devices_stay_open_while_looked_at_and_close_when_let_go_of() {
        let devices = Devices::default();
        devices.add(
            "/dev/input/event0",
            "AT Translated Set 2 keyboard",
            Some(vec![29]),
        );
        devices.add("/dev/input/event1", "dotool keyboard", Some(vec![42]));
        devices.add("/dev/input/event2", "Logitech USB Receiver", Some(vec![57]));
        let kept = Kept::new(devices.clone());
        for _ in 0..50 {
            let held = kept.held().unwrap();
            assert_eq!(
                held.modifiers,
                Modifiers::CTRL_LEFT,
                "dotool's Shift left out"
            );
            assert_eq!(held.keys, [Key::Space]);
        }
        assert_eq!(devices.opened.load(Ordering::SeqCst), 3, "each opened once");
        assert_eq!(
            devices.open_now.load(Ordering::SeqCst),
            2,
            "dotool's closed once its name was read"
        );

        // The keyboard holding Ctrl is unplugged, a new one comes.
        devices.remove("/dev/input/event0");
        devices.add("/dev/input/event3", "keyd virtual keyboard", Some(vec![97]));
        let held = kept.held().unwrap();
        assert_eq!(held.modifiers, Modifiers::CTRL_RIGHT);
        assert_eq!(devices.opened.load(Ordering::SeqCst), 4, "only the new one");
        assert_eq!(
            devices.open_now.load(Ordering::SeqCst),
            2,
            "the gone one closed"
        );

        // A device that can't be read any more is closed, and opened again
        // at the next look where it is still there.
        devices.add("/dev/input/event2", "Logitech USB Receiver", None);
        kept.held().unwrap();
        assert_eq!(devices.open_now.load(Ordering::SeqCst), 1);

        kept.let_go();
        assert_eq!(devices.open_now.load(Ordering::SeqCst), 0, "all closed");
        let opened = devices.opened.load(Ordering::SeqCst);
        kept.held().unwrap();
        assert_eq!(devices.open_now.load(Ordering::SeqCst), 1, "opened anew");
        assert_eq!(devices.opened.load(Ordering::SeqCst), opened + 3);
    }

    #[test]
    fn nothing_readable_is_none() {
        let devices = Devices::default();
        let kept = Kept::new(devices.clone());
        assert_eq!(kept.held(), None);
        devices.add("/dev/input/event0", "Logitech USB Receiver", None);
        assert_eq!(kept.held(), None);
        devices.add("/dev/input/event1", "dotool keyboard", Some(vec![29]));
        assert_eq!(kept.held(), None, "our own device alone");
    }

    #[test]
    fn every_letter_and_digit_has_its_key() {
        for code in (16..=25).chain(30..=38).chain(44..=50).chain(2..=11) {
            assert!(key_of(code).is_some(), "{code}");
        }
        assert_eq!(key_of(30), Some(Key::A));
        assert_eq!(key_of(11), Some(Key::Num0));
        assert_eq!(key_of(28), Some(Key::Return));
        assert_eq!(key_of(14), Some(Key::Delete));
    }
}
