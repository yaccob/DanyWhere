//! Each test stores its changes as the app does (`settings::update`), so the
//! workflows are settled beside the lists, and compares the settings as
//! stored.

use super::*;
use crate::profile_layers::{
    adopt_as_default, remove_entry, reset_entry, reset_profile, reset_values, set_entry, set_value,
};
use crate::settings::testing::MemoryFile;
use crate::settings::{self, system_platform};
use crate::workflow::stored::MadeBy;
use serde_json::json;

mod beside_own_workflows;
mod never_taken;
mod whole;

const WORK: &str = "profile_1795300000001";
const HOME: &str = "profile_1795300000002";

fn work() -> Scope {
    profile(WORK)
}

fn profile(id: &str) -> Scope {
    Scope::Profile { id: id.to_string() }
}

fn list(id: &str, words: &[&str]) -> Value {
    json!({ "id": id, "name": id, "words": words })
}

/// The factory's settings with two profiles, and two word lists of the
/// defaults.
fn stored() -> MemoryFile {
    let memory = MemoryFile::default();
    make(&memory, |s| {
        let values = profiles::default_values(s);
        s.profiles = [(WORK, "Work"), (HOME, "Home")]
            .map(|(id, name)| Profile::new(id, name, values.clone()))
            .into();
        set_entry(s, &Scope::Defaults, "word_lists", "a", list("a", &["Ana"]))?;
        set_entry(s, &Scope::Defaults, "word_lists", "b", list("b", &["Bo"]))
    });
    memory
}

type Change<'a> = &'a dyn Fn(&mut AppSettings) -> Result<(), String>;

fn make(memory: &MemoryFile, change: impl FnOnce(&mut AppSettings) -> Result<(), String>) {
    settings::update(memory, change).unwrap();
}

fn take(memory: &MemoryFile, change: Change, earlier: &[ListOrder]) -> TakenValues {
    let (before, after) = settings::update(memory, change).unwrap();
    TakenValues::between(&before, &after, earlier, system_platform())
}

fn undo(memory: &MemoryFile, taken: &TakenValues) -> Result<(), String> {
    let change = |s: &mut AppSettings| take_back(s, taken, &[], system_platform());
    settings::update_made(memory, MadeBy::TakenBack, change).map(|_| ())
}

fn now(memory: &MemoryFile) -> AppSettings {
    settings::load(memory)
}

fn held(memory: &MemoryFile, scope: &Scope, field: &str, entry: Option<&str>) -> Held {
    let settings = now(memory);
    let layers = layers(&settings);
    let layer = layers.iter().find(|layer| layer.scope == *scope).unwrap();
    layer.held(field, entry)
}

fn value(value: impl Into<Value>) -> Held {
    let value = value.into();
    Held::Value { value }
}

fn set(memory: &MemoryFile, scope: &Scope, field: &str, value: Value) {
    make(memory, |s| set_value(s, scope, field, value));
}

fn put_entry(memory: &MemoryFile, scope: &Scope, field: &str, id: &str, entry: Value) {
    make(memory, |s| set_entry(s, scope, field, id, entry));
}

fn reset(memory: &MemoryFile, field: &str) -> TakenValues {
    take(
        memory,
        &|s| reset_values(s, WORK, &[field.to_string()]),
        &[],
    )
}

fn offered(memory: &MemoryFile, taken: &TakenValues) -> bool {
    can_take_back(&now(memory), taken)
}

/// Where two stored values differ first.
fn first_difference(a: &Value, b: &Value, path: String) -> Option<String> {
    let nothing = Value::Null;
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => a.keys().chain(b.keys()).find_map(|key| {
            let (a, b) = (a.get(key), b.get(key));
            let path = format!("{path}/{key}");
            first_difference(a.unwrap_or(&nothing), b.unwrap_or(&nothing), path)
        }),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            let mut pairs = a.iter().zip(b).enumerate();
            pairs.find_map(|(at, (a, b))| first_difference(a, b, format!("{path}/{at}")))
        }
        _ => (a != b).then(|| format!("{path}: {a} not {b}")),
    }
}

/// What the page "Workflow" offers as the state before, in each layer.
fn previous_states(memory: &MemoryFile) -> Vec<Option<crate::workflow::stored::Previous>> {
    let (settings, kept) = (now(memory), settings::kept_workflows(memory));
    let ids = [DEFAULT_PROFILE_ID, WORK, HOME];
    let previous =
        |id| crate::workflow::stored::previous(&settings, kept.as_ref(), id, system_platform());
    ids.into_iter().map(previous).collect()
}

/// Takes `change` back at once: the settings, the workflows and the states
/// offered before them are what they were.
#[track_caller]
fn as_before(memory: &MemoryFile, change: Change) {
    let before = (memory.stored(), previous_states(memory));
    let taken = take(memory, change, &[]);
    assert!(memory.stored() != before.0, "the change changed nothing");
    assert!(!taken.is_empty() && offered(memory, &taken));
    undo(memory, &taken).unwrap();
    let (is, was) = (memory.stored().unwrap(), before.0.unwrap());
    assert_eq!(first_difference(&is, &was, String::new()), None);
    assert!(previous_states(memory) == before.1, "other states before");
    assert!(!offered(memory, &taken), "offered once more");
}

#[test]
fn each_way_to_take_a_value_is_taken_back_exactly() {
    let memory = stored();
    set(&memory, &work(), "context_age_limit_minutes", json!(7));
    set(&memory, &work(), "profile_words", json!(["Sayuri"]));
    set(&memory, &work(), "post_process_mode", json!("always"));
    put_entry(&memory, &work(), "word_lists", "a", list("a", &["own"]));
    put_entry(&memory, &work(), "word_lists", "x", list("x", &["X"]));
    put_entry(&memory, &work(), "word_lists", "y", list("y", &["Y"]));
    make(&memory, |s| remove_entry(s, &work(), "word_lists", "b"));
    set(&memory, &work(), "active_word_list_id", json!("x"));

    for field in ["context_age_limit_minutes", "profile_words", "word_lists"] {
        as_before(&memory, &|s| reset_values(s, WORK, &[field.to_string()]));
        as_before(&memory, &|s| adopt_as_default(s, WORK, field));
    }
    as_before(&memory, &|s| {
        reset_values(s, WORK, &["post_process_mode".into()])
    });
    for id in ["a", "b", "x", "y"] {
        as_before(&memory, &|s| reset_entry(s, WORK, "word_lists", id));
    }
    for id in ["a", "x"] {
        as_before(&memory, &|s| {
            adopt_entry_as_default(s, WORK, "word_lists", id)
        });
    }
    as_before(&memory, &|s| reset_profile(s, WORK));
}

#[test]
fn an_own_value_equal_to_the_default_is_own_again() {
    let memory = stored();
    let factory = profiles::default_values(&now(&memory)).context_age_limit_minutes;
    set(
        &memory,
        &work(),
        "context_age_limit_minutes",
        json!(factory),
    );
    let taken = reset(&memory, "context_age_limit_minutes");
    set(
        &memory,
        &Scope::Defaults,
        "context_age_limit_minutes",
        json!(99),
    );
    undo(&memory, &taken).unwrap();
    let own = held(&memory, &work(), "context_age_limit_minutes", None);
    assert_eq!(own, value(factory));
}

#[test]
fn what_was_set_since_stays_and_the_rest_comes_back() {
    let memory = stored();
    set(&memory, &work(), "context_age_limit_minutes", json!(7));
    set(&memory, &work(), "context_max_entries", json!(3));
    let taken = take(&memory, &|s| reset_profile(s, WORK), &[]);
    set(&memory, &work(), "context_age_limit_minutes", json!(8));
    set(&memory, &work(), "context_char_budget", json!(1234));
    make(&memory, |s| {
        s.active_profile_id = HOME.to_string();
        s.profiles.push(Profile::new(
            "new",
            "New",
            crate::profiles::default_values(s),
        ));
        Ok(())
    });
    undo(&memory, &taken).unwrap();
    let own = |field| held(&memory, &work(), field, None);
    assert_eq!(own("context_age_limit_minutes"), value(8));
    assert_eq!(own("context_max_entries"), value(3));
    assert_eq!(own("context_char_budget"), value(1234));
    assert_eq!(now(&memory).active_profile_id, HOME);
    assert_eq!(now(&memory).profiles.len(), 3);
}

#[test]
fn a_value_set_anew_since_is_not_offered_nor_touched() {
    let memory = stored();
    set(&memory, &work(), "context_age_limit_minutes", json!(7));
    let taken = reset(&memory, "context_age_limit_minutes");
    set(&memory, &work(), "context_age_limit_minutes", json!(8));
    assert!(!offered(&memory, &taken));
    let before = memory.stored();
    undo(&memory, &taken).unwrap();
    assert!(memory.stored() == before);
}

#[test]
fn the_old_default_is_back_for_every_profile_that_follows_it() {
    let memory = stored();
    let field = "context_age_limit_minutes";
    let factory = profiles::default_values(&now(&memory)).context_age_limit_minutes;
    set(&memory, &work(), field, json!(7));
    let taken = take(&memory, &|s| adopt_as_default(s, WORK, field), &[]);
    assert_eq!(now(&memory).profiles[1].values.context_age_limit_minutes, 7);
    undo(&memory, &taken).unwrap();
    assert_eq!(held(&memory, &Scope::Defaults, field, None), value(factory));
    assert_eq!(held(&memory, &work(), field, None), value(7));
    assert_eq!(held(&memory, &profile(HOME), field, None), Held::Nothing);
    let home = &now(&memory).profiles[1].values;
    assert_eq!(home.context_age_limit_minutes, factory);
}

#[test]
fn a_default_set_anew_since_stays_and_so_does_the_profile_that_follows_it() {
    let memory = stored();
    let field = "context_age_limit_minutes";
    set(&memory, &work(), field, json!(7));
    let taken = take(&memory, &|s| adopt_as_default(s, WORK, field), &[]);
    set(&memory, &Scope::Defaults, field, json!(9));
    assert!(!offered(&memory, &taken));
    undo(&memory, &taken).unwrap();
    assert_eq!(held(&memory, &Scope::Defaults, field, None), value(9));
    assert_eq!(held(&memory, &work(), field, None), Held::Nothing);
}

#[test]
fn the_old_default_comes_back_also_once_the_profile_that_gave_the_new_one_is_gone() {
    let memory = stored();
    let field = "context_age_limit_minutes";
    let factory = profiles::default_values(&now(&memory)).context_age_limit_minutes;
    set(&memory, &work(), field, json!(7));
    let taken = take(&memory, &|s| adopt_as_default(s, WORK, field), &[]);
    make(&memory, |s| {
        s.profiles.remove(0);
        Ok(())
    });
    undo(&memory, &taken).unwrap();
    assert_eq!(held(&memory, &Scope::Defaults, field, None), value(factory));
}

#[test]
fn a_value_of_a_profile_that_is_gone_is_not_offered() {
    let memory = stored();
    set(&memory, &work(), "context_age_limit_minutes", json!(7));
    let taken = reset(&memory, "context_age_limit_minutes");
    make(&memory, |s| {
        s.profiles.remove(0);
        Ok(())
    });
    assert!(!offered(&memory, &taken));
    undo(&memory, &taken).unwrap();
}

/// The ids of Work's word lists.
fn lists_of_work(memory: &MemoryFile) -> Vec<String> {
    let lists = now(memory).profiles[0].values.word_lists.clone();
    lists.into_iter().map(|list| list.id).collect()
}

#[test]
fn own_entries_find_their_places_in_whichever_order_they_come_back() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let memory = stored();
        for id in ["x", "y", "z"] {
            put_entry(&memory, &work(), "word_lists", id, list(id, &[id]));
        }
        let mut earlier = Vec::new();
        let mut taken = Vec::new();
        for id in ["x", "z", "y"] {
            let one = take(
                &memory,
                &|s| reset_entry(s, WORK, "word_lists", id),
                &earlier,
            );
            earlier = one.orders.clone();
            taken.push(one);
        }
        assert_eq!(lists_of_work(&memory), ["a", "b"]);
        for index in order {
            undo(&memory, &taken[index]).unwrap();
        }
        assert_eq!(lists_of_work(&memory), ["a", "b", "x", "y", "z"]);
    }
}

#[test]
fn own_entries_find_their_places_after_one_of_them_was_the_default_for_a_while() {
    let memory = stored();
    for id in ["x", "y", "z"] {
        put_entry(&memory, &work(), "word_lists", id, list(id, &[id]));
    }
    // "z" stands among the defaults' lists then, before "x" and "y".
    let adopt: Change = &|s| adopt_entry_as_default(s, WORK, "word_lists", "z");
    let adopted = take(&memory, adopt, &[]);
    let reset: Change = &|s| reset_entry(s, WORK, "word_lists", "x");
    let gone = take(&memory, reset, &adopted.orders);
    let mut deleted = None;
    make(&memory, |s| {
        let earlier = &gone.orders[0].ids;
        deleted = Some(crate::word_lists::delete_list(s, &work(), "y", earlier)?);
        Ok(())
    });
    undo(&memory, &adopted).unwrap();
    undo(&memory, &gone).unwrap();
    make(&memory, |s| {
        crate::word_lists::restore_list(s, deleted.as_ref().unwrap())
    });
    assert_eq!(lists_of_work(&memory), ["a", "b", "x", "y", "z"]);
}

#[test]
fn own_entries_keep_their_order_when_the_defaults_give_one_back() {
    let memory = stored();
    for id in ["x", "y"] {
        put_entry(&memory, &work(), "word_lists", id, list(id, &[id]));
        put_entry(&memory, &profile(HOME), "word_lists", id, list(id, &["h"]));
    }
    // In Home, "y" moves without being changed.
    as_before(&memory, &|s| {
        adopt_entry_as_default(s, WORK, "word_lists", "y")
    });
}

#[test]
fn a_switched_off_entry_waits_until_the_defaults_have_it_again() {
    let memory = stored();
    make(&memory, |s| remove_entry(s, &work(), "word_lists", "b"));
    let taken = take(&memory, &|s| reset_entry(s, WORK, "word_lists", "b"), &[]);
    make(&memory, |s| {
        remove_entry(s, &Scope::Defaults, "word_lists", "b")
    });
    assert!(!offered(&memory, &taken));
    put_entry(
        &memory,
        &Scope::Defaults,
        "word_lists",
        "b",
        list("b", &["Bo"]),
    );
    assert!(offered(&memory, &taken));
    undo(&memory, &taken).unwrap();
    assert_eq!(lists_of_work(&memory), ["a"]);
}

fn end(shortcut: &str) -> Value {
    json!({ "id": "end_1", "name": "", "shortcut": shortcut })
}

#[test]
fn a_shortcut_another_one_has_by_now_is_refused_and_can_be_tried_again() {
    let memory = stored();
    put_entry(&memory, &work(), "end_keys", "end_1", end("f6"));
    let taken = take(&memory, &|s| reset_entry(s, WORK, "end_keys", "end_1"), &[]);
    let other = json!({ "id": "end_2", "name": "", "shortcut": "f6" });
    put_entry(&memory, &work(), "end_keys", "end_2", other);
    let before = memory.stored();
    assert!(undo(&memory, &taken).is_err());
    assert!(memory.stored() == before, "a refused one changed something");
    assert!(offered(&memory, &taken));
    make(&memory, |s| reset_entry(s, WORK, "end_keys", "end_2"));
    undo(&memory, &taken).unwrap();
    assert!(matches!(
        held(&memory, &work(), "end_keys", Some("end_1")),
        Held::Value { .. }
    ));
}

fn set_hold(memory: &MemoryFile, scope: &Scope, ms: u32) {
    let edit = json!({ "op": "set_hold_ms", "ms": ms });
    make(memory, |s| {
        crate::workflow::page::edit(s, scope, &edit, system_platform()).map(|_| ())
    });
}

fn hold_of(memory: &MemoryFile, scope: &Scope) -> Value {
    let settings = now(memory);
    let id = match scope {
        Scope::Defaults => DEFAULT_PROFILE_ID,
        Scope::Profile { id } => id,
    };
    crate::workflow::stored::of_layer(&settings, id).unwrap()["hold_ms"].clone()
}

#[test]
fn a_changed_workflow_the_reset_replaced_comes_back_with_the_value() {
    let memory = stored();
    put_entry(&memory, &work(), "end_keys", "end_1", end("f6"));
    set_hold(&memory, &work(), 444);
    as_before(&memory, &|s| reset_entry(s, WORK, "end_keys", "end_1"));
    as_before(&memory, &|s| reset_profile(s, WORK));
    as_before(&memory, &|s| reset_values(s, WORK, &["workflow".into()]));
    as_before(&memory, &|s| {
        adopt_entry_as_default(s, WORK, "end_keys", "end_1")
    });
    set_hold(&memory, &Scope::Defaults, 555);
    as_before(&memory, &|s| {
        adopt_entry_as_default(s, WORK, "end_keys", "end_1")
    });
}

#[test]
fn a_workflow_changed_since_stays_where_the_value_makes_no_other() {
    let memory = stored();
    set_hold(&memory, &work(), 444);
    let taken = take(
        &memory,
        &|s| reset_values(s, WORK, &["workflow".into()]),
        &[],
    );
    set_hold(&memory, &work(), 333);
    assert!(!offered(&memory, &taken));
    undo(&memory, &taken).unwrap();
    assert_eq!(hold_of(&memory, &work()), json!(333));
}

#[test]
fn a_changed_workflow_comes_back_with_the_last_of_two_values_in_either_order() {
    for first in [0, 1] {
        let memory = stored();
        put_entry(&memory, &work(), "end_keys", "end_1", end("f6"));
        set(&memory, &work(), "post_process_mode", json!("always"));
        set_hold(&memory, &work(), 444);
        // What the profile holds, and its workflow however it is numbered.
        let held = |memory: &MemoryFile| {
            let mut settings = now(memory);
            let mut profiles = settings.profiles.iter_mut();
            let profile = profiles.find(|profile| profile.id == WORK).unwrap();
            let workflow = profile.values.workflow.take().unwrap();
            (serde_json::to_value(&settings).unwrap(), workflow)
        };
        let before = held(&memory);
        let taken = [
            reset(&memory, "post_process_mode"),
            take(&memory, &|s| reset_entry(s, WORK, "end_keys", "end_1"), &[]),
        ];
        undo(&memory, &taken[first]).unwrap();
        make(&memory, |s| {
            let owed = &taken[first].workflows;
            take_back(s, &taken[1 - first], owed, system_platform())
        });
        assert_eq!(hold_of(&memory, &work()), json!(444));
        let after = held(&memory);
        assert!(after.0 == before.0);
        assert!(crate::workflow::stored::same_workflow(&after.1, &before.1));
    }
}

fn active(id: &str, active: bool) -> Value {
    json!({ "id": id, "active": active })
}

#[test]
fn the_prompts_order_comes_back_beside_a_prompt_added_and_one_deleted_since() {
    let memory = stored();
    let mut ids = Vec::new();
    for name in ["One", "Two"] {
        make(&memory, |s| {
            let at = 100 + ids.len() as i64;
            ids.push(crate::prompt_library::add(s, name, "Text", at)?.id);
            Ok(())
        });
    }
    let known = profiles::default_values(&now(&memory)).post_process_prompt_order;
    let order = |on: &str| -> Value {
        let entry = |entry: &PromptOrderEntry| active(&entry.id, entry.id == on);
        known.iter().map(entry).collect()
    };
    set(&memory, &work(), ORDER, order(&ids[0]));
    for change in [
        &(|s: &mut AppSettings| adopt_as_default(s, WORK, ORDER)) as Change,
        &|s| reset_values(s, WORK, &[ORDER.to_string()]),
    ] {
        let taken = take(&memory, change, &[]);
        let mut added = String::new();
        make(&memory, |s| {
            added = crate::prompt_library::add(s, "Three", "Text", 200)?.id;
            crate::prompt_library::delete(s, &ids[1], None).map(|_| ())
        });
        assert!(offered(&memory, &taken));
        undo(&memory, &taken).unwrap();
        let settings = now(&memory);
        let on = |values: &ProfileValues| -> Vec<String> {
            let order = values.post_process_prompt_order.iter();
            let on = order.filter(|entry| entry.active);
            on.map(|entry| entry.id.clone()).collect()
        };
        assert_eq!(on(&settings.profiles[0].values), [ids[0].clone()]);
        assert!(on(&profiles::default_values(&settings)).is_empty());
        let order = &settings.profiles[0].values.post_process_prompt_order;
        assert!(order.iter().any(|entry| entry.id == added));
        // The next round deletes it again.
        make(&memory, |s| {
            crate::prompt_library::delete(s, &added, None)?;
            ids[1] = crate::prompt_library::add(s, "Two", "Text", 300)?.id;
            Ok(())
        });
    }
}

/// `value` as the window hands it back: JavaScript has one kind of number,
/// so a volume of 1.0 comes back as 1.
fn through_the_window(value: Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() && float.fract() == 0.0 => json!(float as i64),
            _ => Value::Number(number),
        },
        Value::Array(items) => items.into_iter().map(through_the_window).collect(),
        Value::Object(fields) => {
            let fields = fields.into_iter();
            let fields = fields.map(|(name, value)| (name, through_the_window(value)));
            Value::Object(fields.collect())
        }
        value => value,
    }
}

#[test]
fn a_volume_comes_back_from_the_window_whatever_number_it_is() {
    let field = "audio_feedback_volume";
    for (default, own) in [(0.5, 1.0), (1.0, 0.0), (0.0, 0.3), (0.35, 0.7)] {
        let memory = stored();
        set(&memory, &Scope::Defaults, field, json!(default));
        set(&memory, &work(), field, json!(own));
        let before = memory.stored();
        let taken = take(&memory, &|s| adopt_as_default(s, WORK, field), &[]);
        let sent = through_the_window(serde_json::to_value(&taken).unwrap());
        let back: TakenValues = serde_json::from_str(&sent.to_string()).unwrap();
        assert!(offered(&memory, &back), "{default}, {own}");
        undo(&memory, &back).unwrap();
        assert!(memory.stored() == before, "{default}, {own}");
        // Another volume set since stays.
        let taken = take(&memory, &|s| adopt_as_default(s, WORK, field), &[]);
        set(&memory, &Scope::Defaults, field, json!(0.9));
        assert!(!offered(&memory, &taken), "{default}, {own}");
    }
}

#[test]
fn a_key_leaves_as_a_mark_and_comes_back_as_the_key() {
    let memory = stored();
    let marks = WindowMarks::new();
    let provider = profiles::default_values(&now(&memory)).post_process_providers[0]
        .id
        .clone();
    let keys = "post_process_api_keys";
    put_entry(&memory, &work(), keys, &provider, json!("not-a-real-key"));
    let before = memory.stored();
    let taken = take(&memory, &|s| reset_entry(s, WORK, keys, &provider), &[]);
    let window = taken.clone().hidden(&marks);
    let sent = serde_json::to_string(&window).unwrap();
    assert!(!sent.contains("not-a-real-key"));
    assert!(!format!("{taken:?}").contains("not-a-real-key"));
    let back = serde_json::from_str::<TakenValues>(&sent).unwrap();
    undo(&memory, &back.clone().revealed(&marks)).unwrap();
    assert!(memory.stored() == before);
    // A mark nobody gave out stands for no key.
    assert!(back.revealed(&WindowMarks::new()).items.is_empty());
}

#[test]
fn several_changes_shown_as_one_come_back_together_or_not_at_all() {
    let memory = stored();
    set(&memory, &work(), "context_max_entries", json!(3));
    put_entry(&memory, &work(), "end_keys", "end_1", end("f6"));
    let before = memory.stored();
    let taken = [
        reset(&memory, "context_max_entries"),
        take(&memory, &|s| reset_entry(s, WORK, "end_keys", "end_1"), &[]),
    ];
    let other = json!({ "id": "end_2", "name": "", "shortcut": "f6" });
    put_entry(&memory, &work(), "end_keys", "end_2", other);
    let all = |s: &mut AppSettings| take_all_back(s, &taken, &[], system_platform());
    assert!(settings::update(&memory, all).is_err());
    let own = held(&memory, &work(), "context_max_entries", None);
    assert_eq!(own, Held::Nothing);
    make(&memory, |s| reset_entry(s, WORK, "end_keys", "end_2"));
    settings::update(&memory, all).unwrap();
    assert!(memory.stored() == before);
}
