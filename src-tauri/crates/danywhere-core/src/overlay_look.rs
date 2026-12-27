//! DanyWhere: where the recording overlay sits and whether it shows, for the
//! dictation it shows. Position and style are profile values (P6), so a
//! dictation into an application with a profile of its own shows its pills
//! as that profile says (`app_profiles`).
//!
//! The look is taken when the dictation names its profile in the overlay
//! (`overlay::set_dictation_profile`, at its start and again when its
//! recording ends in another profile's application) and kept until the
//! overlay hides, so the notices after the dictation ("on the clipboard", a
//! failed post-processing) appear where its pills were, although the
//! dictation's profile ends before them. With the overlay switched off it
//! shows all the same, in its small form, as long as a recording needs its
//! "Insert" ([`SessionLook::need`]): no key ends that recording with its text
//! (`offered_recording`). Everything else the overlay shows
//! (a switched profile or word list) follows the settings in use.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, OverlayPosition, OverlayStyle};

/// DanyWhere: whether the overlay is an ordinary window on `platform`: on
/// Linux where it doesn't show through the compositor's layer shell
/// (`layer_shell`). Tried under sway (2026-12-07), an ordinary window took
/// the keyboard focus from a text window while the recording ran, gave it
/// back afterwards, and sat in the middle of the screen; through the layer
/// shell the focus stayed with the text window. macOS's panel and Windows'
/// window never activate. Where this holds, the factory overlay is off
/// (`settings::defaults`) and the setting says what switching it on means.
pub fn is_ordinary_window(platform: KeyPlatform, layer_shell: bool) -> bool {
    platform == KeyPlatform::Linux && !layer_shell
}

/// Whether the overlay takes the keyboard from the application in front while
/// it shows: an ordinary window ([`is_ordinary_window`]) in a Wayland session
/// (`wayland`), whose compositor doesn't ask a window whether it wants the
/// focus. Under X11 the window says that it doesn't.
pub fn takes_the_keyboard(platform: KeyPlatform, wayland: bool, layer_shell: bool) -> bool {
    wayland && is_ordinary_window(platform, layer_shell)
}

/// Where the overlay sits and how it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayLook {
    pub position: OverlayPosition,
    pub style: OverlayStyle,
}

impl OverlayLook {
    /// The look `settings` give.
    pub fn of(settings: &AppSettings) -> Self {
        Self {
            position: settings.overlay_position,
            style: settings.overlay_style,
        }
    }
}

/// The look in effect: the dictation's (`session`) while the overlay shows
/// one, else the settings in use (`in_use`, read only then).
pub fn look_in_effect(
    session: Option<OverlayLook>,
    in_use: impl FnOnce() -> OverlayLook,
) -> OverlayLook {
    session.unwrap_or_else(in_use)
}

/// Whether the overlay shows: by the dictation's style while one applies,
/// else as the settings in use say (`in_use`, the overlay's cached flag).
pub fn enabled_in_effect(session: Option<OverlayLook>, in_use: bool) -> bool {
    session.map_or(in_use, |look| look.style != OverlayStyle::None)
}

/// The look of the dictation the overlay shows; none: the settings in use.
/// The app's dictation state owns one (`dictation_state::DictationState`);
/// tests make their own.
#[derive(Default)]
pub struct SessionLook {
    look: Mutex<Option<OverlayLook>>,
    /// The overlay shows whatever the look says.
    needed: AtomicBool,
}

impl SessionLook {
    fn look(&self) -> Option<OverlayLook> {
        *self
            .look
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn set(&self, look: Option<OverlayLook>) {
        *self
            .look
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = look;
    }

    /// Whether the overlay is needed from now on, also where it is switched
    /// off: for the one way to a recording's text (`offered_recording`).
    pub fn need(&self, needed: bool) {
        self.needed.store(needed, Ordering::SeqCst);
    }

    fn is_needed(&self) -> bool {
        self.needed.load(Ordering::SeqCst)
    }

    /// Runs `hide`, which ends the look ([`Self::end`]), and keeps the
    /// dictation's look all the same: the overlay hides while its dictation
    /// goes on.
    pub fn keeping(&self, hide: impl FnOnce()) {
        let look = self.look();
        hide();
        self.set(look);
    }

    /// The dictation the overlay shows now has the values of `settings` (its
    /// profile's): its pills take their look.
    pub fn begin(&self, settings: &AppSettings) {
        self.set(Some(OverlayLook::of(settings)));
    }

    /// The overlay hid: what it shows next follows the settings in use,
    /// until a dictation names its profile again.
    pub fn end(&self) {
        self.set(None);
    }

    /// The look in effect now; `settings` reads the settings in use, only
    /// when no dictation has named its profile's look.
    pub fn current(&self, settings: impl FnOnce() -> AppSettings) -> OverlayLook {
        let look = look_in_effect(self.look(), || OverlayLook::of(&settings()));
        if self.is_needed() && look.style == OverlayStyle::None {
            return OverlayLook {
                style: OverlayStyle::Minimal,
                ..look
            };
        }
        look
    }

    /// Whether the overlay is switched on, needed or not; `in_use` as for
    /// [`Self::enabled`].
    pub fn switched_on(&self, in_use: bool) -> bool {
        enabled_in_effect(self.look(), in_use)
    }

    /// Whether the overlay shows now; `in_use` is the overlay's cached flag
    /// for the settings in use.
    pub fn enabled(&self, in_use: bool) -> bool {
        self.is_needed() || self.switched_on(in_use)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(position: OverlayPosition, style: OverlayStyle) -> OverlayLook {
        OverlayLook { position, style }
    }

    #[test]
    fn the_overlay_is_an_ordinary_window_only_on_linux_without_the_layer_shell() {
        assert!(is_ordinary_window(KeyPlatform::Linux, false));
        assert!(!is_ordinary_window(KeyPlatform::Linux, true));
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
            for layer_shell in [false, true] {
                assert!(
                    !is_ordinary_window(platform, layer_shell),
                    "{platform:?}, layer shell {layer_shell}"
                );
            }
        }
    }

    #[test]
    fn the_overlay_takes_the_keyboard_only_as_an_ordinary_window_under_wayland() {
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            for (wayland, layer_shell) in
                [(false, false), (false, true), (true, false), (true, true)]
            {
                assert_eq!(
                    takes_the_keyboard(platform, wayland, layer_shell),
                    platform == KeyPlatform::Linux && wayland && !layer_shell,
                    "{platform:?}, Wayland {wayland}, layer shell {layer_shell}"
                );
            }
        }
    }

    #[test]
    fn a_dictations_look_wins_while_the_overlay_shows_it() {
        let dictation = look(OverlayPosition::Top, OverlayStyle::Minimal);
        let in_use = look(OverlayPosition::Bottom, OverlayStyle::Live);
        assert_eq!(look_in_effect(Some(dictation), || in_use), dictation);
        assert_eq!(look_in_effect(None, || in_use), in_use);
    }

    #[test]
    fn a_dictation_with_the_overlay_shows_it_even_when_the_profile_in_use_hides_it() {
        let shown = look(OverlayPosition::Bottom, OverlayStyle::Live);
        let hidden = look(OverlayPosition::Bottom, OverlayStyle::None);
        assert!(enabled_in_effect(Some(shown), false));
        assert!(!enabled_in_effect(Some(hidden), true));
        assert!(enabled_in_effect(None, true));
        assert!(!enabled_in_effect(None, false));
    }

    #[test]
    fn the_look_is_taken_from_the_settings() {
        let settings = AppSettings {
            overlay_position: OverlayPosition::Top,
            overlay_style: OverlayStyle::Minimal,
            ..Default::default()
        };
        assert_eq!(
            OverlayLook::of(&settings),
            look(OverlayPosition::Top, OverlayStyle::Minimal)
        );
    }

    /// Switched off, it shows in its small form while it is needed, where the
    /// settings place it, and follows the dictation's own look again after.
    #[test]
    fn a_needed_overlay_shows_though_it_is_switched_off() {
        let off = AppSettings {
            overlay_position: OverlayPosition::Top,
            overlay_style: OverlayStyle::None,
            ..Default::default()
        };
        let session = SessionLook::default();
        for begun in [false, true] {
            if begun {
                session.begin(&off);
            }
            session.need(true);
            assert!(session.enabled(false) && !session.switched_on(false));
            assert_eq!(
                session.current(|| off.clone()),
                look(OverlayPosition::Top, OverlayStyle::Minimal)
            );
            session.need(false);
            assert!(!session.enabled(false));
            assert_eq!(session.current(|| off.clone()), OverlayLook::of(&off));
        }
        // Hidden while its dictation goes on: the profile in use, whose
        // overlay is on, doesn't show it.
        session.keeping(|| session.end());
        assert!(!session.enabled(true));
        // One that is on keeps its form.
        let live = AppSettings {
            overlay_style: OverlayStyle::Live,
            ..off
        };
        session.begin(&live);
        session.need(true);
        assert_eq!(session.current(|| live.clone()).style, OverlayStyle::Live);
    }

    #[test]
    fn two_owners_keep_their_own_dictation_look() {
        let dictation = AppSettings {
            overlay_position: OverlayPosition::Top,
            overlay_style: OverlayStyle::Minimal,
            ..Default::default()
        };
        let in_use = AppSettings {
            overlay_position: OverlayPosition::Bottom,
            overlay_style: OverlayStyle::None,
            ..Default::default()
        };
        let one = SessionLook::default();
        let other = SessionLook::default();
        one.begin(&dictation);
        assert_eq!(one.current(|| in_use.clone()), OverlayLook::of(&dictation));
        assert_eq!(
            other.current(|| in_use.clone()),
            OverlayLook::of(&in_use),
            "the other owner follows the settings in use"
        );
        assert!(!other.enabled(false), "the other owner shows no dictation");
        one.end();
        assert_eq!(one.current(|| in_use.clone()), OverlayLook::of(&in_use));
    }
}
