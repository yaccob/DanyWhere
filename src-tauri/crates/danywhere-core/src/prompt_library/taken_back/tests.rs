use super::super::{
    add, delete, import_prompts, request_instructions, requested, set_order, update,
};
use super::*;
use crate::profile_layers::{self, Scope};

mod never_touched;
mod nothing_lost;

fn entry(id: &str, active: bool) -> PromptOrderEntry {
    PromptOrderEntry::new(id, active)
}

fn profile(id: &str) -> Scope {
    Scope::Profile { id: id.to_string() }
}

/// The order of `scope` as `+a -b`: active, not active.
fn order(s: &AppSettings, scope: &Scope) -> String {
    let id = match scope {
        Scope::Defaults => DEFAULT_PROFILE_ID,
        Scope::Profile { id } => id,
    };
    shown(
        &profiles::values_of(s, id)
            .unwrap()
            .post_process_prompt_order,
    )
}

fn shown(order: &[PromptOrderEntry]) -> String {
    let sign = |active| if active { '+' } else { '-' };
    let entries = order.iter().map(|e| format!("{}{}", sign(e.active), e.id));
    entries.collect::<Vec<_>>().join(" ")
}

/// Everything the settings file holds.
fn all(s: &AppSettings) -> serde_json::Value {
    serde_json::to_value(s).unwrap()
}

fn library(s: &AppSettings) -> Vec<(&str, &str, &str)> {
    let prompts = s.post_process_prompts.iter();
    prompts
        .map(|p| (p.id.as_str(), p.name.as_str(), p.prompt.as_str()))
        .collect()
}

fn choose(s: &mut AppSettings, scope: &Scope, order: &[PromptOrderEntry]) {
    let value = serde_json::to_value(order).unwrap();
    profile_layers::set_value(s, scope, ORDER, value).unwrap();
}

/// The prompts a, b and c; the defaults (in use) with a and b active, "work"
/// with an order of its own, "home" that follows the defaults.
fn stored() -> AppSettings {
    let prompt = |id: &str, name: &str, text: &str| LLMPrompt {
        id: id.to_string(),
        name: name.to_string(),
        prompt: text.to_string(),
    };
    let mut s = AppSettings {
        post_process_prompts: vec![
            prompt("a", "Diktat", "Clean it up."),
            prompt("b", "Absätze", "Add paragraphs."),
            prompt("c", "Mail", "Make an email of it.\n"),
        ],
        post_process_prompt_order: vec![entry("a", true), entry("b", true), entry("c", false)],
        ..Default::default()
    };
    profiles::ensure_profiles(&mut s);
    for (id, own) in [("work", true), ("home", false)] {
        let made = profiles::profile_for_test(&s, id, id, |values| {
            if own {
                values.post_process_prompt_order =
                    vec![entry("c", true), entry("b", true), entry("a", false)];
            }
        });
        s.profiles.push(made);
    }
    s
}

#[test]
fn a_deleted_prompt_comes_back_with_its_place_everywhere() {
    for id in ["a", "b", "c"] {
        let mut s = stored();
        let deleted = delete(&mut s, id, None).unwrap();
        assert_eq!(s.post_process_prompts.len(), 2);
        restore(&mut s, &deleted);
        assert_eq!(all(&s), all(&stored()), "{id}");
        // Asked twice, it is there once.
        restore(&mut s, &deleted);
        assert_eq!(all(&s), all(&stored()), "{id}");
    }
}

#[test]
fn several_deleted_ones_come_back_in_whichever_order() {
    for turns in [["a", "b"], ["b", "a"], ["b", "c"], ["c", "b"], ["a", "c"]] {
        for first in [0, 1] {
            let mut s = stored();
            let one = delete(&mut s, turns[0], None).unwrap();
            let two = delete(&mut s, turns[1], Some(&one.before)).unwrap();
            let both = [&one, &two];
            restore(&mut s, both[first]);
            restore(&mut s, both[1 - first]);
            assert_eq!(all(&s), all(&stored()), "{turns:?}, {first} first");
        }
    }
}

#[test]
fn what_changed_meanwhile_stays() {
    let mut s = stored();
    let deleted = delete(&mut s, "b", None).unwrap();
    let new = add(&mut s, "Englisch", "Translate it.", 7).unwrap().id;
    update(&mut s, "a", "Diktat", "Clean it up well.").unwrap();
    // Another order, another active one, another profile in use.
    choose(
        &mut s,
        &Scope::Defaults,
        &[entry(&new, true), entry("c", false), entry("a", false)],
    );
    profiles::switch_to(&mut s, "work", false).unwrap();
    restore(&mut s, &deleted);
    assert_eq!(
        library(&s),
        [
            ("a", "Diktat", "Clean it up well."),
            ("b", "Absätze", "Add paragraphs."),
            ("c", "Mail", "Make an email of it.\n"),
            (new.as_str(), "Englisch", "Translate it."),
        ]
    );
    let defaults = format!("+{new} -c -a +b");
    assert_eq!(order(&s, &Scope::Defaults), defaults);
    assert_eq!(order(&s, &profile("home")), defaults);
    let work = format!("+c +b -a -{new}");
    assert_eq!(order(&s, &profile("work")), work);
    assert_eq!(shown(&s.post_process_prompt_order), work);
}

#[test]
fn a_profile_made_since_does_not_use_it_and_one_that_is_gone_is_no_failure() {
    let mut s = stored();
    let deleted = delete(&mut s, "b", None).unwrap();
    let copy = profiles::duplicate(&mut s, "work", "Copy", 9).unwrap();
    profiles::delete(&mut s, "work", false).unwrap();
    restore(&mut s, &deleted);
    assert_eq!(order(&s, &profile(&copy.id)), "+c -a -b");
    assert_eq!(order(&s, &Scope::Defaults), "+a +b -c");
}

#[test]
fn a_profile_that_follows_the_defaults_or_leaves_them_meanwhile() {
    let mut s = stored();
    let deleted = delete(&mut s, "b", None).unwrap();
    profile_layers::reset_values(&mut s, "work", &[ORDER.to_string()]).unwrap();
    choose(
        &mut s,
        &profile("home"),
        &[entry("a", false), entry("c", true)],
    );
    restore(&mut s, &deleted);
    assert_eq!(order(&s, &profile("work")), "+a +b -c");
    assert!(s.profiles[0].own.is_empty());
    assert_eq!(order(&s, &profile("home")), "-a +b +c");
}

#[test]
fn a_name_taken_meanwhile_gets_a_number() {
    let mut s = stored();
    let deleted = delete(&mut s, "c", None).unwrap();
    let new = add(&mut s, "Mail", "Another mail.", 7).unwrap().id;
    restore(&mut s, &deleted);
    assert_eq!(library(&s)[2], ("c", "Mail (2)", "Make an email of it.\n"));
    assert_eq!(library(&s)[3], (new.as_str(), "Mail", "Another mail."));

    let updated = update(&mut s, "a", "Reinschrift", "New.").unwrap();
    add(&mut s, "Diktat", "Another.", 8).unwrap();
    take_back_update(&mut s, &updated).unwrap();
    assert_eq!(library(&s)[0], ("a", "Diktat (2)", "Clean it up."));
}

#[test]
fn a_change_taken_back_is_the_name_and_the_text_from_before() {
    let mut s = stored();
    // The text with its line break at the end, which a saving cuts off.
    let updated = update(&mut s, "c", "Brief", "Make a letter of it.").unwrap();
    assert_eq!(library(&s)[2], ("c", "Brief", "Make a letter of it."));
    take_back_update(&mut s, &updated).unwrap();
    assert_eq!(all(&s), all(&stored()));
    take_back_update(&mut s, &updated).unwrap();
    assert_eq!(all(&s), all(&stored()));
}

#[test]
fn a_change_from_elsewhere_is_not_overwritten() {
    let mut s = stored();
    let updated = update(&mut s, "a", "Reinschrift", "New.").unwrap();
    update(&mut s, "a", "Reinschrift", "Newer.").unwrap();
    take_back_update(&mut s, &updated).unwrap();
    assert_eq!(library(&s)[0], ("a", "Diktat", "Newer."));

    delete(&mut s, "a", None).unwrap();
    let gone = all(&s);
    assert_eq!(
        take_back_update(&mut s, &updated),
        Err(ERROR_NOT_FOUND.to_string())
    );
    assert_eq!(all(&s), gone);
}

#[test]
fn the_factory_prompt_comes_back_as_it_came() {
    let mut s = crate::settings::get_default_settings();
    profiles::ensure_profiles(&mut s);
    add(&mut s, "Mail", "Make an email of it.", 7).unwrap();
    let id = s.post_process_prompts[0].id.clone();
    let before = all(&s);
    let updated = update(&mut s, &id, "Mine", "Something else.").unwrap();
    let deleted = delete(&mut s, &id, None).unwrap();
    assert_eq!(deleted.prompt, updated.after);
    restore(&mut s, &deleted);
    take_back_update(&mut s, &updated).unwrap();
    assert_eq!(all(&s), before);
    assert!(crate::factory_prompts::is_factory(
        &s.post_process_prompts[0].prompt
    ));
}

/// A request is made of the settings a dictation read: nothing that happens
/// to the prompt afterwards, "Undo" included, reaches it.
#[test]
fn a_post_processing_under_way_keeps_its_prompt() {
    let mut s = stored();
    let read = s.clone();
    let prompts = requested(&read);
    let sent = request_instructions(&prompts);
    let updated = update(&mut s, "a", "Other", "Other.").unwrap();
    let deleted = delete(&mut s, "b", None).unwrap();
    assert_ne!(request_instructions(&requested(&s)), sent);
    assert_eq!(request_instructions(&prompts), sent);
    restore(&mut s, &deleted);
    take_back_update(&mut s, &updated).unwrap();
    assert_eq!(request_instructions(&requested(&s)), sent);
}

/// The settings are stored and read between a deleting and its "Undo".
#[test]
fn it_survives_the_settings_file() {
    let mut s = stored();
    let deleted = delete(&mut s, "b", None).unwrap();
    let written = serde_json::to_value(&s).unwrap();
    let mut read: AppSettings = serde_json::from_value(written).unwrap();
    profiles::ensure_profiles(&mut read);
    restore(&mut read, &deleted);
    assert!(!profiles::ensure_profiles(&mut read), "nothing to repair");
    assert_eq!(library(&read), library(&stored()));
    for scope in [Scope::Defaults, profile("work"), profile("home")] {
        assert_eq!(order(&read, &scope), order(&stored(), &scope));
    }
    set_order(&mut read, vec![entry("b", true)]);
    assert_eq!(shown(&read.post_process_prompt_order), "+b -a -c");
}

/// The way back through two steps meets a name that had to get a number.
#[test]
fn the_first_name_comes_back_through_a_step_whose_name_was_taken() {
    for deleted in [false, true] {
        let mut s = stored();
        let first = update(&mut s, "c", "Brief", "Make a letter of it.").unwrap();
        let id = if deleted {
            let gone = delete(&mut s, "c", None).unwrap();
            let id = add(&mut s, "Brief", "Another letter.", 7).unwrap().id;
            restore(&mut s, &gone);
            id
        } else {
            let second = update(&mut s, "c", "Fax", "Make a fax of it.").unwrap();
            let id = add(&mut s, "Brief", "Another letter.", 7).unwrap().id;
            take_back_update(&mut s, &second).unwrap();
            id
        };
        assert_eq!(library(&s)[2].1, "Brief (2)");
        take_back_update(&mut s, &first).unwrap();
        assert_eq!(library(&s)[2], ("c", "Mail", "Make an email of it.\n"));
        assert_eq!(library(&s)[3], (id.as_str(), "Brief", "Another letter."));
    }
}

/// An imported profile brings a prompt under the id its file names, and
/// "Reset All Settings" the factory's under theirs.
#[test]
fn a_prompt_that_got_its_id_meanwhile_does_not_cost_the_text() {
    let mut s = stored();
    let updated = update(&mut s, "b", "Listen", "Make lists.").unwrap();
    let deleted = delete(&mut s, "b", None).unwrap();
    let file = [LLMPrompt {
        id: "b".to_string(),
        name: "Listen".to_string(),
        prompt: "From the file.".to_string(),
    }];
    let (came, _) = import_prompts(&mut s, &file, &[entry("b", true)], &[], "Office");
    assert_eq!(came[0], entry("b", true));
    choose(&mut s, &profile("home"), &came);

    restore(&mut s, &deleted);
    // Asked twice, it is there once.
    restore(&mut s, &deleted);
    assert_eq!(
        library(&s),
        [
            ("a", "Diktat", "Clean it up."),
            ("b", "Listen (2)", "Make lists."),
            ("c", "Mail", "Make an email of it.\n"),
            ("b_2", "Listen", "From the file."),
        ]
    );
    assert_eq!(order(&s, &Scope::Defaults), "+a +b -c -b_2");
    assert_eq!(order(&s, &profile("work")), "+c +b -a -b_2");
    assert!(order(&s, &profile("home")).contains("+b_2"));

    take_back_update(&mut s, &updated).unwrap();
    assert_eq!(library(&s)[1], ("b", "Absätze", "Add paragraphs."));
}

/// A profile took the defaults' prompts and then its own again, or the
/// defaults took a profile's: the window keeps `before` up with that
/// (`src/stores/promptOrderCoupling.ts`), so the prompt is active only where
/// it would be without the deleting.
#[test]
fn it_is_active_only_where_it_would_be_without_the_deleting() {
    let work = profile("work");
    let mut s = stored();
    let (b, c) = (entry("b", true), entry("c", false));
    choose(
        &mut s,
        &Scope::Defaults,
        &[entry("a", false), b.clone(), c.clone()],
    );
    choose(&mut s, &work, &[entry("a", true), b.clone(), c.clone()]);
    let fields = [ORDER.to_string()];

    let mut never = s.clone();
    profile_layers::reset_values(&mut never, "work", &fields).unwrap();
    choose(
        &mut never,
        &work,
        &[entry("a", false), entry("b", false), c.clone()],
    );
    let mut there = s.clone();
    let mut deleted = delete(&mut there, "a", None).unwrap();
    profile_layers::reset_values(&mut there, "work", &fields).unwrap();
    let defaults = deleted.before.defaults.clone();
    deleted.before.profiles.insert("work".to_string(), defaults);
    choose(&mut there, &work, &[entry("b", false), c]);
    restore(&mut there, &deleted);
    assert_eq!(order(&there, &work), order(&never, &work));

    let mut never = s.clone();
    profile_layers::adopt_as_default(&mut never, "work", ORDER).unwrap();
    let mut deleted = delete(&mut s, "a", None).unwrap();
    profile_layers::adopt_as_default(&mut s, "work", ORDER).unwrap();
    deleted.before.defaults = deleted.before.profiles["work"].clone();
    restore(&mut s, &deleted);
    for scope in [Scope::Defaults, work, profile("home")] {
        assert_eq!(order(&s, &scope), order(&never, &scope));
    }
}

/// A profile imported while the prompt was gone may equal the defaults only
/// because of that, and follows them then. Its file didn't bring the prompt,
/// so the prompt is active there exactly where it would be had it been there
/// at the import. The window says which profile that is
/// (`src/stores/promptOrderCoupling.ts`).
#[test]
fn a_profile_imported_meanwhile_does_not_get_it_with_the_defaults() {
    use crate::profile_transfer::{apply_import, ExportedProfile, KeyConflictChoice};
    let import = |s: &mut AppSettings, file: &[PromptOrderEntry]| {
        let prompts = stored().post_process_prompts.into_iter();
        let file = ExportedProfile {
            own_workflow: None,
            held_own: None,
            speech_model_chosen: None,
            profile: profiles::profile_for_test(&stored(), "file", "Office", |values| {
                values.post_process_prompt_order = file.to_vec();
            }),
            prompts: prompts
                .filter(|p| file.iter().any(|e| e.id == p.id))
                .collect(),
        };
        let result = apply_import(s, file, None, KeyConflictChoice::Ask, "Default", 1000);
        result.profile.unwrap().id
    };
    let active = |s: &AppSettings, id: &str| {
        let order = &profiles::values_of(s, id)
            .unwrap()
            .post_process_prompt_order;
        let ids = order.iter().filter(|e| e.active).map(|e| e.id.clone());
        ids.collect::<Vec<_>>()
    };
    let mut wrong = Vec::new();
    for id in ["a", "b", "c"] {
        let others: Vec<&str> = ["a", "b", "c"].into_iter().filter(|o| *o != id).collect();
        for case in 0..8 {
            let mut file = vec![
                entry(others[0], case & 1 > 0),
                entry(others[1], case & 2 > 0),
            ];
            if case & 4 > 0 {
                file.reverse();
            }
            for used in [None, Some("imported"), Some("work")] {
                let mut never = stored();
                let there = import(&mut never, &file);
                let mut s = stored();
                let mut deleted = delete(&mut s, id, None).unwrap();
                let made = import(&mut s, &file);
                deleted.before.profiles.insert(made.clone(), Vec::new());
                for (s, made) in [(&mut never, &there), (&mut s, &made)] {
                    let id = used.map(|id| if id == "imported" { made } else { id });
                    if let Some(id) = id {
                        profiles::switch_to(s, id, false).unwrap();
                    }
                }
                restore(&mut s, &deleted);
                let now = (active(&s, &made), active(&s, DEFAULT_PROFILE_ID));
                let should = (active(&never, &there), active(&never, DEFAULT_PROFILE_ID));
                if now != should || active_flat(&s) != active_flat(&never) {
                    wrong.push(format!("{id} {} {used:?}: {now:?}", shown(&file)));
                }
            }
        }
    }
    assert_eq!(wrong, [""; 0], "{} wrong", wrong.len());
}

/// The texts of the prompts profile `id`'s steps and shortcuts name, "gone"
/// for one the library doesn't have.
fn named_texts(s: &AppSettings, id: &str) -> Vec<String> {
    let values = profiles::values_of(s, id).unwrap();
    let text = |id: &String| {
        let mut library = s.post_process_prompts.iter();
        let prompt = library.find(|prompt| &prompt.id == id);
        prompt.map_or("gone".to_string(), |prompt| prompt.prompt.clone())
    };
    let mut lists = values.clone();
    lists.workflow = None;
    let of_lists = crate::prompt_library::named_in(&lists);
    lists.workflow = values.workflow;
    lists.end_keys.clear();
    let of_steps = crate::prompt_library::named_in(&lists);
    of_lists.iter().chain(&of_steps).map(text).collect()
}

/// A file whose shortcut and whose changed workflow name the prompt "b",
/// which it brings with another text or not at all, imported while the "b"
/// here is deleted: when that comes back, the profile goes on using what its
/// file brought, as it would without the deleting.
#[test]
fn an_imported_profile_names_what_its_file_brought_after_another_comes_back() {
    use crate::profile_transfer::{apply_import, ExportedProfile, KeyConflictChoice};
    let platform = crate::settings::system_platform();
    let mut here = stored();
    here.default_values.as_mut().unwrap().end_keys[0].prompt_id = "b".to_string();
    here.end_keys[0].prompt_id = "b".to_string();
    for shortcut_of_its_own in [false, true] {
        let mut wrong = Vec::new();
        for brings in [true, false] {
            let mut theirs = here.clone();
            let _ = crate::workflow::stored::settle(&mut theirs, platform, None);
            let mut workflow = crate::workflow::stored::of_layer(&theirs, DEFAULT_PROFILE_ID)
                .unwrap()
                .clone();
            workflow["hold_ms"] = serde_json::json!(451);
            // Changed in the diagram, so not the lists' any more.
            workflow.as_object_mut().unwrap().remove("from_lists");
            let from_file = profiles::profile_for_test(&theirs, "file", "Office", |values| {
                if shortcut_of_its_own {
                    values.end_keys[0].append_text = "\n".to_string();
                }
                values.post_process_prompt_order = Vec::new();
                values.workflow = Some(workflow);
            });
            let brought = LLMPrompt {
                id: "b".to_string(),
                name: "Absätze".to_string(),
                prompt: "From the file.".to_string(),
            };
            let file = ExportedProfile {
                own_workflow: None,
                held_own: None,
                speech_model_chosen: None,
                profile: from_file,
                prompts: brings.then_some(brought).into_iter().collect(),
            };
            let import = |s: &mut AppSettings| {
                let ask = KeyConflictChoice::Ask;
                let result = apply_import(s, file.clone(), None, ask, "Default", 1000);
                result.profile.unwrap().id
            };
            let mut s = here.clone();
            let mut deleted = delete(&mut s, "b", None).unwrap();
            let id = import(&mut s);
            deleted.before.profiles.insert(id.clone(), Vec::new());
            let before = named_texts(&s, &id);
            restore(&mut s, &deleted);
            let after = named_texts(&s, &id);
            let should = match brings {
                true => vec!["From the file."; 2],
                false => Vec::new(),
            };
            if before != should || after != should {
                wrong.push(format!("brings {brings}: {before:?}, then {after:?}"));
            }
            assert_eq!(named_texts(&s, DEFAULT_PROFILE_ID)[0], "Add paragraphs.");

            // One the library has at the import is meant where the file
            // brings none.
            if !brings {
                let mut s = here.clone();
                let id = import(&mut s);
                assert_eq!(named_texts(&s, &id), ["Add paragraphs."; 2]);
            }
        }
        assert_eq!(wrong, [""; 0], "of its own: {shortcut_of_its_own}");
    }
}

fn active_flat(s: &AppSettings) -> Vec<&str> {
    let order = s.post_process_prompt_order.iter();
    order.filter(|e| e.active).map(|e| e.id.as_str()).collect()
}

/// After "Reset All Settings" nobody uses the prompt that comes back, so its
/// text goes to no language model.
#[test]
fn after_a_reset_of_every_setting_it_comes_back_unused() {
    let mut s = stored();
    let mut deleted = delete(&mut s, "a", None).unwrap();
    s.profiles.clear();
    choose(
        &mut s,
        &Scope::Defaults,
        &[entry("b", false), entry("c", true)],
    );
    for entry in &mut deleted.before.defaults {
        entry.active = false;
    }
    deleted.before.profiles.clear();
    restore(&mut s, &deleted);
    assert_eq!(order(&s, &Scope::Defaults), "-a -b +c");
    assert!(library(&s).iter().any(|(id, _, _)| *id == "a"));
}
