//! Lists made at random, with a fixed seed: every one makes a workflow that
//! runs (no check finds an error), and what of the lists it leaves out
//! says why.

use super::{every_context, passing};
use crate::end_keys::EndKey;
use crate::profiles::ProfileValues;
use crate::settings::PostProcessMode;
use crate::start_keys::StartKey;

/// xorshift64*: the same numbers on every system and every run.
pub(crate) struct Numbers(pub(crate) u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

/// Combinations the lists draw from: plain keys, keys with modifiers that
/// share a key or a modifier with others, sides, Fn and a modifier alone.
const COMBINATIONS: [&str; 22] = [
    "ctrl+space",
    "space",
    "shift+space",
    "return",
    "ctrl+return",
    "ctrl+shift+return",
    "shift+return",
    "tab",
    "ctrl+tab",
    "f5",
    "option+space",
    "command+k",
    "ctrl+alt+space",
    "ctrl+alt+shift+space",
    "f13",
    "fn",
    "option_right",
    "ctrl_left+f6",
    "shift+tab",
    "ctrl+shift+space",
    "fn+f7",
    "ctrl+option+return",
];

const APPENDS: [&str; 7] = [
    "",
    " ",
    "{Enter}",
    " {Shift+Enter}",
    "\\n\\n",
    "x{Tab}",
    "{Ctrl+Enter}{Enter}",
];

fn entry(numbers: &mut Numbers, id: String, shortcut: &str) -> EndKey {
    EndKey {
        id,
        name: String::new(),
        shortcut: shortcut.to_string(),
        append_text: numbers.pick(&APPENDS).to_string(),
        send_context: numbers.chance(50),
        post_processes: numbers.chance(50),
        prompt_id: if numbers.chance(30) {
            "mail_reply".to_string()
        } else {
            String::new()
        },
        send_collected_context: numbers.chance(70),
    }
}

/// Up to `most` entries on combinations of their own.
fn list(numbers: &mut Numbers, what: &str, most: usize) -> Vec<EndKey> {
    let mut taken: Vec<&str> = Vec::new();
    (0..numbers.below(most + 1))
        .filter_map(|index| {
            let shortcut = numbers.pick(&COMBINATIONS);
            if taken.contains(&shortcut) {
                return None;
            }
            taken.push(shortcut);
            Some(entry(numbers, format!("{what}_{index}"), shortcut))
        })
        .collect()
}

pub(crate) fn random_values(numbers: &mut Numbers, base: &ProfileValues) -> ProfileValues {
    let mut values = base.clone();
    values.start_keys = list(numbers, "start", 2)
        .into_iter()
        .map(|key| StartKey {
            id: key.id,
            shortcut: key.shortcut,
        })
        .collect();
    values.hold_keys = list(numbers, "hold", 3);
    // The other lists like to share combinations with these.
    values.end_keys = list(numbers, "end", 4);
    if numbers.chance(40) {
        if let Some(start) = values.start_keys.first() {
            let shortcut = start.shortcut.clone();
            if !values.end_keys.iter().any(|end| end.shortcut == shortcut) {
                values
                    .end_keys
                    .push(entry(numbers, "end_start".to_string(), &shortcut));
            }
        }
    }
    values.instruction_keys = list(numbers, "instruction", 2);
    // Now and then a store holds a combination twice in a list, or one that
    // doesn't read (an older build's, a hand-edited file).
    if numbers.chance(15) {
        if let Some(first) = values.end_keys.first().cloned() {
            values.end_keys.push(EndKey {
                id: "end_again".to_string(),
                ..first
            });
        }
    }
    if numbers.chance(10) {
        values
            .hold_keys
            .push(entry(numbers, "hold_unreadable".to_string(), "ctrl+banana"));
    }
    values.post_process_mode = [
        PostProcessMode::Never,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::Always,
    ][numbers.below(3)];
    values
}

#[test]
fn five_hundred_random_lists_make_workflows_that_run_and_say_what_they_leave_out() {
    let base = ProfileValues::from_settings(&crate::settings::get_default_settings());
    let contexts = every_context();
    let mut numbers = Numbers(0x5eed_2026_1217);
    let (mut workflows, mut leaving_out) = (0, 0);
    for case in 0..600 {
        let values = random_values(&mut numbers, &base);
        let context = contexts[numbers.below(contexts.len())].clone();
        let made = passing(&values, context, &format!("random lists {case}"));
        workflows += 1;
        if !made.left_out.is_empty() {
            leaving_out += 1;
        }
        for problem in &made.left_out {
            let (code, combo) = problem.reason.split_once(':').unwrap();
            assert!(
                code.ends_with("-key-shortcut-twice")
                    || code.ends_with("-key-unreadable")
                    || code == "keys-overlap",
                "{case}: {problem}"
            );
            assert!(!combo.is_empty(), "{case}: {problem}");
        }
    }
    assert!(workflows >= 500);
    // The lists share combinations often enough that some are left out.
    assert!(leaving_out > 0, "nothing was left out");
}
