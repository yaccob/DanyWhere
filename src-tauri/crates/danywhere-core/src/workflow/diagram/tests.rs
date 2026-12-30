//! How many runs a drawing takes with many keys, counted, never timed. That
//! it shows what the run does is held in `workflow/tests/diagram.rs`.

use super::super::tests::many_keys::{growing, listed, KINDS};
use super::super::tests::on_macos;
use super::*;

/// At most about quadratic: ten runs and ways out of them for each pair of keys,
/// however the keys came into the workflow.
#[test]
fn the_runs_grow_with_the_keys_and_never_double_with_each() {
    const KEYS: [usize; 3] = [12, 24, 36];
    let counted = |name: &str, workflow_of: &dyn Fn(usize) -> Workflow| {
        for keys in KEYS {
            let workflow = workflow_of(keys);
            let Runs {
                runs, ways, cut, ..
            } = runs_of(&workflow, None);
            assert!(!cut);
            let steps = runs.len() + ways.iter().map(Vec::len).sum::<usize>();
            eprintln!(
                "{name}: {} runs, {steps} steps with {keys} keys",
                runs.len()
            );
            assert!(
                steps <= 10 * keys * keys,
                "{name}: {steps} steps with {keys} keys"
            );
        }
    };
    counted("the lists", &|keys| listed(keys, &on_macos()));
    for kind in KINDS {
        let grown = |keys| growing(kind, keys, &on_macos()).pop().unwrap();
        counted(&format!("{kind:?}"), &grown);
    }
}
