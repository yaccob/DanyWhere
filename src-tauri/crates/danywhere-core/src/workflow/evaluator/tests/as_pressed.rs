//! Of several releases of one main key in a state the one counts whose
//! combination was pressed; only where none is drawn for it, the first one.

use super::*;

const RETURN: &str = "return";
const SHIFT_RETURN: &str = "shift+return";

/// During a recording ↩ and ⇧↩ lead to one state, which has a release for each
/// of `releases`, in their order; each ends the recording.
fn drawn(releases: &[&str]) -> Workflow {
    let start = vec![Step::of(Action::StartRecording)];
    let mut exits = vec![
        exit("start", 0, On::Press, Some("f8"), 1, start),
        exit("return down", 1, On::Press, Some(RETURN), 2, vec![]),
        exit("shift down", 1, On::Press, Some(SHIFT_RETURN), 2, vec![]),
    ];
    exits.extend(releases.iter().map(|keys| {
        let id = format!("{keys} up");
        exit(&id, 2, On::Release, Some(keys), 0, ending())
    }));
    workflow_of(exits)
}

/// Both orders of the two releases in the file.
const BOTH: [[&str; 2]; 2] = [[RETURN, SHIFT_RETURN], [SHIFT_RETURN, RETURN]];

/// The exit taken as the key goes up that went down as the first of `presses`;
/// the system repeats it as the others, and reports it up as `up`.
fn taken(releases: &[&str], presses: &[&str], up: &str) -> Vec<String> {
    let mut run = Run::of(&drawn(releases));
    run.press("f8");
    run.release("f8");
    for (at, keys) in presses.iter().enumerate() {
        let pressed = run.press(keys);
        assert_eq!(pressed.taken.is_empty(), at > 0, "{presses:?}");
    }
    let answer = run.release(up);
    assert!(run.evaluator.is_rest(&run.place), "{presses:?}, {up} up");
    answer.taken
}

#[test]
fn a_release_is_the_one_of_the_combination_pressed_whichever_key_goes_up_first() {
    for releases in BOTH {
        for (pressed, takes) in [(RETURN, "return up"), (SHIFT_RETURN, "shift+return up")] {
            // ⇧ goes up last, or first and the system names the key without it.
            for up in [RETURN, SHIFT_RETURN] {
                let name = format!("{releases:?}: {pressed} down, {up} up");
                assert_eq!(taken(&releases, &[pressed], up), [takes], "{name}");
            }
        }
    }
}

/// The system repeats the key held on with the modifiers there are then.
#[test]
fn a_modifier_that_comes_or_goes_while_the_key_is_down_names_no_other_release() {
    for releases in BOTH {
        for up in [RETURN, SHIFT_RETURN] {
            let without = taken(&releases, &[SHIFT_RETURN, RETURN], up);
            assert_eq!(without, ["shift+return up"], "{releases:?}: ⇧ went, {up}");
            let with = taken(&releases, &[RETURN, SHIFT_RETURN], up);
            assert_eq!(with, ["return up"], "{releases:?}: ⇧ came, {up}");
        }
    }
}

#[test]
fn the_main_key_counts_where_no_release_is_drawn_for_the_combination() {
    for (drawn, pressed) in [(RETURN, SHIFT_RETURN), (SHIFT_RETURN, RETURN)] {
        for up in [RETURN, SHIFT_RETURN] {
            let takes = format!("{drawn} up");
            assert_eq!(taken(&[drawn], &[pressed], up), [takes], "{pressed}, {up}");
        }
    }
}

/// One press on several keys and one release on several: whichever went down, that
/// release comes as it goes up, ⇧ before or after it, also for a combination it
/// names by its main key alone.
#[test]
fn a_release_on_several_keys_comes_for_each_key_pressed() {
    let pressed = [RETURN, SHIFT_RETURN, "f7"];
    let ups = [
        (RETURN, RETURN),
        (SHIFT_RETURN, SHIFT_RETURN),
        (SHIFT_RETURN, RETURN),
        ("f7", "f7"),
    ];
    let on_any = |mut exit: Exit, keys: &[&str]| {
        exit.set_keys(keys.iter().map(|keys| keys.to_string()));
        exit
    };
    for released in [&pressed[..], &[RETURN, "f7"], &["f7", "cmd+return"]] {
        let start = vec![Step::of(Action::StartRecording)];
        let workflow = workflow_of(vec![
            exit("start", 0, On::Press, Some("f8"), 1, start),
            on_any(exit("down", 1, On::Press, None, 2, vec![]), &pressed),
            on_any(exit("up", 2, On::Release, None, 0, ending()), released),
        ]);
        for (keys, up) in ups {
            let name = format!("{released:?}: {keys} down, {up} up");
            let mut run = Run::of(&workflow);
            run.press("f8");
            run.release("f8");
            assert_eq!(run.press(keys).taken.len(), 1, "{name}");
            let taken = run.release(up).taken;
            assert!(
                taken.len() == 1 && taken[0].starts_with("up"),
                "{name}: {taken:?}"
            );
            assert!(run.evaluator.is_rest(&run.place), "{name}");
        }
    }
}
