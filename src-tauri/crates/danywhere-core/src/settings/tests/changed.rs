//! A stored change of the settings is told to the file's
//! `SettingsFile::changed` once the lock of `update` is let go.

use super::super::testing::MemoryFile;
use super::super::*;

/// A file that notes each call of `changed` and, at the first, whether a
/// change of the settings can start there (it can't while the lock of
/// `update` is held on this thread).
#[derive(Default)]
struct HearsChanges {
    file: MemoryFile,
    changed: std::sync::Mutex<Vec<Result<(), String>>>,
}

impl SettingsFile for HearsChanges {
    fn read(&self) -> Option<serde_json::Value> {
        self.file.read()
    }

    fn write(&self, value: serde_json::Value) {
        self.file.write(value);
    }

    fn changed(&self) {
        let first = self.changed.lock().unwrap().is_empty();
        let nested = if first {
            // Marks the call before the nested change calls again.
            self.changed.lock().unwrap().push(Ok(()));
            update(self, |settings| {
                settings.history_limit = 7;
                Ok(())
            })
            .map(|_| ())
        } else {
            Ok(())
        };
        let mut calls = self.changed.lock().unwrap();
        if first {
            calls[0] = nested;
        } else {
            calls.push(Ok(()));
        }
    }
}

/// Every stored change is told once, after the lock is let go, so whoever
/// hears it (the tray's and the footer's line of where words go) may read
/// and change the settings; a change that fails stores and tells nothing.
#[test]
fn a_stored_change_is_told_after_the_lock_is_let_go() {
    let file = HearsChanges::default();
    update(&file, |settings| {
        settings.post_process_provider_id = "openai".to_string();
        Ok(())
    })
    .unwrap();
    let calls = file.changed.lock().unwrap().clone();
    assert_eq!(
        calls,
        vec![Ok(()), Ok(())],
        "told once for the change and once for the change made where it was told"
    );
    assert_eq!(load(&file).history_limit, 7);

    let refused = update(&file, |_| Err("no".to_string()));
    assert!(refused.is_err());
    assert_eq!(
        file.changed.lock().unwrap().len(),
        2,
        "a failed change isn't told"
    );
}
