//! DanyWhere: deleting a version of an entry and taking that back ("Undo",
//! for the ten seconds the window offers it). Deleting stores at once, so a
//! version stays deleted when DanyWhere quits meanwhile and its text is
//! nowhere on the disk; what "Undo" needs goes to the window as a
//! [`DeletedVersion`] and comes back with it, as a deleted word list does
//! (`word_lists/deleted.rs`).
//!
//! "Undo" puts back the version and what the deleting changed, never the
//! whole entry from before: a version added, moved, corrected or deleted
//! meanwhile stays as it is.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::replaced;
use super::{
    delete_version, has_ai_step, requested_after_delete, HistoryVersion, VersionError, VersionStep,
};
use crate::history_entry::HistoryEntry;

/// A deleted version, with what "Undo" needs to put it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DeletedVersion {
    /// Its place in `stack`, counted from the bottom.
    pub index: u32,
    /// The entry's stack before, the version included.
    pub stack: Vec<HistoryVersion>,
    /// `stack` with the versions deleted before it that may still come back
    /// at their places, so that each finds its own in whichever order they
    /// come back.
    pub order: Vec<HistoryVersion>,
    /// Its place in `order`.
    pub place: u32,
    /// The entry's latest post-processing before, and its prompt.
    pub post_processed_text: Option<String>,
    pub post_process_prompt: Option<String>,
    /// Whether the entry counted as post-processed before, and what it kept
    /// of the dictation's own ask.
    pub post_process_requested: bool,
    pub own_post_process_requested: Option<bool>,
    /// Whether it counts no longer because its last post-processing was
    /// deleted, by this deleting or by one before it.
    pub mark_taken: bool,
}

/// What deleting a version answers: the entry as it is now, and what "Undo"
/// needs.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct VersionDeleted {
    pub entry: HistoryEntry,
    pub deleted: DeletedVersion,
}

/// What "Undo" answers: the entry as it is now, and the place its version
/// has in it.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct VersionRestored {
    pub entry: HistoryEntry,
    pub place: u32,
}

/// What puts a deleted version back into an entry as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    pub versions: Vec<HistoryVersion>,
    /// The version's place in `versions`.
    pub place: u32,
    /// The latest post-processing (text and prompt) the entry has again;
    /// `None`: what it has now stays.
    pub post_processed: Option<(String, Option<String>)>,
    /// Whether the entry counts as post-processed again; `None`: as now.
    pub requested: Option<bool>,
    /// Nothing changed the stack since, nor whether the entry counts as
    /// post-processed: it gets back exactly what it kept of the dictation's
    /// own ask.
    pub untouched: bool,
}

/// Version `index` of `entry` deleted ([`delete_version`]): the stack left,
/// and what "Undo" needs. `earlier` is the version of this entry deleted
/// last before it that "Undo" can still bring back.
pub fn delete(
    entry: &HistoryEntry,
    index: u32,
    earlier: Option<&DeletedVersion>,
) -> Result<(Vec<HistoryVersion>, DeletedVersion), VersionError> {
    let left = delete_version(&entry.versions, index)?;
    let marked = entry.post_process_requested;
    let takes =
        marked && requested_after_delete(&entry.versions, marked, index, &left) == Some(false);
    let taken_before = !marked
        && !has_ai_step(&entry.versions)
        && earlier.is_some_and(|earlier| earlier.mark_taken);
    let (order, place) = order_with(&entry.versions, index as usize, earlier);
    let deleted = DeletedVersion {
        index,
        stack: entry.versions.clone(),
        order,
        place: u32::try_from(place).unwrap_or(u32::MAX),
        post_processed_text: entry.post_processed_text.clone(),
        post_process_prompt: entry.post_process_prompt.clone(),
        post_process_requested: entry.post_process_requested,
        own_post_process_requested: entry.own_post_process_requested,
        mark_taken: takes || taken_before,
    };
    Ok((left, deleted))
}

/// Takes a [`delete`] back in `entry` as it is now. Where the stack is still
/// the one the deleting left, it is exactly the one before; else the version
/// goes after the one that was beneath it, and what came on top since stays
/// on top. `latest` is the version of this entry deleted last that "Undo" can
/// still bring back, this one included.
pub fn restore(
    entry: &HistoryEntry,
    deleted: &DeletedVersion,
    latest: Option<&DeletedVersion>,
) -> Result<Restored, VersionError> {
    let now = &entry.versions;
    let left = delete_version(&deleted.stack, deleted.index)?;
    let version = &deleted.stack[deleted.index as usize];
    let untouched = *now == left;
    let (versions, place) = if untouched {
        (deleted.stack.clone(), deleted.index as usize)
    } else {
        let place = deleted.place as usize;
        if place >= deleted.order.len() {
            return Err(VersionError::NoSuchVersion);
        }
        let at = place_among(now, &deleted.order, place);
        let mut versions = now.clone();
        versions.insert(at, version.clone());
        replaced::said_again(&mut versions, at);
        (versions, at)
    };
    // The columns that follow the stack: a newer post-processing's stay, and
    // one whose version is still deleted doesn't come back with another.
    let there = |text: &String| versions.iter().any(|v| v.text.trim() == text.trim());
    let post_processed = match (&entry.post_processed_text, &deleted.post_processed_text) {
        (None, Some(text)) if there(text) => {
            Some((text.clone(), deleted.post_process_prompt.clone()))
        }
        _ => None,
    };
    let before = deleted.post_process_requested;
    let after =
        requested_after_delete(&deleted.stack, before, deleted.index, &left).unwrap_or(before);
    // It counts again where a deleting took that, also that of a version
    // made later than this one was deleted; never less for a version more,
    // and a mark set meanwhile stays.
    let taken_later = latest.is_some_and(|latest| latest.mark_taken);
    let taken = !entry.post_process_requested
        && (before && !after || !has_ai_step(now) && (before || taken_later));
    let requested = (taken && has_ai_step(&versions)).then_some(true);
    Ok(Restored {
        versions,
        place: u32::try_from(place).unwrap_or(u32::MAX),
        post_processed,
        requested,
        untouched: untouched
            && entry.post_process_requested == after
            && requested.unwrap_or(after) == before,
    })
}

/// `stack` with the versions of `earlier`'s order that are gone from it at
/// their places among it, and where its version `index` is then.
fn order_with(
    stack: &[HistoryVersion],
    index: usize,
    earlier: Option<&DeletedVersion>,
) -> (Vec<HistoryVersion>, usize) {
    let mut order = stack.to_vec();
    let mut at = index;
    let Some(earlier) = earlier else {
        return (order, at);
    };
    let there = found_in(&earlier.order, stack);
    for (place, _) in there.iter().enumerate().filter(|(_, at)| at.is_none()) {
        let to = place_among(&order, &earlier.order, place);
        order.insert(to, earlier.order[place].clone());
        if to <= at {
            at += 1;
        }
    }
    (order, at)
}

/// Where the version at `place` of `order` belongs in `stack`, which doesn't
/// have it: after the nearest that was beneath it, else before the nearest
/// that was above it; else beneath all, since those there were made later.
fn place_among(stack: &[HistoryVersion], order: &[HistoryVersion], place: usize) -> usize {
    let mut others = order.to_vec();
    others.remove(place);
    let there = found_in(&others, stack);
    let (beneath, above) = there.split_at(place);
    let after = beneath.iter().rev().flatten().next().map(|at| at + 1);
    after
        .or_else(|| above.iter().flatten().next().copied())
        .unwrap_or_default()
}

/// Where each version of `order` is in `stack`, each found once; `None`: it
/// is gone. A version corrected in its place since is still the same: its
/// steps go on from those it had.
fn found_in(order: &[HistoryVersion], stack: &[HistoryVersion]) -> Vec<Option<usize>> {
    let bare = |versions: &[HistoryVersion]| -> Vec<(String, Vec<VersionStep>)> {
        let of =
            |v: &HistoryVersion| (v.text.clone(), v.steps.iter().map(replaced::bare).collect());
        versions.iter().map(of).collect()
    };
    let (order, stack) = (bare(order), bare(stack));
    let mut taken = vec![false; stack.len()];
    let mut found = vec![None; order.len()];
    for corrected in [false, true] {
        for (version, found) in order.iter().zip(&mut found) {
            if found.is_some() {
                continue;
            }
            let same = |other: &(String, Vec<VersionStep>)| {
                if corrected {
                    other.1.len() > version.1.len() && other.1.starts_with(&version.1)
                } else {
                    other == version
                }
            };
            *found = (0..stack.len()).find(|&at| !taken[at] && same(&stack[at]));
            if let Some(at) = *found {
                taken[at] = true;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::*;
    use super::*;
    use VersionAuthor::{Ai, Transcription, User};

    fn made(text: &str, by: VersionAuthor, at: i64) -> HistoryVersion {
        HistoryVersion::made_of(text, step(by, at))
    }

    fn sent(text: &str, at: i64, provider: &str) -> HistoryVersion {
        let mut step = step(Ai, at);
        step.provider = Some(provider.into());
        HistoryVersion::made_of(text, step)
    }

    /// A transcription, two post-processings by different providers and the
    /// user's own, on top.
    fn stack() -> Vec<HistoryVersion> {
        vec![
            made("raw", Transcription, 1),
            sent("Clean.", 2, "anthropic"),
            sent("Cleaner.", 3, "openai"),
            made("Mine.", User, 4),
        ]
    }

    /// `entry` with version `index` deleted, as the storage keeps it.
    fn deleted(
        entry: &mut HistoryEntry,
        index: u32,
        earlier: Option<&DeletedVersion>,
    ) -> DeletedVersion {
        let (left, deleted) = delete(entry, index, earlier).expect("deleted");
        let marked = entry.post_process_requested;
        if let Some(requested) = requested_after_delete(&entry.versions, marked, index, &left) {
            entry.post_process_requested = requested;
        }
        entry.versions = left;
        deleted
    }

    fn undone(entry: &mut HistoryEntry, back: &DeletedVersion) -> Restored {
        let restored = restore(entry, back, None).expect("restored");
        entry.versions = restored.versions.clone();
        if let Some(requested) = restored.requested {
            entry.post_process_requested = requested;
        }
        restored
    }

    #[test]
    fn every_version_comes_back_to_its_place_with_all_it_had() {
        for index in 0..4 {
            let mut entry = test_entry(stack());
            let back = deleted(&mut entry, index, None);
            assert_eq!(entry.versions.len(), 3);
            let restored = undone(&mut entry, &back);
            assert_eq!(entry.versions, stack(), "{index}");
            assert_eq!(restored.place, index);
            assert!(restored.untouched);
        }
    }

    /// Every pair and triple of versions deleted, taken back in every order.
    #[test]
    fn several_deleted_find_their_places_in_whichever_order_they_come_back() {
        let ids = |versions: &[HistoryVersion]| -> Vec<String> {
            texts(versions).iter().map(|t| t.to_string()).collect()
        };
        let orders = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        for first in 0..4 {
            for second in 0..3 {
                for third in 0..2 {
                    for order in orders {
                        let mut entry = test_entry(stack());
                        let a = deleted(&mut entry, first, None);
                        let b = deleted(&mut entry, second, Some(&a));
                        let c = deleted(&mut entry, third, Some(&b));
                        let all = [a, b, c];
                        let mut gone: Vec<usize> = vec![0, 1, 2];
                        for next in order {
                            undone(&mut entry, &all[next]);
                            gone.retain(|&one| one != next);
                            // Those back are in the order they always had.
                            let still: Vec<&str> = gone
                                .iter()
                                .map(|&one| {
                                    let one = &all[one];
                                    one.stack[one.index as usize].text.as_str()
                                })
                                .collect();
                            let wanted: Vec<String> = ids(&stack())
                                .into_iter()
                                .filter(|text| !still.contains(&text.as_str()))
                                .collect();
                            assert_eq!(
                                ids(&entry.versions),
                                wanted,
                                "{first} {second} {third} {order:?}"
                            );
                        }
                        // And whom each request went to is said where it was.
                        assert_eq!(
                            entry.versions,
                            stack(),
                            "{first} {second} {third} {order:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn what_came_on_top_meanwhile_stays_on_top() {
        let mut entry = test_entry(stack()[..2].to_vec());
        let back = deleted(&mut entry, 1, None);
        entry.versions.push(sent("New.", 9, "openai"));
        let restored = undone(&mut entry, &back);
        assert_eq!(texts(&entry.versions), vec!["raw", "Clean.", "New."]);
        assert_eq!(restored.place, 1);
        assert!(!restored.untouched);
        // The returned version says itself whom its request went to.
        assert_eq!(entry.versions[0].steps[0].replaced, None);
    }

    #[test]
    fn the_first_one_deleted_goes_beneath_those_made_later() {
        let mut entry = test_entry(stack()[..2].to_vec());
        let back = deleted(&mut entry, 0, None);
        entry.versions.push(made("New.", User, 9));
        undone(&mut entry, &back);
        assert_eq!(texts(&entry.versions), vec!["raw", "Clean.", "New."]);
        // Also where none of those beside it is left.
        entry.versions = vec![made("anew", Transcription, 20)];
        assert_eq!(undone(&mut entry, &back).place, 0);
        assert_eq!(texts(&entry.versions), vec!["raw", "anew"]);
    }

    #[test]
    fn a_version_corrected_or_moved_meanwhile_stays_so() {
        let mut entry = test_entry(stack());
        let back = deleted(&mut entry, 1, None);
        // The one that was above it corrected in place, the user's on the
        // bottom.
        entry.versions = move_version(&entry.versions, 2, 0).unwrap().unwrap();
        entry.versions = save_version(
            &entry.versions,
            2,
            "Cleaner, mine.",
            SaveVersionMode::Replace,
            9,
        )
        .unwrap()
        .unwrap();
        undone(&mut entry, &back);
        assert_eq!(
            texts(&entry.versions),
            vec!["Mine.", "raw", "Clean.", "Cleaner, mine."]
        );
        // The neighbour beneath corrected: it is still found by its steps.
        let mut entry = test_entry(stack()[..3].to_vec());
        let back = deleted(&mut entry, 2, None);
        entry.versions = save_version(
            &entry.versions,
            1,
            "Clean, mine.",
            SaveVersionMode::Replace,
            9,
        )
        .unwrap()
        .unwrap();
        undone(&mut entry, &back);
        assert_eq!(
            texts(&entry.versions),
            vec!["raw", "Clean, mine.", "Cleaner."]
        );
    }

    #[test]
    fn versions_without_a_time_that_read_alike_keep_their_number() {
        let twin = || test_version("same", User);
        let mut entry = test_entry(vec![twin(), twin(), test_version("other", User)]);
        let before = entry.versions.clone();
        let a = deleted(&mut entry, 0, None);
        let b = deleted(&mut entry, 0, Some(&a));
        undone(&mut entry, &a);
        undone(&mut entry, &b);
        assert_eq!(entry.versions, before);
    }

    #[test]
    fn the_entry_counts_as_post_processed_again() {
        let mut entry = test_entry(stack()[..2].to_vec());
        entry.post_process_requested = true;
        let back = deleted(&mut entry, 1, None);
        assert!(!entry.post_process_requested);
        assert_eq!(undone(&mut entry, &back).requested, Some(true));
        // Nothing to say where the deleting said nothing.
        let back = deleted(&mut entry, 0, None);
        assert_eq!(undone(&mut entry, &back).requested, None);
    }

    /// Two post-processings deleted, only the first back: the entry has one
    /// again, so it counts.
    #[test]
    fn one_post_processing_back_of_two_counts() {
        let mut entry = test_entry(stack()[..3].to_vec());
        entry.post_process_requested = true;
        let a = deleted(&mut entry, 1, None);
        deleted(&mut entry, 1, Some(&a));
        assert!(!entry.post_process_requested);
        undone(&mut entry, &a);
        assert!(entry.post_process_requested);
    }

    /// A post-processing deleted while the entry didn't count, then one made
    /// and deleted that did: whichever comes back first, the entry has one
    /// again and counts, and the dictation's own ask isn't touched.
    #[test]
    fn an_older_post_processing_back_counts_where_a_newer_one_took_the_mark() {
        for third in [false, true] {
            let mut entry = test_entry(stack()[..2].to_vec());
            let older = deleted(&mut entry, 1, None);
            assert!(!older.mark_taken);
            entry.versions.push(sent("New.", 9, "openai"));
            entry.versions.push(made("Mine.", User, 10));
            entry.post_process_requested = true;
            let newer = deleted(&mut entry, 1, Some(&older));
            assert!(newer.mark_taken && !entry.post_process_requested);
            // One deleted after it that has nothing to do with it.
            let latest = match third {
                true => deleted(&mut entry, 1, Some(&newer)),
                false => newer.clone(),
            };
            assert!(latest.mark_taken);
            let restored = restore(&entry, &older, Some(&latest)).unwrap();
            assert_eq!(restored.requested, Some(true), "{third}");
            assert!(!restored.untouched, "{third}");
            // Alone it never counted.
            assert_eq!(
                restore(&entry, &older, Some(&older)).unwrap().requested,
                None
            );
        }
    }

    /// Transcribed again without post-processing meanwhile, beside another
    /// post-processing that stayed: that answer is the newer one.
    #[test]
    fn a_mark_set_meanwhile_stays() {
        let mut entry = test_entry(stack()[..3].to_vec());
        entry.post_process_requested = true;
        let back = deleted(&mut entry, 2, None);
        entry.versions.push(made("raw again", Transcription, 9));
        entry.post_process_requested = false;
        assert_eq!(undone(&mut entry, &back).requested, None);
    }

    #[test]
    fn a_newer_post_processing_keeps_its_columns() {
        let mut entry = test_entry(stack()[..2].to_vec());
        entry.post_processed_text = Some("Clean.".into());
        entry.post_process_prompt = Some("Fix it".into());
        let back = deleted(&mut entry, 1, None);
        entry.post_processed_text = None;
        let restored = restore(&entry, &back, None).unwrap();
        assert_eq!(
            restored.post_processed,
            Some(("Clean.".into(), Some("Fix it".into())))
        );
        entry.versions.push(sent("New.", 9, "openai"));
        entry.post_processed_text = Some("New.".into());
        assert_eq!(restore(&entry, &back, None).unwrap().post_processed, None);
    }

    #[test]
    fn the_last_version_is_refused_and_so_is_what_no_deleting_gave() {
        let entry = test_entry(vec![made("raw", Transcription, 1)]);
        assert_eq!(delete(&entry, 0, None), Err(VersionError::LastVersion));
        let mut entry = test_entry(stack());
        let mut back = deleted(&mut entry, 1, None);
        back.place = 40;
        entry.versions.pop();
        assert_eq!(
            restore(&entry, &back, None),
            Err(VersionError::NoSuchVersion)
        );
        back.index = 40;
        assert_eq!(
            restore(&entry, &back, None),
            Err(VersionError::NoSuchVersion)
        );
    }
}
