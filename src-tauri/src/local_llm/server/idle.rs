//! The app unloads the local model itself: it starts the helper without an
//! idle time of its own (`--idle-timeout 0`) and ends it once the model
//! wasn't used for [`IDLE_UNLOAD`], which frees all of its memory. Before,
//! the helper unloaded the model by itself and told nobody: the app guessed
//! by the clock, said "ready" while the next request loaded the model, and
//! an unloading could meet a dictation that had just begun.
//!
//! Every use takes the server's lock and notes its time
//! ([`LocalServer::ensure_seen`]: a dictation's warm-up at the recording's
//! start and its request); the decision to unload is taken under the same
//! lock. So a dictation that starts before the decision calls it off, and
//! one that starts while the helper ends waits for that end and then loads
//! the model at once, while the person still speaks. The activity says each
//! step as it happens ([`Change::UnloadBegins`], [`Change::Stopped`]), and
//! a helper that ended by itself is noticed at the next look
//! ([`LOOK_EVERY`]) without a request.

use super::*;

/// How often the app looks whether the model's idle time is over and
/// whether its helper still runs.
pub const LOOK_EVERY: Duration = Duration::from_secs(2);

/// What the activity says of a helper that ended by itself while it held
/// the model (it crashed, or the system ended it for its memory).
pub const ENDED: &str = "The local model's helper ended";

impl LocalServer {
    /// Looks at `now` whether the running helper's model wasn't used for
    /// [`IDLE_UNLOAD`], and ends it if so; notes a helper that ended by
    /// itself. A recording that runs (`recording`) is a use: a dictation
    /// longer than the idle time keeps the model for its post-processing.
    /// Waits for a start that loads the model now.
    pub async fn unload_if_idle(&self, now: Instant, recording: bool) {
        let mut running = self.running.lock().await;
        let Some(current) = running.as_mut() else {
            return;
        };
        if recording {
            current.last_used = current.last_used.max(now);
        }
        if !current.process.is_running() {
            log::warn!("The local model's helper ended by itself");
            running.take();
            lock(&self.deletions).place = None;
            apply(&self.activity, Change::LoadFailed(ENDED.to_string()));
            return;
        }
        if now.saturating_duration_since(current.last_used) < IDLE_UNLOAD {
            return;
        }
        let Some(mut idle) = running.take() else {
            return;
        };
        log::info!(
            "The local model wasn't used for {} minutes: ending its helper to free its memory",
            IDLE_UNLOAD.as_secs() / 60
        );
        apply(&self.activity, Change::UnloadBegins);
        // The lock stays held until the helper has ended: a request that
        // comes meanwhile starts the next one right after.
        let _ = tokio::task::spawn_blocking(move || idle.process.stop()).await;
        lock(&self.deletions).place = None;
        apply(&self.activity, Change::Stopped);
    }

    /// Looks every [`LOOK_EVERY`] for as long as the app runs
    /// ([`Self::unload_if_idle`]); `recording` says whether a recording
    /// runs.
    pub async fn keep_unloading_when_idle(&self, recording: impl Fn() -> bool) {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            self.unload_if_idle(Instant::now(), recording()).await;
        }
    }
}

#[cfg(test)]
mod tests;
