//! Where a recording lost audio before DanyWhere got it, and how much.
//!
//! The platform can lose audio before the recorder's callback sees it: Core
//! Audio after an overload of the device's IO cycle, WASAPI's discontinuity,
//! ALSA's overrun. handy-recorder then joins what came before and after
//! without a mark and logs only that it happened (macOS, Windows, ALSA) or
//! nothing at all (PulseAudio and PipeWire through cpal's PulseAudio host).
//! What stays visible is time: audio keeps arriving at the device's pace, so
//! once samples are missing, every later chunk arrives that much later than
//! the samples before it account for, for good. A delivery thread that is
//! only held up catches up afterwards, and no audio is missing there.
//!
//! [`Arrivals`] notes when each chunk came and how many samples it carried;
//! [`Arrivals::gaps`] finds the places where the lateness rose for good: the
//! lowest lateness of everything that came after a chunk, compared with the
//! same of the chunk after it. Only the length of audio and the moments are
//! kept, never a sample.

use std::time::{Duration, Instant};

/// The smallest loss told. The lowest lateness of the chunks that follow
/// wavered by 6.4 ms at most where the platform delivers in bursts
/// (PulseAudio's 21 ms fragments and the recorder's delivery thread, idle
/// and with 16 threads busy on 4 cores); the losses after Core Audio's
/// overloads measured on a Mac mini took 24 to 400 ms.
pub const SMALLEST_GAP: Duration = Duration::from_millis(20);

/// How much audio has to follow a rise of the lateness before it counts: a
/// last chunk that came late says nothing about lost audio.
pub const HELD_FOR: Duration = Duration::from_millis(300);

/// Rises of the lateness this close beside the largest of them are one
/// gap, at the largest, as long as all of them together: where the
/// delivery thread woke late (macOS held it back by up to 200 ms), the
/// chunks just before a loss came late together and the lateness rose
/// once for them and once at the loss, and a delivery thread that wakes a
/// little later from some moment on adds a small rise beside it. Two
/// losses this close are told as one.
pub const JOINED_WITHIN: Duration = Duration::from_millis(250);

/// Audio missing in a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrivalGap {
    /// How much of the recording's audio had come before it.
    pub after: Duration,
    /// How much audio is missing there, by the time it took.
    pub missing: Duration,
}

/// One chunk: the samples received with it, and how much later than the
/// first chunk it came than those samples account for.
#[derive(Debug, Clone, Copy)]
struct Arrival {
    received: u64,
    lateness_us: i64,
}

/// When a recording's chunks came. See the module.
#[derive(Debug, Clone, Default)]
pub struct Arrivals {
    first: Option<Instant>,
    sample_rate: u32,
    received: u64,
    arrivals: Vec<Arrival>,
}

impl Arrivals {
    /// A chunk of `frames` frames at `sample_rate` came at `at`.
    pub fn note(&mut self, at: Instant, frames: usize, sample_rate: u32) {
        if sample_rate == 0 {
            return;
        }
        let first = *self.first.get_or_insert(at);
        if self.sample_rate == 0 {
            self.sample_rate = sample_rate;
        }
        self.received += frames as u64;
        let since_first = at.saturating_duration_since(first).as_micros() as i64;
        let lateness_us = since_first - self.micros_of(self.received);
        self.arrivals.push(Arrival {
            received: self.received,
            lateness_us,
        });
    }

    /// How much audio came in all.
    pub fn received(&self) -> Duration {
        Duration::from_micros(self.micros_of(self.received).max(0) as u64)
    }

    /// The places where audio is missing, in the order of the recording.
    pub fn gaps(&self) -> Vec<ArrivalGap> {
        let n = self.arrivals.len();
        if n < 2 {
            return Vec::new();
        }
        // The lowest lateness from each chunk on.
        let mut lowest_from = vec![0i64; n];
        let mut lowest = i64::MAX;
        for (i, arrival) in self.arrivals.iter().enumerate().rev() {
            lowest = lowest.min(arrival.lateness_us);
            lowest_from[i] = lowest;
        }
        let held_for = HELD_FOR.as_micros() as i64;
        let joined_within = JOINED_WITHIN.as_micros() as i64;
        let total = self.micros_of(self.received);
        let mut rises: Vec<(i64, i64)> = Vec::new(); // (place, size)
        for i in 0..n - 1 {
            let rise = lowest_from[i + 1] - lowest_from[i];
            let after = self.micros_of(self.arrivals[i].received);
            if rise > 0 && total - after >= held_for {
                rises.push((after, rise));
            }
        }
        // The largest rise left takes in every other rise left within
        // `JOINED_WITHIN` on either side of it, so a tiny rise never decides
        // where a gap begins and a slow drift never adds up.
        let mut by_size: Vec<usize> = (0..rises.len()).collect();
        by_size.sort_by_key(|&i| std::cmp::Reverse(rises[i].1));
        let mut taken = vec![false; rises.len()];
        let smallest = SMALLEST_GAP.as_micros() as i64;
        let mut gaps = Vec::new();
        for center in by_size {
            if taken[center] {
                continue;
            }
            let place = rises[center].0;
            // `rises` is in the order of the recording: only the ones beside
            // it are looked at, as a long recording on a slow clock has one
            // at nearly every chunk.
            let from = rises.partition_point(|rise| rise.0 < place - joined_within);
            let to = rises.partition_point(|rise| rise.0 <= place + joined_within);
            let mut sum = 0;
            for i in from..to {
                if !taken[i] {
                    taken[i] = true;
                    sum += rises[i].1;
                }
            }
            if sum >= smallest {
                gaps.push(ArrivalGap {
                    after: Duration::from_micros(place.max(0) as u64),
                    missing: Duration::from_micros(sum as u64),
                });
            }
        }
        gaps.sort_by_key(|gap| gap.after);
        gaps
    }

    fn micros_of(&self, samples: u64) -> i64 {
        if self.sample_rate == 0 {
            return 0;
        }
        (samples as u128 * 1_000_000 / self.sample_rate as u128) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 16_000;
    /// 30 ms, the recorder's chunk at 16 kHz.
    const CHUNK: usize = 480;

    /// Chunks delivered as a device does: `chunks_at(ms)` says when the
    /// chunk whose audio ended `ms` into the recording arrived.
    fn arrivals(chunks: usize, arrival_ms: impl Fn(u64) -> f64) -> Arrivals {
        let start = Instant::now();
        let mut arrivals = Arrivals::default();
        for i in 1..=chunks as u64 {
            let audio_end_ms = i * CHUNK as u64 * 1000 / RATE as u64;
            let at = start + Duration::from_secs_f64(arrival_ms(audio_end_ms) / 1000.0);
            arrivals.note(at, CHUNK, RATE);
        }
        arrivals
    }

    /// The gaps found, each as (after, missing) in whole milliseconds.
    fn told(arrivals: &Arrivals) -> Vec<(u128, u128)> {
        let round = |d: Duration| (d.as_micros() + 500) / 1000;
        arrivals
            .gaps()
            .iter()
            .map(|gap| (round(gap.after), round(gap.missing)))
            .collect()
    }

    #[test]
    fn audio_that_comes_at_its_pace_has_no_gap() {
        let arrivals = arrivals(200, |end| end as f64 + 15.0);
        assert_eq!(told(&arrivals), vec![]);
        assert_eq!(arrivals.received(), Duration::from_secs(6));
    }

    #[test]
    fn audio_missing_in_the_middle_is_found_where_and_as_long_as_it_is() {
        // 3 s at pace, then 250 ms of audio never come: every later chunk
        // arrives 250 ms later than the samples before it account for.
        let arrivals = arrivals(200, |end| {
            if end <= 3000 {
                end as f64 + 15.0
            } else {
                end as f64 + 15.0 + 250.0
            }
        });
        assert_eq!(told(&arrivals), vec![(3000, 250)]);
    }

    #[test]
    fn chunks_handed_over_late_right_before_a_loss_make_one_gap() {
        // The delivery thread woke late (macOS, timer coalescing): the
        // chunks of the last 120 ms before the loss came together at
        // 3.05 s, then 250 ms are missing. The lateness rises twice, at
        // the late batch and at the loss: one gap, where the audio ends.
        let arrivals = arrivals(200, |end| {
            if end <= 2880 {
                end as f64 + 15.0
            } else if end <= 3000 {
                3050.0 + 15.0
            } else {
                end as f64 + 15.0 + 250.0
            }
        });
        assert_eq!(told(&arrivals), vec![(3000, 250)]);
    }

    #[test]
    fn a_jitter_rise_before_a_late_batch_and_a_loss_keeps_them_one_gap() {
        // 2 ms of jitter for good after 2.7 s, then the late batch of the
        // last 120 ms before the loss and the loss of 250 ms after 3 s
        // (macOS, with the crate's other tests running beside it).
        let arrivals = arrivals(200, |end| {
            let jitter = if end > 2700 { 2.0 } else { 0.0 };
            if end <= 2880 {
                end as f64 + 15.0 + jitter
            } else if end <= 3000 {
                3050.0 + 15.0 + jitter
            } else {
                end as f64 + 15.0 + jitter + 250.0
            }
        });
        // One gap, at the loss; the jitter 300 ms before it stays apart
        // and is too small to be told by itself.
        assert_eq!(told(&arrivals), vec![(3000, 250)]);
    }

    #[test]
    fn a_small_rise_soon_after_a_loss_joins_it_without_moving_it() {
        // 250 ms missing after 3 s; 90 ms later the deliveries settle 5 ms
        // later still (a delivery thread that wakes later from then on).
        let arrivals = arrivals(200, |end| {
            end as f64
                + 15.0
                + if end > 3000 { 250.0 } else { 0.0 }
                + if end > 3090 { 5.0 } else { 0.0 }
        });
        assert_eq!(told(&arrivals), vec![(3000, 255)]);
    }

    #[test]
    fn a_delivery_held_up_that_catches_up_lost_nothing() {
        // The delivery thread stops for 500 ms at 2 s and then hands over
        // all it held at once: late for a while, then back at pace.
        let arrivals = arrivals(200, |end| {
            if (2000..2500).contains(&end) {
                2500.0 + 15.0
            } else {
                end as f64 + 15.0
            }
        });
        assert_eq!(told(&arrivals), vec![]);
    }

    #[test]
    fn deliveries_in_bursts_lose_nothing() {
        // PulseAudio's fragments of 1024 frames at 48 kHz: 21.3 ms of
        // audio arrive together, and the delivery thread wakes every 10 ms.
        let arrivals = arrivals(400, |end| {
            let fragment = 1024.0 / 48.0;
            (end as f64 / fragment).ceil() * fragment + 10.0 + (end % 7) as f64
        });
        assert_eq!(told(&arrivals), vec![]);
    }

    #[test]
    fn a_loss_just_under_the_smallest_gap_is_not_told_and_one_at_it_is() {
        for (missing, is_told) in [(19.0, false), (20.5, true)] {
            let arrivals = arrivals(200, |end| {
                end as f64 + 15.0 + if end > 3000 { missing } else { 0.0 }
            });
            assert_eq!(!told(&arrivals).is_empty(), is_told, "{missing} ms missing");
        }
    }

    #[test]
    fn a_last_chunk_that_comes_late_is_no_gap() {
        // The stop's last chunk, handed over with the drain: late, but
        // nothing follows it.
        let arrivals = arrivals(200, |end| {
            if end >= 6000 {
                end as f64 + 500.0
            } else {
                end as f64 + 15.0
            }
        });
        assert_eq!(told(&arrivals), vec![]);
    }

    #[test]
    fn a_loss_with_less_than_the_hold_after_it_is_not_told() {
        // 6 s of audio; the loss after 5.73 s leaves 270 ms after it.
        let arrivals = arrivals(200, |end| {
            end as f64 + 15.0 + if end > 5730 { 200.0 } else { 0.0 }
        });
        assert_eq!(told(&arrivals), vec![]);
    }

    #[test]
    fn two_losses_are_told_apart() {
        let arrivals = arrivals(300, |end| {
            end as f64
                + 15.0
                + if end > 2000 { 100.0 } else { 0.0 }
                + if end > 6000 { 60.0 } else { 0.0 }
        });
        // The chunk before the first loss ended at 1980 ms.
        assert_eq!(told(&arrivals), vec![(1980, 100), (6000, 60)]);
    }

    #[test]
    fn audio_queued_before_the_start_comes_at_once_and_is_no_gap() {
        // An open stream hands over 200 ms it held at the recording's start
        // in one go, then goes on at pace.
        let arrivals = arrivals(200, |end| if end <= 200 { 0.0 } else { end as f64 - 200.0 });
        assert_eq!(told(&arrivals), vec![]);
    }

    #[test]
    fn a_device_slower_than_its_rate_drifts_without_a_gap() {
        // 300 and 1000 ppm slow over 60 s: 18 and 60 ms later at the end,
        // little by little,
        // with a few milliseconds of jitter.
        for slower in [1.0003, 1.001] {
            let arrivals = arrivals(2000, |end| end as f64 * slower + 10.0 + (end % 5) as f64);
            assert_eq!(told(&arrivals), vec![], "{slower}");
        }
    }

    #[test]
    fn nothing_or_one_chunk_has_no_gap() {
        assert_eq!(Arrivals::default().gaps(), vec![]);
        assert_eq!(arrivals(1, |end| end as f64).gaps(), vec![]);
        let mut zero_rate = Arrivals::default();
        zero_rate.note(Instant::now(), CHUNK, 0);
        assert_eq!(zero_rate.received(), Duration::ZERO);
    }
}
