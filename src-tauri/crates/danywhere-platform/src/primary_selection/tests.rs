//! "Add to Context" against a real X server: another program (`xclip`)
//! selects, DanyWhere reads as a press would
//! (`primary_selection::on_request`), and the paste's saving reads the same way.
//!
//! They take the session's primary selection, so they are `ignore`d and run
//! only in a display of their own, one at a time:
//!
//! ```text
//! xvfb-run -a -s -noreset cargo test -p danywhere-platform --lib primary_selection::tests::x11 -- --include-ignored --test-threads=1
//! ```
//!
//! (`xclip` is needed.) Without an X server they fail, never pass.
//! `scripts/ci/primary-selection-tests.sh` runs these and the Wayland ones
//! below, each in a display of its own, as the `test` workflow does.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use danywhere_core::selection_request::primary::READ_LIMIT;
use danywhere_core::selection_request::{NoSelection, SelectionAnswer};

use crate::primary_selection::PrimarySelection;
use crate::selected_text::OwnWindowSelection;

/// A press of "Add to Context", as the app makes it, with DanyWhere's own
/// window holding no selection and `primary`'s note of what DanyWhere
/// wrote, as the app's paste keeps it.
fn press(primary: &PrimarySelection) -> SelectionAnswer {
    on_request(primary, &[])
}

fn on_request(primary: &PrimarySelection, excluded: &[String]) -> SelectionAnswer {
    primary.on_request(excluded, &OwnWindowSelection::default())
}

/// One dictation with Shift+Insert, as the paste makes it: the selection
/// saved, the dictation written, the selection put back.
fn dictation(primary: &PrimarySelection, text: &str) {
    let saved = primary.save();
    primary.write(text).unwrap();
    primary.restore(saved);
}

/// What DanyWhere knows of what it wrote after a new start: nothing. The
/// selection itself stays as it is, served by the `Clipboard` `primary`
/// keeps open.
fn forget_notes(primary: &PrimarySelection) {
    *primary.wrote() = super::Wrote::default();
}

/// Waits until `holds` says so, asking every 10 ms, and fails after
/// five seconds: an offer is there once it can be read, never after a
/// fixed time.
fn wait_until(what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !holds() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn text_of(answer: &SelectionAnswer) -> Option<&str> {
    match answer {
        SelectionAnswer::Text(piece) => Some(piece.text.as_str()),
        SelectionAnswer::FromClipboard(_) | SelectionAnswer::None(_) => None,
    }
}

/// The app as a press of the collected context's keys needs it, with
/// the platform's own reader (`RequestedSelection`, which asks the
/// primary selection only where the core says Linux reads one) and a
/// collection in memory.
struct PressHost {
    reader: crate::selected_text::RequestedSelection,
    collection: std::sync::Arc<danywhere_core::context_collection::ContextCollection>,
    sink: danywhere_core::events::testing::RecordingSink,
    shown: std::sync::Mutex<Vec<danywhere_core::context_keys::CollectedNotice>>,
}

#[derive(Clone, Default)]
struct MemFile(std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>);

impl danywhere_core::context_collection::CollectionFile for MemFile {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(bytes.to_vec());
        Ok(())
    }
    fn remove(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
    fn set_aside(&self) -> Result<String, String> {
        Err("not in these tests".to_string())
    }
    fn remove_set_aside(&self) -> Result<usize, String> {
        Ok(0)
    }
    fn count_set_aside(&self) -> Result<usize, String> {
        Ok(0)
    }
}

impl PressHost {
    fn new() -> Self {
        let (collection, _) = danywhere_core::context_collection::ContextCollection::load(
            Box::new(MemFile::default()),
        );
        Self {
            reader: crate::selected_text::RequestedSelection::new(None),
            collection: std::sync::Arc::new(collection),
            sink: Default::default(),
            shown: Default::default(),
        }
    }
}

impl danywhere_core::context_keys::ContextKeyHost for PressHost {
    fn collection(
        &self,
    ) -> Option<std::sync::Arc<danywhere_core::context_collection::ContextCollection>> {
        Some(self.collection.clone())
    }
    fn read_selection(&self, _: Option<&str>, waiting: &dyn Fn()) -> SelectionAnswer {
        use danywhere_core::selection_request::SelectionOnRequest;
        self.reader.read_now(&[], false, waiting)
    }
    fn keeps_old_selections(&self) -> bool {
        use danywhere_core::selection_request::SelectionOnRequest;
        self.reader.keeps_old_selections()
    }
    fn now_ms(&self) -> i64 {
        1_797_000_000_000
    }
    fn events(&self) -> &dyn danywhere_core::events::EventSink {
        &self.sink
    }
    fn overlay_busy(&self) -> bool {
        false
    }
    fn show_collected_notice(
        &self,
        notice: &danywhere_core::context_keys::CollectedNotice,
        _: Duration,
    ) {
        self.shown.lock().unwrap().push(notice.clone());
    }
}

/// From the key to the piece: another program owns the selection, a
/// press of "Add to Text" and one of "Add to Context" run as the app
/// runs them, and each piece is there with the overlay's notice; with a
/// password manager's mark nothing is added and the overlay says why.
///
/// `own` makes another program the owner of the primary selection with a
/// text, with the mark where asked, until what it returns is dropped;
/// `fresh` leaves nobody owning it.
fn takes_a_selection_never_a_marked_password(
    own: &dyn Fn(&str, bool) -> Box<dyn std::any::Any>,
    fresh: &dyn Fn(),
) {
    use danywhere_core::context_collection::Role;
    use danywhere_core::context_keys::press::{press as key_press, NotTaken};
    use danywhere_core::context_keys::{CollectedNotice, ContextKey};
    fresh();
    let host = PressHost::new();

    let plain = own("Ein markierter Absatz.", false);
    let notice = key_press(ContextKey::AddToText, &host);
    assert!(
        matches!(
            notice,
            CollectedNotice::Added {
                role: Role::Text,
                pieces: 1,
                chars: 22,
                ..
            }
        ),
        "{notice:?}"
    );
    drop(plain);
    fresh();
    let other = own("Eine Mail zum Verstehen.", false);
    let notice = key_press(ContextKey::Add, &host);
    assert!(
        matches!(
            notice,
            CollectedNotice::Added {
                role: Role::Context,
                pieces: 1,
                ..
            }
        ),
        "{notice:?}"
    );
    drop(other);
    let pieces: Vec<(String, Role)> = host
        .collection
        .pieces()
        .into_iter()
        .map(|piece| (piece.text, piece.role))
        .collect();
    assert_eq!(
        pieces,
        [
            ("Ein markierter Absatz.".to_string(), Role::Text),
            ("Eine Mail zum Verstehen.".to_string(), Role::Context),
        ]
    );

    fresh();
    let marked = own("hunter2", true);
    for key in [ContextKey::AddToText, ContextKey::Add] {
        let notice = key_press(key, &host);
        assert_eq!(
            notice,
            CollectedNotice::NotTaken {
                reason: NotTaken::MarkedSecret
            },
            "{key:?}"
        );
    }
    drop(marked);
    assert_eq!(host.collection.pieces().len(), 2);
    assert!(host
        .collection
        .pieces()
        .iter()
        .all(|piece| piece.text != "hunter2"));
    // Every press's notice went to the overlay.
    assert_eq!(host.shown.lock().unwrap().len(), 4);
    fresh();
}

mod x11 {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ConnectionExt as _, CreateWindowAux, PropMode, WindowClass,
    };
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;
    use x11rb::{CURRENT_TIME, NONE};

    /// Selects `text` in `xclip`, a program of its own that stays the
    /// primary selection's owner until another one takes it.
    fn xclip_selects(text: &str) {
        let mut child = Command::new("xclip")
            .args(["-selection", "primary", "-i"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("xclip is there");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
        wait_until("xclip owns PRIMARY", || {
            xclip_reads().as_deref() == Some(text)
        });
    }

    fn xclip_reads() -> Option<String> {
        let out = Command::new("xclip")
            .args(["-selection", "primary", "-o"])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn connect() -> (RustConnection, u32) {
        let (conn, screen) = RustConnection::connect(None).expect("an X server");
        let root = conn.setup().roots[screen].root;
        (conn, root)
    }

    fn atom(conn: &RustConnection, name: &str) -> u32 {
        conn.intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom
    }

    /// Nobody owns PRIMARY, and the root names no window in front.
    fn fresh() {
        let (conn, root) = connect();
        conn.set_selection_owner(NONE, AtomEnum::PRIMARY.into(), CURRENT_TIME)
            .unwrap();
        conn.delete_property(root, atom(&conn, "_NET_ACTIVE_WINDOW"))
            .unwrap();
        conn.sync().unwrap();
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn another_program_selects_and_danywhere_reads_it_whole() {
        let primary = PrimarySelection::default();
        fresh();
        let text = "  Zwei Zeilen,\nmit Umlauten: äöü ✓  ";
        xclip_selects(text);
        let answer = press(&primary);
        assert_eq!(text_of(&answer), Some(text));
        // Without a window manager nothing names xclip's window.
        let SelectionAnswer::Text(piece) = answer else {
            unreachable!()
        };
        assert_eq!((piece.app_name, piece.window_title), (None, None));
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn a_large_selection_comes_whole() {
        let primary = PrimarySelection::default();
        fresh();
        let text: String = "Ein langer Absatz. ".repeat(60_000);
        xclip_selects(&text);
        assert_eq!(text_of(&press(&primary)), Some(text.as_str()));
    }

    // The owner's window is the window in front, as a window manager says
    // it: its class names the application and its title the window. Its
    // process is told by the X server, since xclip sets no _NET_WM_PID.
    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn the_application_in_front_is_named_with_its_title() {
        let primary = PrimarySelection::default();
        fresh();
        xclip_selects("aus dem Terminal");
        let (conn, root) = connect();
        let owner = conn
            .get_selection_owner(AtomEnum::PRIMARY.into())
            .unwrap()
            .reply()
            .unwrap()
            .owner;
        conn.change_property8(
            PropMode::REPLACE,
            owner,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"xterm\0XTerm\0",
        )
        .unwrap();
        let utf8 = atom(&conn, "UTF8_STRING");
        conn.change_property8(
            PropMode::REPLACE,
            owner,
            atom(&conn, "_NET_WM_NAME"),
            utf8,
            "~/notizen – bash".as_bytes(),
        )
        .unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            root,
            atom(&conn, "_NET_ACTIVE_WINDOW"),
            AtomEnum::WINDOW,
            &[owner],
        )
        .unwrap();
        conn.sync().unwrap();

        let SelectionAnswer::Text(piece) = press(&primary) else {
            panic!("no text")
        };
        assert_eq!(piece.text, "aus dem Terminal");
        assert_eq!(piece.app_name.as_deref(), Some("XTerm"));
        assert_eq!(piece.app_id.as_deref(), Some("xterm"));
        assert_eq!(piece.window_title.as_deref(), Some("~/notizen – bash"));

        // Excluded, the same selection gives nothing.
        let excluded = on_request(&primary, &["XTerm".to_string()]);
        assert_eq!(excluded, SelectionAnswer::None(NoSelection::ExcludedApp));
        fresh();
    }

    // Point 2: what DanyWhere put there for Shift+Insert is no selection;
    // what another program selects afterwards is.
    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn danywheres_own_transcript_is_nothing_selected() {
        let primary = PrimarySelection::default();
        fresh();
        primary.write("Das Diktat für Shift+Insert").unwrap();
        assert_eq!(
            press(&primary),
            SelectionAnswer::None(NoSelection::NothingSelected)
        );
        xclip_selects("danach markiert");
        assert_eq!(text_of(&press(&primary)), Some("danach markiert"));
    }

    // Point 2: the person's selection, saved and put back by
    // DanyWhere around a Shift+Insert, is still the person's, also once
    // they select it again.
    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn the_selection_danywhere_put_back_is_still_the_persons() {
        let primary = PrimarySelection::default();
        fresh();
        xclip_selects("vorher markiert");
        let saved = primary.save();
        assert_eq!(saved.as_ref().map(|s| s.text()), Some("vorher markiert"));
        primary.write("Das Diktat").unwrap();
        primary.restore(saved);
        assert_eq!(xclip_reads().as_deref(), Some("vorher markiert"));
        assert_eq!(text_of(&press(&primary)), Some("vorher markiert"));
        xclip_selects("vorher markiert");
        assert_eq!(text_of(&press(&primary)), Some("vorher markiert"));
    }

    // Point 2: a text another program owns is the person's, also where it
    // is the dictation's text: the owner is known, nothing is compared.
    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn the_dictations_text_selected_in_another_program_is_taken() {
        let primary = PrimarySelection::default();
        fresh();
        primary.write("Das Diktat").unwrap();
        assert_eq!(
            press(&primary),
            SelectionAnswer::None(NoSelection::NothingSelected)
        );
        xclip_selects("Das Diktat");
        assert_eq!(text_of(&press(&primary)), Some("Das Diktat"));
    }

    // Point 1: a program of its own owns the selection with KeePassXC's
    // mark: nothing is taken, and its text is never asked for. The same
    // program without the mark gives its text.
    #[test]
    #[ignore = "needs an X server of its own"]
    fn a_selection_with_a_password_managers_mark_is_never_read() {
        let primary = PrimarySelection::default();
        fresh();
        let marked = OwnerProgram::start("hunter2", true);
        assert_eq!(
            press(&primary),
            SelectionAnswer::None(NoSelection::MarkedSecret)
        );
        let asked = marked.asked();
        assert!(asked.contains(&"TARGETS".to_string()), "{asked:?}");
        assert!(
            !asked.iter().any(|t| t == "UTF8_STRING" || t == "STRING"),
            "the text was asked for: {asked:?}"
        );
        drop(marked);

        fresh();
        let plain = OwnerProgram::start("kein Passwort", false);
        assert_eq!(text_of(&press(&primary)), Some("kein Passwort"));
        drop(plain);
        fresh();
    }

    // Point 1 with the paste: a password saved and put back around a
    // Shift+Insert is still not taken.
    #[test]
    #[ignore = "needs an X server of its own"]
    fn a_password_put_back_after_a_dictation_is_not_taken() {
        let primary = PrimarySelection::default();
        fresh();
        let marked = OwnerProgram::start("hunter2", true);
        let saved = primary.save();
        assert_eq!(saved.as_ref().map(|s| s.text()), Some("hunter2"));
        drop(marked);
        primary.write("Das Diktat").unwrap();
        primary.restore(saved);
        assert_eq!(xclip_reads().as_deref(), Some("hunter2"));
        assert_eq!(
            press(&primary),
            SelectionAnswer::None(NoSelection::MarkedSecret)
        );
        fresh();
    }

    /// The window of the program that owns PRIMARY now.
    fn owner_window() -> u32 {
        let (conn, _) = connect();
        conn.get_selection_owner(AtomEnum::PRIMARY.into())
            .unwrap()
            .reply()
            .unwrap()
            .owner
    }

    /// Names the owner's window as an application of its own: `WM_CLASS`.
    fn name_owner(instance: &str, class: &str) {
        let (conn, _) = connect();
        conn.change_property8(
            PropMode::REPLACE,
            owner_window(),
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            format!("{instance}\0{class}\0").as_bytes(),
        )
        .unwrap();
        conn.sync().unwrap();
    }

    // A selection made in another program keeps its application over two
    // and three dictations: after the first, DanyWhere holds what it put
    // back, and the next one saves that with what was noted of it.
    #[test]
    #[ignore = "needs an X server of its own"]
    fn a_selection_keeps_its_application_over_two_and_three_dictations() {
        let primary = PrimarySelection::default();
        for rounds in [2, 3] {
            fresh();
            let editor = OwnerProgram::start("im Editor markiert", false);
            name_owner("kate", "Kate");
            for round in 0..rounds {
                dictation(&primary, &format!("Diktat {round}"));
            }
            drop(editor);
            assert_eq!(xclip_reads().as_deref(), Some("im Editor markiert"));
            let SelectionAnswer::Text(piece) = press(&primary) else {
                panic!("no text after {rounds} dictations")
            };
            assert_eq!(piece.text, "im Editor markiert");
            assert_eq!(piece.app_name.as_deref(), Some("Kate"), "{rounds}");
            assert_eq!(
                on_request(&primary, &["Kate".to_string()]),
                SelectionAnswer::None(NoSelection::ExcludedApp),
                "{rounds}"
            );
        }
        fresh();
    }

    // A password stays a password over two and three dictations, and it
    // is put back with its mark, so that a new start of DanyWhere, which
    // knows nothing it wrote, doesn't take it either.
    #[test]
    #[ignore = "needs an X server of its own"]
    fn a_password_stays_marked_over_two_and_three_dictations_and_a_new_start() {
        let primary = PrimarySelection::default();
        for rounds in [2, 3] {
            fresh();
            let marked = OwnerProgram::start("hunter2", true);
            for round in 0..rounds {
                dictation(&primary, &format!("Diktat {round}"));
            }
            drop(marked);
            assert_eq!(xclip_reads().as_deref(), Some("hunter2"));
            assert_eq!(
                press(&primary),
                SelectionAnswer::None(NoSelection::MarkedSecret),
                "{rounds}"
            );
            forget_notes(&primary);
            assert_eq!(
                press(&primary),
                SelectionAnswer::None(NoSelection::MarkedSecret),
                "{rounds}, without the notes"
            );
        }
        fresh();
    }

    // Selected anew between the paste and the put-back: the new selection
    // stays, and the next press takes it, not the one saved before.
    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn a_selection_made_before_the_put_back_stays() {
        let primary = PrimarySelection::default();
        fresh();
        xclip_selects("vorher markiert");
        let saved = primary.save();
        primary.write("Das Diktat").unwrap();
        xclip_selects("neu markiert");
        primary.restore(saved);
        assert_eq!(xclip_reads().as_deref(), Some("neu markiert"));
        assert_eq!(text_of(&press(&primary)), Some("neu markiert"));

        // Nothing was selected before: the new selection isn't emptied.
        fresh();
        let saved = primary.save();
        assert_eq!(saved, None);
        primary.write("Das Diktat").unwrap();
        xclip_selects("neu markiert");
        primary.restore(saved);
        assert_eq!(xclip_reads().as_deref(), Some("neu markiert"));
        fresh();
    }

    /// Another program, this test binary started once more as
    /// [`owner_program`], that owns PRIMARY with a text and, where
    /// `marked`, KDE's password mark among its targets, and says which
    /// targets it was asked for.
    struct OwnerProgram {
        child: std::process::Child,
        asked: std::sync::mpsc::Receiver<String>,
    }

    impl OwnerProgram {
        fn start(text: &str, marked: bool) -> Self {
            use std::io::BufRead;
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "primary_selection::tests::x11::owner_program",
                    "--exact",
                    "--include-ignored",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(OWNER_TEXT, text)
                .env(OWNER_MARKED, if marked { "1" } else { "0" })
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdout = child.stdout.take().unwrap();
            let (said, asked) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(stdout)
                    .lines()
                    .map_while(Result::ok)
                {
                    // libtest's own words may stand before the first.
                    if let Some((_, rest)) = line.split_once("owner: ") {
                        if said.send(rest.to_string()).is_err() {
                            return;
                        }
                    }
                }
            });
            let first = asked
                .recv_timeout(Duration::from_secs(10))
                .expect("the owner program started");
            assert_eq!(first, "ready");
            Self { child, asked }
        }

        /// The targets asked for so far: a last request for [`ASKED_END`]
        /// follows them, and every line until its own is theirs.
        fn asked(&self) -> Vec<String> {
            let (conn, root) = connect();
            let window = conn.generate_id().unwrap();
            conn.create_window(
                0,
                window,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                0,
                &CreateWindowAux::new(),
            )
            .unwrap();
            let end = atom(&conn, ASKED_END);
            conn.convert_selection(window, AtomEnum::PRIMARY.into(), end, end, CURRENT_TIME)
                .unwrap();
            conn.sync().unwrap();
            let mut asked = Vec::new();
            loop {
                let line = self
                    .asked
                    .recv_timeout(Duration::from_secs(5))
                    .expect("the owner program said what it was asked");
                if line == ASKED_END {
                    return asked;
                }
                asked.push(line);
            }
        }
    }

    impl Drop for OwnerProgram {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    const OWNER_TEXT: &str = "DANYWHERE_TEST_PRIMARY_OWNER_TEXT";
    const OWNER_MARKED: &str = "DANYWHERE_TEST_PRIMARY_OWNER_MARKED";
    /// The target [`OwnerProgram::asked`] asks for last.
    const ASKED_END: &str = "DANYWHERE_TEST_ASKED_END";

    /// The other program of [`OwnerProgram`]; without its variables it
    /// does nothing.
    #[test]
    #[ignore = "the other program of the tests above"]
    fn owner_program() {
        use x11rb::protocol::xproto::{EventMask, SelectionNotifyEvent, SELECTION_NOTIFY_EVENT};
        use x11rb::protocol::Event;
        let (Ok(text), Ok(marked)) = (std::env::var(OWNER_TEXT), std::env::var(OWNER_MARKED))
        else {
            return;
        };
        let marked = marked == "1";
        let (conn, root) = connect();
        let window = conn.generate_id().unwrap();
        conn.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap();
        let (targets, utf8, hint) = (
            atom(&conn, "TARGETS"),
            atom(&conn, "UTF8_STRING"),
            atom(&conn, "x-kde-passwordManagerHint"),
        );
        conn.set_selection_owner(window, AtomEnum::PRIMARY.into(), CURRENT_TIME)
            .unwrap();
        conn.sync().unwrap();
        println!("owner: ready");
        loop {
            let Ok(Event::SelectionRequest(req)) = conn.wait_for_event() else {
                continue;
            };
            let name = conn
                .get_atom_name(req.target)
                .unwrap()
                .reply()
                .unwrap()
                .name;
            println!("owner: {}", String::from_utf8_lossy(&name));
            let mut listed = vec![targets, utf8];
            if marked {
                listed.push(hint);
            }
            let property = if req.target == targets {
                conn.change_property32(
                    PropMode::REPLACE,
                    req.requestor,
                    req.property,
                    AtomEnum::ATOM,
                    &listed,
                )
                .unwrap();
                req.property
            } else if req.target == utf8 {
                conn.change_property8(
                    PropMode::REPLACE,
                    req.requestor,
                    req.property,
                    utf8,
                    text.as_bytes(),
                )
                .unwrap();
                req.property
            } else if req.target == hint && marked {
                conn.change_property8(
                    PropMode::REPLACE,
                    req.requestor,
                    req.property,
                    hint,
                    b"secret",
                )
                .unwrap();
                req.property
            } else {
                NONE
            };
            let notify = SelectionNotifyEvent {
                response_type: SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: req.time,
                requestor: req.requestor,
                selection: req.selection,
                target: req.target,
                property,
            };
            conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify)
                .unwrap();
            conn.flush().unwrap();
        }
    }

    // From the key to the piece, as `takes_a_selection_never_a_marked_password`
    // says, with this test binary as the other program.
    #[test]
    #[ignore = "needs an X server of its own"]
    fn a_press_takes_another_programs_selection_and_never_a_marked_password() {
        takes_a_selection_never_a_marked_password(
            &|text, marked| Box::new(OwnerProgram::start(text, marked)),
            &fresh,
        );
    }

    // An X server always has a primary selection to read.
    #[test]
    #[ignore = "needs an X server of its own"]
    fn an_x_session_offers_the_primary_selection() {
        assert!(crate::primary_selection::offered());
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn nobody_owning_it_is_nothing_selected() {
        let primary = PrimarySelection::default();
        fresh();
        assert_eq!(
            press(&primary),
            SelectionAnswer::None(NoSelection::NothingSelected)
        );
    }

    // Acceptance 2: an owner that never hands its text over costs the
    // limit at most, for a press and for the paste's saving alike.
    #[test]
    #[ignore = "needs an X server of its own"]
    fn an_owner_that_does_not_answer_costs_the_limit_at_most() {
        let primary = PrimarySelection::default();
        fresh();
        let (conn, root) = connect();
        let window = conn.generate_id().unwrap();
        conn.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap();
        conn.set_selection_owner(window, AtomEnum::PRIMARY.into(), CURRENT_TIME)
            .unwrap();
        conn.sync().unwrap();
        // `conn` owns PRIMARY and never reads its requests.

        let started = Instant::now();
        let answer = press(&primary);
        let took = started.elapsed();
        assert_eq!(answer, SelectionAnswer::None(NoSelection::NotGivenAway));
        assert!(took >= READ_LIMIT / 2, "gave up after {took:?}");
        assert!(took < Duration::from_secs(2), "took {took:?}");

        let started = Instant::now();
        assert!(primary.save().is_none());
        let took = started.elapsed();
        assert!(took < Duration::from_secs(2), "took {took:?}");
        drop(conn);
        fresh();
    }
}

/// The same against a headless Wayland compositor with the data-control
/// protocol (`sway` with `WLR_BACKENDS=headless`), where `wl-copy`, or
/// wl-clipboard-rs on a thread for an owner with two types, is the other
/// program and DanyWhere reads without a window of its own:
///
/// ```text
/// WAYLAND_DISPLAY=<the compositor's> cargo test -p danywhere-platform --lib primary_selection::tests::wayland -- --include-ignored --test-threads=1
/// ```
mod wayland {
    use super::*;

    /// Selects `text` in `wl-copy`, which stays the owner in the
    /// background; with `--clear`, empties the primary selection.
    fn wl_copy(args: &[&str], text: &str) {
        let mut child = Command::new("wl-copy")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("wl-copy is there");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
        if args.contains(&"--clear") {
            wait_until("PRIMARY is empty", || reads().is_none());
        } else {
            wait_until("wl-copy's offer is there", || {
                reads().as_deref() == Some(text)
            });
        }
    }

    fn selects(text: &str) {
        wl_copy(&["--primary"], text);
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn another_program_selects_and_danywhere_reads_it_whole() {
        let primary = PrimarySelection::default();
        let text = "  Wayland,\nzweite Zeile: äöü ✓  ";
        selects(text);
        let SelectionAnswer::Text(piece) = press(&primary) else {
            panic!("no text")
        };
        assert_eq!(piece.text, text);
        // Wayland names no owner.
        assert_eq!((piece.app_name, piece.window_title), (None, None));
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn danywheres_own_transcript_is_nothing_selected() {
        let primary = PrimarySelection::default();
        primary.write("Das Diktat unter Wayland").unwrap();
        wait_until("the dictation is offered", || {
            reads().as_deref() == Some("Das Diktat unter Wayland")
        });
        assert_eq!(
            press(&primary),
            SelectionAnswer::None(NoSelection::NothingSelected)
        );
        selects("danach markiert");
        assert_eq!(text_of(&press(&primary)), Some("danach markiert"));
    }

    /// Another owner of the primary selection, as KeePassXC is one: its
    /// text as plain text, and where `marked`, KDE's password mark beside
    /// it. It serves on a thread of its own until another owner takes the
    /// selection.
    fn owns(text: &str, marked: bool) -> Box<dyn std::any::Any> {
        use crate::clipboard_snapshot::linux_targets::{KDE_PASSWORD_HINT, KDE_SECRET};
        use wl_clipboard_rs::copy::{ClipboardType, MimeSource, MimeType, Options, Source};
        let mut sources = vec![MimeSource {
            source: Source::Bytes(text.as_bytes().into()),
            mime_type: MimeType::Specific("text/plain;charset=utf-8".to_string()),
        }];
        if marked {
            sources.push(MimeSource {
                source: Source::Bytes(KDE_SECRET.into()),
                mime_type: MimeType::Specific(KDE_PASSWORD_HINT.to_string()),
            });
        }
        let serving = std::thread::spawn(move || {
            let mut options = Options::new();
            options.clipboard(ClipboardType::Primary).foreground(true);
            let _ = options.copy_multi(sources);
        });
        let text = text.to_string();
        wait_until("the owner's offer is there", || {
            reads().as_deref() == Some(text.as_str())
        });
        Box::new(serving)
    }

    fn empty() {
        wl_copy(&["--primary", "--clear"], "");
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn a_selection_with_a_password_managers_mark_is_never_read() {
        let primary = PrimarySelection::default();
        let _marked = owns("hunter2", true);
        assert_eq!(
            press(&primary),
            SelectionAnswer::None(NoSelection::MarkedSecret)
        );
        let _plain = owns("kein Passwort", false);
        assert_eq!(text_of(&press(&primary)), Some("kein Passwort"));
        empty();
    }

    // From the key to the piece, as `takes_a_selection_never_a_marked_password`
    // says, under Wayland.
    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn a_press_takes_another_programs_selection_and_never_a_marked_password() {
        takes_a_selection_never_a_marked_password(&owns, &empty);
    }

    fn reads() -> Option<String> {
        let out = Command::new("wl-paste")
            .args(["--primary", "--no-newline"])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    // A password stays a password over two and three dictations, and it
    // is put back with its mark, so that a new start of DanyWhere, which
    // knows nothing it wrote, doesn't take it either.
    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn a_password_stays_marked_over_two_and_three_dictations_and_a_new_start() {
        let primary = PrimarySelection::default();
        for rounds in [2, 3] {
            let _marked = owns("hunter2", true);
            for round in 0..rounds {
                dictation(&primary, &format!("Diktat {round}"));
                wait_until("the password is back", || {
                    reads().as_deref() == Some("hunter2")
                });
            }
            assert_eq!(reads().as_deref(), Some("hunter2"));
            assert_eq!(
                press(&primary),
                SelectionAnswer::None(NoSelection::MarkedSecret),
                "{rounds}"
            );
            forget_notes(&primary);
            assert_eq!(
                press(&primary),
                SelectionAnswer::None(NoSelection::MarkedSecret),
                "{rounds}, without the notes"
            );
        }
        // A text without the mark stays one over the same dictations.
        let _plain = owns("kein Passwort", false);
        for round in 0..3 {
            dictation(&primary, &format!("Diktat {round}"));
            wait_until("the text is back", || {
                reads().as_deref() == Some("kein Passwort")
            });
        }
        assert_eq!(text_of(&press(&primary)), Some("kein Passwort"));
        empty();
    }

    // Selected anew between the paste and the put-back: the new selection
    // stays, and the next press takes it, not the one saved before.
    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn a_selection_made_before_the_put_back_stays() {
        let primary = PrimarySelection::default();
        selects("vorher markiert");
        let saved = primary.save();
        primary.write("Das Diktat").unwrap();
        wait_until("the dictation is offered", || {
            reads().as_deref() == Some("Das Diktat")
        });
        selects("neu markiert");
        primary.restore(saved);
        assert_eq!(reads().as_deref(), Some("neu markiert"));
        assert_eq!(text_of(&press(&primary)), Some("neu markiert"));
        empty();
    }

    // DanyWhere's own window said what it has selected: that text is its
    // own until a read brings another one; selected later in another
    // program, the same text is the person's.
    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn the_own_windows_selection_is_forgotten_once_another_one_is_read() {
        let primary = PrimarySelection::default();
        let own = OwnWindowSelection::default();
        own.note("Ein Satz im Fenster");
        selects("Ein Satz im Fenster");
        assert_eq!(
            primary.on_request(&[], &own),
            SelectionAnswer::None(NoSelection::OwnApp)
        );
        selects("im Editor markiert");
        assert_eq!(
            text_of(&primary.on_request(&[], &own)),
            Some("im Editor markiert")
        );
        selects("Ein Satz im Fenster");
        assert_eq!(
            text_of(&primary.on_request(&[], &own)),
            Some("Ein Satz im Fenster")
        );
        empty();
    }

    // A press while PRIMARY holds the dictation brought no other text of
    // the person's: the window's word stays, so its selection is still
    // DanyWhere's own once it is in PRIMARY again.
    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn a_press_on_the_dictation_keeps_the_own_windows_selection() {
        let primary = PrimarySelection::default();
        let own = OwnWindowSelection::default();
        own.note("Ein Satz im Fenster");
        primary.write("Das Diktat im Fenster").unwrap();
        wait_until("the dictation is offered", || {
            reads().as_deref() == Some("Das Diktat im Fenster")
        });
        assert_eq!(
            primary.on_request(&[], &own),
            SelectionAnswer::None(NoSelection::NothingSelected)
        );
        selects("Ein Satz im Fenster");
        assert_eq!(
            primary.on_request(&[], &own),
            SelectionAnswer::None(NoSelection::OwnApp)
        );
        empty();
    }

    // A compositor with data-control's primary selection says so, also
    // with nothing selected.
    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn a_compositor_with_data_control_offers_the_primary_selection() {
        assert!(crate::primary_selection::offered());
        empty();
        assert!(crate::primary_selection::offered());
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn an_empty_primary_selection_is_nothing_selected() {
        let primary = PrimarySelection::default();
        wl_copy(&["--primary", "--clear"], "");
        assert_eq!(
            press(&primary),
            SelectionAnswer::None(NoSelection::NothingSelected)
        );
    }
}
