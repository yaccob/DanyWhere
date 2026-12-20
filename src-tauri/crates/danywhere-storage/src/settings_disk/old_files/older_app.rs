//! The last release before the workflow, 0.11.1, reads the file this
//! version writes as it read it before the move: the move of the workflow
//! changes no value its settings model knows, path for path, against a
//! start of this version without the move (review of W9, 2026-12-20).
//! Whether the other migrations of this version change one is not asked
//! here: `old_files` and Probe 2 (`workflow::stored`'s tests) say that.
//!
//! 0.11.1's model is the file `0.11.0/model.txt` (0.11.1 changed nothing,
//! the folders' README says so), the types of its `AppSettings` without
//! comments. What that version reads of a file is the file seen through
//! those types ([`seen_by`]): a field it doesn't know is passed over, as
//! serde does without `deny_unknown_fields`, and a profile's `own` keeps
//! only the names of its values (`profile_layers::apply_coupling` of
//! 0.11.1: `profile.own.retain(|field| defaults.contains_key(field))`).
//! No code of 0.11.1 runs here.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{files_dir, in_each_session, leaves, old_files};
use danywhere_core::settings::{self, testing::MemoryFile};

/// The folder whose model 0.11.1 has.
const MODEL_OF_0_11_1: &str = "0.11.0";

/// A type of the model.
#[derive(Debug, Clone)]
enum Type {
    /// A number, a string, a switch, an enum: one value.
    Plain,
    List(Box<Type>),
    Map(Box<Type>),
    Optional(Box<Type>),
    Named(String),
}

/// What a name of the model stands for.
#[derive(Debug, Clone)]
enum Definition {
    Struct(Vec<(String, Type)>),
    Alias(Type),
    /// An enum, read as one value.
    Plain,
}

/// The model of `model.txt`: each type by its name.
struct Model(BTreeMap<String, Definition>);

/// `text` split at the commas outside brackets and braces.
fn split_top(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut part = String::new();
    for c in text.chars() {
        match c {
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    if !part.trim().is_empty() {
        parts.push(part);
    }
    parts.into_iter().map(|p| p.trim().to_string()).collect()
}

fn parse_type(text: &str) -> Type {
    let text = text.trim();
    if let Some(inner) = text.strip_suffix('?') {
        return Type::Optional(Box::new(parse_type(inner)));
    }
    if let Some(inner) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        return Type::List(Box::new(parse_type(inner)));
    }
    if let Some(inner) = text
        .strip_prefix("{string:")
        .and_then(|t| t.strip_suffix('}'))
    {
        return Type::Map(Box::new(parse_type(inner)));
    }
    const PLAIN: [&str; 11] = [
        "bool", "string", "float", "u8", "u16", "u32", "u64", "usize", "i32", "i64", "f64",
    ];
    if PLAIN.contains(&text) {
        Type::Plain
    } else {
        Type::Named(text.to_string())
    }
}

impl Model {
    fn read(folder: &str) -> Self {
        let path = files_dir().join(folder).join("model.txt");
        let text = std::fs::read_to_string(&path).unwrap();
        let mut types = BTreeMap::new();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let (name, rhs) = line.split_once(" = ").expect("a line of the model");
            let rhs = rhs.trim();
            let definition = if rhs.starts_with("External") || rhs.starts_with("Internal") {
                Definition::Plain
            } else if rhs.starts_with("{string:") {
                Definition::Alias(parse_type(rhs))
            } else if let Some(body) = rhs.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
                Definition::Struct(
                    split_top(body)
                        .iter()
                        .map(|field| {
                            let (name, ty) = field.split_once(':').expect("a field");
                            (name.trim().to_string(), parse_type(ty))
                        })
                        .collect(),
                )
            } else {
                Definition::Alias(parse_type(rhs))
            };
            types.insert(name.trim().to_string(), definition);
        }
        assert!(types.contains_key("AppSettings"), "{}", path.display());
        Self(types)
    }

    /// The fields of struct `name`.
    fn fields(&self, name: &str) -> BTreeSet<String> {
        match self.0.get(name) {
            Some(Definition::Struct(fields)) => fields.iter().map(|(n, _)| n.clone()).collect(),
            other => panic!("{name} is no struct of the model: {other:?}"),
        }
    }

    /// `value` as a version with this model reads it as `ty` (module
    /// comment).
    fn seen(&self, value: &Value, ty: &Type) -> Value {
        match (ty, value) {
            (Type::Plain, value) => value.clone(),
            (Type::Optional(_), Value::Null) => Value::Null,
            (Type::Optional(inner), value) => self.seen(value, inner),
            (Type::List(inner), Value::Array(items)) => {
                Value::Array(items.iter().map(|item| self.seen(item, inner)).collect())
            }
            (Type::Map(inner), Value::Object(map)) => Value::Object(
                map.iter()
                    .map(|(key, item)| (key.clone(), self.seen(item, inner)))
                    .collect(),
            ),
            (Type::Named(name), value) => match self.0.get(name) {
                Some(Definition::Plain) => value.clone(),
                Some(Definition::Alias(ty)) => self.seen(value, ty),
                Some(Definition::Struct(fields)) => self.seen_struct(name, fields, value),
                None => panic!("the model names no {name}"),
            },
            // A value of another kind than the model's is the model's
            // business to refuse; compared as it is.
            (_, value) => value.clone(),
        }
    }

    fn seen_struct(&self, name: &str, fields: &[(String, Type)], value: &Value) -> Value {
        let Value::Object(map) = value else {
            return value.clone();
        };
        let mut seen = Map::new();
        for (field, ty) in fields {
            let Some(item) = map.get(field) else {
                continue;
            };
            let mut item = self.seen(item, ty);
            if name == "Profile" && field == "own" {
                let values = self.fields("ProfileValues");
                if let Value::Array(names) = &mut item {
                    names.retain(|n| n.as_str().is_some_and(|n| values.contains(n)));
                }
            }
            seen.insert(field.clone(), item);
        }
        Value::Object(seen)
    }
}

/// The stored settings as 0.11.1 reads them.
fn seen_by(model: &Model, stored: &Value) -> Value {
    model.seen(stored, &Type::Named("AppSettings".to_string()))
}

/// `stored` without any workflow: the file before the move.
fn without_workflows(mut stored: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove("workflow");
                if let Some(Value::Array(own)) = map.get_mut("own") {
                    own.retain(|name| name != "workflow");
                }
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut stored);
    stored
}

/// The paths at which what 0.11.1 reads of `moved` differs from what it
/// reads of `before`, each with both values.
fn differences(model: &Model, before: &Value, moved: &Value) -> Vec<String> {
    let before = leaves(&seen_by(model, before));
    let moved = leaves(&seen_by(model, moved));
    let paths: BTreeSet<&String> = before.keys().chain(moved.keys()).collect();
    paths
        .into_iter()
        .filter_map(|path| match (before.get(path), moved.get(path)) {
            (Some(a), Some(b)) if a == b => None,
            (a, b) => Some(format!("{path}: {a:?} → {b:?}")),
        })
        .collect()
}

/// The file a start of this version writes of an old file without the
/// move, and what the move makes of that file: what is made at random at
/// a start (`post_process_request_id`) is made once, so only the move
/// differs.
fn moved_and_before(stored: &Value) -> (Value, Value) {
    let before = settings::stored_before_workflows(without_workflows(stored.clone()));
    let memory = MemoryFile::holding(before.clone());
    let _ = settings::load(&memory);
    (memory.stored().unwrap(), before)
}

#[test]
fn the_last_release_reads_every_value_it_knows_unchanged_after_the_move() {
    in_each_session(
        "older_app::the_last_release_reads_every_value_it_knows_unchanged_after_the_move",
        |session| {
            let model = Model::read(MODEL_OF_0_11_1);
            let mut failed = Vec::new();
            for file in old_files() {
                let (moved, before) = moved_and_before(&file.settings());
                assert!(
                    moved["default_values"]["workflow"].is_object(),
                    "{}: the workflow didn't move in",
                    file.version
                );
                let seen = leaves(&seen_by(&model, &moved));
                assert!(
                    seen.len() > 300 && seen.keys().any(|p| p.contains("/end_keys/")),
                    "{}: 0.11.1 reads too little of the file to compare ({} values)",
                    file.version,
                    seen.len()
                );
                let differ = differences(&model, &before, &moved);
                if !differ.is_empty() {
                    failed.push(format!(
                        "{} in {}: {differ:#?}",
                        file.version,
                        session.name()
                    ));
                }
            }
            assert!(failed.is_empty(), "{}", failed.join("\n"));
        },
    );
}

/// The comparison sees a value 0.11.1 knows that changed or went, and
/// passes over one it doesn't know (the counter-check of the test above).
#[test]
fn the_comparison_finds_a_changed_or_missing_value_and_passes_over_an_unknown_one() {
    let model = Model::read(MODEL_OF_0_11_1);
    let files = old_files();
    let newest = files.last().unwrap();
    let (moved, before) = moved_and_before(&newest.settings());
    assert_eq!(differences(&model, &before, &moved), Vec::<String>::new());

    let mut changed = moved.clone();
    changed["default_values"]["end_keys"][0]["append_text"] = Value::from("{Tab}{Tab}");
    let differ = differences(&model, &before, &changed);
    assert_eq!(differ.len(), 1, "{differ:#?}");
    assert!(
        differ[0].contains("/default_values/end_keys/"),
        "{differ:#?}"
    );

    let mut gone = moved.clone();
    gone["profiles"][0]["values"]
        .as_object_mut()
        .unwrap()
        .remove("hold_keys");
    assert!(!differences(&model, &before, &gone).is_empty());

    let mut own = moved.clone();
    let first_own = own["profiles"][0]["own"].as_array_mut().unwrap();
    first_own.push(Value::from("post_process_timeout_secs"));
    assert!(!differences(&model, &before, &own).is_empty());

    let mut unknown = moved.clone();
    unknown["default_values"]["workflow"] = Value::from("anything");
    unknown["profiles"][0]["own"]
        .as_array_mut()
        .unwrap()
        .push(Value::from("something_new"));
    unknown["something_new"] = Value::from(true);
    assert_eq!(differences(&model, &before, &unknown), Vec::<String>::new());
}
