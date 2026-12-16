//! Named word lists. The list every dictation gets (`custom_words`, a
//! profile value like the others) always applies; at most one named
//! additional list is switched on in addition to it. The model gets
//! the additional list's words first, so they win when Whisper's prompt
//! budget is tight.

use crate::surface::Surface;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::events::{CoreEvent, EventSink};
use crate::settings::AppSettings;
use crate::settings_access::{self, SettingsAccess};

/// How long the overlay shows which list the shortcut switched to.
const SWITCH_NOTICE: std::time::Duration = std::time::Duration::from_millis(2000);

/// A named list of words that can be switched on in addition to the global
/// list.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct WordList {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub words: Vec<String>,
}

/// The additional list in use, if any. An id that no longer names a list
/// (e.g. a hand-edited store) counts as none.
pub fn active_list(settings: &AppSettings) -> Option<&WordList> {
    let id = settings.active_word_list_id.as_deref()?;
    settings.word_lists.iter().find(|list| list.id == id)
}

/// The words the model gets: the additional list's first, then the global
/// list's, each once. The speech helper drops terms from the end when
/// Whisper's prompt budget runs out, so the words switched on for the topic at
/// hand win.
pub fn merged_vocabulary(settings: &AppSettings) -> Vec<String> {
    let additional = active_list(settings).map(|list| list.words.as_slice());
    let mut merged: Vec<String> = Vec::new();
    for word in additional
        .unwrap_or_default()
        .iter()
        .chain(&settings.profile_words)
        .chain(&settings.custom_words)
    {
        if !merged.contains(word) {
            merged.push(word.clone());
        }
    }
    merged
}

/// The additional list the switch shortcut selects next: none → the first
/// list → … → the last list → none. From an id that names no list, it starts
/// at the first.
pub fn next_active_id(lists: &[WordList], current: Option<&str>) -> Option<String> {
    let next = match current.and_then(|id| lists.iter().position(|list| list.id == id)) {
        Some(index) => lists.get(index + 1),
        None => lists.first(),
    };
    next.map(|list| list.id.clone())
}

fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A word list needs a name".to_string());
    }
    Ok(name.to_string())
}

fn list_mut<'a>(settings: &'a mut AppSettings, id: &str) -> Result<&'a mut WordList, String> {
    settings
        .word_lists
        .iter_mut()
        .find(|list| list.id == id)
        .ok_or_else(|| format!("Word list '{id}' not found"))
}

/// Add a new, empty list named `name`. It isn't switched on.
pub fn add_list(
    settings: &mut AppSettings,
    name: &str,
    now_millis: i64,
) -> Result<WordList, String> {
    let name = clean_name(name)?;
    let base = format!("word_list_{now_millis}");
    let mut id = base.clone();
    let mut suffix = 1;
    while settings.word_lists.iter().any(|list| list.id == id) {
        suffix += 1;
        id = format!("{base}_{suffix}");
    }
    let list = WordList {
        id,
        name,
        words: Vec::new(),
    };
    settings.word_lists.push(list.clone());
    Ok(list)
}

/// Rename list `id`.
pub fn rename_list(settings: &mut AppSettings, id: &str, name: &str) -> Result<(), String> {
    let name = clean_name(name)?;
    list_mut(settings, id)?.name = name;
    Ok(())
}

/// Replace the words of list `id`: trimmed, without blanks, each once.
pub fn set_words(settings: &mut AppSettings, id: &str, words: Vec<String>) -> Result<(), String> {
    let mut cleaned: Vec<String> = Vec::new();
    for word in words {
        let word = word.trim().to_string();
        if !word.is_empty() && !cleaned.contains(&word) {
            cleaned.push(word);
        }
    }
    list_mut(settings, id)?.words = cleaned;
    Ok(())
}

/// Delete list `id`. Deleting the active list leaves only the global list.
pub fn remove_list(settings: &mut AppSettings, id: &str) -> Result<(), String> {
    let before = settings.word_lists.len();
    settings.word_lists.retain(|list| list.id != id);
    if settings.word_lists.len() == before {
        return Err(format!("Word list '{id}' not found"));
    }
    if settings.active_word_list_id.as_deref() == Some(id) {
        settings.active_word_list_id = None;
    }
    Ok(())
}

/// Switch on list `id`, or only the global list with `None`.
pub fn set_active(settings: &mut AppSettings, id: Option<&str>) -> Result<(), String> {
    if let Some(id) = id {
        if !settings.word_lists.iter().any(|list| list.id == id) {
            return Err(format!("Word list '{id}' not found"));
        }
    }
    settings.active_word_list_id = id.map(str::to_string);
    Ok(())
}

/// Tell the settings window and the tray that the lists changed.
fn changed<A: EventSink + Surface>(app: &A) {
    app.send(CoreEvent::SettingsChanged {
        setting: "word_lists",
    });
    app.rebuild_tray_menu();
}

/// Apply `change` to the stored settings and save them if it succeeds; the
/// window and the tray hear of it.
pub fn change<A: SettingsAccess + EventSink + Surface, T>(
    app: &A,
    change: impl FnOnce(&mut AppSettings) -> Result<T, String>,
) -> Result<T, String> {
    let mut result = None;
    settings_access::update(app, |settings| {
        result = Some(change(settings)?);
        Ok(())
    })?;
    changed(app);
    Ok(result.expect("a change that landed"))
}

/// The switch shortcut: activate the next additional list and say which one
/// is now in use. While a recording or transcription owns the overlay, only
/// the settings and the tray change.
pub fn switch_to_next<A: SettingsAccess + EventSink + Surface>(app: &A) {
    let Ok((_, settings)) = settings_access::update(app, |settings| {
        settings.active_word_list_id = next_active_id(
            &settings.word_lists,
            settings.active_word_list_id.as_deref(),
        );
        Ok(())
    }) else {
        return;
    };
    let list = active_list(&settings);
    let name = list.map(|list| list.name.clone());
    log::info!(
        "Word list switched to {}",
        list.map_or("the global list only", |list| list.id.as_str())
    );
    changed(app);
    announce_switch(app, name);
}

/// Says in the overlay which additional list is now in use (`name`; `None`:
/// only the global list), unless a recording or transcription owns it.
pub fn announce_switch(surface: &dyn Surface, name: Option<String>) {
    if !surface.overlay_session_showing() {
        surface.show_word_list_notice(name, SWITCH_NOTICE);
    }
}

/// Switch on list `id` (`None`: only the global list) from the tray.
pub fn select_from_tray<A: SettingsAccess + EventSink + Surface>(
    app: &A,
    id: Option<&str>,
) -> Result<(), String> {
    change(app, |settings| set_active(settings, id))
}

/// DanyWhere: replaces the active profile's own word list, which always
/// applies in that profile, before `custom_words`.
pub fn set_profile_words(app: &impl SettingsAccess, words: Vec<String>) -> Result<(), String> {
    settings_access::update(app, |settings| {
        settings.profile_words = words;
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::testing::{RecordingSurface, SurfaceCall};

    fn two_lists() -> AppSettings {
        let mut settings = AppSettings::default();
        add_list(&mut settings, "Work", 1).expect("added");
        add_list(&mut settings, "Home", 2).expect("added");
        settings.active_word_list_id = None;
        settings
    }

    // DanyWhere: the switch goes through the ports (strand W4b): it stores
    // the next list, tells the window and the tray, and names the list.
    #[test]
    fn the_switch_stores_the_next_list_and_names_it() {
        use crate::surface::testing::SurfaceCall;
        let app = crate::fake_app::FakeApp::with(&two_lists());
        switch_to_next(&app);
        let stored = app.settings();
        let work = stored.word_lists[0].clone();
        assert_eq!(
            stored.active_word_list_id.as_deref(),
            Some(work.id.as_str())
        );
        assert!(matches!(
            app.sink.take().as_slice(),
            [CoreEvent::SettingsChanged {
                setting: "word_lists"
            }]
        ));
        assert_eq!(
            app.surface.take(),
            vec![
                SurfaceCall::RebuildTrayMenu,
                SurfaceCall::WordListNotice(Some(work.name), SWITCH_NOTICE),
            ]
        );
    }

    #[test]
    fn a_refused_change_stores_nothing_and_tells_no_one() {
        let app = crate::fake_app::FakeApp::with(&two_lists());
        // The first read completes the stored settings and writes them back.
        app.settings();
        let writes = app.file.writes();
        assert!(change(&app, |settings| set_active(settings, Some("gone"))).is_err());
        assert_eq!(app.file.writes(), writes);
        assert!(app.sink.take().is_empty());
        assert!(app.surface.take().is_empty());
        let landed = change(&app, |settings| add_list(settings, "Travel", 3));
        assert_eq!(landed.expect("added").name, "Travel");
        assert_eq!(app.sink.take().len(), 1);
    }

    // DanyWhere: the switch's notice goes through the `Surface` port (1d2).
    #[test]
    fn a_switch_names_the_list_in_the_overlay_unless_a_session_owns_it() {
        let surface = RecordingSurface::default();
        announce_switch(&surface, Some("Work".to_string()));
        assert_eq!(
            surface.take(),
            vec![SurfaceCall::WordListNotice(
                Some("Work".to_string()),
                SWITCH_NOTICE
            )]
        );
        surface.set_session_showing(true);
        announce_switch(&surface, None);
        assert_eq!(surface.take(), vec![]);
    }

    fn list(id: &str, words: &[&str]) -> WordList {
        WordList {
            id: id.to_string(),
            name: id.to_uppercase(),
            words: words.iter().map(|w| w.to_string()).collect(),
        }
    }

    fn settings(global: &[&str], lists: Vec<WordList>, active: Option<&str>) -> AppSettings {
        AppSettings {
            custom_words: global.iter().map(|w| w.to_string()).collect(),
            word_lists: lists,
            active_word_list_id: active.map(str::to_string),
            ..Default::default()
        }
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    // ---- What the model gets --------------------------------------------

    #[test]
    fn without_an_additional_list_the_model_gets_the_global_list() {
        let s = settings(
            &["Sayuri", "DanyWhere"],
            vec![list("work", &["Jira"])],
            None,
        );
        assert_eq!(merged_vocabulary(&s), strings(&["Sayuri", "DanyWhere"]));
        assert!(active_list(&s).is_none());
    }

    #[test]
    fn the_active_list_comes_first_then_the_global_list() {
        let s = settings(
            &["Sayuri", "DanyWhere"],
            vec![
                list("work", &["Jira", "Confluence"]),
                list("code", &["Rust"]),
            ],
            Some("work"),
        );
        assert_eq!(
            merged_vocabulary(&s),
            strings(&["Jira", "Confluence", "Sayuri", "DanyWhere"])
        );
        assert_eq!(active_list(&s).map(|l| l.id.as_str()), Some("work"));
    }

    #[test]
    fn each_word_goes_to_the_model_once() {
        let s = settings(
            &["Claude", "Sayuri", "Claude"],
            vec![list("code", &["Rust", "Claude", "Rust"])],
            Some("code"),
        );
        assert_eq!(
            merged_vocabulary(&s),
            strings(&["Rust", "Claude", "Sayuri"])
        );
    }

    // DanyWhere: three tiers with profiles.
    #[test]
    fn the_model_gets_the_additional_then_the_profile_then_the_global_words() {
        let mut s = settings(
            &["Sayuri", "DanyWhere"],
            vec![list("code", &["Rust"])],
            Some("code"),
        );
        s.profile_words = strings(&["Kubernetes", "Helm"]);
        assert_eq!(
            merged_vocabulary(&s),
            strings(&["Rust", "Kubernetes", "Helm", "Sayuri", "DanyWhere"])
        );
        s.active_word_list_id = None;
        assert_eq!(
            merged_vocabulary(&s),
            strings(&["Kubernetes", "Helm", "Sayuri", "DanyWhere"])
        );
    }

    #[test]
    fn a_word_in_several_tiers_goes_to_the_model_once_at_its_first_place() {
        let mut s = settings(
            &["Helm", "Sayuri"],
            vec![list("code", &["Rust", "Helm"])],
            Some("code"),
        );
        s.profile_words = strings(&["Rust", "Kubernetes"]);
        assert_eq!(
            merged_vocabulary(&s),
            strings(&["Rust", "Helm", "Kubernetes", "Sayuri"])
        );
    }

    #[test]
    fn an_unknown_active_list_means_only_the_global_list() {
        let s = settings(&["Sayuri"], vec![list("work", &["Jira"])], Some("gone"));
        assert_eq!(merged_vocabulary(&s), strings(&["Sayuri"]));
        assert!(active_list(&s).is_none());
    }

    // ---- The switch shortcut ----------------------------------------------

    #[test]
    fn switching_without_lists_stays_on_the_global_list() {
        assert_eq!(next_active_id(&[], None), None);
        assert_eq!(next_active_id(&[], Some("gone")), None);
    }

    #[test]
    fn switching_with_one_list_toggles_it() {
        let lists = [list("work", &[])];
        assert_eq!(next_active_id(&lists, None).as_deref(), Some("work"));
        assert_eq!(next_active_id(&lists, Some("work")), None);
    }

    #[test]
    fn switching_steps_through_the_lists_in_order_and_back_to_none() {
        let lists = [list("a", &[]), list("b", &[]), list("c", &[])];
        assert_eq!(next_active_id(&lists, None).as_deref(), Some("a"));
        assert_eq!(next_active_id(&lists, Some("a")).as_deref(), Some("b"));
        assert_eq!(next_active_id(&lists, Some("b")).as_deref(), Some("c"));
        assert_eq!(next_active_id(&lists, Some("c")), None);
    }

    #[test]
    fn switching_from_an_unknown_list_starts_at_the_first() {
        let lists = [list("a", &[]), list("b", &[])];
        assert_eq!(next_active_id(&lists, Some("gone")).as_deref(), Some("a"));
    }

    // ---- Managing the lists -----------------------------------------------

    #[test]
    fn a_new_list_is_empty_with_a_unique_id_and_a_trimmed_name() {
        let mut s = settings(&[], vec![], None);
        let first = add_list(&mut s, "  Work  ", 1_000).unwrap();
        let second = add_list(&mut s, "Code", 1_000).unwrap();
        assert_eq!(first.name, "Work");
        assert!(first.words.is_empty());
        assert_ne!(first.id, second.id);
        assert_eq!(s.word_lists, vec![first, second]);
        assert_eq!(s.active_word_list_id, None, "adding doesn't switch it on");
    }

    #[test]
    fn a_list_needs_a_name() {
        let mut s = settings(&[], vec![list("a", &[])], None);
        assert!(add_list(&mut s, "   ", 1).is_err());
        assert!(rename_list(&mut s, "a", "").is_err());
        assert_eq!(s.word_lists.len(), 1);
    }

    #[test]
    fn renaming_and_editing_a_list() {
        let mut s = settings(&[], vec![list("a", &["x"])], None);
        rename_list(&mut s, "a", " Arbeit ").unwrap();
        set_words(&mut s, "a", strings(&["Jira", "Jira", " ", "Confluence"])).unwrap();
        assert_eq!(s.word_lists[0].name, "Arbeit");
        assert_eq!(s.word_lists[0].words, strings(&["Jira", "Confluence"]));
        assert!(rename_list(&mut s, "gone", "X").is_err());
        assert!(set_words(&mut s, "gone", vec![]).is_err());
    }

    #[test]
    fn deleting_the_active_list_leaves_only_the_global_list() {
        let mut s = settings(&["g"], vec![list("a", &[]), list("b", &[])], Some("b"));
        remove_list(&mut s, "b").unwrap();
        assert_eq!(s.active_word_list_id, None);
        assert_eq!(s.word_lists, vec![list("a", &[])]);
    }

    #[test]
    fn deleting_another_list_keeps_the_active_one() {
        let mut s = settings(&["g"], vec![list("a", &[]), list("b", &[])], Some("b"));
        remove_list(&mut s, "a").unwrap();
        assert_eq!(s.active_word_list_id.as_deref(), Some("b"));
        assert!(remove_list(&mut s, "gone").is_err());
    }

    #[test]
    fn only_an_existing_list_can_be_switched_on() {
        let mut s = settings(&[], vec![list("a", &[])], None);
        set_active(&mut s, Some("a")).unwrap();
        assert_eq!(s.active_word_list_id.as_deref(), Some("a"));
        assert!(set_active(&mut s, Some("gone")).is_err());
        assert_eq!(s.active_word_list_id.as_deref(), Some("a"));
        set_active(&mut s, None).unwrap();
        assert_eq!(s.active_word_list_id, None);
    }
}
