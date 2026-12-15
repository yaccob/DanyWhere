//! Where a download's progress is told: the bar a file's bytes count
//! towards, and hf-hub's progress turned into the app's download events.

use super::download::{RateMeter, PROGRESS_THROTTLE, PROGRESS_TICK};
use danywhere_core::events::{CoreEvent, DownloadEvent, EventSink};
use danywhere_core::model_spec::DownloadProgress;
use hf_hub::api::tokio::Progress;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Download id under which a standalone language detector download reports
/// progress, completion and cancellation, like a model's.
pub const LANGUAGE_DETECTOR_ID: &str = "language-detector";

/// Where one file's download progress is reported: under `model_id`, its bytes
/// counted from `offset`, out of `total` (default: `offset` + the file's own
/// size). Lets two files (the language detector, then a model) fill one bar.
#[derive(Clone)]
pub struct ProgressTarget {
    pub model_id: String,
    pub offset: u64,
    pub total: Option<u64>,
}

impl ProgressTarget {
    /// A file reporting on its own.
    pub fn own(model_id: &str) -> Self {
        Self {
            model_id: model_id.to_string(),
            offset: 0,
            total: None,
        }
    }

    /// The event for `downloaded` of this file's `total` bytes.
    pub fn progress(
        &self,
        downloaded: u64,
        total: u64,
        bytes_per_sec: Option<f64>,
    ) -> DownloadProgress {
        let downloaded = self.offset + downloaded;
        let total = self.total.unwrap_or(self.offset + total).max(downloaded);
        DownloadProgress {
            model_id: self.model_id.clone(),
            downloaded,
            total,
            percentage: if total > 0 {
                downloaded as f64 / total as f64 * 100.0
            } else {
                0.0
            },
            bytes_per_sec,
        }
    }
}

/// Bridges hf-hub's async download progress to the `model-download-progress`
/// event ([`DownloadEvent::Progress`]). hf-hub clones the reporter, so shared
/// state lives behind an `Arc`.
#[derive(Clone)]
pub(super) struct HfDownloadProgress {
    events: Arc<dyn EventSink>,
    target: ProgressTarget,
    state: Arc<Mutex<HfProgressState>>,
}

/// `(downloaded, total, bytes_per_sec)` to emit.
type HfProgressSnapshot = (u64, u64, Option<f64>);

struct HfProgressState {
    total: u64,
    downloaded: u64,
    /// `None` until hf-hub reports the resume offset; see [`Self::on_update`].
    rate: Option<RateMeter>,
    last_emit: Instant,
    /// Every callback (even throttled-out ones) bumps this; the stall watchdog
    /// reads it. Starts at construction so a hang before the first byte —
    /// e.g. a wedged metadata/resolve request — also counts as a stall.
    last_activity: Instant,
}

impl HfProgressState {
    fn new(now: Instant) -> Self {
        Self {
            total: 0,
            downloaded: 0,
            rate: None,
            last_emit: now,
            last_activity: now,
        }
    }

    fn on_init(&mut self, size: u64, now: Instant) {
        self.total = size;
        self.downloaded = 0;
        self.rate = None;
        self.last_activity = now;
    }

    fn on_update(&mut self, size: u64, now: Instant) -> Option<HfProgressSnapshot> {
        self.last_activity = now;
        let Some(rate) = self.rate.as_mut() else {
            // hf-hub's first `update(start)` after `init` is the resume offset already
            // on disk, not transfer: use it as the rate baseline and emit it at once
            // so the bar doesn't flash 0%.
            self.downloaded = size;
            self.rate = Some(RateMeter::new(size));
            self.last_emit = now;
            return Some((self.downloaded, self.total, None));
        };
        self.downloaded = self.downloaded.saturating_add(size);
        // Throttle, but always emit the final byte.
        let done = self.total > 0 && self.downloaded >= self.total;
        if !done && now.duration_since(self.last_emit) < PROGRESS_THROTTLE {
            return None;
        }
        self.last_emit = now;
        Some((
            self.downloaded,
            self.total,
            rate.sample(self.downloaded, now),
        ))
    }

    /// Re-emit during a lull so the rate decays instead of freezing.
    fn on_tick(&mut self, now: Instant) -> Option<HfProgressSnapshot> {
        let rate = self.rate.as_mut()?;
        if now.duration_since(self.last_emit) < PROGRESS_TICK {
            return None;
        }
        self.last_emit = now;
        Some((
            self.downloaded,
            self.total,
            rate.sample(self.downloaded, now),
        ))
    }
}

impl HfDownloadProgress {
    pub(super) fn new(events: Arc<dyn EventSink>, target: ProgressTarget) -> Self {
        Self {
            events,
            target,
            state: Arc::new(Mutex::new(HfProgressState::new(Instant::now()))),
        }
    }

    /// Instant of the most recent sign of life from the transfer.
    pub(super) fn last_activity(&self) -> Instant {
        self.state.lock().unwrap().last_activity
    }

    /// Called periodically by the stall watchdog.
    pub(super) fn tick(&self) {
        let snapshot = self.state.lock().unwrap().on_tick(Instant::now());
        if let Some(snapshot) = snapshot {
            self.emit(snapshot);
        }
    }

    fn emit(&self, (downloaded, total, bytes_per_sec): HfProgressSnapshot) {
        self.events
            .send(CoreEvent::Download(DownloadEvent::Progress(
                self.target.progress(downloaded, total, bytes_per_sec),
            )));
    }
}

impl Progress for HfDownloadProgress {
    async fn init(&mut self, size: usize, _filename: &str) {
        // No emit: the resume offset follows immediately (see `on_update`).
        self.state
            .lock()
            .unwrap()
            .on_init(size as u64, Instant::now());
    }

    async fn update(&mut self, size: usize) {
        let snapshot = self
            .state
            .lock()
            .unwrap()
            .on_update(size as u64, Instant::now());
        if let Some(snapshot) = snapshot {
            self.emit(snapshot);
        }
    }

    async fn finish(&mut self) {
        let total = {
            let st = self.state.lock().unwrap();
            st.total.max(st.downloaded)
        };
        self.emit((total, total, None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::events::testing::RecordingSink;

    // hf-hub's progress goes to the sink under the transfer's target: the
    // resume offset at once, the end with every byte.
    #[tokio::test]
    async fn hf_progress_reaches_the_sink_under_its_target() {
        let sink = Arc::new(RecordingSink::default());
        let mut progress = HfDownloadProgress::new(
            sink.clone(),
            ProgressTarget {
                model_id: "parakeet".into(),
                offset: 45,
                total: Some(745),
            },
        );
        progress.init(700, "model.gguf").await;
        progress.update(100).await;
        progress.finish().await;
        let reported = |downloaded, bytes_per_sec| {
            CoreEvent::Download(DownloadEvent::Progress(DownloadProgress {
                model_id: "parakeet".into(),
                downloaded,
                total: 745,
                percentage: downloaded as f64 / 745.0 * 100.0,
                bytes_per_sec,
            }))
        };
        assert_eq!(sink.take(), [reported(145, None), reported(745, None)]);
    }

    #[test]
    fn detector_then_model_report_as_one_bar() {
        // 45 MB detector, then a 700 MB model: one bar from 0 to 745 MB.
        let detector = ProgressTarget {
            model_id: "m".into(),
            offset: 0,
            total: Some(745),
        };
        let p = detector.progress(45, 45, None);
        assert_eq!((p.model_id.as_str(), p.downloaded, p.total), ("m", 45, 745));

        let model = ProgressTarget {
            model_id: "m".into(),
            offset: 45,
            total: None,
        };
        let p = model.progress(350, 700, Some(1.0));
        assert_eq!((p.downloaded, p.total), (395, 745));
    }
}
