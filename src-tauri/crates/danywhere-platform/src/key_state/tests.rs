//! The keys' codes against the pinned handy-keys, and where they are read.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The pinned fork's file `src/platform/<path>`.
fn fork_file(path: &str) -> String {
    let file = crate::own_keys_out::tests::pinned_handy_keys()
        .join("src")
        .join("platform")
        .join(path);
    std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file:?}: {e}"))
}

/// `pub const NAME: u16 = 0x..;` in `source`, by name.
fn constants(source: &str) -> BTreeMap<String, u16> {
    source
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("pub const ")?;
            let (name, value) = rest.split_once(": u16 = ")?;
            let hex = value.split(';').next()?.trim().strip_prefix("0x")?;
            Some((name.to_string(), u16::from_str_radix(hex, 16).ok()?))
        })
        .collect()
}

/// The arms `<code> => Some(Key::<Variant>)` of the function `name` in
/// `source`, each code given by `code_of`, with the key's variant name.
fn arms(
    source: &str,
    name: &str,
    code_of: impl Fn(&str) -> Option<u16>,
) -> BTreeSet<(String, u16)> {
    let start = source.find(&format!("fn {name}(")).expect("the function");
    let body = &source[start..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    body.lines()
        .filter_map(|line| {
            let line = line.split("//").next()?;
            let (left, right) = line.trim().split_once(" => Some(Key::")?;
            let variant = right.strip_suffix("),")?;
            let code = left.split(" if ").next()?.trim();
            Some((variant.to_string(), code_of(code)?))
        })
        .collect()
}

fn table(entries: &[(Key, u16)]) -> BTreeSet<(String, u16)> {
    entries
        .iter()
        .map(|(key, code)| (format!("{key:?}"), *code))
        .collect()
}

#[test]
fn macos_reads_each_key_by_the_code_handy_keys_reads_it_by() {
    let source = fork_file("macos/keycode.rs");
    let codes = constants(&source);
    let fork = arms(&source, "keycode_to_key", |code| {
        codes.get(code.strip_prefix("keycodes::")?).copied()
    });
    assert_eq!(fork.len(), MACOS_CODES.len(), "a key twice in the table");
    assert_eq!(table(MACOS_CODES), fork);
}

#[test]
fn only_macos_reads_the_keys_state() {
    // Windows' and Linux's shortcuts report a release with the main key
    // already; nothing is read there, so nothing read wrongly (a key a hook
    // swallowed reads as up on Windows) can hold a release back.
    assert_eq!(key_state().is_some(), cfg!(target_os = "macos"));
}
