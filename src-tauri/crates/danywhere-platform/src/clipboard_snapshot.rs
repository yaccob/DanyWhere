//! DanyWhere: the whole clipboard as a paste saves and puts it back:
//! every item with every type, in order, the marks of
//! nspasteboard.org included, so that after a dictation the clipboard is
//! what it was: formatted text, cells from a spreadsheet, files copied in the
//! Finder, a password that stays marked as concealed.
//!
//! [`ClipboardSnapshot`] is plain data and the same on every platform, and
//! each platform fills it from what its clipboard holds and puts it back:
//! - macOS (`mac` below): every item of the general pasteboard with every
//!   type;
//! - Windows (`windows`): every format, of each group the system converts
//!   into each other the one a program put there, by the rules of
//!   [`windows_formats`];
//! - Linux (`linux`): every target on X11 and every MIME type on Wayland
//!   with the data-control protocol, by the rules of [`linux_targets`]; on
//!   Wayland without it (GNOME) none, and the paste saves text or an image
//!   as before ([`whole_clipboard`] says which).
//!
//! The same functions on each: [`capture_general`], [`write_back_general`]
//! (an empty snapshot empties the clipboard) and [`write_dictation_general`],
//! which marks a dictation that is only there to be inserted so that the
//! clipboard's history skips it (macOS: nspasteboard.org's transient types;
//! Windows: the formats that keep it out of Win+V and the cloud clipboard;
//! Linux: KDE's `x-kde-passwordManagerHint`).
//!
//! Some programs promise types they only produce when asked, and asking can
//! take long or never end. Reading all of them is therefore bounded, on
//! every platform by the same reader ([`bounded::read_within`]):
//! [`LIMITS`] gives the time for the whole read (the paste waits for it
//! before it sends the keys) and the bytes that are saved; past either the
//! read gives up and the paste saves what it saved before this module
//! existed (text or an image), never an empty clipboard.
//!
//! On macOS the read keeps every type the pasteboard shows, also those the system
//! makes itself from another one (from `public.utf8-plain-text` it shows
//! `public.utf16-external-plain-text` beside it, in an order of its own),
//! and writes them back as data of their own. A program that pastes
//! afterwards asks for the same types and gets the same bytes; leaving
//! them out would need to know which types the system made, which
//! `NSPasteboard` doesn't say. The promise is therefore: what the board
//! shows after the put-back is what it showed before the dictation, type for
//! type, in the same order and with the same bytes.

use std::time::Duration;

pub mod bounded;
// The rules of each platform, compiled and tested on every system.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod linux_targets;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod windows_formats;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{
    capture_general, change_count, is_empty, primary, primary_offered, serve_marked_primary,
    whole_clipboard, write_back_general, write_dictation_general, Marked, PrimaryFound,
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{capture_general, write_back_general, write_dictation_general};

/// Whether this session saves the whole clipboard: always on macOS and
/// Windows.
#[cfg(any(target_os = "macos", windows))]
pub fn whole_clipboard() -> bool {
    true
}

/// One type of one item with its data.
pub type TypedData = (String, Vec<u8>);

/// Everything on the clipboard: its items in order, each with its types in
/// order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    pub items: Vec<Vec<TypedData>>,
}

impl ClipboardSnapshot {
    /// Whether nothing was on the clipboard.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether any item carries the type `kind`: what the tests look for
    /// in a snapshot.
    #[cfg(test)]
    pub fn has_type(&self, kind: &str) -> bool {
        self.items
            .iter()
            .any(|item| item.iter().any(|(k, _)| k == kind))
    }
}

/// How far a read of the whole clipboard may go.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The time for the whole read. A read asks every promised type; 750 ms
    /// is far above what a program that answers needs (the test
    /// `measure_save_and_put_back` prints the times of the cases a paste
    /// meets) and below what a paste's wait would notice as slowness when a
    /// provider is slow.
    pub time: Duration,
    /// The bytes of data saved at most. A clipboard holding more (a large
    /// image, a long list of files with their data) isn't copied into
    /// memory twice; the paste falls back to text or an image.
    pub bytes: usize,
}

/// The limits of a paste's read.
pub const LIMITS: Limits = Limits {
    time: Duration::from_millis(750),
    bytes: 32 * 1024 * 1024,
};

#[cfg(target_os = "macos")]
pub use mac::{
    capture, capture_general, write_back, write_back_general, write_dictation,
    write_dictation_general, Board,
};

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::{
        NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem, NSPasteboardName,
        NSPasteboardTypeString, NSPasteboardWriting,
    };
    use objc2_foundation::{NSArray, NSData, NSString};

    use super::bounded::{read_within, Budget};
    use super::{ClipboardSnapshot, Limits, TypedData, LIMITS};

    /// The marks that keep a dictation out of clipboard managers
    /// (nspasteboard.org): "transient" (not to be recorded) and
    /// "auto-generated" (not put there by the person).
    const TRANSIENT_MARKS: [&str; 2] = [
        "org.nspasteboard.TransientType",
        "org.nspasteboard.AutoGeneratedType",
    ];

    /// Which pasteboard: the general one, or one by name (tests use a
    /// unique one).
    #[derive(Clone, Debug)]
    pub enum Board {
        General,
        Named(String),
    }

    impl Board {
        /// The same pasteboard from a name `NSPasteboard::name` gave.
        pub fn of(board: &NSPasteboard) -> Self {
            Board::Named(board.name().to_string())
        }

        fn open(&self) -> Retained<NSPasteboard> {
            match self {
                Board::General => NSPasteboard::generalPasteboard(),
                Board::Named(name) => {
                    let name: Retained<NSPasteboardName> = NSString::from_str(name);
                    NSPasteboard::pasteboardWithName(&name)
                }
            }
        }
    }

    /// Reads every item with every type within `limits`
    /// ([`super::bounded::read_within`]). None when the time or the bytes
    /// are passed, or when something else was put on the clipboard during
    /// the read (what was read wouldn't be one clipboard). The read takes the
    /// pasteboards' turn (`pasteboard_turn`): given up while a program makes
    /// it wait for a type it promised, it holds nobody up, and the paste
    /// goes on at once.
    pub fn capture(board: &Board, limits: Limits) -> Option<ClipboardSnapshot> {
        let board = board.clone();
        read_within(limits, move |budget| {
            crate::pasteboard_turn::in_turn_until(
                "Reading the whole clipboard",
                budget.ends(),
                || read_all(&board.open(), budget),
            )
            .ok()
            .flatten()
        })
    }

    /// [`capture`] of the general pasteboard with [`LIMITS`].
    pub fn capture_general() -> Option<ClipboardSnapshot> {
        capture(&Board::General, LIMITS)
    }

    fn read_all(board: &NSPasteboard, budget: &mut Budget) -> Option<ClipboardSnapshot> {
        let count = board.changeCount();
        let mut items = Vec::new();
        for item in board
            .pasteboardItems()
            .map(|items| items.to_vec())
            .unwrap_or_default()
        {
            let mut kept: Vec<TypedData> = Vec::new();
            for kind in item.types().to_vec() {
                budget.left()?;
                let Some(data) = crate::pasteboard_turn::asking_a_program(budget.ends(), || {
                    item.dataForType(&kind)
                }) else {
                    continue;
                };
                if !budget.take(data.len()) {
                    return None;
                }
                kept.push((kind.to_string(), data.to_vec()));
            }
            if !kept.is_empty() {
                items.push(kept);
            }
        }
        if board.changeCount() != count {
            return None;
        }
        Some(ClipboardSnapshot { items })
    }

    /// Puts `snapshot` on `board`, replacing what is there, in the
    /// pasteboards' turn.
    pub fn write_back(board: &NSPasteboard, snapshot: &ClipboardSnapshot) -> Result<(), String> {
        crate::pasteboard_turn::in_turn(WRITE_BACK, || write_back_now(board, snapshot))?
    }

    const WRITE_BACK: &str = "Putting the saved clipboard back";

    fn write_back_now(board: &NSPasteboard, snapshot: &ClipboardSnapshot) -> Result<(), String> {
        board.clearContents();
        if snapshot.is_empty() {
            return Ok(());
        }
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = snapshot
            .items
            .iter()
            .map(|kept| {
                let item = NSPasteboardItem::new();
                for (kind, data) in kept {
                    item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
                }
                ProtocolObject::from_retained(item)
            })
            .collect();
        if board.writeObjects(&NSArray::from_retained_slice(&items)) {
            Ok(())
        } else {
            Err("Could not put the saved clipboard back on the pasteboard".into())
        }
    }

    /// [`write_back`] to the general pasteboard.
    pub fn write_back_general(snapshot: &ClipboardSnapshot) -> Result<(), String> {
        crate::pasteboard_turn::general(WRITE_BACK, |board| write_back(board, snapshot))?
    }

    /// [`write_dictation`] to the general pasteboard.
    pub fn write_dictation_general(text: &str, transient: bool) -> Result<(), String> {
        crate::pasteboard_turn::general(WRITE_DICTATION, |board| {
            write_dictation(board, text, transient)
        })?
    }

    /// Puts a dictation's `text` on `board`. A `transient` one is for
    /// inserting only: it carries the transient and auto-generated marks and
    /// stays on this Mac (`NSPasteboardContentsCurrentHostOnly`), so clipboard
    /// managers skip it and Universal Clipboard doesn't send it to the
    /// person's other devices. One that is meant to stay on the clipboard is
    /// plain text. In the pasteboards' turn.
    pub fn write_dictation(
        board: &NSPasteboard,
        text: &str,
        transient: bool,
    ) -> Result<(), String> {
        crate::pasteboard_turn::in_turn(WRITE_DICTATION, || {
            write_dictation_now(board, text, transient)
        })?
    }

    const WRITE_DICTATION: &str = "Writing a dictation to the clipboard";

    fn write_dictation_now(
        board: &NSPasteboard,
        text: &str,
        transient: bool,
    ) -> Result<(), String> {
        let item = NSPasteboardItem::new();
        // SAFETY: NSPasteboardTypeString is a constant of AppKit.
        if !item.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString }) {
            return Err("Could not put the text on a pasteboard item".into());
        }
        if transient {
            for mark in TRANSIENT_MARKS {
                if !item.setData_forType(&NSData::new(), &NSString::from_str(mark)) {
                    return Err(format!(
                        "Could not put the mark {mark} on a pasteboard item"
                    ));
                }
            }
            board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
        } else {
            board.clearContents();
        }
        let items = [ProtocolObject::<dyn NSPasteboardWriting>::from_retained(
            item,
        )];
        if board.writeObjects(&NSArray::from_retained_slice(&items)) {
            Ok(())
        } else {
            Err("Could not write the dictation to the pasteboard".into())
        }
    }
}

#[cfg(test)]
mod plain_tests {
    use super::*;

    #[test]
    fn has_type_looks_at_every_item() {
        let snapshot = ClipboardSnapshot {
            items: vec![
                vec![("public.utf8-plain-text".into(), b"a".to_vec())],
                vec![
                    ("public.utf8-plain-text".into(), b"b".to_vec()),
                    ("org.nspasteboard.ConcealedType".into(), Vec::new()),
                ],
            ],
        };
        assert!(snapshot.has_type("org.nspasteboard.ConcealedType"));
        assert!(!snapshot.has_type("public.html"));
        assert!(!ClipboardSnapshot::default().has_type("public.utf8-plain-text"));
    }
}

/// These tests need the pasteboard service, which only a process in a login
/// session reaches: a build agent or a daemon gets none. They are therefore
/// `ignore`d, so that a run without a pasteboard reports them as ignored and
/// never as passed; on a Mac with a login session run them with
/// `cargo test -p danywhere-platform --lib clipboard_snapshot -- --include-ignored`
/// (add `--nocapture` for the table of `measure_save_and_put_back`). Without a
/// pasteboard they then fail.
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{define_class, msg_send, AnyThread, DefinedClass};
    use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardWriting};
    use objc2_foundation::{NSArray, NSData, NSObject, NSString};

    use super::*;
    use crate::test_pasteboard;

    /// A pasteboard of its own, never the general one.
    fn unique_board() -> test_pasteboard::Board {
        test_pasteboard::unique()
    }

    fn item(types: &[(&str, &[u8])]) -> Vec<TypedData> {
        types
            .iter()
            .map(|(kind, data)| (kind.to_string(), data.to_vec()))
            .collect()
    }

    /// Puts `items` on `board` the way a program does, independent of
    /// `write_back`.
    fn copied(board: &NSPasteboard, items: &[Vec<TypedData>]) {
        board.clearContents();
        let objects: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = items
            .iter()
            .map(|types| {
                let item = NSPasteboardItem::new();
                for (kind, data) in types {
                    assert!(
                        item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind))
                    );
                }
                ProtocolObject::from_retained(item)
            })
            .collect();
        assert!(board.writeObjects(&NSArray::from_retained_slice(&objects)));
    }

    fn types_of(board: &NSPasteboard) -> Vec<String> {
        board
            .types()
            .map(|t| t.iter().map(|k| k.to_string()).collect())
            .unwrap_or_default()
    }

    /// Every type the test put on the board is in `snapshot`'s item of the
    /// same place, with its bytes.
    fn holds_what_was_put(label: &str, snapshot: &ClipboardSnapshot, items: &[Vec<TypedData>]) {
        assert_eq!(snapshot.items.len(), items.len(), "{label}: items");
        for (place, (read, put)) in snapshot.items.iter().zip(items).enumerate() {
            for typed in put {
                assert!(
                    read.contains(typed),
                    "{label}: item {place} lacks {} with its bytes: {:?}",
                    typed.0,
                    read.iter().map(|(k, _)| k).collect::<Vec<_>>()
                );
            }
        }
    }

    /// Puts `items` on a board, saves it, writes a dictation over it and puts
    /// the saved clipboard back: the board then shows what it showed before
    /// the dictation (types, order, bytes), and every type put there.
    fn comes_back(label: &str, items: Vec<Vec<TypedData>>) {
        let board = unique_board();
        let name = Board::of(&board);
        copied(&board, &items);
        let before_types = types_of(&board);
        let saved = capture(&name, LIMITS).unwrap_or_else(|| panic!("{label}: not saved"));
        holds_what_was_put(label, &saved, &items);
        write_dictation(&board, "Hallo Welt", true).unwrap();
        write_back(&board, &saved).unwrap();
        assert_eq!(types_of(&board), before_types, "{label}: the board's types");
        let after = capture(&name, LIMITS).unwrap();
        assert_eq!(after, saved, "{label}: what came back");
        holds_what_was_put(label, &after, &items);
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn formatted_text_comes_back_with_its_types_in_order() {
        comes_back(
            "rtf and html",
            vec![item(&[
                ("public.rtf", b"{\\rtf1 \\b fett}"),
                ("public.html", b"<b>fett</b>"),
                ("public.utf8-plain-text", b"fett"),
            ])],
        );
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn several_items_come_back_in_order() {
        comes_back(
            "three items",
            vec![
                item(&[("public.utf8-plain-text", b"eins")]),
                item(&[
                    ("public.utf8-plain-text", b"zwei"),
                    ("public.html", b"<i>zwei</i>"),
                ]),
                item(&[("public.utf8-plain-text", b"drei")]),
            ],
        );
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn a_file_and_two_files_come_back() {
        comes_back(
            "one file",
            vec![item(&[("public.file-url", b"file:///tmp/a.txt")])],
        );
        comes_back(
            "two files",
            vec![
                item(&[("public.file-url", b"file:///tmp/a.txt")]),
                item(&[("public.file-url", b"file:///tmp/b.txt")]),
            ],
        );
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn an_image_comes_back_byte_for_byte() {
        let png: Vec<u8> = (0..4096u32).map(|n| (n * 31 % 251) as u8).collect();
        comes_back("png", vec![item(&[("public.png", &png)])]);
        comes_back("tiff", vec![item(&[("public.tiff", &tiff(64, 48))])]);
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn a_private_type_comes_back() {
        comes_back(
            "private",
            vec![item(&[
                ("com.example.danywhere-test.private", &[0, 1, 2, 255, 254]),
                ("public.utf8-plain-text", b"x"),
            ])],
        );
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn a_marked_password_stays_marked() {
        comes_back(
            "password",
            vec![item(&[
                ("public.utf8-plain-text", b"hunter2"),
                ("org.nspasteboard.ConcealedType", b""),
            ])],
        );
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn an_empty_clipboard_is_an_empty_snapshot() {
        let board = unique_board();
        board.clearContents();
        let saved = capture(&Board::of(&board), LIMITS).unwrap();
        assert!(saved.is_empty());
        write_dictation(&board, "Hallo", true).unwrap();
        write_back(&board, &saved).unwrap();
        assert!(types_of(&board).is_empty(), "{:?}", types_of(&board));
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn what_passes_the_size_limit_isnt_saved() {
        let board = unique_board();
        copied(&board, &[item(&[("public.png", &[7u8; 64])])]);
        let limits = Limits {
            bytes: 10,
            ..LIMITS
        };
        assert_eq!(capture(&Board::of(&board), limits), None);
    }

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn a_dictation_for_inserting_is_marked_and_one_to_stay_is_not() {
        let board = unique_board();
        write_dictation(&board, "Hallo", true).unwrap();
        let types = types_of(&board);
        assert!(
            types.contains(&"org.nspasteboard.TransientType".to_string()),
            "{types:?}"
        );
        assert!(
            types.contains(&"org.nspasteboard.AutoGeneratedType".to_string()),
            "{types:?}"
        );
        write_dictation(&board, "Hallo", false).unwrap();
        let types = types_of(&board);
        assert!(
            !types.iter().any(|t| t.starts_with("org.nspasteboard.")),
            "{types:?}"
        );
        assert_eq!(
            board
                .stringForType(unsafe { objc2_app_kit::NSPasteboardTypeString })
                .map(|s| s.to_string()),
            Some("Hallo".to_string())
        );
    }

    struct Slow;

    define_class!(
        // SAFETY: NSObject has no subclassing requirements; no ivars.
        #[unsafe(super(NSObject))]
        #[name = "DanyWhereSlowProvider"]
        #[ivars = Slow]
        struct SlowProvider;

        impl SlowProvider {
            #[unsafe(method(pasteboard:provideDataForType:))]
            fn provide(&self, pasteboard: &NSPasteboard, kind: &NSString) {
                let _ = self.ivars();
                std::thread::sleep(Duration::from_secs(4));
                let _ = pasteboard.setString_forType(&NSString::from_str("late"), kind);
            }
        }
    );

    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn a_type_whose_provider_never_answers_holds_the_read_up_for_the_limit_only() {
        // The read given up still waits for the provider on its thread, so
        // the pasteboard stays.
        let board = test_pasteboard::unique_kept();
        let provider: Retained<SlowProvider> =
            unsafe { msg_send![super(SlowProvider::alloc().set_ivars(Slow)), init] };
        let types = NSArray::from_retained_slice(&[
            NSString::from_str("public.utf8-plain-text"),
            NSString::from_str("com.example.danywhere-test.promised"),
        ]);
        let count: isize = unsafe { msg_send![&*board, declareTypes: &*types, owner: &*provider] };
        assert!(count > 0);
        let limits = Limits {
            time: Duration::from_millis(300),
            ..LIMITS
        };
        let started = Instant::now();
        let saved = capture(&Board::of(&board), limits);
        assert_eq!(saved, None);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        // The provider answers the read given up after 4 s; the next test
        // takes the pasteboards' turn only after that.
        std::thread::sleep(Duration::from_secs(5).saturating_sub(started.elapsed()));
        drop(provider);
    }

    /// A text that is there at once beside a type a program promised and
    /// delivers late (Office's PDF of a large selection, an image, a remote
    /// desktop's clipboard): the whole read is given up, and the paste's next
    /// steps, reading the text and writing the dictation, don't wait for
    /// that program.
    #[test]
    #[ignore = "needs the pasteboard of a login session"]
    fn a_text_beside_a_late_promise_is_kept_and_the_dictation_written() {
        let board = test_pasteboard::unique_kept();
        let provider: Retained<SlowProvider> =
            unsafe { msg_send![super(SlowProvider::alloc().set_ivars(Slow)), init] };
        let types = NSArray::from_retained_slice(&[
            NSString::from_str("public.utf8-plain-text"),
            NSString::from_str("com.example.danywhere-test.promised"),
        ]);
        let count: isize = unsafe { msg_send![&*board, declareTypes: &*types, owner: &*provider] };
        assert!(count > 0);
        // SAFETY: NSPasteboardTypeString is a constant of AppKit.
        let text_type = unsafe { objc2_app_kit::NSPasteboardTypeString };
        assert!(board.setString_forType(&NSString::from_str("Mein Text"), text_type));

        let started = Instant::now();
        assert_eq!(capture(&Board::of(&board), LIMITS), None);
        let text = crate::pasteboard_turn::in_turn("The test's text", || {
            board.stringForType(text_type).map(|s| s.to_string())
        });
        assert_eq!(
            text,
            Ok(Some("Mein Text".to_string())),
            "after {:?}",
            started.elapsed()
        );
        write_dictation(&board, "Diktat", true).unwrap();
        let written = started.elapsed();
        assert_eq!(
            board.stringForType(text_type).map(|s| s.to_string()),
            Some("Diktat".to_string())
        );
        // The provider answers the read given up after 4 s.
        std::thread::sleep(Duration::from_secs(5).saturating_sub(started.elapsed()));
        assert!(
            written < LIMITS.time + Duration::from_secs(2),
            "the dictation waited for the program: {written:?}"
        );
        assert_eq!(
            board.stringForType(text_type).map(|s| s.to_string()),
            Some("Diktat".to_string()),
            "the late answer took nothing's place"
        );
        drop(provider);
    }

    /// An uncompressed RGB TIFF of `width` × `height` pixels, a real image
    /// that the system can read and convert.
    fn tiff(width: u32, height: u32) -> Vec<u8> {
        let pixels = (width * height * 3) as usize;
        let mut out = Vec::with_capacity(128 + pixels);
        out.extend_from_slice(b"II");
        out.extend_from_slice(&42u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        let entries: [(u16, u16, u32); 9] = [
            (256, 4, width),
            (257, 4, height),
            (258, 3, 0),
            (259, 3, 1),
            (262, 3, 2),
            (273, 4, 128),
            (277, 3, 3),
            (278, 4, height),
            (279, 4, pixels as u32),
        ];
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (tag, kind, value) in entries {
            out.extend_from_slice(&tag.to_le_bytes());
            out.extend_from_slice(&kind.to_le_bytes());
            let count: u32 = if tag == 258 { 3 } else { 1 };
            out.extend_from_slice(&count.to_le_bytes());
            match (tag, kind) {
                // BitsPerSample: three values, kept at offset 122.
                (258, _) => out.extend_from_slice(&122u32.to_le_bytes()),
                (_, 3) => {
                    out.extend_from_slice(&(value as u16).to_le_bytes());
                    out.extend_from_slice(&[0, 0]);
                }
                _ => out.extend_from_slice(&value.to_le_bytes()),
            }
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(out.len(), 122);
        for _ in 0..3 {
            out.extend_from_slice(&8u16.to_le_bytes());
        }
        assert_eq!(out.len(), 128);
        out.extend((0..pixels).map(|n| (n * 7 % 256) as u8));
        out
    }

    fn median(mut times: Vec<Duration>) -> Duration {
        times.sort();
        times[times.len() / 2]
    }

    /// The times of a paste's save (`capture`) and put-back (`write_back`)
    /// for the cases the issue names, each the median of five runs. Prints a
    /// table; run with `--include-ignored --nocapture`.
    #[test]
    #[ignore = "needs the pasteboard of a login session; prints measurements"]
    fn measure_save_and_put_back() {
        let files = std::env::temp_dir().join(format!("danywhere-measure-{}", std::process::id()));
        std::fs::create_dir_all(&files).unwrap();
        let file_items: Vec<Vec<TypedData>> = (0..100)
            .map(|n| {
                let path = files.join(format!("file-{n:03}.txt"));
                std::fs::write(&path, b"x").unwrap();
                vec![(
                    "public.file-url".to_string(),
                    format!("file://{}", path.display()).into_bytes(),
                )]
            })
            .collect();
        let paragraph = "Ein Absatz mit etwas Text, fett und kursiv. ".repeat(40);
        let html = format!("<p><b>{paragraph}</b><i>{paragraph}</i></p>").repeat(10);
        let rtf = format!("{{\\rtf1\\ansi {{\\b {paragraph}}}{{\\i {paragraph}}}}}").repeat(10);
        let plain = paragraph.repeat(20);
        let cases: Vec<(&str, Vec<Vec<TypedData>>)> = vec![
            ("empty", vec![]),
            (
                "short text",
                vec![item(&[("public.utf8-plain-text", b"Hallo Welt")])],
            ),
            (
                "formatted text",
                vec![item(&[
                    ("public.rtf", rtf.as_bytes()),
                    ("public.html", html.as_bytes()),
                    ("public.utf8-plain-text", plain.as_bytes()),
                ])],
            ),
            (
                "10 MB image",
                vec![item(&[("public.tiff", &tiff(1870, 1870))])],
            ),
            ("100 files", file_items),
        ];
        let board = unique_board();
        let name = Board::of(&board);
        println!("| case | bytes saved | types | save (median of 5) | put back (median of 5) |");
        println!("|---|---|---|---|---|");
        for (label, items) in cases {
            copied(&board, &items);
            let mut saves = Vec::new();
            let mut snapshot = None;
            for _ in 0..5 {
                let started = Instant::now();
                snapshot = capture(&name, LIMITS);
                saves.push(started.elapsed());
            }
            let snapshot = snapshot.unwrap_or_else(|| panic!("{label}: not saved"));
            let mut backs = Vec::new();
            for _ in 0..5 {
                write_dictation(&board, "Hallo Welt", true).unwrap();
                let started = Instant::now();
                write_back(&board, &snapshot).unwrap();
                backs.push(started.elapsed());
            }
            let bytes: usize = snapshot
                .items
                .iter()
                .flatten()
                .map(|(_, data)| data.len())
                .sum();
            let types: usize = snapshot.items.iter().map(Vec::len).sum();
            println!(
                "| {label} | {bytes} | {types} | {:.1} ms | {:.1} ms |",
                median(saves).as_secs_f64() * 1000.0,
                median(backs).as_secs_f64() * 1000.0
            );
        }
        let _ = std::fs::remove_dir_all(&files);
    }
}
