//! The settings model as its types say it (`specta`), without doc comments
//! and without code: each type's fields with their types and each enum's
//! variants, as they are stored. The test of the old settings files reads
//! it to tell when the model changed since the newest file; the program
//! that makes a file (`settings-files/make_file.rs`) reads it to give every
//! value something else than its default. This file compiles against every
//! version since 0.8.0, so it names nothing but `AppSettings`.

use std::collections::BTreeMap;
use std::fmt::Write;

use danywhere_core::settings::AppSettings;
use specta::datatype::{DataType, EnumRepr, EnumVariants, Field, LiteralType, StructFields};
use specta::{Generics, Type, TypeCollection};

/// A type of the model.
#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Bool,
    /// An integer (`u64`, `u32`, `usize`, …), by its Rust name.
    Int(&'static str),
    Float,
    Str,
    /// A value only this one can have (a literal type).
    Literal(String),
    Any,
    List(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Option(Box<Ty>),
    Tuple(Vec<Ty>),
    /// A type of its own, by name; its definition is in [`Model::types`].
    Named(String),
    Struct(Vec<(String, Ty)>),
    /// An enum's variants, each with its fields where it has some, and
    /// how serde writes them.
    Enum(Repr, Vec<(String, Option<Box<Ty>>)>),
}

/// How an enum's variant is written (serde's representations).
#[derive(Debug, Clone, PartialEq)]
pub enum Repr {
    External,
    Untagged,
    Internal(String),
    Adjacent(String, String),
}

/// The settings model: the type of `AppSettings` and every type it names.
pub struct Model {
    pub root: Ty,
    /// The fields `AppSettings` leaves out of the bindings, which count
    /// all the same: each by its name in the file, with its type.
    pub skipped: Vec<(String, Ty)>,
    pub types: BTreeMap<String, Ty>,
}

impl Model {
    /// The model of the `AppSettings` this is compiled with.
    pub fn of_app_settings() -> Self {
        let mut collection = TypeCollection::default();
        let root = AppSettings::inline(&mut collection, Generics::Definition);
        let mut types = BTreeMap::new();
        let root = convert(&root, &mut collection, &mut types);
        let skipped = super::skipped::fields(&mut collection)
            .iter()
            .map(|(name, dt)| (name.clone(), convert(dt, &mut collection, &mut types)))
            .collect();
        Model {
            root,
            skipped,
            types,
        }
    }

    /// The type named `name`, or `ty` itself where it names none.
    #[allow(dead_code)] // for settings-files/make_file.rs
    pub fn resolve<'a>(&'a self, ty: &'a Ty) -> &'a Ty {
        match ty {
            Ty::Named(name) => self.types.get(name).map_or(ty, |t| self.resolve(t)),
            _ => ty,
        }
    }

    /// The model as text, one line per type, sorted: what changes when a
    /// field, a type or a variant changes, and nothing else.
    pub fn text(&self) -> String {
        let mut out = format!("AppSettings = {}\n", render(&self.root));
        for (name, ty) in &self.skipped {
            let _ = writeln!(
                out,
                "AppSettings.{name} (left out of the bindings) = {}",
                render(ty)
            );
        }
        for (name, ty) in &self.types {
            let _ = writeln!(out, "{name} = {}", render(ty));
        }
        out
    }
}

fn convert(dt: &DataType, collection: &mut TypeCollection, types: &mut BTreeMap<String, Ty>) -> Ty {
    use specta::datatype::PrimitiveType as P;
    match dt {
        DataType::Any | DataType::Unknown => Ty::Any,
        DataType::Primitive(p) => match p {
            P::bool => Ty::Bool,
            P::f32 | P::f64 => Ty::Float,
            P::String | P::char => Ty::Str,
            other => Ty::Int(other.to_rust_str()),
        },
        DataType::Literal(literal) => Ty::Literal(match literal {
            LiteralType::String(s) => format!("{s:?}"),
            LiteralType::None => "null".to_string(),
            other => format!("{other:?}"),
        }),
        DataType::List(list) => Ty::List(Box::new(convert(list.ty(), collection, types))),
        DataType::Map(map) => Ty::Map(
            Box::new(convert(map.key_ty(), collection, types)),
            Box::new(convert(map.value_ty(), collection, types)),
        ),
        DataType::Nullable(inner) => Ty::Option(Box::new(convert(inner, collection, types))),
        DataType::Tuple(tuple) => Ty::Tuple(
            tuple
                .elements()
                .iter()
                .map(|t| convert(t, collection, types))
                .collect(),
        ),
        DataType::Struct(s) => match s.fields() {
            StructFields::Unit => Ty::Literal("null".to_string()),
            StructFields::Unnamed(fields) => {
                let mut tys: Vec<Ty> = fields
                    .fields()
                    .iter()
                    .filter_map(|f| f.ty().map(|t| convert(t, collection, types)))
                    .collect();
                if tys.len() == 1 {
                    tys.remove(0)
                } else {
                    Ty::Tuple(tys)
                }
            }
            StructFields::Named(fields) => Ty::Struct(named_fields(
                fields.fields().iter().map(|(n, f)| (n.to_string(), f)),
                collection,
                types,
            )),
        },
        DataType::Enum(e) => {
            let repr = match e.repr() {
                EnumRepr::External => Repr::External,
                EnumRepr::Untagged => Repr::Untagged,
                EnumRepr::Internal { tag } => Repr::Internal(tag.to_string()),
                EnumRepr::Adjacent { tag, content } => {
                    Repr::Adjacent(tag.to_string(), content.to_string())
                }
            };
            let variants = e
                .variants()
                .iter()
                .filter(|(_, v)| !v.skip())
                .map(|(name, v)| {
                    let inner = match v.inner() {
                        EnumVariants::Unit => None,
                        EnumVariants::Named(fields) => Some(Box::new(Ty::Struct(named_fields(
                            fields.fields().iter().map(|(n, f)| (n.to_string(), f)),
                            collection,
                            types,
                        )))),
                        EnumVariants::Unnamed(fields) => {
                            let mut tys: Vec<Ty> = fields
                                .fields()
                                .iter()
                                .filter_map(|f| f.ty().map(|t| convert(t, collection, types)))
                                .collect();
                            Some(Box::new(if tys.len() == 1 {
                                tys.remove(0)
                            } else {
                                Ty::Tuple(tys)
                            }))
                        }
                    };
                    (name.to_string(), inner)
                })
                .collect();
            Ty::Enum(repr, variants)
        }
        DataType::Reference(reference) => {
            let name = reference.name().to_string();
            if !types.contains_key(&name) {
                // A placeholder first, so that a type that names itself
                // ends.
                types.insert(name.clone(), Ty::Any);
                let named = collection.get(reference.sid()).cloned();
                let ty = match named {
                    Some(named) => convert(&named.inner, collection, types),
                    None => Ty::Any,
                };
                types.insert(name.clone(), ty);
            }
            Ty::Named(name)
        }
        DataType::Generic(g) => Ty::Literal(format!("generic {g:?}")),
    }
}

fn named_fields<'a>(
    fields: impl Iterator<Item = (String, &'a Field)>,
    collection: &mut TypeCollection,
    types: &mut BTreeMap<String, Ty>,
) -> Vec<(String, Ty)> {
    let mut out = Vec::new();
    for (name, field) in fields {
        let Some(ty) = field.ty() else { continue };
        let ty = convert(ty, collection, types);
        if field.flatten() {
            // A flattened struct's fields are stored beside the others.
            let resolved = match &ty {
                Ty::Named(n) => types.get(n).cloned().unwrap_or(Ty::Any),
                other => other.clone(),
            };
            if let Ty::Struct(inner) = resolved {
                out.extend(inner);
                continue;
            }
        }
        out.push((name, ty));
    }
    out
}

fn render(ty: &Ty) -> String {
    match ty {
        Ty::Bool => "bool".into(),
        Ty::Int(name) => (*name).into(),
        Ty::Float => "float".into(),
        Ty::Str => "string".into(),
        Ty::Literal(l) => l.clone(),
        Ty::Any => "any".into(),
        Ty::List(t) => format!("[{}]", render(t)),
        Ty::Map(k, v) => format!("{{{}: {}}}", render(k), render(v)),
        Ty::Option(t) => format!("{}?", render(t)),
        Ty::Tuple(ts) => format!("({})", ts.iter().map(render).collect::<Vec<_>>().join(", ")),
        Ty::Named(n) => n.clone(),
        Ty::Struct(fields) => format!(
            "{{ {} }}",
            fields
                .iter()
                .map(|(n, t)| format!("{n}: {}", render(t)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Ty::Enum(repr, variants) => format!(
            "{repr:?} {}",
            variants
                .iter()
                .map(|(n, inner)| match inner {
                    Some(t) => format!("{n}({})", render(t)),
                    None => n.clone(),
                })
                .collect::<Vec<_>>()
                .join(" | ")
        ),
    }
}
