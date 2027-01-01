//! A dictation at the moment its recording stops, moved here from
//! `dictation_flow`'s own file when it grew past 2000 lines (AGENTS.md rule 7).

use super::ports::{Deliver, Overlay, Report, Session};
use super::Working;
use crate::dictation_snapshot::DictationSnapshot;

/// What the user sees and hears right when the recording of `snapshot`'s
/// dictation stops, before it is finished in the background; what was typed in
/// it goes nowhere where its end says so.
pub fn stopped<P: Report + Session + Deliver>(snapshot: &DictationSnapshot, ports: &P) {
    // DanyWhere: before anything that waits for this dictation may go out.
    if let Some(((since, until), typed)) = snapshot.dropped_typed().zip(ports.typed_keys()) {
        typed.drop_typed(since, until);
    }

    // Stop should give immediate visual feedback. Live streaming can keep
    // the larger panel, but it still switches from listening to a working
    // spinner while the stream finalizes. Non-streaming paths use the
    // compact transcribing pill (None no-ops in show_*).
    // DanyWhere: the dictation's profile's style; the snapshot read
    // whether a stream runs before it is finalized, so every later
    // working state targets the same overlay that was shown for this
    // transcription.
    ports.overlay(Overlay::Working {
        working: Working::Transcribing,
        streaming: snapshot.use_streaming_overlay,
    });

    // Unmute before playing audio feedback so the stop sound is audible
    ports.stop_sound();

    // DanyWhere: the end shortcut it ended with, in the profile it ends
    // with (`end_keys`, resolved in the snapshot).
    log::info!("The recording ends with end shortcut {}", snapshot.end.id);
    ports.sends_context(snapshot.with_context);
    // DanyWhere: its pill keeps the collected pieces it took from here on.
    ports.collected_context(
        snapshot.session,
        crate::collected_pill::Goes {
            text: snapshot.text_goes(),
            context: snapshot.pieces_go(),
        },
        Some(snapshot.taken_tallies()),
    );
    // DanyWhere: ➤ follows the end it took (`server_sign::told`).
    ports.text_decided(snapshot.session, snapshot.post_process);
    // DanyWhere: the window this dictation ends in, for context from
    // earlier dictations there (`dictation_context`). In the background.
    ports.begin_window_capture(&snapshot.settings);
}
