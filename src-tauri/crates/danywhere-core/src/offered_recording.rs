//! "Insert" of a recording no key ends with its text where it is, as the
//! app holds it: the number of the offer that stands (the coordinator's word,
//! `transcription_coordinator::EffectRunner::insert_offered`) and what the
//! overlay does with it ([`RecordingOffer::told`]).
//!
//! With the overlay switched off the offer is the one time it shows all the
//! same, and only as long as it stands, so that the way to the text is there
//! without an icon in the tray too. Where the overlay would take the keyboard
//! from the app in front (`overlay_look::takes_the_keyboard`) it stays off
//! while a tray icon has the line, and shows only where nothing else does.
//! Whether an icon shows the system may take its time to say, so it is asked
//! once the recording runs, never before its start: a start waits for nobody.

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
    ///
    /// `tray_shows`: whether a tray icon shows, whose menu has the line
    /// "Insert"; asked only where it counts and never `before`, so where the
    /// overlay [`Overlay::takes_the_keyboard`] a start is followed by a second
    /// word with the same `turn`.
    pub fn told(
        &self,
        turn: Option<u32>,
        before: bool,
        overlay: Overlay,
        tray_shows: impl FnOnce() -> bool,
    ) -> (bool, OverlayDoes) {
        let may_be_forced =
            turn.is_some() && (!overlay.takes_the_keyboard || (!before && !tray_shows()));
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
        stand.forced = may_be_forced;
        stand.showed = !before && !overlay.has_the_recording && (overlay.on || may_be_forced);
        let does = if stand.showed {
            OverlayDoes::Show
        } else {
            OverlayDoes::Nothing
        };
        (stand.forced, does)
    }

    /// The recording shows by itself from now on, whatever it showed for.
    pub fn shows_by_itself(&self) {
        self.stand().showed = false;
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
    use crate::overlay_look::SessionLook;
    use crate::settings::{AppSettings, OverlayStyle};

    const ON: Overlay = Overlay {
        on: true,
        has_the_recording: true,
        takes_the_keyboard: false,
    };
    const OFF: Overlay = Overlay {
        on: false,
        has_the_recording: false,
        ..ON
    };

    /// The system isn't asked where the overlay takes no keyboard.
    fn not_asked() -> bool {
        panic!("asked for the tray icon")
    }

    #[test]
    fn with_the_overlay_on_an_offer_changes_nothing_about_it() {
        let offer = RecordingOffer::default();
        for before in [true, false] {
            let told = offer.told(Some(1), before, ON, not_asked);
            assert_eq!(told, (true, OverlayDoes::Nothing));
            assert_eq!(offer.stands(), Some(1));
            assert_eq!(
                offer.told(None, before, ON, not_asked),
                (false, OverlayDoes::Nothing),
                "the recording keeps it"
            );
            assert_eq!(offer.stands(), None);
        }
    }

    #[test]
    fn switched_off_it_shows_while_the_offer_stands_and_no_longer() {
        let offer = RecordingOffer::default();
        // Offered from the start: the start shows it.
        assert_eq!(
            offer.told(Some(1), true, OFF, not_asked),
            (true, OverlayDoes::Nothing)
        );
        assert_eq!(
            offer.told(None, true, OFF, not_asked),
            (false, OverlayDoes::Hide)
        );
        assert_eq!(
            offer.told(None, true, OFF, not_asked),
            (false, OverlayDoes::Nothing)
        );
        // Offered in the middle of a recording.
        assert_eq!(
            offer.told(Some(2), false, OFF, not_asked),
            (true, OverlayDoes::Show)
        );
        assert_eq!(
            offer.told(None, false, OFF, not_asked),
            (false, OverlayDoes::Hide)
        );
    }

    /// The profile in use has the overlay on, the one the start chooses for
    /// the application in front has it off: its recording shows it too.
    #[test]
    fn a_start_in_a_profile_without_the_overlay_shows_it_as_long() {
        let offer = RecordingOffer::default();
        assert_eq!(
            offer.told(Some(1), true, ON, not_asked),
            (true, OverlayDoes::Nothing)
        );
        let its_own = Overlay {
            has_the_recording: true,
            ..OFF
        };
        assert_eq!(
            offer.told(None, true, its_own, not_asked),
            (false, OverlayDoes::Hide)
        );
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
                offer.told(Some(1), before, wayland, || true),
                (false, OverlayDoes::Nothing)
            );
            assert_eq!(
                offer.told(None, before, wayland, not_asked),
                (false, OverlayDoes::Nothing)
            );
        }
        // Without one, the text would have no way at all.
        assert_eq!(
            offer.told(Some(2), false, wayland, || false),
            (true, OverlayDoes::Show)
        );
        assert_eq!(
            offer.told(None, true, wayland, not_asked),
            (false, OverlayDoes::Hide)
        );
    }

    /// The system may take half a second to say whether a tray icon shows: no
    /// start waits for it. Once the recording runs it is asked, and the
    /// overlay comes where nothing else has the line.
    #[test]
    fn a_start_never_waits_for_the_tray() {
        for on in [true, false] {
            let wayland = Overlay {
                on,
                takes_the_keyboard: true,
                ..OFF
            };
            let offer = RecordingOffer::default();
            assert_eq!(
                offer.told(Some(1), true, wayland, not_asked),
                (false, OverlayDoes::Nothing)
            );
            let runs = Overlay {
                has_the_recording: on,
                ..wayland
            };
            let shows = if on {
                OverlayDoes::Nothing
            } else {
                OverlayDoes::Show
            };
            assert_eq!(
                offer.told(Some(1), false, runs, || false),
                (true, shows),
                "switched on: {on}"
            );
            let hides = if on {
                OverlayDoes::Nothing
            } else {
                OverlayDoes::Hide
            };
            assert_eq!(offer.told(None, true, runs, not_asked), (false, hides));
        }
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
            offer.told(Some(1), false, hidden, not_asked),
            (true, OverlayDoes::Show)
        );
        assert_eq!(
            offer.told(None, true, ON, not_asked),
            (false, OverlayDoes::Hide)
        );
    }

    /// An offer as the app carries it out (`app_ports::offered_recording`,
    /// `overlay::needed`), with the overlay switched as in the profile in use
    /// and in the one a start chooses.
    struct Desk {
        offer: RecordingOffer,
        look: SessionLook,
        in_use: bool,
        chosen: bool,
        takes_the_keyboard: bool,
        tray: bool,
        shows: bool,
    }

    impl Desk {
        fn told(&mut self, turn: Option<u32>, before: bool) {
            let overlay = Overlay {
                on: self.look.switched_on(self.in_use),
                has_the_recording: self.shows,
                takes_the_keyboard: self.takes_the_keyboard,
            };
            let (needed, does) = self.offer.told(turn, before, overlay, || self.tray);
            self.look.need(needed);
            match does {
                OverlayDoes::Show => self.begin(),
                OverlayDoes::Hide => {
                    self.look.keeping(|| self.look.end());
                    self.shows = false;
                }
                OverlayDoes::Nothing => {}
            }
        }

        /// The dictation shows, with the profile the start chose.
        fn begin(&mut self) {
            let overlay_style = if self.chosen {
                OverlayStyle::Minimal
            } else {
                OverlayStyle::None
            };
            self.look.begin(&AppSettings {
                overlay_style,
                ..Default::default()
            });
            self.shows = self.look.enabled(self.in_use);
        }

        fn starts(&mut self, turn: Option<u32>) {
            if turn.is_some() {
                self.told(turn, true);
            }
            self.begin();
            let on = self.look.switched_on(self.in_use);
            if turn.is_some() && self.takes_the_keyboard && !on {
                self.told(turn, false);
            }
        }

        /// The recording ends; its work shows, and then nothing.
        fn ends(&mut self, name: &str) {
            if self.offer.stands().is_some() {
                self.told(None, true);
            }
            self.begin();
            assert_eq!(self.shows, self.chosen, "{name}: at work");
            self.look.end();
            self.shows = false;
        }

        /// What a person has while the recording runs: a way to its text where
        /// no key is one, and the overlay as they switched it otherwise.
        fn is_as_wanted(&self, name: &str) {
            if self.offer.stands().is_none() {
                assert_eq!(self.shows, self.chosen, "{name}: a key ends it");
                return;
            }
            assert!(self.shows || self.tray, "{name}: no way to the text");
            let kept_off = self.takes_the_keyboard && self.tray && !self.chosen;
            assert_eq!(self.shows, !kept_off, "{name}: offered");
        }
    }

    /// Whatever comes and goes in two recordings in a row, on every desktop.
    #[test]
    fn a_way_to_the_text_is_always_there_and_the_overlay_else_as_it_is_switched() {
        for desktop in 0..16_u32 {
            let is = |bit: u32| desktop >> bit & 1 == 1;
            // Each bit: whether an offer stands after that moment.
            for moments in 0..64_u32 {
                let mut desk = Desk {
                    offer: RecordingOffer::default(),
                    look: SessionLook::default(),
                    in_use: is(0),
                    chosen: is(1),
                    takes_the_keyboard: is(2),
                    tray: is(3),
                    shows: false,
                };
                let mut turn = 0;
                for recording in 0..2 {
                    let name = format!(
                        "on: {}, on in the profile: {}, takes the keyboard: {}, tray: {}, \
                         {moments:06b}, recording {recording}",
                        desk.in_use, desk.chosen, desk.takes_the_keyboard, desk.tray
                    );
                    for moment in 0..3 {
                        let offered = moments >> (recording * 3 + moment) & 1 == 1;
                        let stands = desk.offer.stands();
                        turn += u32::from(offered && stands.is_none());
                        let now = offered.then_some(turn);
                        if moment == 0 {
                            desk.starts(now);
                        } else if now != stands {
                            desk.told(now, false);
                        }
                        desk.is_as_wanted(&name);
                    }
                    desk.ends(&name);
                }
            }
        }
    }

    /// Let go of, a secret recording that runs on shows by itself: the offer
    /// goes and the overlay stays, unless it is switched off.
    #[test]
    fn a_recording_revealed_during_its_offer_keeps_the_overlay() {
        for (on, does) in [(true, OverlayDoes::Nothing), (false, OverlayDoes::Hide)] {
            let hidden = Overlay {
                on,
                has_the_recording: false,
                ..ON
            };
            let offer = RecordingOffer::default();
            let told = offer.told(Some(1), false, hidden, not_asked);
            assert_eq!(told, (true, OverlayDoes::Show));
            offer.shows_by_itself();
            let shown = Overlay { on, ..ON };
            assert_eq!(offer.told(None, false, shown, not_asked), (false, does));
        }
    }

    #[test]
    fn the_microphone_delivers_for_one_session() {
        let offer = RecordingOffer::default();
        assert!(!offer.ready(1));
        offer.is_ready(1);
        assert!(offer.ready(1) && !offer.ready(2));
    }
}
