//! The computers the sequences are played on: a system, a keyboard library
//! and the settings, each with a few profiles beside the defaults.

use std::sync::Arc;

use super::super::workflow_proof::{library_name, system_name};
use super::super::workflow_states::{
    doing, edited, ending, exit, exits, factory, known, letting_go, App, REST_, THREE, TWO,
};
use super::{Setup, HOLD_MS};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::start_keys::StartKey;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{stored, Action, Exit, On, Step, OTHER_KEY, REST};

/// The same keys to start with, and one other key to end ([`other_end`]).
pub(super) const OTHER_END: &str = "profile_other_end";
/// One key starts and ends, or holds ([`other_key`]); none of the defaults'
/// means anything.
pub(super) const OTHER_KEYS: &str = "profile_other_keys";
/// The defaults' keys, and none for an instruction.
pub(super) const NO_INSTRUCTION: &str = "profile_no_instruction";
/// The defaults' workflow.
pub(super) const SAME: &str = "profile_same";
/// The defaults' keys, in a workflow of its own whose hold time is
/// [`LONGER_MS`].
pub(super) const LONGER: &str = "profile_longer";
pub(super) const LONGER_MS: u64 = 1_500;
/// Each with the name a sequence calls it by; the setups have the first
/// three, [`changes_app`] all but the third.
pub(super) const PROFILES: [(&str, &str); 5] = [
    ("other end", OTHER_END),
    ("other keys", OTHER_KEYS),
    ("no instruction", NO_INSTRUCTION),
    ("same workflow", SAME),
    ("longer hold time", LONGER),
];

/// The profile of [`users_and_factory`], by the name a sequence calls it by.
pub(super) const FACTORY: (&str, &str) = ("the factory's", "profile_factory");

/// The key that ends in [`OTHER_END`]: on Linux, where only what starts is
/// registered during a recording, the factory's second one that starts.
pub(super) fn other_end(platform: KeyPlatform) -> &'static str {
    match platform {
        KeyPlatform::Linux => "ctrl+alt+shift+space",
        _ => "f6",
    }
}

/// The key of [`OTHER_KEYS`]: F5, with the modifiers a key that starts needs
/// off macOS.
pub(super) fn other_key(platform: KeyPlatform) -> &'static str {
    match platform {
        KeyPlatform::Macos => "f5",
        _ => "ctrl+alt+f5",
    }
}

fn key(id: &str, shortcut: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: " ".to_string(),
        ..EndKey::default()
    }
}

/// `settings` with [`PROFILES`], as the app reads them.
fn with_profiles(mut settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let change = |id: &str, values: &mut ProfileValues| match id {
        OTHER_END => {
            values.end_keys = vec![key("other_end", other_end(platform))];
            // On Linux it is the instruction's otherwise.
            if platform == KeyPlatform::Linux {
                values.instruction_keys.clear();
            }
        }
        OTHER_KEYS => {
            values.start_keys = vec![StartKey {
                id: "start_other".to_string(),
                shortcut: other_key(platform).to_string(),
            }];
            values.hold_keys = vec![key("hold_other", other_key(platform))];
            values.end_keys = vec![key("press_other", other_key(platform))];
            values.instruction_keys.clear();
        }
        _ => values.instruction_keys.clear(),
    };
    settings.profiles.clear();
    for (name, id) in PROFILES.into_iter().take(3) {
        let profile =
            crate::profiles::profile_for_test(&settings, id, name, |values| change(id, values));
        settings.profiles.push(profile);
    }
    stored::settle(&mut settings, platform, None);
    settings
}

pub(super) fn setup(
    name: impl Into<String>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    settings: AppSettings,
) -> Arc<Setup> {
    let app = App::new(&settings, platform, library);
    // Each profile's workflow once, for every sequence on this computer.
    let known = |mut app: App| {
        for profile in &settings.profiles {
            app.layer = Some(profile.id.clone());
            app.kept();
        }
        app.layer = None;
        app
    };
    let app_by_rules = known(app.clone().by_rules());
    let app = known(app);
    Arc::new(Setup {
        name: format!(
            "{} on {} with {}",
            name.into(),
            system_name(platform),
            library_name(library)
        ),
        platform,
        library,
        settings,
        app,
        app_by_rules,
        outcomes: Default::default(),
    })
}

/// The factory's keys, and [`PROFILES`].
pub(super) fn as_new(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let settings = with_profiles(factory(platform, library), platform);
    setup("factory", platform, library, settings)
}

/// `setup` with the profiles a change of the app while a key holds is played
/// with.
pub(super) fn changes_app(of: &Setup) -> Arc<Setup> {
    let (platform, mut settings) = (of.platform, of.settings.clone());
    settings.profiles.retain(|one| one.id != NO_INSTRUCTION);
    for (name, id) in PROFILES.into_iter().skip(3) {
        let profile = crate::profiles::profile_for_test(&settings, id, name, |_| {});
        settings.profiles.push(profile);
    }
    stored::settle(&mut settings, platform, None);
    let edits = vec![Edit::SetHoldMs { ms: LONGER_MS }];
    let settings = edited(&settings, LONGER, edits, platform);
    setup("changes-app", platform, of.library, settings)
}

/// The keys the user of the app has (`workflow::tests::users_keys`), and
/// [`PROFILES`]' first three.
pub(super) fn users(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let keys = crate::workflow::tests::users_keys::users_keys();
    let settings = of_lists("", platform, library, &keys).settings.clone();
    let settings = with_profiles(settings, platform);
    setup("the user's keys", platform, library, settings)
}

/// The user's keys, and a profile that has the factory's ([`FACTORY`]).
pub(super) fn users_and_factory(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let factory = factory(platform, library);
    let its = ProfileValues::from_settings(&factory);
    let mut settings = users(platform, library).settings.clone();
    let profile = crate::profiles::profile_for_test(&settings, FACTORY.1, FACTORY.0, |values| {
        *values = its.clone()
    });
    settings.profiles.push(profile);
    stored::settle(&mut settings, platform, None);
    setup(
        "the user's keys and the factory's",
        platform,
        library,
        settings,
    )
}

/// The keys of `values` alone.
pub(super) fn of_lists(
    name: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    values: &ProfileValues,
) -> Arc<Setup> {
    let mut settings = factory(platform, library);
    settings.profiles.clear();
    let mut values = values.clone();
    values.workflow = None;
    settings.default_values = Some(values);
    crate::profile_layers::propagate(&mut settings);
    settings.hold_threshold_ms = HOLD_MS;
    stored::settle(&mut settings, platform, None);
    setup(name, platform, library, settings)
}

/// A start, two hold shortcuts, their keys with Shift as ends, and an
/// instruction key: the main keys have more than one combination each.
pub(super) fn many_keys(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let settings = super::super::by_state::many_keys(factory(platform, library), platform);
    setup("many-keys", platform, library, settings)
}

/// [`many_keys`], each with Ctrl, and the start with Alt instead: every
/// system reports them at rest too.
pub(super) fn many_keys_with_ctrl(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let settings = many_keys(platform, library).settings.clone();
    let settings = super::super::by_state::with_values(settings, platform, |values| {
        values.start_keys[0].shortcut = "ctrl+alt+f1".to_string();
        let lists = [
            &mut values.hold_keys,
            &mut values.end_keys,
            &mut values.instruction_keys,
        ];
        for key in lists.into_iter().flatten() {
            key.shortcut = format!("ctrl+{}", key.shortcut);
        }
    });
    setup("many-keys-with-ctrl", platform, library, settings)
}

/// `of` with a state a key switches into and back, another combination on the
/// main key of one that holds: its workflow has more states without a
/// recording than rest.
pub(super) fn and_a_state(of: &Setup) -> Arc<Setup> {
    let name = of.name.split(" on ").next().unwrap_or_default();
    let switches = match name {
        "many-keys" => "alt+f1",
        "many-keys-with-ctrl" => "ctrl+alt+f2",
        _ => "alt+space",
    };
    let edits = vec![
        exit(REST_, On::Press, switches, TWO),
        exit(TWO, On::Press, switches, REST_),
        named(TWO, "Another state"),
    ];
    let settings = edited(&of.settings, DEFAULT_PROFILE_ID, edits, of.platform);
    let name = format!("{name}-and-a-state");
    setup(name, of.platform, of.library, settings)
}

/// `of` with ⌃G drawn as one more key that starts and ends: the lists know
/// nothing of it, so no state but rest names it.
pub(super) fn and_another_start(of: &Setup) -> Arc<Setup> {
    let all = exits(&of.settings, of.platform);
    let ends = |exit: &&Exit| {
        let mut steps = exit.steps.iter();
        exit.on == On::Press && steps.any(|step| step.action == Action::StopRecording)
    };
    let end = all.iter().find(ends).unwrap();
    let start = exit(REST_, On::Press, "ctrl+g", TWO);
    let edits = vec![
        doing(start, &[Action::StartRecording]),
        ending(TWO, "ctrl+g", REST_, end),
    ];
    let settings = edited(&of.settings, DEFAULT_PROFILE_ID, edits, of.platform);
    setup("another-start", of.platform, of.library, settings)
}

/// The factory's workflow with `edits` made on its page.
fn changed(
    name: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    edits: Vec<Edit>,
) -> Arc<Setup> {
    let settings = edited(
        &factory(platform, library),
        DEFAULT_PROFILE_ID,
        edits,
        platform,
    );
    setup(name, platform, library, with_profiles(settings, platform))
}

fn named(circle: Target, name: &str) -> Edit {
    Edit::SetCircleName {
        circle,
        name: Some(name.to_string()),
    }
}

/// ⌥Space switches into a state and back, and records nothing.
pub(super) fn option_space(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let edits = vec![
        exit(REST_, On::Press, "alt+space", TWO),
        exit(TWO, On::Press, "alt+space", REST_),
        named(TWO, "Dictate with Space"),
    ];
    changed("option-space-and-back", platform, library, edits)
}

/// The user's example: ⌥Space switches into a state and back, and there Space
/// starts a recording that shows and ends it.
pub(super) fn option_and_space(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    ended_by("option-space-and-space", platform, library, &["space"])
}

/// [`option_and_space`], where ⇧Space ends too: pressed once more, it must
/// not start as Space does in the state that leads to.
pub(super) fn shift_space_ends(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let ends = ["space", "shift+space"];
    ended_by("option-space-shift-ends", platform, library, &ends)
}

fn ended_by(
    name: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    ends: &[&str],
) -> Arc<Setup> {
    let end = known(&factory(platform, library), platform).end;
    let mut edits = vec![
        exit(REST_, On::Press, "alt+space", TWO),
        exit(TWO, On::Press, "alt+space", REST_),
        doing(
            exit(TWO, On::Press, "space", THREE),
            &[Action::StartRecording],
        ),
    ];
    edits.extend(ends.iter().map(|keys| ending(THREE, keys, TWO, &end)));
    edits.push(named(TWO, "Dictate with Space"));
    changed(name, platform, library, edits)
}

/// Workflows with a box for any other key, each by its name with the key pressed
/// first, after which ⌃G is another one. At rest ⌃G starts a recording, which it
/// ends; ⌃X records secretly, or in a recording that shows.
pub(super) fn with_another_key(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(&'static str, Arc<Setup>)> {
    let factory = factory(platform, library);
    let end = known(&factory, platform).end;
    let (cut, sends) = (
        the_cut(&factory, platform),
        end_of_the_instruction(&factory, platform),
    );
    let does = |from: Target, on: On, keys: &str, to: Target, steps: &[Step]| Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: steps.to_vec(),
        like: None,
    };
    let start = [Step::of(Action::StartRecording)];
    let typed = [
        Step::of(Action::DiscardRecording),
        Step::with_key(Action::PassKey, "ctrl+x"),
    ];
    let typed_both = [&typed[..], &[Step::with_key(Action::PassKey, OTHER_KEY)]].concat();
    let [first, held, behind, ends] = [1, 2, 3, 4].map(Target::New);
    let secret = [
        does(
            REST_,
            On::Press,
            "ctrl+x",
            first,
            &[Step::of(Action::StartSecret)],
        ),
        does(
            first,
            On::Time,
            "ctrl+x",
            held,
            &[Step::of(Action::RevealRecording)],
        ),
        letting_go(held, "ctrl+x", REST_, &end),
        does(first, On::Release, "ctrl+x", REST_, &typed),
    ];
    let shows = [
        does(REST_, On::Press, "ctrl+x", first, &start),
        ending(first, "ctrl+x", REST_, &end),
    ];
    let of_g = [
        does(REST_, On::Press, "ctrl+g", ends, &start),
        ending(ends, "ctrl+g", REST_, &end),
    ];
    let reveals = [Step::of(Action::RevealRecording)];
    let other =
        |from: Target, to: Target, steps: &[Step]| does(from, On::Press, OTHER_KEY, to, steps);
    let drawn: [(&str, &str, Vec<Edit>); 5] = [
        (
            "idle-other-starts",
            "ctrl+f9",
            vec![
                does(REST_, On::Press, "ctrl+f9", first, &[]),
                other(first, behind, &start),
                ending(behind, "ctrl+g", REST_, &end),
            ],
        ),
        (
            "text-other-cuts",
            "ctrl+x",
            [
                &shows[..],
                &[
                    ending(first, OTHER_KEY, behind, &cut),
                    ending(behind, "ctrl+g", REST_, &sends),
                ],
            ]
            .concat(),
        ),
        (
            "text-other-ends",
            "ctrl+x",
            [&shows[..], &[ending(first, OTHER_KEY, REST_, &end)]].concat(),
        ),
        (
            "chain",
            "ctrl+x",
            [
                // A tap leads there too: out of a secret recording a key does
                // what it does where a tap leads (`with_a_box_behind`).
                &secret[..3],
                &[
                    does(first, On::Release, "ctrl+x", behind, &typed),
                    other(first, behind, &typed_both),
                    other(behind, ends, &start),
                    does(behind, On::Press, "ctrl+x", REST_, &[]),
                ],
            ]
            .concat(),
        ),
        (
            "ends-behind",
            "ctrl+x",
            [
                &secret[..],
                &[
                    other(first, behind, &reveals),
                    ending(behind, "ctrl+g", REST_, &end),
                ],
            ]
            .concat(),
        ),
    ];
    let each = drawn.into_iter().map(|(name, pressed_first, mut edits)| {
        edits.extend(of_g.clone());
        (pressed_first, changed(name, platform, library, edits))
    });
    each.collect()
}

/// ⌃X records, and any other key leads out of that to a state in which ⌃G has a
/// box: it starts there, only leads on, or does nothing. Letting go of ⌃X leads to that state
/// too, or to rest, where ⌃G starts. With `secret` ⌃X is the hold shortcut that
/// records secretly until its hold time passed; none where no key can be held
/// back ([`secret`]).
pub(super) fn with_a_box_behind(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    secret: bool,
) -> Vec<Arc<Setup>> {
    let base = if secret {
        let keys: [&[&str]; 4] = [&["ctrl+space"], &["ctrl+x"], &["ctrl+space", "f8"], &[]];
        with_keys(platform, library, keys)
    } else {
        factory(platform, library)
    };
    let end = known(&base, platform).end;
    let boxes = exits(&base, platform);
    let does = |exit: &Exit, action: Action| exit.steps.iter().any(|step| step.action == action);
    let starts_secret = boxes.iter().find(|exit| does(exit, Action::StartSecret));
    if secret && starts_secret.is_none() {
        return Vec::new();
    }
    let [behind, records, on, first] = [1, 2, 3, 4].map(Target::New);
    let press = |from: Target, keys: &str, to: Target, does: &[Action]| {
        doing(exit(from, On::Press, keys, to), does)
    };
    let mut all = Vec::new();
    for (tap_leads_there, what) in [true, false]
        .into_iter()
        .flat_map(|there| ["starts", "leads on", "ignores"].map(|what| (there, what)))
    {
        let up = if tap_leads_there { behind } else { REST_ };
        let mut edits = if let Some(start) = starts_secret.filter(|_| secret) {
            // Not the boxes of rest's own keys, which start anew.
            let drops = |exit: &&Exit| {
                exit.from == start.to
                    && does(exit, Action::DiscardRecording)
                    && !does(exit, Action::StartRecording)
                    && !does(exit, Action::StartSecret)
            };
            let leads = |exit: &Exit| Edit::SetTarget {
                exit: exit.id.clone(),
                to: match exit.on {
                    On::Release => up,
                    _ => behind,
                },
            };
            boxes.iter().filter(drops).map(leads).collect()
        } else {
            vec![
                press(REST_, "ctrl+x", first, &[Action::StartRecording]),
                letting_go(first, "ctrl+x", up, &end),
                ending(first, OTHER_KEY, behind, &end),
            ]
        };
        edits.extend([
            press(REST_, "ctrl+g", records, &[Action::StartRecording]),
            ending(records, "ctrl+g", REST_, &end),
            press(behind, "ctrl+x", REST_, &[]),
            named(behind, "Behind"),
        ]);
        match what {
            "starts" => edits.push(press(behind, "ctrl+g", records, &[Action::StartRecording])),
            "leads on" => edits.extend([
                press(behind, "ctrl+g", on, &[]),
                press(on, "ctrl+g", REST_, &[]),
                named(on, "Further on"),
            ]),
            _ => edits.push(press(behind, "ctrl+g", behind, &[])),
        }
        let words = [
            if secret { "secret" } else { "shows" },
            match tap_leads_there {
                true => "up leads there",
                false => "up leads to rest",
            },
            what,
        ];
        let settings = edited(&base, DEFAULT_PROFILE_ID, edits, platform);
        all.push(setup(
            words.join(", "),
            platform,
            library,
            with_profiles(settings, platform),
        ));
    }
    all
}

/// ⌃F9 switches into a state and back; there T starts and ends.
pub(super) fn f9_and_t(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let end = known(&factory(platform, library), platform).end;
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f9", TWO),
        exit(TWO, On::Press, "ctrl+f9", REST_),
        doing(exit(TWO, On::Press, "t", THREE), &[Action::StartRecording]),
        ending(THREE, "t", TWO, &end),
        named(TWO, "Dictate with T"),
    ];
    changed("f9-and-t", platform, library, edits)
}

/// ⌃F9 switches into a state only while it is down.
pub(super) fn while_down(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let free = known(&factory(platform, library), platform).free;
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f9", TWO),
        exit(TWO, On::Release, "ctrl+f9", REST_),
        doing(
            exit(TWO, On::Press, "ctrl+f8", Target::Circle(free)),
            &[Action::StartRecording],
        ),
        named(TWO, "While F9 is down"),
    ];
    changed("while-down", platform, library, edits)
}

/// ⌃F9 leads into a state that waits for it to go up, and that one into
/// another, in which ⌃F8 starts and ⌃F9 goes back.
pub(super) fn waits_for_a_release(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let free = known(&factory(platform, library), platform).free;
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f9", TWO),
        exit(TWO, On::Release, "ctrl+f9", THREE),
        doing(
            exit(THREE, On::Press, "ctrl+f8", Target::Circle(free)),
            &[Action::StartRecording],
        ),
        exit(THREE, On::Press, "ctrl+f9", REST_),
        named(THREE, "Once F9 is up"),
    ];
    changed("waits-for-a-release", platform, library, edits)
}

/// ⌃F9 or ⌃F7 leads into a state, which ⌃F9 leaves once it goes up.
pub(super) fn two_ways_in(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f9", TWO),
        exit(REST_, On::Press, "ctrl+f7", TWO),
        exit(TWO, On::Release, "ctrl+f9", REST_),
        exit(TWO, On::Press, "ctrl+f7", REST_),
        named(TWO, "Entered by two keys"),
    ];
    changed("two-ways-in", platform, library, edits)
}

/// ⌃F8 starts a recording once it goes up, which the start key ends.
pub(super) fn starts_at_release(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let known = known(&factory(platform, library), platform);
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f8", TWO),
        doing(
            exit(TWO, On::Release, "ctrl+f8", THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, &known.key, REST_, &known.end),
    ];
    changed("starts-at-release", platform, library, edits)
}

/// The press that ends a spoken instruction which no key holds.
fn end_of_the_instruction(settings: &AppSettings, platform: KeyPlatform) -> Exit {
    let boxes = exits(settings, platform);
    let waits = |circle: u32| {
        let mut out = boxes.iter().filter(|exit| exit.from == circle);
        out.any(|exit| matches!(exit.on, On::Release | On::Time))
    };
    let ends = |exit: &&Exit| {
        let mut steps = exit.steps.iter();
        exit.on == On::Press
            && !waits(exit.from)
            && steps.any(|step| step.action == Action::PostProcessWithInstruction)
    };
    let found = boxes.iter().find(ends);
    found.expect("an end of an instruction").clone()
}

/// The press that cuts a text no key holds to its instruction.
fn the_cut(settings: &AppSettings, platform: KeyPlatform) -> Exit {
    let free = known(settings, platform).free;
    let mut boxes = exits(settings, platform).into_iter();
    let cut = boxes.find(|exit| {
        let mut steps = exit.steps.iter();
        exit.from == free
            && exit.on == On::Press
            && steps.any(|step| step.action == Action::StartInstruction)
    });
    cut.expect("a cut to the instruction")
}

/// ⌃F8 starts a recording that runs on after a tap; held for its hold time it
/// goes on to the instruction. The factory's keys end either.
pub(super) fn instructs_once_held(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let settings = factory(platform, library);
    let end = end_of_the_instruction(&settings, platform);
    let free = known(&settings, platform);
    let cut = the_cut(&settings, platform);
    let edits = vec![
        doing(
            exit(REST_, On::Press, "ctrl+f8", TWO),
            &[Action::StartRecording],
        ),
        Edit::AddExit {
            from: TWO,
            on: On::Time,
            keys: Some("ctrl+f8".to_string()),
            ms: None,
            to: Target::Circle(end.from),
            steps: cut.steps.clone(),
            like: Some(cut.id.clone()),
        },
        exit(TWO, On::Release, "ctrl+f8", Target::Circle(free.free)),
    ];
    changed("instructs-once-held", platform, library, edits)
}

/// ⌃F8 only starts: however long it was down, its recording runs on once it
/// goes up. Held for its hold time, F9 goes on to the instruction with both
/// down. That runs on where ⌃F8 goes up first; where F9 does, ⌃F8 ends it.
/// It starts at rest, or `once_switched` in the state F7 leads to.
pub(super) fn starts_and_ends_alone(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    once_switched: bool,
) -> Arc<Setup> {
    let settings = factory(platform, library);
    let end = end_of_the_instruction(&settings, platform);
    let cut = the_cut(&settings, platform);
    let free = Target::Circle(known(&settings, platform).free);
    let [held, both, only_f9, only_f8] = [2, 3, 4, 5].map(Target::New);
    let like = |from: Target, on: On, keys: &str, to: Target, like: &Exit| Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: like.steps.clone(),
        like: Some(like.id.clone()),
    };
    let (name, from) = match once_switched {
        true => ("starts-and-ends-alone-once-switched", Target::New(6)),
        false => ("starts-and-ends-alone", REST_),
    };
    let mut edits = vec![
        doing(
            exit(from, On::Press, "ctrl+f8", TWO),
            &[Action::StartRecording],
        ),
        exit(TWO, On::Release, "ctrl+f8", free),
        exit(TWO, On::Time, "ctrl+f8", held),
        exit(held, On::Release, "ctrl+f8", free),
        like(held, On::Press, "f9", both, &cut),
        exit(both, On::Release, "ctrl+f8", only_f9),
        exit(only_f9, On::Release, "f9", Target::Circle(end.from)),
        exit(both, On::Release, "f9", only_f8),
        like(only_f8, On::Release, "ctrl+f8", REST_, &end),
    ];
    if once_switched {
        edits.insert(0, exit(REST_, On::Press, "f7", from));
    }
    changed(name, platform, library, edits)
}

/// Every box that goes on from a recording to the instruction lies on F5,
/// while the lists have the factory's key for it. With `start`, that key begins
/// a recording too, which it ends, and F5 goes on from there as well.
pub(super) fn instruction_on_f5(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    start: Option<&str>,
) -> Arc<Setup> {
    let settings = factory(platform, library);
    let cut = the_cut(&settings, platform);
    let cuts = exits(&settings, platform).into_iter().filter(|exit| {
        let mut steps = exit.steps.iter();
        exit.from != REST
            && exit.on == On::Press
            && steps.any(|step| step.action == Action::StartInstruction)
    });
    let on_f5 = |exit: Exit| Edit::SetEvent {
        exit: exit.id,
        on: On::Press,
        keys: Some("f5".to_string()),
    };
    let mut edits: Vec<Edit> = cuts.map(on_f5).collect();
    let mut name = "instruction-on-f5".to_string();
    if let Some(start) = start {
        let end = known(&settings, platform).end;
        edits.extend([
            doing(
                exit(REST_, On::Press, start, TWO),
                &[Action::StartRecording],
            ),
            ending(TWO, start, REST_, &end),
            ending(TWO, "f5", Target::Circle(cut.to), &cut),
        ]);
        name.push_str("-and-another-start");
    }
    changed(&name, platform, library, edits)
}

/// F8 ends a spoken instruction, and does nothing in a text.
pub(super) fn f8_in_the_instruction(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let settings = factory(platform, library);
    let end = end_of_the_instruction(&settings, platform);
    let edits = vec![ending(Target::Circle(end.from), "f8", REST_, &end)];
    changed("f8-in-the-instruction", platform, library, edits)
}

/// A workflow of the page's whose box at T has a step of a newer version.
pub(super) fn with_an_error(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let mut settings = f9_and_t(platform, library).settings.clone();
    for values in settings.default_values.iter_mut() {
        let workflow = values.workflow.as_mut().expect("a workflow of its own");
        let exits = workflow["exits"].as_array_mut().unwrap();
        let of_t = exits.iter_mut().find(|exit| exit["keys"] == "t").unwrap();
        of_t["steps"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "do": "from_a_newer_version" }));
    }
    crate::profile_layers::propagate(&mut settings);
    stored::settle(&mut settings, platform, None);
    setup("with-an-error", platform, library, settings)
}

/// The factory's settings with these keys in its four lists, and nothing
/// else in them; an empty name leaves a list empty.
fn with_keys(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    [starts, holds, ends, instructions]: [&[&str]; 4],
) -> AppSettings {
    let keys = |list: &str, keys: &[&str]| -> Vec<EndKey> {
        let each = keys.iter().map(|one| key(&format!("{list}_{one}"), one));
        each.collect()
    };
    let mut settings = factory(platform, library);
    let mut values = settings.default_values.clone().unwrap();
    values.workflow = None;
    values.start_keys = starts
        .iter()
        .map(|one| StartKey {
            id: format!("start_{one}"),
            shortcut: one.to_string(),
        })
        .collect();
    values.hold_keys = keys("hold", holds);
    values.end_keys = keys("press", ends);
    values.instruction_keys = keys("instruction", instructions);
    settings.default_values = Some(values);
    settings.profiles.clear();
    crate::profile_layers::propagate(&mut settings);
    stored::settle(&mut settings, platform, None);
    settings
}

/// ⌃X holds, ⌃Space starts and ends, F8 ends: on macOS with handy-keys ⌃X
/// records secretly until its hold time passed.
pub(super) fn secret(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let keys: [&[&str]; 4] = [&["ctrl+space"], &["ctrl+x"], &["ctrl+space", "f8"], &[]];
    let settings = with_profiles(with_keys(platform, library, keys), platform);
    setup("secret", platform, library, settings)
}

/// `keys` as [`with_keys`] has them, without the boxes for ⌃X `gone` says by
/// what they are on and do, taken away on the page.
fn without_box(
    name: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    keys: [&[&str]; 4],
    gone: &[(On, Option<Action>)],
) -> Arc<Setup> {
    let settings = with_keys(platform, library, keys);
    let edits: Vec<Edit> = exits(&settings, platform)
        .into_iter()
        .filter(|exit| exit.keys.as_deref() == Some("ctrl+x"))
        .filter(|exit| {
            gone.iter().any(|(on, action)| {
                exit.on == *on
                    && action
                        .as_ref()
                        .is_none_or(|action| exit.steps.iter().any(|step| step.action == *action))
            })
        })
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect();
    let settings = match edits.is_empty() {
        true => settings,
        false => edited(&settings, DEFAULT_PROFILE_ID, edits, platform),
    };
    setup(name, platform, library, with_profiles(settings, platform))
}

/// ⌃X holds, and its box for letting go of it is gone.
pub(super) fn hold_runs_on(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let keys: [&[&str]; 4] = [&["ctrl+space"], &["ctrl+x"], &["ctrl+space"], &[]];
    let gone = [(On::Release, Some(Action::StopRecording))];
    without_box("hold-runs-on", platform, library, keys, &gone)
}

/// The same, and no other key does anything.
pub(super) fn no_key_ends(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let keys: [&[&str]; 4] = [&[], &["ctrl+x"], &[], &[]];
    let gone = [(On::Release, Some(Action::StopRecording))];
    without_box("no-key-ends", platform, library, keys, &gone)
}

/// ⌃X alone, which holds; the box that shows its recording is gone, where
/// there is one (macOS with handy-keys).
pub(super) fn never_shows(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let keys: [&[&str]; 4] = [&[], &["ctrl+x"], &[], &[]];
    let gone = [(On::Time, Some(Action::RevealRecording))];
    without_box("never-shows", platform, library, keys, &gone)
}

/// ⌃X holds, and its boxes for a short press, which drops what it recorded,
/// and for its hold time are gone.
pub(super) fn tap_undrawn(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let keys: [&[&str]; 4] = [&["ctrl+space"], &["ctrl+x"], &["ctrl+space"], &[]];
    let gone = [
        (On::Release, Some(Action::DiscardRecording)),
        (On::Time, None),
    ];
    without_box("tap-undrawn", platform, library, keys, &gone)
}

/// ⌃X holds, in a workflow drawn on Windows, where its recording shows from
/// the press on; the box that drops it at a short press is gone
/// ([`tap_undrawn`]).
pub(super) fn drawn_open(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let there = tap_undrawn(KeyPlatform::Windows, library);
    let mut settings = there.settings.clone();
    stored::settle(&mut settings, platform, None);
    setup("drawn-open", platform, library, settings)
}

/// ⌥Space starts a recording that shows, a box added on the page; ⌃Space
/// ends it.
pub(super) fn starts_openly(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let known = known(&factory(platform, library), platform);
    let edits = vec![doing(
        exit(REST_, On::Press, "alt+space", Target::Circle(known.free)),
        &[Action::StartRecording],
    )];
    changed("starts-openly", platform, library, edits)
}

/// ⌃X starts, ends and holds, and its box for letting go of it once held is
/// gone: tapped, it ends its recording, held, nothing does.
pub(super) fn ends_if_tapped(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let keys: [&[&str]; 4] = [&["ctrl+x"], &["ctrl+x"], &["ctrl+x"], &[]];
    let gone = [(On::Release, Some(Action::StopRecording))];
    without_box("ends-if-tapped", platform, library, keys, &gone)
}

/// ⌃X holds, and is the instruction's key too.
pub(super) fn hold_instructs(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let keys: [&[&str]; 4] = [&["ctrl+space"], &["ctrl+x"], &["ctrl+space"], &["ctrl+x"]];
    let settings = with_profiles(with_keys(platform, library, keys), platform);
    setup("hold-instructs", platform, library, settings)
}

/// The workflow has `boxes`, a case of the rules
/// (`workflow/tests/rules_cases.json`), instead of those its lists make: the
/// factory's, or, where a recording begins secretly, ⌥Space's that holds. A
/// box that ends a recording, or cuts it, does what the factory's does.
/// Refused with the page's reason.
pub(super) fn of_boxes(
    name: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    boxes: &[Exit],
) -> Result<Arc<Setup>, String> {
    let does = |exit: &Exit, action: Action| exit.steps.iter().any(|step| step.action == action);
    let secret = boxes.iter().any(|exit| does(exit, Action::StartSecret));
    let mut settings = match secret {
        true => with_keys(platform, library, [&[], &["alt+space"], &[], &[]]),
        false => factory(platform, library),
    };
    let to = |circle: u32| match circle {
        REST => REST_,
        circle => Target::New(circle),
    };
    let there = exits(&settings, platform);
    let as_there = |one: &Exit| -> Option<Exit> {
        if secret || !does(one, Action::StopRecording) {
            return None;
        }
        Some(if does(one, Action::StartInstruction) {
            the_cut(&settings, platform)
        } else if does(one, Action::PostProcessWithInstruction) {
            end_of_the_instruction(&settings, platform)
        } else {
            known(&settings, platform).end
        })
    };
    let added = boxes.iter().map(|one| {
        let like = as_there(one);
        Edit::AddExit {
            from: to(one.from),
            on: one.on.clone(),
            keys: one.keys.clone(),
            ms: None,
            to: to(one.to),
            steps: like.as_ref().map_or(&one.steps, |like| &like.steps).clone(),
            like: like.map(|like| like.id),
        }
    });
    let gone = there.iter().map(|exit| Edit::RemoveExit {
        exit: exit.id.clone(),
    });
    let edits = added.chain(gone).collect();
    stored::edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Several { edits },
        platform,
    )
    .map_err(|refused| refused.code)?;
    stored::settle(&mut settings, platform, None);
    Ok(setup(name, platform, library, settings))
}
