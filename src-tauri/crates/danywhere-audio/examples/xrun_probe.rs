//! Probe: opens the default input device with cpal directly, the way
//! handy-recorder does, and keeps what handy-recorder throws away: each
//! callback's capture time and length, and when the platform reported an
//! xrun. From that it says where in the recording each report came and
//! whether audio is really missing there (the capture times jump further
//! than the frames delivered).
//!
//! With `stall_ms`, one callback halfway through the run sleeps that long,
//! as a callback that does too much work would. With `output`, the default
//! output device is opened instead (for a machine without a microphone:
//! Core Audio reports an overload per device, input and output alike).
//!
//! cargo run -p danywhere-audio --example xrun_probe -- <runs> <seconds> [buffer_frames|0] [load_threads] [stall_ms] [output]

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use danywhere_audio::audio_toolkit::audio::arrival_gaps::Arrivals;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Run {
    /// (capture instant in ns, frames) per callback
    callbacks: Vec<(u128, usize)>,
    /// (wall ms since start, frames delivered by then, kind)
    errors: Vec<(f64, usize, String)>,
    /// DanyWhere's detector, fed with each callback's arrival.
    watch: Arrivals,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let runs: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    let seconds: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(5.0);
    let buffer: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let load: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
    let stall_ms: u64 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(0);
    let output = args.get(6).is_some_and(|s| s == "output");

    for _ in 0..load {
        std::thread::spawn(|| {
            let mut x: u64 = 1;
            loop {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
                std::hint::black_box(x);
            }
        });
    }

    let host = cpal::default_host();
    let device = if output {
        host.default_output_device()
    } else {
        host.default_input_device()
    };
    let Some(device) = device else {
        println!("no device");
        return;
    };
    let name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_default();
    let supported = match if output {
        device.default_output_config()
    } else {
        device.default_input_config()
    } {
        Ok(c) => c,
        Err(e) => {
            println!("no input config: {e}");
            return;
        }
    };
    println!(
        "device {name:?} (output {output}): {:?}, buffer range {:?}, asked buffer {buffer}, load {load} threads, stall {stall_ms} ms",
        supported.config(),
        supported.buffer_size()
    );
    let rate = supported.sample_rate() as f64;
    let rate_u32 = supported.sample_rate();
    let channels = supported.channels() as usize;
    let mut total_xruns = 0;
    let mut total_missing_ms = 0.0;
    for run in 0..runs {
        let mut config = supported.config();
        if buffer > 0 {
            config.buffer_size = cpal::BufferSize::Fixed(buffer);
        }
        let shared = Arc::new(Mutex::new(Run::default()));
        let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let started = Instant::now();
        let (data_run, data_frames) = (Arc::clone(&shared), Arc::clone(&frames));
        let (error_run, error_frames) = (Arc::clone(&shared), Arc::clone(&frames));
        let stall_after = (rate * seconds / 2.0) as usize;
        let stalled = Arc::new(std::sync::atomic::AtomicBool::new(stall_ms == 0));
        let note = move |n: usize, ns: u128| {
            let before = data_frames.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
            if let Ok(mut r) = data_run.try_lock() {
                r.callbacks.push((ns, n));
                r.watch.note(Instant::now(), n, rate_u32);
            }
            if before >= stall_after && !stalled.swap(true, std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(stall_ms));
            }
        };
        let error = move |error: cpal::Error| {
            let at = started.elapsed().as_secs_f64() * 1000.0;
            let delivered = error_frames.load(std::sync::atomic::Ordering::Relaxed);
            if let Ok(mut r) = error_run.lock() {
                r.errors
                    .push((at, delivered, format!("{:?}", error.kind())));
            }
        };
        let stream = if output {
            device.build_output_stream_raw(
                config,
                supported.sample_format(),
                move |data: &mut cpal::Data, info: &cpal::OutputCallbackInfo| {
                    let ns = info
                        .timestamp()
                        .playback
                        .duration_since(cpal::StreamInstant::ZERO)
                        .as_nanos();
                    for b in data.bytes_mut() {
                        *b = 0;
                    }
                    note(data.len() / channels, ns);
                },
                error,
                None,
            )
        } else {
            device.build_input_stream_raw(
                config,
                supported.sample_format(),
                move |data: &cpal::Data, info: &cpal::InputCallbackInfo| {
                    let ns = info
                        .timestamp()
                        .capture
                        .duration_since(cpal::StreamInstant::ZERO)
                        .as_nanos();
                    note(data.len() / channels, ns);
                },
                error,
                None,
            )
        };
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                println!("run {run}: build failed: {e}");
                continue;
            }
        };
        if let Err(e) = stream.play() {
            println!("run {run}: play failed: {e}");
            continue;
        }
        std::thread::sleep(Duration::from_secs_f64(seconds));
        drop(stream);
        let r = shared.lock().unwrap();
        let delivered: usize = r.callbacks.iter().map(|c| c.1).sum();
        let mut gaps = Vec::new();
        let mut frames_before = 0usize;
        for w in r.callbacks.windows(2) {
            frames_before += w[0].1;
            let expected = w[0].1 as f64 / rate * 1e9;
            let actual = w[1].0 as f64 - w[0].0 as f64;
            let gap_ms = (actual - expected) / 1e6;
            // Half a buffer: jitter of the host time stays far below that.
            if gap_ms.abs() > (w[0].1 as f64 / rate * 1000.0) / 2.0 {
                gaps.push((frames_before as f64 / rate, gap_ms));
            }
        }
        let missing: f64 = gaps.iter().filter(|g| g.1 > 0.0).map(|g| g.1).sum();
        total_missing_ms += missing;
        let xruns = r.errors.iter().filter(|e| e.2 == "Xrun").count();
        total_xruns += xruns;
        let first_cb = r.callbacks.first().map(|c| c.1).unwrap_or(0);
        println!(
            "run {run}: {} callbacks of {first_cb} frames, {:.3} s delivered, errors {:?}, capture-time gaps {:?} (s into recording, ms), missing {missing:.1} ms",
            r.callbacks.len(),
            delivered as f64 / rate,
            r.errors
                .iter()
                .map(|e| format!("{} at {:.0} ms wall, {:.3} s into the audio", e.2, e.0, e.1 as f64 / rate))
                .collect::<Vec<_>>(),
            gaps.iter().map(|g| format!("{:.3}/{:.1}", g.0, g.1)).collect::<Vec<_>>()
        );
        println!(
            "        detector: {:?}",
            r.watch
                .gaps()
                .iter()
                .map(|g| format!(
                    "{:.3}/{:.1}",
                    g.after.as_secs_f64(),
                    g.missing.as_secs_f64() * 1000.0
                ))
                .collect::<Vec<_>>()
        );
    }
    println!("total: {runs} runs, {total_xruns} xruns reported, {total_missing_ms:.1} ms missing by capture times");
}
