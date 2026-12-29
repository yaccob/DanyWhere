//! DanyWhere: key combinations without a side (user, 2026-11-22, design
//! question 3a after ideas 1 to 3).
//!
//! handy-keys records the side of every modifier held (`ctrl_left+return`)
//! and then fires only for that side, so the right Ctrl never triggered a
//! combination recorded with the left one. Nobody chose a side on purpose:
//! the recorder takes whichever key was pressed, and the app never showed
//! it. So a combination with a main key is recorded and stored without a
//! side (`ctrl+return`, which handy-keys parses as either side). A
//! combination of modifiers only keeps its side, which is its whole point:
//! a bare `option` would fire on every Option press, e.g. typing @ or €.
//!
//! Off macOS Alt keeps its side as well: the right Alt is AltGr there, and
//! a sideless `alt+q` would catch AltGr+Q, which types @ on a German
//! keyboard.

use std::collections::{BTreeSet, HashMap};

use crate::key_combo::{Hotkey, Modifiers};

use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::{Profile, ProfileValues};
use crate::settings::{AppSettings, ShortcutBinding};
use crate::start_keys::StartKey;

/// The modifier groups, each as (left, right).
const GROUPS: [(Modifiers, Modifiers); 4] = [
    (Modifiers::CTRL_LEFT, Modifiers::CTRL_RIGHT),
    (Modifiers::OPT_LEFT, Modifiers::OPT_RIGHT),
    (Modifiers::SHIFT_LEFT, Modifiers::SHIFT_RIGHT),
    (Modifiers::CMD_LEFT, Modifiers::CMD_RIGHT),
];

/// Whether modifier group `group` (both sides) loses its side on
/// `platform`: every group on macOS, every one but Alt elsewhere.
fn loses_side(group: Modifiers, platform: KeyPlatform) -> bool {
    group != Modifiers::FN && (group != Modifiers::OPT || platform == KeyPlatform::Macos)
}

/// `hotkey` with both sides of every held group that `loses` names.
fn widened(hotkey: Hotkey, loses: impl Fn(Modifiers) -> bool) -> Hotkey {
    let mut modifiers = hotkey.modifiers;
    for (left, right) in GROUPS {
        let both = left | right;
        if modifiers.intersects(both) && loses(both) {
            modifiers |= both;
        }
    }
    Hotkey {
        modifiers,
        key: hotkey.key,
    }
}

/// The combination as the recorder stores it on `platform`: with a main
/// key, either side of each modifier held (Alt off macOS excepted);
/// modifiers alone as they were pressed.
pub fn recorded(hotkey: Hotkey, platform: KeyPlatform) -> Hotkey {
    if hotkey.key.is_none() {
        return hotkey;
    }
    widened(hotkey, |group| loses_side(group, platform))
}

/// The string the recorder stores for `hotkey` on `platform`.
pub fn recorded_string(hotkey: Hotkey, platform: KeyPlatform) -> String {
    recorded(hotkey, platform).to_handy_string_for(platform == KeyPlatform::Macos)
}

/// `binding` without the sides it would lose on `platform`, or `None` when
/// nothing changes (no side, modifiers only, or not a combination). The
/// other names stay as they are written.
pub fn without_sides(binding: &str, platform: KeyPlatform) -> Option<String> {
    let hotkey: Hotkey = binding.trim().parse().ok()?;
    hotkey.key?;
    let mut changed = false;
    let mut parts: Vec<String> = Vec::new();
    for part in binding.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        let lower = part.to_ascii_lowercase();
        let side_off = lower
            .strip_suffix("_left")
            .or_else(|| lower.strip_suffix("_right"))
            .filter(|base| {
                base.parse::<Modifiers>()
                    .is_ok_and(|group| loses_side(group, platform))
            });
        let part = match side_off {
            Some(base) => {
                changed = true;
                base.to_string()
            }
            None => part.to_string(),
        };
        if parts.iter().any(|kept| kept.eq_ignore_ascii_case(&part)) {
            changed = true;
        } else {
            parts.push(part);
        }
    }
    changed.then(|| parts.join("+"))
}

const NO_KEY: u8 = 1;
const LEFT: u8 = 2;
const RIGHT: u8 = 4;

/// Which keys of group (`left`, `right`) a press may hold for `modifiers`
/// to fire, holding at most one: none, the left, the right, or either.
fn held(modifiers: Modifiers, left: Modifiers, right: Modifiers) -> u8 {
    match (modifiers.contains(left), modifiers.contains(right)) {
        (true, true) => LEFT | RIGHT,
        (true, false) => LEFT,
        (false, true) => RIGHT,
        (false, false) => NO_KEY,
    }
}

/// Whether every press that fires `inner` fires `outer` too.
fn covers(outer: &Hotkey, inner: &Hotkey) -> bool {
    outer.key == inner.key
        && outer.modifiers.contains(Modifiers::FN) == inner.modifiers.contains(Modifiers::FN)
        && GROUPS.iter().all(|&(left, right)| {
            held(inner.modifiers, left, right) & !held(outer.modifiers, left, right) == 0
        })
}

/// Whether one press fires both `a` and `b`, holding one key of each
/// modifier: `ctrl+return` and `ctrl_left+return` do (the left Ctrl), the
/// left and the right Ctrl with Return don't. What doesn't parse counts as
/// the same only when written the same.
pub fn same_press(a: &str, b: &str) -> bool {
    match (a.trim().parse::<Hotkey>(), b.trim().parse::<Hotkey>()) {
        (Ok(a), Ok(b)) => same_hotkey_press(&a, &b),
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

/// [`same_press`] of two combinations read already.
pub(crate) fn same_hotkey_press(a: &Hotkey, b: &Hotkey) -> bool {
    a.key == b.key
        && a.modifiers.contains(Modifiers::FN) == b.modifiers.contains(Modifiers::FN)
        && GROUPS.iter().all(|&(left, right)| {
            held(a.modifiers, left, right) & held(b.modifiers, left, right) != 0
        })
}

/// Whether `a` and `b` fire on exactly the same presses: the same
/// combination, however it is written (`ctrl+return` and `CTRL+Return`, but
/// not `ctrl_left+return`). What doesn't parse counts as the same only when
/// written the same.
pub fn identical_press(a: &str, b: &str) -> bool {
    match (a.trim().parse::<Hotkey>(), b.trim().parse::<Hotkey>()) {
        (Ok(a), Ok(b)) => covers(&a, &b) && covers(&b, &a),
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

/// A start, hold or end shortcut's list and id.
type Name = (&'static str, String);

/// What [`resolve`] goes by between a profile's own shortcuts and those of
/// the defaults it follows. Reading a file leaves the two as they are there:
/// neither goes for the other, and the defaults' keeps its side where it has
/// a press in the profile that it would else lose to an own one of its list.
/// Which of them has a press they share is settled by
/// `profile_layers::own_keys`. One of the defaults' that keeps its earlier
/// keys in the profile (`own_keys::as_followed`) has no press there to lose,
/// and the own one that keeps it away keeps the side that tells them apart.
#[derive(Default)]
struct Layered {
    /// The profile's own.
    own: BTreeSet<Name>,
    /// The defaults' combinations that keep their side, in every layer.
    kept: BTreeSet<String>,
    /// The profile's own combinations that keep theirs.
    own_kept: BTreeSet<String>,
}

fn named(values: &ProfileValues) -> Vec<(Name, String)> {
    let starts = values.start_keys.iter();
    let starts = starts.map(|key| ("start_keys", &key.id, &key.shortcut));
    let ends = |list, keys: &'_ [EndKey]| -> Vec<(Name, String)> {
        keys.iter()
            .map(|key| ((list, key.id.clone()), key.shortcut.trim().to_string()))
            .collect()
    };
    starts
        .map(|(list, id, keys)| ((list, id.clone()), keys.trim().to_string()))
        .chain(ends("hold_keys", &values.hold_keys))
        .chain(ends("end_keys", &values.end_keys))
        .collect()
}

impl Layered {
    fn own_of(profile: &Profile) -> BTreeSet<Name> {
        let own = |(list, id): &Name| {
            let held = profile.own_entries.get(*list);
            held.is_some_and(|held| held.own.contains(id))
        };
        let names = named(&profile.values).into_iter().map(|(name, _)| name);
        names.filter(own).collect()
    }

    /// For the defaults, and what a profile adds to it: [`Self::of`].
    fn of_defaults(settings: &AppSettings, platform: KeyPlatform) -> Self {
        let would_lose = |(name, keys): &(Name, String)| {
            let Some(target) = without_sides(keys, platform) else {
                return false;
            };
            settings.profiles.iter().any(|profile| {
                let own = Self::own_of(profile);
                let mut there = named(&profile.values);
                there.retain(|((list, _), _)| *list == name.0);
                let at = there.iter().position(|(other, _)| other == name);
                let follows = |at: &usize| there[*at].1 == *keys && !own.contains(name);
                let Some(at) = at.filter(follows) else {
                    return false;
                };
                let own_meets = |there: &[(Name, String)], keys: &str| {
                    let mut own = there.iter().filter(|(name, _)| own.contains(name));
                    own.any(|(_, theirs)| same_press(theirs, keys))
                };
                // Behind an own one on a press of both it has none left.
                !own_meets(&there[..at], keys) && own_meets(&there, &target)
            })
        };
        let theirs = settings.default_values.as_ref().map(named);
        let kept = theirs.into_iter().flatten().filter(would_lose);
        Self {
            own: BTreeSet::new(),
            kept: kept.map(|(_, keys)| keys).collect(),
            own_kept: BTreeSet::new(),
        }
    }

    fn of(&self, settings: &AppSettings, profile: &Profile, platform: KeyPlatform) -> Self {
        let own = Self::own_of(profile);
        let there = named(&profile.values);
        let kept_away = |(name, theirs): &(Name, String)| {
            let mut here = there.iter().filter(|(other, _)| other == name);
            !own.contains(name) && here.any(|(_, keys)| !identical_press(keys, theirs))
        };
        let mut theirs = settings.default_values.as_ref().map_or(Vec::new(), named);
        theirs.retain(kept_away);
        let keeps = |(name, keys): &&(Name, String)| {
            let target = without_sides(keys, platform).filter(|_| own.contains(name));
            let meets = |target: String| {
                let mut theirs = theirs.iter();
                theirs.any(|(_, theirs)| same_press(theirs, &target))
            };
            target.is_some_and(meets)
        };
        let own_kept = there.iter().filter(keeps);
        Self {
            own_kept: own_kept.map(|(_, keys)| keys.clone()).collect(),
            kept: self.kept.clone(),
            own,
        }
    }
}

/// The shortcuts, start, hold and end shortcuts of the settings, the
/// defaults and every profile without their sides ([`resolve`]). Returns
/// whether anything changed, so a store without sides is never written.
///
/// The whole app's shortcuts (`app_keys`) are kept in the flat values
/// alone and fire whichever profile is in use, so they are settled against
/// every set of values: one loses its side only where no set of values
/// (the flat ones, the defaults, any profile) then has a shortcut one
/// press would fire together with it, and each set of values is settled
/// with them beside its own, as they stand, so that its own shortcuts
/// keep a side that tells them apart from one of them. A second read
/// finds nothing to change.
///
/// So too for the defaults' start, hold and end shortcuts against those a
/// profile that follows them has of its own ([`Layered`]).
pub fn migrate_on(settings: &mut AppSettings, platform: KeyPlatform) -> bool {
    let of_defaults = Layered::of_defaults(settings, platform);
    let of_profiles: Vec<Layered> = settings
        .profiles
        .iter()
        .map(|p| of_defaults.of(settings, p, platform))
        .collect();
    let in_use = settings
        .profiles
        .iter()
        .position(|p| p.id == settings.active_profile_id);
    let of_flat = in_use.map_or(&of_defaults, |at| &of_profiles[at]);
    let of_layers: Vec<&Layered> = settings
        .default_values
        .iter()
        .map(|_| &of_defaults)
        .chain(&of_profiles)
        .collect();
    // Which of the whole app's shortcuts every set of values lets go of
    // their side.
    let app_ids: Vec<String> = settings
        .bindings
        .keys()
        .filter(|id| crate::app_keys::is_app_binding(id))
        .cloned()
        .collect();
    let lent_from = |bindings: &HashMap<String, ShortcutBinding>,
                     flat: &HashMap<String, ShortcutBinding>|
     -> Vec<String> {
        app_ids
            .iter()
            .filter(|id| !bindings.contains_key(*id) && flat.contains_key(*id))
            .cloned()
            .collect()
    };
    let mut keep_side: Vec<String> = Vec::new();
    {
        let mut trial = Keys::copy_of_flat(settings);
        resolve(trial.as_keys(), platform, &[], of_flat);
        let mut sets: Vec<OwnedKeys> = vec![trial];
        let layers = settings.default_values.iter();
        let layers = layers.chain(settings.profiles.iter().map(|profile| &profile.values));
        for (values, layered) in layers.zip(&of_layers) {
            let mut trial = OwnedKeys::of(values);
            for id in lent_from(&values.bindings, &settings.bindings) {
                trial
                    .bindings
                    .insert(id.clone(), settings.bindings[&id].clone());
            }
            resolve(trial.as_keys(), platform, &[], layered);
            sets.push(trial);
        }
        for id in &app_ids {
            let stored = settings.bindings[id].current_binding.trim();
            if sets.iter().any(|set| {
                set.bindings
                    .get(id)
                    .is_some_and(|binding| binding.current_binding.trim() == stored)
            }) {
                keep_side.push(id.clone());
            }
        }
    }
    let mut changed = resolve(
        Keys {
            bindings: &mut settings.bindings,
            start_keys: &mut settings.start_keys,
            hold_keys: &mut settings.hold_keys,
            end_keys: &mut settings.end_keys,
        },
        platform,
        &keep_side,
        of_flat,
    );
    let flat = settings.bindings.clone();
    let layers = settings.default_values.iter_mut().chain(
        settings
            .profiles
            .iter_mut()
            .map(|profile| &mut profile.values),
    );
    for (values, layered) in layers.zip(&of_layers) {
        let lent = lent_from(&values.bindings, &flat);
        for id in &lent {
            values.bindings.insert(id.clone(), flat[id].clone());
        }
        changed |= resolve(Keys::of(values), platform, &lent, layered);
        for id in &lent {
            values.bindings.remove(id);
        }
    }
    changed
}

/// For an import: the profile's shortcuts, start, hold and end shortcuts
/// without sides.
pub fn prepare_import(values: &mut ProfileValues) {
    let platform = crate::settings::system_platform();
    resolve(Keys::of(values), platform, &[], &Layered::default());
}

/// The key combinations of one set of values.
struct Keys<'a> {
    bindings: &'a mut HashMap<String, ShortcutBinding>,
    start_keys: &'a mut Vec<StartKey>,
    hold_keys: &'a mut Vec<EndKey>,
    end_keys: &'a mut Vec<EndKey>,
}

impl<'a> Keys<'a> {
    fn of(values: &'a mut ProfileValues) -> Self {
        Self {
            bindings: &mut values.bindings,
            start_keys: &mut values.start_keys,
            hold_keys: &mut values.hold_keys,
            end_keys: &mut values.end_keys,
        }
    }

    /// A copy of the flat values' key combinations, to try [`resolve`] on.
    fn copy_of_flat(settings: &AppSettings) -> OwnedKeys {
        OwnedKeys {
            bindings: settings.bindings.clone(),
            start_keys: settings.start_keys.clone(),
            hold_keys: settings.hold_keys.clone(),
            end_keys: settings.end_keys.clone(),
        }
    }
}

/// A copy of one set of key combinations, to try [`resolve`] on.
struct OwnedKeys {
    bindings: HashMap<String, ShortcutBinding>,
    start_keys: Vec<StartKey>,
    hold_keys: Vec<EndKey>,
    end_keys: Vec<EndKey>,
}

impl OwnedKeys {
    fn of(values: &ProfileValues) -> Self {
        Self {
            bindings: values.bindings.clone(),
            start_keys: values.start_keys.clone(),
            hold_keys: values.hold_keys.clone(),
            end_keys: values.end_keys.clone(),
        }
    }

    fn as_keys(&mut self) -> Keys<'_> {
        Keys {
            bindings: &mut self.bindings,
            start_keys: &mut self.start_keys,
            hold_keys: &mut self.hold_keys,
            end_keys: &mut self.end_keys,
        }
    }
}

/// Where a key combination is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Slot {
    Binding(String),
    Start(usize),
    Hold(usize),
    End(usize),
}

impl Slot {
    /// Which of the three lists of start, hold and end shortcuts it is in.
    fn list(&self) -> Option<u8> {
        match self {
            Slot::Binding(_) => None,
            Slot::Start(_) => Some(0),
            Slot::Hold(_) => Some(1),
            Slot::End(_) => Some(2),
        }
    }
}

/// A key combination with a main key, as stored and as it will be.
struct Item {
    slot: Slot,
    original: String,
    hotkey: Hotkey,
    target: String,
    /// The combination without any side: what it can collide with.
    group: Hotkey,
    /// Whether it is the profile's own ([`Layered`]).
    own: bool,
}

/// One set of values (the flat settings, the defaults or a profile): its
/// shortcuts, start, hold and end shortcuts lose their sides. Combinations
/// that would then be the same (`group`) are settled first:
/// - start, hold and end shortcuts with exactly the same combination in
///   different lists are one press in different roles (`start_keys`): they
///   lose their side together and never count against each other;
/// - any other end shortcut that never fired alone, as every press of it
///   fired a shortcut or an earlier end shortcut too, goes: a shortcut can't
///   be empty, end shortcuts are registered only while recording, so they
///   give way, and an end shortcut without a combination ends nothing;
/// - the others lose their sides if that leaves no two that one press fires
///   both; otherwise each keeps its side, as each fired on its own side.
///
/// The shortcuts named in `fixed` keep their combination as it is; the
/// others are settled against it; so are those `layered` names.
fn resolve(keys: Keys<'_>, platform: KeyPlatform, fixed: &[String], layered: &Layered) -> bool {
    let Keys {
        bindings,
        start_keys,
        hold_keys,
        end_keys,
    } = keys;
    let mut ids: Vec<&String> = bindings.keys().collect();
    ids.sort();
    let stored = ids
        .into_iter()
        .map(|id| {
            (
                Slot::Binding(id.clone()),
                bindings[id].current_binding.clone(),
            )
        })
        .chain(
            start_keys
                .iter()
                .enumerate()
                .map(|(i, key)| (Slot::Start(i), key.shortcut.clone())),
        )
        .chain(
            hold_keys
                .iter()
                .enumerate()
                .map(|(i, key)| (Slot::Hold(i), key.shortcut.clone())),
        )
        .chain(
            end_keys
                .iter()
                .enumerate()
                .map(|(i, end)| (Slot::End(i), end.shortcut.clone())),
        );
    let items: Vec<Item> = stored
        .filter_map(|(slot, keys)| {
            let original = keys.trim().to_string();
            let hotkey: Hotkey = original.parse().ok()?;
            hotkey.key?;
            let own = match &slot {
                Slot::Binding(_) => false,
                Slot::Start(i) => layered
                    .own
                    .contains(&("start_keys", start_keys[*i].id.clone())),
                Slot::Hold(i) => layered
                    .own
                    .contains(&("hold_keys", hold_keys[*i].id.clone())),
                Slot::End(i) => layered.own.contains(&("end_keys", end_keys[*i].id.clone())),
            };
            let stays = match &slot {
                Slot::Binding(id) => fixed.contains(id),
                _ if own => layered.own_kept.contains(&original),
                _ => layered.kept.contains(&original),
            };
            let target = if stays {
                original.clone()
            } else {
                without_sides(&original, platform).unwrap_or_else(|| original.clone())
            };
            Some(Item {
                slot,
                own,
                group: widened(hotkey, |_| true),
                original,
                hotkey,
                target,
            })
        })
        .collect();

    // Start, hold and end shortcuts of exactly the same combination in
    // different lists.
    let twins = |a: usize, b: usize| {
        let (one, other) = (&items[a], &items[b]);
        matches!((one.slot.list(), other.slot.list()), (Some(x), Some(y)) if x != y)
            && covers(&one.hotkey, &other.hotkey)
            && covers(&other.hotkey, &one.hotkey)
    };
    // Settled by `profile_layers::own_keys`.
    let of_two_layers = |a: usize, b: usize| {
        let (one, other) = (&items[a], &items[b]);
        one.own != other.own && one.slot.list().is_some() && other.slot.list().is_some()
    };
    let mut changed = false;
    let mut gone: Vec<usize> = Vec::new();
    let mut settled = vec![false; items.len()];
    for first in 0..items.len() {
        if settled[first] {
            continue;
        }
        let group: Vec<usize> = (first..items.len())
            .filter(|&i| !settled[i] && items[i].group == items[first].group)
            .collect();
        for &i in &group {
            settled[i] = true;
        }
        if group.iter().all(|&i| items[i].target == items[i].original) {
            continue;
        }
        let gives_way = |end: usize| {
            matches!(items[end].slot, Slot::End(_))
                && group.iter().any(|&other| {
                    other != end
                        && !twins(other, end)
                        && !of_two_layers(other, end)
                        && covers(&items[other].hotkey, &items[end].hotkey)
                        && (!matches!(items[other].slot, Slot::End(_))
                            || !covers(&items[end].hotkey, &items[other].hotkey)
                            || other < end)
                })
        };
        let lost: Vec<usize> = group.iter().copied().filter(|&i| gives_way(i)).collect();
        for &i in &lost {
            if let Slot::End(index) = items[i].slot {
                log::warn!(
                    "End shortcut '{}': {} always fired with another shortcut; it goes",
                    end_keys[index].id,
                    items[i].original
                );
                gone.push(index);
                changed = true;
            }
        }
        let rest: Vec<usize> = group.into_iter().filter(|i| !lost.contains(i)).collect();
        let apart = rest.iter().all(|&a| {
            rest.iter()
                .all(|&b| a == b || twins(a, b) || !same_press(&items[a].target, &items[b].target))
        });
        if !apart {
            log::info!(
                "Key combinations told apart by their side keep it: {}",
                rest.iter()
                    .map(|&i| items[i].original.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            continue;
        }
        for &i in &rest {
            let item = &items[i];
            if item.target == item.original {
                continue;
            }
            log::info!("{} → {} (either side)", item.original, item.target);
            match &item.slot {
                Slot::Binding(id) => {
                    if let Some(binding) = bindings.get_mut(id) {
                        binding.current_binding = item.target.clone();
                    }
                }
                Slot::Start(index) => start_keys[*index].shortcut = item.target.clone(),
                Slot::Hold(index) => hold_keys[*index].shortcut = item.target.clone(),
                Slot::End(index) => end_keys[*index].shortcut = item.target.clone(),
            }
            changed = true;
        }
    }
    if !gone.is_empty() {
        let mut index = 0;
        end_keys.retain(|_| {
            let keep = !gone.contains(&index);
            index += 1;
            keep
        });
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_combo::{Key, Modifiers};

    const MAC: KeyPlatform = KeyPlatform::Macos;
    const WINDOWS: KeyPlatform = KeyPlatform::Windows;

    fn hotkey(modifiers: Modifiers, key: Option<Key>) -> Hotkey {
        Hotkey::new(modifiers, key).expect("a hotkey")
    }

    // ---- Recording ---------------------------------------------------------

    #[test]
    fn a_combination_with_a_main_key_is_recorded_without_a_side() {
        let left = recorded(hotkey(Modifiers::CTRL_LEFT, Some(Key::Return)), MAC);
        assert_eq!(left.modifiers, Modifiers::CTRL);
        let right = recorded(hotkey(Modifiers::CTRL_RIGHT, Some(Key::Return)), MAC);
        assert_eq!(right, left);
        let three = recorded(
            hotkey(
                Modifiers::CTRL_LEFT | Modifiers::OPT_RIGHT | Modifiers::SHIFT_LEFT,
                Some(Key::E),
            ),
            MAC,
        );
        assert_eq!(
            three.modifiers,
            Modifiers::CTRL | Modifiers::OPT | Modifiers::SHIFT
        );
        let cmd = recorded(hotkey(Modifiers::CMD_RIGHT, Some(Key::K)), MAC);
        assert_eq!(cmd.modifiers, Modifiers::CMD);
        assert_eq!(cmd.key, Some(Key::K));
    }

    #[test]
    fn the_recorder_stores_the_combination_without_a_side() {
        for platform in [MAC, WINDOWS, KeyPlatform::Linux] {
            let stored = recorded_string(
                hotkey(
                    Modifiers::CTRL_LEFT | Modifiers::SHIFT_RIGHT,
                    Some(Key::Space),
                ),
                platform,
            );
            assert_eq!(stored, "ctrl+shift+space");
        }
    }

    #[test]
    fn modifiers_alone_keep_their_side() {
        for modifiers in [
            Modifiers::OPT_RIGHT,
            Modifiers::CTRL_LEFT | Modifiers::OPT_LEFT,
            Modifiers::CMD_RIGHT,
        ] {
            for platform in [MAC, WINDOWS] {
                assert_eq!(
                    recorded(hotkey(modifiers, None), platform).modifiers,
                    modifiers
                );
            }
        }
    }

    #[test]
    fn off_macos_alt_keeps_its_side_because_the_right_one_is_altgr() {
        let left_alt = recorded(hotkey(Modifiers::OPT_LEFT, Some(Key::Q)), WINDOWS);
        assert_eq!(left_alt.modifiers, Modifiers::OPT_LEFT);
        let altgr = recorded(
            hotkey(Modifiers::CTRL_LEFT | Modifiers::OPT_RIGHT, Some(Key::Q)),
            KeyPlatform::Linux,
        );
        assert_eq!(altgr.modifiers, Modifiers::CTRL | Modifiers::OPT_RIGHT);
        let option = recorded(hotkey(Modifiers::OPT_LEFT, Some(Key::Q)), MAC);
        assert_eq!(option.modifiers, Modifiers::OPT);
    }

    #[test]
    fn a_key_alone_stays_as_it_is() {
        let f13 = hotkey(Modifiers::empty(), Some(Key::F13));
        assert_eq!(recorded(f13, MAC), f13);
    }

    // ---- Stored strings ----------------------------------------------------

    #[test]
    fn a_stored_combination_loses_its_sides() {
        assert_eq!(
            without_sides("ctrl_left+return", MAC).as_deref(),
            Some("ctrl+return")
        );
        assert_eq!(
            without_sides("ctrl_left+option_left+e", MAC).as_deref(),
            Some("ctrl+option+e")
        );
        assert_eq!(
            without_sides("ctrl_left+shift_left+space", WINDOWS).as_deref(),
            Some("ctrl+shift+space")
        );
        assert_eq!(
            without_sides("super_right+shift_left+k", KeyPlatform::Linux).as_deref(),
            Some("super+shift+k")
        );
    }

    #[test]
    fn a_stored_combination_without_a_side_or_without_a_main_key_stays() {
        for binding in [
            "ctrl+option+d",
            "option_right",
            "ctrl_left+option_left",
            "f13",
            "escape",
            "",
        ] {
            assert_eq!(without_sides(binding, MAC), None, "{binding}");
        }
        assert_eq!(without_sides("not a combination+", MAC), None);
    }

    #[test]
    fn off_macos_a_stored_alt_keeps_its_side() {
        assert_eq!(without_sides("alt_left+q", WINDOWS), None);
        assert_eq!(
            without_sides("ctrl_left+alt_right+q", WINDOWS).as_deref(),
            Some("ctrl+alt_right+q")
        );
        assert_eq!(
            without_sides("ctrl_left+option_left+e", WINDOWS).as_deref(),
            Some("ctrl+option_left+e")
        );
    }

    // ---- The same press ----------------------------------------------------

    #[test]
    fn combinations_one_press_fires_both_count_as_the_same() {
        assert!(same_press("ctrl+return", "ctrl_left+return"));
        assert!(same_press("ctrl_right+return", "ctrl+return"));
        assert!(same_press("Ctrl+Return", "ctrl+return"));
        assert!(same_press("option", "option_right"));
        assert!(same_press("ctrl+option+e", "ctrl_left+option_right+e"));
    }

    #[test]
    fn combinations_no_single_press_fires_both_are_different() {
        assert!(!same_press("ctrl_left+return", "ctrl_right+return"));
        assert!(!same_press("ctrl+return", "ctrl+shift+return"));
        assert!(!same_press("ctrl+return", "ctrl+space"));
        assert!(!same_press("option_left", "option_right"));
        assert!(!same_press("option", "option+space"));
    }

    /// The cases the window's copy of both rules is checked against too
    /// (`src/lib/keyPress.test.ts`).
    #[test]
    fn every_shared_case_is_the_same_press_as_the_window_expects() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("key_sides_cases.json")).expect("the table");
        let cases = table["cases"].as_array().expect("its cases");
        assert!(cases.len() > 50, "too few cases: {}", cases.len());
        for case in cases {
            let text = |field: &str| case[field].as_str().expect(field).to_string();
            let flag = |field: &str| case[field].as_bool().expect(field);
            let (a, b) = (text("a"), text("b"));
            assert_eq!(same_press(&a, &b), flag("same_press"), "same_press: {case}");
            assert_eq!(
                same_press(&b, &a),
                flag("same_press"),
                "same_press, b first: {case}"
            );
            assert_eq!(
                identical_press(&a, &b),
                flag("identical_press"),
                "identical_press: {case}"
            );
            assert_eq!(
                identical_press(&b, &a),
                flag("identical_press"),
                "identical_press, b first: {case}"
            );
        }
    }

    // ---- The stored settings -----------------------------------------------

    fn binding(id: &str, keys: &str) -> ShortcutBinding {
        ShortcutBinding {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            default_binding: keys.to_string(),
            current_binding: keys.to_string(),
        }
    }

    fn end(id: &str, shortcut: &str) -> EndKey {
        EndKey {
            id: id.to_string(),
            name: id.to_string(),
            shortcut: shortcut.to_string(),
            ..EndKey::default()
        }
    }

    fn bindings(list: &[(&str, &str)]) -> HashMap<String, ShortcutBinding> {
        list.iter()
            .map(|(id, keys)| (id.to_string(), binding(id, keys)))
            .collect()
    }

    fn values(shortcuts: &[(&str, &str)], ends: &[(&str, &str)]) -> ProfileValues {
        ProfileValues {
            bindings: bindings(shortcuts),
            end_keys: ends.iter().map(|(id, keys)| end(id, keys)).collect(),
            start_keys: Vec::new(),
            hold_keys: Vec::new(),
            ..ProfileValues::default()
        }
    }

    /// Settings whose flat values, defaults and one profile hold `shortcuts`
    /// and `ends`.
    fn settings_with(shortcuts: &[(&str, &str)], ends: &[(&str, &str)]) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.bindings = bindings(shortcuts);
        settings.end_keys = ends.iter().map(|(id, keys)| end(id, keys)).collect();
        settings.start_keys.clear();
        settings.hold_keys.clear();
        settings.default_values = Some(values(shortcuts, ends));
        settings.profiles = vec![crate::profiles::Profile::new(
            "work",
            "Arbeit",
            values(shortcuts, ends),
        )];
        settings
    }

    fn keys_of(bindings: &HashMap<String, ShortcutBinding>, id: &str) -> String {
        bindings[id].current_binding.clone()
    }

    /// One set of values: (shortcut id, keys) sorted, end shortcut keys in
    /// order.
    type Stored = (Vec<(String, String)>, Vec<String>);

    /// The flat values, the defaults and the profile.
    fn everywhere(settings: &AppSettings) -> Vec<Stored> {
        let of = |bindings: &HashMap<String, ShortcutBinding>, ends: &[EndKey]| {
            let mut shortcuts: Vec<(String, String)> = bindings
                .iter()
                .map(|(id, b)| (id.clone(), b.current_binding.clone()))
                .collect();
            shortcuts.sort();
            (shortcuts, ends.iter().map(|e| e.shortcut.clone()).collect())
        };
        let defaults = settings.default_values.as_ref().expect("defaults");
        vec![
            of(&settings.bindings, &settings.end_keys),
            of(&defaults.bindings, &defaults.end_keys),
            of(
                &settings.profiles[0].values.bindings,
                &settings.profiles[0].values.end_keys,
            ),
        ]
    }

    /// Start and hold shortcuts (2026-11-26) lose their sides as the other
    /// shortcuts do; an end shortcut with exactly one's combination is its
    /// twin and loses its side with it.
    #[test]
    fn start_and_hold_shortcuts_lose_their_sides_with_their_end() {
        let mut settings = settings_with(&[("cancel", "escape")], &[("plain", "ctrl_left+space")]);
        settings.start_keys = vec![crate::start_keys::StartKey {
            id: "start".to_string(),
            shortcut: "ctrl_left+space".to_string(),
        }];
        settings.hold_keys = vec![end("hold", "ctrl_left+space")];
        assert!(migrate_on(&mut settings, MAC));
        assert_eq!(settings.start_keys[0].shortcut, "ctrl+space");
        assert_eq!(settings.hold_keys[0].shortcut, "ctrl+space");
        assert_eq!(
            settings
                .end_keys
                .iter()
                .map(|e| e.shortcut.as_str())
                .collect::<Vec<_>>(),
            ["ctrl+space"],
            "the end with the same combination stays"
        );
        assert!(!migrate_on(&mut settings, MAC), "runs once");
    }

    #[test]
    fn a_store_of_0_2_5_loses_the_sides_everywhere_once() {
        // The release's settings of 2026-11-22, as 0.2.5 stored them.
        let shortcuts = [
            ("cancel", "escape"),
            ("copy_last_transcript", "ctrl+shift+c"),
            ("cycle_word_list", "ctrl_left+shift_left+l"),
            ("paste_last_transcript", "ctrl_left+shift_left+v"),
            ("transcribe", "ctrl_left+space"),
            ("transcribe_with_post_process", "ctrl_left+shift_left+space"),
        ];
        let mut settings = settings_with(&shortcuts, &[]);
        assert!(migrate_on(&mut settings, MAC));
        for (shortcuts, _) in everywhere(&settings) {
            let keys: HashMap<String, String> = shortcuts.into_iter().collect();
            assert_eq!(keys["cancel"], "escape");
            assert_eq!(keys["copy_last_transcript"], "ctrl+shift+c");
            assert_eq!(keys["cycle_word_list"], "ctrl+shift+l");
            assert_eq!(keys["paste_last_transcript"], "ctrl+shift+v");
            assert_eq!(keys["transcribe"], "ctrl+space");
            assert_eq!(keys["transcribe_with_post_process"], "ctrl+shift+space");
        }
        let written = settings.clone();
        assert!(!migrate_on(&mut settings, MAC), "runs once");
        assert_eq!(settings.bindings, written.bindings);
    }

    #[test]
    fn end_shortcuts_lose_their_sides_too() {
        let mut settings = settings_with(
            &[("transcribe", "ctrl+option+d")],
            &[
                ("plain", ""),
                ("send", "ctrl_left+return"),
                ("hold", "option_right"),
            ],
        );
        assert!(migrate_on(&mut settings, MAC));
        for (_, ends) in everywhere(&settings) {
            assert_eq!(ends, vec!["", "ctrl+return", "option_right"]);
        }
    }

    #[test]
    fn a_store_without_sides_is_not_written() {
        let mut settings = settings_with(
            &[("transcribe", "ctrl+option+d"), ("hold", "option_right")],
            &[("send", "ctrl+return")],
        );
        assert!(!migrate_on(&mut settings, MAC));
    }

    #[test]
    fn an_end_shortcut_that_never_fired_alone_loses_its_combination() {
        // Every press of the left Ctrl + Return fired "sideless" as well.
        let mut settings = settings_with(
            &[("transcribe", "ctrl+option+d")],
            &[("left", "ctrl_left+return"), ("sideless", "ctrl+return")],
        );
        assert!(migrate_on(&mut settings, MAC));
        for (_, ends) in everywhere(&settings) {
            assert_eq!(ends, vec!["ctrl+return"]);
        }
        assert_eq!(
            settings.end_keys.len(),
            1,
            "an end shortcut needs a combination: the entry goes"
        );
    }

    #[test]
    fn an_end_shortcut_with_exactly_a_start_or_hold_shortcuts_keys_loses_the_side_with_it() {
        // Since 2026-11-22 an end may have a start shortcut's combination,
        // since 2026-11-26 a hold shortcut's too: ⌃ Space and ⌃⇧ Space.
        let mut settings = settings_with(
            &[],
            &[
                ("plain", "ctrl_left+space"),
                ("post_process", "ctrl_left+shift_left+space"),
            ],
        );
        let start = crate::start_keys::StartKey {
            id: "start".to_string(),
            shortcut: "ctrl_left+space".to_string(),
        };
        let hold = end("hold", "ctrl_left+shift_left+space");
        let layers = std::iter::once((&mut settings.start_keys, &mut settings.hold_keys))
            .chain(
                settings
                    .default_values
                    .iter_mut()
                    .map(|v| (&mut v.start_keys, &mut v.hold_keys)),
            )
            .chain(
                settings
                    .profiles
                    .iter_mut()
                    .map(|p| (&mut p.values.start_keys, &mut p.values.hold_keys)),
            );
        for (starts, holds) in layers {
            *starts = vec![start.clone()];
            *holds = vec![hold.clone()];
        }
        assert!(migrate_on(&mut settings, MAC));
        for (_, ends) in everywhere(&settings) {
            assert_eq!(ends, vec!["ctrl+space", "ctrl+shift+space"]);
        }
        assert_eq!(settings.start_keys[0].shortcut, "ctrl+space");
        assert_eq!(settings.hold_keys[0].shortcut, "ctrl+shift+space");
        let work = &settings.profiles[0].values;
        assert_eq!(work.start_keys[0].shortcut, "ctrl+space");
        assert!(!migrate_on(&mut settings, MAC));
    }

    #[test]
    fn an_end_shortcut_with_another_shortcuts_exact_keys_still_gives_way() {
        let mut settings = settings_with(
            &[("copy_last_transcript", "ctrl_left+x")],
            &[("send", "ctrl_left+x"), ("line", "shift+return")],
        );
        assert!(migrate_on(&mut settings, MAC));
        assert_eq!(
            keys_of(&settings.bindings, "copy_last_transcript"),
            "ctrl+x"
        );
        let ends: Vec<&str> = settings.end_keys.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ends, vec!["line"]);
    }

    #[test]
    fn an_end_shortcut_on_a_shortcuts_keys_loses_its_combination() {
        let mut settings = settings_with(
            &[("transcribe", "ctrl+space")],
            &[("send", "ctrl_left+space")],
        );
        assert!(migrate_on(&mut settings, MAC));
        assert!(
            settings.end_keys.is_empty(),
            "it needs a combination of its own"
        );
        assert_eq!(keys_of(&settings.bindings, "transcribe"), "ctrl+space");
    }

    #[test]
    fn combinations_told_apart_by_their_side_keep_it() {
        // The left and the right Ctrl each did something else; nothing merges.
        let mut settings = settings_with(
            &[
                ("transcribe", "ctrl_left+x"),
                ("copy_last_transcript", "ctrl_right+x"),
            ],
            &[("left", "ctrl_left+return"), ("right", "ctrl_right+return")],
        );
        assert!(!migrate_on(&mut settings, MAC));
        assert_eq!(keys_of(&settings.bindings, "transcribe"), "ctrl_left+x");
        assert_eq!(
            keys_of(&settings.bindings, "copy_last_transcript"),
            "ctrl_right+x"
        );
        assert_eq!(settings.end_keys[0].shortcut, "ctrl_left+return");
        assert_eq!(settings.end_keys[1].shortcut, "ctrl_right+return");
    }

    #[test]
    fn an_end_shortcut_that_also_fired_alone_keeps_its_combination() {
        // "send" fired alone with the right Ctrl, so it stays, and the
        // shortcut keeps its side rather than take that press over.
        let mut settings = settings_with(&[("transcribe", "ctrl_left+x")], &[("send", "ctrl+x")]);
        assert!(!migrate_on(&mut settings, MAC));
        assert_eq!(keys_of(&settings.bindings, "transcribe"), "ctrl_left+x");
        assert_eq!(settings.end_keys[0].shortcut, "ctrl+x");
    }

    #[test]
    fn off_macos_what_stays_apart_by_alt_loses_the_other_sides() {
        let mut settings = settings_with(
            &[
                ("transcribe", "ctrl_left+alt_left+x"),
                ("copy_last_transcript", "ctrl_right+alt_right+x"),
            ],
            &[],
        );
        assert!(migrate_on(&mut settings, WINDOWS));
        assert_eq!(keys_of(&settings.bindings, "transcribe"), "ctrl+alt_left+x");
        assert_eq!(
            keys_of(&settings.bindings, "copy_last_transcript"),
            "ctrl+alt_right+x"
        );
    }

    #[test]
    fn an_imported_profile_loses_the_sides() {
        let mut imported = values(
            &[("transcribe", "ctrl_left+space"), ("hold", "option_right")],
            &[("send", "command_right+return")],
        );
        prepare_import(&mut imported);
        assert_eq!(keys_of(&imported.bindings, "transcribe"), "ctrl+space");
        assert_eq!(keys_of(&imported.bindings, "hold"), "option_right");
        assert!(
            imported.end_keys[0].shortcut == "command+return"
                || imported.end_keys[0].shortcut == "super+return",
            "{}",
            imported.end_keys[0].shortcut
        );
    }

    /// A store from before the window followed [`same_press`] may hold two
    /// entries one press fires both of, written differently: the window
    /// now marks them, and opening the store leaves them as they are.
    #[test]
    fn a_store_with_a_pair_one_press_fires_both_of_opens_unchanged() {
        use crate::settings::testing::MemoryFile;
        let first = MemoryFile::holding(
            serde_json::to_value(crate::settings::get_default_settings()).expect("serializes"),
        );
        let mut settings = crate::settings::load(&first);
        let ends = vec![
            end("end_1795307930035", "ctrl+shift+return"),
            end("end_1795307930036", "shift+ctrl+return"),
            end("end_1795307930037", "option"),
            end("end_1795307930038", "option_right"),
            end("end_1795307930039", "ctrl+tab"),
        ];
        let instructions = vec![end("instruction_1795307930040", "control+tab")];
        settings.end_keys = ends.clone();
        settings.instruction_keys = instructions.clone();
        for values in settings.default_values.iter_mut().chain(
            settings
                .profiles
                .iter_mut()
                .map(|profile| &mut profile.values),
        ) {
            values.end_keys = ends.clone();
            values.instruction_keys = instructions.clone();
        }
        // The store as this version writes it: with the workflow of
        // these lists (`workflow::stored`).
        let _ = crate::workflow::stored::settle(
            &mut settings,
            crate::settings::system_platform(),
            None,
        );
        let stored = serde_json::to_value(&settings).expect("serializes");
        let file = MemoryFile::holding(stored.clone());
        let opened = crate::settings::load(&file);
        assert_eq!(file.writes(), 0, "the store was written");
        assert_eq!(file.stored(), Some(stored));
        assert_eq!(opened.end_keys, ends);
        assert_eq!(opened.instruction_keys, instructions);
        assert!(same_press("ctrl+shift+return", "shift+ctrl+return"));
        assert!(same_press("option", "option_right"));
        assert!(same_press("ctrl+tab", "control+tab"));
    }
}
