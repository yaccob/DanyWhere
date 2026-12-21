//! DanyWhere: what a step of the coordinator's thread tells at its end,
//! after its effects ran: a held-back recording that is a dictation now, a
//! recording that counts as tapped, and a key's edge handled.

use std::time::Instant;

use log::debug;

use super::{Command, CoordinatorState, DictationPhase, EffectRunner};

/// DanyWhere: a recording that held back its audio and is a dictation now
/// (its hold time and a release's grace passed with the key down, or it
/// locked) lets it go.
pub(super) fn let_held_back_go(runner: &mut impl EffectRunner, state: &mut CoordinatorState) {
    if state.lets_go(Instant::now()) {
        debug!("The press is a dictation: its audio may go to a server");
        runner.server_audio_may_go();
    }
}

/// DanyWhere: a recording that just locked and counts as tapped by a key
/// is told as such ([`EffectRunner::tapped`]).
pub(super) fn tell_tapped(runner: &mut impl EffectRunner, state: &CoordinatorState) {
    if let Some(binding_id) = state.tapped_binding() {
        runner.tapped(binding_id);
    }
}

/// The moment a key's edge was received, where `cmd` is one: its step ends
/// with [`tell_settled`].
pub(super) fn key_edge_of(cmd: &Command) -> Option<Instant> {
    match cmd {
        Command::Input(input) | Command::TapThrough { input, .. } => Some(input.received_at),
        _ => None,
    }
}

/// Tells the runner that the key's edge received at `received_at` was
/// handled, with whether a recording starts or runs now, shown or not:
/// "Forward typed keys" lets out what a press closed in the tap held where
/// it began nothing (`typed_keys::Keeper::on_key_settled`).
pub(super) fn tell_settled(
    runner: &mut impl EffectRunner,
    state: &CoordinatorState,
    received_at: Option<Instant>,
) {
    if let Some(received_at) = received_at {
        let recording = matches!(
            state.phase(),
            DictationPhase::Starting | DictationPhase::Recording { .. }
        );
        runner.key_edge_settled(received_at, recording);
    }
}

#[cfg(test)]
#[path = "settled_tests.rs"]
mod tests;
