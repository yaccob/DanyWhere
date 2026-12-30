//! W11: the workflow's defaults of its own and the steps' own values as
//! the page reads and changes them, through the window's JSON form.

use super::*;

const PROFILE: &str = "profile_1795300000001";

fn json_page(memory: &MemoryFile, scope: &Scope) -> Value {
    serde_json::to_value(page_of(memory, scope)).unwrap()
}

fn factory_defaults() -> Value {
    json!({
        "earlier_dictations": false,
        "pieces": {
            "text": { "along": true, "after": "disabled" },
            "context": { "along": true, "after": "kept" },
        },
    })
}

/// The layer's 43 values, without the workflow it holds.
fn values_without_workflow(memory: &MemoryFile, scope: &Scope) -> Value {
    let settings = crate::settings::load(memory);
    let values = match scope {
        Scope::Defaults => settings.default_values.clone().unwrap(),
        Scope::Profile { id } => settings
            .profiles
            .iter()
            .find(|profile| &profile.id == id)
            .unwrap()
            .values
            .clone(),
    };
    let mut values = serde_json::to_value(values).unwrap();
    values.as_object_mut().unwrap().remove("workflow");
    values
}

/// An exit that ends a text recording with a key and inserts.
fn inserting_end(page: &Value) -> Value {
    page["exits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|exit| {
            let does = |action: &str| {
                let mut steps = exit["steps"].as_array().unwrap().iter();
                steps.any(|step| step["do"] == json!(action))
            };
            exit["on"] != json!("command")
                && does("insert")
                && !does("post_process_with_instruction")
        })
        .cloned()
        .expect("an end that inserts")
}

fn exit_by_id<'a>(page: &'a Value, id: &Value) -> &'a Value {
    page["exits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|exit| &exit["id"] == id)
        .unwrap()
}

/// `steps` with `values` on the insert step.
fn with_insert_values(steps: &Value, values: Value) -> Value {
    let mut steps = steps.clone();
    for step in steps.as_array_mut().unwrap() {
        if step["do"] == json!("insert") {
            step["values"] = values.clone();
        }
    }
    steps
}

#[test]
fn the_page_offers_the_workflow_s_own_defaults_beside_the_factory_s() {
    let memory = fresh();
    let page = json_page(&memory, &Scope::Defaults);
    assert_eq!(page["defaults"], factory_defaults());
    assert_eq!(page["factory"], factory_defaults());
    let parameters = page["parameters"].as_array().expect("the 43 values");
    assert_eq!(parameters.len(), 43);
    let done = parameters
        .iter()
        .find(|parameter| parameter["name"] == json!("done_sound"))
        .unwrap();
    assert_eq!(done["actions"], json!(["insert", "clipboard"]));
}

#[test]
fn a_default_of_the_workflow_changes_alone_and_the_factory_s_comes_back() {
    let memory = fresh();
    let values_before = values_without_workflow(&memory, &Scope::Defaults);
    let done = change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_earlier_dictations", "value": true }),
    )
    .unwrap();
    assert_eq!(done.told, Told::Changed);
    let page = json_page(&memory, &Scope::Defaults);
    assert_eq!(page["defaults"]["earlier_dictations"], json!(true));
    assert_eq!(page["defaults"]["pieces"], factory_defaults()["pieces"]);
    assert_eq!(
        values_without_workflow(&memory, &Scope::Defaults),
        values_before,
        "none of the 43 values changes with a default of the workflow"
    );
    assert!(page["runs"].as_bool().unwrap());

    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_default_pieces", "pieces": { "text": { "along": true, "after": "removed" }, "context": { "along": false, "after": "kept" } } }),
    )
    .unwrap();
    let page = json_page(&memory, &Scope::Defaults);
    assert_eq!(
        page["defaults"]["pieces"]["text"]["after"],
        json!("removed")
    );
    assert_eq!(page["defaults"]["pieces"]["context"]["along"], json!(false));

    // "From the factory" again: the factory's values, written whole.
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_default_pieces", "pieces": factory_defaults()["pieces"] }),
    )
    .unwrap();
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_earlier_dictations", "value": false }),
    )
    .unwrap();
    let page = json_page(&memory, &Scope::Defaults);
    assert_eq!(page["defaults"], factory_defaults());
    let again = change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_earlier_dictations", "value": false }),
    )
    .unwrap();
    assert_eq!(again.told, Told::Unchanged);
}

#[test]
fn a_default_of_the_workflow_in_a_profile_leaves_the_defaults_alone() {
    let memory = fresh();
    crate::settings::update(&memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        settings
            .profiles
            .push(crate::profiles::Profile::new(PROFILE, "Work", values));
        Ok(())
    })
    .unwrap();
    let scope = Scope::Profile {
        id: PROFILE.to_string(),
    };
    change(
        &memory,
        &scope,
        json!({ "op": "set_earlier_dictations", "value": true }),
    )
    .unwrap();
    assert_eq!(
        json_page(&memory, &scope)["defaults"]["earlier_dictations"],
        json!(true)
    );
    assert_eq!(
        json_page(&memory, &Scope::Defaults)["defaults"],
        factory_defaults()
    );
}

#[test]
fn a_step_s_own_value_goes_to_every_exit_its_end_reads_alike() {
    let memory = fresh();
    let page = json_page(&memory, &Scope::Defaults);
    let end = inserting_end(&page);
    let group = end["end"].clone();
    assert!(group.is_string(), "an end belongs to a group: {end}");
    let alike: Vec<Value> = page["exits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|exit| exit["end"] == group)
        .map(|exit| exit["id"].clone())
        .collect();
    let steps = with_insert_values(&end["steps"], json!({ "paste_method": "direct" }));
    let done = change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_steps_of_end", "exit": end["id"], "steps": steps }),
    )
    .unwrap();
    assert_eq!(done.told, Told::Changed);
    let page = json_page(&memory, &Scope::Defaults);
    for id in &alike {
        let exit = exit_by_id(&page, id);
        let insert = exit["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["do"] == json!("insert"))
            .unwrap();
        assert_eq!(
            insert["values"],
            json!({ "paste_method": "direct" }),
            "exit {id} of the same end"
        );
    }
    assert!(page["runs"].as_bool().unwrap(), "the changed workflow runs");

    // Back to the default: the value goes from every exit of the end.
    let back = with_insert_values(&end["steps"], json!({}));
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_steps_of_end", "exit": end["id"], "steps": back }),
    )
    .unwrap();
    let page = json_page(&memory, &Scope::Defaults);
    for id in &alike {
        let exit = exit_by_id(&page, id);
        assert!(exit["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|step| step.get("values").is_none()));
    }
}

#[test]
fn a_value_of_another_action_on_a_step_is_refused_and_nothing_is_stored() {
    let memory = fresh();
    let page = json_page(&memory, &Scope::Defaults);
    let end = inserting_end(&page);
    let steps = with_insert_values(&end["steps"], json!({ "selected_model": "whisper-small" }));
    let refused = change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_steps_of_end", "exit": end["id"], "steps": steps }),
    )
    .unwrap_err();
    assert!(refused.starts_with("breaks:"), "{refused}");
    assert_eq!(json_page(&memory, &Scope::Defaults), page);
}

#[test]
fn an_end_s_pieces_differ_for_every_exit_it_reads_alike() {
    let memory = fresh();
    let page = json_page(&memory, &Scope::Defaults);
    let end = inserting_end(&page);
    let group = end["end"].clone();
    let pieces = json!({ "text": { "after": "kept" } });
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_pieces_of_end", "exit": end["id"], "pieces": pieces }),
    )
    .unwrap();
    let page = json_page(&memory, &Scope::Defaults);
    let alike: Vec<&Value> = page["exits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|exit| exit["end"] == group)
        .collect();
    assert!(!alike.is_empty());
    for exit in alike {
        assert_eq!(exit["pieces"], pieces, "{}", exit["id"]);
    }
}

#[test]
fn a_step_s_own_values_reach_the_picture() {
    let memory = fresh();
    let page = json_page(&memory, &Scope::Defaults);
    let end = inserting_end(&page);
    let steps = with_insert_values(&end["steps"], json!({ "paste_method": "direct" }));
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_steps_of_end", "exit": end["id"], "steps": steps }),
    )
    .unwrap();
    let view = crate::workflow::view::view(
        &crate::settings::load(&memory),
        &Scope::Defaults,
        platform(),
        false,
    )
    .unwrap();
    let view = serde_json::to_value(view).unwrap();
    let shown = view["diagram"]["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|transition| transition["steps"].as_array().unwrap().iter())
        .any(|step| {
            step["action"] == json!("insert")
                && step["values"] == json!([{ "name": "paste_method", "json": "\"direct\"" }])
        });
    assert!(shown, "the box says where its step differs");
}

#[test]
fn opening_the_page_changes_nothing() {
    let memory = fresh();
    let stored = memory.stored();
    let writes = memory.writes();
    let settings = crate::settings::load(&memory);
    let _ = editing(&settings, &Scope::Defaults, platform());
    let _ = crate::workflow::view::view(&settings, &Scope::Defaults, platform(), false);
    assert_eq!(memory.stored(), stored);
    assert_eq!(memory.writes(), writes);
}
