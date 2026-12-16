//! DanyWhere: a stack whose chain of kept steps (`VersionStep::replaced`)
//! is deeper than `serde_json` reads by default (128 levels): each step a
//! redo, a post-processing that gave the version's text back or a version
//! deleted kept went one level deeper, without a limit, until
//! `replaced::compact` kept each way once. Such an entry is read again with
//! its texts, and comes back compacted, so its next change stores it as an
//! older build reads it.
//!
//! Reading it takes a stack as deep as the chain, so it is read on a thread
//! of its own with room for [`MOST_LEVELS`] levels; a column nested deeper
//! than that is no stack History ever wrote, and stays ignored.

use serde::Deserialize;

use super::{replaced, Stored};

/// The deepest nesting read again; far past any chain a person made.
const MOST_LEVELS: usize = 20_000;

/// The stack of the thread that reads it: room for [`MOST_LEVELS`] levels
/// of a debug build, reserved, not used, by a shallower one.
const READER_STACK: usize = 512 << 20;

/// `json`, which `serde_json` refused with `error`, read without its depth
/// limit where that was the refusal, its chains compacted; `None`
/// otherwise.
pub(super) fn read(json: &str, error: &serde_json::Error) -> Option<Stored> {
    if !error.is_syntax() || !error.to_string().starts_with("recursion limit exceeded") {
        return None;
    }
    if nesting(json) > MOST_LEVELS {
        return None;
    }
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("history-stack".into())
            .stack_size(READER_STACK)
            .spawn_scoped(scope, || without_limit(json))
            .ok()?
            .join()
            .ok()
            .flatten()
    })
}

/// `json` read without the depth limit, compacted where it reads; what was
/// read deep is let go of here, on this thread's stack.
fn without_limit(json: &str) -> Option<Stored> {
    let mut deserializer = serde_json::Deserializer::from_str(json);
    deserializer.disable_recursion_limit();
    let mut stored = Stored::deserialize(&mut deserializer).ok()?;
    deserializer.end().ok()?;
    match &mut stored {
        Stored::Whole { stack } | Stored::Above(stack) => replaced::compact_stack(stack),
    }
    Some(stored)
}

/// How deep the objects and arrays of `json` nest, its strings left out.
fn nesting(json: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0usize);
    let (mut in_string, mut escaped) = (false, false);
    for byte in json.bytes() {
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

#[cfg(test)]
mod tests {
    use super::nesting;

    #[test]
    fn nesting_counts_objects_and_arrays_but_not_strings() {
        assert_eq!(nesting("{}"), 1);
        assert_eq!(nesting(r#"{"a":[{"b":"{[{[\"{"}]}"#), 3);
        assert_eq!(nesting(r#""{{{{""#), 0);
        assert_eq!(nesting(&"[".repeat(300)), 300);
    }
}
