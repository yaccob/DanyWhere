//! What follows when the speech helper on Sharplight fails a load or a run
//! (`crate::recognition`): what is tried next with the same model and the
//! same audio, how long each try may take, and when the helper is left alone
//! for a while. Values in, decisions out; the transcription carries them out.
//!
//! - **A dictation is not lost to one failure.** What the helper broke off is
//!   tried once more in a fresh process, then on the CPU ([`next`]). What
//!   fails there too fails with an error, and the recording waits in
//!   History.
//! - **A helper that hangs is given up soon** ([`run_limit`]), and then the
//!   same isn't asked again: the person has waited once, so the next try is
//!   on the CPU. Someone who cancels a run after half its time has waited for
//!   a hang too ([`hung_when_cancelled_after`]).
//! - **Not at every dictation anew.** Two failures in a row on a device make
//!   the helper rest there ([`Rest`]). While it rests on the GPU it runs on
//!   the CPU; once the rest is over the GPU is tried again, and one failure
//!   then makes a longer rest. While it rests on the CPU too, it is asked
//!   there all the same: there is nothing else to ask.

use std::time::{Duration, Instant};

/// How many failures in a row make the helper rest: one may be chance.
pub const FAILURES_BEFORE_A_REST: u32 = 2;

/// How long the helper rests, the first time, the second and from the third
/// time on, as long as nothing worked in between.
pub const RESTS: [Duration; 3] = [
    Duration::from_secs(5 * 60),
    Duration::from_secs(30 * 60),
    Duration::from_secs(3 * 60 * 60),
];

/// The failures of the helper in a row on one device, and its rest after
/// them.
#[derive(Debug, Clone)]
pub struct Rest {
    failures: u32,
    /// The rests since something last worked.
    rested: usize,
    /// When the rest is over that began last.
    until: Option<Instant>,
    /// How long the rests are ([`RESTS`]).
    lengths: [Duration; 3],
}

impl Default for Rest {
    fn default() -> Self {
        Self::of(RESTS)
    }
}

impl Rest {
    /// No failure yet, with rests as long as `lengths`.
    pub fn of(lengths: [Duration; 3]) -> Self {
        Self {
            failures: 0,
            rested: 0,
            until: None,
            lengths,
        }
    }

    /// A failure at `now`: the second in a row begins a rest, and so does
    /// every one after a rest is over. One during a rest changes nothing:
    /// what is tried then belongs to the failure that began it.
    pub fn failed(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= FAILURES_BEFORE_A_REST {
            self.begin(now);
        }
    }

    /// A failure counted at `now` that kept someone waiting until a limit
    /// passed: it begins a rest at once, since asking the same again would
    /// cost the same wait.
    pub fn hung(&mut self, now: Instant) {
        self.begin(now);
    }

    /// Begins a rest at `now`, unless one is on.
    fn begin(&mut self, now: Instant) {
        if self.rests(now) {
            return;
        }
        let length = self.lengths[self.rested.min(self.lengths.len() - 1)];
        self.rested += 1;
        self.until = Some(now + length);
    }

    /// Something worked, or the person changed what it runs on: the failures
    /// before it no longer count, and a rest is over.
    pub fn worked(&mut self) {
        *self = Self::of(self.lengths);
    }

    /// Whether it rests at `now`: asking it there would only make a dictation
    /// wait for nothing.
    pub fn rests(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }

    /// The failures in a row so far.
    pub fn failures(&self) -> u32 {
        self.failures
    }
}

/// How the helper failed a load or a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// It broke it off: its process ended, or it said that it failed the run.
    Broke,
    /// It didn't answer in time.
    TimedOut,
    /// It can't load this model, on any device it was free to use: a load
    /// that leaves it the choice tries the GPU and then the CPU by itself.
    Refused,
}

/// What was tried until a failure.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tried {
    /// It ran on the CPU.
    pub on_cpu: bool,
    /// It was a retry already.
    pub retry: bool,
}

/// What is tried next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// The same in a fresh process of the helper.
    Again,
    /// In a fresh process of the helper, on the CPU.
    OnCpu,
}

/// What is tried after a failure of kind `how`, with what was tried until
/// then; `None` when nothing is left. `rests`: the helper rests since this
/// failure on the device it failed on, so it wasn't the first in a row.
pub fn next(how: Failure, tried: Tried, rests: bool) -> Option<Next> {
    match how {
        // The same file again would be the same answer.
        Failure::Refused => None,
        Failure::Broke if !tried.retry && !rests => Some(Next::Again),
        Failure::Broke | Failure::TimedOut if !tried.on_cpu => Some(Next::OnCpu),
        Failure::Broke | Failure::TimedOut => None,
    }
}

/// How long a run of the helper's on `samples` of 16 kHz audio may take
/// before the helper counts as hung.
///
/// On a GPU as long as the audio, and 20 s at least: every GPU measured was
/// at least 20 times as fast as the audio, the first run after a load
/// included.
/// On the CPU three times as long, and a minute at least. The slowest CPU
/// measured (a Xeon of 2016 with 8 cores) took 8.5 s for six seconds of audio
/// and 45 s for two minutes with Whisper Large v3 Turbo, 19 s for two minutes
/// with the slowest model of the table; a slower computer mustn't be mistaken
/// for a hung one, and a CPU hardly hangs.
/// (The sidecar's measurements of 2026-12-15.)
pub fn run_limit(on_gpu: bool, samples: usize) -> Duration {
    let audio = Duration::from_secs_f64(samples as f64 / 16_000.0);
    if on_gpu {
        audio.max(Duration::from_secs(20))
    } else {
        (audio * 3).max(Duration::from_secs(60))
    }
}

/// How long a load may take that nothing says the helper is prepared for,
/// and a DanyWhere server's: the first load of a model on a GPU compiles
/// what the GPU runs (up to 46 s measured, with an NVIDIA card and an old
/// processor) and stays far below this. The longest load there is.
pub const LOAD_LIMIT: Duration = Duration::from_secs(180);

/// How long the helper may take to load a model on the CPU, prepared for or
/// not: nothing is compiled there, but a slow processor reads and converts a
/// big model for long. Whisper Large v3 Turbo took 10 s on an older PC and
/// 15.6 s on one of GitHub's x64 machines (2026-12-15), and after a CPU that
/// missed its limit nothing else runs the model.
pub const CPU_LOAD_LIMIT: Duration = Duration::from_secs(60);

/// How long a server's run on `samples` of 16 kHz audio may take: a server
/// computes on a GPU, and several people may wait for it.
pub fn server_run_limit(samples: usize) -> Duration {
    Duration::from_secs_f64(samples as f64 / 16_000.0 * 10.0).max(Duration::from_secs(60))
}

/// How long a run of a retry may take. While something follows it
/// (`followed`) no longer than one on a GPU: more than twice what the slowest
/// CPU measured took, and the person has waited for one run already.
pub fn retry_limit(on_gpu: bool, followed: bool, samples: usize) -> Duration {
    run_limit(on_gpu || followed, samples)
}

/// How long a run of the helper's on `samples` of 16 kHz audio must have
/// gone without its text for a cancel of it to count as a hang: someone who
/// waits for a hung helper rarely waits for the limit, and the next dictation
/// would wait for the same hang again.
///
/// Half of what a run may take on the device the model is on, whatever this
/// one was given: ten times what the slowest run on a GPU took and more than
/// three times the slowest on a CPU. A cancel on a slow computer that works
/// mustn't cost it the GPU. Even a GPU as slow as that CPU is done by then.
pub fn hung_when_cancelled_after(on_gpu: bool, samples: usize) -> Duration {
    run_limit(on_gpu, samples) / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs measured on a CPU and on a GPU: seconds of audio, then of time.
    const ON_A_CPU: [(f64, f64); 6] = [
        // A Xeon E5-2697 v4: Whisper Large v3 Turbo, Canary 1B v2.
        (5.86, 8.5),
        (11.59, 8.8),
        (120.4, 45.3),
        (123.16, 45.7),
        (123.16, 18.8),
        // Windows x64, Whisper Large v3 Turbo.
        (123.16, 23.2),
    ];
    const ON_A_GPU: [(f64, f64); 4] = [
        // An Apple M6, Whisper Large v3 Turbo and Canary 180M.
        (123.16, 5.8),
        (21.39, 0.66),
        (123.16, 3.0),
        // An NVIDIA RTX PRO 4000 through Vulkan, Whisper Large v3 Turbo.
        (123.16, 2.18),
    ];

    fn samples(seconds: f64) -> usize {
        (seconds * 16_000.0) as usize
    }

    const MINUTE: Duration = Duration::from_secs(60);

    fn first(on_cpu: bool) -> Tried {
        Tried {
            on_cpu,
            retry: false,
        }
    }

    fn retry(on_cpu: bool) -> Tried {
        Tried {
            on_cpu,
            retry: true,
        }
    }

    #[test]
    fn one_failure_is_chance_and_the_second_in_a_row_begins_a_rest() {
        let now = Instant::now();
        let mut rest = Rest::default();
        assert!(!rest.rests(now));
        rest.failed(now);
        assert!(!rest.rests(now), "one failure may be chance");
        rest.failed(now);
        assert!(rest.rests(now));
        assert!(rest.rests(now + 5 * MINUTE - Duration::from_secs(1)));
    }

    #[test]
    fn a_rest_ends_by_itself_and_the_next_failure_makes_a_longer_one() {
        let mut now = Instant::now();
        let mut rest = Rest::default();
        rest.failed(now);
        for length in [5, 30, 180, 180] {
            rest.failed(now);
            let over = now + length * MINUTE;
            assert!(rest.rests(over - Duration::from_secs(1)), "{length} min");
            assert!(!rest.rests(over), "{length} min");
            now = over;
        }
    }

    #[test]
    fn a_failure_during_a_rest_makes_it_no_longer() {
        let now = Instant::now();
        let mut rest = Rest::default();
        rest.failed(now);
        rest.failed(now);
        rest.failed(now + MINUTE);
        assert!(!rest.rests(now + 5 * MINUTE));
        // And the next one isn't longer than the second for it.
        rest.failed(now + 5 * MINUTE);
        assert!(!rest.rests(now + 35 * MINUTE));
    }

    #[test]
    fn what_worked_ends_the_rest_and_the_failures_before_it_count_no_more() {
        let now = Instant::now();
        let mut rest = Rest::default();
        rest.failed(now);
        rest.failed(now);
        rest.worked();
        assert!(!rest.rests(now));
        rest.failed(now);
        assert!(!rest.rests(now), "the first failure again");
        rest.failed(now);
        assert!(!rest.rests(now + 5 * MINUTE), "the first rest again");
    }

    #[test]
    fn a_hang_begins_a_rest_at_once() {
        let now = Instant::now();
        let mut rest = Rest::default();
        rest.failed(now);
        rest.hung(now);
        assert!(rest.rests(now + 4 * MINUTE));
        assert!(!rest.rests(now + 5 * MINUTE));
        // The next failure is the second rest's, as after any other.
        rest.failed(now + 5 * MINUTE);
        assert!(rest.rests(now + 34 * MINUTE));
    }

    #[test]
    fn what_broke_is_tried_again_then_on_the_cpu_and_then_no_more() {
        let broke = Failure::Broke;
        assert_eq!(next(broke, first(false), false), Some(Next::Again));
        assert_eq!(next(broke, retry(false), true), Some(Next::OnCpu));
        assert_eq!(next(broke, retry(true), true), None);
    }

    #[test]
    fn what_broke_on_the_cpu_is_tried_again_there_once() {
        let broke = Failure::Broke;
        assert_eq!(next(broke, first(true), false), Some(Next::Again));
        assert_eq!(next(broke, retry(true), true), None);
    }

    /// The failure after a rest: the helper has shown that it still fails.
    #[test]
    fn a_helper_that_rests_is_not_asked_the_same_again() {
        let broke = Failure::Broke;
        assert_eq!(next(broke, first(false), true), Some(Next::OnCpu));
        assert_eq!(next(broke, first(true), true), None);
    }

    #[test]
    fn what_hung_is_not_asked_the_same_again() {
        let hung = Failure::TimedOut;
        for tried in [first(false), retry(false)] {
            assert_eq!(next(hung, tried, false), Some(Next::OnCpu));
        }
        for tried in [first(true), retry(true)] {
            assert_eq!(next(hung, tried, false), None);
        }
    }

    #[test]
    fn a_model_the_helper_cant_load_is_not_asked_for_again() {
        for tried in [first(false), first(true), retry(false), retry(true)] {
            assert_eq!(next(Failure::Refused, tried, false), None);
        }
    }

    #[test]
    fn a_helper_that_hangs_is_given_up_after_the_audios_length_on_a_gpu() {
        let seconds = |on_gpu, audio: usize| run_limit(on_gpu, audio * 16_000).as_secs();
        assert_eq!(seconds(true, 2), 20);
        // Until 2026-12-15 these 21 s kept the person waiting for 214 s.
        assert_eq!(seconds(true, 21), 21);
        assert_eq!(seconds(true, 540), 540);
        assert_eq!(seconds(false, 2), 60);
        assert_eq!(seconds(false, 120), 360);
    }

    /// Twice what the slowest runs measured took, at least: audio, then time
    /// in seconds.
    #[test]
    fn the_limits_leave_every_measured_run_twice_its_time() {
        for (on_gpu, runs) in [(false, &ON_A_CPU[..]), (true, &ON_A_GPU[..])] {
            for (audio, took) in runs {
                let samples = samples(*audio);
                for limit in [
                    run_limit(on_gpu, samples),
                    retry_limit(on_gpu, true, samples),
                ] {
                    assert!(
                        limit.as_secs_f64() >= 2.0 * took,
                        "{audio} s of audio in {took} s, on a GPU: {on_gpu}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_cancel_counts_as_a_hang_after_half_of_what_a_run_may_take_on_its_device() {
        let after = |on_gpu, audio| hung_when_cancelled_after(on_gpu, samples(audio)).as_secs();
        assert_eq!(after(true, 2.0), 10);
        assert_eq!(after(true, 120.0), 60);
        assert_eq!(after(false, 2.0), 30);
        assert_eq!(after(false, 120.0), 180);
    }

    /// Someone who cancels on a slow computer mustn't lose the GPU for it.
    #[test]
    fn no_measured_run_comes_near_to_where_its_cancel_counts_as_a_hang() {
        for (on_gpu, runs) in [(false, &ON_A_CPU[..]), (true, &ON_A_GPU[..])] {
            for (audio, took) in runs {
                let after = hung_when_cancelled_after(on_gpu, samples(*audio));
                assert!(
                    after.as_secs_f64() >= 3.0 * took && after < run_limit(on_gpu, samples(*audio)),
                    "{audio} s of audio in {took} s, on a GPU: {on_gpu}; after {after:?}"
                );
            }
        }
        // Not even a GPU as slow as the slowest CPU measured.
        for (audio, took) in ON_A_CPU {
            let after = hung_when_cancelled_after(true, samples(audio));
            assert!(after.as_secs_f64() > took, "{audio} s of audio in {took} s");
        }
    }

    #[test]
    fn a_retry_gets_the_long_limit_only_where_nothing_follows() {
        let short = 16_000 * 10;
        assert_eq!(retry_limit(false, true, short).as_secs(), 20);
        assert_eq!(retry_limit(false, false, short).as_secs(), 60);
        assert_eq!(retry_limit(true, false, short).as_secs(), 20);
    }
}
