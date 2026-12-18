//! DanyWhere: the news once after an update. Whoever opened them before the
//! update (in the window, before installing) doesn't see them again;
//! whoever didn't (an update by a package manager, the portable copy, a
//! version from before the notes came first) sees them once at the next
//! start: every version with a note since the one whose news they saw.
//!
//! What was seen is the setting `whats_new_last_seen_version`: the newest
//! version whose news the person saw, before or after its update
//! ([`seen_after`]). A new installation starts with its own version, so
//! nothing is news to it.
//!
//! `news_after_update` (the setting, on out of the box) keeps what the
//! switch "Show What's New After Updates" (`show_whats_new_on_update`)
//! held: switched off, no news show by themselves after an update; they
//! still show before it, where the person opens them.

use super::notes::{noted_between, NotedVersion, ReleaseVersionsShown};
use super::shown::{noted_of, shown_of, UpdateNotesShown};
use super::version::Version;
use crate::update_notes::VersionNotes;

/// The versions whose news show once after the start of `installed`, with
/// `seen` the newest version whose news were seen and `wanted` the setting
/// `news_after_update`. A `seen` that names no version (an installation
/// from before it was kept) shows the newest note up to the installed
/// version alone, as it did before.
pub fn news_after_update(
    noted: &[NotedVersion<'_>],
    seen: &str,
    installed: &str,
    wanted: bool,
) -> ReleaseVersionsShown {
    let Some(installed) = Version::parse(installed) else {
        return ReleaseVersionsShown::default();
    };
    if !wanted {
        return ReleaseVersionsShown::default();
    }
    match Version::parse(seen) {
        Some(seen) if seen >= installed => ReleaseVersionsShown::default(),
        Some(seen) => noted_between(noted, Some(&seen), &installed),
        None => {
            let mut all = noted_between(noted, None, &installed);
            all.versions.truncate(1);
            all.folded = false;
            all
        }
    }
}

/// What the window shows once after the start of `installed`, out of the
/// notes inside the program (`notes`, so no network is needed), each in
/// `app_language` or English: the versions [`news_after_update`] names,
/// newest first, folded where there are several.
pub fn news_shown_after_update(
    notes: &[VersionNotes],
    seen: &str,
    installed: &str,
    wanted: bool,
    app_language: &str,
) -> UpdateNotesShown {
    let chosen = news_after_update(&noted_of(notes), seen, installed, wanted);
    shown_of(notes, &chosen, app_language)
}

/// The version whose news count as seen once those of `opened` were shown:
/// the newer of the two, so that opening an older version's news (from
/// History, say) never brings newer news back.
pub fn seen_after(seen: &str, opened: &str) -> String {
    match (Version::parse(seen), Version::parse(opened)) {
        (Some(before), Some(now)) if before >= now => seen.to_string(),
        (_, Some(_)) => opened.trim().to_string(),
        _ => seen.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::notes::tests::{noted, notes};
    use super::*;
    use std::collections::BTreeMap;

    fn release_notes() -> Vec<(&'static str, BTreeMap<String, String>)> {
        let both = notes(&[("en", "# News"), ("de", "# Neu")]);
        vec![
            ("0.12.1", both.clone()),
            ("0.12.0", both.clone()),
            ("0.11.0", both.clone()),
            ("0.10.1", both.clone()),
            ("0.9.10", both.clone()),
            ("0.9.9", both.clone()),
        ]
    }

    #[test]
    fn who_didnt_read_them_sees_every_version_since_the_old_one_once() {
        let list = release_notes();
        let shown = news_after_update(&noted(&list), "0.9.9", "0.11.0", true);
        assert_eq!(shown.versions, ["0.11.0", "0.10.1", "0.9.10"]);
        assert!(shown.folded);
        // Once: seen then.
        let seen = seen_after("0.9.9", "0.11.0");
        assert!(news_after_update(&noted(&list), &seen, "0.11.0", true).is_empty());
    }

    #[test]
    fn who_opened_them_before_the_update_doesnt() {
        let list = release_notes();
        // In 0.11.0, the news of 0.12.0 were opened before installing it.
        let seen = seen_after("0.11.0", "0.12.0");
        assert_eq!(seen, "0.12.0");
        assert!(news_after_update(&noted(&list), &seen, "0.12.0", true).is_empty());
        // A version newer than those read shows what wasn't read.
        let shown = news_after_update(&noted(&list), &seen, "0.12.1", true);
        assert_eq!(shown.versions, ["0.12.1"]);
        assert!(!shown.folded);
    }

    #[test]
    fn versions_compare_as_numbers() {
        let list = release_notes();
        let shown = news_after_update(&noted(&list), "0.9.9", "0.9.10", true);
        assert_eq!(shown.versions, ["0.9.10"]);
        assert!(news_after_update(&noted(&list), "0.9.10", "0.9.9", true).is_empty());
    }

    #[test]
    fn a_new_installation_sees_nothing() {
        let list = release_notes();
        assert!(news_after_update(&noted(&list), "0.11.0", "0.11.0", true).is_empty());
    }

    #[test]
    fn an_installation_from_before_the_seen_version_was_kept_sees_the_newest_alone() {
        let list = release_notes();
        let shown = news_after_update(&noted(&list), "", "0.11.0", true);
        assert_eq!(shown.versions, ["0.11.0"]);
        assert!(!shown.folded);
    }

    #[test]
    fn switched_off_nothing_shows_by_itself() {
        let list = release_notes();
        assert!(news_after_update(&noted(&list), "0.9.9", "0.11.0", false).is_empty());
        assert!(news_after_update(&noted(&list), "", "0.11.0", false).is_empty());
    }

    #[test]
    fn going_back_to_an_older_version_shows_nothing() {
        let list = release_notes();
        assert!(news_after_update(&noted(&list), "0.12.0", "0.11.0", true).is_empty());
    }

    /// The notes inside the program as the window hands them over: every
    /// release with a note up to 0.12.1, which has none.
    fn bundled() -> Vec<VersionNotes> {
        let entry = |version: &str, languages: &[(&str, &str)]| VersionNotes {
            version: version.to_string(),
            date: "2026-12-20".to_string(),
            notes: notes(languages),
        };
        let both = [("en", "## News"), ("de", "## Neu")];
        vec![
            entry("0.12.1", &[]),
            entry("0.12.0", &both),
            entry("0.11.1", &both),
            entry("0.11.0", &both),
            entry("0.10.1", &both),
            entry("0.10.0", &both),
            entry("0.9.10", &[("en", "## Only English")]),
            entry("0.9.9", &both),
            entry("0.9.8", &both),
        ]
    }

    fn versions(shown: &UpdateNotesShown) -> Vec<&str> {
        shown.versions.iter().map(|v| v.version.as_str()).collect()
    }

    #[test]
    fn an_update_from_0_10_1_shows_every_version_since() {
        let shown = news_shown_after_update(&bundled(), "0.10.1", "0.12.0", true, "de");
        assert_eq!(versions(&shown), ["0.12.0", "0.11.1", "0.11.0"]);
        assert!(shown.folded);
        assert!(shown.newest_has_note);
        assert!(shown.versions.iter().all(|v| v.markdown == "## Neu"));
    }

    /// 0.11.0 knows no view before the update: whoever comes from it saw
    /// at most 0.11.0's news, after its own update.
    #[test]
    fn an_update_from_0_11_0_shows_what_came_after_it() {
        let shown = news_shown_after_update(&bundled(), "0.11.0", "0.12.0", true, "en");
        assert_eq!(versions(&shown), ["0.12.0", "0.11.1"]);
        assert!(shown.folded);
        // 0.11.0 put the seen version at 0.11.0 only where its news showed;
        // one who never closed them saw those of before.
        let shown = news_shown_after_update(&bundled(), "0.10.1", "0.11.1", true, "en");
        assert_eq!(versions(&shown), ["0.11.1", "0.11.0"]);
    }

    #[test]
    fn an_update_over_five_versions_shows_all_five_once() {
        let shown = news_shown_after_update(&bundled(), "0.9.9", "0.11.1", true, "de");
        assert_eq!(
            versions(&shown),
            ["0.11.1", "0.11.0", "0.10.1", "0.10.0", "0.9.10"]
        );
        // English where the language has none, and it says so.
        let english = &shown.versions[4];
        assert_eq!(english.markdown, "## Only English");
        assert!(english.english_instead);
        let seen = seen_after("0.9.9", "0.11.1");
        assert!(
            news_shown_after_update(&bundled(), &seen, "0.11.1", true, "de")
                .versions
                .is_empty()
        );
    }

    #[test]
    fn news_seen_before_the_update_dont_show_again() {
        let seen = seen_after("0.11.0", "0.12.0");
        assert!(
            news_shown_after_update(&bundled(), &seen, "0.12.0", true, "de")
                .versions
                .is_empty()
        );
        // Seen in part (a newer version came after they were read).
        let seen = seen_after("0.11.0", "0.11.1");
        let shown = news_shown_after_update(&bundled(), &seen, "0.12.0", true, "de");
        assert_eq!(versions(&shown), ["0.12.0"]);
        assert!(!shown.folded);
    }

    #[test]
    fn a_version_without_a_note_shows_those_before_it() {
        let shown = news_shown_after_update(&bundled(), "0.11.1", "0.12.1", true, "de");
        assert_eq!(versions(&shown), ["0.12.0"]);
        assert!(!shown.newest_has_note);
        // Its note seen already: nothing.
        assert!(
            news_shown_after_update(&bundled(), "0.12.0", "0.12.1", true, "de")
                .versions
                .is_empty()
        );
    }

    #[test]
    fn a_new_installation_or_the_switch_off_shows_nothing() {
        for installed in ["0.12.0", "0.12.1"] {
            assert!(
                news_shown_after_update(&bundled(), installed, installed, true, "de")
                    .versions
                    .is_empty()
            );
        }
        assert!(
            news_shown_after_update(&bundled(), "0.10.1", "0.12.0", false, "de")
                .versions
                .is_empty()
        );
    }

    #[test]
    fn seen_never_goes_back() {
        assert_eq!(seen_after("0.12.0", "0.11.0"), "0.12.0");
        assert_eq!(seen_after("0.9.9", "0.9.10"), "0.9.10");
        assert_eq!(seen_after("", "0.11.0"), "0.11.0");
        assert_eq!(seen_after("0.11.0", "nonsense"), "0.11.0");
    }
}
