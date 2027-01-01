//! The shortcuts registered while the run by the rules decides
//! (`workflow::registration::by_state`), on the app's whole way ([`Desk`]):
//! the app in front loses a key only where it does something, and no key a
//! person presses quickly after another gets lost.

use super::workflow_states::{
    doing, drawn_on_the_page, edited, ending, everywhere, exit, exits, factory, known, letting_go,
    Desk, Factory, REST_, THREE, TWO, WORK,
};
use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::complete::testing::rests;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{stored, Action, Exit, On, REST, TOGGLE};

/// How long after one key the next one goes down.
const GAPS: [u64; 4] = [20, 40, 60, 100];
/// How long a tapped key is down.
const DOWN: u64 = 30;

const TAPPED: &str = "alt+space";

/// The settings with `values` as the defaults.
pub(super) fn with_values(
    settings: AppSettings,
    platform: KeyPlatform,
    change: impl Fn(&mut ProfileValues),
) -> AppSettings {
    let mut settings = AppSettings {
        default_values: None,
        profiles: Vec::new(),
        ..settings
    };
    let mut values = ProfileValues::from_settings(&settings);
    change(&mut values);
    values.workflow = None;
    values.apply_to(&mut settings);
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, platform, None);
    settings
}

fn users_keys(settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    with_values(settings, platform, |values| {
        *values = crate::workflow::tests::users_keys::users_keys();
    })
}

/// The exits at rest that `keys` presses.
fn at_rest(settings: &AppSettings, platform: KeyPlatform, keys: &str) -> Vec<Exit> {
    let of_it = |exit: &Exit| {
        let named = exit.keys.as_deref();
        exit.from == REST
            && exit.on == On::Press
            && named.is_some_and(|named| crate::key_sides::same_press(named, keys))
    };
    exits(settings, platform)
        .into_iter()
        .filter(of_it)
        .collect()
}

fn without(settings: &AppSettings, platform: KeyPlatform, keys: &str) -> Vec<Edit> {
    let there = at_rest(settings, platform, keys).into_iter();
    there
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect()
}

/// A press that ends a recording of a text and leads to rest.
fn an_end(settings: &AppSettings, platform: KeyPlatform) -> Exit {
    let all = exits(settings, platform);
    let ends = |exit: &Exit| {
        let does = |action| exit.steps.iter().any(|step| step.action == action);
        exit.on == On::Press
            && rests(&all, exit.to)
            && does(Action::StopRecording)
            && !does(Action::PostProcessWithInstruction)
    };
    all.iter()
        .find(|exit| ends(exit))
        .cloned()
        .expect("a press ends a recording")
}

/// The user's example: ⌥Space leads to another state and back, and there
/// Space alone starts a dictation and ends it.
fn example(settings: &AppSettings, platform: KeyPlatform) -> AppSettings {
    let end = an_end(settings, platform);
    let mut edits = without(settings, platform, TAPPED);
    edits.extend([
        exit(REST_, On::Press, TAPPED, TWO),
        exit(TWO, On::Press, TAPPED, REST_),
        doing(
            exit(TWO, On::Press, "space", THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, "space", TWO, &end),
    ]);
    edited(settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// ⌥Space starts a dictation that shows, and its next press ends it. The
/// exit stands for the hold shortcut on ⌥Space where there is one, as after a
/// person changed its secret start.
fn visible_start(settings: &AppSettings, platform: KeyPlatform) -> AppSettings {
    let end = an_end(settings, platform);
    let before = at_rest(settings, platform, TAPPED);
    let mut start = doing(
        exit(REST_, On::Press, TAPPED, TWO),
        &[Action::StartRecording],
    );
    if let (Edit::AddExit { like, .. }, Some(before)) = (&mut start, before.first()) {
        *like = Some(before.id.clone());
    }
    let mut edits = vec![start, ending(TWO, TAPPED, REST_, &end)];
    edits.extend(without(settings, platform, TAPPED));
    edited(settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// The settings every sequence is played on, by what they are.
fn bases(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<(String, AppSettings)> {
    let settings = factory(platform, library);
    let held = with_values(settings.clone(), platform, |values| {
        values.hold_keys.push(EndKey {
            id: "hold_alt_space".to_string(),
            shortcut: TAPPED.to_string(),
            ..EndKey::default()
        });
    });
    vec![
        ("the factory's keys".into(), settings.clone()),
        ("the user's keys".into(), users_keys(settings, platform)),
        ("⌥Space holds".into(), held),
    ]
}

/// The three desks: the coordinator decides, or the rules do, first with the
/// shortcuts registered by the lists, then by what the state needs.
fn desks(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> [(&'static str, Desk); 3] {
    let [before, now] = by_rules(settings, platform, library);
    let today = Desk::new(settings, platform, library).by_the_older_way();
    [
        ("the coordinator", today),
        ("the rules, keys by the lists", before),
        ("the rules", now),
    ]
}

fn by_rules(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> [Desk; 2] {
    [true, false].map(|by_lists| {
        let mut desk = Desk::new(settings, platform, library).by_rules();
        desk.may_be_taken_off = by_lists;
        if by_lists {
            let mut app = desk.shared.app();
            app.by_lists = true;
            app.sync();
        }
        desk
    })
}

fn tap(desk: &mut Desk, gap: u64, keys: &str) {
    desk.press_after(gap, keys);
    desk.release_after(DOWN, keys);
}

/// What was carried out, by the name alone, and what reached the app.
fn heard(desk: &mut Desk) -> (Vec<String>, Vec<String>) {
    let first = |what: String| what.split(' ').next().unwrap_or_default().to_string();
    (desk.did().into_iter().map(first).collect(), desk.reached())
}

/// Plays `play` on every system with every library, for each of the `GAPS`,
/// with `made` made of each of the [`bases`]; what went wrong, by who decides.
fn played(
    made: impl Fn(&AppSettings, KeyPlatform) -> AppSettings,
    play: impl Fn(&mut Desk, u64) -> Result<(), String>,
) -> [Vec<String>; 3] {
    let found = std::cell::RefCell::new([Vec::new(), Vec::new(), Vec::new()]);
    everywhere(|platform, library, name| {
        for (base, settings) in bases(platform, library) {
            let settings = made(&settings, platform);
            for gap in GAPS {
                let both = desks(&settings, platform, library).into_iter().enumerate();
                for (at, (who, mut desk)) in both {
                    if let Err(wrong) = play(&mut desk, gap) {
                        let line = format!("{who}, {name}, {base}, {gap} ms: {wrong}");
                        println!("{line}");
                        found.borrow_mut()[at].push(line);
                    }
                }
            }
        }
    });
    let found = found.into_inner();
    let wrong = found.each_ref().map(Vec::len);
    println!("wrong with the coordinator, the rules by the lists, the rules: {wrong:?}");
    found
}

/// Whether `keys` typed at rest arrive in the app in front, and only there.
fn types_at_rest(desk: &mut Desk, gap: u64, keys: &str) -> Result<(), String> {
    tap(desk, gap, keys);
    desk.until(desk.now + 400);
    let (did, app) = heard(desk);
    // Held back, the key's recording is secret and gone with its tap.
    let secret = ["start_secret", "discard_recording"];
    let shows = did.iter().any(|did| !secret.contains(&did.as_str()));
    match shows || app != [keys] || desk.records() {
        true => Err(format!("{keys} at rest: did {did:?}, the app got {app:?}")),
        false => Ok(()),
    }
}

/// Taps `keys`, which do exactly `does` at once, and nothing reaches the app.
fn does(desk: &mut Desk, gap: u64, keys: &str, does: &[&str]) -> Result<(), String> {
    desk.press_after(gap, keys);
    let at_once = heard(desk);
    let shows = desk.phase().records_shown();
    desk.release_after(DOWN, keys);
    let later = heard(desk);
    let fine = at_once.0 == does && at_once.1.is_empty() && later == Default::default();
    match fine && shows == does.contains(&"start_recording") {
        true => Ok(()),
        false => Err(format!(
            "{keys} is to do {does:?}: did {at_once:?} and once up {later:?}, shows: {shows}"
        )),
    }
}

/// The user's example, key by key, twice.
#[test]
fn the_user_s_example_loses_no_key_and_types_none() {
    let [_, _, rules] = played(example, |desk, gap| {
        types_at_rest(desk, 100, "space")?;
        for _ in 0..2 {
            does(desk, gap, TAPPED, &[])?;
            does(desk, gap, "space", &["start_recording"])?;
            does(desk, gap, "space", &["stop_recording"])?;
            does(desk, gap, TAPPED, &[])?;
            desk.until(desk.now + 100);
        }
        types_at_rest(desk, 100, "space")
    });
    assert_eq!(rules, Vec::<String>::new());
}

/// ⌥Space as a start that shows, and as its end.
#[test]
fn a_start_that_shows_begins_at_once_and_types_nothing() {
    let [_, _, rules] = played(visible_start, |desk, gap| {
        for _ in 0..2 {
            does(desk, gap, TAPPED, &["start_recording"])?;
            does(desk, gap, TAPPED, &["stop_recording"])?;
        }
        desk.until(desk.now + 100);
        types_at_rest(desk, 100, "space")
    });
    assert_eq!(rules, Vec::<String>::new());
}

// ---- Fast hands --------------------------------------------------------------

const FAST: [u64; 8] = [0, 5, 20, 40, 49, 51, 60, 100];

/// What two keys can do, each down once: whether it is the second's turn, and
/// whether it goes down.
const TWO_KEYS: [[(bool, bool); 4]; 6] = [
    [(false, true), (true, true), (true, false), (false, false)],
    [(false, true), (true, true), (false, false), (true, false)],
    [(false, true), (false, false), (true, true), (true, false)],
    [(true, true), (false, true), (true, false), (false, false)],
    [(true, true), (false, true), (false, false), (true, false)],
    [(true, true), (true, false), (false, true), (false, false)],
];

/// What comes while the last release may still wait.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Then {
    Nothing,
    Escape,
    Cross,
}

/// `settings`, where Linux's second key, on the same main key as the first
/// out of the box, is one of its own.
fn two_main_keys(settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    if platform != KeyPlatform::Linux {
        return settings;
    }
    with_values(settings, platform, |values| {
        let ends = [
            &mut values.hold_keys,
            &mut values.end_keys,
            &mut values.instruction_keys,
        ];
        let ends = ends.into_iter().flatten().map(|key| &mut key.shortcut);
        let starts = values.start_keys.iter_mut().map(|key| &mut key.shortcut);
        for keys in ends.chain(starts) {
            if keys == "ctrl+alt+shift+space" {
                *keys = "ctrl+alt+f7".to_string();
            }
        }
    })
}

/// The first key of rest that starts a dictation, and the one that goes on
/// from there to the instruction, on another main key.
fn start_and_cut(settings: &AppSettings, platform: KeyPlatform) -> Option<[String; 2]> {
    let start = known(settings, platform).key;
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    let mut exits = exits(settings, platform).into_iter();
    let cut = exits.find_map(|exit| {
        let cuts = |step: &crate::workflow::Step| step.action == Action::StartInstruction;
        let keys = exit
            .keys
            .filter(|_| exit.on == On::Press && exit.from != REST)?;
        (exit.steps.iter().any(cuts) && main(&keys) != main(&start)).then_some(keys)
    })?;
    Some([start, cut])
}

/// Two keys, in every order and as fast as hands get, come to the same as
/// today; the microphone is never left open where today it isn't.
///
/// But for one on Linux: the key that began the dictation goes up first and
/// the instruction key right after it, both held. There the instruction key
/// comes as a shortcut of rest, so today the first release counts first and
/// the microphone stays open; by the rules the dictation ends with its text,
/// as it does today on macOS and Windows.
fn two_fast_keys(gaps: &[u64]) {
    let (mut played, mut better, mut wrong) = (0, 0, Vec::new());
    let desks = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let settings = two_main_keys(factory(platform, library), platform);
        let keys = start_and_cut(&settings, platform).expect("two keys");
        let [_, new] = by_rules(&settings, platform, library);
        let mut old = Desk::new(&settings, platform, library).by_the_older_way();
        old.may_be_taken_off = true;
        let is_linux = platform == KeyPlatform::Linux;
        desks
            .borrow_mut()
            .push((name.to_string(), is_linux, keys, old, new));
    });
    for (name, is_linux, keys, old, new) in desks.into_inner() {
        for order in TWO_KEYS {
            for held in [40, 400] {
                let between = |then| {
                    let each = gaps
                        .iter()
                        .filter(move |g| then == Then::Nothing || **g == 5);
                    each.map(move |g| (*g, then))
                };
                let thens = [Then::Nothing, Then::Escape, Then::Cross];
                for (g, then) in thens.into_iter().flat_map(between) {
                    for h in gaps {
                        let gaps = [100, held, g, *h];
                        let run = |desk: &Desk| two_keys(desk.clone(), &keys, order, gaps, then);
                        let (is, was) = (run(&new), run(&old));
                        played += 1;
                        if is == was {
                            continue;
                        }
                        let ends = is.0.iter().any(|did| did == "stop_recording") && !is.1;
                        let last_the_cut = order[3] == (true, false);
                        if is_linux && last_the_cut && held == 400 && *h < 50 && ends {
                            better += 1;
                            continue;
                        }
                        let told = format!("{name}, {order:?}, {gaps:?}, {then:?}");
                        wrong.push(format!("{told}: today {was:?}, by the rules {is:?}"));
                    }
                }
            }
        }
    }
    println!("{played} sequences of two fast keys, {better} end where today none does");
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn two_fast_keys_do_what_they_do_today() {
    two_fast_keys(&[0, 5, 40, 60]);
}

/// The same with every gap: `cargo test … -- --ignored two_fast_keys`.
#[test]
#[ignore = "takes minutes"]
fn two_fast_keys_do_what_they_do_today_with_every_gap() {
    two_fast_keys(&FAST);
}

/// What `keys` in `order` do, and whether something records once all is over.
fn two_keys(
    mut desk: Desk,
    keys: &[String; 2],
    order: [(bool, bool); 4],
    gaps: [u64; 4],
    then: Then,
) -> (Vec<String>, bool) {
    for ((second, goes_down), gap) in order.into_iter().zip(gaps) {
        let key = &keys[usize::from(second)];
        match goes_down {
            true => desk.press_after(gap, key),
            false => desk.release_after(gap, key),
        }
    }
    desk.until(desk.now + 5);
    match then {
        Then::Nothing => {}
        Then::Escape => desk.escape(),
        Then::Cross => desk.command(Command::Cancel),
    }
    desk.until(desk.now + 5_000);
    (heard(&mut desk).0, desk.records())
}

// ---- What a state needs and nothing else -------------------------------------

/// [`edited`], on the factory's settings of a system with a library.
fn factory_with(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    edits: impl Fn(&Factory) -> Vec<Edit>,
) -> AppSettings {
    let settings = factory(platform, library);
    let edits = edits(&known(&settings, platform));
    edited(&settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// Every system with every library: `check` at a desk where the rules decide
/// on the settings `made` makes; what went wrong.
fn on_each(
    made: impl Fn(KeyPlatform, KeyboardImplementation) -> AppSettings,
    check: impl Fn(&mut Desk, KeyPlatform, KeyboardImplementation) -> Result<(), String>,
) -> Vec<String> {
    let found = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let [mut before, mut now] = by_rules(&made(platform, library), platform, library);
        if let Err(wrong) = check(&mut before, platform, library) {
            println!("{name}, keys by the lists: {wrong}");
        }
        if let Err(wrong) = check(&mut now, platform, library) {
            found.borrow_mut().push(format!("{name}: {wrong}"));
        }
    });
    found.into_inner()
}

fn is(
    what: &str,
    is: (Vec<String>, Vec<String>),
    did: &[&str],
    app: &[&str],
) -> Result<(), String> {
    match is.0 == did && is.1 == app {
        true => Ok(()),
        false => Err(format!("{what}: did {:?}, the app got {:?}", is.0, is.1)),
    }
}

/// Only ⇥ is drawn: in a recording ⌥F8 began, which holds none, ⌥⇥ is the
/// app's in front; ⌃⇥ is ⇥ with the modifier of ⌃Space, which holds one.
#[test]
fn a_combination_nothing_is_drawn_for_reaches_the_app_in_front() {
    let made = |platform, library| {
        factory_with(platform, library, |known| {
            let start = exit(REST_, On::Press, "alt+f8", Target::Circle(known.free));
            vec![doing(start, &[Action::StartRecording])]
        })
    };
    let wrong = on_each(made, |desk, platform, _| {
        desk.tap("alt+f8");
        is("⌥F8", heard(desk), &["start_recording"], &[])?;
        desk.tap("alt+tab");
        is("⌥⇥", heard(desk), &[], &["alt+tab"])?;
        desk.tap("ctrl+tab");
        match platform {
            // Nothing is registered there for a recording only.
            KeyPlatform::Linux => is("⌃⇥", heard(desk), &[], &["ctrl+tab"]),
            _ => is("⌃⇥", heard(desk), &["start_instruction"], &[]),
        }
    });
    assert_eq!(wrong, Vec::<String>::new());
}

/// ⌃⌥F2 starts, ⌃⌥⇧F2 ends: tapped once more, the end key is the app's in
/// front, though ⇧ may still count as down from before.
#[test]
fn an_end_key_tapped_twice_starts_nothing() {
    let made = |platform, library| {
        factory_with(platform, library, |known| {
            let (start, end) = ("ctrl+alt+f2", "ctrl+alt+shift+f2");
            vec![
                // With a named state Linux registers the end key too.
                exit(REST_, On::Press, "ctrl+f9", TWO),
                exit(TWO, On::Press, "ctrl+f9", REST_),
                doing(
                    exit(REST_, On::Press, start, THREE),
                    &[Action::StartRecording],
                ),
                ending(THREE, end, REST_, &known.end),
            ]
        })
    };
    let wrong = on_each(made, |desk, _, _| {
        desk.tap("ctrl+alt+f2");
        is("the start", heard(desk), &["start_recording"], &[])?;
        desk.tap("ctrl+alt+shift+f2");
        is("the end", heard(desk), &["stop_recording"], &[])?;
        desk.tap("ctrl+alt+shift+f2");
        is("once more", heard(desk), &[], &["ctrl+alt+shift+f2"])
    });
    assert_eq!(wrong, Vec::<String>::new());
}

/// ⇧Space held, then ⇧↩, which ends the recording.
#[test]
fn a_key_that_ends_beside_a_held_one_is_heard() {
    let made = |platform, library| users_keys(factory(platform, library), platform);
    let wrong = on_each(made, |desk, platform, library| {
        desk.press("shift+space");
        if (platform, library) != (KeyPlatform::Macos, KeyboardImplementation::HandyKeys) {
            // A key that types isn't taken where a tap can't be handed back.
            return is("⇧Space", heard(desk), &[], &["shift+space"]);
        }
        desk.until(desk.now + 400);
        let shown = ["start_secret", "reveal_recording"];
        is("⇧Space held", heard(desk), &shown, &[])?;
        desk.press("shift+return");
        is("⇧↩", heard(desk), &["stop_recording"], &[])?;
        desk.release("shift+return");
        desk.release("shift+space");
        is("both up", heard(desk), &[], &[])
    });
    assert_eq!(wrong, Vec::<String>::new());
}

/// A dictation is over, and the key that ended it, a hold shortcut, is still
/// down: a key that starts, another hold shortcut and a command from
/// outside do what they do at rest, though the workflow is only waiting for
/// the release. So it is today.
#[test]
fn what_starts_does_so_while_the_key_that_ended_is_down() {
    use crate::start_keys::StartKey;
    // Only where handy-keys can hand a key back may one start by itself.
    let hands_back = |platform, library| {
        (platform, library) == (KeyPlatform::Macos, KeyboardImplementation::HandyKeys)
    };
    let key = |id: &str, shortcut: String| EndKey {
        id: id.to_string(),
        shortcut,
        ..EndKey::default()
    };
    let found = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let hands_back = hands_back(platform, library);
        let [starts, holds, other] = ["f1", "f2", "f3"].map(|key| match hands_back {
            true => key.to_string(),
            false => format!("ctrl+alt+{key}"),
        });
        let settings = with_values(factory(platform, library), platform, |values| {
            values.start_keys = vec![StartKey {
                id: "starts".to_string(),
                shortcut: starts.clone(),
            }];
            values.hold_keys = vec![key("holds", holds.clone()), key("other", other.clone())];
            values.end_keys = vec![key("ends", holds.clone())];
            values.instruction_keys.clear();
        });
        // How long the key that ended is down before the next one.
        for (next, gap) in [&starts, &other, TOGGLE]
            .into_iter()
            .flat_map(|next: &str| [60, 200, 2_000].map(|gap| (next, gap)))
        {
            for (who, mut desk) in desks(&settings, platform, library) {
                let mut plays = || {
                    desk.tap(&starts);
                    is("the start", heard(&mut desk), &["start_recording"], &[])?;
                    desk.press_after(400, &holds);
                    desk.until(desk.now + gap);
                    is(
                        "the end, still down",
                        heard(&mut desk),
                        &["stop_recording"],
                        &[],
                    )?;
                    if next == TOGGLE {
                        desk.commanded(TOGGLE);
                    } else {
                        desk.press_after(0, next);
                    }
                    let begins = match hands_back && next == other {
                        true => "start_secret",
                        false => "start_recording",
                    };
                    is("the next", heard(&mut desk), &[begins], &[])?;
                    desk.release_after(400, &holds);
                    desk.until(desk.now + 100);
                    let shows: &[&str] = match begins {
                        "start_secret" => &["reveal_recording"],
                        _ => &[],
                    };
                    is("the first end up", heard(&mut desk), shows, &[])?;
                    match desk.records() {
                        true => Ok(()),
                        false => Err("nothing is recorded".to_string()),
                    }
                };
                if let Err(wrong) = plays() {
                    let line = format!("{who}, {name}, {next} after {gap} ms: {wrong}");
                    println!("{line}");
                    if who != "the rules, keys by the lists" {
                        found.borrow_mut().push(line);
                    }
                }
            }
        }
    });
    assert_eq!(found.into_inner(), Vec::<String>::new());
}

/// The workflow of the lists with a start, two hold shortcuts, their keys with Shift
/// as ends, and an instruction key.
pub(super) fn many_keys(settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    use crate::start_keys::StartKey;
    let key = |id: &str, shortcut: &str| EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        ..EndKey::default()
    };
    with_values(settings, platform, |values| {
        values.start_keys = vec![StartKey {
            id: "starts".to_string(),
            shortcut: "ctrl+f1".to_string(),
        }];
        values.hold_keys = vec![key("hold_1", "f1"), key("hold_2", "f2")];
        values.end_keys = vec![key("end_1", "shift+f1"), key("end_2", "shift+f2")];
        values.instruction_keys = vec![key("instruction", "f3")];
    })
}

/// A dictation is over, and the key that ended it, a hold shortcut with a
/// modifier more, is pressed again: whatever became of that modifier, no
/// dictation begins by itself, and the app in front gets the key, as today.
#[test]
fn an_end_key_pressed_again_starts_nothing() {
    type Way = (&'static str, fn(&mut Desk));
    const WAYS: [Way; 6] = [
        ("at once", |_| {}),
        ("a second later", |desk| desk.until(desk.now + 1_000)),
        ("worked through", |desk| {
            desk.until(desk.now + 100);
            desk.finish();
        }),
        ("after another dictation was cancelled", |desk| {
            desk.finish();
            desk.tap("ctrl+f1");
            desk.until(desk.now + 100);
            desk.command(Command::Cancel);
        }),
        ("another key between", |desk| desk.tap("x")),
        ("with Shift let go of between", |desk| {
            desk.press("shift+x");
            desk.release("shift+x");
        }),
    ];
    let found = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let settings = many_keys(factory(platform, library), platform);
        for end in ["shift+f2", "shift+f1"] {
            for (what, way) in WAYS {
                let mut did = Vec::new();
                for (_, mut desk) in desks(&settings, platform, library) {
                    desk.busy = true;
                    desk.tap("ctrl+f1");
                    desk.until(desk.now + 100);
                    desk.tap(end);
                    way(&mut desk);
                    heard(&mut desk);
                    desk.tap(end);
                    desk.until(desk.now + 400);
                    desk.finish();
                    did.push(heard(&mut desk));
                }
                if did[0] != did[2] {
                    let line = format!("{name}, {end}, {what}: {:?}, today {:?}", did[2], did[0]);
                    println!("{line}");
                    found.borrow_mut().push(line);
                }
            }
        }
    });
    assert_eq!(found.into_inner(), Vec::<String>::new());
}

/// The same with another app in front, or another profile chosen, since the
/// dictation began or since its end, and back again: its workflow is the same
/// one or the factory's.
#[test]
fn an_end_key_pressed_again_in_another_profile_starts_nothing() {
    const OTHER: &str = "other";
    /// The profile in front when the end key is pressed, when it is pressed
    /// again, and before that.
    const FRONTS: [(Option<&str>, &[Option<&str>]); 6] = [
        (None, &[Some(WORK)]),
        (None, &[Some(OTHER)]),
        (None, &[Some(OTHER), None]),
        (Some(WORK), &[]),
        (Some(OTHER), &[]),
        (Some(OTHER), &[None]),
    ];
    type Made = fn(AppSettings, KeyPlatform) -> AppSettings;
    let bases: [(&str, Made); 2] = [("ctrl+f1", many_keys), ("ctrl+space", users_keys)];
    let found = std::cell::RefCell::new(Vec::new());
    let played = std::cell::Cell::new(0);
    everywhere(|platform, library, name| {
        for (starts, base) in bases {
            let factory = factory(platform, library);
            let factorys = ProfileValues::from_settings(&factory);
            let mut settings = base(factory, platform);
            let mine = ProfileValues::from_settings(&settings);
            for (id, values) in [(WORK, &mine), (OTHER, &factorys)] {
                let change = |of: &mut ProfileValues| *of = values.clone();
                let profile = crate::profiles::profile_for_test(&settings, id, id, change);
                settings.profiles.push(profile);
            }
            stored::settle(&mut settings, platform, None);
            for end in mine.end_keys.iter().map(|key| key.shortcut.as_str()) {
                for ((during, after), worked) in FRONTS
                    .into_iter()
                    .flat_map(|front| [(front, false), (front, true)])
                {
                    let mut did = Vec::new();
                    for (_, mut desk) in desks(&settings, platform, library) {
                        desk.busy = true;
                        desk.tap(starts);
                        desk.until(desk.now + 100);
                        if during.is_some() {
                            desk.profile(during);
                        }
                        desk.tap(end);
                        for front in after {
                            desk.until(desk.now + 100);
                            desk.profile(*front);
                        }
                        if worked {
                            desk.until(desk.now + 100);
                            if matches!(desk.phase(), DictationPhase::Processing { .. }) {
                                desk.finish();
                            }
                        }
                        let before = heard(&mut desk).0;
                        desk.tap(end);
                        desk.until(desk.now + 400);
                        desk.finish();
                        desk.until(desk.now + 400);
                        did.push((before, heard(&mut desk).0));
                    }
                    played.set(played.get() + 1);
                    if did[0] != did[2] {
                        let line = format!(
                            "{name}, {starts}, {end}, {during:?}, {after:?}, {worked}: {:?}, today {:?}",
                            did[2], did[0]
                        );
                        println!("{line}");
                        found.borrow_mut().push(line);
                    }
                }
            }
        }
    });
    println!("{} sequences", played.get());
    assert_eq!(found.into_inner(), Vec::<String>::new());
}

/// The same in a named state, whose dictation ⌃⌥F8 begins and ⌃⌥⇧F8 ends: once
/// that is up, its Shift belongs to no combination any more.
#[test]
fn an_end_key_pressed_again_in_another_state_starts_nothing() {
    let (starts, ends) = ("ctrl+alt+f8", "ctrl+alt+shift+f8");
    let made = |platform, library| {
        factory_with(platform, library, |known| {
            vec![
                exit(REST_, On::Press, "ctrl+alt+f9", TWO),
                exit(TWO, On::Press, "ctrl+alt+f9", REST_),
                doing(
                    exit(TWO, On::Press, starts, THREE),
                    &[Action::StartRecording],
                ),
                ending(THREE, ends, TWO, &known.end),
            ]
        })
    };
    let found = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let settings = made(platform, library);
        for gap in [40, 400] {
            let mut did = Vec::new();
            for (_, mut desk) in desks(&settings, platform, library) {
                desk.tap("ctrl+alt+f9");
                desk.tap(starts);
                desk.until(desk.now + 100);
                desk.tap(ends);
                desk.until(desk.now + gap);
                desk.tap(ends);
                desk.until(desk.now + 400);
                did.push(heard(&mut desk));
            }
            if did[0] != did[2] {
                let line = format!("{name}, {gap} ms: {:?}, today {:?}", did[2], did[0]);
                found.borrow_mut().push(line);
            }
        }
    });
    assert_eq!(found.into_inner(), Vec::<String>::new());
}

/// A key drawn as doing nothing never reaches the app in front, in a recording
/// as little as at rest: a ⇥ would lead on to its next field, and the text
/// would go into that one. One that isn't drawn in the state goes there, also
/// where another state has it. On Linux a recording registers no key of its
/// own, and the picture says so.
#[test]
fn a_key_drawn_as_doing_nothing_is_taken_and_one_not_drawn_reaches_the_app() {
    const KEY: &str = "ctrl+alt+f7";
    const BOTH: &str = "ctrl+alt+f6";
    const AT_REST: &str = "ctrl+alt+f5";
    let made = |platform, library| {
        factory_with(platform, library, |known| {
            let free = Target::Circle(known.free);
            vec![
                exit(REST_, On::Press, AT_REST, REST_),
                exit(free, On::Press, KEY, free),
                exit(free, On::Press, BOTH, free),
                exit(REST_, On::Press, "ctrl+alt+f9", TWO),
                exit(TWO, On::Press, "ctrl+alt+f9", REST_),
                exit(TWO, On::Press, BOTH, TWO),
            ]
        })
    };
    type Way = (&'static str, bool, bool, &'static str, bool);
    // Whether a recording runs, whether its instruction, or else state two.
    let ways: [Way; 8] = [
        ("at rest", false, false, AT_REST, false),
        ("at rest, another state's", false, false, KEY, true),
        ("in a recording", true, false, KEY, false),
        ("in a recording and another state", true, false, BOTH, false),
        ("in a recording, rest's", true, false, AT_REST, true),
        ("in the instruction", true, true, "", false),
        ("in another state", false, true, BOTH, false),
        ("in another state, a recording's", false, true, KEY, true),
    ];
    for (what, records, further, key, reaches) in ways {
        let wrong = on_each(made, |desk, platform, library| {
            let cuts = match platform {
                KeyPlatform::Linux => "ctrl+alt+shift+space",
                _ => "tab",
            };
            let key = if key.is_empty() { cuts } else { key };
            if records {
                desk.tap(&known(&factory(platform, library), platform).key);
            }
            if further {
                desk.tap(if records { cuts } else { "ctrl+alt+f9" });
            }
            heard(desk);
            desk.tap(key);
            let unheard = platform == KeyPlatform::Linux && records && key == KEY;
            let app: &[&str] = if reaches || unheard { &[key] } else { &[] };
            is(key, heard(desk), &[], app)
        });
        assert_eq!(wrong, Vec::<String>::new(), "{what}");
    }
}

/// A key whose press in a recording only leads on, and whose release or hold
/// time ends it.
#[test]
fn a_key_that_only_leads_on_is_heard_for_what_follows() {
    for on in [On::Release, On::Time] {
        let made = |platform, library| {
            factory_with(platform, library, |known| {
                let mut end = ending(TWO, "ctrl+alt+f7", REST_, &known.end);
                if let Edit::AddExit { on: at, .. } = &mut end {
                    *at = on.clone();
                }
                let free = Target::Circle(known.free);
                let mut edits = vec![exit(free, On::Press, "ctrl+alt+f7", TWO), end];
                if on == On::Time {
                    edits.push(exit(TWO, On::Release, "ctrl+alt+f7", free));
                }
                edits
            })
        };
        let wrong = on_each(made, |desk, platform, library| {
            let start = known(&factory(platform, library), platform).key;
            desk.tap(&start);
            is("the start", heard(desk), &["start_recording"], &[])?;
            desk.press("ctrl+alt+f7");
            // On Linux a recording registers no key of its own.
            if platform == KeyPlatform::Linux {
                return is("⌃⌥F7", heard(desk), &[], &["ctrl+alt+f7"]);
            }
            is("⌃⌥F7", heard(desk), &[], &[])?;
            desk.until(desk.now + 400);
            desk.release("ctrl+alt+f7");
            is("⌃⌥F7 up", heard(desk), &["stop_recording"], &[])
        });
        assert_eq!(wrong, Vec::<String>::new(), "{on:?}");
    }
}

/// A secret start in a named state: held back where the library can, else it
/// shows at once. While the key that led there, ⌃ and all, is down, ⌃ with the
/// key is another combination, and the app's in front.
#[test]
fn a_secret_start_in_another_state_is_heard() {
    const KEY: &str = "alt+f8";
    let made = |platform, library| {
        factory_with(platform, library, |known| {
            let mut dropped = doing(
                exit(THREE, On::Release, KEY, TWO),
                &[Action::DiscardRecording, Action::PassKey],
            );
            if let Edit::AddExit { steps, .. } = &mut dropped {
                steps[1].key = Some(KEY.to_string());
            }
            let shown = Target::New(3);
            vec![
                exit(REST_, On::Press, "ctrl+f9", TWO),
                exit(TWO, On::Press, "ctrl+f9", REST_),
                doing(exit(TWO, On::Press, KEY, THREE), &[Action::StartSecret]),
                dropped,
                doing(
                    exit(THREE, On::Time, KEY, shown),
                    &[Action::RevealRecording],
                ),
                letting_go(shown, KEY, TWO, &known.end),
            ]
        })
    };
    let wrong = on_each(made, |desk, platform, library| {
        desk.press("ctrl+f9");
        desk.tap("ctrl+alt+f8");
        is("⌃⌥F8", heard(desk), &[], &["ctrl+alt+f8"])?;
        desk.release("ctrl+f9");
        let held_back =
            (platform, library) == (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
        let (start, tapped, held): (_, &[&str], &[&str]) = match held_back {
            true => ("start_secret", &[KEY], &["reveal_recording"]),
            false => ("start_recording", &[], &[]),
        };
        desk.press(KEY);
        is("the press", heard(desk), &[start], &[])?;
        desk.release(KEY);
        is("the tap", heard(desk), &["discard_recording"], tapped)?;
        desk.press(KEY);
        is("the next press", heard(desk), &[start], &[])?;
        desk.until(desk.now + 400);
        is("the hold", heard(desk), held, &[])?;
        desk.release(KEY);
        is("the end", heard(desk), &["stop_recording"], &[])
    });
    assert_eq!(wrong, Vec::<String>::new());
}

/// Every key that is down stays registered, and as it was, on every way the
/// keys can go; a key registered that nothing is down for does something.
#[test]
fn every_key_that_is_down_reports_its_release() {
    everywhere(|platform, library, name| {
        for (base, settings) in bases(platform, library) {
            for (what, settings) in [
                ("as it is", settings.clone()),
                ("the example", example(&settings, platform)),
                ("a visible start", visible_start(&settings, platform)),
            ] {
                let [_, _, (_, desk)] = desks(&settings, platform, library);
                let mut keys: Vec<String> = Vec::new();
                for exit in exits(&settings, platform) {
                    let named = exit.keys.filter(|_| exit.on == On::Press);
                    keys.extend(named.filter(|keys| keys != crate::workflow::OTHER_KEY));
                }
                keys.sort();
                keys.dedup();
                let told = format!("{name}, {base}, {what}");
                every_way(&desk, &keys, 3, &mut Vec::new(), &told);
            }
        }
    });
}

fn every_way(desk: &Desk, keys: &[String], more: usize, down: &mut Vec<String>, told: &str) {
    assert!(
        desk.hears_every_release(),
        "{told}, {down:?} down: {:?}",
        desk.keys()
    );
    if more == 0 {
        return;
    }
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    if down.len() < 2 {
        for key in keys {
            if down.iter().any(|down| main(down) == main(key)) {
                continue;
            }
            let mut desk = desk.clone();
            desk.press(key);
            down.push(key.clone());
            every_way(&desk, keys, more - 1, down, told);
            desk.until(desk.now + 400);
            every_way(&desk, keys, more - 1, down, told);
            down.pop();
        }
    }
    for at in 0..down.len() {
        let mut desk = desk.clone();
        let key = down.remove(at);
        desk.release(&key);
        every_way(&desk, keys, more - 1, down, told);
        down.insert(at, key);
    }
}

// ---- While another app holds the keys ----------------------------------------

/// macOS Secure Input: the fallback registers the state's keys through the
/// system, none held back, and in a recording a start shortcut of rest too,
/// its way out where no end key gets through (`key_lock`).
#[test]
fn the_fallback_registers_the_state_s_keys_and_the_way_out() {
    use crate::key_lock::Does;
    let platform = KeyPlatform::Macos;
    let settings = factory(platform, KeyboardImplementation::HandyKeys);
    let settings = with_values(settings, platform, |values| {
        let first = &mut values.start_keys[0].shortcut;
        *first = "ctrl+space".to_string();
    });
    // T starts and ends in another state; there ⌃Space does nothing.
    let end = an_end(&settings, platform);
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f9", TWO),
        exit(TWO, On::Press, "ctrl+f9", REST_),
        doing(
            exit(TWO, On::Press, "ctrl+t", THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, "ctrl+t", TWO, &end),
    ];
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    let mut desk = Desk::locked(&settings).by_rules();
    desk.tap("ctrl+f9");
    assert_eq!(desk.keys(), ["ctrl+f9", "ctrl+t"]);
    desk.tap("ctrl+t");
    assert!(desk.records());
    let keys = desk.keys();
    let has = |keys: &[String], key: &str| keys.iter().any(|one| one == key);
    assert!(has(&keys, "ctrl+t") && has(&keys, "ctrl+space"), "{keys:?}");
    assert!(!has(&keys, "ctrl+f9"), "it does nothing there: {keys:?}");
    // What a lock is told by: only the key that ends this recording.
    let app = desk.shared.app();
    let does = Does::by_state(
        &app.registered,
        app.standing.keys().expect("the rules say it"),
    );
    let start = crate::start_keys::start_binding_id(&settings.start_keys[0].id);
    let of = |keys: &str| {
        let mut bindings = app.registered.values();
        let found = bindings.find(|one| one.current_binding == keys);
        vec![found.expect("registered").id.clone()]
    };
    let way_out = |stopped: &[String]| crate::key_lock::way_out(stopped, &does, &start);
    assert!(way_out(&of("ctrl+t")));
    assert!(!way_out(&of("ctrl+space")));
    drop(app);
    desk.tap("ctrl+t");
    assert!(!desk.records());
}

// ---- A key whose release nobody reports --------------------------------------

/// Which keys the system says are down.
struct Reads(Vec<crate::key_combo::Key>);

impl crate::main_key::KeyState for Reads {
    fn down(&self, key: crate::key_combo::Key) -> Option<bool> {
        Some(self.0.contains(&key))
    }
}

/// ⌃F8 went down, its shortcut was taken off and registered anew: nobody
/// reports its release any more. Where the system can be read (macOS) the key
/// is down until it reads as up; elsewhere it counts as up at once, and the
/// next press is one.
#[test]
fn a_key_down_as_it_is_registered_anew_is_read_or_pressed_again() {
    use crate::key_combo::{Hotkey, Key};
    use crate::key_reports::{
        Down, KeyEvent, KeyOn, KeyReports, LostRelease, Repeat, Report, What,
    };
    use crate::main_key::KeyState;
    const KEY: &str = "ctrl+f8";
    let report = |reports: &mut KeyReports, at_ms, what| {
        let keys = KEY.to_string();
        reports.report(Report {
            keys,
            at_ms,
            what,
            own: false,
        });
        let mut events = Vec::new();
        while let Some(KeyEvent { on, .. }) = reports.next(at_ms + 60, |_| None) {
            events.push(on);
        }
        events
    };
    // What whoever registers does for each key to read.
    let look = |reports: &mut KeyReports, at_ms, system: Option<&dyn KeyState>| {
        let main = |keys: &str| keys.parse::<Hotkey>().ok()?.key;
        let up = |keys: &&str| {
            let read = system.zip(main(keys));
            read.and_then(|(system, key)| system.down(key)) != Some(true)
        };
        let gone: Vec<String> = reports
            .to_read()
            .into_iter()
            .filter(up)
            .map(str::to_string)
            .collect();
        gone.iter()
            .flat_map(|_| report(reports, at_ms, What::Up))
            .collect::<Vec<_>>()
    };
    let press = What::Down(Down {
        repeat: Repeat::Unknown,
        held_back: false,
        hold_reported: false,
    });
    let (is_down, is_up) = (Reads(vec![Key::F8]), Reads(Vec::new()));

    let mut mac = KeyReports::new(LostRelease::ReleaseFirst);
    assert_eq!(report(&mut mac, 0, press), [KeyOn::Press]);
    assert_eq!(report(&mut mac, 100, What::Unheard), []);
    assert_eq!(look(&mut mac, 200, Some(&is_down)), []);
    assert_eq!(report(&mut mac, 300, press), [], "a repeat of the key held");
    assert_eq!(look(&mut mac, 400, Some(&is_up)), [KeyOn::Release]);
    assert_eq!(report(&mut mac, 600, press), [KeyOn::Press]);

    let mut elsewhere = KeyReports::new(LostRelease::ReleaseFirst);
    assert_eq!(report(&mut elsewhere, 0, press), [KeyOn::Press]);
    assert_eq!(report(&mut elsewhere, 100, What::Unheard), []);
    assert_eq!(look(&mut elsewhere, 200, None), [KeyOn::Release]);
    assert_eq!(report(&mut elsewhere, 400, press), [KeyOn::Press]);
}

// ---- Another profile in front ------------------------------------------------

/// The application in front changes to one of another profile during a
/// recording: from then on its keys are registered, though the run takes its
/// workflow up only with the next one; the key that is down stays until it is
/// up.
#[test]
fn another_profile_in_front_registers_its_keys_at_once() {
    let made = |platform, library| {
        let settings = factory(platform, library);
        let values = ProfileValues::from_settings(&settings);
        let mut settings = users_keys(settings, platform);
        let other = |of: &mut ProfileValues| *of = values.clone();
        let work = crate::profiles::profile_for_test(&settings, WORK, "Work", other);
        settings.profiles.push(work);
        stored::settle(&mut settings, platform, None);
        settings
    };
    let wrong = on_each(made, |desk, platform, library| {
        desk.press("ctrl+space");
        is("⌃Space", heard(desk), &["start_recording"], &[])?;
        desk.profile(Some(WORK));
        if !desk.keys().iter().any(|keys| keys == "ctrl+space") {
            return Err(format!("⌃Space is down: {:?}", desk.keys()));
        }
        if platform == KeyPlatform::Linux {
            // ⌃Space means nothing in the other profile there, so the one it
            // was pressed in keeps its keys while it is down
            // (`app_profiles::HeldKey`).
            let today = Desk::new(&made(platform, library), platform, library);
            let mut today = today.by_the_older_way();
            today.press("ctrl+space");
            today.profile(Some(WORK));
            heard(&mut today);
            today.tap("ctrl+return");
            desk.tap("ctrl+return");
            let (today, now) = (heard(&mut today), heard(desk));
            return match today == now {
                true => Ok(()),
                false => Err(format!("⌃↩: {now:?}, today {today:?}")),
            };
        }
        desk.tap("ctrl+return");
        is(
            "⌃↩ of the profile before",
            heard(desk),
            &[],
            &["ctrl+return"],
        )?;
        desk.press("tab");
        is("⇥ of both", heard(desk), &["start_instruction"], &[])
    });
    assert_eq!(wrong, Vec::<String>::new());
}

/// The one key of `values`: a press starts and the next one ends, or it holds
/// the recording and starts it secretly where the system can.
fn one_key(values: &mut ProfileValues, keys: &str, holds: bool) {
    let key = EndKey {
        shortcut: keys.to_string(),
        ..values.end_keys[0].clone()
    };
    values.start_keys.truncate(usize::from(!holds));
    for start in &mut values.start_keys {
        start.shortcut = keys.to_string();
    }
    values.instruction_keys.clear();
    values.hold_keys.clear();
    if holds {
        values.hold_keys = vec![key.clone()];
    }
    values.end_keys = vec![key];
}

/// The defaults with [`one_key`] on `this`, and another profile with it on
/// `other`.
fn one_key_each(
    [this, other]: [&str; 2],
    holds: bool,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> AppSettings {
    let settings = factory(platform, library);
    let mut settings = with_values(settings, platform, |values| one_key(values, this, holds));
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |values| {
        one_key(values, other, holds);
        values.workflow = None;
    });
    settings.profiles.push(work);
    stored::settle(&mut settings, platform, None);
    settings
}

/// What it is called, whether something is recorded then, and how it is done.
type Way<'w> = (&'w str, bool, &'w dyn Fn(&mut Desk));

/// Two profiles have the same entry of the lists on different keys, the same
/// main key or not. While the one's key is down the other profile comes to the
/// front: its key is registered at once, as it is with no key down, and a press
/// right after the release starts or ends, as drawn there.
#[test]
fn the_key_of_another_profile_is_there_while_this_one_s_is_down() {
    const THIS: &str = "ctrl+alt+f7";
    let command = |desk: &mut Desk| desk.commanded(TOGGLE);
    let hold = |desk: &mut Desk| desk.until(desk.now + 500);
    let ways: [Way; 4] = [
        ("it started", true, &|desk| desk.press(THIS)),
        ("it ended", false, &|desk| {
            desk.tap(THIS);
            desk.press_after(300, THIS);
        }),
        ("a command ended", false, &|desk| {
            desk.press(THIS);
            hold(desk);
            command(desk);
        }),
        ("cancelled", false, &|desk| {
            desk.press(THIS);
            hold(desk);
            desk.command(Command::Cancel);
        }),
    ];
    let mut wrong = Vec::new();
    for (other, holds) in [
        ("ctrl+shift+f7", false),
        ("ctrl+shift+f8", false),
        ("ctrl+shift+f7", true),
    ] {
        let made = |platform, library| one_key_each([THIS, other], holds, platform, library);
        // Held down, a key that holds the recording keeps its profile's keys
        // until it is up (`app_profiles::HeldKey`).
        let ways = ways
            .iter()
            .filter(|(what, ..)| !holds || !what.starts_with("it "));
        for (what, records, before) in ways {
            let found = on_each(made, |desk, _, _| {
                let held_back = |desk: &Desk| {
                    let binding = desk.hears(other);
                    binding.map(|binding| desk.shared.app().holds_back(&binding))
                };
                let mut up = desk.clone();
                up.profile(Some(WORK));
                before(desk);
                heard(desk);
                desk.profile(Some(WORK));
                let (is, with_none_down) = (held_back(desk), held_back(&up));
                if is.is_none() || !records && is != with_none_down {
                    let keys = desk.keys();
                    return Err(format!(
                        "held back {is:?}, not {with_none_down:?}: {keys:?}"
                    ));
                }
                if desk.hears(THIS).is_none() {
                    return Err(format!("{THIS} is down: {:?}", desk.keys()));
                }
                desk.release_after(100, THIS);
                desk.press_after(10, other);
                let does = match (records, holds && is != Some(None)) {
                    (true, _) => "stop_recording",
                    (false, false) => "start_recording",
                    (false, true) => "start_secret",
                };
                self::is("the other one's key", heard(desk), &[does], &[])
            });
            let told = |one| format!("{other}, holds: {holds}, {what}: {one}");
            wrong.extend(found.into_iter().map(told));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// Two profiles hold the recording with different keys. This one's is still down
/// once its recording is over, the other profile comes to the front, and its key
/// goes down before this one's is up: neither is registered anew while it is
/// down, so the other one's hold and its release are heard, and its dictation
/// ends with its text.
#[test]
fn a_hold_key_of_another_profile_holds_on_as_this_one_s_goes_up() {
    const THIS: &str = "ctrl+alt+f7";
    const OTHER: &str = "ctrl+alt+f8";
    type End = fn(&mut Desk);
    let ends: [(&str, End); 2] = [
        ("a command ended", |desk| desk.commanded(TOGGLE)),
        ("cancelled", |desk| desk.command(Command::Cancel)),
    ];
    let made = |platform, library| one_key_each([THIS, OTHER], true, platform, library);
    let mut wrong = Vec::new();
    for (what, end) in ends {
        let found = on_each(made, |desk, platform, library| {
            // One registered anew while it is down is told below.
            desk.may_be_registered_anew = true;
            desk.press(THIS);
            desk.until(desk.now + 500);
            end(desk);
            heard(desk);
            let mut anew = Vec::new();
            let mut taken_off = |desk: &Desk, keys: &str| {
                let id = desk.binding_of(keys).map(|binding| binding.id);
                let passes = std::mem::take(&mut desk.shared.app().passes);
                let mut off = passes.into_iter().flat_map(|(off, _)| off);
                if off.any(|off| Some(off) == id) {
                    anew.push(keys.to_string());
                }
            };
            desk.shared.app().passes.clear();
            desk.profile(Some(WORK));
            taken_off(desk, THIS);
            desk.press_after(100, OTHER);
            taken_off(desk, THIS);
            desk.release_after(60, THIS);
            desk.until(desk.now + 500);
            taken_off(desk, OTHER);
            desk.release(OTHER);
            let does: &[&str] = match (platform, library) {
                (KeyPlatform::Macos, KeyboardImplementation::HandyKeys) => {
                    &["start_secret", "reveal_recording", "stop_recording"]
                }
                _ => &["start_recording", "stop_recording"],
            };
            let dictation = is("the other one's key", heard(desk), does, &[]);
            match (dictation, anew.is_empty()) {
                (Ok(()), true) => Ok(()),
                (dictation, _) => Err(format!(
                    "registered anew while down {anew:?}; {dictation:?}"
                )),
            }
        });
        wrong.extend(found.into_iter().map(|one| format!("{what}: {one}")));
    }
    assert_eq!(wrong, Vec::<String>::new());
}

// ---- What a changed workflow needs -------------------------------------------

/// The start key renamed everywhere on the page: a recording has the same keys
/// registered as before, the new one in the old one's place. A state that only
/// waits for the renamed key is none of a person's own, for which Linux would
/// register the ends and the cuts as well.
#[test]
fn a_renamed_start_key_brings_no_further_key_in_a_recording() {
    let (old, new) = ("ctrl+space", "ctrl+f11");
    let main = |keys: &str| keys.rsplit('+').next().map(str::to_string);
    let mut wrong = Vec::new();
    let found = std::cell::RefCell::new(&mut wrong);
    everywhere(|platform, library, name| {
        let before = users_keys(factory(platform, library), platform);
        let rename = Edit::RenameKey {
            from: old.to_string(),
            to: new.to_string(),
        };
        let after = drawn_on_the_page(&before, DEFAULT_PROFILE_ID, vec![rename], platform);
        // The keys while the start key holds the recording, once it is tapped,
        // and in one a command began; the others on its main key belong to it.
        let keys = |settings: &AppSettings, start: &str| {
            let desk = Desk::new(settings, platform, library);
            let [mut held, mut tapped, mut commanded] = [(); 3].map(|_| desk.clone());
            held.press(start);
            tapped.tap(start);
            commanded.commanded(TOGGLE);
            [held, tapped, commanded].map(|mut desk| {
                desk.until(desk.now + 400);
                assert!(desk.records(), "{name}");
                let keys = desk.keys().into_iter();
                let others = keys.filter(|keys| main(keys) != main(old) && main(keys) != main(new));
                let own = desk.keys().iter().any(|keys| keys == start);
                (own, others.collect::<Vec<_>>())
            })
        };
        let (was, is) = (keys(&before, old), keys(&after, new));
        let count =
            |of: &[(bool, Vec<String>)]| of.iter().map(|one| one.1.len()).collect::<Vec<_>>();
        println!(
            "{name}: {:?} keys before, {:?} after",
            count(&was),
            count(&is)
        );
        if was != is {
            let told = format!("{name}: before {was:?}, after {is:?}");
            found.borrow_mut().push(told);
        }
    });
    assert_eq!(wrong, Vec::<String>::new());
}

/// ⇥ cuts a recording a command began. In the instruction ⌃⇥ and ⇧⇥ do nothing,
/// so they are the app's in front from then on, whether ⇥ is still down or up.
#[test]
fn a_key_that_cut_leaves_its_combinations_to_the_app_in_front() {
    let mut wrong = Vec::new();
    for (more, down_ms) in [("ctrl+tab", 10), ("shift+tab", 10), ("ctrl+tab", 400)] {
        let made = |platform, library| users_keys(factory(platform, library), platform);
        wrong.extend(on_each(made, |desk, platform, _| {
            desk.commanded(TOGGLE);
            // Linux registers no key for a recording alone.
            if platform == KeyPlatform::Linux {
                return match desk.hears("tab").or(desk.hears(more)) {
                    None => Ok(()),
                    Some(_) => Err(format!("{:?}", desk.keys())),
                };
            }
            if desk.hears(more).is_none() {
                return Err(format!("{more} cuts as well: {:?}", desk.keys()));
            }
            heard(desk);
            desk.press("tab");
            is("⇥", heard(desk), &["start_instruction"], &[])?;
            if desk.hears(more).is_some() || desk.hears("tab").is_none() {
                return Err(format!("⇥ is down: {:?}", desk.keys()));
            }
            desk.release_after(60, "tab");
            desk.press_after(down_ms, more);
            is(more, heard(desk), &[], &[more])
        }));
    }
    assert_eq!(wrong, Vec::<String>::new());
}

// ---- Where a cancelled recording leads ---------------------------------------

/// In a state that lasts while ⌃⌥F9 is down a recording begins; the key goes up
/// meanwhile, and down again or not. The state is there or over as today.
#[test]
fn a_state_held_by_a_key_is_back_with_that_key() {
    let (holds, starts) = ("ctrl+alt+f9", "ctrl+alt+f8");
    let found = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let settings = factory_with(platform, library, |known| {
            vec![
                exit(REST_, On::Press, holds, TWO),
                exit(TWO, On::Release, holds, REST_),
                exit(TWO, On::Press, holds, REST_),
                doing(
                    exit(TWO, On::Press, starts, THREE),
                    &[Action::StartRecording],
                ),
                ending(THREE, starts, TWO, &known.end),
            ]
        });
        for (ends, again) in [(true, true), (true, false), (false, true), (false, false)] {
            let mut all = Vec::new();
            for (_, mut desk) in desks(&settings, platform, library) {
                let mut did = Vec::new();
                let mut then = |desk: &mut Desk| did.push((desk.circle(), heard(desk)));
                desk.press(holds);
                then(&mut desk);
                desk.tap(starts);
                then(&mut desk);
                desk.release(holds);
                desk.until(desk.now + 100);
                then(&mut desk);
                if again {
                    desk.press(holds);
                    then(&mut desk);
                }
                match ends {
                    true => desk.tap(starts),
                    false => desk.command(Command::Cancel),
                }
                desk.until(desk.now + 100);
                then(&mut desk);
                if again {
                    desk.release(holds);
                    desk.until(desk.now + 100);
                    then(&mut desk);
                }
                all.push(did);
            }
            println!(
                "{name}, ends {ends}, again {again}:\n  {:?}\n  {:?}\n  {:?}",
                all[0], all[1], all[2]
            );
            if all[0] != all[2] {
                found
                    .borrow_mut()
                    .push(format!("{name}, ends {ends}, again {again}"));
            }
        }
    });
    assert_eq!(found.into_inner(), Vec::<String>::new());
}
