//! DanyWhere: cancelling a dictation or discarding a dropped recording, and
//! what that clean-up does to audio (unmuting output and playing the cancel
//! sound).

use crate::sound_type::SoundType;

/// DanyWhere: what a cancel found when the coordinator took it, for the
/// executor that cleans up after it ([`super::EffectRunner::cancel`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cancelling {
    /// A recording ran, shown or secret; it is dropped, no stop follows.
    pub recording: bool,
    /// The dictation flow was working on a stopped recording; it is cut
    /// short and ends by itself.
    pub processing: bool,
    /// That flow had been cancelled before.
    pub again: bool,
    /// The flow of one or more had ended and their paste threads put the
    /// texts in, with nothing newer to be seen (`DictationPhase::Inserting`,
    /// or beside a cancelled flow that still ends or a secret recording);
    /// they are cut short where they still can be.
    pub inserting: bool,
}

impl Cancelling {
    /// Whether the cancel ends a dictation the person sees running: it
    /// sounds, and the output muted while recording comes back. A second
    /// cancel of a dictation already cancelled doesn't.
    pub fn ends_a_running_dictation(&self) -> bool {
        self.recording || (self.processing && !self.again) || self.inserting
    }

    /// Whether the windows that follow along hear `Cancelled`.
    pub(super) fn told(&self) -> bool {
        self.recording || self.processing
    }
}

/// How a clean-up came about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanUp {
    /// A cancel the person asked for, with what the coordinator found.
    Cancel(Cancelling),
    /// The coordinator dropped the recording itself (a hold shortcut
    /// alone released before the hold threshold, a step that panicked):
    /// no cancel sound.
    Discard,
}

/// What a clean-up does to audio: unmuting output muted while recording
/// and which feedback sound plays, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CleanUpAudio {
    /// Whether the output muted while recording comes back.
    pub remove_mute: bool,
    /// The feedback sound to play, if any (`Some(SoundType::Cancel)` when
    /// the person cancelled a running dictation; `None` on a discard or a
    /// cancel without a running dictation).
    pub sound: Option<SoundType>,
}

/// Decides what a clean-up does to audio: whether it unmutes output muted
/// while recording and whether it plays the cancel sound
/// ([`SoundType::Cancel`]).
///
/// A cancel the person asked for unmutes and plays [`SoundType::Cancel`]
/// when it ends a running dictation
/// ([`Cancelling::ends_a_running_dictation`]). A cancel without a running
/// dictation — or a second cancel of a dictation already cancelled while
/// processing — does neither. A discard (a hold shortcut released before
/// its hold threshold, or a coordinator step that panicked) unmutes the
/// recording it dropped without playing a sound.
pub fn clean_up_audio(how: CleanUp) -> CleanUpAudio {
    match how {
        CleanUp::Cancel(cancelling) if cancelling.ends_a_running_dictation() => CleanUpAudio {
            remove_mute: true,
            sound: Some(SoundType::Cancel),
        },
        CleanUp::Cancel(_) => CleanUpAudio {
            remove_mute: false,
            sound: None,
        },
        CleanUp::Discard => CleanUpAudio {
            remove_mute: true,
            sound: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start_keys::Roles;
    use crate::transcription_coordinator::{CoordinatorState, Effect, InputEvent};
    use std::time::{Duration, Instant};

    const START: &str = "start_key:space";
    const HOLD: &str = "hold_key:hold_space";
    const SEND: &str = "send";
    const INSTRUCTION: &str = "tab";

    fn toggle_press(at: Instant) -> InputEvent {
        InputEvent {
            binding_id: START.to_string(),
            hotkey_string: START.to_string(),
            is_pressed: true,
            hold_threshold: Duration::ZERO,
            external: None,
            received_at: at,
            roles: Roles {
                start: Some(START.to_string()),
                end: Some(SEND.to_string()),
                ..Default::default()
            },
        }
    }

    fn hold_only_edge(is_pressed: bool, hold_threshold: Duration, at: Instant) -> InputEvent {
        InputEvent {
            binding_id: HOLD.to_string(),
            hotkey_string: HOLD.to_string(),
            is_pressed,
            hold_threshold,
            external: None,
            received_at: at,
            roles: Roles {
                hold: Some(HOLD.to_string()),
                ..Default::default()
            },
        }
    }

    fn clean_up_for_effect(effect: Effect) -> CleanUp {
        match effect {
            Effect::Cancel(cancelling) => CleanUp::Cancel(cancelling),
            Effect::Discard { .. } => CleanUp::Discard,
            other => panic!("expected Cancel or Discard effect, got {other:?}"),
        }
    }

    #[test]
    fn cancel_while_recording_unmutes_and_plays_cancel_sound() {
        let audio = clean_up_audio(CleanUp::Cancel(Cancelling {
            recording: true,
            ..Default::default()
        }));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: true,
                sound: Some(SoundType::Cancel),
            }
        );
    }

    #[test]
    fn cancel_while_processing_first_time_unmutes_and_plays_cancel_sound() {
        let audio = clean_up_audio(CleanUp::Cancel(Cancelling {
            processing: true,
            again: false,
            ..Default::default()
        }));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: true,
                sound: Some(SoundType::Cancel),
            }
        );
    }

    #[test]
    fn second_cancel_while_processing_stays_silent_and_does_not_unmute() {
        let audio = clean_up_audio(CleanUp::Cancel(Cancelling {
            processing: true,
            again: true,
            ..Default::default()
        }));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: false,
                sound: None,
            }
        );
    }

    #[test]
    fn cancel_while_inserting_unmutes_and_plays_cancel_sound() {
        let audio = clean_up_audio(CleanUp::Cancel(Cancelling {
            inserting: true,
            ..Default::default()
        }));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: true,
                sound: Some(SoundType::Cancel),
            }
        );
    }

    #[test]
    fn cancel_without_running_dictation_stays_silent_and_does_not_unmute() {
        let audio = clean_up_audio(CleanUp::Cancel(Cancelling::default()));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: false,
                sound: None,
            }
        );
    }

    #[test]
    fn discard_unmutes_without_playing_cancel_sound() {
        let audio = clean_up_audio(CleanUp::Discard);
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: true,
                sound: None,
            }
        );
    }

    #[test]
    fn every_combination_of_cancelling_flags_follows_running_dictation_rule() {
        for bits in 0u8..16 {
            let cancelling = Cancelling {
                recording: (bits & 1) != 0,
                processing: (bits & 2) != 0,
                again: (bits & 4) != 0,
                inserting: (bits & 8) != 0,
            };
            let expected_running = cancelling.recording
                || (cancelling.processing && !cancelling.again)
                || cancelling.inserting;
            assert_eq!(
                cancelling.ends_a_running_dictation(),
                expected_running,
                "{cancelling:?}"
            );
            assert_eq!(
                clean_up_audio(CleanUp::Cancel(cancelling)),
                CleanUpAudio {
                    remove_mute: expected_running,
                    sound: expected_running.then_some(SoundType::Cancel),
                },
                "{cancelling:?}"
            );
        }
    }

    #[test]
    fn coordinator_cancel_during_recording_plays_cancel_sound() {
        let mut state = CoordinatorState::new();
        let t0 = Instant::now();
        assert!(state.on_input(toggle_press(t0), t0).is_some());

        let audio = clean_up_audio(clean_up_for_effect(state.on_cancel()));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: true,
                sound: Some(SoundType::Cancel),
            }
        );
    }

    #[test]
    fn coordinator_cancel_during_held_recording_plays_cancel_sound() {
        let mut state = CoordinatorState::new();
        let t0 = Instant::now();
        assert!(state
            .on_input(hold_only_edge(true, Duration::from_secs(30), t0), t0)
            .is_some());

        let audio = clean_up_audio(clean_up_for_effect(state.on_cancel()));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: true,
                sound: Some(SoundType::Cancel),
            }
        );
    }

    #[test]
    fn coordinator_cancel_during_instruction_recording_plays_cancel_sound() {
        let mut state = CoordinatorState::new();
        let t0 = Instant::now();
        assert!(state.on_input(toggle_press(t0), t0).is_some());
        assert!(state
            .on_instruction_key(
                INSTRUCTION,
                INSTRUCTION,
                true,
                t0 + Duration::from_millis(500),
                Duration::from_millis(300),
            )
            .is_some());
        state.on_instruction_result(true);

        let audio = clean_up_audio(clean_up_for_effect(state.on_cancel()));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: true,
                sound: Some(SoundType::Cancel),
            }
        );
    }

    #[test]
    fn coordinator_cancel_while_processing_sounds_once_then_stays_silent() {
        let mut state = CoordinatorState::new();
        let t0 = Instant::now();
        assert!(state.on_input(toggle_press(t0), t0).is_some());
        assert!(state.on_end_key(SEND).is_some());

        let first = clean_up_audio(clean_up_for_effect(state.on_cancel()));
        assert_eq!(
            first,
            CleanUpAudio {
                remove_mute: true,
                sound: Some(SoundType::Cancel),
            }
        );

        let second = clean_up_audio(clean_up_for_effect(state.on_cancel()));
        assert_eq!(
            second,
            CleanUpAudio {
                remove_mute: false,
                sound: None,
            }
        );
    }

    #[test]
    fn coordinator_cancel_while_inserting_sounds_once_then_stays_silent() {
        let mut state = CoordinatorState::new();
        let t0 = Instant::now();
        assert!(state.on_input(toggle_press(t0), t0).is_some());
        assert!(state.on_end_key(SEND).is_some());
        state.on_inserting();
        let _ = state.on_processing_finished();

        let first = clean_up_audio(clean_up_for_effect(state.on_cancel()));
        assert_eq!(
            first,
            CleanUpAudio {
                remove_mute: true,
                sound: Some(SoundType::Cancel),
            }
        );

        let second = clean_up_audio(clean_up_for_effect(state.on_cancel()));
        assert_eq!(
            second,
            CleanUpAudio {
                remove_mute: false,
                sound: None,
            }
        );
    }

    #[test]
    fn coordinator_cancel_while_idle_stays_silent() {
        let mut state = CoordinatorState::new();
        let audio = clean_up_audio(clean_up_for_effect(state.on_cancel()));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: false,
                sound: None,
            }
        );
    }

    #[test]
    fn coordinator_short_hold_released_too_soon_discards_without_cancel_sound() {
        let mut state = CoordinatorState::new();
        let t0 = Instant::now();
        let threshold = Duration::from_secs(30);
        assert!(state
            .on_input(hold_only_edge(true, threshold, t0), t0)
            .is_some());
        assert!(state
            .on_input(
                hold_only_edge(false, threshold, t0 + Duration::from_millis(50)),
                t0 + Duration::from_millis(50),
            )
            .is_none());
        let effect = state
            .on_grace_expired()
            .expect("short hold should discard when grace expires");
        assert!(matches!(effect, Effect::Discard { .. }), "{effect:?}");

        let audio = clean_up_audio(clean_up_for_effect(effect));
        assert_eq!(
            audio,
            CleanUpAudio {
                remove_mute: true,
                sound: None,
            }
        );
    }
}
