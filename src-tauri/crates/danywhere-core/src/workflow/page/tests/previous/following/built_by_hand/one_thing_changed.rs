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
                    let steps = exit.steps.as_array().unwrap().iter();
                    let mut does = steps.map(|step| step["do"].as_str().unwrap());
                    let ends = exit.on != "command" && exit.end.is_some();
                    ends && !does.any(|what| what.starts_with("post_process"))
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
    let own = has(&memory, &profile_scope());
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
    let back = has(&memory, &profile_scope());
    same(&back.0, &own.0) && back.1 == own.1
}

/// One row: what is changed, in what, who stored it, and whether DanyWhere is
/// started again after each step.
type Row = (Thing, Start, By012, bool);

/// The rows of every run: each thing with what tells that it is a person's.
/// - What a template takes over is told by the state behind it, so 0.12.0
///   stored just that, or all.
/// - What no list makes is told by itself: once noted, once not.
/// - What the lists make is told by the profile's own, beside one drawn
///   before and beside what the defaults' changes make of a template's: each
///   of these once.
///
/// Left out, and only in the whole table below: the same with each other
/// template, with and without a new start, and with a file of 0.12.0 that
/// ends at any other step.
fn chosen_rows() -> Vec<Row> {
    use Template::{OneKeyAsSpoken, OneKeyTapPostProcesses, SeparateKeys};
    let taken_over = [Thing::HoldTime, Thing::EarlierDictations];
    let drawn = [
        Thing::CircleName,
        Thing::KeyTypedAtTheEnd,
        Thing::CheckAtOneEnd,
        Thing::EndKeyInTheDiagram,
    ];
    let by_lists = [Thing::EndInTheList, Thing::NameOfAnEnd, Thing::Mode];
    let mut rows = Vec::new();
    let mut each = |things: &[Thing], of: &[(Start, By012, bool)]| {
        for thing in things {
            rows.extend(
                of.iter()
                    .map(|(start, by, again)| (*thing, *start, *by, *again)),
            );
        }
    };
    each(
        &taken_over,
        &[
            (Start::Template(SeparateKeys), By012::TheChange, true),
            (
                Start::Template(OneKeyAsSpoken),
                By012::TheTemplateToo,
                false,
            ),
            (Start::TheDefaults, By012::TwoDefaultsToo, false),
        ],
    );
    each(
        &drawn,
        &[
            (Start::TemplateOverDrawn(SeparateKeys), By012::Nothing, true),
            (
                Start::Template(OneKeyTapPostProcesses),
                By012::TwoDefaultsToo,
                false,
            ),
        ],
    );
    each(
        &by_lists,
        &[
            (
                Start::TemplateOverDrawn(OneKeyTapPostProcesses),
                By012::Nothing,
                true,
            ),
            (
                Start::TemplateOverDrawn(SeparateKeys),
                By012::TheChange,
                false,
            ),
            (Start::TheDefaults, By012::ADefaultToo, false),
            (
                Start::Template(OneKeyAsSpoken),
                By012::TwoDefaultsToo,
                false,
            ),
        ],
    );
    rows
}

fn none_is_lost(rows: impl IntoIterator<Item = Row>) {
    let mut lost = Vec::new();
    for (thing, start, by, restart) in rows {
        if !comes_back(start, thing, by, restart) {
            lost.push(format!("{thing:?} on {start:?}, {by:?}, {restart}"));
        }
    }
    assert!(lost.is_empty(), "{} lost:\n{}", lost.len(), lost.join("\n"));
}

#[test]
fn whatever_the_one_thing_is_it_comes_back() {
    none_is_lost(chosen_rows());
}

/// The whole table, 630 rows.
#[test]
#[ignore = "takes minutes"]
fn whatever_the_one_thing_is_it_comes_back_from_everywhere() {
    let mut all = Vec::new();
    for thing in THINGS {
        for start in Start::all() {
            for by in BY_0_12_0 {
                all.extend([false, true].map(|restart| (thing, start, by, restart)));
            }
        }
    }
    none_is_lost(all);
}
