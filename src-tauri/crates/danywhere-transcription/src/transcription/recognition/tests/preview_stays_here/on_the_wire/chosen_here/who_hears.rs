//! Who hears a dictation in a workflow whose boxes name the speech model of
//! this computer, over the wire: the page gives it to the boxes, a recording is
//! spoken and ends through each exit of the workflow in turn, and the bytes that
//! arrive at the server are counted. The page shows a command's name and where
//! it leads, not which model recognizes, so a command stays here where the
//! boxes do.

use super::*;
use danywhere_core::context_collection::NoCollection;
use danywhere_core::dictation_snapshot::{build_at_end, SnapshotInputs};
use danywhere_core::profile_layers::Scope;
use danywhere_core::profiles;
use danywhere_core::settings::system_platform;
use danywhere_core::workflow::{page, Action, Exit, Followed, KeptWorkflows, On, Origin, REST};

mod again;

/// What a dictation with the server's line goes by, in a new installation and
/// with the built-in end shortcuts.
fn set_up() -> [(&'static str, AppSettings); 2] {
    let factory = danywhere_core::settings::testing::MemoryFile::default();
    let factory = danywhere_core::settings::load(&factory);
    let builtin = danywhere_core::end_keys::with_builtin_ends(factory.clone());
    [("factory", factory), ("built-in ends", builtin)].map(|(name, mut settings)| {
        let line = dictation(ULTRA);
        settings.selected_model = line.selected_model;
        settings.overlay_style = line.overlay_style;
        settings.live_preview_beside_model = line.live_preview_beside_model;
        settings.long_form_chunking = line.long_form_chunking;
        settings.default_values = None;
        settings.workflow = None;
        profiles::ensure_profiles(&mut settings);
        danywhere_core::workflow::stored::settle(&mut settings, system_platform(), None);
        (name, settings)
    })
}

/// The page gives every box of a key that recognizes speech the model of this
/// computer.
fn every_key_here(settings: &mut AppSettings) {
    keys_here(settings, |_| true);
}

/// The same for the boxes of a key whose kind of transition is `which`.
fn keys_here(settings: &mut AppSettings, which: impl Fn(&str) -> bool) {
    let shown = page::editing(settings, &Scope::Defaults, system_platform());
    let boxes = shown.expect("a workflow").exits;
    let mut edits = Vec::new();
    for exit in boxes
        .into_iter()
        .filter(|exit| exit.on != "command" && which(&exit.on))
    {
        let mut steps = exit.steps;
        let recognizing = steps.as_array_mut().into_iter().flatten();
        for step in recognizing.filter(|step| step["do"] == "recognize") {
            step["values"] = serde_json::json!({ "selected_model": on_this_computer(&id(TURBO)) });
        }
        if steps.to_string().contains("selected_model") {
            edits.push(serde_json::json!({
                "op": "set_steps_of_end", "exit": exit.id, "steps": steps
            }));
        }
    }
    assert!(!edits.is_empty(), "no box recognizes speech");
    let edit = serde_json::json!({ "op": "several", "edits": edits });
    page::edit(settings, &Scope::Defaults, &edit, system_platform()).expect("the page takes it");
}

/// The settings as the app holds them while the defaults are in use.
fn in_use(settings: &AppSettings) -> AppSettings {
    let held = settings.default_values.clone();
    danywhere_core::app_profiles::with_values(settings, held.as_ref())
}

/// The states of a spoken instruction.
fn of_an_instruction(exits: &[Exit]) -> Vec<u32> {
    let begins = |exit: &Exit| {
        let mut steps = exit.steps.iter();
        steps.any(|step| step.action == Action::StartInstruction)
    };
    let mut states = Vec::new();
    loop {
        let more = exits
            .iter()
            .filter(|exit| begins(exit) || states.contains(&exit.from))
            .map(|exit| exit.to)
            .find(|to| *to != REST && !states.contains(to));
        match more {
            Some(state) => states.push(state),
            None => return states,
        }
    }
}

/// A recording spoken and ended through each exit of `settings`' workflow: the
/// exits whose dictation sent the server any sound, with how much while it was
/// spoken and how many recordings after it.
fn heard_by_the_server(settings: &AppSettings) -> Vec<String> {
    let settings = in_use(settings);
    let (platform, library) = (system_platform(), settings.keyboard_implementation);
    let followed = Followed {
        layer: settings.active_profile_id.clone(),
        kept: KeptWorkflows::default().of(&settings, platform, library),
    };
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    let made = &followed.kept.made;
    let instruction = of_an_instruction(&made.workflow.exits);
    let mut heard = Vec::new();
    let mut commands = 0;
    for exit in &made.workflow.exits {
        let Some(Origin::Ends(end)) = made.origins.get(&exit.id) else {
            continue;
        };
        commands += usize::from(exit.on == On::Command);
        let before = wire.arrived();
        wire.speak(&settings);
        wire.test.manager.cancel_stream();
        let spoken = wire.arrived();
        let inputs = SnapshotInputs {
            stored: &settings,
            own_profile: None,
            end,
            binding_id: "start_key:start",
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &NoCollection,
            recording_began_ms: 0,
        };
        let ended = Some((followed.clone(), exit.id.clone()));
        let spoken_to = instruction.contains(&exit.from);
        let mut ended = build_at_end(inputs, ended, None, spoken_to);
        if spoken_to {
            ended = ended.with_spoken_instruction(false);
        }
        let ended = ended.settings;
        let manager = &wire.test.manager;
        manager.load_wanted_model_after_current(&ended.selected_model, false);
        wire.stop(&ended).expect("a text");
        let after = wire.arrived();
        let (bytes, posted) = (spoken.0 - before.0, after.1 - before.1);
        if (bytes, posted) != (0, 0) {
            let keys = exit.keys.as_deref().unwrap_or("?");
            let way = format!("{:?} {keys} out of {}", exit.on, exit.from);
            heard.push(format!("{way}: {bytes} bytes spoken, {posted} recordings"));
        }
    }
    assert!(commands > 0, "no command ends a recording");
    heard
}

#[test]
fn no_end_sends_a_recording_out_where_every_key_s_box_recognizes_here() {
    for (name, mut settings) in set_up() {
        assert!(!heard_by_the_server(&settings).is_empty(), "{name}: before");
        every_key_here(&mut settings);
        let heard = heard_by_the_server(&settings);
        assert!(heard.is_empty(), "{name}: the server hears {heard:#?}");
    }
}
