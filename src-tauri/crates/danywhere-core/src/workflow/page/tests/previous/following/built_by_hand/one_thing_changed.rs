//! A workflow in which a person changed one thing alone, whatever that is,
//! is theirs: a template and what the defaults' next change makes of it leave
//! it one press of "Previous State" away, also where 0.12.0, which notes
//! nothing of whose a workflow is, stored some of it.

use super::*;

/// The one thing a person changes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Thing {
    HoldTime,
    EarlierDictations,
    CircleName,
    KeyTypedAtTheEnd,
    CheckAtOneEnd,
    EndKeyInTheDiagram,
    EndInTheList,
    NameOfAnEnd,
    Mode,
}

const THINGS: [Thing; 9] = [
    Thing::HoldTime,
    Thing::EarlierDictations,
    Thing::CircleName,
    Thing::KeyTypedAtTheEnd,
    Thing::CheckAtOneEnd,
    Thing::EndKeyInTheDiagram,
    Thing::EndInTheList,
    Thing::NameOfAnEnd,
    Thing::Mode,
];

/// Who stored what: 0.12.0 up to the change, up to the template after it, or
/// up to the first or the second change of the defaults after that, or this
/// version all of it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By012 {
    Nothing,
    TheChange,
    TheTemplateToo,
    ADefaultToo,
    TwoDefaultsToo,
}

const BY_0_12_0: [By012; 5] = [
    By012::Nothing,
    By012::TheChange,
    By012::TheTemplateToo,
    By012::ADefaultToo,
    By012::TwoDefaultsToo,
];

impl Thing {
    fn change(self, memory: &MemoryFile) {
        let scope = profile_scope();
        let change = |edit: Value| drop(edited(memory, &scope, edit));
        let end = end_in(memory, &scope);
        match self {
            Self::HoldTime => drop(hold_ms(memory, &scope, 700)),
            Self::EarlierDictations => {
                let value = !page_of(memory, &scope).defaults.earlier_dictations;
                change(json!({ "op": "set_earlier_dictations", "value": value }));
            }
            Self::CircleName => {
                let circle = json!({ "circle": end.from });
                change(json!({ "op": "set_circle_name", "circle": circle, "name": "Mine" }));
            }
            Self::KeyTypedAtTheEnd => {
                let steps = steps_with_key(&end.steps, true);
                change(json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps }));
            }
            Self::CheckAtOneEnd => {
                let exits = page_of(memory, &scope).exits;
                let spoken = |exit: &&EditableExit| {
                    let steps = exit.steps.as_array().unwrap();
                    let does = |what: &str| steps.iter().any(|step| step["do"] == json!(what));
                    does("recognize") && !does("post_process")
                };
                let exit = exits.iter().find(spoken).unwrap();
                let mut steps = exit.steps.as_array().unwrap().clone();
                let at = steps
                    .iter()
                    .position(|step| step["do"] == json!("recognize"));
                steps.insert(at.unwrap() + 1, json!({ "do": "check_names" }));
                change(json!({ "op": "set_steps_of_end", "exit": exit.id, "steps": steps }));
            }
            Self::EndKeyInTheDiagram => change(key_of(&end, "f7")),
            Self::EndInTheList => end_in_the_list(memory, &scope, "end_1795307930036", "f7"),
            Self::NameOfAnEnd => named(memory, &scope, "Mine"),
            Self::Mode => crate::settings::update(memory, |settings| {
                let now = values_of(settings, &scope).unwrap().post_process_mode;
                let mode = match now {
                    PostProcessMode::Always => PostProcessMode::Never,
                    _ => PostProcessMode::Always,
                };
                let mode = serde_json::to_value(mode).unwrap();
                crate::profile_layers::set_value(settings, &scope, "post_process_mode", mode)
            })
            .map(drop)
            .unwrap(),
        }
    }
}

/// What the person changes the thing in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Start {
    TheDefaults,
    Template(Template),
    /// A template that replaced a workflow the person drew before.
    TemplateOverDrawn(Template),
}

impl Start {
    fn all() -> impl Iterator<Item = Self> {
        let over_drawn = Template::ALL.map(Self::TemplateOverDrawn);
        let templates = Template::ALL.map(Self::Template);
        std::iter::once(Self::TheDefaults)
            .chain(templates)
            .chain(over_drawn)
    }

    fn template(self) -> Option<Template> {
        match self {
            Self::TheDefaults => None,
            Self::Template(template) | Self::TemplateOverDrawn(template) => Some(template),
        }
    }
}

/// What the person has in the profile: its workflow and the end's name.
fn has(memory: &MemoryFile) -> (Value, String) {
    let scope = profile_scope();
    (workflow_in(memory, &scope), name_of(memory, &scope))
}

/// `memory`'s files as 0.12.0 wrote them, which kept a state before every
/// change of the defaults: one more than this version does, `left`, before the
/// last.
fn with_one_more_state(memory: &MemoryFile, left: &AppSettings) -> MemoryFile {
    let memory = as_0_12_0_wrote_them(memory);
    let mut kept = memory.kept().unwrap();
    let states = kept["layers"][PROFILE]["before"].as_array_mut().unwrap();
    // The change was none of the profile's own: only its workflow and its
    // lists are others than the template left them.
    let mut state = states[0].clone();
    let values = &left.profiles[0].values;
    state["state"]["workflow"] = json!(values.workflow);
    state["state"]["lists"]["end_keys"] = json!(values.end_keys);
    assert_ne!(state, states[0]);
    states.insert(0, state);
    MemoryFile::holding(memory.stored().unwrap()).with_kept(kept)
}

/// Whether one press brings what the person built, `start` with `thing`
/// changed, back.
fn comes_back(start: Start, thing: Thing, by: By012, restart: bool) -> bool {
    let mut memory = with_profile();
    let again = |memory: &mut MemoryFile| {
        if restart {
            *memory = restarted(memory);
        }
    };
    if let Start::TemplateOverDrawn(_) = start {
        built(&memory, &profile_scope(), 600);
    }
    if let Some(start) = start.template() {
        template(&memory, &profile_scope(), start);
    }
    thing.change(&memory);
    let own = has(&memory);
    if by == By012::TheChange {
        memory = as_0_12_0_wrote_them(&memory);
    }
    again(&mut memory);
    let next = match start.template() {
        Some(Template::OneKeyAsSpoken) => Template::SeparateKeys,
        _ => Template::OneKeyAsSpoken,
    };
    template(&memory, &profile_scope(), next);
    if by == By012::TheTemplateToo {
        memory = as_0_12_0_wrote_them(&memory);
    }
    again(&mut memory);
    end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6");
    if by == By012::ADefaultToo {
        memory = as_0_12_0_wrote_them(&memory);
    }
    if by == By012::TwoDefaultsToo {
        let left = crate::settings::load(&memory);
        end_in_the_list(&memory, &Scope::Defaults, "end_1795307930077", "f9");
        memory = with_one_more_state(&memory, &left);
    }
    again(&mut memory);
    if brought_back(&memory, &profile_scope()).is_err() {
        return false;
    }
    let back = has(&memory);
    same(&back.0, &own.0) && back.1 == own.1
}

#[test]
fn whatever_the_one_thing_is_it_comes_back() {
    let mut lost = Vec::new();
    for thing in THINGS {
        for start in Start::all() {
            for by in BY_0_12_0 {
                for restart in [false, true] {
                    if !comes_back(start, thing, by, restart) {
                        lost.push(format!("{thing:?} on {start:?}, {by:?}, {restart}"));
                    }
                }
            }
        }
    }
    assert!(lost.is_empty(), "{} lost:\n{}", lost.len(), lost.join("\n"));
}
