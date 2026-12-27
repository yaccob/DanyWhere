use super::*;
use std::sync::atomic::AtomicUsize;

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
    fn newest(&self) -> bool {
        self.newest.load(Ordering::SeqCst)
    }
    fn told(&self, offered: bool) {
        self.told.lock().unwrap().push(offered);
    }
    fn still_offered(&self) {
        self.looks.fetch_add(1, Ordering::SeqCst);
    }
}

async fn answer_after(ms: u64) -> &'static str {
    tokio::time::sleep(Duration::from_millis(ms)).await;
    "answer"
}

#[tokio::test(start_paused = true)]
async fn a_short_wait_offers_nothing_and_gives_the_answer() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(app.clone());
    let section = waiting.section(true);
    let answer = waiting.scope(unless_asked(answer_after(4_900))).await;
    assert_eq!(answer, Ok("answer"));
    drop(section);
    assert!(app.told().is_empty());
    assert!(!board.ask());
    assert!(!waiting.asked());
}

#[tokio::test(start_paused = true)]
async fn it_is_offered_after_five_seconds_and_an_ask_ends_the_wait() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(app.clone());
    let _section = waiting.section(true);
    let clicks = async {
        tokio::time::sleep(Duration::from_millis(4_900)).await;
        assert!(!board.offered() && !board.ask(), "too early");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(board.offered());
        assert_eq!(app.told(), [true]);
        assert!(board.ask());
        assert!(!board.ask(), "a second click does nothing");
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
    let waiting = board.waiting(app.clone());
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
    let waiting = board.waiting(app.clone());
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

/// A dictation that begins while an older one's text is redone has the
/// overlay: the older one's offer goes, and never comes back over it.
/// A request that hasn't begun doesn't begin any more: its first step would
/// already send it.
#[tokio::test(start_paused = true)]
async fn after_an_ask_no_further_request_begins() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(app.clone());
    let _section = waiting.section(true);
    let first = tokio::join!(
        waiting.scope(unless_asked(std::future::pending::<()>())),
        async {
            tokio::time::sleep(Duration::from_secs(6)).await;
            assert!(board.ask());
        }
    );
    assert_eq!(first.0, Err(AskedFor));
    let begun = AtomicBool::new(false);
    let second = async { begun.store(true, Ordering::SeqCst) };
    assert_eq!(waiting.scope(unless_asked(second)).await, Err(AskedFor));
    assert!(!begun.load(Ordering::SeqCst));
}

#[tokio::test(start_paused = true)]
async fn only_the_newest_dictation_is_offered() {
    let board = InsertNow::default();
    let (old, new) = (App::new(), App::new());
    let (first, second) = (board.waiting(old.clone()), board.waiting(new.clone()));
    let (_a, _b) = (first.section(true), second.section(true));
    let begins = async {
        tokio::time::sleep(Duration::from_millis(5_500)).await;
        assert_eq!(old.told(), [true]);
        old.newest.store(false, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!board.offered() && !board.ask());
        let later = async {
            tokio::time::sleep(Duration::from_millis(5_100)).await;
            assert!(board.ask());
        };
        let (answer, ()) = tokio::join!(second.scope(unless_asked(answer_after(60_000))), later);
        assert_eq!(answer, Err(AskedFor));
    };
    let (answer, ()) = tokio::join!(first.scope(unless_asked(answer_after(30_000))), begins);
    assert_eq!(answer, Ok("answer"));
    assert!(!first.asked() && second.asked());
    assert_eq!(old.told(), [true, false]);
    assert_eq!(new.told(), [true, false]);
}

/// A cancel drops the whole wait: the offer goes with it.
#[tokio::test(start_paused = true)]
async fn a_dropped_section_takes_the_offer_back() {
    let (board, app) = (InsertNow::default(), App::new());
    let waiting = board.waiting(app.clone());
    let section = waiting.section(true);
    let wait = waiting.scope(unless_asked(std::future::pending::<()>()));
    let cut = tokio::time::timeout(Duration::from_secs(6), wait).await;
    assert!(cut.is_err());
    assert!(board.offered());
    drop(section);
    assert!(!board.offered() && !board.ask());
    assert_eq!(app.told(), [true, false]);
}

/// A call that blocks its thread, as the redo at a dictation's end does.
#[test]
fn an_ask_ends_a_wait_inside_a_blocking_call() {
    let board = InsertNow::offering_after(Duration::ZERO);
    let waiting = board.waiting(App::new());
    let _section = waiting.section(true);
    let clicks = std::thread::spawn({
        let board = board.clone();
        move || {
            while !board.ask() {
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
        let waiting = board.waiting(app.clone());
        let section = waiting.section(true);

        let mut moments: Vec<(u64, bool)> = clicks.iter().map(|at| (*at, true)).collect();
        moments.extend(newer_at.map(|at| (at, false)));
        moments.sort_unstable();
        let started = Instant::now();
        let person = async {
            for (at, click) in &moments {
                tokio::time::sleep_until(started + Duration::from_millis(*at)).await;
                if *click {
                    board.ask();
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
        assert!(!board.offered(), "seed {seed}");
    }
}

/// Three dictations that overlap, each with the names' check, the
/// post-processing and the redo at its end, some without a text, and clicks
/// at random moments, against the rule said on its own: a click ends the
/// waits of the newest dictation alone, once it has waited five seconds with
/// a text to put in; the others get every answer, and nothing the asked one
/// had yet to ask begins.
#[tokio::test(start_paused = true)]
async fn a_click_ends_the_newest_dictation_s_waits_and_no_other_s() {
    /// Where one dictation stands, as its own flow says it.
    #[derive(Clone, Default)]
    struct Stands {
        /// Since when its section waits for models, and whether it has a text.
        since: Option<(Instant, bool)>,
        /// Since when it waits for the model it asks now.
        waits: Option<Instant>,
        clicked: bool,
        /// Its waits that ended without their answer, and all of them.
        let_go: usize,
        begun_after_click: usize,
        over: bool,
    }
    /// What a look may lag behind.
    const LAG: Duration = Duration::from_millis(60);
    let ms = Duration::from_millis;
    let (mut hit, mut missed) = (0, 0);
    for seed in 1..=400u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let board = InsertNow::default();
        let newest = Arc::new(AtomicUsize::new(usize::MAX));
        struct Of(usize, Arc<AtomicUsize>, Arc<Mutex<Vec<bool>>>);
        impl Offers for Of {
            fn newest(&self) -> bool {
                self.1.load(Ordering::SeqCst) == self.0
            }
            fn told(&self, offered: bool) {
                self.2.lock().unwrap().push(offered);
            }
        }
        let stands = Arc::new(Mutex::new(vec![Stands::default(); 3]));
        let began = Arc::new(Mutex::new(Instant::now()));
        let mut runs = Vec::new();
        let mut told = Vec::new();
        let mut start = 0;
        for id in 0..3 {
            start += below(9_000);
            let mut steps = Vec::new();
            for (redo, one_in) in [(false, 4), (false, 1), (true, 2)] {
                if below(one_in) == 0 {
                    steps.push((redo, 1 + below(12_000), below(400)));
                }
            }
            let text = below(5) != 0;
            let heard = Arc::new(Mutex::new(Vec::new()));
            told.push(heard.clone());
            let waiting = board.waiting(Of(id, newest.clone(), heard));
            let (stands, newest, began) = (stands.clone(), newest.clone(), began.clone());
            runs.push(async move {
                tokio::time::sleep(ms(start)).await;
                newest.store(id, Ordering::SeqCst);
                *began.lock().unwrap() = Instant::now();
                for redo in [false, true] {
                    let text = text || redo;
                    let _section = waiting.section(text);
                    for (_, answer, pause) in steps.iter().filter(|step| step.0 == redo) {
                        let asked_before = {
                            let mut stands = stands.lock().unwrap();
                            let now = Instant::now();
                            stands[id].since.get_or_insert((now, text));
                            stands[id].waits = Some(now);
                            stands[id].clicked
                        };
                        let begun = AtomicBool::new(false);
                        let answered = waiting
                            .scope(unless_asked(async {
                                begun.store(true, Ordering::SeqCst);
                                tokio::time::sleep(ms(*answer)).await;
                            }))
                            .await;
                        {
                            let mut stands = stands.lock().unwrap();
                            stands[id].waits = None;
                            stands[id].let_go += usize::from(answered.is_err());
                            if asked_before && begun.load(Ordering::SeqCst) {
                                stands[id].begun_after_click += 1;
                            }
                        }
                        tokio::time::sleep(ms(*pause)).await;
                    }
                    stands.lock().unwrap()[id].since = None;
                }
                stands.lock().unwrap()[id].over = true;
            });
        }
        let mut at = 0;
        let clicks: Vec<u64> = (0..6)
            .map(|_| {
                at += below(6_000);
                at
            })
            .collect();
        let clicking = async {
            let started = Instant::now();
            for click in clicks {
                tokio::time::sleep_until(started + ms(click)).await;
                let id = newest.load(Ordering::SeqCst);
                let (now, before) = (Instant::now(), stands.lock().unwrap().clone());
                let counted = board.ask();
                let stood = before.get(id).cloned().unwrap_or_default();
                let waited = stood
                    .since
                    .filter(|(_, text)| *text && !stood.clicked)
                    .map(|(since, _)| now - since);
                let sure = waited.is_some_and(|waited| waited > OFFER_AFTER + LAG)
                    && stood.waits.is_some_and(|since| now - since > LAG)
                    && now - *began.lock().unwrap() > LAG;
                let may = waited.is_some_and(|waited| waited >= OFFER_AFTER);
                if sure {
                    assert!(counted, "seed {seed}, at {click}");
                }
                if counted {
                    // The one before it, right after a newer one began.
                    let changes = now - *began.lock().unwrap() <= LAG;
                    assert!(may || changes, "seed {seed}, at {click}");
                    if may {
                        stands.lock().unwrap()[id].clicked = true;
                        hit += 1;
                    } else {
                        stands.lock().unwrap()[id - 1].clicked = true;
                    }
                } else {
                    missed += 1;
                }
            }
        };
        let mut runs = runs.into_iter();
        let (one, two, three) = (runs.next(), runs.next(), runs.next());
        tokio::join!(one.unwrap(), two.unwrap(), three.unwrap(), clicking);
        for (id, stood) in stands.lock().unwrap().iter().enumerate() {
            assert!(stood.over, "seed {seed}: {id} never ended");
            assert!(stood.clicked || stood.let_go == 0, "seed {seed}: {id}");
            assert_eq!(stood.begun_after_click, 0, "seed {seed}: {id}");
            let told = told[id].lock().unwrap();
            assert!(
                told.iter()
                    .enumerate()
                    .all(|(nth, on)| *on == (nth % 2 == 0)),
                "seed {seed}: {id} {told:?}"
            );
            assert_eq!(told.len() % 2, 0, "seed {seed}: {id} still offered");
        }
        assert!(!board.offered(), "seed {seed}");
    }
    assert!(hit > 100 && missed > 100, "{hit} {missed}");
}
