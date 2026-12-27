use super::*;
use std::sync::atomic::AtomicUsize;

mod overlap;

/// What the app was told, and whether the dictation is the newest.
#[derive(Clone)]
struct App {
    newest: Arc<AtomicBool>,
    told: Arc<Mutex<Vec<bool>>>,
    looks: Arc<AtomicUsize>,
}

impl App {
    fn new() -> Self {
        Self {
            newest: Arc::new(AtomicBool::new(true)),
            told: Arc::default(),
            looks: Arc::default(),
        }
    }

    fn told(&self) -> Vec<bool> {
        self.told.lock().unwrap().clone()
    }
}

impl Offers for App {
    fn newest(&self) -> u64 {
        if self.newest.load(Ordering::SeqCst) {
            1
        } else {
            2
        }
    }
    /// The newer one records.
    fn busy(&self) -> bool {
        !self.newest.load(Ordering::SeqCst)
    }
    fn told(&self, offer: Offer) {
        self.told.lock().unwrap().push(offer.stands);
    }
    fn still_offered(&self, _offer: Offer, _older: bool) {
        self.looks.fetch_add(1, Ordering::SeqCst);
    }
}

/// A click on what is offered now; whether it counted.
fn click(board: &InsertNow) -> bool {
    let offer = board.offer();
    offer.stands && board.ask(offer.turn)
}

async fn answer_after(ms: u64) -> &'static str {
    tokio::time::sleep(Duration::from_millis(ms)).await;
    "answer"
}

#[tokio::test(start_paused = true)]
async fn a_short_wait_offers_nothing_and_gives_the_answer() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(1, app.clone());
    let section = waiting.section(true);
    let answer = waiting.scope(unless_asked(answer_after(4_900))).await;
    assert_eq!(answer, Ok("answer"));
    drop(section);
    assert!(app.told().is_empty());
    assert!(!click(&board));
    assert!(!waiting.asked());
}

#[tokio::test(start_paused = true)]
async fn it_is_offered_after_five_seconds_and_an_ask_ends_the_wait() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(1, app.clone());
    let _section = waiting.section(true);
    let clicks = async {
        tokio::time::sleep(Duration::from_millis(4_900)).await;
        assert!(!board.offer().stands && !click(&board), "too early");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(board.offer().stands);
        assert_eq!(app.told(), [true]);
        assert!(click(&board));
        assert!(!click(&board), "a second click does nothing");
    };
    let started = Instant::now();
    let (answer, ()) = tokio::join!(waiting.scope(unless_asked(answer_after(600_000))), clicks);
    assert_eq!(answer, Err(AskedFor));
    assert!(started.elapsed() < Duration::from_millis(5_200));
    assert_eq!(app.told(), [true, false]);
    assert!(app.looks.load(Ordering::SeqCst) > 0);
    // Asked once, it waits for nothing any more.
    let again = waiting
        .scope(unless_asked(std::future::pending::<()>()))
        .await;
    assert_eq!(again, Err(AskedFor));
}

/// The names' check and what follows it are one wait for the person.
#[tokio::test(start_paused = true)]
async fn the_time_counts_over_the_waits_of_one_section_and_anew_in_the_next() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(1, app.clone());
    let section = waiting.section(true);
    for _ in 0..2 {
        let answer = waiting.scope(unless_asked(answer_after(3_000))).await;
        assert_eq!(answer, Ok("answer"));
    }
    assert_eq!(app.told(), [true]);
    drop(section);
    assert_eq!(app.told(), [true, false]);
    let _next = waiting.section(true);
    let answer = waiting.scope(unless_asked(answer_after(3_000))).await;
    assert_eq!(answer, Ok("answer"));
    assert_eq!(app.told(), [true, false]);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_offered_without_a_text_a_section_or_a_dictation() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(1, app.clone());
    // No section.
    let answer = waiting.scope(unless_asked(answer_after(9_000))).await;
    assert_eq!(answer, Ok("answer"));
    // No text.
    let section = waiting.section(false);
    let answer = waiting.scope(unless_asked(answer_after(9_000))).await;
    assert_eq!(answer, Ok("answer"));
    drop(section);
    // No dictation: History's jobs.
    assert_eq!(unless_asked(answer_after(9_000)).await, Ok("answer"));
    assert!(!asked());
    assert!(app.told().is_empty());
}

/// A request that hasn't begun doesn't begin any more: its first step would
/// already send it.
#[tokio::test(start_paused = true)]
async fn after_an_ask_no_further_request_begins() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(1, app.clone());
    let _section = waiting.section(true);
    let first = tokio::join!(
        waiting.scope(unless_asked(std::future::pending::<()>())),
        async {
            tokio::time::sleep(Duration::from_secs(6)).await;
            assert!(click(&board));
        }
    );
    assert_eq!(first.0, Err(AskedFor));
    let begun = AtomicBool::new(false);
    let second = async { begun.store(true, Ordering::SeqCst) };
    assert_eq!(waiting.scope(unless_asked(second)).await, Err(AskedFor));
    assert!(!begun.load(Ordering::SeqCst));
}

/// A cancel drops the whole wait: the offer goes with it.
#[tokio::test(start_paused = true)]
async fn a_dropped_section_takes_the_offer_back() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(1, app.clone());
    let section = waiting.section(true);
    let wait = waiting.scope(unless_asked(std::future::pending::<()>()));
    let cut = tokio::time::timeout(Duration::from_secs(6), wait).await;
    assert!(cut.is_err());
    assert!(board.offer().stands);
    drop(section);
    assert!(!board.offer().stands && !click(&board));
    assert_eq!(app.told(), [true, false]);
}

/// A call that blocks its thread, as the redo at a dictation's end does.
#[test]
fn an_ask_ends_a_wait_inside_a_blocking_call() {
    let board = InsertNow::offering_after(Duration::ZERO);
    let waiting = board.waiting(1, App::new());
    let _section = waiting.section(true);
    let clicks = std::thread::spawn({
        let board = board.clone();
        move || {
            while !click(&board) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    });
    let ended = waiting.scope_blocking(|| {
        assert!(!asked());
        let ended = crate::runtime::block_on(unless_asked(std::future::pending::<()>()));
        assert!(asked());
        ended
    });
    assert_eq!(ended, Err(AskedFor));
    clicks.join().unwrap();
}

/// Random orders of the answer, clicks and a newer dictation, against the
/// rule said again on its own: the first click from the fifth second on,
/// before the answer and before a newer dictation, decides; else the answer.
#[tokio::test(start_paused = true)]
async fn random_orders_go_by_the_rule() {
    // A small generator of its own, so that a failure's seed plays it again.
    for seed in 1..=2_000u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        // Moments 100 ms apart, clicks and the rest between the answers'.
        let answer_at = 100 * below(100);
        let clicks: Vec<u64> = (0..below(4)).map(|_| 100 * below(100) + 50).collect();
        let newer_at = (below(3) == 0).then(|| 100 * below(100) + 70);
        let (board, app) = (InsertNow::default(), App::new());
        let waiting = board.waiting(1, app.clone());
        let section = waiting.section(true);

        let mut moments: Vec<(u64, bool)> = clicks.iter().map(|at| (*at, true)).collect();
        moments.extend(newer_at.map(|at| (at, false)));
        moments.sort_unstable();
        let started = Instant::now();
        let person = async {
            for (at, clicks) in &moments {
                tokio::time::sleep_until(started + Duration::from_millis(*at)).await;
                if *clicks {
                    click(&board);
                } else {
                    app.newest.store(false, Ordering::SeqCst);
                }
            }
        };
        let wait = async {
            let answer = waiting.scope(unless_asked(answer_after(answer_at))).await;
            drop(section);
            answer
        };
        let (answer, ()) = tokio::join!(wait, person);

        let asks = clicks
            .iter()
            .any(|at| *at > 5_000 && *at < answer_at && newer_at.is_none_or(|newer| *at < newer));
        assert_eq!(
            answer.is_err(),
            asks,
            "seed {seed}: answer at {answer_at}, clicks {clicks:?}, newer {newer_at:?}"
        );
        assert_eq!(waiting.asked(), asks, "seed {seed}");
        // The button never stays: each offer is taken back once.
        let told = app.told();
        assert!(
            told.is_empty() || told == [true, false],
            "seed {seed}: {told:?}"
        );
        assert!(!board.offer().stands, "seed {seed}");
    }
}
