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
use super::version::Version;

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

    #[test]
    fn seen_never_goes_back() {
        assert_eq!(seen_after("0.12.0", "0.11.0"), "0.12.0");
        assert_eq!(seen_after("0.9.9", "0.9.10"), "0.9.10");
        assert_eq!(seen_after("", "0.11.0"), "0.11.0");
        assert_eq!(seen_after("0.11.0", "nonsense"), "0.11.0");
    }
}
