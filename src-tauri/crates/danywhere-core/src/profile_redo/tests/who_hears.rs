//! Who hears a recording again that goes into an application with another profile
//! than it ended in: what that profile's page says for the same end. The server of
//! a profile gets the recording also where it was recognized on this computer
//! before: the application in front at the end chooses the profile (user,
//! 2026-11-16). Where that profile lacks the end, the recording stays here as
//! long as any box there recognizes here.

use super::*;
use crate::append_text::KeyPlatform;
use crate::model_choice::on_this_computer;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::ends::ends_a_recording;
use crate::workflow::stored::taken::testing::followed;
use crate::workflow::stored::{edit_layer, of_layer, settle};
use crate::workflow::{Action, Exit, On, Origin, Step, Workflow, REST};
use testing::{FakeRedo, RedoCall};

const MAIL: &str = "mail";
/// The key of an end that the defaults' workflow alone has; it starts there too, since
/// Linux hears no other key's end (`workflow::view::END_NOT_ON_LINUX`).
const ADDED: &str = "ctrl+f9";

/// The boxes of a profile that recognize on this computer; the others name no
/// model, so that the profile's counts, which is a server's. A profile of which
/// nothing is said follows the defaults' boxes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Here {
    None,
    /// Those of a key let go of.
    LetGo,
    Every,
    /// None, and every box of a key names Mail's server model itself.
    AtServer,
}

fn model(name: &str) -> String {
    let id = crate::catalog::app_model_id(name);
    id.expect("in the catalog").to_string()
}

/// The server's model of Mail, and that of the boxes on this computer.
fn mails() -> String {
    model("whisper-large-v3-turbo")
}

fn on_this() -> String {
    on_this_computer(&model("canary-1b-v2"))
}

fn give_boxes(settings: &mut AppSettings, layer: &str, here: Here) {
    let workflow = of_layer(settings, layer).expect("its workflow");
    let workflow = Workflow::from_json(workflow).expect("it reads");
    let named = |exit: &&Exit| match here {
        Here::None => false,
        Here::LetGo => exit.on == On::Release,
        Here::Every | Here::AtServer => exit.on != On::Command,
    };
    let ends = workflow.exits.iter().filter(|exit| ends_a_recording(exit));
    let edits = ends.filter(named).map(|exit| {
        let mut steps = exit.steps.clone();
        for step in steps.iter_mut() {
            if step.action == Action::Recognize {
                let model = if here == Here::AtServer {
                    mails()
                } else {
                    on_this()
                };
                let own = ("selected_model".to_string(), model.into());
                step.values.extend([own]);
            }
        }
        let exit = exit.id.clone();
        Edit::SetStepsOfEnd { exit, steps }
    });
    let edits: Vec<Edit> = edits.collect();
    if !edits.is_empty() {
        let edit = Edit::Several { edits };
        edit_layer(settings, layer, &edit, KeyPlatform::current()).expect("the page takes it");
    }
}

/// The defaults with the boxes `here`, and Mail with `there`; each names a server's
/// model of its own.
fn two(here: Here, there: Here) -> AppSettings {
    let mut settings = crate::settings::load(&crate::settings::testing::MemoryFile::default());
    let own = model("parakeet-ultra");
    settings.selected_model = own.clone();
    let held = settings.default_values.as_mut().expect("the defaults");
    held.selected_model = own;
    let mut mail = crate::profiles::profile_for_test(&settings, MAIL, "Mail", |values| {
        values.selected_model = mails();
    });
    mail.apps = strings(&["com.apple.mail"]);
    settings.profiles.push(mail);
    settings.profile_auto_by_app = true;
    let platform = KeyPlatform::current();
    settle(&mut settings, platform, None);
    give_boxes(&mut settings, DEFAULT_PROFILE_ID, here);
    give_boxes(&mut settings, MAIL, there);
    settle(&mut settings, platform, None);
    let held = settings.default_values.clone();
    crate::app_profiles::with_values(&settings, held.as_ref())
}

/// [`two`], and one more end in the defaults' workflow alone, on [`ADDED`], which
/// post-processes and names no speech model.
fn two_and_an_end(there: Here) -> AppSettings {
    let mut settings = two(Here::None, there);
    let workflow = of_layer(&settings, DEFAULT_PROFILE_ID).expect("its workflow");
    let exits = Workflow::from_json(workflow).expect("it reads").exits;
    let mut ends = exits.iter().filter(|exit| ends_a_recording(exit));
    let like = ends.find(|exit| exit.on == On::Press).expect("an end");
    let mut steps = like.steps.clone();
    if !steps.iter().any(|step| step.action == Action::PostProcess) {
        let at = steps
            .iter()
            .position(|step| step.action == Action::Recognize);
        steps.insert(
            at.expect("it recognizes") + 1,
            Step::of(Action::PostProcess),
        );
    }
    let pressed = |[from, to]: [u32; 2], steps| Edit::AddExit {
        from: Target::Circle(from),
        on: On::Press,
        keys: Some(ADDED.to_string()),
        ms: None,
        to: Target::Circle(to),
        steps,
        like: None,
    };
    let starts = vec![Step::of(Action::StartRecording)];
    let edits = vec![
        pressed([REST, like.from], starts),
        pressed([like.from, REST], steps),
    ];
    let platform = KeyPlatform::current();
    let add = Edit::Several { edits };
    edit_layer(&mut settings, DEFAULT_PROFILE_ID, &add, platform).expect("they are added");
    settle(&mut settings, platform, None);
    let held = settings.default_values.clone();
    crate::app_profiles::with_values(&settings, held.as_ref())
}

/// What a dictation in the defaults remembers that ended `on` that, `spoken` with
/// an instruction or without.
fn made(settings: &AppSettings, on: On, spoken: bool) -> MadeWith {
    made_by(settings, |exit| exit.on == on, spoken)
}

/// [`made`], ended by the first transition that is `it`.
fn made_by(settings: &AppSettings, it: impl Fn(&Exit) -> bool, spoken: bool) -> MadeWith {
    let followed = followed(settings);
    let made = &followed.kept.made;
    let exits = &made.workflow.exits;
    let begins = |exit: &&Exit| {
        let mut steps = exit.steps.iter();
        steps.any(|step| step.action == Action::StartInstruction)
    };
    let mut instruction: Vec<u32> = exits.iter().filter(begins).map(|exit| exit.to).collect();
    // And where it goes on: on Linux a press ends only once the instruction's key is up.
    let goes_on = |states: &[u32]| {
        let mut on = exits.iter().filter(|exit| states.contains(&exit.from));
        on.find_map(|exit| Some(exit.to).filter(|to| *to != REST && !states.contains(to)))
    };
    while let Some(state) = goes_on(&instruction) {
        instruction.push(state);
    }
    let taken = exits.iter().find_map(|exit| {
        let it = it(exit) && ends_a_recording(exit);
        match made.origins.get(&exit.id) {
            Some(Origin::Ends(end)) if it && instruction.contains(&exit.from) == spoken => {
                Some((end.clone(), exit.id.clone()))
            }
            _ => None,
        }
    });
    let (end, exit) = taken.expect("an end");
    ended_as(settings, &end, Some((followed.clone(), exit)), spoken)
}

/// [`made`], ended as `end`, through the transition `ended` where it took one.
fn ended_as(
    settings: &AppSettings,
    end: &EndChoice,
    ended: Option<(crate::workflow::Followed, String)>,
    spoken: bool,
) -> MadeWith {
    let inputs = crate::dictation_snapshot::SnapshotInputs {
        stored: settings,
        own_profile: None,
        end,
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    };
    let snapshot = crate::dictation_snapshot::build_at_end(inputs, ended, None, spoken);
    let snapshot = match spoken {
        true => snapshot.with_spoken_instruction(false),
        false => snapshot,
    };
    snapshot.made_with(1)
}

/// Every key's box names a server's model, and the profile another one: a command and
/// the overlay's button ask for the box's, since they stand for its key; an end that
/// nobody chose stands for none and asks for the profile's.
#[test]
fn a_command_asks_the_server_for_the_model_its_key_s_box_names() {
    let settings = two(Here::AtServer, Here::None);
    let without_a_box = |end| ended_as(&settings, &end, None, false);
    let own = settings.selected_model.clone();
    for (made, said, why) in [
        (made(&settings, On::Press, false), mails(), "pressed"),
        (made(&settings, On::Command, false), mails(), "a command"),
        (without_a_box(EndChoice::InsertOnly), mails(), "the button"),
        (without_a_box(EndChoice::AsSpoken), own, "nobody chose it"),
    ] {
        assert_eq!(made.values.selected_model, said, "{why}");
    }
}

/// Mail itself recognizes here, and every key's box there names a server's model: the
/// box of the end counts, and a command, which names none, stays here.
#[test]
fn a_recording_goes_to_the_server_a_box_of_the_profile_in_front_names() {
    let mut settings = two(Here::None, Here::AtServer);
    settings.profiles[0].values.selected_model = on_this();
    for (on, said) in [
        (On::Press, mails()),
        (On::Release, mails()),
        (On::Command, on_this()),
    ] {
        let why = format!("{on:?}");
        let made = made(&settings, on, false);
        let mut e = entry(vec![transcription("hallo")]);
        e.id = made.entry_id;
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
        let heard = ports.take().into_iter();
        let heard: Vec<_> = heard
            .filter(|call| matches!(call, RedoCall::Transcribe(_)))
            .collect();
        assert_eq!(heard, [RedoCall::Transcribe(said)], "{why}");
    }
}

/// The same profile, chosen by the application in front: nothing is heard again, at
/// the end of the dictation or as its text goes in later ("Paste Last Transcript"
/// and the service), where every box of a key recognizes here.
#[test]
fn a_recording_that_stayed_here_goes_to_no_server_as_it_goes_in_in_the_same_profile() {
    let settings = two(Here::Every, Here::None);
    let mut wrong = Vec::new();
    for (made, why) in [
        (made(&settings, On::Press, false), "pressed"),
        (made(&settings, On::Release, false), "let go of"),
        (made(&settings, On::Command, false), "a command"),
        (
            ended_as(&settings, &EndChoice::InsertOnly, None, false),
            "the button",
        ),
        (
            ended_as(&settings, &EndChoice::AsSpoken, None, false),
            "the microphone closed by itself",
        ),
    ] {
        let first = made.values.selected_model.clone();
        let mut e = entry(vec![transcription("hallo")]);
        e.id = made.entry_id;
        for later in [false, true] {
            let front = Some("com.example.editor");
            let ports = FakeRedo::new(settings.clone(), front, Some(made.clone()));
            let insert = match later {
                true => for_insert_outside_dictation(&ports, &e),
                false => for_insert(&ports, &e, &settings, &|_| {}),
            };
            assert!(!insert.expect("choosing").other_profile, "{why}");
            let again: Vec<_> = ports
                .take()
                .into_iter()
                .filter(|call| matches!(call, RedoCall::Transcribe(_)))
                .collect();
            if first != on_this() || !again.is_empty() {
                wrong.push(format!("{why}, later {later}: {first}, then {again:?}"));
            }
        }
    }
    let no = wrong.len();
    assert!(wrong.is_empty(), "{no} of 10:\n{}", wrong.join("\n"));
}

#[rustfmt::skip]
#[test]
fn a_recording_heard_again_for_the_profile_in_front_goes_where_that_one_s_page_says() {
    use Here::*;
    let server = mails();
    let here = on_this();
    let rows = [
        (Every, AtServer, On::Press, false, &server, "recognized here, Mail's page names its server"),
        (None, Every, On::Press, false, &here, "every box of Mail is here: pressed"),
        (None, Every, On::Release, false, &here, "every box of Mail is here: let go of"),
        (None, Every, On::Press, true, &here, "every box of Mail is here: with an instruction"),
        (None, Every, On::Command, false, &here, "every box of Mail is here: a command"),
        (None, LetGo, On::Release, false, &here, "only letting go is here in Mail: let go of"),
        (None, LetGo, On::Press, false, &server, "only letting go is here in Mail: pressed"),
    ];
    let mut wrong = Vec::new();
    for (first, mail, on, spoken, said, why) in rows {
        let settings = two(first, mail);
        let made = made(&settings, on, spoken);
        let mut e = entry(vec![transcription("hallo")]);
        (e.id, e.spoken_instruction) = (made.entry_id, spoken.then(|| "kurz".to_string()));
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
        assert!(insert.other_profile, "{why}");
        let calls = ports.take().into_iter();
        let heard: Vec<String> = calls
            .filter_map(|call| match call {
                RedoCall::Transcribe(model) => Some(model),
                _ => Option::None,
            })
            .collect();
        if heard != [said.clone()] {
            wrong.push(format!("{why}: {heard:?}, not {said}"));
        }
    }
    assert!(wrong.is_empty(), "{} of 7:\n{}", wrong.len(), wrong.join("\n"));
}

/// A recording whose end Mail's workflow hasn't, where every box of Mail
/// recognizes here, where only letting go does and the first end key asks the
/// server, and where none does. Whatever hears it, the text is post-processed and
/// goes in as its dictation's own end said.
#[test]
fn a_recording_whose_end_the_profile_in_front_lacks_stays_here_where_any_box_there_does() {
    let mut wrong = Vec::new();
    let mut rest = Vec::new();
    for (mail, said) in [
        (Here::Every, on_this()),
        (Here::LetGo, on_this()),
        (Here::AtServer, mails()),
    ] {
        let settings = two_and_an_end(mail);
        let added = |exit: &Exit| exit.keys.as_deref() == Some(ADDED);
        let made = made_by(&settings, added, false);
        assert!(matches!(made.choice, Some(EndChoice::OfBox(_))), "{mail:?}");
        let mut e = entry(vec![transcription("hallo")]);
        e.id = made.entry_id;
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
        assert!(insert.other_profile, "{mail:?}");
        let (heard, others): (Vec<_>, Vec<_>) = ports
            .take()
            .into_iter()
            .partition(|call| matches!(call, RedoCall::Transcribe(_)));
        if heard != [RedoCall::Transcribe(said.clone())] {
            wrong.push(format!("{mail:?}: {heard:?}, not {said}"));
        }
        let asks = |call: &RedoCall| {
            matches!(
                call,
                RedoCall::PostProcess {
                    post_process: true,
                    ..
                }
            )
        };
        assert!(others.iter().any(asks), "{mail:?}: {others:?}");
        rest.push((others, insert.end, insert.carried, insert.text));
    }
    assert!(
        wrong.is_empty(),
        "{} of 3:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert_eq!(rest[0], rest[2], "nothing but the model");
    assert_eq!(rest[1], rest[2], "nothing but the model");
}
