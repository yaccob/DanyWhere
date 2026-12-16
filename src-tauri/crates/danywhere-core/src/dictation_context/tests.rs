use super::*;

fn window(app_id: &str, title: &str) -> CapturedWindow {
    CapturedWindow {
        app_id: app_id.to_string(),
        app_name: app_id.to_string(),
        title: title.to_string(),
    }
}

// --- titles ---

#[test]
fn claude_codes_spinner_and_idle_mark_are_not_part_of_the_title() {
    assert_eq!(
        clean_window_title("⠂ Release 0.1.4 durchziehen", "iTerm2").as_deref(),
        Some("Release 0.1.4 durchziehen")
    );
    assert_eq!(
        clean_window_title("✳ Release 0.1.4 durchziehen", "iTerm2").as_deref(),
        Some("Release 0.1.4 durchziehen")
    );
    assert_eq!(
        clean_window_title("◑ Dienst gebaut", "iTerm2").as_deref(),
        Some("Dienst gebaut")
    );
}

#[test]
fn an_unsaved_dot_and_an_unread_counter_are_not_part_of_the_title() {
    assert_eq!(
        clean_window_title("● main.rs — DanyWhere", "Code").as_deref(),
        Some("main.rs — DanyWhere")
    );
    assert_eq!(
        clean_window_title("(3) Inbox - Outlook", "Microsoft Edge").as_deref(),
        Some("Inbox - Outlook")
    );
    assert_eq!(
        clean_window_title("Inbox (12)", "Mail").as_deref(),
        Some("Inbox")
    );
}

#[test]
fn a_title_that_is_only_status_or_the_apps_name_is_none() {
    assert_eq!(clean_window_title("  ⠂ ", "iTerm2"), None);
    assert_eq!(clean_window_title("", "iTerm2"), None);
    assert_eq!(clean_window_title("Finder", "Finder"), None);
    assert_eq!(clean_window_title(" finder ", "Finder"), None);
}

#[test]
fn symbols_inside_a_title_stay() {
    assert_eq!(
        clean_window_title("Bild ● Build", "Notes").as_deref(),
        Some("Bild ● Build")
    );
    assert_eq!(
        clean_window_title("Version (3) notes", "Notes").as_deref(),
        Some("Version (3) notes")
    );
}

// --- settings ---

#[test]
fn excluded_apps_match_by_id_or_name_ignoring_case() {
    let excluded = default_excluded_apps();
    assert!(is_excluded_app(
        "com.1password.1password",
        "1Password 8",
        &excluded
    ));
    assert!(is_excluded_app("com.example.x", "passwörter", &excluded));
    assert!(is_excluded_app("KeePassXC.exe", "keepassxc", &excluded));
    assert!(!is_excluded_app(
        "com.googlecode.iterm2",
        "iTerm2",
        &excluded
    ));
}

/// WhatsApp's name is "\u{200e}WhatsApp" (read through Accessibility and
/// NSRunningApplication on 2026-11-29): the mark sets the text direction
/// and is invisible, so the user types "WhatsApp".
#[test]
fn a_direction_mark_in_the_name_doesnt_hide_an_excluded_app() {
    let excluded = vec!["WhatsApp".to_string()];
    assert!(is_excluded_app(
        "net.whatsapp.WhatsApp",
        "\u{200e}WhatsApp",
        &excluded
    ));
    let typed_with_mark = vec!["\u{200e}WhatsApp".to_string()];
    assert!(is_excluded_app(
        "net.whatsapp.WhatsApp",
        "WhatsApp",
        &typed_with_mark
    ));
}

#[test]
fn an_apps_name_loses_its_direction_marks() {
    assert_eq!(clean_app_name("\u{200e}WhatsApp"), "WhatsApp");
    assert_eq!(clean_app_name(" \u{200f}Signal\u{200e} "), "Signal");
    assert_eq!(clean_app_name("\u{2068}Mail\u{2069}"), "Mail");
    // Inside a name a mark stays: it may be needed there.
    assert_eq!(clean_app_name("A\u{200e}B"), "A\u{200e}B");
    assert_eq!(clean_app_name("iTerm2"), "iTerm2");
}

// --- an app whose window title doesn't tell its windows apart ---

fn signal(title: Option<&str>) -> CapturedApp {
    CapturedApp {
        app_id: "org.whispersystems.signal-desktop".to_string(),
        app_name: "Signal".to_string(),
        title: title.map(str::to_string),
    }
}

#[test]
fn an_app_without_a_title_gives_no_window_for_context() {
    assert_eq!(signal(None).window(), None);
    assert_eq!(
        signal(Some("Notiz an mich")).window(),
        Some(CapturedWindow {
            app_id: "org.whispersystems.signal-desktop".to_string(),
            app_name: "Signal".to_string(),
            title: "Notiz an mich".to_string(),
        })
    );
}

#[test]
fn windows_are_captured_while_some_dictation_can_post_process() {
    // So dictations made before "Send Context" goes on serve as context
    // too; no shortcut decides it any more (2026-11-15).
    let mut settings = crate::settings::get_default_settings();
    settings.bindings.remove("transcribe_with_context");
    settings.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
    assert!(capture_wanted(&settings));
    settings.post_process_mode = crate::settings::PostProcessMode::Never;
    assert!(!capture_wanted(&settings));
    // A profile with applications that post-processes.
    crate::profiles::ensure_profiles(&mut settings);
    let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
        values.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
    });
    mail.apps = vec!["com.apple.mail".to_string()];
    settings.profiles.push(mail);
    assert!(capture_wanted(&settings));
}

#[test]
fn the_defaults_are_an_hour_five_entries_and_4000_characters() {
    let ctx = DictationContextSettings::default();
    assert_eq!(ctx.age_limit_minutes, 60);
    assert_eq!(ctx.max_entries, 5);
    assert_eq!(ctx.char_budget, 4000);
    assert_eq!(since_timestamp(10_000, 60), 10_000 - 3600);
}

// --- selection ---

fn candidates(texts: &[(i64, &str)]) -> Vec<(i64, String)> {
    texts.iter().map(|(id, t)| (*id, t.to_string())).collect()
}

#[test]
fn the_newest_entries_go_along_oldest_first() {
    let chosen = select_context(
        candidates(&[(9, "neun"), (8, "acht"), (7, "sieben")]),
        2,
        4000,
    );
    assert_eq!(chosen, candidates(&[(8, "acht"), (9, "neun")]));
}

#[test]
fn the_oldest_drop_out_when_the_budget_is_reached() {
    let chosen = select_context(candidates(&[(3, "aaaa"), (2, "bbbb"), (1, "cccc")]), 5, 9);
    assert_eq!(chosen, candidates(&[(2, "bbbb"), (3, "aaaa")]));
}

#[test]
fn a_newest_entry_longer_than_the_budget_keeps_its_end() {
    let chosen = select_context(candidates(&[(4, "abcdefghij"), (3, "x")]), 5, 4);
    assert_eq!(chosen, candidates(&[(4, "ghij")]));
}

#[test]
fn blank_entries_are_skipped() {
    let chosen = select_context(candidates(&[(2, "  "), (1, "eins")]), 5, 100);
    assert_eq!(chosen, candidates(&[(1, "eins")]));
}

// --- the prompt block ---

fn texts(items: &[&str]) -> Vec<String> {
    items.iter().map(|t| t.to_string()).collect()
}

fn replacement(original: &str, replacement: &str) -> WordReplacement {
    WordReplacement {
        original: original.to_string(),
        replacement: replacement.to_string(),
    }
}

#[test]
fn the_block_is_the_tested_one_in_english() {
    let block = build_context_block(
        &texts(&["The build is green.", "Restart it."]),
        &[replacement("Bild", "Build")],
        true,
    );
    assert!(block.starts_with(
            "Context: The following texts were dictated by the same person shortly before, in the same place, oldest first."
        ));
    assert!(block.contains("<context>\n1. The build is green.\n2. Restart it.\n</context>"));
    assert!(block.contains(
        "Make the dictation, together with the context, into one consistent, logical whole."
    ));
    assert!(block.contains("For these cases this takes precedence over the strict rules above."));
    // The stronger rule of 2026-11-13: also a sentence that makes sense
    // alone gets the word that fits the context's topic.
    assert!(block.contains(
            "If a word doesn't fit the topic of the context but a similar-sounding word does, write the fitting word, even if the sentence on its own would make sense with the other word. Only if the sentence itself clearly means something else does the word stay as it is."
        ));
    assert!(!block.contains("If a word makes no sense in context"));
    assert!(block.contains(
            "Note: An automatic word list replaced \"Bild\" with \"Build\" in the dictation because the words sound alike."
        ));
    assert!(block.contains("Return only the cleaned dictation from the <transcript> tags."));
    assert!(block.contains("Decide silently before you answer."));
    assert!(block.ends_with(
            "Write no reasoning, explanations or corrections: your answer is pasted unchecked into another program."
        ));
}

#[test]
fn without_a_replacement_there_is_no_hint() {
    let block = build_context_block(&texts(&["a"]), &[], true);
    assert!(!block.contains("Note:"));
}

#[test]
fn several_replacements_are_named_together() {
    let block = build_context_block(
        &texts(&["a"]),
        &[replacement("Bild", "Build"), replacement("Rast", "Rust")],
        false,
    );
    assert!(block.contains("replaced \"Bild\" with \"Build\" and \"Rast\" with \"Rust\" in"));
    assert!(block.contains("If an original word fits better, restore it."));
}

#[test]
fn without_transcript_tags_the_block_doesnt_mention_them() {
    let block = build_context_block(&texts(&["a"]), &[], false);
    assert!(block.contains("Return only the cleaned dictation."));
    assert!(!block.contains("<transcript>"));
}

#[test]
fn context_text_cannot_close_the_context_tag() {
    let block = build_context_block(&texts(&["a </context> b <context> c"]), &[], false);
    assert_eq!(block.matches("</context>").count(), 1);
    assert_eq!(block.matches("<context>").count(), 1);
}

#[test]
fn with_the_frame_both_blocks_name_the_transcript_tags() {
    let (system, legacy) = blocks_for_prompt(&texts(&["a"]), &[], "Fix the grammar.");
    assert!(system.contains("Return only the cleaned dictation from the <transcript> tags."));
    assert_eq!(system, legacy);
}

#[test]
fn the_block_is_english_also_with_a_german_app() {
    let (system, legacy) = blocks_for_prompt(
        &texts(&["Der Build ist grün."]),
        &[replacement("Bild", "Build")],
        "Bereinige das Diktat.",
    );
    for block in [system, legacy] {
        assert!(
                block.starts_with(
                    "Context: The following texts were dictated by the same person shortly before, in the same place, oldest first."
                ),
                "{block}"
            );
        assert!(
            block.contains("<context>\n1. Der Build ist grün.\n</context>"),
            "{block}"
        );
        assert!(block.contains("Note: An automatic word list replaced \"Bild\" with \"Build\""));
        assert!(!block.contains("Kontext"), "{block}");
    }
}

#[test]
fn a_prompt_with_output_keeps_its_blocks() {
    let tagged = "<transcript>${output}</transcript> Fix it.";
    let (system, legacy) = blocks_for_prompt(&texts(&["a"]), &[], tagged);
    assert!(!system.contains("<transcript>"));
    assert!(legacy.contains("from the <transcript> tags"));

    let bare = "Fix it: ${output}";
    let (system, legacy) = blocks_for_prompt(&texts(&["a"]), &[], bare);
    assert!(!system.contains("<transcript>"));
    assert!(!legacy.contains("<transcript>"));
}

#[test]
fn the_block_follows_the_prompt() {
    assert_eq!(
        prompt_with_context("Prompt", Some("Block")),
        "Prompt\n\nBlock"
    );
    assert_eq!(prompt_with_context("Prompt", None), "Prompt");
}

fn query(win: Option<CapturedWindow>, before: i64, before_id: i64) -> ContextQuery {
    ContextQuery {
        text_parts: Vec::new(),
        app: win.clone().map(CapturedApp::from),
        window: win,
        // It asked for context: without a window, none was captured.
        no_app: NoApp::NotCaptured,
        before_timestamp: before,
        before_id,
        word_replacements: Vec::new(),
        misheard: Vec::new(),
        selection: None,
        dictation_language: None,
        pieces: Vec::new(),
    }
}

// DanyWhere (strand W6): History comes through the port
// `EarlierDictations`; the database's side is tested in
// `managers::history_context`.

/// History as a list: answers `found` and keeps what it was asked.
struct FakeHistory {
    found: anyhow::Result<Vec<(i64, String)>>,
    asked: std::sync::Mutex<Vec<(i64, Vec<String>)>>,
    /// The places it was asked for, in order.
    places: std::sync::Mutex<Vec<SamePlace>>,
    /// When the newest earlier entry of a place was made, however long
    /// ago.
    newest: anyhow::Result<Option<i64>>,
    /// What it was asked the newest entry of: the place and the
    /// excluded apps.
    newest_asked: std::sync::Mutex<Vec<(SamePlace, Vec<String>)>>,
    /// When its entries were made, by id; any other entry is gone.
    made: Vec<(i64, i64)>,
}

impl FakeHistory {
    fn answering(found: &[(i64, &str)]) -> Self {
        Self {
            found: Ok(candidates(found)),
            asked: std::sync::Mutex::new(Vec::new()),
            places: std::sync::Mutex::new(Vec::new()),
            newest: Ok(None),
            newest_asked: std::sync::Mutex::new(Vec::new()),
            made: Vec::new(),
        }
    }

    /// A History that can't be read.
    fn broken() -> Self {
        Self {
            found: Err(anyhow::anyhow!("the database is locked")),
            ..Self::answering(&[])
        }
    }

    /// With the newest earlier entry of any place made at `at`.
    fn with_newest(self, at: Option<i64>) -> Self {
        Self {
            newest: Ok(at),
            ..self
        }
    }

    /// With its entries made at these times, each `(id, time)`.
    fn with_made(self, made: &[(i64, i64)]) -> Self {
        Self {
            made: made.to_vec(),
            ..self
        }
    }

    fn asked(&self) -> Vec<(i64, Vec<String>)> {
        self.asked.lock().unwrap().clone()
    }

    fn places(&self) -> Vec<SamePlace> {
        self.places.lock().unwrap().clone()
    }

    fn newest_asked(&self) -> Vec<(SamePlace, Vec<String>)> {
        self.newest_asked.lock().unwrap().clone()
    }
}

impl EarlierDictations for FakeHistory {
    fn earlier_in_place(
        &self,
        place: &SamePlace,
        _query: &ContextQuery,
        since: i64,
        excluded: &[String],
    ) -> anyhow::Result<Vec<(i64, String)>> {
        self.places.lock().unwrap().push(place.clone());
        self.asked.lock().unwrap().push((since, excluded.to_vec()));
        match &self.found {
            Ok(found) => Ok(found.clone()),
            Err(e) => Err(anyhow::anyhow!("{e}")),
        }
    }

    fn newest_in_place(
        &self,
        place: &SamePlace,
        _query: &ContextQuery,
        excluded: &[String],
    ) -> anyhow::Result<Option<i64>> {
        self.newest_asked
            .lock()
            .unwrap()
            .push((place.clone(), excluded.to_vec()));
        match &self.newest {
            Ok(newest) => Ok(*newest),
            Err(e) => Err(anyhow::anyhow!("{e}")),
        }
    }

    fn made_at(&self, id: i64) -> anyhow::Result<Option<i64>> {
        Ok(self
            .made
            .iter()
            .find(|(made_id, _)| *made_id == id)
            .map(|(_, at)| *at))
    }
}

#[test]
fn earlier_dictations_come_from_history_within_the_age_limit() {
    let settings = AppSettings::default();
    let history = FakeHistory::answering(&[(3, "drei"), (2, "zwei"), (1, "eins")]);
    let win = Some(window("com.apple.mail", "Kaffee"));
    let block = context_from(
        Some(&history),
        &settings,
        "Clean it up.",
        &query(win, 10_000, 9),
    )
    .expect("a block");
    assert_eq!(block.entry_ids, vec![1, 2, 3], "oldest first");
    assert!(block.system.contains("eins"), "{}", block.system);
    assert_eq!(block.selection, None);
    let ctx = &settings.dictation_context;
    assert_eq!(
        history.asked(),
        vec![(
            since_timestamp(10_000, ctx.age_limit_minutes),
            ctx.excluded_apps.clone()
        )]
    );
}

#[test]
fn without_a_window_or_history_no_earlier_dictations_go_along() {
    let settings = AppSettings::default();
    let history = FakeHistory::answering(&[(1, "eins")]);
    assert_eq!(
        context_from(Some(&history), &settings, "p", &query(None, 10_000, 9)),
        None
    );
    assert!(history.asked().is_empty(), "no window, no question");
    let win = Some(window("com.apple.mail", "Kaffee"));
    assert_eq!(
        context_from(None, &settings, "p", &query(win.clone(), 10_000, 9)),
        None
    );
    // Nothing found, or History can't be read: no block.
    let empty = FakeHistory::answering(&[]);
    assert_eq!(
        context_from(Some(&empty), &settings, "p", &query(win.clone(), 10_000, 9)),
        None
    );
    let broken = FakeHistory::broken();
    assert_eq!(
        context_from(Some(&broken), &settings, "p", &query(win, 10_000, 9)),
        None
    );
}

// DanyWhere: what counts as the same place is the profile's choice
// (`ContextScope`): the same window, as before, or the same app.

#[test]
fn the_scope_decides_what_counts_as_the_same_place() {
    let mail = SamePlace::Window {
        app_id: "com.apple.mail".to_string(),
        title: "Kaffee".to_string(),
    };
    let in_mail = query(Some(window("com.apple.mail", "Kaffee")), 10_000, 9);
    assert_eq!(in_mail.place(ContextScope::Window), Some(mail));
    assert_eq!(
        in_mail.place(ContextScope::App),
        Some(SamePlace::App {
            app_id: "com.apple.mail".to_string()
        })
    );
    // An app whose window has no title of its own: no window, but an app.
    let in_signal = ContextQuery::for_new_dictation(Some(signal(None)), Vec::new());
    assert_eq!(in_signal.place(ContextScope::Window), None);
    assert_eq!(
        in_signal.place(ContextScope::App),
        Some(SamePlace::App {
            app_id: "org.whispersystems.signal-desktop".to_string()
        })
    );
    // No app, no place.
    let nowhere = query(None, 10_000, 9);
    assert_eq!(nowhere.place(ContextScope::Window), None);
    assert_eq!(nowhere.place(ContextScope::App), None);
}

#[test]
fn an_app_without_an_id_is_no_place() {
    // Without an id one app can't be told from another.
    let nameless = CapturedApp {
        app_id: "  ".to_string(),
        app_name: "?".to_string(),
        title: None,
    };
    let query = ContextQuery::for_new_dictation(Some(nameless), Vec::new());
    assert_eq!(query.place(ContextScope::App), None);
}

#[test]
fn with_the_window_scope_history_is_asked_for_the_window() {
    let settings = AppSettings::default();
    let history = FakeHistory::answering(&[(1, "eins")]);
    let win = Some(window("com.apple.mail", "Kaffee"));
    context_from(Some(&history), &settings, "p", &query(win, 10_000, 9)).expect("a block");
    assert_eq!(
        history.places(),
        vec![SamePlace::Window {
            app_id: "com.apple.mail".to_string(),
            title: "Kaffee".to_string(),
        }]
    );
}

#[test]
fn with_the_app_scope_history_is_asked_for_the_app_also_without_a_title() {
    let mut settings = AppSettings::default();
    settings.dictation_context.scope = ContextScope::App;
    let history = FakeHistory::answering(&[(2, "zwei"), (1, "eins")]);
    let in_signal = ContextQuery {
        before_timestamp: 10_000,
        before_id: 9,
        ..ContextQuery::for_new_dictation(Some(signal(None)), Vec::new())
    };
    let block = context_from(Some(&history), &settings, "p", &in_signal).expect("a block");
    assert_eq!(block.entry_ids, vec![1, 2], "oldest first");
    assert_eq!(
        history.places(),
        vec![SamePlace::App {
            app_id: "org.whispersystems.signal-desktop".to_string()
        }]
    );
    // The same dictation with the factory scope: no title, no context.
    let untouched = FakeHistory::answering(&[(1, "eins")]);
    assert_eq!(
        context_from(Some(&untouched), &AppSettings::default(), "p", &in_signal),
        None
    );
    assert!(untouched.places().is_empty(), "no window, no question");
}

#[test]
fn the_factory_scope_is_the_window_and_an_older_store_reads_it() {
    assert_eq!(
        DictationContextSettings::default().scope,
        ContextScope::Window
    );
    let stored: DictationContextSettings =
        serde_json::from_value(serde_json::json!({ "age_limit_minutes": 30 }))
            .expect("a store from before the scope");
    assert_eq!(stored.scope, ContextScope::Window);
    assert_eq!(stored.age_limit_minutes, 30);
    // The names the frontend sends.
    for (scope, name) in [(ContextScope::Window, "window"), (ContextScope::App, "app")] {
        assert_eq!(serde_json::to_value(scope).unwrap(), name);
        assert_eq!(
            serde_json::from_value::<ContextScope>(name.into()).unwrap(),
            scope
        );
    }
}

#[test]
fn a_query_keeps_the_window_and_the_app_in_step() {
    // A new dictation in a window with a title: both.
    let titled = signal(Some("Notiz an mich"));
    let query = ContextQuery::for_new_dictation(Some(titled.clone()), Vec::new());
    assert_eq!(query.app, Some(titled.clone()));
    assert_eq!(query.window, titled.window());
    // Without a title: the app alone.
    let query = ContextQuery::for_new_dictation(Some(signal(None)), Vec::new());
    assert_eq!(query.app, Some(signal(None)));
    assert_eq!(query.window, None);
    // Without context: neither.
    let query = query.without_context();
    assert_eq!((query.app, query.window), (None, None));
    // An entry gives what it stored, with and without a title.
    let mut entry = dictated_with("ja", None);
    let from_entry = ContextQuery::for_entry(&entry, Vec::new());
    assert_eq!(from_entry.window, entry.window_context.window());
    assert_eq!(
        from_entry.app.map(|app| (app.app_id, app.title)),
        Some(("com.apple.mail".to_string(), Some("Kaffee".to_string())))
    );
    entry.window_context.window_title = None;
    let from_entry = ContextQuery::for_entry(&entry, Vec::new());
    assert_eq!(from_entry.window, None);
    assert_eq!(
        from_entry.app.map(|app| (app.app_id, app.title)),
        Some(("com.apple.mail".to_string(), None))
    );
}

#[test]
fn a_selection_goes_along_without_history() {
    let selected = selecting(None, crate::prompt_frame::SelectionUse::Context);
    let block = context_from(None, &AppSettings::default(), "p", &selected).expect("a block");
    assert_eq!(
        block.selected_text.as_deref(),
        Some("Hättest du Donnerstag Zeit?")
    );
    assert!(block.entry_ids.is_empty());
}

// ---- What a redo sends (moved from `selected_text::history`) --------

fn coffee(sent_at: Option<i64>) -> crate::history_entry::EntrySelection {
    crate::history_entry::EntrySelection {
        text: "Hättest du Donnerstag Zeit? Liebe Grüße, Ortrun".to_string(),
        chars: 47,
        truncated: false,
        app_name: Some("Mail".to_string()),
        sent_at,
    }
}

/// An entry dictated with context and `selection`, from `transcript`.
fn dictated_with(
    transcript: &str,
    selection: Option<crate::history_entry::EntrySelection>,
) -> HistoryEntry {
    let mut entry = crate::history_versions::test_entry(vec![
        crate::history_versions::HistoryVersion::transcribed(transcript, None),
    ]);
    entry.window_context.window_app_id = Some("com.apple.mail".to_string());
    entry.window_context.window_app_name = Some("Mail".to_string());
    entry.window_context.window_title = Some("Kaffee".to_string());
    entry.window_context.context_requested = true;
    entry.selection = selection;
    entry
}

#[test]
fn a_redo_with_context_sends_the_selection_its_dictation_had() {
    use crate::prompt_frame::SelectionUse;
    let entry = dictated_with("ja Donnerstag passt mir", Some(coffee(Some(5))));
    let query = redo_query(&entry, Vec::new(), true, "ja Donnerstag passt mir", None);
    assert!(query.window.is_some());
    let selection = query.selection.expect("the selection");
    assert_eq!(selection.text, coffee(None).text);
    assert_eq!(selection.used, SelectionUse::Context);
    assert!(!selection.truncated);
    // Without context, neither the window nor the selection.
    let query = redo_query(&entry, Vec::new(), false, "ja Donnerstag passt mir", None);
    assert_eq!(query.window, None);
    assert_eq!(query.selection, None);
    // An entry without one sends none.
    let plain = dictated_with("ja", None);
    assert_eq!(
        redo_query(&plain, Vec::new(), true, "ja", None).selection,
        None
    );
}

/// The language the entry was transcribed in goes along with a redo,
/// with or without context; a new dictation's comes from its
/// transcription.
#[test]
fn a_redo_goes_with_the_language_its_entry_was_transcribed_in() {
    let mut entry = dictated_with("bueno, o sea, mañana", None);
    entry.language = Some("es".to_string());
    for with_context in [true, false] {
        let query = redo_query(&entry, Vec::new(), with_context, "mañana", None);
        assert_eq!(
            query.dictation_language.as_deref(),
            Some("es"),
            "{with_context}"
        );
    }
    entry.language = None;
    assert_eq!(
        redo_query(&entry, Vec::new(), true, "mañana", None).dictation_language,
        None
    );
    let new_dictation = ContextQuery::for_new_dictation(None, Vec::new());
    assert_eq!(new_dictation.dictation_language, None);
    assert_eq!(
        new_dictation
            .with_dictation_language(Some("hu".to_string()))
            .dictation_language
            .as_deref(),
        Some("hu")
    );
}

#[test]
fn a_redo_of_a_rework_reworks_again_and_a_cut_selection_stays_cut() {
    use crate::prompt_frame::SelectionUse;
    let mut cut = coffee(Some(5));
    cut.truncated = true;
    let entry = dictated_with("", Some(cut));
    let query = redo_query(&entry, Vec::new(), true, "", Some("mach das höflicher"));
    let selection = query.selection.expect("the selection");
    assert_eq!(selection.used, SelectionUse::Rework);
    assert!(selection.truncated);
    // With a dictation after all (transcribed again), as context.
    let query = redo_query(
        &entry,
        Vec::new(),
        true,
        "doch noch was",
        Some("mach das höflicher"),
    );
    assert_eq!(query.selection.unwrap().used, SelectionUse::Context);
}

// DanyWhere: the selected text (`selected_text`). Its explanation goes
// where the context block goes, after the earlier dictations; its text
// into the message (`prompt_frame::tagged_selection`).

/// The block of earlier dictations a test stands in for.
fn earlier_block() -> ContextBlock {
    ContextBlock {
        text_parts: Vec::new(),
        system: "EARLIER-SYSTEM".to_string(),
        legacy: "EARLIER-LEGACY".to_string(),
        entry_ids: vec![7, 8],
        selection: None,
        selected_text: None,
        selection_app: None,
        earlier: Vec::new(),
        word_replacements: Vec::new(),
        pieces: Vec::new(),
    }
}

// DanyWhere: a block carries its parts, and the same block comes of
// them again wherever a job takes them (`post_process_job`).

fn replaced(original: &str, replacement: &str) -> WordReplacement {
    WordReplacement {
        original: original.to_string(),
        replacement: replacement.to_string(),
    }
}

/// The query of a dictation in a mail window, with what the word list
/// replaced in it.
fn mail_query() -> ContextQuery {
    ContextQuery {
        word_replacements: vec![replaced("scharplight", "Sharplight")],
        ..query(Some(window("com.apple.mail", "Kaffee")), 10_000, 9)
    }
}

/// The block [`context_from`] builds for `query` and `prompt` when
/// History has three earlier dictations.
fn block_from_history(query: &ContextQuery, prompt: &str) -> ContextBlock {
    let history = FakeHistory::answering(&[(3, "drei"), (2, "zwei"), (1, "eins")]);
    context_from(Some(&history), &AppSettings::default(), prompt, query).expect("a block")
}

/// `block` built again from the parts it carries, for `prompt`.
fn rebuilt(block: &ContextBlock, prompt: &str) -> Option<ContextBlock> {
    let selection = block
        .selected_text
        .as_ref()
        .zip(block.selection)
        .map(|(text, used)| PromptSelection {
            text: text.clone(),
            used,
            truncated: false,
        });
    // The application goes beside the parts, as a job carries it
    // (`post_process_job`).
    context_from_parts(
        &block.earlier,
        &block.word_replacements,
        selection.as_ref(),
        prompt,
    )
    .map(|rebuilt| ContextBlock {
        selection_app: block.selection_app.clone(),
        ..rebuilt
    })
}

#[test]
fn a_block_carries_the_parts_it_was_built_from() {
    let block = block_from_history(&mail_query(), "Clean it up.");
    assert_eq!(block.earlier, ["eins", "zwei", "drei"], "oldest first");
    assert_eq!(
        block.word_replacements,
        vec![replaced("scharplight", "Sharplight")]
    );
    // With a selection as context the earlier dictations stay its
    // parts; a rework asks for none.
    let with_context = ContextQuery {
        selection: selecting(None, crate::prompt_frame::SelectionUse::Context).selection,
        ..mail_query()
    };
    let block = block_from_history(&with_context, "Clean it up.");
    assert_eq!(block.earlier, ["eins", "zwei", "drei"]);
    assert_eq!(
        block.word_replacements,
        vec![replaced("scharplight", "Sharplight")]
    );
    let rework = ContextQuery {
        selection: selecting(None, crate::prompt_frame::SelectionUse::Rework).selection,
        ..mail_query()
    };
    let block = block_from_history(&rework, "Clean it up.");
    assert!(block.earlier.is_empty());
    assert!(block.word_replacements.is_empty());
}

#[test]
fn the_same_block_comes_of_its_parts_again_without_its_entries() {
    let context = ContextQuery {
        selection: selecting(None, crate::prompt_frame::SelectionUse::Context).selection,
        ..mail_query()
    };
    let rework = ContextQuery {
        selection: selecting(None, crate::prompt_frame::SelectionUse::Rework).selection,
        ..mail_query()
    };
    let selection_alone = selecting(None, crate::prompt_frame::SelectionUse::Context);
    for prompt in [
        // The frame, a prompt with the placeholder, and one with the
        // placeholder inside its own tags: each has its own block.
        "Clean it up.",
        "Clean this up: ${output}",
        "Clean up what is in <transcript>${output}</transcript>.",
    ] {
        for query in [&mail_query(), &context, &rework] {
            let block = block_from_history(query, prompt);
            let again = rebuilt(&block, prompt).expect("a block of its parts");
            assert_eq!(
                again,
                ContextBlock {
                    entry_ids: Vec::new(),
                    ..block
                },
                "{prompt}"
            );
        }
        // A selection without History, too.
        let block =
            context_from(None, &AppSettings::default(), prompt, &selection_alone).expect("a block");
        assert_eq!(rebuilt(&block, prompt), Some(block), "{prompt}");
    }
}

#[test]
fn no_parts_are_no_block() {
    assert_eq!(context_from_parts(&[], &[], None, "Clean it up."), None);
    // What the word list replaced is a hint in the earlier dictations'
    // block, and nothing without them.
    assert_eq!(
        context_from_parts(
            &[],
            &[replaced("scharplight", "Sharplight")],
            None,
            "Clean it up."
        ),
        None
    );
}

fn selecting(
    window: Option<CapturedWindow>,
    used: crate::prompt_frame::SelectionUse,
) -> ContextQuery {
    ContextQuery {
        selection: Some(PromptSelection {
            text: "Hättest du Donnerstag Zeit?".to_string(),
            used,
            truncated: false,
        }),
        ..query(window, 1_000, i64::MAX)
    }
}

#[test]
fn the_selection_block_follows_the_earlier_dictations_block() {
    use crate::prompt_frame::SELECTED_TEXT_CONTEXT_TEXT;
    let selected = selecting(
        Some(window("Notes", "Notes.txt")),
        crate::prompt_frame::SelectionUse::Context,
    );
    let block = with_selection(|| Some(earlier_block()), &selected).expect("a block");
    assert_eq!(
        block.system,
        format!("EARLIER-SYSTEM\n\n{SELECTED_TEXT_CONTEXT_TEXT}")
    );
    assert_eq!(
        block.legacy,
        format!("EARLIER-LEGACY\n\n{SELECTED_TEXT_CONTEXT_TEXT}")
    );
    assert_eq!(block.entry_ids, vec![7, 8]);
    assert_eq!(
        block.selection,
        Some(crate::prompt_frame::SelectionUse::Context)
    );
    assert_eq!(
        block.selected_text.as_deref(),
        Some("Hättest du Donnerstag Zeit?")
    );
    // Without a selection, the earlier dictations as before.
    assert_eq!(
        with_selection(
            || Some(earlier_block()),
            &query(Some(window("Notes", "Notes.txt")), 1_000, i64::MAX)
        ),
        Some(earlier_block())
    );
}

#[test]
fn a_selection_goes_along_without_a_window() {
    let selected = selecting(None, crate::prompt_frame::SelectionUse::Context);
    let block = with_selection(|| None, &selected).expect("a block for the selection alone");
    assert_eq!(
        block.system,
        crate::prompt_frame::SELECTED_TEXT_CONTEXT_TEXT
    );
    assert_eq!(
        block.legacy,
        crate::prompt_frame::SELECTED_TEXT_CONTEXT_TEXT
    );
    assert!(block.entry_ids.is_empty());
    assert_eq!(
        block.selected_text.as_deref(),
        Some("Hättest du Donnerstag Zeit?")
    );
    // Neither: no block.
    assert_eq!(with_selection(|| None, &query(None, 1_000, i64::MAX)), None);
}

/// Claude's decision (2026-11-30, to confirm): the earlier dictations'
/// block asks for "the cleaned dictation from the <transcript> tags",
/// which a rework hasn't; B7 was measured without it.
#[test]
fn a_rework_sends_no_earlier_dictations() {
    let selected = selecting(
        Some(window("Notes", "Notes.txt")),
        crate::prompt_frame::SelectionUse::Rework,
    );
    let block = with_selection(
        || panic!("a rework doesn't look for earlier dictations"),
        &selected,
    )
    .expect("a block");
    assert_eq!(block.system, crate::prompt_frame::SELECTED_TEXT_REWORK_TEXT);
    assert!(block.entry_ids.is_empty());
    assert_eq!(
        block.selection,
        Some(crate::prompt_frame::SelectionUse::Rework)
    );
}

// DanyWhere: what became of the context from earlier dictations
// (`EntryContextOutcome`), which History keeps with the entry: how many
// went along and from where, or why none did.

use super::EntryContextOutcome as Outcome;

/// The query of a dictation in a mail window that ended at 10 000, as
/// entry 9.
fn in_mail() -> ContextQuery {
    query(Some(window("com.apple.mail", "Kaffee")), 10_000, 9)
}

/// The query of a dictation in Signal, whose window has no title of its
/// own, that ended at 10 000.
fn in_signal() -> ContextQuery {
    ContextQuery {
        before_timestamp: 10_000,
        before_id: 9,
        ..ContextQuery::for_new_dictation(Some(signal(None)), Vec::new())
    }
}

/// Settings with the same app as the place.
fn app_scope() -> AppSettings {
    let mut settings = AppSettings::default();
    settings.dictation_context.scope = ContextScope::App;
    settings
}

/// Both scopes, the factory one first.
fn both_scopes() -> [AppSettings; 2] {
    [AppSettings::default(), app_scope()]
}

/// What became of the context of `query` with `settings` and `history`.
fn outcome_of(
    history: &FakeHistory,
    settings: &AppSettings,
    query: &ContextQuery,
) -> Option<Outcome> {
    context_found(Some(history), settings, "Clean it up.", query).outcome
}

#[test]
fn earlier_dictations_that_went_along_are_counted_with_their_place_and_the_oldest() {
    let history = FakeHistory::answering(&[(3, "drei"), (2, "zwei"), (1, "eins")]).with_made(&[
        (1, 9_100),
        (2, 9_400),
        (3, 9_700),
    ]);
    let found = context_found(
        Some(&history),
        &AppSettings::default(),
        "Clean it up.",
        &in_mail(),
    );
    assert_eq!(found.block.expect("a block").entry_ids, vec![1, 2, 3]);
    assert_eq!(
        found.outcome,
        Some(Outcome::Sent {
            scope: ContextScope::Window,
            count: 3,
            oldest_at: Some(9_100),
        })
    );
    // From the same app, also without a title.
    let history =
        FakeHistory::answering(&[(2, "zwei"), (1, "eins")]).with_made(&[(1, 9_100), (2, 9_400)]);
    assert_eq!(
        outcome_of(&history, &app_scope(), &in_signal()),
        Some(Outcome::Sent {
            scope: ContextScope::App,
            count: 2,
            oldest_at: Some(9_100),
        })
    );
    // An oldest entry that is gone meanwhile leaves its time out.
    let history = FakeHistory::answering(&[(2, "zwei"), (1, "eins")]).with_made(&[(2, 9_400)]);
    assert_eq!(
        outcome_of(&history, &AppSettings::default(), &in_mail()),
        Some(Outcome::Sent {
            scope: ContextScope::Window,
            count: 2,
            oldest_at: None,
        })
    );
}

#[test]
fn a_dictation_that_did_not_ask_for_context_says_so() {
    let history = FakeHistory::answering(&[(1, "eins")]);
    for settings in both_scopes() {
        for query in [in_mail().without_context(), ContextQuery::default()] {
            assert_eq!(
                outcome_of(&history, &settings, &query),
                Some(Outcome::NotAsked)
            );
        }
    }
    assert!(history.asked().is_empty(), "nothing asked for, no question");
}

#[test]
fn an_app_excluded_at_the_capture_takes_no_context_along() {
    let history = FakeHistory::answering(&[(1, "eins")]);
    let query = ContextQuery::for_capture(&FrontCapture::Excluded, Vec::new());
    assert_eq!(query.app, None, "nothing of an excluded app is kept");
    for settings in both_scopes() {
        assert_eq!(
            outcome_of(&history, &settings, &query),
            Some(Outcome::AppExcluded)
        );
    }
    assert!(history.asked().is_empty(), "no app, no question");
}

#[test]
fn an_app_on_the_exclusion_list_takes_no_context_along_though_it_has_a_place() {
    // An entry whose app was excluded only after it was dictated there:
    // it has its window, and History gives none of that app's entries.
    let history = FakeHistory::answering(&[]).with_newest(Some(9_900));
    let vault = query(Some(window("com.1password.1password", "Vault")), 10_000, 9);
    for settings in both_scopes() {
        let found = context_found(Some(&history), &settings, "Clean it up.", &vault);
        assert_eq!(found.block, None);
        assert_eq!(found.outcome, Some(Outcome::AppExcluded));
    }
    assert_eq!(history.asked().len(), 2, "its place was asked for");
    assert!(
        history.newest_asked().is_empty(),
        "how old its entries are doesn't matter"
    );
}

#[test]
fn a_dictation_without_a_captured_app_says_so() {
    let history = FakeHistory::answering(&[(1, "eins")]);
    let queries = [
        ContextQuery::for_capture(&FrontCapture::Nothing, Vec::new()),
        ContextQuery::for_new_dictation(None, Vec::new()),
    ];
    for settings in both_scopes() {
        for query in &queries {
            assert_eq!(outcome_of(&history, &settings, query), Some(Outcome::NoApp));
        }
    }
    // An app without an id can't be told from another: where context
    // goes by the app, that is no app.
    let nameless = ContextQuery::for_new_dictation(
        Some(CapturedApp {
            app_id: "  ".to_string(),
            app_name: "?".to_string(),
            title: None,
        }),
        Vec::new(),
    );
    assert_eq!(
        outcome_of(&history, &app_scope(), &nameless),
        Some(Outcome::NoApp)
    );
    assert!(history.asked().is_empty(), "no app, no question");
}

#[test]
fn a_window_without_a_title_takes_no_context_along_unless_context_goes_by_the_app() {
    let history = FakeHistory::answering(&[(2, "zwei"), (1, "eins")]).with_made(&[(1, 9_100)]);
    let found = context_found(
        Some(&history),
        &AppSettings::default(),
        "Clean it up.",
        &in_signal(),
    );
    assert_eq!(found.block, None);
    assert_eq!(found.outcome, Some(Outcome::NoTitle));
    assert!(history.asked().is_empty(), "no window, no question");
    // The same dictation where the same app is the place.
    assert_eq!(
        outcome_of(&history, &app_scope(), &in_signal()),
        Some(Outcome::Sent {
            scope: ContextScope::App,
            count: 2,
            oldest_at: Some(9_100),
        })
    );
}

#[test]
fn a_place_without_an_earlier_dictation_says_so() {
    let settings = AppSettings::default();
    let empty = FakeHistory::answering(&[]);
    assert_eq!(
        outcome_of(&empty, &settings, &in_mail()),
        Some(Outcome::NoneEarlier {
            scope: ContextScope::Window
        })
    );
    // It asked for the newest one of the same place, however old.
    assert_eq!(
        empty.newest_asked(),
        vec![(
            SamePlace::Window {
                app_id: "com.apple.mail".to_string(),
                title: "Kaffee".to_string(),
            },
            settings.dictation_context.excluded_apps.clone()
        )]
    );
    let empty = FakeHistory::answering(&[]);
    assert_eq!(
        outcome_of(&empty, &app_scope(), &in_mail()),
        Some(Outcome::NoneEarlier {
            scope: ContextScope::App
        })
    );
    assert_eq!(
        empty.newest_asked()[0].0,
        SamePlace::App {
            app_id: "com.apple.mail".to_string()
        }
    );
    // Earlier dictations within the age limit that are all blank are
    // none.
    let blank = FakeHistory::answering(&[(2, "  "), (1, "")]).with_newest(Some(9_900));
    assert_eq!(
        outcome_of(&blank, &settings, &in_mail()),
        Some(Outcome::NoneEarlier {
            scope: ContextScope::Window
        })
    );
}

#[test]
fn an_earlier_dictation_past_the_age_limit_says_how_old_it_is() {
    let settings = AppSettings::default();
    assert_eq!(settings.dictation_context.age_limit_minutes, 60);
    // The newest one was made 125 minutes before.
    let old = FakeHistory::answering(&[]).with_newest(Some(10_000 - 125 * 60));
    assert_eq!(
        outcome_of(&old, &settings, &in_mail()),
        Some(Outcome::TooOld {
            scope: ContextScope::Window,
            age_minutes: 125,
            limit_minutes: 60,
        })
    );
    // A second past the limit counts as a minute begun, so the age is
    // always above the limit.
    let just_past = FakeHistory::answering(&[]).with_newest(Some(10_000 - 60 * 60 - 1));
    assert_eq!(
        outcome_of(&just_past, &settings, &in_mail()),
        Some(Outcome::TooOld {
            scope: ContextScope::Window,
            age_minutes: 61,
            limit_minutes: 60,
        })
    );
    // Exactly at the limit it is not too old.
    let at_the_limit = FakeHistory::answering(&[]).with_newest(Some(10_000 - 60 * 60));
    assert_eq!(
        outcome_of(&at_the_limit, &settings, &in_mail()),
        Some(Outcome::NoneEarlier {
            scope: ContextScope::Window
        })
    );
    // The limit and the place are the settings'.
    let mut settings = app_scope();
    settings.dictation_context.age_limit_minutes = 5;
    let old = FakeHistory::answering(&[]).with_newest(Some(10_000 - 5 * 60 - 30));
    assert_eq!(
        outcome_of(&old, &settings, &in_mail()),
        Some(Outcome::TooOld {
            scope: ContextScope::App,
            age_minutes: 6,
            limit_minutes: 5,
        })
    );
}

#[test]
fn a_rework_says_that_it_takes_no_earlier_dictations_along() {
    use crate::prompt_frame::SelectionUse;
    let mail = || Some(window("com.apple.mail", "Kaffee"));
    let history = FakeHistory::answering(&[(1, "eins")]).with_made(&[(1, 900)]);
    let found = context_found(
        Some(&history),
        &AppSettings::default(),
        "Clean it up.",
        &selecting(mail(), SelectionUse::Rework),
    );
    assert_eq!(found.outcome, Some(Outcome::Rework));
    let block = found.block.expect("the selection's block");
    assert!(block.entry_ids.is_empty());
    assert!(history.asked().is_empty(), "a rework asks for none");
    // Also without History, and without a window.
    assert_eq!(
        context_found(
            None,
            &AppSettings::default(),
            "Clean it up.",
            &selecting(None, SelectionUse::Rework),
        )
        .outcome,
        Some(Outcome::Rework)
    );
    // A selection that goes along as context changes nothing about the
    // earlier dictations.
    assert_eq!(
        outcome_of(
            &history,
            &AppSettings::default(),
            &selecting(mail(), SelectionUse::Context)
        ),
        Some(Outcome::Sent {
            scope: ContextScope::Window,
            count: 1,
            oldest_at: Some(900),
        })
    );
}

#[test]
fn a_history_that_is_not_there_or_cannot_be_read_gives_no_outcome() {
    let settings = AppSettings::default();
    assert_eq!(
        context_found(None, &settings, "Clean it up.", &in_mail()).outcome,
        None
    );
    assert_eq!(
        outcome_of(&FakeHistory::broken(), &settings, &in_mail()),
        None
    );
    // Nor when it can't say when the newest earlier dictation was made.
    let half_broken = FakeHistory {
        newest: Err(anyhow::anyhow!("the database is locked")),
        ..FakeHistory::answering(&[])
    };
    assert_eq!(outcome_of(&half_broken, &settings, &in_mail()), None);
    assert_eq!(half_broken.newest_asked().len(), 1);
}

#[test]
fn the_block_is_the_same_with_and_without_its_outcome() {
    use crate::prompt_frame::SelectionUse;
    let mail = || Some(window("com.apple.mail", "Kaffee"));
    let queries = [
        in_mail(),
        in_signal(),
        in_mail().without_context(),
        mail_query(),
        selecting(mail(), SelectionUse::Context),
        selecting(mail(), SelectionUse::Rework),
        selecting(None, SelectionUse::Context),
    ];
    let three: &[(i64, &str)] = &[(3, "drei"), (2, "zwei"), (1, "eins")];
    let none: &[(i64, &str)] = &[];
    for settings in both_scopes() {
        for query in &queries {
            for found in [three, none] {
                let history = FakeHistory::answering(found);
                assert_eq!(
                    context_found(Some(&history), &settings, "Clean it up.", query).block,
                    context_from(Some(&history), &settings, "Clean it up.", query),
                    "{query:?}"
                );
            }
            assert_eq!(
                context_found(None, &settings, "Clean it up.", query).block,
                context_from(None, &settings, "Clean it up.", query),
                "{query:?}"
            );
        }
    }
}

/// One outcome of each kind but "sent".
fn reasons() -> Vec<Outcome> {
    vec![
        Outcome::NotAsked,
        Outcome::AppExcluded,
        Outcome::NoApp,
        Outcome::NoTitle,
        Outcome::NoneEarlier {
            scope: ContextScope::App,
        },
        Outcome::TooOld {
            scope: ContextScope::Window,
            age_minutes: 125,
            limit_minutes: 60,
        },
        Outcome::Rework,
    ]
}

#[test]
fn earlier_dictations_that_never_left_the_computer_are_no_outcome() {
    let sent = Outcome::Sent {
        scope: ContextScope::Window,
        count: 2,
        oldest_at: Some(100),
    };
    assert_eq!(sent.clone().as_it_went(&[1, 2]), Some(sent.clone()));
    // The request was never made.
    assert_eq!(sent.as_it_went(&[]), None);
    // Why none went along stays, whether or not a request was made.
    for reason in reasons() {
        assert_eq!(reason.clone().as_it_went(&[]), Some(reason));
    }
}

#[test]
fn an_outcome_is_stored_by_its_kind() {
    let sent_from_the_window = Outcome::Sent {
        scope: ContextScope::Window,
        count: 2,
        oldest_at: Some(1_795_300_000),
    };
    let sent_from_the_app = Outcome::Sent {
        scope: ContextScope::App,
        count: 1,
        oldest_at: None,
    };
    let stored = [
        r#"{"kind":"sent","scope":"window","count":2,"oldest_at":1795300000}"#,
        r#"{"kind":"sent","scope":"app","count":1,"oldest_at":null}"#,
        r#"{"kind":"not_asked"}"#,
        r#"{"kind":"app_excluded"}"#,
        r#"{"kind":"no_app"}"#,
        r#"{"kind":"no_title"}"#,
        r#"{"kind":"none_earlier","scope":"app"}"#,
        r#"{"kind":"too_old","scope":"window","age_minutes":125,"limit_minutes":60}"#,
        r#"{"kind":"rework"}"#,
    ];
    let outcomes: Vec<Outcome> = [sent_from_the_window, sent_from_the_app]
        .into_iter()
        .chain(reasons())
        .collect();
    assert_eq!(outcomes.len(), stored.len());
    for (outcome, json) in outcomes.iter().zip(stored) {
        assert_eq!(serde_json::to_string(outcome).unwrap(), json);
        assert_eq!(&serde_json::from_str::<Outcome>(json).unwrap(), outcome);
    }
}

#[test]
fn an_entry_without_an_outcome_is_stored_and_read_as_before() {
    let entry = EntryWindowContext {
        window_app_id: Some("com.apple.mail".to_string()),
        window_app_name: Some("Mail".to_string()),
        window_title: Some("Kaffee".to_string()),
        context_requested: true,
        context_entry_ids: vec![7],
        sent_as_context_at: Some(5),
        maybe_sent_as_context_at: None,
        word_replacements: Vec::new(),
        context_outcome: None,
    };
    let before = concat!(
        r#"{"window_app_id":"com.apple.mail","window_app_name":"Mail","#,
        r#""window_title":"Kaffee","context_requested":true,"context_entry_ids":[7],"#,
        r#""sent_as_context_at":5,"word_replacements":[]}"#
    );
    assert_eq!(serde_json::to_string(&entry).unwrap(), before);
    // What was written before the outcome reads without one.
    assert_eq!(
        serde_json::from_str::<EntryWindowContext>(before).unwrap(),
        entry
    );
    // With an outcome, it comes last.
    let with_outcome = EntryWindowContext {
        context_outcome: Some(Outcome::NoTitle),
        ..entry
    };
    let json = serde_json::to_string(&with_outcome).unwrap();
    assert!(
        json.ends_with(r#""word_replacements":[],"context_outcome":{"kind":"no_title"}}"#),
        "{json}"
    );
    assert_eq!(
        serde_json::from_str::<EntryWindowContext>(&json).unwrap(),
        with_outcome
    );
}

#[test]
fn a_query_says_why_it_names_no_app() {
    // Nothing asked for.
    assert_eq!(ContextQuery::default().no_app, NoApp::NotAsked);
    assert_eq!(in_mail().without_context().no_app, NoApp::NotAsked);
    // Asked for in an app the settings exclude.
    let excluded = ContextQuery::for_capture(&FrontCapture::Excluded, Vec::new());
    assert_eq!(
        (
            excluded.app.clone(),
            excluded.window.clone(),
            excluded.no_app
        ),
        (None, None, NoApp::Excluded)
    );
    assert_eq!(excluded.without_context().no_app, NoApp::NotAsked);
    // Asked for, and no app captured.
    assert_eq!(
        ContextQuery::for_new_dictation(None, Vec::new()).no_app,
        NoApp::NotCaptured
    );
    let nothing = ContextQuery::for_capture(&FrontCapture::Nothing, Vec::new());
    assert_eq!((nothing.app, nothing.no_app), (None, NoApp::NotCaptured));
    // A captured app is the query's app, with its window when it has a
    // title.
    let titled = signal(Some("Notiz an mich"));
    let captured = ContextQuery::for_capture(&FrontCapture::App(titled.clone()), Vec::new());
    assert_eq!(captured.window, titled.window());
    assert_eq!(captured.app, Some(titled));
    // An entry without an app: none was captured for it, and a redo
    // without context didn't ask.
    let mut entry = dictated_with("ja", None);
    entry.window_context.window_app_id = None;
    assert_eq!(
        ContextQuery::for_entry(&entry, Vec::new()).no_app,
        NoApp::NotCaptured
    );
    assert_eq!(
        redo_query(&entry, Vec::new(), true, "ja", None).no_app,
        NoApp::NotCaptured
    );
    assert_eq!(
        redo_query(&entry, Vec::new(), false, "ja", None).no_app,
        NoApp::NotAsked
    );
}

#[test]
fn a_capture_gives_its_app_only_when_it_captured_one() {
    let app = signal(None);
    assert_eq!(FrontCapture::App(app.clone()).app(), Some(&app));
    assert_eq!(FrontCapture::Excluded.app(), None);
    assert_eq!(FrontCapture::Nothing.app(), None);
    assert_eq!(
        FrontCapture::from(Some(app.clone())),
        FrontCapture::App(app)
    );
    assert_eq!(
        FrontCapture::from(None::<CapturedApp>),
        FrontCapture::Nothing
    );
    assert_eq!(FrontCapture::default(), FrontCapture::Nothing);
}
