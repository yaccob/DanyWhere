//! DanyWhere: which versions' notes are shown, and in which language.
//!
//! The notes come as `release-notes.json` beside a release (all versions
//! that have a note, each in the languages it was written in, English
//! under `en`) or bundled with the app. Whoever reads them hands each
//! version over as a [`NotedVersion`]; the rules here don't read a file.
//!
//! - Shown are all versions with a note after the installed one up to the
//!   newest, newest first. One alone is open; several are folded, each with
//!   its headings ([`ReleaseVersionsShown::folded`]); whether the newest,
//!   the version offered, has a note of its own says
//!   [`ReleaseVersionsShown::newest_has_note`].
//! - A note is shown in the app's language where it was written in it (the
//!   language itself, else its base: `zh-TW`, then `zh`), else in English,
//!   and then says so ([`ReleaseNoteText::english_instead`]).

use super::version::Version;
use serde::Serialize;
use specta::Type;
use std::collections::BTreeMap;

/// The language every note is written in.
pub const ENGLISH: &str = "en";

/// One version with its note in each language it was written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotedVersion<'a> {
    /// The version, as the release names it.
    pub version: &'a str,
    /// Its note by language code (`en`, `de`, `zh-TW`, …), in Markdown.
    pub notes: &'a BTreeMap<String, String>,
}

impl NotedVersion<'_> {
    /// It has a note worth showing: one that isn't empty.
    fn has_note(&self) -> bool {
        self.notes.values().any(|note| !note.trim().is_empty())
    }
}

/// The versions shown, newest first.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type, Default)]
pub struct ReleaseVersionsShown {
    /// The versions, newest first, each once.
    pub versions: Vec<String>,
    /// Folded, each with its headings: more than one is shown. One alone
    /// is open.
    pub folded: bool,
    /// The version offered, the newest of them, has a note of its own;
    /// where it hasn't, the versions shown are older ones only, and the
    /// window says so.
    pub newest_has_note: bool,
}

impl ReleaseVersionsShown {
    /// Nothing to show.
    pub fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }
}

/// The versions with a note in `(after, up_to]`, newest first; `after`
/// `None` for every one up to `up_to`.
pub(super) fn noted_between(
    noted: &[NotedVersion<'_>],
    after: Option<&Version>,
    up_to: &Version,
) -> ReleaseVersionsShown {
    let mut found: Vec<(Version, &str)> = noted
        .iter()
        .filter(|noted| noted.has_note())
        .filter_map(|noted| Some((Version::parse(noted.version)?, noted.version.trim())))
        .filter(|(version, _)| version <= up_to && after.is_none_or(|after| version > after))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.dedup_by(|a, b| a.0 == b.0);
    let newest_has_note = found.first().is_some_and(|(version, _)| version == up_to);
    let versions: Vec<String> = found
        .into_iter()
        .map(|(_, text)| text.to_string())
        .collect();
    ReleaseVersionsShown {
        folded: versions.len() > 1,
        newest_has_note,
        versions,
    }
}

/// The versions whose notes are shown before an update from `installed` to
/// `newest`: every one with a note after the installed one up to the
/// newest. Nothing where `newest` is no update.
pub fn versions_to_show(
    noted: &[NotedVersion<'_>],
    installed: &str,
    newest: &str,
) -> ReleaseVersionsShown {
    match (Version::parse(installed), Version::parse(newest)) {
        (Some(installed), Some(newest)) if newest > installed => {
            noted_between(noted, Some(&installed), &newest)
        }
        _ => ReleaseVersionsShown::default(),
    }
}

/// A version's note as it is shown.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ReleaseNoteText {
    /// The language it is written in, as the notes name it.
    pub language: String,
    /// The note, in Markdown.
    pub markdown: String,
    /// It is the English note, as the app's language has none: the window
    /// says so above it.
    pub english_instead: bool,
}

/// `notes` in the app's language `app_language`, else in English; `None`
/// where neither is there.
pub fn note_in(notes: &BTreeMap<String, String>, app_language: &str) -> Option<ReleaseNoteText> {
    let written = |code: &str| {
        notes
            .iter()
            .find(|(language, note)| language.eq_ignore_ascii_case(code) && !note.trim().is_empty())
    };
    let wanted = app_language.trim();
    let base = wanted.split(['-', '_']).next().unwrap_or("");
    let own = (!wanted.is_empty())
        .then(|| written(wanted).or_else(|| written(base)))
        .flatten();
    let (language, markdown) = own.or_else(|| written(ENGLISH))?;
    Some(ReleaseNoteText {
        language: language.clone(),
        markdown: markdown.clone(),
        english_instead: own.is_none() && !base.eq_ignore_ascii_case(ENGLISH),
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::updates) fn notes(languages: &[(&str, &str)]) -> BTreeMap<String, String> {
        languages
            .iter()
            .map(|(language, note)| (language.to_string(), note.to_string()))
            .collect()
    }

    pub(in crate::updates) fn noted<'a>(
        list: &'a [(&'a str, BTreeMap<String, String>)],
    ) -> Vec<NotedVersion<'a>> {
        list.iter()
            .map(|(version, notes)| NotedVersion { version, notes })
            .collect()
    }

    fn release_notes() -> Vec<(&'static str, BTreeMap<String, String>)> {
        let both = notes(&[("en", "# News"), ("de", "# Neu")]);
        vec![
            ("0.10.1", both.clone()),
            ("0.9.10", both.clone()),
            ("0.9.9", notes(&[("en", "# Only English")])),
            ("0.9.8", both.clone()),
            ("0.7.1", BTreeMap::new()),
            ("0.7.0", both.clone()),
        ]
    }

    #[test]
    fn every_noted_version_after_the_installed_one_newest_first() {
        let list = release_notes();
        let shown = versions_to_show(&noted(&list), "0.9.8", "0.10.1");
        assert_eq!(shown.versions, ["0.10.1", "0.9.10", "0.9.9"]);
        assert!(shown.folded);
        assert!(shown.newest_has_note);
    }

    #[test]
    fn it_says_whether_the_version_offered_has_a_note() {
        let list = release_notes();
        // 0.7.1 has none: 0.7.0's shows, and the newest has no note.
        let shown = versions_to_show(&noted(&list), "0.6.0", "0.7.1");
        assert_eq!(shown.versions, ["0.7.0"]);
        assert!(!shown.newest_has_note);
        // 0.10.2 isn't in the notes at all.
        let shown = versions_to_show(&noted(&list), "0.9.9", "0.10.2");
        assert_eq!(shown.versions, ["0.10.1", "0.9.10"]);
        assert!(!shown.newest_has_note);
        // Written another way, it is the same version.
        let shown = versions_to_show(&noted(&list), "0.9.9", "v0.10.1");
        assert!(shown.newest_has_note);
        assert!(!versions_to_show(&noted(&list), "0.10.1", "0.10.1").newest_has_note);
    }

    #[test]
    fn one_version_alone_is_open() {
        let list = release_notes();
        let shown = versions_to_show(&noted(&list), "0.9.10", "0.10.1");
        assert_eq!(shown.versions, ["0.10.1"]);
        assert!(!shown.folded);
    }

    #[test]
    fn a_version_without_a_note_is_left_out() {
        let list = release_notes();
        let shown = versions_to_show(&noted(&list), "0.6.0", "0.7.1");
        assert_eq!(shown.versions, ["0.7.0"]);
        let empty = vec![("0.7.2", notes(&[("en", "  \n")]))];
        assert!(versions_to_show(&noted(&empty), "0.7.1", "0.7.2").is_empty());
    }

    #[test]
    fn nothing_newer_than_the_newest_found() {
        // The notes know a version the update doesn't offer (yet).
        let list = release_notes();
        let shown = versions_to_show(&noted(&list), "0.9.9", "0.9.10");
        assert_eq!(shown.versions, ["0.9.10"]);
    }

    #[test]
    fn no_update_shows_nothing() {
        let list = release_notes();
        assert!(versions_to_show(&noted(&list), "0.10.1", "0.10.1").is_empty());
        assert!(versions_to_show(&noted(&list), "0.10.1", "0.9.10").is_empty());
        assert!(versions_to_show(&noted(&list), "", "0.10.1").is_empty());
        assert!(versions_to_show(&noted(&list), "0.9.9", "latest").is_empty());
    }

    #[test]
    fn the_order_is_the_numbers_not_the_files() {
        let list = vec![
            ("0.9.9", notes(&[("en", "a")])),
            ("v0.9.10", notes(&[("en", "b")])),
            ("0.9.10", notes(&[("en", "twice")])),
            ("0.10.0", notes(&[("en", "c")])),
            ("nonsense", notes(&[("en", "d")])),
        ];
        let shown = versions_to_show(&noted(&list), "0.9.8", "0.10.0");
        assert_eq!(shown.versions, ["0.10.0", "v0.9.10", "0.9.9"]);
    }

    #[test]
    fn a_note_in_the_apps_language() {
        let note = note_in(&notes(&[("en", "News"), ("de", "Neu")]), "de").unwrap();
        assert_eq!(note.language, "de");
        assert_eq!(note.markdown, "Neu");
        assert!(!note.english_instead);
    }

    #[test]
    fn a_language_finds_its_own_note_then_its_base() {
        let all = notes(&[("en", "News"), ("zh", "简体"), ("zh-TW", "繁體")]);
        assert_eq!(note_in(&all, "zh-TW").unwrap().markdown, "繁體");
        assert_eq!(note_in(&all, "zh-tw").unwrap().markdown, "繁體");
        assert_eq!(note_in(&all, "zh").unwrap().markdown, "简体");
        let de = notes(&[("en", "News"), ("de", "Neu")]);
        assert_eq!(note_in(&de, "de-AT").unwrap().markdown, "Neu");
        assert!(!note_in(&de, "de-AT").unwrap().english_instead);
    }

    #[test]
    fn else_the_english_one_and_it_says_so() {
        let note = note_in(&notes(&[("en", "News"), ("de", "Neu")]), "fr").unwrap();
        assert_eq!(note.language, "en");
        assert_eq!(note.markdown, "News");
        assert!(note.english_instead);
        // An empty translation counts as none.
        let note = note_in(&notes(&[("en", "News"), ("fr", " ")]), "fr").unwrap();
        assert!(note.english_instead);
        // No language given: English, said.
        assert!(
            note_in(&notes(&[("en", "News")]), "")
                .unwrap()
                .english_instead
        );
    }

    #[test]
    fn english_for_english_is_no_stand_in() {
        let all = notes(&[("en", "News"), ("de", "Neu")]);
        assert!(!note_in(&all, "en").unwrap().english_instead);
        assert!(!note_in(&all, "en-GB").unwrap().english_instead);
    }

    #[test]
    fn no_note_in_the_language_nor_in_english_is_none() {
        assert_eq!(note_in(&notes(&[("de", "Neu")]), "fr"), None);
        assert_eq!(note_in(&BTreeMap::new(), "de"), None);
    }
}
