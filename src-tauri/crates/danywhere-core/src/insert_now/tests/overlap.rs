//! Dictations that overlap: whose wait is offered, and whose a click ends.

use super::super::*;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

/// The app's sessions, which every dictation's wait asks about.
#[derive(Clone, Default)]
struct App {
    newest: Arc<AtomicU64>,
    busy: Arc<AtomicBool>,
    told: Arc<Mutex<Vec<Offer>>>,
    /// Whether the offer was an older dictation's, at the last look.
    older: Arc<AtomicBool>,
}

impl Offers for App {
    fn newest(&self) -> u64 {
        self.newest.load(Ordering::SeqCst)
    }
    fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }
    fn told(&self, offer: Offer) {
        self.told.lock().unwrap().push(offer);
    }
    fn still_offered(&self, _offer: Offer, older: bool) {
        self.older.store(older, Ordering::SeqCst);
    }
}

impl App {
    fn begins(&self, session: u64) {
        self.newest.store(session, Ordering::SeqCst);
        self.busy.store(true, Ordering::SeqCst);
    }
    fn through(&self) {
        self.busy.store(false, Ordering::SeqCst);
    }
}

const LAG: Duration = Duration::from_millis(60);

/// The session offered now.
fn offered(board: &InsertNow) -> Option<u64> {
    let stand = board.0.stand();
    stand.offered.as_ref().map(|waiting| waiting.session)
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Waits without an answer until it is asked or cancelled.
async fn waits(waiting: Arc<Waiting>) {
    let _section = waiting.section(true);
    let ended = waiting.scope(unless_asked(std::future::pending::<()>()));
    assert_eq!(ended.await, Err(AskedFor));
}

#[tokio::test(start_paused = true)]
async fn the_older_ones_are_offered_in_turn_once_the_newest_is_over() {
    let (board, app) = (InsertNow::default(), App::default());
    let [one, two, three] = [1, 2, 3].map(|session| board.waiting(session, app.clone()));
    app.begins(1);
    app.through();
    let person = async {
        tokio::time::sleep(ms(5_100)).await;
        assert_eq!(offered(&board), Some(1));
        assert!(!app.older.load(Ordering::SeqCst));
        app.begins(3);
        let recording = three.held();
        tokio::time::sleep(LAG).await;
        assert_eq!(offered(&board), None, "a newer one records");
        tokio::time::sleep(ms(20_000)).await;
        assert_eq!(offered(&board), None);
        // Its text is on its way in: it still isn't over.
        app.through();
        tokio::time::sleep(ms(2_000)).await;
        assert_eq!(offered(&board), None);
        drop(recording);
        // Not at once: a click at the newest one's ✕ may still come.
        tokio::time::sleep(ms(900)).await;
        assert_eq!(offered(&board), None);
        tokio::time::sleep(ms(200)).await;
        assert_eq!(offered(&board), Some(1), "the oldest");
        assert!(app.older.load(Ordering::SeqCst));
        let seen = board.offer();
        assert!(board.ask(seen.turn));
        assert!(!board.ask(seen.turn));
        // A second click of a double one meets nobody.
        tokio::time::sleep(ms(900)).await;
        assert_eq!(offered(&board), None);
        tokio::time::sleep(ms(200)).await;
        assert_eq!(offered(&board), Some(2));
        assert!(!board.ask(seen.turn), "a click for the first");
        assert!(!two.asked());
        assert!(board.ask(board.offer().turn));
    };
    tokio::join!(waits(one.clone()), waits(two.clone()), person);
    assert!(one.asked() && two.asked() && !three.asked());
    let turns: Vec<u32> = app.told.lock().unwrap().iter().map(|o| o.turn).collect();
    assert!(turns.windows(2).all(|pair| pair[0] < pair[1]), "{turns:?}");
}

/// A newer dictation dropped or cancelled takes no older one along; a cancel
/// once every flow ended meets all whose text is on its way in.
#[tokio::test(start_paused = true)]
async fn a_cancel_ends_the_waits_it_meets_and_no_older_one() {
    let (board, app) = (InsertNow::default(), App::default());
    let [one, two] = [1, 2].map(|session| board.waiting(session, app.clone()));
    app.begins(1);
    app.through();
    let _on_its_way = one.delivers();
    let person = async {
        app.begins(2);
        let flow = two.held();
        let recording = Cancelling {
            recording: true,
            ..Default::default()
        };
        board.cancel(&recording, 2);
        assert!(!one.cancelled() && !two.cancelled());
        let processing = Cancelling {
            processing: true,
            ..Default::default()
        };
        board.cancel(&processing, 2);
        assert!(!one.cancelled_or(|| true), "its own cancels alone");
        assert!(two.cancelled_or(|| false));
        assert!(!one.asked());
        app.through();
        // Cancelled, though its flow still ends: the older one's turn.
        tokio::time::sleep(OFFER_AFTER + LAG).await;
        assert_eq!(offered(&board), Some(1));
        drop(flow);
        let inserting = Cancelling {
            inserting: true,
            ..Default::default()
        };
        board.cancel(&inserting, 2);
        assert_eq!(offered(&board), None);
        assert!(one.cancelled_or(|| false));
    };
    tokio::join!(waits(one.clone()), person);
    // Before its text is on its way, any cancel since its recording counts.
    assert!(board.waiting(3, app).cancelled_or(|| true));
}

#[test]
fn a_dictation_under_way_is_one_that_shows_and_was_not_cancelled() {
    use crate::transcription_coordinator::FlowStep;
    let recording = |shown| DictationPhase::Recording {
        locked: false,
        shown,
    };
    let processing = |cancelled| DictationPhase::Processing {
        step: FlowStep::PostProcessing,
        cancelled,
    };
    for (phase, expected) in [
        (DictationPhase::Idle, false),
        (DictationPhase::Starting, true),
        (recording(true), true),
        (recording(false), false),
        (processing(false), true),
        (processing(true), false),
        (DictationPhase::Inserting, false),
    ] {
        assert_eq!(under_way(phase), expected, "{phase:?}");
    }
}

/// How far one dictation is, as its own run says it.
#[derive(Clone, Copy, Default, Debug)]
struct Stands {
    /// Since when it waits for a model.
    waits: Option<Instant>,
    begun: bool,
    /// Recording, or its flow works on it.
    busy: bool,
    over: bool,
    clicked: bool,
    cancelled: bool,
    arrived: u32,
}

/// The rule, said on its own: the newest alone while anything of it is still
/// to come, else the first of the others that waits; five seconds each.
fn by_the_rule(all: &[Stands]) -> Option<usize> {
    let offers = |one: &Stands| {
        let long = one
            .waits
            .is_some_and(|since| since.elapsed() >= OFFER_AFTER);
        long && !one.over && !one.clicked && !one.cancelled
    };
    let newest = all.iter().rposition(|one| one.begun)?;
    if !all[newest].over && !all[newest].cancelled {
        return offers(&all[newest]).then_some(newest);
    }
    all.iter().position(offers)
}

/// Three to five dictations whose redos overlap, recordings dropped,
/// cancels of everything, and clicks that name an offer seen up to a second
/// and a half before: where [`by_the_rule`] stood still, the board offers
/// just that one; a click ends the wait of the one it saw or none; every
/// text arrives once, a cancelled one never after its cancel.
#[tokio::test(start_paused = true)]
async fn random_overlaps_go_by_the_rule() {
    let (mut hits, mut misses, mut olders, mut settled) = (0, 0, 0, 0);
    for seed in 1..=150u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let (board, app) = (InsertNow::default(), App::default());
        let count = 3 + below(3) as usize;
        let all = Arc::new(Mutex::new(vec![Stands::default(); count]));
        let mut plans = Vec::new();
        for _ in 0..count {
            let dropped = below(5) == 0;
            plans.push((below(3_000), below(4_000), dropped, 1 + below(25_000)));
        }
        let mut waits = Vec::new();
        let speaking = async {
            for (id, (pause, records, dropped, redo)) in plans.iter().copied().enumerate() {
                tokio::time::sleep(ms(pause)).await;
                let session = id as u64 + 1;
                app.begins(session);
                all.lock().unwrap()[id] = Stands {
                    begun: true,
                    busy: true,
                    ..Default::default()
                };
                tokio::time::sleep(ms(records)).await;
                if dropped {
                    app.through();
                    let mut all = all.lock().unwrap();
                    all[id].cancelled = true;
                    all[id].over = true;
                    all[id].busy = false;
                    continue;
                }
                let waiting = board.waiting(session, app.clone());
                let on_its_way = waiting.delivers();
                app.through();
                let all = all.clone();
                all.lock().unwrap()[id].busy = false;
                waits.push(tokio::spawn(async move {
                    let section = waiting.section(true);
                    all.lock().unwrap()[id].waits = Some(Instant::now());
                    let answer = waiting
                        .scope(unless_asked(tokio::time::sleep(ms(redo))))
                        .await;
                    drop(section);
                    let mut all = all.lock().unwrap();
                    if !waiting.cancelled_or(|| panic!("on its way already")) {
                        all[id].arrived += 1;
                    }
                    assert!(answer.is_ok() || all[id].clicked || all[id].cancelled);
                    all[id].over = true;
                    all[id].waits = None;
                    drop(on_its_way);
                }));
            }
            for wait in waits {
                wait.await.unwrap();
            }
        };
        let mut clicks = Vec::new();
        for _ in 0..8 {
            clicks.push((below(6_000), below(1_500), below(40) == 0));
        }
        let person = async {
            for (pause, aims, cancels) in clicks {
                tokio::time::sleep(ms(pause)).await;
                if cancels && !all.lock().unwrap().iter().any(|one| one.busy) {
                    let inserting = Cancelling {
                        inserting: true,
                        ..Default::default()
                    };
                    let mut all = all.lock().unwrap();
                    board.cancel(&inserting, app.newest());
                    for one in all.iter_mut().filter(|one| one.begun && !one.over) {
                        one.cancelled = true;
                    }
                }
                let (offer, seen) = (board.offer(), offered(&board));
                tokio::time::sleep(ms(aims)).await;
                let mut all = all.lock().unwrap();
                let before = all.clone();
                if board.ask(offer.turn) {
                    let id = seen.expect("an offer that stood") as usize - 1;
                    assert!(!before[id].clicked && !before[id].cancelled, "seed {seed}");
                    assert!(!before[id].over, "seed {seed}");
                    all[id].clicked = true;
                    hits += 1;
                    olders += usize::from(app.newest() != seen.unwrap());
                } else {
                    misses += 1;
                }
            }
        };
        let watching = async {
            let mut still = (None, Instant::now());
            loop {
                tokio::time::sleep(ms(10)).await;
                let now = by_the_rule(&all.lock().unwrap());
                if now != still.0 {
                    still = (now, Instant::now());
                }
                if still.1.elapsed() > BETWEEN + LAG {
                    let offered = offered(&board).map(|session| session as usize - 1);
                    assert_eq!(offered, now, "seed {seed}: {:?}", all.lock().unwrap());
                    settled += usize::from(now.is_some());
                }
            }
        };
        let running = async { tokio::join!(speaking, person) };
        tokio::select! {
            _ = running => {}
            () = watching => unreachable!(),
        }
        for (id, one) in all.lock().unwrap().iter().enumerate() {
            let expected = u32::from(!one.cancelled);
            assert_eq!(one.arrived, expected, "seed {seed}: {id} {one:?}");
        }
        assert!(!board.offer().stands, "seed {seed}");
    }
    assert!(
        hits > 50 && misses > 50 && olders > 20 && settled > 500,
        "{hits} {misses} {olders} {settled}"
    );
}
