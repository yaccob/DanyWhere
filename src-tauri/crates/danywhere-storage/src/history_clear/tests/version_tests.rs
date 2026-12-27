//! What is left of an entry deleted for good when a version of another entry
//! comes back with "Undo", whose request had taken it along as context; and
//! what an entry that comes back after "Clear …" says of the requests that
//! ended meanwhile.

use super::*;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_versions::HistoryVersion;

/// An entry of "newer" and "newer, improved", whose improvement took entry
/// `along`, which says `text`, along as context; its id.
fn improved_with(h: &Open, along: i64, text: &str) -> i64 {
    let id = h.entry(DAY, "newer", false);
    let versions = serde_json::json!({ "stack": [
        { "text": "newer", "steps": [{ "by": "transcription" }] },
        { "text": "newer, improved", "steps": [{ "by": "ai", "request": {
            "system": format!("Rules\n<earlier number=\"1\">\n{text}\n</earlier>"),
            "user": "newer",
            "context_entry_ids": [along]
        }}]},
    ]});
    let conn = h.history.connection_for_a_test().unwrap();
    conn.execute(
        "UPDATE transcription_history
         SET versions = ?1, post_processed_text = 'newer, improved' WHERE id = ?2",
        params![versions.to_string(), id],
    )
    .unwrap();
    id
}

fn read(history: &HistoryManager, id: i64) -> HistoryEntry {
    HistoryManager::entry_with_conn(&history.get_connection().unwrap(), id).unwrap()
}

/// `versions` as they are stored once `text` is deleted.
fn without(versions: &[HistoryVersion], text: &str) -> Vec<HistoryVersion> {
    let stored = serde_json::to_string(versions).unwrap();
    serde_json::from_str(&stored.replace(text, danywhere_core::history_clear::DELETED_MARK))
        .unwrap()
}

fn hide(history: &HistoryManager, ids: &[i64]) -> i64 {
    let request = request(ClearScope::Entries { ids: ids.to_vec() });
    history.hide_for_clearing(&request).unwrap().unwrap().batch
}

/// What it is called, and how it deletes the entry with this id for good.
type Way = (&'static str, fn(&HistoryManager, i64));

/// Every way an entry goes for good while the window may still bring back a
/// version of another one. After a crash or a quit there is no window that
/// could, since only it keeps what "Undo" needs.
const WAYS: [Way; 4] = [
    ("its trash can", |history, id| {
        pollster_block(history.delete_entry(id)).unwrap();
    }),
    ("\"Clear …\" after its time", |history, id| {
        let batch = hide(history, &[id]);
        assert_eq!(history.finish_clearing(batch).unwrap().deleted, 1);
    }),
    ("the limit by age", |history, _| {
        assert_eq!(history.apply_age_limit().unwrap(), 1);
    }),
    ("the quit", |history, id| {
        hide(history, &[id]);
        assert_eq!(history.finish_every_clearing().unwrap().deleted, 1);
    }),
];

/// The version comes back with its text and its request, the deleted
/// entry's text with neither: not in a row, nor in a free page or a file
/// beside the database.
#[test]
fn a_version_that_comes_back_brings_no_text_of_an_entry_deleted_for_good_meanwhile() {
    let mut brought = Vec::new();
    for (way, delete_for_good) in WAYS {
        let h = open();
        let _keep = with_age_limit(&h, HistoryKeepFor::Days7);
        let old = h.entry(9 * DAY, &secret(7), false);
        let newer = improved_with(&h, old, &secret(7));
        let before = read(&h.history, newer).versions;
        let gone = h.history.delete_version(newer, 1, None).unwrap().deleted;
        assert!(serde_json::to_string(&gone).unwrap().contains(&secret(7)));
        delete_for_good(&h.history, old);
        assert_eq!(h.ids(), [newer], "{way}");
        let there = h.files_holding(&secret(7));
        assert!(there.is_empty(), "{way}: {there:?} before \"Undo\"");
        let back = h
            .history
            .restore_version(newer, &gone, Some(&gone))
            .unwrap()
            .unwrap();
        assert_eq!(back.place, 1, "{way}");
        if !h.files_holding(&secret(7)).is_empty() {
            brought.push(way);
        } else {
            assert!(back.entry.versions == without(&before, &secret(7)), "{way}");
        }
    }
    assert_eq!(brought, Vec::<&str>::new());
}

/// The same for a whole entry that was in the bin while the other one went
/// for good, and for its version deleted before that. The quit isn't among
/// the ways: it deletes what is in the bin too.
#[test]
fn an_entry_that_comes_back_brings_no_text_of_one_deleted_for_good_meanwhile() {
    let mut brought = Vec::new();
    for (way, delete_for_good) in &WAYS[..3] {
        for version_deleted in [false, true] {
            let h = open();
            let _keep = with_age_limit(&h, HistoryKeepFor::Days7);
            let old = h.entry(9 * DAY, &secret(7), false);
            let newer = improved_with(&h, old, &secret(7));
            let before = read(&h.history, newer).versions;
            let gone =
                version_deleted.then(|| h.history.delete_version(newer, 1, None).unwrap().deleted);
            // History's own clock begins with its newest entry: noted by now,
            // as the app does at its start, before that one is in the bin.
            h.history.count_beyond(HistoryKeepFor::Days7).unwrap();
            let bin = hide(&h.history, &[newer]);
            delete_for_good(&h.history, old);
            assert!(h.ids().is_empty(), "{way}");
            let there = h.files_holding(&secret(7));
            assert!(there.is_empty(), "{way}: {there:?} before \"Undo\"");
            assert_eq!(h.history.undo_clearing(bin).unwrap(), [newer], "{way}");
            if let Some(gone) = gone {
                let back = h
                    .history
                    .restore_version(newer, &gone, Some(&gone))
                    .unwrap();
                assert_eq!(back.unwrap().place, 1, "{way}");
            }
            if !h.files_holding(&secret(7)).is_empty() {
                brought.push((*way, version_deleted));
            } else {
                let after = read(&h.history, newer).versions;
                assert!(after == without(&before, &secret(7)), "{way}");
            }
        }
    }
    assert_eq!(brought, Vec::<(&str, bool)>::new());
}

/// Nothing is taken out for an entry that may still come back itself, nor
/// for one no request names.
#[test]
fn a_version_comes_back_as_it_was_while_the_entry_it_names_can_too() {
    let h = open();
    let old = h.entry(9 * DAY, &secret(7), false);
    let other = h.entry(8 * DAY, "newer", false);
    let newer = improved_with(&h, old, &secret(7));
    let before = read(&h.history, newer).versions;
    let gone = h.history.delete_version(newer, 1, None).unwrap().deleted;
    let batch = hide(&h.history, &[old]);
    pollster_block(h.history.delete_entry(other)).unwrap();
    let back = h
        .history
        .restore_version(newer, &gone, Some(&gone))
        .unwrap()
        .unwrap();
    assert!(back.entry.versions == before);
    // It goes from there once its own time is over.
    h.history.finish_clearing(batch).unwrap();
    assert!(read(&h.history, newer).versions == without(&before, &secret(7)));
    assert!(h.files_holding(&secret(7)).is_empty());
}

/// "Sent" names whom a request went to that ended while "Clear …" hid its
/// entry, once "Undo" brings the entry back.
#[test]
fn whom_a_request_went_to_during_a_clearing_is_known_after_its_undo() {
    use danywhere_core::failed_request::{FailedRequest, ProviderReached, Reached};
    let request = FailedRequest {
        provider: Some(ProviderReached {
            id: "anthropic".to_string(),
            model: None,
            reached: Reached::Yes,
            through_server: false,
        }),
        ..FailedRequest::new(1_795_300_030)
    };
    let h = open();
    let id = h.entry(3, "a", false);
    let batch = hide(&h.history, &[id]);
    h.announced.take();
    let noted = h.history.add_failed_request(id, &request);
    // The window hears nothing of an entry that is gone for it.
    assert!(h.announced.take().is_empty());
    assert!(h.ids().is_empty());
    h.history.undo_clearing(batch).unwrap();
    let kept = read(&h.history, id).dictation;
    let kept = kept.map(|made| made.failed_requests).unwrap_or_default();
    assert!(kept == [request], "{} noted, {noted:?}", kept.len());
}

/// The same for an entry that went along as context of a request.
#[test]
fn that_an_entry_went_along_during_a_clearing_is_known_after_its_undo() {
    use danywhere_core::dictation_context::SentAsContext;
    use danywhere_core::failed_request::Reached;
    let h = open();
    let (surely, maybe) = (h.entry(3, "a", false), h.entry(2, "b", false));
    let batch = hide(&h.history, &[surely, maybe]);
    h.history.sent_as_context(&[surely], Reached::Yes);
    h.history.sent_as_context(&[maybe], Reached::Maybe);
    h.history.undo_clearing(batch).unwrap();
    let of = |id| read(&h.history, id).window_context;
    let noted = (
        of(surely).sent_as_context_at.is_some(),
        of(maybe).maybe_sent_as_context_at.is_some(),
    );
    assert_eq!(noted, (true, true));
}
