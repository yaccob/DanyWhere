//! DanyWhere: how long DanyWhere waits for a post-processing provider.
//!
//! Handy bounds two waits with fixed values: the whole post-processing step
//! (60 s, retries included) and the request for a provider's model list
//! (15 s). The HTTP client itself only bounds connecting, so without them an
//! endpoint that accepts a request and never answers holds the dictation or
//! the model picker forever. DanyWhere keeps Handy's values as defaults and
//! lets the user change them under Advanced.

use crate::settings::{get_settings, write_settings, AppSettings};
use std::time::Duration;
use tauri::AppHandle;

/// The shortest time limit, in seconds. There is deliberately no 0 for "no
/// limit": that is the hang the limits exist to prevent.
pub const MIN_SECS: u64 = 5;
/// The longest time limit, in seconds.
pub const MAX_SECS: u64 = 600;

/// Handy's limit for the whole post-processing step.
pub fn default_post_process_timeout_secs() -> u64 {
    60
}

/// Handy's limit for the model list request.
pub fn default_model_list_timeout_secs() -> u64 {
    15
}

/// How long post-processing may take, retries included.
pub fn post_process_timeout(settings: &AppSettings) -> Duration {
    within_range(settings.post_process_timeout_secs)
}

/// How long the model list request may take.
pub fn model_list_timeout(settings: &AppSettings) -> Duration {
    within_range(settings.model_list_timeout_secs)
}

/// A value outside the range, which only a hand-edited settings file can
/// hold, counts as the nearest limit.
fn within_range(secs: u64) -> Duration {
    Duration::from_secs(secs.clamp(MIN_SECS, MAX_SECS))
}

/// A time limit ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitReached;

/// How long a task under [`within_limit_once_ready`] has waited for the
/// local model's server.
#[derive(Debug, Clone, Copy, Default)]
struct Waited {
    /// Waits going on now (one, unless requests run side by side).
    open: u32,
    /// Since when, while one is open.
    since: Option<tokio::time::Instant>,
    /// The waits that have ended.
    ended: Duration,
}

impl Waited {
    fn until(&self, now: tokio::time::Instant) -> Duration {
        self.ended + self.since.map_or(Duration::ZERO, |since| now - since)
    }
}

tokio::task_local! {
    /// The waits of the task that runs under [`within_limit_once_ready`].
    static SERVER_WAITS: tokio::sync::watch::Sender<Waited>;
}

/// Runs `operation` under `limit`. DanyWhere (user, 2026-12-01): the time
/// it waits for the local model's server to be ready
/// ([`waiting_for_local_server`]) doesn't count, so the limit counts from
/// the moment the server is ready. That start has a limit of its own
/// (`local_llm::server::HEALTH_TIMEOUT`). Time before the wait counts.
pub async fn within_limit_once_ready<F: std::future::Future>(
    limit: Duration,
    operation: F,
) -> Result<F::Output, LimitReached> {
    let (waits, mut changes) = tokio::sync::watch::channel(Waited::default());
    let operation = SERVER_WAITS.scope(waits, operation);
    tokio::pin!(operation);
    let started = tokio::time::Instant::now();
    loop {
        let waited = *changes.borrow_and_update();
        let now = tokio::time::Instant::now();
        let counted = (now - started).saturating_sub(waited.until(now));
        if counted >= limit {
            return Err(LimitReached);
        }
        if waited.open > 0 {
            // The clock stands still until the wait ends.
            tokio::select! {
                biased;
                output = operation.as_mut() => return Ok(output),
                _ = changes.changed() => {}
            }
        } else {
            tokio::select! {
                biased;
                output = operation.as_mut() => return Ok(output),
                _ = changes.changed() => {}
                _ = tokio::time::sleep(limit - counted) => {}
            }
        }
    }
}

/// Says that the task waits for the local model's server until the result
/// is dropped. Outside [`within_limit_once_ready`] (the warm-up at the
/// start of a recording) it changes nothing.
pub fn waiting_for_local_server() -> ServerWait {
    let waits = SERVER_WAITS.try_with(|waits| waits.clone()).ok();
    if let Some(waits) = &waits {
        let now = tokio::time::Instant::now();
        waits.send_modify(|waited| {
            if waited.open == 0 {
                waited.since = Some(now);
            }
            waited.open += 1;
        });
    }
    ServerWait { waits }
}

/// Held while a task waits for the local model's server.
pub struct ServerWait {
    waits: Option<tokio::sync::watch::Sender<Waited>>,
}

impl Drop for ServerWait {
    fn drop(&mut self) {
        let Some(waits) = &self.waits else {
            return;
        };
        let now = tokio::time::Instant::now();
        waits.send_modify(|waited| {
            waited.open = waited.open.saturating_sub(1);
            if waited.open == 0 {
                if let Some(since) = waited.since.take() {
                    waited.ended += now - since;
                }
            }
        });
    }
}

/// Accepts whole seconds from [`MIN_SECS`] to [`MAX_SECS`].
fn check_range(secs: u64) -> Result<(), String> {
    if (MIN_SECS..=MAX_SECS).contains(&secs) {
        Ok(())
    } else {
        Err(format!(
            "A time limit must be {MIN_SECS} to {MAX_SECS} seconds, not {secs}"
        ))
    }
}

/// Sets the time limit for post-processing, in whole seconds.
#[tauri::command]
#[specta::specta]
pub fn change_post_process_timeout_setting(app: AppHandle, secs: u64) -> Result<(), String> {
    check_range(secs)?;
    let mut settings = get_settings(&app);
    settings.post_process_timeout_secs = secs;
    write_settings(&app, settings);
    Ok(())
}

/// Sets the time limit for the model list request, in whole seconds.
#[tauri::command]
#[specta::specta]
pub fn change_model_list_timeout_setting(app: AppHandle, secs: u64) -> Result<(), String> {
    check_range(secs)?;
    let mut settings = get_settings(&app);
    settings.model_list_timeout_secs = secs;
    write_settings(&app, settings);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn settings_from_before_the_time_limits_get_handys_values() {
        let mut stored = serde_json::to_value(get_default_settings()).unwrap();
        let object = stored.as_object_mut().unwrap();
        object.remove("post_process_timeout_secs");
        object.remove("model_list_timeout_secs");

        let settings: AppSettings = serde_json::from_value(stored).unwrap();

        assert_eq!(settings.post_process_timeout_secs, 60);
        assert_eq!(settings.model_list_timeout_secs, 15);
        let fresh = get_default_settings();
        assert_eq!(fresh.post_process_timeout_secs, 60);
        assert_eq!(fresh.model_list_timeout_secs, 15);
    }

    #[test]
    fn the_time_limits_come_from_the_settings() {
        let mut settings = get_default_settings();
        settings.post_process_timeout_secs = 90;
        settings.model_list_timeout_secs = 30;

        assert_eq!(post_process_timeout(&settings), Duration::from_secs(90));
        assert_eq!(model_list_timeout(&settings), Duration::from_secs(30));
    }

    #[test]
    fn a_value_outside_the_range_counts_as_the_nearest_limit() {
        // Only a hand-edited settings file can hold one.
        let mut settings = get_default_settings();
        settings.post_process_timeout_secs = 0;
        settings.model_list_timeout_secs = 100_000;

        assert_eq!(post_process_timeout(&settings), Duration::from_secs(5));
        assert_eq!(model_list_timeout(&settings), Duration::from_secs(600));
    }

    #[test]
    fn the_settings_take_whole_seconds_from_5_to_600() {
        for secs in [MIN_SECS, 60, MAX_SECS] {
            assert!(check_range(secs).is_ok(), "{secs} s");
        }
        for secs in [0, MIN_SECS - 1, MAX_SECS + 1] {
            assert!(check_range(secs).is_err(), "{secs} s");
        }
    }

    // The local model's server takes up to a minute to start (Sharplight's
    // first start compiles its kernels), so the limit counts from the
    // moment it is ready (user, 2026-12-01, option a). Real time, scaled
    // down: a limit of 400 ms, a start of 1200 ms.
    const LIMIT: Duration = Duration::from_millis(400);
    const START: Duration = Duration::from_millis(1200);

    /// What `local_llm::resolve` does while the server starts.
    async fn wait_for_the_server(wait: Duration) {
        let _waiting = waiting_for_local_server();
        tokio::time::sleep(wait).await;
    }

    #[tokio::test]
    async fn the_start_of_the_local_server_does_not_count_toward_the_limit() {
        let started = std::time::Instant::now();
        let answer = within_limit_once_ready(LIMIT, async {
            wait_for_the_server(START).await;
            tokio::time::sleep(Duration::from_millis(200)).await;
            "answer"
        })
        .await;
        assert_eq!(answer, Ok("answer"), "after {:?}", started.elapsed());
        assert!(started.elapsed() >= START + Duration::from_millis(200));
    }

    #[tokio::test]
    async fn the_limit_counts_once_the_local_server_is_ready() {
        let started = std::time::Instant::now();
        let answer = within_limit_once_ready(LIMIT, async {
            wait_for_the_server(START).await;
            std::future::pending::<()>().await;
        })
        .await;
        let elapsed = started.elapsed();
        assert_eq!(answer, Err(LimitReached));
        assert!(
            elapsed >= START + LIMIT && elapsed < START + LIMIT + Duration::from_secs(1),
            "gave up after {elapsed:?}"
        );
    }

    #[tokio::test]
    async fn the_time_before_the_wait_counts_too() {
        // 300 ms of the 400 ms are used before the start, 100 ms remain.
        let started = std::time::Instant::now();
        let answer = within_limit_once_ready(LIMIT, async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            wait_for_the_server(START).await;
            std::future::pending::<()>().await;
        })
        .await;
        let elapsed = started.elapsed();
        assert_eq!(answer, Err(LimitReached));
        assert!(
            elapsed >= START + LIMIT && elapsed < START + LIMIT + Duration::from_millis(250),
            "gave up after {elapsed:?}"
        );
    }

    #[tokio::test]
    async fn without_the_local_server_the_limit_counts_from_the_start() {
        let started = std::time::Instant::now();
        let answer = within_limit_once_ready(LIMIT, std::future::pending::<()>()).await;
        let elapsed = started.elapsed();
        assert_eq!(answer, Err(LimitReached));
        assert!(
            elapsed >= LIMIT && elapsed < LIMIT + Duration::from_secs(1),
            "gave up after {elapsed:?}"
        );
        assert_eq!(
            within_limit_once_ready(LIMIT, async { 7 }).await,
            Ok(7),
            "an answer in time"
        );
    }

    #[tokio::test]
    async fn a_wait_outside_a_limit_changes_nothing() {
        // The warm-up at the start of a recording waits under no limit.
        wait_for_the_server(Duration::from_millis(10)).await;
    }
}
