//! DanyWhere: a new installation's dictation as a whole, on each system
//! (user, 2026-12-16): the start combination pressed again post-processes,
//! held and let go it inserts at once, an instruction shortcut during the
//! recording post-processes; without post-processing set up, a press says
//! so once and then inserts as dictated, while an instruction says it
//! every time (`danywhere_core::not_set_up_notice`).

use super::*;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::end_keys::PRESS_ID;
use danywhere_core::settings::{get_default_settings_for, SystemFacts};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

/// A new installation on `platform`, as it comes once the first setup is
/// finished.
fn fresh(platform: KeyPlatform) -> AppSettings {
    AppSettings {
        onboarding_completed: true,
        ..get_default_settings_for(&SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        })
    }
}

/// [`fresh`] with post-processing set up as the setup leaves it, against
/// `base_url`.
fn set_up(platform: KeyPlatform, base_url: &str) -> AppSettings {
    let mut settings = fresh(platform);
    let provider = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == settings.post_process_provider_id)
        .expect("the default provider exists");
    provider.base_url = base_url.to_string();
    provider.supports_structured_output = false;
    let provider_id = provider.id.clone();
    settings
        .post_process_models
        .insert(provider_id.clone(), "model".to_string());
    settings
        .post_process_api_keys
        .insert(provider_id, "sk-test".to_string());
    settings.post_process_prompt_order =
        danywhere_core::prompt_library::default_order(&settings.post_process_prompts);
    if let Some(first) = settings.post_process_prompt_order.first_mut() {
        first.active = true;
    }
    settings.post_process_setup.finished = true;
    settings
}

/// How the recording ends: the start combination pressed again (its end
/// shortcut), or held and let go (its hold shortcut); `instruction` with
/// the instruction shortcut pressed during it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ended {
    Pressed,
    Held,
}

fn choice(settings: &AppSettings, ended: Ended, instruction: bool) -> EndChoice {
    let end = match ended {
        Ended::Pressed => EndChoice::Key(PRESS_ID.to_string()),
        Ended::Held => EndChoice::Held(settings.hold_keys[0].id.clone()),
    };
    if instruction {
        end.with_instruction_key()
    } else {
        end
    }
}

/// What a dictation with `settings` ended so did: whether it asked for
/// post-processing, what it pasted, which notices it raised and whether it
/// noted that the notice "not set up" was told.
struct Outcome {
    asked: bool,
    pasted: Vec<String>,
    raised: Vec<Notice>,
    told: bool,
}

fn dictate(settings: AppSettings, ended: Ended, instruction: bool) -> Outcome {
    let end = choice(&settings, ended, instruction);
    let snapshot = snapshot_of(settings, None, end);
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let events = ports.take_events();
    Outcome {
        asked: events.iter().any(|event| {
            matches!(
                event,
                Event::PostProcess {
                    post_process: true,
                    ..
                }
            )
        }),
        pasted: events
            .iter()
            .filter_map(|event| match event {
                Event::Paste {
                    text, append_text, ..
                } => Some(format!("{text}{append_text}")),
                _ => None,
            })
            .collect(),
        raised: events
            .iter()
            .filter_map(|event| match event {
                Event::Raise(notice) | Event::RaiseWithoutOverlay(notice) => Some(notice.clone()),
                _ => None,
            })
            .collect(),
        told: events.contains(&Event::NotSetUpTold),
    }
}

/// The space a new installation's text gets after it on `platform`.
fn space(platform: KeyPlatform) -> &'static str {
    if platform == KeyPlatform::Macos {
        " "
    } else {
        ""
    }
}

fn not_set_up_raised(raised: &[Notice]) -> bool {
    raised.iter().any(|notice| {
        notice.code == NoticeCode::PostProcessFailed
            && notice
                .detail
                .as_deref()
                .is_some_and(|detail| detail.contains("\"not-set-up\""))
    })
}

#[test]
fn set_up_a_press_post_processes_and_a_hold_inserts_at_once() {
    for platform in SYSTEMS {
        let (url, _requests) = llm_server(vec![("200 OK", POLISHED); 3]);
        let pressed = dictate(set_up(platform, &url), Ended::Pressed, false);
        assert!(pressed.asked, "{platform:?}");
        assert_eq!(
            pressed.pasted,
            [format!("polished{}", space(platform))],
            "{platform:?}"
        );
        assert_eq!(pressed.raised, [], "{platform:?}");

        let held = dictate(set_up(platform, &url), Ended::Held, false);
        assert!(!held.asked, "{platform:?}");
        assert_eq!(held.pasted, [format!("hello{}", space(platform))]);
        assert_eq!(held.raised, [], "{platform:?}");

        for ended in [Ended::Pressed, Ended::Held] {
            let instructed = dictate(set_up(platform, &url), ended, true);
            assert!(instructed.asked, "{platform:?} {ended:?}");
            assert_eq!(
                instructed.pasted,
                [format!("polished{}", space(platform))],
                "{platform:?} {ended:?}"
            );
        }
    }
}

#[test]
fn not_set_up_a_press_says_so_once_and_an_instruction_every_time() {
    for platform in SYSTEMS {
        let hello = [format!("hello{}", space(platform))];

        // The first press: asks, inserts as dictated, says why, notes it.
        let first = dictate(fresh(platform), Ended::Pressed, false);
        assert!(first.asked, "{platform:?}");
        assert_eq!(first.pasted, hello, "{platform:?}");
        assert!(not_set_up_raised(&first.raised), "{:?}", first.raised);
        assert!(first.told, "{platform:?}");

        // Every press after: inserts as dictated, asks nobody, says nothing.
        let mut told = fresh(platform);
        told.not_set_up_told = true;
        let then = dictate(told.clone(), Ended::Pressed, false);
        assert!(!then.asked, "{platform:?}");
        assert_eq!(then.pasted, hello, "{platform:?}");
        assert_eq!(then.raised, [], "{platform:?}");
        assert!(!then.told, "{platform:?}");

        // A hold never asks, before the notice or after.
        for settings in [fresh(platform), told.clone()] {
            let held = dictate(settings, Ended::Held, false);
            assert!(!held.asked, "{platform:?}");
            assert_eq!(held.pasted, hello, "{platform:?}");
            assert_eq!(held.raised, [], "{platform:?}");
        }

        // During the first setup ("Try it") a press says nothing and
        // notes nothing, so the first press after it says it.
        let mut trying = fresh(platform);
        trying.onboarding_completed = false;
        let tried = dictate(trying, Ended::Pressed, false);
        assert!(!tried.asked, "{platform:?}");
        assert_eq!(tried.pasted, hello, "{platform:?}");
        assert_eq!(tried.raised, [], "{platform:?}");
        assert!(!tried.told, "{platform:?}");

        // An instruction says it every time, pressed or held.
        for ended in [Ended::Pressed, Ended::Held] {
            let instructed = dictate(told.clone(), ended, true);
            assert!(instructed.asked, "{platform:?} {ended:?}");
            assert_eq!(instructed.pasted, hello, "{platform:?} {ended:?}");
            assert!(
                not_set_up_raised(&instructed.raised),
                "{platform:?} {ended:?}: {:?}",
                instructed.raised
            );
        }
    }
}
