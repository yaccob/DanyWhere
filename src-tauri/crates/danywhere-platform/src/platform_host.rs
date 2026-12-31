//! DanyWhere: what the platform adapters ask of the app that runs them
//! (strand A4 of the backend rework). The adapters (`clipboard`,
//! `paste_tx`, `input`, `input_method`, `selected_text`, `insert_service`)
//! no longer look things up in the `AppHandle`: they get a [`Host`] and ask
//! it for the main thread, the shared Enigo, the clipboard, the settings
//! and the app's identity, and hand it what only the app can do with a
//! result (the overlay, a service call's answer). The app implements it on
//! its `AppSide` (`app_ports::platform`); tests use [`testing::FakeHost`].

use std::sync::Arc;

pub use crate::clipboard_restore::PendingRestore;
use crate::input::EnigoState;
#[cfg(target_os = "macos")]
use crate::insert_service::ServiceKind;
use danywhere_core::settings_access::SettingsAccess;

/// An image on the clipboard: RGBA pixels, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardImage {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The app as the platform adapters see it. Its settings come through
/// [`SettingsAccess`], so every change takes the settings' one write path.
pub trait PlatformHost: SettingsAccess + Send + Sync {
    /// Runs `task` on the main thread (macOS's TIS and AppKit calls need
    /// it), inline when called there.
    fn run_on_main_thread(&self, task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), String>;

    /// The shared Enigo, once the app made one (`input::EnigoState`); none
    /// without Accessibility.
    fn enigo(&self) -> Option<&EnigoState>;

    /// The text on the clipboard.
    fn clipboard_read_text(&self) -> Result<String, String>;
    /// Puts `text` on the clipboard.
    fn clipboard_write_text(&self, text: &str) -> Result<(), String>;
    /// The image on the clipboard.
    fn clipboard_read_image(&self) -> Result<ClipboardImage, String>;
    /// Puts `image` on the clipboard.
    fn clipboard_write_image(&self, image: &ClipboardImage) -> Result<(), String>;
    /// Empties the clipboard.
    fn clipboard_clear(&self) -> Result<(), String>;
    /// Whether the clipboard holds nothing at all, in no format: `Ok(true)`
    /// when it is empty, `Ok(false)` when it holds something, whether
    /// DanyWhere can read that or not (a copied file, a format of one app
    /// only). `Err` when the platform can't tell.
    fn clipboard_is_empty(&self) -> Result<bool, String>;
    /// The marks on what the clipboard holds (`clipboard_probe`): a
    /// password manager marks a copied password so that clipboard managers
    /// and the clipboard history skip it (macOS: the types of
    /// nspasteboard.org; Windows: the formats that keep it out of monitors,
    /// Win+V and the cloud clipboard). None on Linux, where KDE's mark comes
    /// back as one of the whole clipboard's targets instead. None where they
    /// couldn't be read (macOS: AppKit raised an exception; Windows: another
    /// program holds the clipboard open), which never counts as unmarked.
    fn clipboard_marks(&self) -> Option<Vec<String>>;
    /// The marks a text goes back with whose marks couldn't be read
    /// (`clipboard_marks`), so that clipboard managers and the history skip
    /// it as they would a password (`clipboard_probe::keep_out_marks`).
    fn clipboard_keep_out_marks(&self) -> Vec<String> {
        crate::clipboard_probe::keep_out_marks()
    }
    /// Whether what the clipboard holds carries such a mark
    /// (`clipboard_marks`); none where that can't be told.
    fn clipboard_concealed(&self) -> Option<bool> {
        self.clipboard_marks().map(|marks| !marks.is_empty())
    }
    /// The program that holds the clipboard now (Windows: the process of
    /// its owner window); unknown where the platform doesn't say.
    fn clipboard_owner(&self) -> danywhere_core::selection_request::automation::ClipboardOwner {
        danywhere_core::selection_request::automation::ClipboardOwner::Unknown
    }
    /// Puts `text` on the clipboard with `marks` (from `clipboard_marks`);
    /// without marks as `clipboard_write_text` does.
    fn clipboard_write_marked_text(&self, text: &str, marks: &[String]) -> Result<(), String>;
    /// Everything on the clipboard, every item with every type
    /// (`clipboard_snapshot`), where the platform can read it and does so
    /// within its limits; None where it can't (GNOME on Wayland) and when a
    /// limit is passed, and the paste saves text or an image instead.
    fn clipboard_snapshot(&self) -> Option<crate::clipboard_snapshot::ClipboardSnapshot> {
        None
    }
    /// Puts a snapshot back, replacing what the clipboard holds.
    fn clipboard_restore_snapshot(
        &self,
        _snapshot: &crate::clipboard_snapshot::ClipboardSnapshot,
    ) -> Result<(), String> {
        Err("this platform doesn't save the whole clipboard".into())
    }
    /// Puts a dictation on the clipboard that is only there to be inserted
    /// and not to stay: marked so that clipboard managers and the
    /// clipboard's history skip it (macOS, Windows, Linux where the whole
    /// clipboard is saved), and kept on this computer where the platform has
    /// such a thing (macOS; Windows: out of the cloud clipboard). Plain text
    /// where it has not.
    fn clipboard_write_transient_text(&self, text: &str) -> Result<(), String> {
        self.clipboard_write_text(text)
    }
    /// A count that moves whenever anything is put on the clipboard, by
    /// any program (macOS: the pasteboard's `changeCount`, Windows: the
    /// clipboard's sequence number, 0 until the first copy after the sign-in;
    /// Linux: the number of DanyWhere's own offer while it holds the
    /// clipboard, 0 once another program took it); a paste reads in it
    /// whether the dictation is still what the clipboard holds. None where
    /// the platform has no such count (GNOME on Wayland) or refuses it
    /// (Windows).
    fn clipboard_change_count(&self) -> Option<i64>;
    /// Where a paste keeps the clipboard it puts back once the app in
    /// front could pick up the dictation (`clipboard_restore`). None where
    /// the app keeps none: the paste then puts it back right away.
    fn pending_restore(&self) -> Option<&PendingRestore>;
    /// What DanyWhere wrote on the primary selection last, and the arboard
    /// `Clipboard` it writes there through, kept by the app for the life of
    /// the process (`primary_selection`). None where the host keeps none:
    /// a paste then notes it for itself alone.
    #[cfg(target_os = "linux")]
    fn primary_selection(
        &self,
    ) -> Option<std::sync::Arc<crate::primary_selection::PrimarySelection>> {
        None
    }

    /// The app's bundle identifier (`tauri.conf.json`), e.g.
    /// `com.yaccob.danywhere`.
    fn app_identifier(&self) -> String;

    /// The keys DanyWhere sent itself and hasn't heard back from
    /// (`danywhere_core::own_keys`): a key [`crate::own_keys_out::send`]
    /// sends past shortcuts that stepped aside is written there first, so
    /// no shortcut takes it for the person's if it still comes back.
    fn own_keys(&self) -> Option<danywhere_core::own_keys::OwnKeys>;

    /// The ways a key press leaves the app now, in the order they are tried:
    /// the paste keys' and the keys after a text alike
    /// (`own_keys_out::own_key_ways`: on Linux the tools the desktop has
    /// and Enigo last, elsewhere Enigo).
    fn key_ways(&self) -> Vec<danywhere_core::own_keys::KeyWay> {
        crate::own_keys_out::own_key_ways()
    }

    /// Whether the shortcuts hear the modifiers of the keys DanyWhere sends
    /// by one of `ways` as the person's
    /// (`Reach::modifiers_heard`: handy-keys on Linux with dotool or
    /// ydotool among the ways).
    fn own_modifiers_heard(&self, ways: &[danywhere_core::own_keys::KeyWay]) -> bool {
        danywhere_core::own_keys::Reach::modifiers_heard(
            danywhere_core::settings_access::read(self).keyboard_implementation,
            danywhere_core::append_text::KeyPlatform::current(),
            ways,
        )
    }

    /// How the keys DanyWhere sends by the first of `ways` that takes them
    /// reach the application now: by the stored shortcut backend on this
    /// system and those ways (`Reach::of_ways`), and taken while macOS's
    /// Secure Input is on. The app also counts the Carbon hot keys
    /// handy-keys' fallback still holds.
    fn own_key_reach(
        &self,
        ways: &[danywhere_core::own_keys::KeyWay],
    ) -> danywhere_core::own_keys::Reach {
        danywhere_core::own_keys::Reach::of_ways(
            danywhere_core::settings_access::read(self).keyboard_implementation,
            danywhere_core::append_text::KeyPlatform::current(),
            ways,
        )
        .with_carbon_hot_keys(crate::secure_input::is_enabled_now())
    }

    /// Which key of the keyboard a combination means for the stored shortcut
    /// backend (`danywhere_core::key_combo::keys_here`). The app knows the
    /// keyboard; without it, none can be read.
    fn keys_here(&self) -> danywhere_core::key_combo::keys_here::KeysHere {
        danywhere_core::key_combo::keys_here::KeysHere::new(
            danywhere_core::append_text::KeyPlatform::current(),
            danywhere_core::settings_access::read(self).keyboard_implementation,
            None,
        )
    }

    /// The shortcuts registered now, as they step aside for a key of
    /// DanyWhere's (`danywhere_core::own_keys::StepAside`). Without the
    /// app's shortcuts, nothing can.
    fn step_aside(&self) -> Box<dyn danywhere_core::own_keys::StepAside + '_> {
        Box::new(danywhere_core::own_keys::CannotStepAside(
            "no shortcuts to step aside",
        ))
    }

    /// Runs `wait`, which waits until the person lets go of a key, however
    /// long: what counts how long a dictation's end takes leaves that out
    /// (`end_run::DeliveryTurn::while_a_key_is_held`).
    fn while_a_key_is_held(&self, wait: &mut dyn FnMut()) {
        wait();
    }

    /// The place in front now, as a text goes in there and a key after it
    /// is compared with it (`own_keys_out::front_window`).
    fn front_window(&self) -> Option<danywhere_core::own_keys::FrontWindow> {
        crate::own_keys_out::front_window()
    }

    /// Whether a shortcut registered now would hear DanyWhere's `key`,
    /// asked on the main thread, where nothing can step aside
    /// (`own_keys_out::send_on_main_thread`): never waiting for a lock;
    /// `None` where that can't be told now. Without the app's shortcuts,
    /// it can't be told.
    fn shortcuts_on_key(&self, _key: danywhere_core::append_text::AppendKey) -> Option<bool> {
        None
    }

    /// What came of DanyWhere's keys after a text: the app tells the person
    /// of keys that weren't sent.
    fn own_keys_sent(&self, sent: &Result<(), danywhere_core::own_keys::Unsent>) {
        if let Err(unsent) = sent {
            log::warn!("{unsent}");
        }
    }

    /// Answers a call of one of DanyWhere's services (`insert_service`):
    /// the text to insert, or `None`. `pump` lets the main thread's other
    /// work run while the answer waits for a dictation. The services exist
    /// on macOS only.
    #[cfg(target_os = "macos")]
    fn answer_service(&self, kind: ServiceKind, pump: &mut dyn FnMut()) -> Option<String>;
}

/// The host the adapters keep and hand on to their threads.
pub type Host = Arc<dyn PlatformHost>;

/// Fakes of this module's port, for tests here and elsewhere.
#[cfg(test)]
pub mod testing {
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::{ClipboardImage, Host, PendingRestore, PlatformHost};
    use crate::input::EnigoState;
    #[cfg(target_os = "macos")]
    use crate::insert_service::ServiceKind;
    use danywhere_core::append_text::AppendKey;
    use danywhere_core::own_keys::{Going, StepAside};
    use danywhere_core::settings::testing::MemoryFile;
    use danywhere_core::settings::{AppSettings, SettingsFile};
    use danywhere_core::settings_access::SettingsAccess;

    /// What the fake clipboard holds.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub enum Clip {
        #[default]
        Empty,
        Text(String),
        Image(ClipboardImage),
        /// Something DanyWhere reads neither as text nor as an image, such
        /// as a file copied in the Finder or Explorer: every read fails.
        Unreadable(String),
        /// Text with marks of nspasteboard.org, such as a password a
        /// password manager copied as concealed.
        MarkedText {
            text: String,
            marks: Vec<String>,
        },
        /// Several items with every type, as `clipboard_snapshot` reads them.
        Items(crate::clipboard_snapshot::ClipboardSnapshot),
        /// A dictation that is only there to be inserted (the transient marks).
        TransientText(String),
    }

    /// A host with its settings in memory, a clipboard of its own, no
    /// Enigo, and the main thread being the calling one.
    pub struct FakeHost {
        pub settings: MemoryFile,
        pub clipboard: Mutex<Clip>,
        /// Whether the platform can tell an empty clipboard (as macOS,
        /// Windows and Linux mostly can, GNOME's Wayland not); without,
        /// `clipboard_is_empty` fails.
        pub tells_empty: bool,
        /// Every write to the clipboard, in order.
        pub clipboard_writes: Mutex<Vec<Clip>>,
        /// Whether the platform counts the clipboard's changes (as macOS,
        /// Windows and Linux mostly do, GNOME's Wayland not); without,
        /// `clipboard_change_count` says none.
        pub counts_changes: bool,
        /// Whether that count is Windows' sequence number, read as the app
        /// reads it there (`clipboard_probe::count_of_sequence`): 0 until
        /// something was copied since the sign-in.
        pub counts_as_windows: bool,
        /// The clipboard's change count: one more with every write.
        pub changes: AtomicI64,
        /// Whether the clipboard's marks can be read
        /// (`PlatformHost::clipboard_concealed`).
        pub marks_readable: bool,
        /// The program that holds the clipboard: unknown after every
        /// write, as after a write without an owner window.
        pub owner: Mutex<danywhere_core::selection_request::automation::ClipboardOwner>,
        /// Whether the platform saves the whole clipboard (macOS, Windows,
        /// Linux but GNOME's Wayland).
        pub snapshots: bool,
        /// Whether reading the whole clipboard passes its limits.
        pub snapshot_hangs: std::sync::atomic::AtomicBool,
        /// The clipboard a paste puts back later (`clipboard_restore`).
        pub pending: PendingRestore,
        /// The answer every service call gets.
        pub answer: Option<String>,
        /// The keys sent (`PlatformHost::own_keys`).
        pub own_keys: danywhere_core::own_keys::OwnKeys,
        /// Runs once, right after the next read of the change count: what
        /// happens between a restore's look at the clipboard and its write.
        #[allow(clippy::type_complexity)]
        pub after_change_count: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        /// What came of the keys after each text, in order
        /// (`PlatformHost::own_keys_sent`).
        pub keys_told: Mutex<Vec<Result<(), danywhere_core::own_keys::Unsent>>>,
        /// Whether the person holds a shortcut's key that has the whole
        /// keyboard.
        pub person_holds: AtomicBool,
        /// How often that was asked.
        pub holds_asked: AtomicUsize,
        /// What `PlatformHost::front_window` answers; `None` without one.
        #[allow(clippy::type_complexity)]
        pub front:
            Mutex<Option<Box<dyn FnMut() -> Option<danywhere_core::own_keys::FrontWindow> + Send>>>,
    }

    impl FakeHost {
        /// The marks a text whose marks couldn't be read goes back with.
        pub const KEEP_OUT: [&'static str; 1] = ["fake.keep-out"];

        /// A host whose settings are `settings`.
        pub fn with_settings(settings: &AppSettings) -> Self {
            Self {
                settings: MemoryFile::holding(serde_json::to_value(settings).unwrap()),
                clipboard: Mutex::new(Clip::Empty),
                tells_empty: true,
                clipboard_writes: Mutex::new(Vec::new()),
                counts_changes: true,
                counts_as_windows: false,
                changes: AtomicI64::new(0),
                marks_readable: true,
                owner: Mutex::new(
                    danywhere_core::selection_request::automation::ClipboardOwner::Unknown,
                ),
                snapshots: false,
                snapshot_hangs: std::sync::atomic::AtomicBool::new(false),
                pending: PendingRestore::default(),
                answer: None,
                own_keys: Default::default(),
                after_change_count: Mutex::new(None),
                keys_told: Mutex::new(Vec::new()),
                person_holds: AtomicBool::new(false),
                holds_asked: AtomicUsize::new(0),
                front: Mutex::new(None),
            }
        }

        /// The same, as the [`Host`] the adapters take, with `fake` kept to
        /// look at.
        pub fn host(self) -> (Arc<FakeHost>, Host) {
            let fake = Arc::new(self);
            let host: Host = fake.clone();
            (fake, host)
        }

        /// What the clipboard holds now.
        pub fn clip(&self) -> Clip {
            self.clipboard.lock().unwrap().clone()
        }

        fn put(&self, clip: Clip) {
            *self.owner.lock().unwrap() =
                danywhere_core::selection_request::automation::ClipboardOwner::Unknown;
            *self.clipboard.lock().unwrap() = clip.clone();
            self.clipboard_writes.lock().unwrap().push(clip);
            self.changes.fetch_add(1, Ordering::SeqCst);
        }

        /// Puts `clip` on the clipboard as another program would, such as
        /// the user copying something.
        pub fn copy(&self, clip: Clip) {
            self.put(clip);
        }

        /// The same, by the program `app_id`.
        pub fn copy_from(&self, app_id: &str, clip: Clip) {
            self.put(clip);
            *self.owner.lock().unwrap() =
                danywhere_core::selection_request::automation::ClipboardOwner::Program {
                    app_id: app_id.to_string(),
                    app_name: app_id.trim_end_matches(".exe").to_string(),
                    own: false,
                    frame: None,
                };
        }
    }

    /// The memory file, lent.
    struct Lent<'a>(&'a MemoryFile);

    impl SettingsFile for Lent<'_> {
        fn read(&self) -> Option<serde_json::Value> {
            self.0.read()
        }
        fn write(&self, value: serde_json::Value) {
            self.0.write(value);
        }
    }

    impl SettingsAccess for FakeHost {
        fn settings_file(&self) -> Box<dyn SettingsFile + '_> {
            Box::new(Lent(&self.settings))
        }
    }

    /// The shortcuts of a [`FakeHost`]: none can step aside.
    struct Aside<'a>(&'a FakeHost);

    impl StepAside for Aside<'_> {
        fn held(&mut self, _going: Going) -> bool {
            let holds = self.0.person_holds.load(Ordering::SeqCst);
            self.0.holds_asked.fetch_add(1, Ordering::SeqCst);
            holds
        }
        fn take_off(&mut self, _key: AppendKey) -> Result<bool, String> {
            Err("no shortcuts to step aside".into())
        }
        fn put_back(&mut self) {}
    }

    impl PlatformHost for FakeHost {
        fn step_aside(&self) -> Box<dyn StepAside + '_> {
            Box::new(Aside(self))
        }

        fn run_on_main_thread(
            &self,
            task: Box<dyn FnOnce() + Send + 'static>,
        ) -> Result<(), String> {
            task();
            Ok(())
        }

        fn enigo(&self) -> Option<&EnigoState> {
            None
        }

        fn clipboard_read_text(&self) -> Result<String, String> {
            match self.clip() {
                Clip::Text(text) | Clip::MarkedText { text, .. } | Clip::TransientText(text) => {
                    Ok(text)
                }
                Clip::Items(snapshot) => snapshot
                    .items
                    .iter()
                    .flatten()
                    .find(|(kind, _)| kind == "public.utf8-plain-text")
                    .map(|(_, data)| String::from_utf8_lossy(data).into_owned())
                    .ok_or_else(|| "no text on the clipboard".to_string()),
                _ => Err("no text on the clipboard".into()),
            }
        }

        fn clipboard_write_text(&self, text: &str) -> Result<(), String> {
            self.put(Clip::Text(text.to_string()));
            Ok(())
        }

        fn clipboard_read_image(&self) -> Result<ClipboardImage, String> {
            match self.clip() {
                Clip::Image(image) => Ok(image),
                _ => Err("no image on the clipboard".into()),
            }
        }

        fn clipboard_write_image(&self, image: &ClipboardImage) -> Result<(), String> {
            self.put(Clip::Image(image.clone()));
            Ok(())
        }

        fn clipboard_clear(&self) -> Result<(), String> {
            self.put(Clip::Empty);
            Ok(())
        }

        fn clipboard_is_empty(&self) -> Result<bool, String> {
            if !self.tells_empty {
                return Err("this platform can't tell an empty clipboard".into());
            }
            Ok(self.clip() == Clip::Empty)
        }

        fn clipboard_marks(&self) -> Option<Vec<String>> {
            if !self.marks_readable {
                return None;
            }
            Some(match self.clip() {
                Clip::MarkedText { marks, .. } => marks,
                _ => Vec::new(),
            })
        }

        fn clipboard_keep_out_marks(&self) -> Vec<String> {
            Self::KEEP_OUT.iter().map(|mark| mark.to_string()).collect()
        }

        fn clipboard_owner(&self) -> danywhere_core::selection_request::automation::ClipboardOwner {
            self.owner.lock().unwrap().clone()
        }

        fn clipboard_write_marked_text(&self, text: &str, marks: &[String]) -> Result<(), String> {
            if marks.is_empty() {
                return self.clipboard_write_text(text);
            }
            self.put(Clip::MarkedText {
                text: text.to_string(),
                marks: marks.to_vec(),
            });
            Ok(())
        }

        fn clipboard_snapshot(&self) -> Option<crate::clipboard_snapshot::ClipboardSnapshot> {
            use crate::clipboard_snapshot::ClipboardSnapshot;
            if !self.snapshots || self.snapshot_hangs.load(Ordering::SeqCst) {
                return None;
            }
            match self.clip() {
                Clip::Empty => Some(ClipboardSnapshot::default()),
                Clip::Items(snapshot) => Some(snapshot),
                Clip::Text(text) => Some(ClipboardSnapshot {
                    items: vec![vec![("public.utf8-plain-text".into(), text.into_bytes())]],
                }),
                _ => None,
            }
        }

        fn clipboard_restore_snapshot(
            &self,
            snapshot: &crate::clipboard_snapshot::ClipboardSnapshot,
        ) -> Result<(), String> {
            self.put(if snapshot.is_empty() {
                Clip::Empty
            } else {
                Clip::Items(snapshot.clone())
            });
            Ok(())
        }

        fn clipboard_write_transient_text(&self, text: &str) -> Result<(), String> {
            // Only where the platform marks (where it saves the whole
            // clipboard); elsewhere the default: plain text.
            self.put(if self.snapshots {
                Clip::TransientText(text.to_string())
            } else {
                Clip::Text(text.to_string())
            });
            Ok(())
        }

        fn clipboard_change_count(&self) -> Option<i64> {
            let changes = self.changes.load(Ordering::SeqCst);
            let count = if self.counts_as_windows {
                crate::clipboard_probe::count_of_sequence(changes as u32, false)
            } else {
                self.counts_changes.then_some(changes)
            };
            let hook = self.after_change_count.lock().unwrap().take();
            if let Some(hook) = hook {
                hook();
            }
            count
        }

        fn pending_restore(&self) -> Option<&PendingRestore> {
            Some(&self.pending)
        }

        fn app_identifier(&self) -> String {
            "com.example.danywhere-test".into()
        }

        /// Enigo only, which the fake host doesn't have: no test runs a
        /// key tool of the machine it runs on.
        fn key_ways(&self) -> Vec<danywhere_core::own_keys::KeyWay> {
            vec![danywhere_core::own_keys::KeyWay::Enigo]
        }

        fn own_keys(&self) -> Option<danywhere_core::own_keys::OwnKeys> {
            Some(self.own_keys.clone())
        }

        fn own_keys_sent(&self, sent: &Result<(), danywhere_core::own_keys::Unsent>) {
            self.keys_told.lock().unwrap().push(sent.clone());
        }

        fn front_window(&self) -> Option<danywhere_core::own_keys::FrontWindow> {
            self.front
                .lock()
                .unwrap()
                .as_mut()
                .and_then(|front| front())
        }

        #[cfg(target_os = "macos")]
        fn answer_service(&self, _kind: ServiceKind, _pump: &mut dyn FnMut()) -> Option<String> {
            self.answer.clone()
        }
    }
}
