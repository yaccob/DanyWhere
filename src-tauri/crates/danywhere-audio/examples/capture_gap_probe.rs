//! Probe: records the default input device through handy-recorder at its own
//! rate and says what arrived. With `ramp`, the device is expected to carry a
//! 16-bit counter (sample i = i mod 65536 as i16, mono) and every jump of the
//! counter is a gap whose length in samples is exact. It also says what
//! DanyWhere's detector (`arrival_gaps`) finds in the same deliveries.
//!
//! cargo run -p danywhere-audio --example capture_gap_probe -- <seconds> [ramp]
//!
//! On Linux, the counter goes into a PulseAudio null sink whose monitor is
//! the default source (`load-module module-null-sink sink_name=loop rate=48000
//! channels=1`, `set-default-source loop.monitor`), played with
//! `pacat --playback --raw --format=s16le --rate=48000 --channels=1
//! --device=loop` from a program that writes the counter to its standard
//! output. A gap is provoked from outside: `kill -STOP` of this process (or of
//! the server) for a while, then `kill -CONT`, or busy loops beside it.

use danywhere_audio::audio_toolkit::audio::arrival_gaps::Arrivals;
use handy_recorder::{AudioChunk, Channels, Recorder, RecorderConfig, Sink};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Logger;
impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Debug
    }
    fn log(&self, r: &log::Record) {
        if r.target().starts_with("handy") || r.target().starts_with("cpal") {
            eprintln!(
                "[{:.3}] [{}][{}] {}",
                t0().elapsed().as_secs_f64(),
                r.target(),
                r.level(),
                r.args()
            );
        }
    }
    fn flush(&self) {}
}

fn t0() -> &'static Instant {
    static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T.get_or_init(Instant::now)
}

#[derive(Default)]
struct Collected {
    samples: Vec<f32>,
    /// (arrival, frames so far) per chunk
    arrivals: Vec<(Instant, usize)>,
    /// DanyWhere's detector, fed as `CaptureSink` feeds it.
    watch: Arrivals,
}

struct Collect(Arc<Mutex<Collected>>);
impl Sink for Collect {
    fn process_chunk(&mut self, chunk: AudioChunk<'_>) {
        let mut c = self.0.lock().unwrap();
        let real = chunk.valid_frames * chunk.channels as usize;
        c.samples.extend_from_slice(&chunk.samples[..real]);
        let n = c.samples.len();
        let now = Instant::now();
        c.arrivals.push((now, n));
        c.watch.note(now, chunk.valid_frames, chunk.sample_rate);
    }
}

fn main() {
    t0();
    log::set_logger(&Logger).unwrap();
    log::set_max_level(log::LevelFilter::Debug);
    let args: Vec<String> = std::env::args().collect();
    let seconds: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let ramp = args.get(2).is_some_and(|s| s == "ramp");

    let devices = handy_recorder::list_input_devices();
    println!("devices: {devices:?}");
    let config = RecorderConfig {
        device: None,
        sample_rate: None,
        channels: Channels::Only(0),
        frames_per_chunk: None,
        take_headset: false,
    };
    let recorder: Recorder<Collect> = match Recorder::open(config) {
        Ok(r) => r,
        Err(e) => {
            println!("open failed: {e}");
            return;
        }
    };
    println!("info: {:?}", recorder.info());
    let rate = recorder.info().format.sample_rate as f64;
    let shared = Arc::new(Mutex::new(Collected::default()));
    let started = Instant::now();
    recorder.start(Collect(Arc::clone(&shared))).ok().unwrap();
    std::thread::sleep(Duration::from_secs_f64(seconds));
    let stopped = recorder.stop().unwrap();
    let wall = started.elapsed().as_secs_f64();
    let _ = recorder.close();
    println!(
        "dropped_frames={} complete={}",
        stopped.dropped_frames,
        stopped.is_complete()
    );

    let c = shared.lock().unwrap();
    let n = c.samples.len();
    let (first, last) = (c.arrivals.first(), c.arrivals.last());
    if let (Some(f), Some(l)) = (first, last) {
        let span = l.0.duration_since(f.0).as_secs_f64();
        let got = (l.1 - f.1) as f64 / rate;
        println!(
            "frames={n} ({:.3} s) wall={wall:.3} s; between first and last chunk: {span:.3} s wall, {got:.3} s audio, missing {:.1} ms",
            n as f64 / rate,
            (span - got) * 1000.0
        );
        // Largest gap between arrivals
        let mut worst = (0.0f64, 0usize);
        for w in c.arrivals.windows(2) {
            let d = w[1].0.duration_since(w[0].0).as_secs_f64();
            if d > worst.0 {
                worst = (d, w[0].1);
            }
        }
        println!(
            "longest pause between chunks: {:.1} ms at {:.3} s",
            worst.0 * 1000.0,
            worst.1 as f64 / rate
        );
    }
    println!("detector: {:?}", c.watch.gaps());
    if ramp {
        let step = 1.0 / 32768.0;
        let as_i = |x: f32| ((x / step).round() as i64).rem_euclid(65536);
        let mut gaps = Vec::new();
        let mut zeros = 0usize;
        let mut lost = 0i64;
        let mut started_at = None;
        for i in 1..n {
            let (a, b) = (c.samples[i - 1], c.samples[i]);
            if b == 0.0 && a == 0.0 {
                zeros += 1;
                continue;
            }
            if started_at.is_none() && a != 0.0 {
                started_at = Some(i - 1);
            }
            let d = (as_i(b) - as_i(a)).rem_euclid(65536);
            if d != 1 && a != 0.0 && b != 0.0 {
                gaps.push((i, d - 1));
                lost += d - 1;
            }
        }
        println!(
            "ramp: signal from sample {:?}, {} counter jumps, {lost} samples lost ({:.1} ms), {zeros} zero pairs",
            started_at,
            gaps.len(),
            lost as f64 / rate * 1000.0
        );
        for (i, d) in gaps.iter().take(20) {
            println!(
                "  jump at {:.3} s: {d} samples ({:.1} ms)",
                *i as f64 / rate,
                *d as f64 / rate * 1000.0
            );
        }
    }
}
