//! DanyWhere: a dictation held in the profile A, whose dictation key is still down when the
//! application of the profile B comes to the front, and then the instruction shortcut, which
//! both have on the same keys. Where B holds no recording by that dictation key, the recording
//! stays in A's workflow, whose shortcut has an id of A's; B takes the press all the same,
//! whether it calls its own so or not.
//!
//! A key reaches DanyWhere only where it is registered at that moment, as `profile_sync` says.

use super::*;
use danywhere_core::end_keys::end_id_of;
use danywhere_core::instruction_keys::instruction_id_of;
use danywhere_core::key_sides::same_press;

/// What B has beside its instruction shortcut.
#[derive(Debug, Clone, Copy, PartialEq)]
enum B {
    /// A start, a hold and an end shortcut on A's dictation key.
    All,
    /// The same without the hold shortcut.
    NoHold,
    /// Of these only the end shortcut.
    OnlyEnds,
    /// All three, on another key.
    Elsewhere,
    /// As `NoHold`, and its mode is "Never".
    Never,
}

/// How the instruction shortcut is used with B in front.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Instructs {
    /// Tapped; then the dictation key goes up.
    Tapped,
    /// Held and let go of; then the dictation key goes up.
    Held,
    /// Held, and the dictation key goes up first.
    HeldLonger,
    /// As `Tapped`; where the recording runs on, Return ends it, not the dictation key.
    TappedThenReturn,
    /// Not at all: the dictation key goes up.
    Not,
}

/// The profiles A and B, B as the defaults, with A's ids those of B or its own. Ending with
/// the instruction shortcut appends the profile's name.
fn two_profiles(url: &str, b: B, own_ids: bool) -> AppSettings {
    let mut settings = AppSettings {
        hold_threshold_ms: HOLD.as_millis() as u64,
        profile_auto_by_app: true,
        ..factory_keys(url, PostProcessMode::WithInstructionKey)
    };
    let keys = |values: &mut ProfileValues, dictates: &str, name: &str| {
        values.start_keys.truncate(1);
        values.hold_keys.truncate(1);
        values.end_keys.truncate(1);
        values.instruction_keys.truncate(1);
        values.start_keys[0].shortcut = dictates.to_string();
        for end in values.hold_keys.iter_mut().chain(&mut values.end_keys) {
            end.shortcut = dictates.to_string();
            end.append_text = String::new();
        }
        values.instruction_keys[0].shortcut = KEYS_OF_A[1].to_string();
        values.instruction_keys[0].append_text = name.to_string();
    };
    let mut of_a = ProfileValues::from_settings(&settings);
    let mut of_b = of_a.clone();
    keys(&mut of_a, KEYS_OF_A[0], " by a");
    let there = b == B::Elsewhere;
    keys(
        &mut of_b,
        [KEYS_OF_A, KEYS_OF_B][usize::from(there)][0],
        " by b",
    );
    let mut on_return = of_b.end_keys[0].clone();
    (on_return.id, on_return.shortcut) = ("return".to_string(), "return".to_string());
    on_return.append_text = " returned".to_string();
    of_b.end_keys.push(on_return);
    match b {
        B::All | B::Elsewhere => {}
        B::NoHold => of_b.hold_keys.clear(),
        B::OnlyEnds => {
            of_b.start_keys.clear();
            of_b.hold_keys.clear();
        }
        B::Never => {
            of_b.hold_keys.clear();
            of_b.post_process_mode = PostProcessMode::Never;
        }
    }
    of_b.workflow = None;
    of_b.apply_to(&mut settings);
    let mut settings = as_held(settings);
    let mut a = danywhere_core::profiles::profile_for_test(&settings, A, "A", |values| {
        values.start_keys = of_a.start_keys.clone();
        values.hold_keys = of_a.hold_keys.clone();
        values.end_keys = of_a.end_keys.clone();
        values.instruction_keys = of_a.instruction_keys.clone();
        values.post_process_mode = PostProcessMode::WithInstructionKey;
        if own_ids {
            let ends = values.hold_keys.iter_mut().chain(&mut values.end_keys);
            let ids = ends.chain(&mut values.instruction_keys);
            let ids = ids.map(|key| &mut key.id);
            for id in ids.chain(values.start_keys.iter_mut().map(|key| &mut key.id)) {
                id.push_str("_a");
            }
        }
    });
    a.apps = vec![A_APP.to_string()];
    settings.profiles.push(a);
    stored::settle(&mut settings, KeyPlatform::current(), None);
    settings
}

/// What goes into the application, and what History has as the instruction.
fn dictated(b: B, own_ids: bool, way: Instructs) -> String {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(script(tone(SAMPLES), tone(8_000), SAID));
    let side = Arc::new(Side {
        front: Mutex::new(A_APP),
        held: HeldKey::default(),
        workflows: KeptWorkflows::new(),
        current: CurrentDictation::default(),
        offered: Mutex::new(None),
        settings: two_profiles(&url, b, own_ids),
    });
    let coordinator = TranscriptionCoordinator::with_runner(App {
        side: Arc::clone(&side),
        ports: ports.clone(),
        slot: slot(),
        ended: None,
    });
    let records = || coordinator.phase().records_shown();
    let long = || std::thread::sleep(HOLD * 2);
    let heard_by = |keys: &str| {
        let (now, _, layer) = side.keys();
        let workflows = &side.workflows;
        let registered =
            crate::shortcut::profile_sync::desired_in(&now, &layer, records(), true, workflows);
        let mut registered = registered.into_values();
        let heard = registered.find(|one| same_press(&one.current_binding, keys))?;
        Some(heard.id)
    };
    // A press nobody took goes to the application in front, and so does its release.
    let edge = |binding: &Option<String>, keys: &str, down: bool| {
        let now = Instant::now();
        let Some(binding) = binding else { return };
        match instruction_id_of(binding) {
            Some(id) => coordinator.send_instruction_key(id, keys, down, HOLD, now),
            None => match end_id_of(binding) {
                Some(id) => coordinator.send_end_key(id, keys, down, HOLD, now),
                None => coordinator.send_input(binding, keys, down, HOLD, now),
            },
        }
    };
    let [dictates, instructs] = KEYS_OF_A;
    let dictation = heard_by(dictates);
    edge(&dictation, dictates, true);
    long();
    assert!(comes_to(&coordinator, true), "{b:?}, {way:?}: it records");
    *side.front.lock().unwrap() = B_APP;
    if !side.workflows.standing().keys_are_of(&side.keys().1) {
        coordinator.workflow_changed();
    }
    long();
    let instruction = heard_by(instructs).filter(|_| way != Instructs::Not);
    edge(&instruction, instructs, true);
    if matches!(way, Instructs::Held | Instructs::HeldLonger) {
        long();
    }
    let ups = match way {
        Instructs::HeldLonger => [(&dictation, dictates), (&instruction, instructs)],
        _ => [(&instruction, instructs), (&dictation, dictates)],
    };
    for (binding, keys) in ups {
        edge(binding, keys, false);
        long();
    }
    let runs_on = !comes_to(&coordinator, false);
    let ran_on = if runs_on { "runs on, then " } else { "" };
    if runs_on {
        let keys = match way {
            Instructs::TappedThenReturn => "return",
            _ => dictates,
        };
        let ends = heard_by(keys);
        edge(&ends, keys, true);
        edge(&ends, keys, false);
    }
    ports.expect_finished(Duration::from_secs(10), &format!("{b:?}, {way:?}"));
    let put_in = ports
        .take_events()
        .into_iter()
        .find_map(|event| match event {
            Event::Paste {
                text, append_text, ..
            } => Some(format!("{text}{append_text}")),
            _ => None,
        });
    let entry = ports.entries()[0].clone();
    assert_eq!(entry.transcription_text, "hello", "{b:?}, {way:?}");
    assert_eq!(ports.entries().len(), 1, "{b:?}, {way:?}: it ends once");
    let instruction = entry.spoken_instruction;
    format!(
        "{ran_on}{} + {}",
        put_in.unwrap_or_default(),
        instruction.unwrap_or_default()
    )
}

/// Plays `rows`, each with A's ids those of B and its own.
fn check(rows: &[(B, Instructs, &str)]) {
    if KeyPlatform::current() == KeyPlatform::Linux {
        // No instruction shortcut is registered there during a recording.
        return;
    }
    let mut wrong = Vec::new();
    for &(b, way, expected) in rows {
        for own_ids in [false, true] {
            let found = dictated(b, own_ids, way);
            if found != expected {
                wrong.push(format!("{b:?}, {way:?}, own ids {own_ids}: {found}"));
            }
        }
    }
    let (of, wrong_ones) = (rows.len() * 2, wrong.join("\n"));
    assert!(
        wrong.is_empty(),
        "{} of {of} go otherwise:\n{wrong_ones}",
        wrong.len()
    );
}

const DONE: &str = "polished + translate it into Polish";
const BY_B: &str = "polished by b + translate it into Polish";

#[test]
fn an_instruction_begins_in_another_profile_while_the_dictation_key_is_down() {
    use {Instructs::*, B::*};
    check(&[
        (All, Tapped, DONE),
        (All, Held, BY_B),
        (All, HeldLonger, BY_B),
        (NoHold, Not, "polished + "),
        (NoHold, Held, BY_B),
        (NoHold, HeldLonger, BY_B),
        (OnlyEnds, Tapped, DONE),
        (Elsewhere, Tapped, DONE),
        (Elsewhere, Held, BY_B),
        (Elsewhere, HeldLonger, BY_B),
        (Never, Held, "hello + "),
    ]);
}

/// The recording hangs on the dictation key, which only starts one in B. Letting go of it
/// ends the recording after an instruction that was tapped as well, as it did in 0.11.1.
/// Where it runs on, the dictation key and Return are tried, one each.
#[test]
fn letting_go_of_the_dictation_key_ends_an_instruction_tapped_in_another_profile() {
    use {Instructs::*, B::*};
    check(&[(NoHold, Tapped, DONE), (NoHold, TappedThenReturn, DONE)]);
}
