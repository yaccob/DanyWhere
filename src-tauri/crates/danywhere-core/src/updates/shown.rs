//! DanyWhere: what the window's view of what is new shows before an
//! update, as one answer of the rules: the versions after the installed
//! one up to the one offered, newest first, each in the app's language or
//! in English ([`super::notes`]), with its day. The notes come from
//! `release-notes.json` (`crate::update_notes`), whose English is `en`;
//! a newer version in the file than the one offered is left out, and a
//! version offered that the file doesn't have yet is said
//! ([`UpdateNotesShown::newest_has_note`]).

use super::notes::{note_in, versions_to_show, NotedVersion, ReleaseVersionsShown};
use crate::update_notes::VersionNotes;
use serde::Serialize;
use specta::Type;

/// One version as the view shows it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ShownVersion {
    /// Such as `0.10.1`.
    pub version: String,
    /// The release's day, `2026-12-16`; empty where the notes name none.
    pub date: String,
    /// The note, in Markdown.
    pub markdown: String,
    /// The English note, as the app's language has none.
    pub english_instead: bool,
}

/// The view's versions, newest first.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type, Default)]
pub struct UpdateNotesShown {
    pub versions: Vec<ShownVersion>,
    /// Folded, each with its headings: more than one version.
    pub folded: bool,
    /// The version offered has a note of its own; where it hasn't, the
    /// window says that its note isn't there yet.
    pub newest_has_note: bool,
}

/// What the view shows for an update from `installed` to `offered`, in
/// `app_language`, out of `notes`.
pub fn notes_shown(
    notes: &[VersionNotes],
    installed: &str,
    offered: &str,
    app_language: &str,
) -> UpdateNotesShown {
    let chosen = versions_to_show(&noted_of(notes), installed, offered);
    shown_of(notes, &chosen, app_language)
}

/// `notes` as the rules read them.
pub(super) fn noted_of(notes: &[VersionNotes]) -> Vec<NotedVersion<'_>> {
    notes
        .iter()
        .map(|entry| NotedVersion {
            version: &entry.version,
            notes: &entry.notes,
        })
        .collect()
}

/// The versions `chosen` out of `notes`, each in `app_language` or English.
pub(super) fn shown_of(
    notes: &[VersionNotes],
    chosen: &ReleaseVersionsShown,
    app_language: &str,
) -> UpdateNotesShown {
    let versions: Vec<ShownVersion> = chosen
        .versions
        .iter()
        .filter_map(|version| {
            let entry = notes
                .iter()
                .find(|entry| entry.version.trim() == version.as_str())?;
            let text = note_in(&entry.notes, app_language)?;
            Some(ShownVersion {
                version: version.clone(),
                date: entry.date.trim().to_string(),
                markdown: text.markdown,
                english_instead: text.english_instead,
            })
        })
        .collect();
    UpdateNotesShown {
        folded: versions.len() > 1,
        newest_has_note: chosen.newest_has_note
            && versions.first().is_some_and(|first| {
                Some(first.version.as_str()) == chosen.versions.first().map(String::as_str)
            }),
        versions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn entry(version: &str, date: &str, languages: &[(&str, &str)]) -> VersionNotes {
        VersionNotes {
            version: version.to_string(),
            date: date.to_string(),
            notes: languages
                .iter()
                .map(|(language, note)| (language.to_string(), note.to_string()))
                .collect::<BTreeMap<_, _>>(),
        }
    }

    /// The file as the net gives it: newest first, English under `en`.
    fn file() -> Vec<VersionNotes> {
        vec![
            entry(
                "0.12.0",
                "2027-01-10",
                &[("en", "# Later"), ("de", "# Später")],
            ),
            entry(
                "0.11.1",
                "2026-12-20",
                &[("en", "# Fixes"), ("de", "# Fehler")],
            ),
            entry("0.11.0", "2026-12-18", &[("en", "# Updates")]),
            entry("0.10.1", "2026-12-16", &[("en", "# News"), ("de", "# Neu")]),
        ]
    }

    #[test]
    fn every_version_after_the_installed_one_up_to_the_offered_one() {
        let shown = notes_shown(&file(), "0.10.1", "0.11.1", "de");
        let versions: Vec<&str> = shown.versions.iter().map(|v| v.version.as_str()).collect();
        // 0.12.0 is newer than the one offered: left out.
        assert_eq!(versions, ["0.11.1", "0.11.0"]);
        assert!(shown.folded);
        assert!(shown.newest_has_note);
        assert_eq!(shown.versions[0].date, "2026-12-20");
        assert_eq!(shown.versions[0].markdown, "# Fehler");
        assert!(!shown.versions[0].english_instead);
    }

    #[test]
    fn english_under_en_stands_in_and_says_so() {
        // The file names English `en`: a French person still reads a note.
        let shown = notes_shown(&file(), "0.10.1", "0.11.1", "fr");
        assert_eq!(shown.versions.len(), 2);
        assert!(shown.versions.iter().all(|v| v.english_instead));
        assert_eq!(shown.versions[1].markdown, "# Updates");
        // German has no 0.11.0: English, said.
        let shown = notes_shown(&file(), "0.10.1", "0.11.1", "de");
        assert!(shown.versions[1].english_instead);
        // English itself is no stand-in.
        let shown = notes_shown(&file(), "0.10.1", "0.11.1", "en");
        assert!(shown.versions.iter().all(|v| !v.english_instead));
    }

    #[test]
    fn one_version_alone_is_open() {
        let shown = notes_shown(&file(), "0.11.0", "0.11.1", "de");
        assert_eq!(shown.versions.len(), 1);
        assert!(!shown.folded);
    }

    #[test]
    fn an_offered_version_the_file_lacks_is_said() {
        let shown = notes_shown(&file(), "0.10.1", "0.12.1", "de");
        assert_eq!(shown.versions[0].version, "0.12.0");
        assert!(!shown.newest_has_note);
    }

    #[test]
    fn nothing_where_it_is_no_update() {
        assert_eq!(
            notes_shown(&file(), "0.12.0", "0.12.0", "de"),
            UpdateNotesShown::default()
        );
        assert_eq!(
            notes_shown(&file(), "0.12.0", "0.11.1", "de"),
            UpdateNotesShown::default()
        );
        assert_eq!(
            notes_shown(&[], "0.10.1", "0.11.1", "de"),
            UpdateNotesShown::default()
        );
    }
}
