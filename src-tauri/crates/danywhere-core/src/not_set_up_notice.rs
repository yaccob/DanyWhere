//! DanyWhere: how often a dictation says that post-processing isn't set up
//! (user, 2026-12-16). A new installation's end post-processes
//! (`end_keys::factory_end_keys_on`), so without this every tapped
//! dictation of somebody who never set post-processing up would end with
//! the notice "Post-processing not set up". It says so once
//! (`AppSettings::not_set_up_told`, set by the dictation flow when it
//! raises that notice); from then on a dictation that asks for
//! post-processing only through the factory end's box goes in as dictated,
//! without asking anybody and without a notice, while one with an
//! instruction still says it: an instruction that came to nothing is never
//! lost in silence. An end of the person's own with the box, and every end
//! of an installation from before, says it each time, as before. During
//! the first setup ("Try it", before the screen that sets post-processing
//! up) a press says nothing and isn't counted: the first press after it
//! says it.

use crate::post_process_failure::FailureReason;
use crate::post_process_place::ServerPostProcessing;
use crate::settings::{AppSettings, PostProcessMode};

/// Whether a dictation with `settings` (the values of the profile it ends
/// with) that ends with the end of id `end_id` and asks for post-processing
/// goes in as dictated without a word: it asks only through the box of a
/// new installation's end (`end_keys::PRESS_ID`; no instruction shortcut,
/// `instruction_key`, and the mode "On Request"), the notice was told
/// before or the first setup isn't finished yet, the setup of
/// post-processing was never finished and nothing but this computer would
/// post-process it (no server is to). The end that only inserts asks
/// through the first end shortcut's exit (`workflow::stored::no_exit`),
/// so it is as quiet as that one.
pub fn stays_quiet(settings: &AppSettings, instruction_key: bool, end_id: &str) -> bool {
    let first = settings.end_keys.first().map(|end| end.id.as_str());
    let asks_through = match end_id {
        crate::end_keys::INSERT_ONLY_ID => first,
        own => Some(own),
    };
    !instruction_key
        && asks_through == Some(crate::end_keys::PRESS_ID)
        && settings.post_process_mode == PostProcessMode::WithInstructionKey
        && (settings.not_set_up_told || !settings.onboarding_completed)
        && settings.server_post_processing == ServerPostProcessing::Off
        && crate::post_process_setup::missing_reason(settings) == Some(FailureReason::NotSetUp)
}

/// Whether a dictation's post-processing that failed for `reason` tells
/// the person that it isn't set up, so the flow notes it
/// (`AppSettings::not_set_up_told`).
pub fn tells(reason: &FailureReason) -> bool {
    *reason == FailureReason::NotSetUp
}

/// Notes in `settings` that the notice was told; `false` when it was
/// already, so the settings need no write.
pub fn note_told(settings: &mut AppSettings) -> bool {
    !std::mem::replace(&mut settings.not_set_up_told, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    const PRESS: &str = crate::end_keys::PRESS_ID;

    /// A new installation once its first setup is finished.
    fn new_installation() -> AppSettings {
        AppSettings {
            onboarding_completed: true,
            ..get_default_settings()
        }
    }

    #[test]
    fn during_the_first_setup_a_press_says_nothing() {
        let mut settings = new_installation();
        settings.onboarding_completed = false;
        assert!(stays_quiet(&settings, false, PRESS));
        assert!(
            !stays_quiet(&settings, true, PRESS),
            "an instruction says it"
        );
    }

    #[test]
    fn an_end_of_ones_own_or_of_before_says_it_every_time() {
        let mut settings = new_installation();
        settings.not_set_up_told = true;
        assert!(stays_quiet(&settings, false, PRESS));
        for end in [
            "end_1795307930035",
            crate::end_keys::PLAIN_ID,
            "post_process",
        ] {
            assert!(!stays_quiet(&settings, false, end), "{end}");
        }
    }

    #[test]
    fn a_new_installation_says_it_once() {
        let mut settings = new_installation();
        assert!(
            !stays_quiet(&settings, false, PRESS),
            "the first time it says it"
        );
        settings.not_set_up_told = true;
        assert!(stays_quiet(&settings, false, PRESS));
    }

    #[test]
    fn an_instruction_always_says_it() {
        let mut settings = new_installation();
        settings.not_set_up_told = true;
        assert!(!stays_quiet(&settings, true, PRESS));
    }

    #[test]
    fn once_set_up_or_with_a_missing_part_it_isnt_quiet() {
        let mut settings = new_installation();
        settings.not_set_up_told = true;
        // The setup was finished and a part went missing since: the notice
        // names that part every time, as before.
        settings.post_process_setup.finished = true;
        assert_ne!(
            crate::post_process_setup::missing_reason(&settings),
            Some(FailureReason::NotSetUp)
        );
        assert!(!stays_quiet(&settings, false, PRESS));
    }

    #[test]
    fn always_and_a_server_that_post_processes_decide_alone() {
        let mut settings = new_installation();
        settings.not_set_up_told = true;
        settings.post_process_mode = PostProcessMode::Always;
        assert!(!stays_quiet(&settings, false, PRESS));
        settings.post_process_mode = PostProcessMode::WithInstructionKey;
        settings.server_post_processing = ServerPostProcessing::Model {
            id: "gemma".to_string(),
        };
        assert!(!stays_quiet(&settings, false, PRESS));
    }

    #[test]
    fn it_is_noted_once() {
        let mut settings = new_installation();
        assert!(note_told(&mut settings));
        assert!(settings.not_set_up_told);
        assert!(!note_told(&mut settings));
    }

    #[test]
    fn only_not_set_up_is_told() {
        assert!(tells(&FailureReason::NotSetUp));
        assert!(!tells(&FailureReason::NoApiKey));
        assert!(!tells(&FailureReason::Timeout));
    }
}
