//! DanyWhere: the key that holds a recording, with the profile the
//! recording began in, so that its release still reaches the dictation when
//! the application in front changes to a profile in which that key means
//! nothing (the user's decision A239, 4: a recording never stays hanging).
//! While so, the keys stay those of the profile it began in
//! ([`HeldKey::keys_settings`], asked by `shortcut::profile_sync` and by the
//! coordinator's roles), as the workflow's run stays in its workflow where
//! the other one has no circle of the same meaning (`workflow::same_state`);
//! what becomes of the text, the profile in front says
//! (`app_profiles::settle_at_end`).
//! Only the coordinator needs it: the run by the workflow's rules takes the keys
//! in front at once and asks the workflow a key was pressed in as it goes up
//! (`transcription_coordinator/by_rules/switch.rs`).
//! Where the key means something in the profile in front, nothing is kept:
//! that profile's keys apply, as before. An instruction key that cut the
//! recording holds it the same way until the dictation ends
//! ([`HeldKey::instruction_holds`]): its release sends it; tapped, it
//! locked the instruction and holds it no longer
//! ([`HeldKey::instruction_let_go`]).

use std::sync::Mutex;

use crate::profiles::ProfileValues;
use crate::settings::AppSettings;
use crate::workflow::complete::switched_on;

/// A key down that holds the recording: its combination as stored, and
/// what it is there.
#[derive(Debug, Clone)]
enum Held {
    /// The start or hold shortcut's press the recording began with.
    Start(String),
    /// The instruction key that cut the recording, as its own binding.
    Instruction(String),
}

impl Held {
    /// Whether its release reaches the dictation in `values`: a start or
    /// hold shortcut of the same press, or an instruction key of it.
    fn means_something(&self, values: &ProfileValues) -> bool {
        match self {
            Self::Start(keys) => crate::end_keys::means_something(values, keys),
            Self::Instruction(keys) => crate::end_keys::instruction_means_something(values, keys),
        }
    }
}

/// The keys that hold the recording now, and the values of the profile it
/// began in; the app keeps one, set at a held recording's start and at its
/// cut to an instruction, and let go of once it is locked (the
/// instruction key's once it is tapped), ends or goes.
#[derive(Debug, Default)]
pub struct HeldKey(
    Mutex<Option<(Vec<Held>, ProfileValues)>>,
    /// The layer (a profile's id) the values are of, where the app said
    /// ([`HeldKey::began_in`]).
    Mutex<Option<String>>,
);

impl HeldKey {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(Vec<Held>, ProfileValues)>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A recording began with `began` on a press of `keys`: where that
    /// press holds (a hold shortcut of `began` has exactly its
    /// combination), the key holds it until [`HeldKey::let_go`]; a start
    /// shortcut's alone locks it at once, and nothing is kept. Whether the
    /// key holds it. `keys` is compared exactly (`identical_press`), so it
    /// has to be the combination as the settings store it, which the
    /// shortcut handler hands over; a side written where the stored one has
    /// none would hold nothing.
    pub fn holds(&self, keys: &str, began: ProfileValues) -> bool {
        let holds = began
            .hold_keys
            .iter()
            .any(|hold| crate::key_sides::identical_press(&hold.shortcut, keys));
        *self.lock() = holds.then(|| (vec![Held::Start(keys.trim().to_string())], began));
        holds
    }

    /// The recording was cut to its instruction by the instruction key
    /// `id` of `now`, the profile whose keys apply now, as its own binding
    /// (pressed alone or with a held key's modifiers): its release sends
    /// the dictation, so it holds the recording too, until
    /// [`HeldKey::let_go`], beside a start or hold shortcut still down, with
    /// the profile the recording began in. Whether it holds it: not for an
    /// id `now` has no instruction key of.
    pub fn instruction_holds(&self, id: &str, now: ProfileValues) -> bool {
        let keys = now
            .instruction_keys
            .iter()
            .find(|key| key.id == id && !key.shortcut.trim().is_empty())
            .map(|key| key.shortcut.trim().to_string());
        let holds = keys.is_some();
        if let Some(keys) = keys {
            let held = Held::Instruction(keys);
            let mut kept = self.lock();
            match kept.as_mut() {
                Some((keys, _)) => keys.push(held),
                None => *kept = Some((vec![held], now)),
            }
        }
        holds
    }

    /// The recording was locked: its start or hold shortcut no longer holds
    /// it, an instruction key that cut it still does. Whether anything was
    /// let go of.
    pub fn locked(&self) -> bool {
        let mut kept = self.lock();
        let Some((keys, _)) = kept.as_mut() else {
            return false;
        };
        let before = keys.len();
        keys.retain(|key| matches!(key, Held::Instruction(_)));
        let changed = keys.len() != before;
        if keys.is_empty() {
            *kept = None;
        }
        changed
    }

    /// The instruction key that cut the recording was tapped: it locked the
    /// instruction and holds the recording no longer, a start or hold
    /// shortcut still down still does. Whether anything was let go of.
    pub fn instruction_let_go(&self) -> bool {
        let mut kept = self.lock();
        let Some((keys, _)) = kept.as_mut() else {
            return false;
        };
        let before = keys.len();
        keys.retain(|key| !matches!(key, Held::Instruction(_)));
        let changed = keys.len() != before;
        if keys.is_empty() {
            *kept = None;
        }
        changed
    }

    /// Whether a key holds the recording now.
    pub fn is_held(&self) -> bool {
        self.lock().is_some()
    }

    /// No key holds a recording. Whether one did.
    pub fn let_go(&self) -> bool {
        self.lock().take().is_some()
    }

    /// The recording the key holds began in layer `layer` (a profile's
    /// id): [`HeldKey::keys_layer`] names it while the key keeps that
    /// profile's keys.
    pub fn began_in(&self, layer: &str) {
        *self
            .1
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(layer.to_string());
    }

    /// The layer whose keys apply now: `layer_now`, the profile that applies
    /// now, unless a held key keeps the profile the recording began in
    /// ([`HeldKey::keys_settings`]), when that one's, where the app named it
    /// ([`HeldKey::began_in`]). So a recording's workflow and the keys it
    /// follows are of one layer (`workflow::Followed`).
    pub fn keys_layer(&self, settings_now: &AppSettings, layer_now: String) -> String {
        let held = self.lock();
        let Some((keys, _)) = held.as_ref() else {
            return layer_now;
        };
        let now = ProfileValues::from_settings(settings_now);
        if switched_on() || keys.iter().all(|key| key.means_something(&now)) {
            return layer_now;
        }
        self.1
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or(layer_now)
    }

    /// The settings the keys follow now: `settings_now`, the profile that
    /// applies now (`app_profiles::settings_now` of the `stored` settings),
    /// unless a held key means nothing in it, when the profile the
    /// recording began in stays.
    pub fn keys_settings(&self, stored: &AppSettings, settings_now: AppSettings) -> AppSettings {
        let held = self.lock();
        let Some((keys, began)) = held.as_ref() else {
            return settings_now;
        };
        let now = ProfileValues::from_settings(&settings_now);
        if switched_on() || keys.iter().all(|key| key.means_something(&now)) {
            return settings_now;
        }
        super::with_values(stored, Some(began))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcription_coordinator::DecidedBy;

    fn stored_with_mail(mail: impl FnOnce(&mut ProfileValues)) -> (AppSettings, AppSettings) {
        let facts = crate::settings::SystemFacts {
            platform: Some(crate::append_text::KeyPlatform::Macos),
            ..crate::settings::SystemFacts::default()
        };
        let mut stored = crate::settings::get_default_settings_for(&facts);
        stored.profile_auto_by_app = true;
        crate::profiles::ensure_profiles(&mut stored);
        let mut profile = crate::profiles::profile_for_test(&stored, "mail", "Mail", mail);
        profile.apps = vec!["com.apple.mail".to_string()];
        stored.profiles.push(profile);
        let in_mail = super::super::settings_now(&stored, Some("com.apple.mail"));
        (stored, in_mail)
    }

    fn holds_on(settings: &AppSettings, keys: &str) -> bool {
        crate::end_keys::means_something(&ProfileValues::from_settings(settings), keys)
    }

    #[test]
    fn a_held_key_that_means_nothing_in_front_keeps_the_keys_it_began_with() {
        let _back = DecidedBy::Coordinator.decides_here();
        let (stored, in_mail) = stored_with_mail(|values| {
            values.hold_keys.clear();
            values.start_keys[0].shortcut = "f5".to_string();
        });
        assert!(!holds_on(&in_mail, "ctrl+space"));
        let held = HeldKey::default();
        assert!(held.holds("ctrl+space", ProfileValues::from_settings(&stored)));
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert!(holds_on(&keys, "ctrl+space"), "⌃Space still holds");
        assert!(held.let_go());
        let keys = held.keys_settings(&stored, in_mail);
        assert!(
            !holds_on(&keys, "ctrl+space"),
            "Mail's keys once it is let go of"
        );
        assert!(!held.let_go());
    }

    #[test]
    fn the_layer_of_the_keys_is_the_one_a_held_key_keeps_and_after_its_lock_the_one_in_front() {
        let _back = DecidedBy::Coordinator.decides_here();
        // Its workflow and its layer are of one profile, so that the run
        // keeps a change of that layer and follows a real switch after
        // the lock (A239, 4).
        let (stored, in_mail) = stored_with_mail(|values| {
            values.hold_keys.clear();
            values.start_keys[0].shortcut = "f5".to_string();
        });
        let held = HeldKey::default();
        assert!(held.holds("ctrl+space", ProfileValues::from_settings(&stored)));
        held.began_in("default");
        assert_eq!(held.keys_layer(&in_mail, "mail".to_string()), "default");
        assert!(held.locked());
        assert_eq!(held.keys_layer(&in_mail, "mail".to_string()), "mail");
    }

    #[test]
    fn a_held_key_that_means_something_in_front_has_the_layer_in_front() {
        let _back = DecidedBy::Coordinator.decides_here();
        let (stored, in_mail) = stored_with_mail(|values| {
            values.end_keys[0].shortcut = "f6".to_string();
        });
        let held = HeldKey::default();
        assert!(held.holds("ctrl+space", ProfileValues::from_settings(&stored)));
        held.began_in("default");
        assert_eq!(held.keys_layer(&in_mail, "mail".to_string()), "mail");
    }

    #[test]
    fn a_held_key_that_means_something_in_front_takes_its_keys() {
        let _back = DecidedBy::Coordinator.decides_here();
        let (stored, in_mail) = stored_with_mail(|values| {
            values.end_keys[0].shortcut = "f6".to_string();
        });
        let held = HeldKey::default();
        assert!(held.holds("ctrl+space", ProfileValues::from_settings(&stored)));
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert_eq!(keys.end_keys, in_mail.end_keys);
    }

    #[test]
    fn a_start_shortcut_s_press_alone_holds_nothing() {
        let _back = DecidedBy::Coordinator.decides_here();
        let (stored, in_mail) = stored_with_mail(|values| {
            values.hold_keys.clear();
            values.start_keys.clear();
        });
        let mut began = ProfileValues::from_settings(&stored);
        began.hold_keys.clear();
        let held = HeldKey::default();
        assert!(!held.holds("ctrl+space", began));
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert!(!holds_on(&keys, "ctrl+space"), "Mail's keys at once");
    }

    #[test]
    fn an_instruction_key_that_means_nothing_in_front_keeps_the_keys_it_began_with() {
        let _back = DecidedBy::Coordinator.decides_here();
        // A239, 4 for the instruction: ⇥ cut the recording, Mail has no
        // instruction key on it; its release still sends the dictation.
        let (stored, in_mail) = stored_with_mail(|values| values.instruction_keys.clear());
        let began = ProfileValues::from_settings(&stored);
        let tab = began.instruction_keys[0].shortcut.clone();
        let tab_id = began.instruction_keys[0].id.clone();
        let held = HeldKey::default();
        assert!(held.instruction_holds(&tab_id, began));
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert!(
            crate::end_keys::instruction_means_something(
                &ProfileValues::from_settings(&keys),
                &tab
            ),
            "the instruction key still sends"
        );
        assert!(held.let_go());
        let keys = held.keys_settings(&stored, in_mail);
        assert!(
            ProfileValues::from_settings(&keys)
                .instruction_keys
                .is_empty(),
            "Mail's keys once it is let go of"
        );
    }

    #[test]
    fn an_instruction_key_beside_a_held_key_keeps_the_keys_while_either_means_nothing() {
        let _back = DecidedBy::Coordinator.decides_here();
        // ⌃Space holds, ⇥ cut; Mail has ⌃Space but no ⇥: the keys stay
        // those it began with, and so they do the other way round.
        let (stored, in_mail) = stored_with_mail(|values| values.instruction_keys.clear());
        let began = ProfileValues::from_settings(&stored);
        let tab_id = began.instruction_keys[0].id.clone();
        let held = HeldKey::default();
        assert!(held.holds("ctrl+space", began.clone()));
        assert!(held.instruction_holds(&tab_id, began.clone()));
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert_eq!(
            ProfileValues::from_settings(&keys).instruction_keys,
            began.instruction_keys
        );
        // An instruction key Mail has on the same press: Mail's keys.
        let (stored, in_mail) = stored_with_mail(|values| {
            values.instruction_keys[0].id = "tab_in_mail".to_string();
        });
        let held = HeldKey::default();
        assert!(held.instruction_holds(&tab_id, ProfileValues::from_settings(&stored)));
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert_eq!(
            ProfileValues::from_settings(&keys).instruction_keys[0].id,
            "tab_in_mail"
        );
    }

    #[test]
    fn a_lock_lets_go_of_the_held_key_and_keeps_the_instruction_key() {
        let _back = DecidedBy::Coordinator.decides_here();
        let (stored, in_mail) = stored_with_mail(|values| {
            values.instruction_keys.clear();
            values.hold_keys.clear();
            values.start_keys[0].shortcut = "f5".to_string();
        });
        let began = ProfileValues::from_settings(&stored);
        let tab_id = began.instruction_keys[0].id.clone();
        let held = HeldKey::default();
        assert!(held.holds("ctrl+space", began.clone()));
        assert!(held.instruction_holds(&tab_id, began.clone()));
        assert!(held.locked());
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert_eq!(
            ProfileValues::from_settings(&keys).instruction_keys,
            began.instruction_keys,
            "the instruction key still holds"
        );
        assert!(!held.locked());
        assert!(held.let_go());
        // A held key alone is let go of by the lock.
        assert!(held.holds("ctrl+space", began));
        assert!(held.locked());
        assert!(!held.let_go());
    }

    #[test]
    fn a_tapped_instruction_key_lets_the_keys_follow_the_profile_in_front() {
        let _back = DecidedBy::Coordinator.decides_here();
        let (stored, in_mail) = stored_with_mail(|values| values.instruction_keys.clear());
        let began = ProfileValues::from_settings(&stored);
        let tab_id = began.instruction_keys[0].id.clone();
        let held = HeldKey::default();
        assert!(held.instruction_holds(&tab_id, began.clone()));
        assert!(held.instruction_let_go());
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert!(
            ProfileValues::from_settings(&keys)
                .instruction_keys
                .is_empty(),
            "Mail's keys once the tap let go of it"
        );
        assert!(!held.instruction_let_go());
        assert!(!held.let_go());
        // Beside a held ⌃Space, which Mail has nothing on: that one still
        // holds the keys it began with.
        let (stored, in_mail) = stored_with_mail(|values| {
            values.instruction_keys.clear();
            values.hold_keys.clear();
            values.start_keys[0].shortcut = "f5".to_string();
        });
        let began = ProfileValues::from_settings(&stored);
        assert!(held.holds("ctrl+space", began.clone()));
        assert!(held.instruction_holds(&tab_id, began.clone()));
        assert!(held.instruction_let_go());
        let keys = held.keys_settings(&stored, in_mail);
        assert_eq!(
            ProfileValues::from_settings(&keys).instruction_keys,
            began.instruction_keys,
            "the held key still holds"
        );
        assert!(held.let_go());
    }

    #[test]
    fn an_id_that_is_no_instruction_key_holds_nothing_as_one() {
        let _back = DecidedBy::Coordinator.decides_here();
        let (stored, in_mail) = stored_with_mail(|values| values.instruction_keys.clear());
        let held = HeldKey::default();
        assert!(!held.instruction_holds("gone", ProfileValues::from_settings(&stored)));
        assert!(!held.let_go());
        let keys = held.keys_settings(&stored, in_mail.clone());
        assert!(ProfileValues::from_settings(&keys)
            .instruction_keys
            .is_empty());
    }
    #[test]
    fn by_the_rules_the_keys_in_front_apply_though_a_key_is_held() {
        let (stored, in_mail) = stored_with_mail(|values| {
            values.hold_keys.clear();
            values.start_keys[0].shortcut = "f5".to_string();
        });
        let held = HeldKey::default();
        assert!(held.holds("ctrl+space", ProfileValues::from_settings(&stored)));
        held.began_in("default");
        assert_eq!(held.keys_layer(&in_mail, "mail".to_string()), "mail");
        let keys = held.keys_settings(&stored, in_mail);
        assert!(!holds_on(&keys, "ctrl+space") && holds_on(&keys, "f5"));
    }
}
