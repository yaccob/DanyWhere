//! A ✕ meets the dictation the overlay shows, also where that is an older one
//! than the newest (`insert_now`): the coordinator, which says what a cancel
//! found, and the board of the waits together, as the app wires them.

use super::*;
use crate::insert_now::{under_way, unless_asked, InsertNow, Offer, Offers, Waiting, OFFER_AFTER};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::time::{sleep, Duration};

const START: &str = "start_key:space";
/// Longer than the waits take to look around.
const LAG: Duration = Duration::from_millis(80);

#[derive(Clone)]
struct App {
    state: Arc<Mutex<CoordinatorState>>,
    newest: Arc<AtomicU64>,
    board: InsertNow,
}

impl Offers for App {
    fn newest(&self) -> u64 {
        self.newest.load(Ordering::SeqCst)
    }
    fn busy(&self) -> bool {
        under_way(self.state.lock().unwrap().phase())
    }
    fn told(&self, _offer: Offer) {}
}

/// What the overlay shows of the dictations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pill {
    Nothing,
    /// The newest, recorded or worked on.
    Newest(u64),
    /// An older one, with ✕ and "Insert".
    Older(u64),
}

impl App {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(CoordinatorState::new())),
            newest: Arc::default(),
            board: InsertNow::default(),
        }
    }

    fn with<R>(&self, act: impl FnOnce(&mut CoordinatorState) -> R) -> R {
        act(&mut self.state.lock().unwrap())
    }

    fn waiting(&self, session: u64) -> Arc<Waiting> {
        self.board.waiting(session, self.clone())
    }

    fn records(&self) -> u64 {
        self.with(|state| state.stage = Stage::Recording(START.to_string()));
        self.newest.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn stops(&self) {
        let end = EndChoice::Start(START.to_string());
        self.with(|state| state.begin_processing_with(START.into(), START.into(), end));
    }

    /// The flow ended; `inserts`: with a text for its paste thread.
    fn through(&self, inserts: bool) {
        self.with(|state| {
            if inserts {
                state.on_inserting();
            }
            state.on_processing_finished();
        });
    }

    fn pill(&self) -> Pill {
        if self.busy() {
            Pill::Newest(self.newest())
        } else if self.board.offer().stands {
            Pill::Older(self.board.offered_session().unwrap())
        } else {
            Pill::Nothing
        }
    }

    /// As the app's clean-up does it (`app_ports::cancel::clean_up`).
    fn cross(&self) -> Cancelling {
        let Effect::Cancel(cancelling) = self.with(CoordinatorState::on_cancel) else {
            panic!("a cancel is one");
        };
        self.board.cancel(&cancelling, self.newest());
        cancelling
    }

    /// The redo at the end of dictation `session`, answered after `redo`;
    /// whether its text went in.
    async fn redo(self, waiting: Arc<Waiting>, redo: Duration) -> bool {
        let under_way = waiting.delivers();
        let section = waiting.section(true);
        let _ = waiting.scope(unless_asked(sleep(redo))).await;
        drop(section);
        let arrives = !waiting.cancelled_or(|| panic!("on its way already"));
        drop(under_way);
        self.with(CoordinatorState::on_inserted);
        arrives
    }
}

/// The newest was cancelled, and its flow takes a while to end (a script of
/// the person's still runs): the older one has the overlay, and its ✕ is its
/// own.
#[tokio::test(start_paused = true)]
async fn the_older_ones_cross_counts_while_a_cancelled_flow_still_ends() {
    let app = App::new();
    let older = app.records();
    app.stops();
    app.through(true);
    let text = tokio::spawn(
        app.clone()
            .redo(app.waiting(older), Duration::from_secs(60)),
    );
    sleep(LAG).await;
    app.records();
    app.stops();
    sleep(OFFER_AFTER).await;
    let first = app.cross();
    assert!(first.processing && !first.inserting, "the newest alone");
    sleep(Duration::from_millis(1_200)).await;
    assert_eq!(app.pill(), Pill::Older(older));
    assert!(app.cross().inserting, "a cancel of the one shown");
    sleep(LAG).await;
    assert_eq!(app.pill(), Pill::Nothing);
    assert!(!text.await.unwrap(), "nothing comes after its cross");
    app.through(false);
    assert_eq!(app.with(|state| state.phase()), DictationPhase::Idle);
}

/// The same while a hold shortcut's key is down too short to show anything.
#[tokio::test(start_paused = true)]
async fn the_older_ones_cross_counts_beside_a_secret_recording() {
    let app = App::new();
    let older = app.records();
    app.stops();
    app.through(true);
    let text = tokio::spawn(
        app.clone()
            .redo(app.waiting(older), Duration::from_secs(60)),
    );
    sleep(OFFER_AFTER + LAG).await;
    app.records();
    app.with(|state| {
        state.hold = Some(Hold {
            pressed_at: std::time::Instant::now(),
            locked: false,
            press: Press::tap(),
            secret: true,
            keys: START.to_string(),
            tap_through: true,
            own_threshold: None,
            held_unseen: false,
        });
    });
    sleep(LAG).await;
    assert_eq!(app.pill(), Pill::Older(older));
    let cancelling = app.cross();
    assert!(cancelling.recording && cancelling.inserting);
    assert!(!text.await.unwrap());
}

/// A click aimed at the newest one's ✕, a double one's second or one the
/// newest was just too fast for, never meets the older one in its place.
#[tokio::test(start_paused = true)]
async fn a_click_at_the_newest_ones_cross_never_meets_an_older_one() {
    // How the newest ends: its recording cancelled, its flow cancelled, by
    // itself without a text.
    for ends in 0..3 {
        let app = App::new();
        let older = app.records();
        app.stops();
        app.through(true);
        let text = tokio::spawn(
            app.clone()
                .redo(app.waiting(older), Duration::from_secs(20)),
        );
        sleep(OFFER_AFTER).await;
        let newest = app.records();
        let waiting = app.waiting(newest);
        sleep(Duration::from_millis(700)).await;
        if ends > 0 {
            app.stops();
        }
        let flow = (ends > 0).then(|| waiting.held());
        sleep(Duration::from_millis(300)).await;
        assert_eq!(app.pill(), Pill::Newest(newest));
        if ends < 2 {
            app.cross();
        }
        drop(flow);
        if ends > 0 {
            app.through(false);
        }
        for later in [70, 230, 600] {
            sleep(Duration::from_millis(later)).await;
            assert_eq!(app.pill(), Pill::Nothing, "end {ends}, {later} ms on");
        }
        sleep(Duration::from_millis(300)).await;
        assert_eq!(app.pill(), Pill::Older(older), "end {ends}");
        assert!(text.await.unwrap(), "end {ends}: its text arrives");
    }
}

/// Dictations one after the other with overlapping redos, and a person who
/// clicks the ✕ up to 400 ms after a look. Said on its own: a ✕ takes along
/// the newest while that shows, else every one whose text is on its way; the
/// pill under a click is the one looked at, a newer recording's or none, never
/// an older one's that came meanwhile; every other text arrives once.
#[tokio::test(start_paused = true)]
async fn random_crosses_meet_what_shows() {
    let (mut newest_hit, mut older_hit, mut arrived) = (0, 0, 0);
    for seed in 1..=300u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let app = App::new();
        let plans: Vec<_> = (0..4)
            .map(|_| (below(4_000), below(2_500), below(3_000), below(20_000)))
            .collect();
        let clicks: Vec<_> = (0..9).map(|_| (below(3_500), below(400))).collect();
        // Which dictations a ✕ took along, whose own it was, and whose text
        // was handed over.
        let taken = Mutex::new([false; 5]);
        let own = Mutex::new([false; 5]);
        let on_its_way = Mutex::new([false; 5]);
        let mut texts = Vec::new();
        let speaking = async {
            for (pause, records, works, redo) in plans {
                sleep(Duration::from_millis(pause)).await;
                let session = app.records();
                sleep(Duration::from_millis(records)).await;
                if taken.lock().unwrap()[session as usize] {
                    continue;
                }
                app.stops();
                let waiting = app.waiting(session);
                let flow = waiting.held();
                sleep(Duration::from_millis(works)).await;
                // Cancelled, it still takes until here to end.
                let inserts = !taken.lock().unwrap()[session as usize];
                if inserts {
                    on_its_way.lock().unwrap()[session as usize] = true;
                    let redo = app
                        .clone()
                        .redo(waiting.clone(), Duration::from_millis(redo));
                    texts.push((session, tokio::spawn(redo)));
                    tokio::task::yield_now().await;
                }
                app.through(inserts);
                drop(flow);
            }
        };
        let person = async {
            for (pause, aims) in clicks {
                sleep(Duration::from_millis(pause)).await;
                let seen = app.pill();
                sleep(Duration::from_millis(aims)).await;
                let under = app.pill();
                if let Pill::Newest(session) | Pill::Older(session) = under {
                    own.lock().unwrap()[session as usize] = true;
                }
                match under {
                    Pill::Nothing => continue,
                    Pill::Newest(session) => {
                        taken.lock().unwrap()[session as usize] = true;
                        newest_hit += 1;
                    }
                    Pill::Older(session) => {
                        // It came into the place of what the person saw.
                        if let Pill::Newest(other) | Pill::Older(other) = seen {
                            assert_eq!(other, session, "seed {seed}: another one's cross");
                        }
                        older_hit += 1;
                        let mut taken = taken.lock().unwrap();
                        for (id, on) in on_its_way.lock().unwrap().iter().enumerate() {
                            taken[id] |= *on;
                        }
                    }
                }
                app.cross();
            }
        };
        tokio::join!(speaking, person);
        let (taken, own) = (*taken.lock().unwrap(), *own.lock().unwrap());
        for (session, text) in texts {
            let went_in = text.await.unwrap();
            // One in before an older one's ✕ came keeps its place.
            assert!(
                went_in || taken[session as usize],
                "seed {seed}: {session} lost"
            );
            assert!(
                !went_in || !own[session as usize],
                "seed {seed}: {session} came"
            );
            arrived += u32::from(went_in);
        }
        assert_eq!(app.with(|state| state.phase()), DictationPhase::Idle);
    }
    assert!(
        newest_hit > 100 && older_hit > 30 && arrived > 100,
        "{newest_hit} {older_hit} {arrived}"
    );
}
