//! What wtype is asked, by the rule its keymap has for a GTK 3 window
//! ([`WTYPE_SPARE_KEY`]): once by a model of wtype's own reading of its
//! arguments, once with the real wtype in a real GTK 3 window.

use super::*;
use danywhere_core::test_program;

const PASTES: [PasteMethod; 3] = [
    PasteMethod::ShiftInsert,
    PasteMethod::CtrlV,
    PasteMethod::CtrlShiftV,
];

const OWN_KEYS: [AppendKey; 5] = [
    AppendKey::Enter,
    AppendKey::Tab,
    AppendKey::ShiftEnter,
    AppendKey::CtrlEnter,
    AppendKey::CmdEnter,
];

/// Texts whose last new character is a line's end, a tab or a letter, and
/// those that begin as an option of wtype's does.
const TEXTS: [&str; 12] = [
    "Hallo",
    "Hallo\n",
    "\n",
    "a\tb\t",
    "zwei\nZeilen",
    "-",
    "--",
    "-k Return",
    "- ein Punkt\n- noch einer",
    "--\n",
    " Grüße, 5 € -p x",
    "",
];

/// What wtype 0.4 makes of its arguments (`parse_args` in its main.c): the
/// keymap it uploads and what it then sends.
#[derive(Debug, Default)]
struct Asked {
    /// The keymap's keys in their order, each once per way it was named.
    keymap: Vec<String>,
    /// The keys pressed and released again, as places in `keymap`.
    tapped: Vec<usize>,
    /// The keys released only.
    released: Vec<usize>,
    /// The modifiers down at the end.
    held: Vec<String>,
}

impl Asked {
    fn of(args: &[String]) -> Self {
        let mut asked = Self::default();
        let mut raw = false;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if !raw && arg == "--" {
                raw = true;
            } else if !raw && arg.starts_with('-') {
                assert_ne!(arg, "-", "wtype would read its standard input");
                let value = args.next().expect("each option has its value").clone();
                match arg.as_str() {
                    "-M" => asked.held.push(value),
                    "-m" => asked.held.retain(|held| *held != value),
                    "-k" => {
                        let key = asked.key(format!("sym {value}"));
                        asked.tapped.push(key);
                    }
                    "-p" => {
                        let key = asked.key(format!("sym {value}"));
                        asked.released.push(key);
                    }
                    other => panic!("not asked of wtype: {other}"),
                }
            } else {
                for character in arg.chars() {
                    let key = asked.key(format!("char {character}"));
                    asked.tapped.push(key);
                }
            }
        }
        asked
    }

    fn key(&mut self, name: String) -> usize {
        self.keymap
            .iter()
            .position(|key| *key == name)
            .unwrap_or_else(|| {
                self.keymap.push(name);
                self.keymap.len() - 1
            })
    }

    /// The text its taps give.
    fn text(&self) -> String {
        self.tapped
            .iter()
            .map(|key| match self.keymap[*key].as_str() {
                "sym minus" => '-',
                name => name.strip_prefix("char ").unwrap().chars().next().unwrap(),
            })
            .collect()
    }

    /// GTK 3 finds every key tapped, and the key it doesn't find is only
    /// ever let go of.
    fn every_key_is_found(&self) {
        let last = self.keymap.len() - 1;
        assert!(!self.tapped.contains(&last), "{self:?}");
        assert_eq!(self.released, [last], "{self:?}");
        assert!(self.held.is_empty(), "{self:?}");
    }
}

/// What a stand-in for wtype is given by `call`.
fn asked_by(call: impl FnOnce(&Tools)) -> Asked {
    let dir = tempfile::tempdir().unwrap();
    let given = dir.path().join("given");
    test_program::write(
        &dir.path().join("wtype"),
        &format!("#!/bin/sh\nprintf '%s\\0' \"$@\" > '{}'\n", given.display()),
    );
    call(&Tools {
        dir: Some(dir.path().to_path_buf()),
        ..Tools::system()
    });
    let given = std::fs::read_to_string(given).unwrap();
    let args: Vec<String> = given
        .strip_suffix('\0')
        .unwrap()
        .split('\0')
        .map(str::to_string)
        .collect();
    Asked::of(&args)
}

fn all_chords() -> impl Iterator<Item = Chord> {
    PASTES
        .iter()
        .map(|method| Chord::paste(method).unwrap())
        .chain(OWN_KEYS.map(|key| Chord::of(key).unwrap()))
}

#[test]
fn no_key_press_through_wtype_is_its_keymaps_last_key() {
    for chord in all_chords() {
        let asked = asked_by(|tools| tools.send_chord(KeyWay::Wtype, chord, false).unwrap());
        asked.every_key_is_found();
        assert_eq!(asked.tapped.len(), 1, "one key and no other: {asked:?}");
    }
}

#[test]
fn a_text_typed_through_wtype_is_whole_and_ends_in_no_key_pressed() {
    for text in TEXTS {
        let asked = asked_by(|tools| type_with_wtype(tools, text).unwrap());
        assert_eq!(asked.text(), text);
        asked.every_key_is_found();
    }
}

/// The real wtype in a real GTK 3 window. Needs a Wayland compositor with
/// the virtual keyboard's protocol and a keyboard of its own, `wtype`,
/// `wl-copy` and python3 with GTK 3's bindings;
/// `scripts/ci/wtype-gtk3-tests.sh` gives them a sway:
///
/// ```text
/// WAYLAND_DISPLAY=<the compositor's> cargo test -p danywhere-platform --lib wtype_tests::gtk3 -- --include-ignored --test-threads=1
/// ```
mod gtk3 {
    use super::*;
    use std::io::Write;
    use std::process::{Child, Stdio};
    use std::time::Instant;

    /// The window (`gtk3_field.py`), gone with this value.
    struct Field {
        window: Child,
        dir: tempfile::TempDir,
    }

    impl Drop for Field {
        fn drop(&mut self) {
            let _ = self.window.kill();
            let _ = self.window.wait();
        }
    }

    impl Field {
        fn open(kind: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let window = Command::new("python3")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/clipboard/linux_tools/gtk3_field.py"
                ))
                .arg(kind)
                .arg(dir.path().join("told"))
                .env("GDK_BACKEND", "wayland")
                .env("NO_AT_BRIDGE", "1")
                .spawn()
                .expect("python3 with gi");
            let field = Self { window, dir };
            field.wait_until("the window has the focus", |told| {
                told.iter().any(|(what, _)| what == "ready")
            });
            field
        }

        fn told(&self) -> Vec<(String, String)> {
            std::fs::read_to_string(self.dir.path().join("told"))
                .unwrap_or_default()
                .split_inclusive('\n')
                .filter(|line| line.ends_with('\n'))
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        }

        fn all(&self, what: &str) -> Vec<String> {
            self.told()
                .into_iter()
                .filter(|(told, _)| told == what)
                .map(|(_, value)| value)
                .collect()
        }

        fn text(&self) -> String {
            self.all("text").pop().unwrap_or_default()
        }

        fn wait_until(&self, what: &str, is_so: impl Fn(&[(String, String)]) -> bool) {
            let started = Instant::now();
            while !is_so(&self.told()) {
                assert!(
                    started.elapsed() < Duration::from_secs(20),
                    "waited for: {what}; the window told {:?}",
                    self.told()
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        /// Its text once nothing has come for a moment.
        fn settled_text(&self) -> String {
            let mut told = self.told().len();
            loop {
                std::thread::sleep(Duration::from_millis(400));
                let now = self.told().len();
                if now == told {
                    return self.text();
                }
                told = now;
            }
        }
    }

    /// `text` on the clipboard and the primary selection, as a paste
    /// writes both for Shift+Insert.
    fn copy(text: &str) {
        for args in [&[][..], &["--primary"]] {
            let mut child = Command::new("wl-copy")
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("wl-copy is there");
            let mut input = child.stdin.take().unwrap();
            input.write_all(text.as_bytes()).unwrap();
            drop(input);
            assert!(child.wait().unwrap().success());
        }
    }

    fn send(chord: Chord) {
        Tools::system()
            .send_chord(KeyWay::Wtype, chord, false)
            .unwrap();
    }

    #[test]
    #[ignore = "needs a Wayland compositor with a keyboard, wtype, wl-copy and GTK 3 for python3"]
    fn twenty_pastes_in_a_row_arrive_once_each_and_whole() {
        for method in [PasteMethod::ShiftInsert, PasteMethod::CtrlV] {
            let field = Field::open("area");
            let mut expected = String::new();
            for number in 1..=20 {
                let dictation = format!("Diktat {number}: Grüße, 5 €.\n");
                copy(&dictation);
                send(Chord::paste(&method).unwrap());
                expected.push_str(&dictation);
                assert_eq!(field.settled_text(), expected, "{method:?}");
            }
            // The paste's own key and no other reached the window.
            assert_eq!(field.all("key").len(), 20, "{:?}", field.all("key"));
        }
    }

    #[test]
    #[ignore = "needs a Wayland compositor with a keyboard, wtype, wl-copy and GTK 3 for python3"]
    fn enter_after_a_text_sends_a_one_line_field() {
        let field = Field::open("line");
        send(Chord::of(AppendKey::Enter).unwrap());
        field.settled_text();
        assert_eq!(field.all("activate").len(), 1, "Enter as a key");
        type_with_wtype(&Tools::system(), "-Hallo\n").unwrap();
        assert_eq!(field.settled_text(), "-Hallo");
        assert_eq!(field.all("activate").len(), 2, "Enter as a text's end");
    }

    #[test]
    #[ignore = "needs a Wayland compositor with a keyboard, wtype, wl-copy and GTK 3 for python3"]
    fn typed_texts_arrive_as_they_are() {
        let field = Field::open("area");
        let mut expected = String::new();
        for text in TEXTS {
            type_with_wtype(&Tools::system(), text).unwrap();
            expected.push_str(text);
            assert_eq!(field.settled_text(), expected, "{text:?}");
        }
    }
}
