//! Many own values reset at once, a page's or the whole profile's, and taken
//! back as one.

use super::*;

/// Work with values, lists, shortcuts and a key of its own, a list of the
/// defaults switched off, and, `drawn`, a workflow a person changed.
fn with_much_of_its_own(drawn: bool) -> MemoryFile {
    let memory = stored();
    for (field, value) in [
        ("selected_language", json!("de")),
        ("sound_theme", json!("pop")),
        ("post_process_mode", json!("always")),
        // Its own, though the default is the same.
        ("vad_enabled", json!(now(&memory).vad_enabled)),
    ] {
        set(&memory, &work(), field, value);
    }
    put_entry(&memory, &work(), "word_lists", "a", list("a", &["Ada"]));
    put_entry(&memory, &work(), "word_lists", "w", list("w", &["Graz"]));
    put_entry(&memory, &work(), "end_keys", "end_1", end("f9"));
    put_entry(
        &memory,
        &work(),
        "post_process_api_keys",
        "openai",
        json!("sk-w"),
    );
    make(&memory, |s| remove_entry(s, &work(), "word_lists", "b"));
    if drawn {
        set_hold(&memory, &work(), 640);
    }
    memory
}

fn page(s: &mut AppSettings) -> Result<(), String> {
    let fields = ["post_process_mode", "end_keys", "workflow", "vad_enabled"];
    reset_values(s, WORK, &fields.map(str::to_string))
}

fn whole(s: &mut AppSettings) -> Result<(), String> {
    reset_profile(s, WORK)
}

#[test]
fn a_page_and_the_whole_profile_come_back_exactly_also_in_use() {
    for drawn in [false, true] {
        for in_use in [DEFAULT_PROFILE_ID, WORK, HOME] {
            for change in [page as fn(&mut AppSettings) -> _, whole] {
                let memory = with_much_of_its_own(drawn);
                make(&memory, |s| {
                    crate::profiles::switch_to(s, in_use, false).map(|_| ())
                });
                as_before(&memory, &change);
            }
        }
    }
}

#[test]
fn of_a_whole_profile_what_was_set_since_stays_and_the_rest_comes_back() {
    let memory = with_much_of_its_own(false);
    let taken = take(&memory, &whole, &[]);
    set(&memory, &work(), "selected_language", json!("es"));
    put_entry(
        &memory,
        &work(),
        "word_lists",
        "new",
        list("new", &["Wien"]),
    );
    set(&memory, &Scope::Defaults, "custom_words", json!(["Sayuri"]));
    undo(&memory, &taken).unwrap();
    assert_eq!(
        held(&memory, &work(), "selected_language", None),
        value("es")
    );
    assert_eq!(held(&memory, &work(), "sound_theme", None), value("pop"));
    assert!(now(&memory).profiles[0].own.contains("vad_enabled"));
    let mut lists = lists_of_work(&memory);
    lists.sort();
    assert_eq!(lists, ["a", "new", "w"]);
    assert_eq!(held(&memory, &work(), "word_lists", Some("b")), Held::Off);
    assert_eq!(
        now(&memory).profiles[0].values.custom_words,
        ["Sayuri"],
        "what it follows follows"
    );
}

#[test]
fn a_reset_is_taken_back_also_once_the_profile_was_deleted_and_came_back() {
    for drawn in [false, true] {
        let memory = with_much_of_its_own(drawn);
        let before = memory.stored().unwrap();
        let taken = take(&memory, &whole, &[]);
        let app = crate::fake_app::FakeApp {
            file: memory,
            ..Default::default()
        };
        let deleted = profiles::delete_stored(&app, WORK, &[]).unwrap();
        assert!(!offered(&app.file, &taken), "it has no place meanwhile");
        profiles::restore_stored(&app, &deleted).unwrap();
        assert!(offered(&app.file, &taken));
        undo(&app.file, &taken).unwrap();
        let is = app.file.stored().unwrap();
        assert_eq!(first_difference(&is, &before, String::new()), None);
    }
}
