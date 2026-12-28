//! The same rules told a second time, for [`super::by_chance`]: every
//! millisecond is played, each key by itself says what became of it, and the
//! events are only put into the order of their moments at the end. Nothing
//! here waits, blocks or looks ahead.

use super::*;

/// What a key is at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Finger {
    Off,
    On,
    /// It went up at a moment, which may still turn out a bounce; the number
    /// is the place the release has among those of its moment.
    Leaving(u64, usize),
    /// On, but no event any more until it goes up.
    Silent,
    SilentLeaving(u64),
}

struct Key {
    name: &'static str,
    finger: Finger,
    /// Its press as reported.
    since: u64,
    /// Its place among the reports.
    pressed: usize,
    last_press: Option<u64>,
    hold: HoldTime,
    held_back: bool,
    unheard: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum HoldTime {
    Clock,
    Library,
    Passed,
}

/// An event: its moment, its kind and its place there, and what it is.
type Told = (u64, u8, usize, String);

/// The events of `given` on the keys `names`, up to `until`.
pub(super) fn told(
    lost_release: LostRelease,
    names: &[&'static str],
    given: &[Report],
    until: u64,
) -> Vec<String> {
    let mut keys: Vec<Key> = names
        .iter()
        .map(|name| Key {
            name,
            finger: Finger::Off,
            since: 0,
            pressed: 0,
            last_press: None,
            hold: HoldTime::Passed,
            held_back: false,
            unheard: false,
        })
        .collect();
    let mut out: Vec<Told> = Vec::new();
    let mut place = 0;
    for now in 0..=until {
        for key in &mut keys {
            key.holds(now, &mut out);
        }
        for key in &mut keys {
            match key.finger {
                Finger::Leaving(at, of) if now >= at + 50 => key.leaves(at, of, &mut out),
                Finger::SilentLeaving(at) if now >= at + 50 => key.finger = Finger::Off,
                _ => {}
            }
        }
        for report in given.iter().filter(|report| report.at_ms == now) {
            if report.own {
                continue;
            }
            let index = names.iter().position(|name| *name == report.keys).unwrap();
            place += 1;
            let mut counts: Vec<String> = Vec::new();
            // A press of its own, also where it is no event.
            let mut own_press = false;
            let key = &mut keys[index];
            match report.what {
                What::Down(down) => {
                    let bounces =
                        !down.held_back && key.last_press.is_some_and(|last| now < last + 30);
                    let new = match key.finger {
                        Finger::Off if bounces && down.repeat != Repeat::Yes => {
                            key.finger = Finger::Silent;
                            key.held_back = false;
                            key.unheard = false;
                            false
                        }
                        Finger::Off => down.repeat != Repeat::Yes,
                        Finger::Leaving(..) => {
                            key.finger = Finger::On;
                            // The hold time may have passed meanwhile.
                            key.holds(now, &mut out);
                            false
                        }
                        Finger::SilentLeaving(_) => {
                            key.finger = Finger::Silent;
                            false
                        }
                        Finger::Silent => down.repeat == Repeat::No && !key.unheard && !bounces,
                        Finger::On => {
                            own_press = down.repeat == Repeat::No && !key.unheard && !bounces;
                            let lost = own_press && lost_release == LostRelease::ReleaseFirst;
                            if lost {
                                counts.push(format!("release {} (lost)", key.name));
                            }
                            lost
                        }
                    };
                    if new {
                        counts.push(format!("press {}", key.name));
                        key.finger = Finger::On;
                        key.since = now;
                        key.pressed = place;
                        key.last_press = Some(now);
                        key.held_back = down.held_back;
                        key.unheard = false;
                        key.hold = match down.hold_reported {
                            true => HoldTime::Library,
                            false => HoldTime::Clock,
                        };
                    }
                }
                What::Held if key.finger == Finger::On && key.hold == HoldTime::Library => {
                    key.hold = HoldTime::Passed;
                    counts.push(format!("hold {}", key.name));
                }
                What::Held => {}
                What::Up => {
                    key.finger = match key.finger {
                        Finger::On if key.held_back => {
                            counts.push(format!("release {}", key.name));
                            Finger::Off
                        }
                        Finger::On => Finger::Leaving(now, place),
                        Finger::Silent if key.held_back => Finger::Off,
                        Finger::Silent => Finger::SilentLeaving(now),
                        other => other,
                    };
                    key.unheard = false;
                }
                What::Unheard => {
                    key.unheard |= matches!(key.finger, Finger::On | Finger::Silent);
                }
            }
            if key.unheard && key.hold == HoldTime::Library {
                key.hold = HoldTime::Clock;
                // It may have passed long ago, before what was told since.
                let (due, on) = (key.since + HOLD, key.finger == Finger::On);
                let (told, after) = told_last(&keys, &out);
                if on && due <= now {
                    let key = &mut keys[index];
                    key.hold = HoldTime::Passed;
                    let (at, kind, of) = match due > told {
                        true => (due, 0, key.pressed),
                        false => (told, 1, after),
                    };
                    out.push((at, kind, of, format!("hold {}", key.name)));
                }
            }
            // What counts now leaves no doubt about a release before it.
            if own_press || !counts.is_empty() {
                for key in &mut keys {
                    if let Finger::Leaving(at, of) = key.finger {
                        key.leaves(at, of, &mut out);
                    }
                }
            }
            for what in counts {
                out.push((now, 1, place, what));
            }
        }
    }
    out.sort_by_key(|(at, kind, place, _)| (*at, *kind, *place));
    out.into_iter()
        .map(|(at, _, _, what)| format!("{at} {what}"))
        .collect()
}

/// The moment of the last event that is sure, and its place there: what comes
/// after a release that may still be a bounce isn't told yet.
fn told_last(keys: &[Key], out: &[Told]) -> (u64, usize) {
    let leaving = keys.iter().filter_map(|key| match key.finger {
        Finger::Leaving(at, _) => Some(at),
        _ => None,
    });
    let sure = leaving.min().unwrap_or(u64::MAX);
    let told = out.iter().filter(|(at, ..)| *at <= sure);
    let last = told.max_by_key(|(at, kind, place, _)| (*at, *kind, *place));
    last.map_or((0, 0), |(at, _, place, _)| (*at, *place))
}

impl Key {
    /// Its hold time, where it has passed by `now`.
    fn holds(&mut self, now: u64, out: &mut Vec<Told>) {
        let due = self.since + HOLD;
        if self.finger == Finger::On && self.hold == HoldTime::Clock && now >= due {
            self.hold = HoldTime::Passed;
            out.push((due, 0, self.pressed, format!("hold {}", self.name)));
        }
    }

    /// It really went up at `at`, the `of`th thing that happened.
    fn leaves(&mut self, at: u64, of: usize, out: &mut Vec<Told>) {
        self.finger = Finger::Off;
        out.push((at, 1, of, format!("release {}", self.name)));
    }
}
