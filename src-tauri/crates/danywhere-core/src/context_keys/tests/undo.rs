//! "Undo" beside what a press removed, and in the tray.

use super::*;
use crate::context_collection::undo::UNDO_FOR;
use crate::context_keys::tray::{tray_undos, MENU_UNDOS};

/// How long a press's notice stays: with "Undo" as long as that works.
pub(super) fn time_of(notice: &CollectedNotice) -> Duration {
    match notice {
        CollectedNotice::Removed { .. }
        | CollectedNotice::RemovedAll { .. }
        | CollectedNotice::Cleared { .. } => UNDO_FOR,
        _ => press::NOTICE_TIME,
    }
}

fn with_pieces() -> FakeHost {
    let host = FakeHost::new().answering(vec![
        selected("eins", Some("Mail")),
        selected("zwei", None),
        selected("drei", Some("Notes")),
    ]);
    for key in [ContextKey::Add, ContextKey::AddToText, ContextKey::Add] {
        press(key, &host);
    }
    host.shown();
    host.told();
    host
}

fn removals(host: &FakeHost) -> Vec<u32> {
    let held = host.collection.as_ref().expect("one").removed_lately();
    held.into_iter().map(|held| held.removal).collect()
}

#[test]
fn every_removing_key_can_be_taken_back_from_the_overlay_and_the_tray() {
    for key in [
        ContextKey::RemoveNewest,
        ContextKey::ClearText,
        ContextKey::ClearContext,
        ContextKey::RemoveAll,
    ] {
        let host = Arc::new(with_pieces());
        let before = host.pieces();
        let keys = ContextKeys::start(host.clone());
        keys.press(key);
        assert!(keys.flush(Duration::from_secs(10)));
        let gone = before.len() - host.pieces().len();
        assert!(gone > 0, "{key:?}");
        let held = removals(&host);
        assert_eq!(held.len(), 1, "{key:?}");
        host.shown();
        host.told();

        keys.bring_back(held[0]);
        assert!(keys.at_work() || host.pieces() == before);
        assert!(keys.flush(Duration::from_secs(10)));
        assert!(!keys.at_work());
        assert!(host.pieces() == before, "{key:?}");
        let pieces = gone as u32;
        assert_eq!(host.shown(), [CollectedNotice::BroughtBack { pieces }]);
        assert_eq!(host.told().len(), 1, "the window and the tray hear of it");

        // Pressed twice: the second finds it back already, and says so.
        keys.bring_back(held[0]);
        assert!(keys.flush(Duration::from_secs(10)));
        assert!(host.pieces() == before);
        assert_eq!(host.shown(), [CollectedNotice::BroughtBack { pieces }]);
        assert_eq!(host.told().len(), 0);
    }
}

#[test]
fn during_a_dictation_nothing_shows_and_the_tray_still_brings_it_back() {
    let host = Arc::new(with_pieces());
    host.busy.store(true, Ordering::SeqCst);
    let before = host.pieces();
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::RemoveAll);
    assert!(keys.flush(Duration::from_secs(10)));
    keys.bring_back(removals(&host)[0]);
    assert!(keys.flush(Duration::from_secs(10)));
    assert!(host.pieces() == before);
    assert_eq!(host.shown(), []);
}

/// Where the overlay takes the keyboard while it shows, a longer notice would
/// keep the person from typing: "Undo" stands there no longer than any other.
#[test]
fn an_overlay_that_takes_the_keyboard_stays_no_longer_than_before() {
    let host = Arc::new(with_pieces());
    host.takes_the_keyboard.store(true, Ordering::SeqCst);
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::RemoveAll);
    assert!(keys.flush(Duration::from_secs(10)));
    host.file.fails.store(true, Ordering::SeqCst);
    keys.bring_back(removals(&host)[0]);
    assert!(keys.flush(Duration::from_secs(10)));
    let said = std::mem::take(&mut *host.shown.lock().unwrap());
    let times: Vec<Duration> = said.iter().map(|(_, time)| *time).collect();
    assert_eq!(times, [press::NOTICE_TIME; 2]);
}

#[test]
fn one_that_cannot_be_written_is_offered_again_for_the_time_it_has() {
    let host = Arc::new(with_pieces());
    let before = host.pieces();
    let keys = ContextKeys::start(host.clone());
    keys.press(ContextKey::RemoveAll);
    assert!(keys.flush(Duration::from_secs(10)));
    host.shown();
    let removal = removals(&host)[0];
    host.file.fails.store(true, Ordering::SeqCst);
    keys.bring_back(removal);
    assert!(keys.flush(Duration::from_secs(10)));
    let said = std::mem::take(&mut *host.shown.lock().unwrap());
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, CollectedNotice::NotBroughtBack);
    assert!(said[0].1 > press::NOTICE_TIME && said[0].1 <= UNDO_FOR);
    host.file.fails.store(false, Ordering::SeqCst);
    keys.bring_back(removal);
    assert!(keys.flush(Duration::from_secs(10)));
    assert!(host.pieces() == before);
}

#[test]
fn the_tray_names_the_newest_removals_first_in_every_language() {
    let host = with_pieces();
    press(ContextKey::RemoveNewest, &host);
    press(ContextKey::RemoveAll, &host);
    let held = host.collection.as_ref().expect("one").removed_lately();
    let en = crate::tray_i18n::get_tray_translations(Some("en".into()));
    let labels: Vec<String> = tray_undos(&held, &en)
        .into_iter()
        .map(|undo| undo.label)
        .collect();
    assert_eq!(
        labels,
        ["Bring Back: Mail · eins (+1)", "Bring Back: Notes · drei"]
    );
    for (locale, strings) in crate::tray_i18n::TRANSLATIONS.iter() {
        for undo in tray_undos(&held, strings) {
            assert!(
                undo.label.contains(" · ") && !undo.label.contains("{{"),
                "{locale}: {}",
                undo.label
            );
        }
    }
    let many: Vec<_> = (0..9).flat_map(|_| held.clone()).collect();
    assert_eq!(tray_undos(&many, &en).len(), MENU_UNDOS);
}
