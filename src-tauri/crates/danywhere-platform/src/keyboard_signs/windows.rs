//! Windows' side of [`super`]: what a layout's keys say, from the questions
//! Windows answers about it, and the thread that notices another layout.

use danywhere_core::key_combo::key_labels::{KeySign, Layout};
use danywhere_core::key_combo::pressed_keys::x_key_code;

use super::PC_PLACES;

/// What Windows answers about one layout.
trait Answers {
    /// The virtual key at a scan code (`MAPVK_VSC_TO_VK_EX`); 0 for none.
    fn virtual_key(&self, scan_code: u32) -> u32;
    /// What a virtual key says without Shift (`MAPVK_VK_TO_CHAR`), 0 for
    /// nothing; the top bit marks a dead key. For the letters' virtual keys
    /// it is always the capital, on a Russian layout too.
    fn says(&self, virtual_key: u32) -> u32;
    /// The virtual key that types a character, with the modifiers it needs in
    /// the high byte, Shift being 1 (`VkKeyScanEx`); negative for none.
    fn typed_by(&self, character: u16) -> i16;
}

/// The other case of a letter, where it is one character.
fn lower(letter: char) -> char {
    let mut all = letter.to_lowercase();
    match (all.next(), all.next()) {
        (Some(one), None) => one,
        _ => letter,
    }
}

fn upper(letter: char) -> char {
    let mut all = letter.to_uppercase();
    match (all.next(), all.next()) {
        (Some(one), None) => one,
        _ => letter,
    }
}

fn signs(layout: &dyn Answers) -> Layout {
    let types = |character: char, key: u32, shift: u32| {
        u16::try_from(u32::from(character))
            .is_ok_and(|unit| u32::from(layout.typed_by(unit) as u16) == key | shift << 8)
    };
    let sign = |scan_code: u32| {
        // The extended keys' prefix (0xE0) is no part of the virtual key.
        let key = layout.virtual_key(scan_code) & 0xFF;
        let said = layout.says(key);
        // The low half is one UTF-16 unit; the dead key's bit is above it.
        let said = char::from_u32(said & 0xFFFF).filter(|c| key != 0 && *c != '\0')?;
        // A letter comes as the capital or as it is typed: the small one is
        // what the key says, where it says that at all.
        let plain = if types(lower(said), key, 0) {
            lower(said)
        } else if said.is_ascii_uppercase() {
            // The answer for a letter's virtual key whatever the layout says.
            return None;
        } else {
            said
        };
        let capital = match upper(plain) {
            // Turkish has both.
            'I' if plain == 'i' && types('İ', key, 1) => 'İ',
            capital => capital,
        };
        Some(KeySign {
            plain,
            shifted: (capital != plain && types(capital, key, 1)).then_some(capital),
            virtual_key: key as u16,
        })
    };
    Layout(
        PC_PLACES
            .iter()
            .filter_map(|place| {
                // A scan code (set 1) is the kernel's key code on Linux, 8
                // below X's.
                let scan_code = u32::from(x_key_code(place)?).checked_sub(8)?;
                Some((*place, sign(scan_code)?))
            })
            .collect(),
    )
}

#[cfg(target_os = "windows")]
pub(super) use system::follow;

#[cfg(target_os = "windows")]
mod system {
    use super::{signs, Answers};
    use danywhere_core::key_combo::key_labels::Keyboard;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, GetKeyboardLayoutList, MapVirtualKeyExW, VkKeyScanExW, HKL,
        MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
    };

    /// How often the thread looks for another layout.
    const LOOKS_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

    impl Answers for HKL {
        fn virtual_key(&self, scan_code: u32) -> u32 {
            // SAFETY: a question about a layout, without a pointer.
            unsafe { MapVirtualKeyExW(scan_code, MAPVK_VSC_TO_VK_EX, Some(*self)) }
        }

        fn says(&self, virtual_key: u32) -> u32 {
            // SAFETY: as above.
            unsafe { MapVirtualKeyExW(virtual_key, MAPVK_VK_TO_CHAR, Some(*self)) }
        }

        fn typed_by(&self, character: u16) -> i16 {
            // SAFETY: as above.
            unsafe { VkKeyScanExW(character, *self) }
        }
    }

    /// The layout of the window that has the keyboard: each has its own where
    /// the person lets Windows keep one per window.
    fn in_use() -> HKL {
        // SAFETY: questions about windows, which may be gone by the answer:
        // then the thread is 0, this one's, which has the default layout.
        unsafe {
            let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            // A page of WebView2 has the keyboard in a process of its own.
            let focus = match GetGUIThreadInfo(front, &mut info) {
                Ok(()) if !info.hwndFocus.is_invalid() => {
                    GetWindowThreadProcessId(info.hwndFocus, None)
                }
                _ => 0,
            };
            GetKeyboardLayout(if focus == 0 { front } else { focus })
        }
    }

    fn set_up() -> Vec<HKL> {
        // SAFETY: without a list Windows says how long one is, with one it
        // fills no more than its length.
        unsafe {
            let count = usize::try_from(GetKeyboardLayoutList(None)).unwrap_or(0);
            let mut list = vec![HKL::default(); count];
            let filled = GetKeyboardLayoutList(Some(&mut list));
            list.truncate(usize::try_from(filled).unwrap_or(0));
            list
        }
    }

    pub(in super::super) fn follow(hears: &dyn Fn(Option<Keyboard>)) {
        let mut before = Vec::new();
        loop {
            // The one in use first, then the others as Windows lists them.
            let first = in_use();
            let mut layouts = vec![first];
            layouts.extend(set_up().into_iter().filter(|one| *one != first));
            layouts.retain(|one| !one.is_invalid());
            if layouts != before {
                hears((!layouts.is_empty()).then(|| Keyboard {
                    layouts: layouts.iter().map(|layout| signs(layout)).collect(),
                    keymap: None,
                }));
                before = layouts;
            }
            std::thread::sleep(LOOKS_EVERY);
        }
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
