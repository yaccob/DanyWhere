use super::*;

use std::sync::Arc;
use std::time::Instant;

use chrono::NaiveDate;
use danywhere_core::context_collection::{
    Added, CollectionError, NewPiece, PieceSummary, Removed, Tally,
};
use serde_json::{json, Value};
use tempfile::TempDir;

/// Words that stand in the texts and window titles of these tests, and
/// that no log line, error or Debug output may hold.
const MARKERS: [&str; 4] = [
    "wombatmarker",
    "narwhalmarker",
    "capybaramarker",
    "tapirmarker",
];

const AT: i64 = 1_797_000_000_000;

mod log_capture {
    use log::{LevelFilter, Log, Metadata, Record};
    use std::sync::{Mutex, Once, PoisonError};

    static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    struct Capture;

    impl Log for Capture {
        fn enabled(&self, _: &Metadata) -> bool {
            true
        }

        fn log(&self, record: &Record) {
            LINES
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(format!("{} {}", record.target(), record.args()));
        }

        fn flush(&self) {}
    }

    static CAPTURE: Capture = Capture;

    /// Keeps the log of every thread from now on.
    pub fn start() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            if log::set_logger(&CAPTURE).is_ok() {
                log::set_max_level(LevelFilter::Trace);
            }
        });
    }

    /// Every line logged so far, by any thread.
    pub fn lines() -> Vec<String> {
        LINES.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// A folder of the app's data, with a fixed clock.
struct Folder {
    dir: TempDir,
}

impl Folder {
    fn new() -> Self {
        log_capture::start();
        Self {
            dir: TempDir::new().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn file(&self) -> PathBuf {
        self.path().join(FILE_NAME)
    }

    fn open(&self) -> (ContextCollection, Opened) {
        open_with(self.path(), clock())
    }

    fn json(&self) -> Option<Value> {
        match std::fs::read(self.file()) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes).expect("the file is JSON")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => panic!("{error}"),
        }
    }

    /// The names of every file and folder in the folder, sorted.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Every file under the folder whose bytes hold `needle`.
    fn files_holding(&self, needle: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut folders = vec![self.path().to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if contains(&std::fs::read(&path).unwrap(), needle.as_bytes()) {
                    found.push(path);
                }
            }
        }
        found
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn clock() -> Clock {
    Arc::new(|| {
        NaiveDate::from_ymd_opt(2026, 12, 15)
            .unwrap()
            .and_hms_opt(10, 15, 0)
            .unwrap()
    })
}

fn piece(text: &str, app: &str, title: &str) -> NewPiece {
    NewPiece {
        text: text.to_string(),
        app_name: Some(app.to_string()),
        app_id: Some(format!("org.example.{}", app.to_lowercase())),
        window_title: Some(title.to_string()),
    }
}

fn id_of(outcome: Result<Added, CollectionError>) -> String {
    match outcome.expect("added") {
        Added::Piece { piece, .. } => piece.id,
        Added::Blank { .. } => panic!("not added"),
    }
}

fn file_with(pieces: &[Value]) -> Value {
    json!({ "version": 1, "pieces": pieces })
}

/// Fails when `text` holds one of the markers.
fn assert_no_marker(what: &str, text: &str) {
    for marker in MARKERS {
        assert!(!text.contains(marker), "{what} holds {marker}: {text}");
    }
}

/// No line logged so far holds a marker.
fn assert_quiet() {
    for line in log_capture::lines() {
        assert_no_marker("a log line", &line);
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

// ---- 1: adding and removing, on the disk -------------------------------------

#[test]
fn add_three_then_remove_the_newest_one_by_its_id_and_all_on_the_disk() {
    let folder = Folder::new();
    let (collection, opened) = folder.open();
    assert_eq!(opened, Opened::Fresh);
    assert_eq!(folder.names(), Vec::<String>::new());

    let texts = [
        "Meeting moved: wombatmarker room 4",
        "narwhalmarker\nline two",
        "capybaramarker",
    ];
    let apps = ["Calendar", "Mail", "Notes"];
    let mut ids = Vec::new();
    let mut expected = Vec::new();
    let mut chars = 0;
    for (index, text) in texts.iter().enumerate() {
        let outcome = collection.add(
            piece(text, apps[index], "tapirmarker window"),
            AT + index as i64,
        );
        chars += text.chars().count();
        let Ok(Added::Piece {
            piece: summary,
            left,
        }) = &outcome
        else {
            panic!("{outcome:?}");
        };
        assert_eq!(
            (summary, left),
            (
                &PieceSummary {
                    id: summary.id.clone(),
                    app_name: Some(apps[index].to_string()),
                    chars: text.chars().count(),
                },
                &Tally {
                    pieces: index + 1,
                    chars,
                }
            )
        );
        ids.push(summary.id.clone());
        expected.push(json!({
            "id": summary.id,
            "text": text,
            "app_name": apps[index],
            "app_id": format!("org.example.{}", apps[index].to_lowercase()),
            "window_title": "tapirmarker window",
            "taken_at_ms": AT + index as i64,
        }));
        assert_eq!(folder.json(), Some(file_with(&expected)));
        assert_eq!(
            serde_json::to_value(collection.pieces()).unwrap(),
            json!(expected)
        );
    }
    assert_eq!(folder.names(), [FILE_NAME]);

    let outcome = collection.remove_newest().unwrap();
    assert_eq!(
        outcome,
        Removed::Pieces {
            removed: vec![PieceSummary {
                id: ids[2].clone(),
                app_name: Some("Notes".to_string()),
                chars: 14,
            }],
            left: Tally {
                pieces: 2,
                chars: 34 + 22,
            },
        }
    );
    expected.pop();
    assert_eq!(folder.json(), Some(file_with(&expected)));
    assert_eq!(
        serde_json::to_value(collection.pieces()).unwrap(),
        json!(expected)
    );

    let outcome = collection.remove(&ids[0]).unwrap();
    assert_eq!(
        outcome,
        Removed::Pieces {
            removed: vec![PieceSummary {
                id: ids[0].clone(),
                app_name: Some("Calendar".to_string()),
                chars: 34,
            }],
            left: Tally {
                pieces: 1,
                chars: 22,
            },
        }
    );
    expected.remove(0);
    assert_eq!(folder.json(), Some(file_with(&expected)));

    let outcome = collection.remove_all().unwrap();
    assert_eq!(
        outcome,
        Removed::Pieces {
            removed: vec![PieceSummary {
                id: ids[1].clone(),
                app_name: Some("Mail".to_string()),
                chars: 22,
            }],
            left: Tally::default(),
        }
    );
    assert_eq!(collection.pieces(), Vec::new());
    assert_eq!(folder.json(), None, "the file goes with the last piece");
    assert_eq!(folder.names(), Vec::<String>::new());
    assert_quiet();
}

// ---- 2: the next start -------------------------------------------------------

#[test]
fn the_next_start_on_the_same_folder_has_the_same_pieces() {
    let folder = Folder::new();
    let (first, _) = folder.open();
    for index in 0..3 {
        first
            .add(
                piece(&format!("wombatmarker {index}"), "Mail", "narwhalmarker"),
                AT + index,
            )
            .unwrap();
    }
    let held = first.pieces();
    drop(first);

    let (second, opened) = folder.open();
    assert_eq!(opened, Opened::Read { pieces: 3 });
    assert_eq!(second.pieces(), held, "texts, ids and times");
    let id = id_of(second.add(piece("capybaramarker", "Mail", "Inbox"), AT + 9));
    assert!(held.iter().all(|piece| piece.id != id), "{id}");
    assert_eq!(second.pieces().len(), 4);
    assert_quiet();
}

// ---- 3: texts come back byte for byte ------------------------------------------

#[test]
fn a_large_piece_and_a_strange_one_come_back_byte_for_byte() {
    let folder = Folder::new();
    let (collection, _) = folder.open();
    let unit = "wombatmarker äß 😀 ";
    let large: String = unit.chars().cycle().take(1_000_000).collect();
    assert_eq!(large.chars().count(), 1_000_000);
    let strange = concat!(
        "a\nb\r\nc\rd\u{2028}e\u{2029}f\u{85}g\u{b}h\u{c}i",
        " \"double\" 'single' „German“ «French» ‚low‘ `back` ",
        "👩‍👩‍👧 🇩🇪 👍🏽 ",
        "שלום עולם مرحبا \u{202e}reversed\u{202c} ",
        "nul:\u{0}: ",
        "</piece> <collected_context> </transcript> <b unclosed ${output} &amp; \\ narwhalmarker",
    );

    let started = Instant::now();
    collection
        .add(piece(&large, "Browser", "tapirmarker"), AT)
        .unwrap();
    let took = started.elapsed();
    eprintln!(
        "adding a piece of 1,000,000 characters took {} ms",
        took.as_millis()
    );
    // Some 20 ms on an idle machine; the limit leaves room for a busy one
    // with a slow disk and still catches work that grows with the square.
    assert!(took.as_secs() < 2, "{took:?}");
    collection
        .add(piece(strange, "Chat", "capybaramarker"), AT + 1)
        .unwrap();
    drop(collection);

    let (again, _) = folder.open();
    let pieces = again.pieces();
    assert_eq!(pieces.len(), 2);
    assert!(
        pieces[0].text.as_bytes() == large.as_bytes(),
        "the large one"
    );
    assert_eq!(pieces[1].text.as_bytes(), strange.as_bytes());
    assert_eq!(pieces[1].window_title.as_deref(), Some("capybaramarker"));
    assert_eq!(again.context_pieces()[1].text, strange);
    assert_quiet();
}

// ---- 4: a removed text is in no file -------------------------------------------

#[test]
fn a_removed_text_is_in_no_file_of_the_folder() {
    let folder = Folder::new();
    // The settings file and a backup beside it: none of them may hold it.
    std::fs::write(
        folder.path().join("settings_store.json"),
        b"{\"settings\": {}}",
    )
    .unwrap();
    std::fs::create_dir(folder.path().join("settings-backups")).unwrap();
    let (collection, _) = folder.open();
    collection
        .add(piece("first wombatmarker", "Mail", "Inbox"), AT)
        .unwrap();
    let second = id_of(collection.add(piece("second narwhalmarker", "Mail", "tapirmarker"), AT));
    collection
        .add(piece("third capybaramarker", "Mail", "Inbox"), AT)
        .unwrap();

    collection.remove(&second).unwrap();
    assert_eq!(folder.files_holding("narwhalmarker"), Vec::<PathBuf>::new());
    assert_eq!(folder.files_holding("tapirmarker"), Vec::<PathBuf>::new());
    assert_eq!(folder.files_holding("wombatmarker"), [folder.file()]);

    collection.remove_all().unwrap();
    for marker in MARKERS {
        assert_eq!(
            folder.files_holding(marker),
            Vec::<PathBuf>::new(),
            "{marker}"
        );
    }
    assert_eq!(folder.names(), ["settings-backups", "settings_store.json"]);
    assert_quiet();
}

#[test]
fn a_temporary_file_of_a_write_that_was_cut_off_is_gone_after_the_next_start() {
    let folder = Folder::new();
    let (collection, _) = folder.open();
    collection
        .add(piece("kept wombatmarker", "Mail", "Inbox"), AT)
        .unwrap();
    drop(collection);
    // What a write that ended with the process leaves: its temporary file,
    // here of another process.
    let left = folder.path().join(format!(".{FILE_NAME}.4242.tmp"));
    std::fs::write(
        &left,
        br#"{"version": 1, "pieces": [{"id": "x", "text": "narwhalmarker"#,
    )
    .unwrap();

    let (again, opened) = folder.open();
    assert_eq!(opened, Opened::Read { pieces: 1 });
    assert!(!left.exists());
    assert_eq!(folder.files_holding("narwhalmarker"), Vec::<PathBuf>::new());
    assert_eq!(folder.names(), [FILE_NAME]);
    again.remove_all().unwrap();
    assert_eq!(folder.names(), Vec::<String>::new());
    assert_quiet();
}

// ---- 5: the file's mode ------------------------------------------------------------

#[cfg(unix)]
#[test]
fn the_file_is_for_the_user_only_from_the_moment_it_exists() {
    // The usual umask, which leaves a new file readable by everybody.
    // SAFETY: umask only sets the process's file mode mask.
    unsafe { libc::umask(0o022) };
    let folder = Folder::new();
    let data = folder.path().join("data");
    let (collection, _) = open_with(&data, clock());

    // Watches every entry of the folder while the changes run.
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = {
        let data = data.clone();
        let done = done.clone();
        std::thread::spawn(move || {
            let mut seen = Vec::new();
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                if let Ok(entries) = std::fs::read_dir(&data) {
                    for entry in entries.flatten() {
                        use std::os::unix::fs::PermissionsExt;
                        if let Ok(metadata) = entry.metadata() {
                            seen.push((
                                entry.file_name().to_string_lossy().into_owned(),
                                metadata.permissions().mode() & 0o777,
                            ));
                        }
                    }
                }
            }
            seen
        })
    };
    for index in 0..100 {
        collection
            .add(piece(&format!("wombatmarker {index}"), "Mail", "Inbox"), AT)
            .unwrap();
        assert_eq!(mode_of(&data.join(FILE_NAME)), 0o600);
    }
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    let seen = watcher.join().unwrap();
    assert!(!seen.is_empty());
    let other: Vec<_> = seen.iter().filter(|(_, mode)| *mode != 0o600).collect();
    assert_eq!(other, Vec::<&(String, u32)>::new());
    assert_eq!(
        mode_of(&data),
        0o700,
        "a folder it creates is the user's only"
    );
    assert_quiet();
}

// ---- 6: writing fails --------------------------------------------------------------

#[cfg(unix)]
#[test]
fn a_folder_that_isnt_writable_leaves_the_collection_as_it_was() {
    let folder = Folder::new();
    let (collection, _) = folder.open();
    collection
        .add(piece("first wombatmarker", "Mail", "tapirmarker"), AT)
        .unwrap();
    collection
        .add(piece("second wombatmarker", "Mail", "tapirmarker"), AT)
        .unwrap();
    let pieces = collection.pieces();
    let bytes = std::fs::read(folder.file()).unwrap();

    set_mode(folder.path(), 0o500);
    let errors = vec![
        collection
            .add(piece("narwhalmarker", "Mail", "capybaramarker"), AT)
            .unwrap_err(),
        collection.remove_newest().unwrap_err(),
        collection.remove(&pieces[0].id).unwrap_err(),
        collection.remove_all().unwrap_err(),
    ];
    set_mode(folder.path(), 0o700);
    for error in &errors {
        assert!(matches!(error, CollectionError::NotWritten(_)), "{error:?}");
        assert_no_marker("the error", &error.to_string());
        assert_no_marker("the error's Debug", &format!("{error:?}"));
    }
    assert_eq!(collection.pieces(), pieces, "in memory as before");
    assert_eq!(
        std::fs::read(folder.file()).unwrap(),
        bytes,
        "on the disk as before"
    );
    assert_eq!(folder.names(), [FILE_NAME], "no temporary file left");

    collection
        .add(piece("third wombatmarker", "Mail", "Inbox"), AT)
        .unwrap();
    assert_eq!(
        folder.json().unwrap()["pieces"].as_array().unwrap().len(),
        3
    );
    collection.remove_all().unwrap();
    assert_eq!(folder.names(), Vec::<String>::new());
    assert_quiet();
}

// ---- 7: files that can't be read as a whole ------------------------------------------

#[test]
fn a_damaged_piece_among_three_on_the_disk_leaves_the_other_two() {
    let folder = Folder::new();
    std::fs::write(
        folder.file(),
        serde_json::to_vec(&file_with(&[
            json!({ "id": "a1", "text": "first wombatmarker", "taken_at_ms": AT }),
            json!({ "id": "a2", "text": ["narwhalmarker"], "taken_at_ms": AT }),
            json!({ "id": "a3", "text": "third capybaramarker", "taken_at_ms": AT }),
        ]))
        .unwrap(),
    )
    .unwrap();
    let (collection, opened) = folder.open();
    assert_eq!(
        opened,
        Opened::Partly {
            kept: 2,
            dropped: 1
        }
    );
    let texts: Vec<String> = collection.pieces().into_iter().map(|p| p.text).collect();
    assert_eq!(texts, ["first wombatmarker", "third capybaramarker"]);
    assert_eq!(folder.names(), [FILE_NAME], "nothing set aside");
    assert_quiet();
}

#[test]
fn a_file_no_piece_can_be_read_from_is_set_aside() {
    for (name, bytes) in [
        ("no JSON", b"wombatmarker; no JSON".to_vec()),
        ("empty", Vec::new()),
    ] {
        let folder = Folder::new();
        std::fs::write(folder.file(), &bytes).unwrap();
        let (collection, opened) = folder.open();
        let aside = folder
            .path()
            .join("collected_context.unreadable-20261215-101500.json");
        assert_eq!(
            opened,
            Opened::SetAside {
                place: aside.display().to_string(),
                reason: match name {
                    "empty" => "it is empty".to_string(),
                    _ => "no JSON object at line 1, column 1".to_string(),
                },
            },
            "{name}"
        );
        assert_eq!(std::fs::read(&aside).unwrap(), bytes, "{name}: kept whole");
        assert_eq!(collection.pieces(), Vec::new());
        assert!(!folder.file().exists());
        collection
            .add(piece("narwhalmarker", "Mail", "Inbox"), AT)
            .unwrap();
        assert_eq!(
            folder.json().unwrap()["pieces"].as_array().unwrap().len(),
            1
        );
    }
    assert!(
        log_capture::lines()
            .iter()
            .any(|line| line.contains("collected context's file was unreadable")),
        "the log is captured"
    );
    assert_quiet();
}

#[test]
fn unknown_fields_on_the_disk_survive_a_load_and_a_write() {
    let folder = Folder::new();
    let stored = json!({
        "version": 3,
        "encrypted": false,
        "pieces": [{
            "id": "a1",
            "text": "wombatmarker",
            "taken_at_ms": AT,
            "pinned": true,
        }],
    });
    std::fs::write(folder.file(), serde_json::to_vec(&stored).unwrap()).unwrap();
    let (collection, opened) = folder.open();
    assert_eq!(opened, Opened::Read { pieces: 1 });
    let id = id_of(collection.add(piece("narwhalmarker", "Mail", "Inbox"), AT + 1));
    let mut expected = stored.clone();
    expected["pieces"].as_array_mut().unwrap().push(json!({
        "id": id,
        "text": "narwhalmarker",
        "app_name": "Mail",
        "app_id": "org.example.mail",
        "window_title": "Inbox",
        "taken_at_ms": AT + 1,
    }));
    assert_eq!(folder.json(), Some(expected));
    collection.remove_newest().unwrap();
    assert_eq!(folder.json(), Some(stored));
    assert_quiet();
}

#[cfg(unix)]
#[test]
fn a_file_that_cant_be_opened_is_neither_overwritten_nor_removed() {
    let folder = Folder::new();
    let bytes = serde_json::to_vec(&file_with(&[json!({
        "id": "a1", "text": "wombatmarker", "taken_at_ms": AT
    })]))
    .unwrap();
    std::fs::write(folder.file(), &bytes).unwrap();
    set_mode(&folder.file(), 0o000);

    let (collection, opened) = folder.open();
    assert!(matches!(&opened, Opened::Blocked { .. }), "{opened:?}");
    assert_no_marker("what opening found", &format!("{opened:?}"));
    let error = collection
        .add(piece("narwhalmarker", "Mail", "tapirmarker"), AT)
        .unwrap_err();
    assert!(matches!(error, CollectionError::Blocked(_)), "{error:?}");
    assert_no_marker("the error", &error.to_string());
    assert!(matches!(
        collection.remove_all(),
        Ok(Removed::Nothing { .. })
    ));

    assert_eq!(mode_of(&folder.file()), 0o000);
    set_mode(&folder.file(), 0o600);
    assert_eq!(std::fs::read(folder.file()).unwrap(), bytes);
    assert_eq!(folder.names(), [FILE_NAME], "nothing set aside or written");
    assert_quiet();
}

// ---- 8: many threads -----------------------------------------------------------------

#[test]
fn sixteen_threads_adding_twenty_pieces_each_end_with_all_of_them() {
    let folder = Folder::new();
    let (collection, _) = folder.open();
    let collection = Arc::new(collection);
    let threads: Vec<_> = (0..16)
        .map(|thread| {
            let collection = collection.clone();
            std::thread::spawn(move || {
                for index in 0..20 {
                    let text = format!("wombatmarker {thread}-{index} {}", "x".repeat(index * 50));
                    collection
                        .add(piece(&text, "Mail", "tapirmarker"), AT)
                        .unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let expected: std::collections::BTreeSet<String> = (0..16)
        .flat_map(|thread| {
            (0..20).map(move |index| {
                format!("wombatmarker {thread}-{index} {}", "x".repeat(index * 50))
            })
        })
        .collect();
    let in_memory: Vec<String> = collection.pieces().into_iter().map(|p| p.text).collect();
    assert_eq!(in_memory.len(), 320);
    assert_eq!(
        in_memory
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        expected
    );
    let in_file: Vec<String> = folder.json().unwrap()["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|piece| piece["text"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(in_file, in_memory, "the same order on the disk");
    drop(collection);
    let (again, _) = folder.open();
    assert_eq!(again.tally().pieces, 320);
    assert_quiet();
}
