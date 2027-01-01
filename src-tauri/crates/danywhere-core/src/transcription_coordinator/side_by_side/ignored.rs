//! A press that does nothing and stays in its state, played with it and
//! without it, as a person takes it out of the state's window: what each of
//! them keeps from happening. That there is none without which nothing changes
//! says `workflow/tests/ignored_presses.rs`.

use std::sync::Arc;

use super::new::New;
use super::play::played;
use super::setups::setup;
use super::{told, Recorded, Seen, Sequence, Setup, HOLD_MS};
use crate::append_text::KeyPlatform::{self, Linux, Macos, Windows};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::AppSettings;
use crate::settings::KeyboardImplementation::{self, HandyKeys, Tauri};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::templates::Template;
use crate::workflow::tests::ignored_presses::{ignored, settings_of};
use crate::workflow::{make, stored, Action, On, Step, OTHER_KEY, REST};

const SEPARATE: Option<Template> = Some(Template::SeparateKeys);

/// `settings` with `edits` made on the page.
fn changed(mut settings: AppSettings, edits: Vec<Edit>, platform: KeyPlatform) -> AppSettings {
    let edits = Edit::Several { edits };
    stored::change_layer(&mut settings, DEFAULT_PROFILE_ID, &edits, platform).unwrap();
    stored::settle(&mut settings, platform, None);
    settings
}

/// `settings`, and the same without the presses of `keys` that do nothing.
fn with_and_without(
    settings: AppSettings,
    keys: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> [Arc<Setup>; 2] {
    let values = settings.default_values.clone().unwrap();
    let kept = make(&values, HOLD_MS, platform, library);
    let of_it = ignored(&kept.made.workflow).into_iter();
    let of_it = of_it.filter(|exit| exit.keys.as_deref() == Some(keys));
    let ids = of_it.map(|exit| exit.id.clone());
    let gone: Vec<Edit> = ids.map(|exit| Edit::RemoveExit { exit }).collect();
    assert!(!gone.is_empty(), "{keys} on {platform:?}");
    let without = changed(settings.clone(), gone, platform);
    [("with it", settings), ("without it", without)]
        .map(|(name, settings)| setup(name, platform, library, settings))
}

/// What is to be seen of `words` with it and without it, but for how a
/// recording ends.
fn seen(setups: &[Arc<Setup>; 2], words: &str) -> [Vec<&'static str>; 2] {
    let in_short = |seen: Seen| match seen {
        Seen::Begins(Recorded::Text) => "begins",
        Seen::Begins(Recorded::Secret) => "begins secretly",
        Seen::Shows => "shows",
        Seen::GoesOn => "goes on",
        Seen::Ends(_) => "ends",
        Seen::Dropped => "dropped",
        Seen::ToApp(_) => "to the app",
        other => panic!("{other:?} of {words}"),
    };
    setups.each_ref().map(|setup| {
        let sequence = Sequence {
            name: words.to_string(),
            setup: setup.clone(),
            events: told::read(words),
            at_once: false,
        };
        let moments = played::<New>(&sequence).into_iter();
        moments
            .flat_map(|moment| moment.seen)
            .map(in_short)
            .collect()
    })
}

/// The instruction's key pressed again while the instruction is spoken: the app
/// in front would get it, and ⇥ would lead on to its next field.
#[test]
fn it_keeps_its_key_from_the_app_in_front() {
    for platform in [Macos, Windows, Linux] {
        let keys = match platform {
            Linux => "ctrl+alt+shift+space",
            _ => "tab",
        };
        for library in [HandyKeys, Tauri] {
            for template in [None, Some(Template::OneKeyAsSpoken), SEPARATE] {
                let settings = settings_of(template, platform, library);
                let setups = with_and_without(settings, keys, platform, library);
                let again = format!("1500 press {keys}, 1560 release {keys}");
                let words =
                    format!("0 command toggle, 500 press {keys}, 560 release {keys}, {again}");
                assert_eq!(
                    seen(&setups, &words),
                    [
                        vec!["begins", "goes on"],
                        vec!["begins", "goes on", "to the app"]
                    ],
                    "{template:?} on {platform:?} with {library:?}"
                );
            }
        }
    }
}

/// ⌃⇧Space held, ⇥ pressed beside it and held on, Space let go of and pressed
/// again, ⌃⇧ down all the while: it counts as ⌃⇧Space, which does nothing there,
/// and not as ⌃Space, which ends the recording.
#[test]
fn it_keeps_an_end_off_while_the_modifiers_of_the_start_are_down() {
    for platform in [Macos, Windows] {
        for library in [HandyKeys, Tauri] {
            let hold = "ctrl+shift+space";
            let settings = settings_of(SEPARATE, platform, library);
            let setups = with_and_without(settings, hold, platform, library);
            let words = format!(
                "0 press {hold}, 600 press ctrl+shift+tab, 1200 release {hold}, 1500 press {hold}, 1560 release {hold}"
            );
            let [with, without] = seen(&setups, &words);
            let at = format!("{platform:?} with {library:?}: {with:?}, {without:?}");
            assert!(!with.contains(&"ends"), "{at}");
            assert!(without.contains(&"ends"), "{at}");
        }
    }
}

/// Beside a transition for any other key that drops the recording: a key that
/// starts one would count as such, drop it and begin another.
#[test]
fn it_keeps_a_start_from_counting_as_any_other_key() {
    for platform in [Macos, Windows, Linux] {
        // On Linux the key goes on to the instruction first.
        let (template, keys, first) = match platform {
            Linux => {
                let keys = "ctrl+alt+shift+space";
                (
                    None,
                    keys,
                    format!(", 500 press {keys}, 560 release {keys}"),
                )
            }
            _ => (SEPARATE, "ctrl+shift+space", String::new()),
        };
        let settings = settings_of(template, platform, Tauri);
        let values = settings.default_values.clone().unwrap();
        let kept = make(&values, HOLD_MS, platform, Tauri);
        let mut of_it = ignored(&kept.made.workflow).into_iter();
        // The first of them is out of the state with no key down.
        let from = of_it.find(|exit| exit.keys.as_deref() == Some(keys));
        let any_other = Edit::AddExit {
            from: Target::Circle(from.unwrap().from),
            on: On::Press,
            keys: Some(OTHER_KEY.to_string()),
            ms: None,
            to: Target::Circle(REST),
            steps: vec![Step::of(Action::DiscardRecording)],
            like: None,
        };
        let settings = changed(settings, vec![any_other], platform);
        let setups = with_and_without(settings, keys, platform, Tauri);
        let words = format!("0 command toggle{first}, 1500 press {keys}");
        let [with, without] = seen(&setups, &words);
        assert!(!with.contains(&"dropped"), "{platform:?}: {with:?}");
        let more = [with, vec!["dropped", "begins"]].concat();
        assert_eq!(without, more, "{platform:?}");
    }
}

/// Through the system's shortcuts a key held on is reported again and again:
/// held since before the recording ended, it would begin the next one.
#[test]
fn it_keeps_a_key_held_on_from_beginning_the_next_dictation() {
    for platform in [Macos, Windows] {
        let keys = "ctrl+shift+space";
        let settings = settings_of(SEPARATE, platform, Tauri);
        let setups = with_and_without(settings, keys, platform, Tauri);
        let words = format!(
            "0 command toggle, 1000 press {keys}, 1500 press {keys}, 1600 command toggle, 1700 finished, 1800 press {keys}, 1900 press {keys}"
        );
        assert_eq!(
            seen(&setups, &words),
            [
                vec!["begins", "ends"],
                vec!["begins", "to the app", "to the app", "ends", "begins"]
            ],
            "{platform:?}"
        );
    }
}
