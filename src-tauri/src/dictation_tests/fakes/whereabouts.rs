//! DanyWhere: where each thread of a test dictation is, as `FakePorts`
//! notes it: the port calls it is in now (a call inside another one after
//! it), the one it left last, and the last event it recorded, each with
//! its time. A dictation that doesn't finish names them
//! ([`FakePorts::expect_finished`](super::FakePorts::expect_finished)), so
//! a hang on a machine where no debugger runs says which thread waits in
//! which call.

use std::sync::Mutex;
use std::thread::ThreadId;
use std::time::Instant;

/// Every thread that called a port, in the order it first did.
#[derive(Default)]
pub struct Whereabouts(Mutex<Vec<Spot>>);

struct Spot {
    thread: ThreadId,
    name: Option<String>,
    /// The calls it is in, the outermost first, each since when.
    inside: Vec<(&'static str, Instant)>,
    /// The call it left last, and when.
    left: Option<(&'static str, Instant)>,
    /// The kind of the event it recorded last, and when.
    event: Option<(String, Instant)>,
}

/// A call under way; leaving it is noted when it is dropped.
#[must_use]
pub struct Visit<'a> {
    whereabouts: &'a Whereabouts,
    what: &'static str,
}

impl Drop for Visit<'_> {
    fn drop(&mut self) {
        let what = self.what;
        self.whereabouts.with_spot(|spot| {
            if let Some(at) = spot.inside.iter().rposition(|(call, _)| *call == what) {
                spot.inside.remove(at);
            }
            spot.left = Some((what, Instant::now()));
        });
    }
}

impl Whereabouts {
    fn with_spot(&self, change: impl FnOnce(&mut Spot)) {
        let me = std::thread::current();
        let mut spots = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = match spots.iter().position(|spot| spot.thread == me.id()) {
            Some(at) => at,
            None => {
                spots.push(Spot {
                    thread: me.id(),
                    name: me.name().map(str::to_string),
                    inside: Vec::new(),
                    left: None,
                    event: None,
                });
                spots.len() - 1
            }
        };
        change(&mut spots[at]);
    }

    /// This thread enters the call `what` and is in it until the visit is
    /// dropped.
    pub fn enter(&self, what: &'static str) -> Visit<'_> {
        self.with_spot(|spot| spot.inside.push((what, Instant::now())));
        Visit {
            whereabouts: self,
            what,
        }
    }

    /// This thread recorded an event of the kind `kind`.
    pub fn recorded(&self, kind: String) {
        self.with_spot(|spot| spot.event = Some((kind, Instant::now())));
    }

    /// One line per thread, as `now` sees it: where it is, what it left
    /// last and its last event, each with how long ago.
    pub fn lines(&self, now: Instant) -> Vec<String> {
        let ago = |at: Instant| format!("{:?} ago", now.saturating_duration_since(at));
        let spots = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        spots
            .iter()
            .map(|spot| {
                let name = spot.name.as_deref().unwrap_or("unnamed");
                let inside = if spot.inside.is_empty() {
                    "in no port call".to_string()
                } else {
                    format!(
                        "in {}",
                        spot.inside
                            .iter()
                            .map(|(call, at)| format!("{call} (since {})", ago(*at)))
                            .collect::<Vec<_>>()
                            .join(" > ")
                    )
                };
                let left = spot
                    .left
                    .map(|(call, at)| format!(", left {call} {}", ago(at)))
                    .unwrap_or_default();
                let event = spot
                    .event
                    .as_ref()
                    .map(|(kind, at)| format!(", recorded {kind} {}", ago(*at)))
                    .unwrap_or_default();
                format!("{name} ({:?}): {inside}{left}{event}", spot.thread)
            })
            .collect()
    }
}

/// The kind of an event in its `Debug` form: its name without its fields.
pub fn kind_of(debug: &str) -> String {
    debug
        .split(['(', ' ', '{'])
        .next()
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_inside_a_call_is_named_with_the_call_and_what_it_left() {
        let whereabouts = Whereabouts::default();
        {
            let _done = whereabouts.enter("save_entry");
        }
        whereabouts.recorded(kind_of("Paste { text: \"hello\" }"));
        let _outer = whereabouts.enter("spawn_paste");
        let _inner = whereabouts.enter("paste");
        let lines = whereabouts.lines(Instant::now());
        assert_eq!(lines.len(), 1, "{lines:?}");
        let line = &lines[0];
        assert!(line.contains("in spawn_paste (since "), "{line}");
        assert!(line.contains(" > paste (since "), "{line}");
        assert!(line.contains(", left save_entry "), "{line}");
        assert!(line.contains(", recorded Paste "), "{line}");
    }

    #[test]
    fn each_thread_has_a_line_of_its_own() {
        let whereabouts = std::sync::Arc::new(Whereabouts::default());
        let other = std::sync::Arc::clone(&whereabouts);
        std::thread::Builder::new()
            .name("paste".into())
            .spawn(move || {
                let visit = other.enter("record_entry_delivered");
                std::mem::forget(visit);
            })
            .unwrap()
            .join()
            .unwrap();
        let _here = whereabouts.enter("transcribe");
        let lines = whereabouts.lines(Instant::now());
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines[0].starts_with("paste (") && lines[0].contains("in record_entry_delivered"),
            "{lines:?}"
        );
        assert!(lines[1].contains("in transcribe"), "{lines:?}");
    }
}
