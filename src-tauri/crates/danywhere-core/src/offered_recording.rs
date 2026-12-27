//! "Insert" of a recording no key ends with its text where it is, as the
//! app holds it: the number of the offer that stands (the coordinator's word,
//! `transcription_coordinator::EffectRunner::insert_offered`) and what the
//! overlay does with it ([`RecordingOffer::told`]).
//!
//! With the overlay switched off the offer is the one time it shows all the
//! same, and only as long as it stands, so that the way to the text is there
//! without an icon in the tray too. Where the overlay would take the keyboard
//! from the app in front (`overlay_look::takes_the_keyboard`) it stays off
//! while a tray icon has the line, and shows only where nothing else does
//! ([`Overlay::may_be_forced`]).

use std::sync::{Mutex, MutexGuard, PoisonError};

/// The overlay as an offer finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overlay {
    /// It is switched on for the dictation.
    pub on: bool,
    /// The recording shows on it, or a notice that gives it back.
    pub has_the_recording: bool,
    /// It takes the keyboard from the app in front while it shows.
    pub takes_the_keyboard: bool,
    /// A tray icon shows, whose menu has the line "Insert".
    pub tray_shows: bool,
}

impl Overlay {
    /// Whether an offer shows it though it is switched off.
    pub fn may_be_forced(self) -> bool {
        !self.takes_the_keyboard || !self.tray_shows
    }
}

/// What the overlay does where an offer comes or goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayDoes {
    /// It stays as it is.
    Nothing,
    /// It shows the recording that runs.
    Show,
    /// It hides; what the dictation shows next follows its profile again.
    Hide,
}

/// The offer that stands. One per app, in `DictationState`.
#[derive(Debug, Default)]
pub struct RecordingOffer(Mutex<Stand>);

#[derive(Debug, Default)]
struct Stand {
    turn: Option<u32>,
    /// The recording showed nothing by itself, and shows because of it.
    showed: bool,
    /// The overlay shows though it is switched off.
    forced: bool,
    /// The recording session whose microphone delivers.
    ready: Option<u64>,
}

impl RecordingOffer {
    fn stand(&self) -> MutexGuard<'_, Stand> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The number of the offer that stands.
    pub fn stands(&self) -> Option<u32> {
        self.stand().turn
    }

    /// The coordinator's word: `turn` is offered from now on, or nothing.
    /// `before`: the start or the end it belongs to is still to be carried
    /// out, so a start shows the recording by itself, with the profile it
    /// chooses then, whose overlay may be off though this one is on. Whether
    /// the overlay is needed though it is switched off, and what it does now.
    pub fn told(&self, turn: Option<u32>, before: bool, overlay: Overlay) -> (bool, OverlayDoes) {
        let mut stand = self.stand();
        stand.turn = turn;
        if turn.is_none() {
            let showed = std::mem::take(&mut stand.showed);
            let forced = std::mem::take(&mut stand.forced) && !overlay.on;
            let does = if showed || forced {
                OverlayDoes::Hide
            } else {
                OverlayDoes::Nothing
            };
            return (false, does);
        }
        stand.forced = overlay.may_be_forced();
        stand.showed =
            !before && !overlay.has_the_recording && (overlay.on || overlay.may_be_forced());
        let does = if stand.showed {
            OverlayDoes::Show
        } else {
            OverlayDoes::Nothing
        };
        (stand.forced, does)
    }

    /// The microphone of recording session `session` delivers.
    pub fn is_ready(&self, session: u64) {
        self.stand().ready = Some(session);
    }

    /// Whether the microphone of `session` delivers already.
    pub fn ready(&self, session: u64) -> bool {
        self.stand().ready == Some(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Overlay = Overlay {
        on: true,
        has_the_recording: true,
        takes_the_keyboard: false,
        tray_shows: true,
    };
    const OFF: Overlay = Overlay {
        on: false,
        has_the_recording: false,
        ..ON
    };

    #[test]
    fn with_the_overlay_on_an_offer_changes_nothing_about_it() {
        let offer = RecordingOffer::default();
        for before in [true, false] {
            let told = offer.told(Some(1), before, ON);
            assert_eq!(told, (true, OverlayDoes::Nothing));
            assert_eq!(offer.stands(), Some(1));
            assert_eq!(
                offer.told(None, before, ON),
                (false, OverlayDoes::Nothing),
                "the recording keeps it"
            );
            assert_eq!(offer.stands(), None);
        }
    }

    #[test]
    fn switched_off_it_shows_while_the_offer_stands_and_no_longer() {
        for tray_shows in [true, false] {
            let off = Overlay { tray_shows, ..OFF };
            let offer = RecordingOffer::default();
            // Offered from the start: the start shows it.
            assert_eq!(offer.told(Some(1), true, off), (true, OverlayDoes::Nothing));
            assert_eq!(offer.told(None, true, off), (false, OverlayDoes::Hide));
            assert_eq!(offer.told(None, true, off), (false, OverlayDoes::Nothing));
            // Offered in the middle of a recording.
            assert_eq!(offer.told(Some(2), false, off), (true, OverlayDoes::Show));
            assert_eq!(offer.told(None, false, off), (false, OverlayDoes::Hide));
        }
    }

    /// The profile in use has the overlay on, the one the start chooses for
    /// the application in front has it off: its recording shows it too.
    #[test]
    fn a_start_in_a_profile_without_the_overlay_shows_it_as_long() {
        let offer = RecordingOffer::default();
        assert_eq!(offer.told(Some(1), true, ON), (true, OverlayDoes::Nothing));
        let its_own = Overlay {
            has_the_recording: true,
            ..OFF
        };
        assert_eq!(offer.told(None, true, its_own), (false, OverlayDoes::Hide));
    }

    #[test]
    fn it_never_takes_the_keyboard_where_the_tray_has_the_line() {
        let wayland = Overlay {
            takes_the_keyboard: true,
            ..OFF
        };
        let offer = RecordingOffer::default();
        for before in [true, false] {
            assert_eq!(
                offer.told(Some(1), before, wayland),
                (false, OverlayDoes::Nothing)
            );
            assert_eq!(
                offer.told(None, before, wayland),
                (false, OverlayDoes::Nothing)
            );
        }
        // Without one, the text would have no way at all.
        let alone = Overlay {
            tray_shows: false,
            ..wayland
        };
        assert_eq!(offer.told(Some(2), false, alone), (true, OverlayDoes::Show));
    }

    /// A secret recording held on purpose shows nothing by itself, though
    /// the overlay is on.
    #[test]
    fn a_recording_nothing_shows_takes_the_overlay_for_its_offer() {
        let hidden = Overlay {
            has_the_recording: false,
            ..ON
        };
        let offer = RecordingOffer::default();
        assert_eq!(
            offer.told(Some(1), false, hidden),
            (true, OverlayDoes::Show)
        );
        assert_eq!(offer.told(None, true, ON), (false, OverlayDoes::Hide));
    }

    #[test]
    fn the_microphone_delivers_for_one_session() {
        let offer = RecordingOffer::default();
        assert!(!offer.ready(1));
        offer.is_ready(1);
        assert!(offer.ready(1) && !offer.ready(2));
    }
}
