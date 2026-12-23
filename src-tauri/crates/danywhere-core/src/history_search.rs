//! Searching History (DanyWhere): a full-text search over an entry's texts
//! and two filters by where it was dictated, the app and the window's title,
//! over the whole history rather than the page History has loaded.
//!
//! The text is searched in every version of the entry (`history_versions`),
//! from the transcription up to the one History shows. The window is
//! searched in two fields (user, 2026-12-08: the filter in two parts, the
//! app and what is shown for it, and nothing treated specially): `app` looks
//! at the app alone, by its name or else its id, and `title` at the window's
//! title alone, or at the name of the file a transcribed file's entry shows
//! instead. The line History shows for both ("App – Title") is never
//! compared, so the dash it puts between the two is nothing a search has to
//! know. All three are substrings by default, ignoring case. The text can
//! also match case and whole words only, and all three can be regular
//! expressions (the `regex` crate's syntax, which runs in linear time
//! whatever is typed).
//!
//! Beside what is typed, the two fields take values chosen from the lists of
//! what History was dictated in (`history_places`; user, 2026-12-23): each
//! matches exactly that app or that window. Within a field one value has to
//! match, chosen or typed.
//!
//! The fields combine with each other, with History's "same window" filter
//! and its "same app" filter (every window of one app), and (DanyWhere V5,
//! 2026-12-03) with History's filters by what an
//! entry is: kept permanently (★), its result post-processed (✨), and made
//! with an instruction. The filters decide over the whole history, as the
//! text does, never over the pages History has loaded.
//!
//! The adapter `managers::history_query` reads the rows from the database
//! and asks [`Search::matches`] about each (layer rework, strand W4b).

use std::borrow::Cow;

use anyhow::Result;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::history_entry::HistoryEntry;
use crate::history_places::{ChosenApp, ChosenWindow};
use crate::history_versions::{HistoryVersion, VersionAuthor};

/// What History is searched for. An empty field asks for nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct HistorySearchQuery {
    /// Searched in the entry's texts.
    pub text: String,
    /// The text, the app and the title are regular expressions.
    pub regex: bool,
    /// The text matches case; the app and the title always ignore it.
    pub case_sensitive: bool,
    /// The text matches whole words only.
    pub whole_word: bool,
    /// Only entries dictated in exactly this window (History's "same
    /// window" filter).
    pub same_window: Option<SameWindow>,
    /// DanyWhere (V5): only entries kept permanently (★).
    #[serde(default)]
    pub saved: bool,
    /// DanyWhere (V5): only entries whose result, the top version, an AI
    /// step made (✨), whatever the user changed on it afterwards.
    #[serde(default)]
    pub post_processed: bool,
    /// DanyWhere (V5): only entries an instruction shaped: one spoken for
    /// the dictation, or one a post-processing of any of its versions ran
    /// with (spoken, or typed in History).
    #[serde(default)]
    pub with_instruction: bool,
    /// DanyWhere: searched in the app the entry was dictated in, by the name
    /// History shows for it (its name, or else its id). An entry without an
    /// app, such as a transcribed file's, never matches it.
    #[serde(default)]
    pub app: String,
    /// DanyWhere: searched in the title of the window it was dictated in, or
    /// in the name of the file it was transcribed from; an entry with
    /// neither never matches it. Like `app` it looks at its own part only:
    /// the line History shows for both ("App – Title") is never matched, so
    /// the dash between them is nothing a search has to know.
    #[serde(default)]
    pub title: String,
    /// DanyWhere: only entries dictated in exactly this app, by its id,
    /// whatever its window (History's "same app" filter): the entries a
    /// profile that takes the app as the place of earlier dictations gets
    /// its context from (`dictation_context::ContextScope::App`).
    #[serde(default)]
    pub same_app: Option<String>,
    /// DanyWhere: only entries whose dictation ended in this profile, by
    /// its id (History's choice "Profile"), or only those that keep none.
    #[serde(default)]
    pub profile: Option<ProfileFilter>,
    /// DanyWhere: the apps chosen from the list of the field "App"
    /// (`history_places`): only entries dictated in one of them, exactly, or
    /// in one `app` finds, since the values of one field stand beside each
    /// other. Empty: none is chosen.
    #[serde(default)]
    pub apps: Vec<ChosenApp>,
    /// DanyWhere: the windows and files chosen from the list of the field
    /// for the title: only entries made in one of them, exactly, or in one
    /// `title` finds. Empty: none is chosen.
    #[serde(default)]
    pub windows: Vec<ChosenWindow>,
}

/// DanyWhere: History's choice "Profile" (way A of the design "Den Verlauf
/// nach Profil filtern"; user, 2026-12-17): an entry counts for the profile
/// its dictation ended in (`DictationRecord::profile`), by its id, never
/// for one a later post-processing ran in. The defaults count by their id,
/// `profiles::DEFAULT_PROFILE_ID`. A renamed profile keeps its entries; one
/// read in again from a file has a new id and none of its predecessor's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileFilter {
    /// The entries whose dictation ended in the profile `id`.
    Profile { id: String },
    /// The entries that keep no profile: from before entries kept one
    /// (2026-12-06), and a transcribed file's.
    Without,
}

/// DanyWhere: a profile History's entries name, for the choice "Profile":
/// its id, the name its newest entry with a name keeps (empty where none
/// has one), and when its newest entry was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct KnownProfile {
    pub id: String,
    pub name: String,
    /// The newest entry's time, in seconds since the Unix epoch.
    pub last_at: i64,
}

/// One window, as History's "same window" filter names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SameWindow {
    pub app_id: String,
    pub title: String,
}

/// A field whose regular expression doesn't compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidField {
    Text,
    App,
    Title,
}

impl InvalidField {
    /// The error the commands return, for History to show under the field.
    pub fn code(self) -> &'static str {
        match self {
            InvalidField::Text => "invalid_text_pattern",
            InvalidField::App => "invalid_app_pattern",
            InvalidField::Title => "invalid_title_pattern",
        }
    }
}

/// The parts of an entry a search looks at.
#[derive(Clone, Debug, Default)]
pub struct Searched<'a> {
    /// The texts of the entry's versions, the transcription first, and
    /// (DanyWhere) its spoken instruction last, if it has one.
    pub texts: Vec<Cow<'a, str>>,
    pub app_id: Option<&'a str>,
    pub app_name: Option<&'a str>,
    pub title: Option<&'a str>,
    /// The name of the file a transcribed file's entry was made from (its
    /// `source_name`, which History shows in place of a window).
    pub file: Option<&'a str>,
    /// DanyWhere (V5): kept permanently (★).
    pub saved: bool,
    /// DanyWhere (V5): its result was post-processed
    /// ([`result_post_processed`]). Only read with [`Search::reads_steps`];
    /// a reader may leave it false otherwise.
    pub post_processed: bool,
    /// DanyWhere (V5): an instruction shaped it: a spoken one, or one a
    /// post-processing ran with ([`ran_with_instruction`]). Only read with
    /// [`Search::reads_steps`]; a reader may leave it false otherwise.
    pub instructed: bool,
    /// DanyWhere: the id of the profile its dictation ended in, `None` for
    /// an entry that keeps none. Only read with [`Search::reads_profile`];
    /// a reader may leave it `None` otherwise.
    pub profile: Option<Cow<'a, str>>,
}

impl<'a> Searched<'a> {
    pub fn of_entry(entry: &'a HistoryEntry) -> Self {
        let window = &entry.window_context;
        Self {
            texts: entry
                .versions
                .iter()
                .map(|version| version.text.as_str())
                .chain(entry.spoken_instruction.as_deref())
                .map(Cow::Borrowed)
                .collect(),
            app_id: window.window_app_id.as_deref(),
            app_name: window.window_app_name.as_deref(),
            title: window.window_title.as_deref(),
            file: entry.source_name.as_deref(),
            saved: entry.saved,
            post_processed: result_post_processed(&entry.versions),
            instructed: entry.spoken_instruction.is_some() || ran_with_instruction(&entry.versions),
            profile: entry
                .dictation
                .as_ref()
                .and_then(|record| record.profile.as_ref())
                .map(|profile| Cow::Borrowed(profile.id.as_str())),
        }
    }
}

/// A query, compiled.
#[derive(Debug)]
pub struct Search {
    text: Option<Regex>,
    whole_word: bool,
    app: Option<Regex>,
    title: Option<Regex>,
    same_window: Option<SameWindow>,
    same_app: Option<String>,
    profile: Option<ProfileFilter>,
    apps: Vec<ChosenApp>,
    windows: Vec<ChosenWindow>,
    saved: bool,
    post_processed: bool,
    with_instruction: bool,
}

/// `needle` as a regex: as typed with `regex`, else literally.
fn compile(needle: &str, regex: bool, ignore_case: bool) -> Result<Regex, regex::Error> {
    let pattern = if regex {
        needle.to_string()
    } else {
        regex::escape(needle)
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(ignore_case)
        .build()
}

/// A letter, digit or underscore: what a whole word can't be cut inside of
/// (the frontend's highlighting uses the same rule).
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The match `start..end` of `text` cuts no word in two: it doesn't begin
/// right after a word character with one, nor end right before one with
/// one. A match may begin or end with punctuation ("#tag", "etc.").
fn cuts_no_word(text: &str, start: usize, end: usize) -> bool {
    let joined = |a: Option<char>, b: Option<char>| {
        a.is_some_and(is_word_char) && b.is_some_and(is_word_char)
    };
    let before = text[..start].chars().next_back();
    let first = text[start..end].chars().next();
    let last = text[start..end].chars().next_back();
    let after = text[end..].chars().next();
    !joined(before, first) && !joined(last, after)
}

/// Where to look next after the match at `start` cut a word: past the word
/// it starts in, since a match starting anywhere inside it cuts it too.
fn after_cut(text: &str, start: usize) -> usize {
    let rest = &text[start..];
    match rest.chars().next() {
        None => text.len() + 1,
        Some(c) if is_word_char(c) => rest
            .char_indices()
            .find(|(_, c)| !is_word_char(*c))
            .map_or(text.len(), |(i, _)| start + i),
        Some(c) => start + c.len_utf8(),
    }
}

/// Whether `regex` matches a whole word of `text` (see [`cuts_no_word`]).
/// Like an editor's search, it takes the leftmost match at each place and
/// moves on when that one cuts a word.
fn matches_whole_word(regex: &Regex, text: &str) -> bool {
    let mut at = 0;
    while at <= text.len() {
        let Some(found) = regex.find_at(text, at) else {
            return false;
        };
        if !found.is_empty() && cuts_no_word(text, found.start(), found.end()) {
            return true;
        }
        at = after_cut(text, found.start());
    }
    false
}

/// The two parts of the window an entry was dictated in, as History shows
/// them and as the frontend's `windowParts` gives them: the app by its name
/// or else its id, and the window's title; each `None` when it is empty.
fn window_parts<'a>(entry: &Searched<'a>) -> (Option<&'a str>, Option<&'a str>) {
    let app = entry
        .app_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .or(entry.app_id.filter(|id| !id.is_empty()));
    let title = entry.title.map(str::trim).filter(|title| !title.is_empty());
    (app, title)
}

impl Search {
    /// Compiles `query`; fails with the field whose regular expression
    /// doesn't compile.
    pub fn new(query: &HistorySearchQuery) -> Result<Self, InvalidField> {
        let text = if query.text.is_empty() {
            None
        } else {
            Some(
                compile(&query.text, query.regex, !query.case_sensitive)
                    .map_err(|_| InvalidField::Text)?,
            )
        };
        // The app and the title always ignore case.
        let field = |needle: &str, invalid: InvalidField| {
            if needle.is_empty() {
                Ok(None)
            } else {
                compile(needle, query.regex, true)
                    .map(Some)
                    .map_err(|_| invalid)
            }
        };
        let app = field(&query.app, InvalidField::App)?;
        let title = field(&query.title, InvalidField::Title)?;
        Ok(Self {
            text,
            whole_word: query.whole_word,
            app,
            title,
            same_window: query.same_window.clone(),
            same_app: query.same_app.clone(),
            profile: query.profile.clone(),
            apps: query.apps.clone(),
            windows: query.windows.clone(),
            saved: query.saved,
            post_processed: query.post_processed,
            with_instruction: query.with_instruction,
        })
    }

    /// Whether `entry` matches every field of the query.
    pub fn matches(&self, entry: &Searched<'_>) -> bool {
        if (self.saved && !entry.saved)
            || (self.post_processed && !entry.post_processed)
            || (self.with_instruction && !entry.instructed)
        {
            return false;
        }
        if let Some(same) = &self.same_window {
            if entry.app_id != Some(same.app_id.as_str())
                || entry.title != Some(same.title.as_str())
            {
                return false;
            }
        }
        if let Some(app_id) = &self.same_app {
            if entry.app_id != Some(app_id.as_str()) {
                return false;
            }
        }
        // DanyWhere: the profile the dictation ended in, by its id.
        match &self.profile {
            Some(ProfileFilter::Profile { id }) if entry.profile.as_deref() != Some(id) => {
                return false;
            }
            Some(ProfileFilter::Without) if entry.profile.is_some() => return false,
            _ => {}
        }
        // DanyWhere: within a field one of the values has to match, what is
        // typed or one chosen from its list; the fields have to match both.
        let (app, title) = window_parts(entry);
        if self.app.is_some() || !self.apps.is_empty() {
            let typed = self
                .app
                .as_ref()
                .is_some_and(|wanted| app.is_some_and(|app| wanted.is_match(app)));
            let chosen = || {
                self.apps
                    .iter()
                    .any(|chosen| chosen.is(entry.app_id, entry.app_name))
            };
            if !typed && !chosen() {
                return false;
            }
        }
        if self.title.is_some() || !self.windows.is_empty() {
            let typed = self.title.as_ref().is_some_and(|wanted| {
                title.is_some_and(|title| wanted.is_match(title))
                    || entry.file.is_some_and(|file| wanted.is_match(file))
            });
            let chosen = || {
                self.windows
                    .iter()
                    .any(|chosen| chosen.is(entry.app_id, entry.app_name, entry.title, entry.file))
            };
            if !typed && !chosen() {
                return false;
            }
        }
        match &self.text {
            Some(text) => entry.texts.iter().any(|t| self.text_matches(text, t)),
            None => true,
        }
    }

    /// History's "same window" filter, which the database applies.
    pub fn same_window(&self) -> Option<&SameWindow> {
        self.same_window.as_ref()
    }

    /// DanyWhere: History's "same app" filter, which the database applies
    /// too.
    pub fn same_app(&self) -> Option<&str> {
        self.same_app.as_deref()
    }

    /// DanyWhere: History's choice "Profile", which the database applies
    /// too.
    pub fn profile(&self) -> Option<&ProfileFilter> {
        self.profile.as_ref()
    }

    /// DanyWhere: whether the database decides alone which entries match:
    /// nothing is asked of a row's texts, app name, title or steps, only of
    /// the filters it applies itself (the window, the app, the profile, ★,
    /// and apps chosen by their ids, [`Self::app_ids`]).
    pub fn decided_by_database(&self) -> bool {
        let apps_by_id = self
            .apps
            .iter()
            .all(|app| matches!(app, ChosenApp::Id { .. }));
        self.text.is_none()
            && self.app.is_none()
            && self.title.is_none()
            && self.windows.is_empty()
            && apps_by_id
            && !self.reads_steps()
    }

    /// DanyWhere: the ids of which a matching entry's app has one, for each
    /// field that says so: the apps chosen, and those of the windows chosen.
    /// The database can apply them, and does so first. A field says nothing
    /// where something typed in it may match too, or where one of its values
    /// goes by no app's id.
    pub fn app_ids(&self) -> Vec<Vec<&str>> {
        fn id(app: Option<&ChosenApp>) -> Option<&str> {
            match app {
                Some(ChosenApp::Id { id }) => Some(id),
                _ => None,
            }
        }
        let apps = match &self.app {
            None => self.apps.iter().map(|app| id(Some(app))).collect(),
            Some(_) => None,
        };
        let windows = match &self.title {
            None => self
                .windows
                .iter()
                .map(|window| match window {
                    ChosenWindow::Window { app, .. } => id(app.as_ref()),
                    ChosenWindow::File { .. } => None,
                })
                .collect(),
            Some(_) => None,
        };
        [apps, windows]
            .into_iter()
            .flatten()
            .filter(|ids: &Vec<&str>| !ids.is_empty())
            .collect()
    }

    /// DanyWhere: whether the search filters by profile, so a reader has to
    /// fill [`Searched::profile`].
    pub fn reads_profile(&self) -> bool {
        self.profile.is_some()
    }

    /// DanyWhere (V5): whether only entries kept permanently match, which
    /// the database can apply too.
    pub fn saved_only(&self) -> bool {
        self.saved
    }

    /// DanyWhere (V5): whether the search filters by what made the
    /// versions, so a reader has to fill [`Searched::post_processed`] and
    /// [`Searched::instructed`].
    pub fn reads_steps(&self) -> bool {
        self.post_processed || self.with_instruction
    }

    pub fn matches_entry(&self, entry: &HistoryEntry) -> bool {
        self.matches(&Searched::of_entry(entry))
    }

    fn text_matches(&self, regex: &Regex, text: &str) -> bool {
        if self.whole_word {
            matches_whole_word(regex, text)
        } else {
            regex.is_match(text)
        }
    }
}

/// DanyWhere (V5): whether the result of `versions`, the top one, was
/// post-processed: an AI step made it, also when the user edited it later
/// (History marks it ✨).
pub fn result_post_processed(versions: &[HistoryVersion]) -> bool {
    versions
        .last()
        .is_some_and(|result| result.steps.iter().any(|step| step.by == VersionAuthor::Ai))
}

/// DanyWhere (V5): whether a post-processing of any of `versions` ran with
/// an instruction, the one spoken for the dictation or one typed in
/// History.
pub fn ran_with_instruction(versions: &[HistoryVersion]) -> bool {
    versions
        .iter()
        .flat_map(|version| &version.steps)
        .any(|step| {
            step.by == VersionAuthor::Ai
                && (step.spoken_instruction
                    || step
                        .instruction
                        .as_deref()
                        .is_some_and(|instruction| !instruction.trim().is_empty()))
        })
}

/// The most entries one page of results holds.
pub const MAX_PAGE: usize = 100;

// Helpers shared with the app's tests (`test-support`); the tests
// themselves run only in this crate's own test build.
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(unused_imports, dead_code))]
pub mod tests {
    use super::*;

    pub fn query(text: &str) -> HistorySearchQuery {
        HistorySearchQuery {
            text: text.to_string(),
            ..Default::default()
        }
    }

    pub fn app_query(app: &str) -> HistorySearchQuery {
        HistorySearchQuery {
            app: app.to_string(),
            ..Default::default()
        }
    }

    pub fn title_query(title: &str) -> HistorySearchQuery {
        HistorySearchQuery {
            title: title.to_string(),
            ..Default::default()
        }
    }

    pub fn same_app_query(app_id: &str) -> HistorySearchQuery {
        HistorySearchQuery {
            same_app: Some(app_id.to_string()),
            ..Default::default()
        }
    }

    pub fn texts<'a>(texts: &[&'a str]) -> Vec<Cow<'a, str>> {
        texts.iter().map(|t| Cow::Borrowed(*t)).collect()
    }

    pub fn text(text: &str) -> Searched<'_> {
        Searched {
            texts: texts(&[text]),
            ..Default::default()
        }
    }

    pub fn in_window<'a>(app_id: &'a str, app_name: &'a str, title: &'a str) -> Searched<'a> {
        Searched {
            texts: texts(&["words"]),
            app_id: Some(app_id),
            app_name: Some(app_name),
            title: Some(title),
            ..Default::default()
        }
    }

    pub fn from_file(name: &str) -> Searched<'_> {
        Searched {
            texts: texts(&["words"]),
            file: Some(name),
            ..Default::default()
        }
    }

    pub fn matches(query: &HistorySearchQuery, entry: &Searched<'_>) -> bool {
        Search::new(query).expect("query compiles").matches(entry)
    }

    // ---- The text -------------------------------------------------------

    #[test]
    fn an_empty_query_matches_every_entry() {
        let everything = HistorySearchQuery::default();
        assert!(matches(&everything, &text("anything")));
        assert!(matches(&everything, &text("")));
        assert!(matches(&everything, &Searched::default()));
    }

    #[test]
    fn finds_the_text_in_every_version_of_an_entry() {
        let q = query("needle");
        for slot in 0..4 {
            let mut versions = vec!["hay", "more hay", "straw", "chaff"];
            versions[slot] = "a needle in it";
            let entry = Searched {
                texts: texts(&versions),
                ..Default::default()
            };
            assert!(matches(&q, &entry), "version {slot}");
        }
        let none = Searched {
            texts: texts(&["hay", "more hay", "straw"]),
            ..Default::default()
        };
        assert!(!matches(&q, &none));
    }

    #[test]
    fn the_text_ignores_case_by_default_also_beyond_ascii() {
        assert!(matches(&query("hello"), &text("Say HeLLo, world")));
        assert!(matches(&query("über"), &text("ÜBER alles")));
        assert!(!matches(&query("uber"), &text("über alles")));
    }

    #[test]
    fn matching_case_finds_only_the_same_case() {
        let q = HistorySearchQuery {
            case_sensitive: true,
            ..query("Build")
        };
        assert!(matches(&q, &text("the Build hangs")));
        assert!(!matches(&q, &text("the build hangs")));
    }

    #[test]
    fn a_whole_word_is_not_found_inside_a_word() {
        let q = HistorySearchQuery {
            whole_word: true,
            ..query("art")
        };
        assert!(!matches(&q, &text("Start the party")));
        assert!(!matches(&q, &text("Startart")));
        assert!(matches(&q, &text("Start art.")));
        assert!(matches(&q, &text("art")));
        let fuer = HistorySearchQuery {
            whole_word: true,
            ..query("für")
        };
        assert!(matches(&fuer, &text("das ist für mich")));
        assert!(!matches(&fuer, &text("fürs Protokoll")));
    }

    #[test]
    fn a_whole_word_may_begin_or_end_with_punctuation() {
        let whole = |needle: &str| HistorySearchQuery {
            whole_word: true,
            ..query(needle)
        };
        assert!(matches(&whole("foo."), &text("see foo.bar")));
        assert!(matches(&whole("#tag"), &text("x #tag y")));
        assert!(matches(&whole("tag"), &text("x #tag y")));
        assert!(!matches(&whole("fo"), &text("foo.")));
    }

    #[test]
    fn without_regex_the_text_is_literal() {
        assert!(!matches(&query("a.c"), &text("abc")));
        assert!(matches(&query("a.c"), &text("x a.c y")));
        assert!(matches(&query("(1)"), &text("point (1)")));
        assert!(Search::new(&query("(")).is_ok());
    }

    #[test]
    fn a_regex_matches_a_pattern() {
        let digits = HistorySearchQuery {
            regex: true,
            ..query(r"\d{3}")
        };
        assert!(matches(&digits, &text("Zimmer 123")));
        assert!(!matches(&digits, &text("Zimmer 12")));
        let whole = HistorySearchQuery {
            regex: true,
            whole_word: true,
            ..query(r"\d+")
        };
        assert!(!matches(&whole, &text("abc123")));
        assert!(matches(&whole, &text("abc 123")));
        let exact_case = HistorySearchQuery {
            regex: true,
            case_sensitive: true,
            ..query("^Hallo")
        };
        assert!(matches(&exact_case, &text("Hallo du")));
        assert!(!matches(&exact_case, &text("hallo du")));
        assert!(!matches(&exact_case, &text("du Hallo")));
    }

    #[test]
    fn an_invalid_regex_is_an_error_for_its_field() {
        let text = HistorySearchQuery {
            regex: true,
            ..query("(unclosed")
        };
        assert_eq!(Search::new(&text).err(), Some(InvalidField::Text));
        let title = HistorySearchQuery {
            regex: true,
            ..title_query("[a-")
        };
        assert_eq!(Search::new(&title).err(), Some(InvalidField::Title));
        assert_eq!(InvalidField::Text.code(), "invalid_text_pattern");
    }

    // ---- A transcribed file's name ---------------------------------------

    #[test]
    fn the_title_matches_a_transcribed_files_name_ignoring_case() {
        let file = from_file("Interview Müller 2026-11-15.m4a");
        assert!(matches(&title_query("interview"), &file));
        assert!(matches(&title_query("MÜLLER"), &file));
        assert!(matches(&title_query(".m4a"), &file));
        assert!(!matches(&title_query("zoom"), &file));
        // Literal without the regex toggle.
        assert!(!matches(&title_query("2026.11"), &file));
        // A dictation has no file name to match.
        assert!(!matches(
            &title_query("m4a"),
            &in_window("m", "Mail", "Inbox")
        ));
    }

    #[test]
    fn a_title_regex_matches_a_transcribed_files_name() {
        let regex = |pattern: &str| HistorySearchQuery {
            regex: true,
            ..title_query(pattern)
        };
        let file = from_file("Interview Müller 2026-11-15.m4a");
        assert!(matches(&regex(r"\.m4a$"), &file));
        assert!(matches(&regex(r"^interview\s"), &file));
        assert!(matches(&regex(r"\d{4}-\d{2}"), &file));
        assert!(!matches(&regex(r"^Müller"), &file));
        assert!(!matches(&regex(r"\.wav$"), &file));
    }

    #[test]
    fn a_files_name_combines_with_the_text() {
        let file = Searched {
            texts: texts(&["the budget for next year"]),
            file: Some("Meeting.m4a"),
            ..Default::default()
        };
        let both = HistorySearchQuery {
            title: "meeting".to_string(),
            ..query("budget")
        };
        assert!(matches(&both, &file));
        let wrong_text = HistorySearchQuery {
            title: "meeting".to_string(),
            ..query("holiday")
        };
        assert!(!matches(&wrong_text, &file));
    }

    #[test]
    fn text_app_and_same_window_combine() {
        let entry = Searched {
            texts: texts(&["the build hangs"]),
            app_id: Some("com.apple.Safari"),
            app_name: Some("Safari"),
            title: Some("CI"),
            ..Default::default()
        };
        let both = HistorySearchQuery {
            app: "safari".to_string(),
            ..query("build")
        };
        assert!(matches(&both, &entry));
        let wrong_app = HistorySearchQuery {
            app: "mail".to_string(),
            ..query("build")
        };
        assert!(!matches(&wrong_app, &entry));
        let same = |app_id: &str, title: &str| HistorySearchQuery {
            same_window: Some(SameWindow {
                app_id: app_id.to_string(),
                title: title.to_string(),
            }),
            ..query("build")
        };
        assert!(matches(&same("com.apple.Safari", "CI"), &entry));
        assert!(!matches(&same("com.apple.Safari", "Other"), &entry));
    }

    // ---- DanyWhere: the app and the title, each a field of its own ------

    /// A terminal's window, whose title has dashes of its own.
    fn terminal() -> Searched<'static> {
        in_window("com.googlecode.iterm2", "iTerm2", "release-0.9.6 — zsh")
    }

    #[test]
    fn the_app_field_matches_the_app_alone() {
        assert!(matches(&app_query("iterm"), &terminal()));
        assert!(matches(&app_query("iTerm2"), &terminal()));
        // Not the title, and not the line History shows for both.
        assert!(!matches(&app_query("release"), &terminal()));
        assert!(!matches(&app_query("iTerm2 – release"), &terminal()));
        assert!(!matches(&app_query("safari"), &terminal()));
        // Without an app nothing matches it: a dictation without a window,
        // a transcribed file.
        assert!(!matches(&app_query("iterm"), &text("typed in iTerm2")));
        assert!(!matches(&app_query("iterm"), &from_file("iterm.m4a")));
    }

    #[test]
    fn the_app_field_falls_back_to_the_app_id_as_history_does() {
        let unnamed = in_window("com.apple.mail", "", "Inbox");
        assert!(matches(&app_query("apple.mail"), &unnamed));
        let named = in_window("com.apple.mail", "Mail", "Inbox");
        assert!(!matches(&app_query("apple.mail"), &named));
        assert!(matches(&app_query("mail"), &named));
    }

    #[test]
    fn the_title_field_matches_the_title_or_a_files_name_alone() {
        assert!(matches(&title_query("release"), &terminal()));
        assert!(matches(&title_query("ZSH"), &terminal()));
        // Not the app, and not the line History shows for both.
        assert!(!matches(&title_query("iterm"), &terminal()));
        assert!(!matches(&title_query("iTerm2 – release"), &terminal()));
        // A transcribed file's name stands where a title would.
        let file = from_file("Interview Müller 2026-11-15.m4a");
        assert!(matches(&title_query("müller"), &file));
        assert!(!matches(&title_query("zoom"), &file));
        // A window without a title has nothing to match.
        assert!(!matches(
            &title_query("inbox"),
            &in_window("com.apple.mail", "Mail", "")
        ));
        assert!(!matches(&title_query("words"), &text("words")));
    }

    #[test]
    fn with_both_fields_an_entry_has_to_match_both() {
        let both = |app: &str, title: &str| HistorySearchQuery {
            title: title.to_string(),
            ..app_query(app)
        };
        assert!(matches(&both("iterm", "release"), &terminal()));
        assert!(!matches(&both("iterm", "notes"), &terminal()));
        assert!(!matches(&both("safari", "release"), &terminal()));
        // And with the text.
        let with_text = |text: &str| HistorySearchQuery {
            text: text.to_string(),
            ..both("iterm", "release")
        };
        assert!(matches(&with_text("words"), &terminal()));
        assert!(!matches(&with_text("other"), &terminal()));
    }

    #[test]
    fn a_dash_is_a_character_like_any_other() {
        // The title's own dash is found as typed, and only as typed.
        assert!(matches(&title_query("— zsh"), &terminal()));
        assert!(!matches(&title_query("- zsh"), &terminal()));
        assert!(matches(&title_query("release-0.9.6"), &terminal()));
        // The dash History puts between the app and the title belongs to
        // neither.
        assert!(!matches(&app_query("iTerm2 –"), &terminal()));
        assert!(!matches(&app_query("iTerm2 -"), &terminal()));
        assert!(!matches(&title_query("– release"), &terminal()));
    }

    #[test]
    fn the_app_and_the_title_ignore_case_and_whole_word() {
        let q = HistorySearchQuery {
            case_sensitive: true,
            whole_word: true,
            title: "RELEA".to_string(),
            ..app_query("ITER")
        };
        assert!(matches(&q, &terminal()));
    }

    #[test]
    fn the_app_and_the_title_can_be_regular_expressions() {
        let regex = |query: HistorySearchQuery| HistorySearchQuery {
            regex: true,
            ..query
        };
        assert!(matches(&regex(app_query("^iterm2$")), &terminal()));
        assert!(!matches(&regex(app_query("^term")), &terminal()));
        assert!(matches(&regex(title_query(r"^release-\d")), &terminal()));
        assert!(!matches(&regex(title_query("^zsh")), &terminal()));
        // Without the toggle the pattern is literal.
        assert!(!matches(&app_query("^iterm2$"), &terminal()));
        // A pattern that doesn't compile names its field.
        let invalid = |query: HistorySearchQuery| Search::new(&regex(query)).unwrap_err();
        assert_eq!(invalid(app_query("(")), InvalidField::App);
        assert_eq!(invalid(title_query("(")), InvalidField::Title);
        assert_eq!(InvalidField::App.code(), "invalid_app_pattern");
        assert_eq!(InvalidField::Title.code(), "invalid_title_pattern");
        // Literal, the same text is no error.
        assert!(Search::new(&app_query("(")).is_ok());
    }

    // ---- DanyWhere: apps and windows chosen from the lists --------------

    fn app_id(id: &str) -> ChosenApp {
        ChosenApp::Id { id: id.to_string() }
    }

    fn window(app: &str, title: &str) -> ChosenWindow {
        ChosenWindow::Window {
            app: Some(app_id(app)),
            title: title.to_string(),
        }
    }

    fn chosen(apps: &[ChosenApp], windows: &[ChosenWindow]) -> HistorySearchQuery {
        HistorySearchQuery {
            apps: apps.to_vec(),
            windows: windows.to_vec(),
            ..Default::default()
        }
    }

    #[test]
    fn a_chosen_app_matches_exactly_that_app() {
        let mail = in_window("com.example.mail", "Mail", "Inbox");
        let mailbox = in_window("com.example.mail.box", "Mailbox", "Inbox");
        let q = chosen(&[app_id("com.example.mail")], &[]);
        assert!(matches(&q, &mail));
        assert!(!matches(&q, &mailbox));
        assert!(!matches(&q, &text("Mail")));
        assert!(!matches(&q, &from_file("com.example.mail")));
        // Whatever its entry calls it.
        assert!(matches(&q, &in_window("com.example.mail", "Post", "")));
        // Entries without an id go by the name, and only they.
        let named = chosen(
            &[ChosenApp::Name {
                name: "Mail".to_string(),
            }],
            &[],
        );
        assert!(!matches(&named, &mail));
        assert!(matches(&named, &in_window("", "Mail", "Inbox")));
    }

    #[test]
    fn a_chosen_window_matches_exactly_that_title_in_that_app() {
        let q = chosen(&[], &[window("com.example.mail", "Inbox")]);
        assert!(matches(&q, &in_window("com.example.mail", "Mail", "Inbox")));
        for (app, title) in [
            ("com.example.mail", "Inbox (3)"),
            ("com.example.mail", "inbox"),
            ("com.example.mail", ""),
            ("com.example.chat", "Inbox"),
        ] {
            assert!(
                !matches(&q, &in_window(app, "Mail", title)),
                "{app} {title}"
            );
        }
        let file = chosen(
            &[],
            &[ChosenWindow::File {
                name: "Interview.m4a".to_string(),
            }],
        );
        assert!(matches(&file, &from_file("Interview.m4a")));
        assert!(!matches(&file, &from_file("Interview.m4a.wav")));
        assert!(!matches(&file, &in_window("a", "A", "Interview.m4a")));
    }

    #[test]
    fn values_of_a_field_stand_beside_each_other_and_the_fields_together() {
        let inbox = in_window("com.example.mail", "Mail", "Inbox");
        let drafts = in_window("com.example.mail", "Mail", "Drafts");
        let team = in_window("com.example.chat", "Chat", "Team");
        let two_apps = [app_id("com.example.mail"), app_id("com.example.chat")];
        let q = chosen(&two_apps, &[]);
        assert!(matches(&q, &inbox) && matches(&q, &team));
        assert!(!matches(
            &q,
            &in_window("com.example.note", "Note", "Inbox")
        ));
        // Two apps and one window: the window's entries alone.
        let q = chosen(&two_apps, &[window("com.example.mail", "Inbox")]);
        assert!(matches(&q, &inbox));
        assert!(!matches(&q, &drafts) && !matches(&q, &team));
        let q = chosen(
            &[app_id("com.example.chat")],
            &[window("com.example.mail", "Inbox")],
        );
        assert!(!matches(&q, &inbox) && !matches(&q, &team));
        // And with the text and ★.
        let q = HistorySearchQuery {
            text: "other".to_string(),
            ..chosen(&two_apps, &[])
        };
        assert!(!matches(&q, &inbox));
        let q = HistorySearchQuery {
            saved: true,
            ..chosen(&two_apps, &[])
        };
        assert!(!matches(&q, &inbox));
    }

    #[test]
    fn what_is_typed_stands_beside_what_is_chosen_in_the_same_field() {
        let q = HistorySearchQuery {
            app: "cha".to_string(),
            ..chosen(&[app_id("com.example.mail")], &[])
        };
        assert!(matches(&q, &in_window("com.example.mail", "Mail", "Inbox")));
        assert!(matches(&q, &in_window("com.example.chat", "Chat", "Team")));
        assert!(!matches(&q, &in_window("com.example.note", "Note", "Team")));
        let q = HistorySearchQuery {
            title: "tea".to_string(),
            ..chosen(&[], &[window("com.example.mail", "Inbox")])
        };
        assert!(matches(&q, &in_window("com.example.mail", "Mail", "Inbox")));
        assert!(matches(&q, &in_window("com.example.chat", "Chat", "Team")));
        assert!(!matches(&q, &in_window("com.example.chat", "Chat", "Anna")));
    }

    #[test]
    fn the_database_gets_the_chosen_apps_where_they_decide() {
        let search = |q: HistorySearchQuery| Search::new(&q).expect("compiles");
        let mail = app_id("com.example.mail");
        let named = ChosenApp::Name {
            name: "Mail".to_string(),
        };
        let alone = search(chosen(std::slice::from_ref(&mail), &[]));
        assert_eq!(alone.app_ids(), vec![vec!["com.example.mail"]]);
        assert!(alone.decided_by_database());
        // An app without an id, and what is typed beside a chosen one, only
        // the rows tell.
        let mixed = search(chosen(&[mail.clone(), named], &[]));
        assert!(mixed.app_ids().is_empty() && !mixed.decided_by_database());
        let typed = search(HistorySearchQuery {
            app: "chat".to_string(),
            ..chosen(std::slice::from_ref(&mail), &[])
        });
        assert!(typed.app_ids().is_empty() && !typed.decided_by_database());
        // A window narrows to its app; its title the rows tell.
        let window_alone = search(chosen(&[], &[window("com.example.mail", "Inbox")]));
        assert_eq!(window_alone.app_ids(), vec![vec!["com.example.mail"]]);
        assert!(!window_alone.decided_by_database());
        let with_file = search(chosen(
            &[],
            &[
                window("com.example.mail", "Inbox"),
                ChosenWindow::File {
                    name: "a.wav".to_string(),
                },
            ],
        ));
        assert!(with_file.app_ids().is_empty() && !with_file.decided_by_database());
    }

    // A search kept from before the lists, or another caller's, names no
    // choice and asks for what it asked.
    #[test]
    fn a_query_without_the_lists_reads_and_chooses_nothing() {
        let old: HistorySearchQuery = serde_json::from_str(
            r#"{"text":"build","app":"saf","title":"","regex":false,"case_sensitive":false,
                "whole_word":false,"same_window":null}"#,
        )
        .expect("an older query reads");
        assert_eq!(
            old,
            HistorySearchQuery {
                text: "build".to_string(),
                ..app_query("saf")
            }
        );
        let new: HistorySearchQuery = serde_json::from_str(
            r#"{"text":"","regex":false,"case_sensitive":false,"whole_word":false,
                "same_window":null,"apps":[{"kind":"id","id":"com.example.mail"}],
                "windows":[{"kind":"window","app":{"kind":"id","id":"com.example.mail"},
                "title":"Inbox"},{"kind":"file","name":"a.wav"}]}"#,
        )
        .expect("reads");
        assert_eq!(new.apps, vec![app_id("com.example.mail")]);
        assert_eq!(new.windows.len(), 2);
    }

    #[test]
    fn the_same_app_keeps_every_window_of_that_app() {
        let same = same_app_query("com.googlecode.iterm2");
        assert!(matches(&same, &terminal()));
        assert!(matches(
            &same,
            &in_window("com.googlecode.iterm2", "iTerm2", "notes — vim")
        ));
        // A window without a title of its own counts too.
        let untitled = Searched {
            texts: texts(&["words"]),
            app_id: Some("com.googlecode.iterm2"),
            app_name: Some("iTerm2"),
            ..Default::default()
        };
        assert!(matches(&same, &untitled));
        // By the id, exactly: not another app, not a part of the id, not the
        // name.
        assert!(!matches(
            &same,
            &in_window("com.apple.Terminal", "Terminal", "zsh")
        ));
        assert!(!matches(&same_app_query("com.googlecode"), &terminal()));
        assert!(!matches(&same_app_query("iTerm2"), &terminal()));
        assert!(!matches(&same, &text("words")));
        assert!(!matches(&same, &from_file("iterm.m4a")));
        // The search hands it to the database.
        assert_eq!(
            Search::new(&same).expect("query compiles").same_app(),
            Some("com.googlecode.iterm2")
        );
        assert_eq!(
            Search::new(&query("words"))
                .expect("query compiles")
                .same_app(),
            None
        );
    }

    #[test]
    fn the_same_app_combines_with_the_fields() {
        let q = HistorySearchQuery {
            title: "release".to_string(),
            ..same_app_query("com.googlecode.iterm2")
        };
        assert!(matches(&q, &terminal()));
        assert!(!matches(
            &q,
            &in_window("com.googlecode.iterm2", "iTerm2", "notes — vim")
        ));
    }

    // ---- DanyWhere: the choice "Profile" -------------------------------

    fn ended_in(profile: &str) -> Searched<'_> {
        Searched {
            texts: texts(&["words"]),
            profile: Some(Cow::Borrowed(profile)),
            ..Default::default()
        }
    }

    fn profile_query(id: &str) -> HistorySearchQuery {
        HistorySearchQuery {
            profile: Some(ProfileFilter::Profile { id: id.to_string() }),
            ..Default::default()
        }
    }

    #[test]
    fn the_profile_goes_by_its_id_exactly() {
        let work = profile_query("profile_1795300000001");
        assert!(matches(&work, &ended_in("profile_1795300000001")));
        assert!(!matches(&work, &ended_in("profile_1795300000002")));
        assert!(!matches(&work, &ended_in("profile_179530000000")));
        assert!(!matches(&work, &text("words")));
        assert!(!matches(&work, &from_file("lecture.mp3")));
        let defaults = profile_query(crate::profiles::DEFAULT_PROFILE_ID);
        assert!(matches(&defaults, &ended_in("default")));
        assert!(!matches(&defaults, &text("words")));
        let without = HistorySearchQuery {
            profile: Some(ProfileFilter::Without),
            ..Default::default()
        };
        assert!(matches(&without, &text("words")));
        assert!(matches(&without, &from_file("lecture.mp3")));
        assert!(!matches(&without, &ended_in("default")));
        // The search hands it to the database, and asks a reader for it.
        let search = Search::new(&work).expect("query compiles");
        assert!(search.reads_profile());
        assert_eq!(search.profile(), work.profile.as_ref());
        assert!(!Search::new(&query("words"))
            .expect("compiles")
            .reads_profile());
        // Alone, or with the app's or the window's filter or ★, the database
        // decides by itself; with a field or ✨ every row is asked.
        assert!(search.decided_by_database());
        let decided =
            |q: HistorySearchQuery| Search::new(&q).expect("compiles").decided_by_database();
        assert!(decided(HistorySearchQuery {
            saved: true,
            same_app: Some("com.apple.mail".to_string()),
            ..work.clone()
        }));
        assert!(!decided(HistorySearchQuery {
            text: "a".to_string(),
            ..work.clone()
        }));
        assert!(!decided(HistorySearchQuery {
            app: "mail".to_string(),
            ..work.clone()
        }));
        assert!(!decided(HistorySearchQuery {
            title: "inbox".to_string(),
            ..work.clone()
        }));
        assert!(!decided(HistorySearchQuery {
            post_processed: true,
            ..work.clone()
        }));
        assert!(!decided(HistorySearchQuery {
            with_instruction: true,
            ..work.clone()
        }));
    }

    #[test]
    fn the_profile_combines_with_the_fields_and_the_filters() {
        let q = HistorySearchQuery {
            text: "needle".to_string(),
            app: "mail".to_string(),
            saved: true,
            ..profile_query("profile_1795300000001")
        };
        let entry = |profile: &'static str, saved: bool, text: &'static str| Searched {
            texts: texts(&[text]),
            app_id: Some("com.apple.mail"),
            app_name: Some("Mail"),
            saved,
            profile: Some(Cow::Borrowed(profile)),
            ..Default::default()
        };
        assert!(matches(
            &q,
            &entry("profile_1795300000001", true, "a needle")
        ));
        assert!(!matches(
            &q,
            &entry("profile_1795300000002", true, "a needle")
        ));
        assert!(!matches(
            &q,
            &entry("profile_1795300000001", false, "a needle")
        ));
        assert!(!matches(&q, &entry("profile_1795300000001", true, "hay")));
    }

    #[test]
    fn an_entry_counts_for_the_profile_its_dictation_ended_in() {
        use crate::dictation_record::DictationRecord;
        use crate::history_versions::{test_entry, HistoryVersion, StepProfile};
        let mut entry = test_entry(vec![HistoryVersion::transcription("words")]);
        let work = Search::new(&profile_query("profile_1795300000001")).expect("compiles");
        let without = Search::new(&HistorySearchQuery {
            profile: Some(ProfileFilter::Without),
            ..Default::default()
        })
        .expect("compiles");
        assert!(!work.matches_entry(&entry));
        assert!(without.matches_entry(&entry));
        entry.dictation = Some(DictationRecord {
            profile: Some(StepProfile {
                id: "profile_1795300000001".to_string(),
                name: "Job".to_string(),
            }),
            ..Default::default()
        });
        assert!(work.matches_entry(&entry));
        assert!(!without.matches_entry(&entry));
        // A record without a profile is an entry without one.
        entry.dictation = Some(DictationRecord {
            post_process_failure: Some("{}".to_string()),
            ..Default::default()
        });
        assert!(without.matches_entry(&entry));
    }

    #[test]
    fn the_profile_choice_reads_as_the_window_sends_it() {
        let read = |json: &str| serde_json::from_str::<HistorySearchQuery>(json).expect("reads");
        let base = r#""text":"","regex":false,"case_sensitive":false,"whole_word":false,"same_window":null"#;
        assert_eq!(read(&format!("{{{base}}}")).profile, None);
        assert_eq!(
            read(&format!(
                r#"{{{base},"profile":{{"kind":"profile","id":"default"}}}}"#
            ))
            .profile,
            Some(ProfileFilter::Profile {
                id: "default".to_string()
            })
        );
        assert_eq!(
            read(&format!(r#"{{{base},"profile":{{"kind":"without"}}}}"#)).profile,
            Some(ProfileFilter::Without)
        );
    }

    // The field for the line as a whole is gone: a query that still names
    // it reads, and asks for no window.
    #[test]
    fn a_query_that_still_names_the_window_field_reads_without_it() {
        let old: HistorySearchQuery = serde_json::from_str(
            r#"{"text":"build","window":"safari","regex":false,"case_sensitive":false,
                "whole_word":false,"same_window":null}"#,
        )
        .expect("an older query reads");
        assert_eq!(old, query("build"));
        assert!(matches(&old, &text("the build hangs")));
    }

    // ---- DanyWhere (V5): the filters by what an entry is ----------------

    fn flagged(saved: bool, post_processed: bool, instructed: bool) -> Searched<'static> {
        Searched {
            texts: texts(&["the build hangs"]),
            saved,
            post_processed,
            instructed,
            ..Default::default()
        }
    }

    fn filters(saved: bool, post_processed: bool, with_instruction: bool) -> HistorySearchQuery {
        HistorySearchQuery {
            saved,
            post_processed,
            with_instruction,
            ..Default::default()
        }
    }

    #[test]
    fn each_filter_keeps_only_the_entries_it_names() {
        let plain = flagged(false, false, false);
        let kept = flagged(true, false, false);
        let processed = flagged(false, true, false);
        let instructed = flagged(false, false, true);
        assert!(matches(&filters(true, false, false), &kept));
        assert!(!matches(&filters(true, false, false), &plain));
        assert!(!matches(&filters(true, false, false), &processed));
        assert!(matches(&filters(false, true, false), &processed));
        assert!(!matches(&filters(false, true, false), &plain));
        assert!(!matches(&filters(false, true, false), &instructed));
        assert!(matches(&filters(false, false, true), &instructed));
        assert!(!matches(&filters(false, false, true), &plain));
        assert!(!matches(&filters(false, false, true), &kept));
        // Without a filter every one of them matches.
        for entry in [&plain, &kept, &processed, &instructed] {
            assert!(matches(&filters(false, false, false), entry));
        }
    }

    #[test]
    fn the_filters_combine_with_each_other_and_with_the_text() {
        let all = flagged(true, true, true);
        let kept_processed = flagged(true, true, false);
        assert!(matches(&filters(true, true, true), &all));
        assert!(!matches(&filters(true, true, true), &kept_processed));
        assert!(matches(&filters(true, true, false), &kept_processed));
        let with_text = |text: &str| HistorySearchQuery {
            saved: true,
            ..query(text)
        };
        assert!(matches(&with_text("build"), &kept_processed));
        assert!(!matches(&with_text("holiday"), &kept_processed));
        assert!(!matches(&with_text("build"), &flagged(false, true, true)));
    }

    #[test]
    fn only_the_filters_by_steps_need_the_steps_read() {
        let compiled = |q: HistorySearchQuery| Search::new(&q).expect("compiles");
        assert!(!compiled(filters(false, false, false)).reads_steps());
        assert!(!compiled(filters(true, false, false)).reads_steps());
        assert!(compiled(filters(false, true, false)).reads_steps());
        assert!(compiled(filters(false, false, true)).reads_steps());
        assert!(compiled(filters(true, false, false)).saved_only());
        assert!(!compiled(filters(false, true, true)).saved_only());
    }

    fn ai(text: &str, instruction: Option<&str>, spoken: bool) -> HistoryVersion {
        use crate::history_versions::{VersionAuthor, VersionStep};
        let mut step = VersionStep::new(VersionAuthor::Ai, Some(2));
        step.instruction = instruction.map(str::to_string);
        step.spoken_instruction = spoken;
        HistoryVersion {
            text: text.to_string(),
            steps: vec![step],
        }
    }

    fn edited(mut version: HistoryVersion, text: &str) -> HistoryVersion {
        use crate::history_versions::{VersionAuthor, VersionStep};
        version.text = text.to_string();
        version
            .steps
            .push(VersionStep::new(VersionAuthor::User, Some(3)));
        version
    }

    #[test]
    fn a_result_counts_as_post_processed_while_an_ai_step_made_it() {
        let raw = HistoryVersion::transcription("raw words");
        assert!(!result_post_processed(std::slice::from_ref(&raw)));
        assert!(!result_post_processed(&[]));
        let clean = ai("Clean words.", None, false);
        assert!(result_post_processed(&[raw.clone(), clean.clone()]));
        // Edited by the user afterwards: still made by post-processing.
        let mine = edited(clean.clone(), "Clean words, mine.");
        assert!(result_post_processed(&[raw.clone(), mine]));
        // The transcription moved back on top: the result isn't.
        assert!(!result_post_processed(&[clean, raw.clone()]));
        // An edit of the transcription alone isn't either.
        assert!(!result_post_processed(&[raw.clone(), edited(raw, "fixed")]));
    }

    #[test]
    fn a_post_processing_with_an_instruction_counts_in_any_version() {
        let raw = HistoryVersion::transcription("raw words");
        let plain = ai("Clean words.", None, false);
        assert!(!ran_with_instruction(&[raw.clone(), plain.clone()]));
        let typed = ai("Formal words.", Some("make it formal"), false);
        assert!(ran_with_instruction(&[raw.clone(), typed.clone()]));
        // Below the result too.
        assert!(ran_with_instruction(&[raw.clone(), typed, plain.clone()]));
        let spoken = ai("Polish words.", None, true);
        assert!(ran_with_instruction(&[raw.clone(), spoken]));
        // A blank instruction is none.
        assert!(!ran_with_instruction(&[
            raw.clone(),
            ai("x", Some("  "), false)
        ]));
        // A user's edit carries no instruction.
        assert!(!ran_with_instruction(&[raw.clone(), edited(raw, "fixed")]));
    }

    #[test]
    fn an_entry_is_read_for_the_filters() {
        use crate::history_versions::test_entry;
        let raw = HistoryVersion::transcription("raw words");
        let mut entry = test_entry(vec![raw.clone()]);
        let read = |entry: &HistoryEntry| {
            let searched = Searched::of_entry(entry);
            (searched.saved, searched.post_processed, searched.instructed)
        };
        assert_eq!(read(&entry), (false, false, false));
        entry.saved = true;
        assert_eq!(read(&entry), (true, false, false));
        entry.saved = false;
        entry.spoken_instruction = Some("translate it into Polish".into());
        assert_eq!(read(&entry), (false, false, true));
        entry.spoken_instruction = None;
        entry.versions = vec![raw, ai("Formal.", Some("make it formal"), false)];
        assert_eq!(read(&entry), (false, true, true));
        let search = Search::new(&filters(false, true, true)).expect("compiles");
        assert!(search.matches_entry(&entry));
    }
}
