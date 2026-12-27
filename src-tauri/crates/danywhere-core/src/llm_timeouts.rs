//! DanyWhere: how long DanyWhere waits for a post-processing provider,
//! and how long an answer of the model on this computer may grow
//! ([`local_answer_limit`]).
//!
//! Handy bounds two waits with fixed values: the whole post-processing step
//! (60 s, retries included) and the request for a provider's model list
//! (15 s). The HTTP client itself only bounds connecting, so without them an
//! endpoint that accepts a request and never answers holds the dictation or
//! the model picker forever. DanyWhere keeps Handy's values as defaults and
//! lets the user change them under Advanced.

use crate::dictation_context::ContextBlock;
use crate::settings::AppSettings;
use std::time::Duration;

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

/// What a post-processing request carries besides its fixed prompt, for
/// the local model's time limit ([`post_process_timeout_for`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RequestSize {
    /// UTF-8 bytes the model reads: the dictation, the spoken instruction,
    /// earlier dictations as context, the collected context.
    pub read_bytes: usize,
    /// UTF-8 bytes the answer is expected to hold: the dictation, and the
    /// collected context when an instruction alone works on it.
    pub answer_bytes: usize,
}

impl RequestSize {
    /// The request that post-processes a dictation's `transcription`.
    pub fn of_dictation(
        transcription: &str,
        spoken_instruction: Option<&str>,
        context: Option<&ContextBlock>,
    ) -> Self {
        let earlier = context.map_or(0, |context| context.system.len().max(context.legacy.len()));
        let pieces = context.map_or(0, |context| {
            crate::collected_context::text_bytes(&context.pieces)
        });
        let pieces_back =
            if crate::collected_context::instruction_alone(transcription, spoken_instruction) {
                pieces
            } else {
                0
            };
        Self {
            read_bytes: transcription.len()
                + spoken_instruction.map_or(0, str::len)
                + earlier
                + pieces,
            answer_bytes: transcription.len() + pieces_back,
        }
    }
}

/// The answer limit of the local model's helper for a request that names
/// none, in tokens (`src-llm-host/Server.cs`, `RequestDefaults`), and the
/// least DanyWhere asks of it for a post-processing
/// ([`local_answer_limit`]).
pub const LOCAL_ANSWER_TOKENS: u64 = 2048;

/// What the local model's helper holds at once, in tokens: frame, prompts,
/// context block, dictation and answer together (its `--ctx`,
/// `local_llm::server::CONTEXT_TOKENS`).
pub const LOCAL_CONTEXT_TOKENS: u32 = 8192;

/// What the answer limit allows over the answer expected: a quarter more,
/// and [`LOCAL_ANSWER_MARGIN`] tokens on top.
const LOCAL_ANSWER_GROWTH: (u64, u64) = (5, 4);

/// Tokens the answer limit allows on top, for the answer's JSON frame and a
/// cleaned-up text a little longer than the dictation.
const LOCAL_ANSWER_MARGIN: u64 = 256;

/// The longest answer DanyWhere asks of the local model for `request`, in
/// tokens (`max_tokens`). DanyWhere (user, 2026-12-05 16:32, option a of
/// the time limit's session): it grows with the dictation, a quarter more
/// than the answer expected plus [`LOCAL_ANSWER_MARGIN`], never less than
/// the helper's [`LOCAL_ANSWER_TOKENS`] (a spoken instruction may ask a
/// short dictation for a long text) and never more than the context holds.
///
/// The context holds the prompt too, which this doesn't subtract: the token
/// count here is careful (high by about half for German), and the helper
/// itself cuts the limit to what is left once it has counted the prompt's
/// real tokens (Sharplight's `InferenceEngine.Submit`). An answer that
/// doesn't fit ends cut off, or a prompt that doesn't fit is refused, and
/// the notice says the dictation is too long for the local model
/// (`post_process_failure::classify_provider_error`).
pub fn local_answer_limit(request: RequestSize) -> u64 {
    server_answer_limit(request).min(u64::from(LOCAL_CONTEXT_TOKENS))
}

/// [`local_answer_limit`] for a Sharplight server's chat model: its context
/// is the server's to know, so nothing here caps the answer. A server that
/// allows less cuts the limit instead of refusing it
/// (`SharplightRequestDefaults.MaxTokensLimit`: "larger (or unlimited)
/// requests are cut to it").
pub fn server_answer_limit(request: RequestSize) -> u64 {
    let expected = request.answer_bytes.div_ceil(BYTES_PER_TOKEN) as u64;
    let (times, per) = LOCAL_ANSWER_GROWTH;
    let grown = (expected * times).div_ceil(per) + LOCAL_ANSWER_MARGIN;
    grown.max(LOCAL_ANSWER_TOKENS)
}

/// A careful count of tokens: one for every three bytes of UTF-8. Gemma's
/// tokenizer takes about four characters of German or English, two to
/// three of Cyrillic and one to one and a half of Chinese or Japanese per
/// token, so this counts high in every script.
const BYTES_PER_TOKEN: usize = 3;

/// How fast a slow computer reads the request, in tokens a second: about
/// half of what Gemma 4 12B reads on the M1 Pro (110 to 130).
const LOCAL_READ_TOKENS_PER_SEC: f64 = 60.0;

/// How fast a slow computer writes the answer, in tokens a second: about
/// half of what Gemma 4 12B writes on the M1 Pro (11 to 17, 16.5 at best).
const LOCAL_WRITE_TOKENS_PER_SEC: f64 = 8.0;

/// What the limit allows over the estimate (user: "mit relativ viel
/// Reserve"). With the rates above a computer that writes 3 tokens a
/// second still finishes.
const LOCAL_RESERVE: f64 = 2.5;

/// How fast an online model writes a long answer, in the careful tokens of
/// [`BYTES_PER_TOKEN`] a second. DanyWhere's choice, not measured.
const PROVIDER_WRITE_TOKENS_PER_SEC: f64 = 40.0;

/// The factory limit, or more where a provider's model can't write the
/// answer to a long `request` in it: from about eight minutes of German on,
/// an hour of which takes over seven minutes. Never more than [`MAX_SECS`],
/// as nobody can set more; Anthropic advises against longer requests
/// without streaming too ("Claude API errors", "Long requests").
fn provider_limit(factory: Duration, request: RequestSize) -> Duration {
    let answer = request.answer_bytes.div_ceil(BYTES_PER_TOKEN) as f64;
    let writing = (answer / PROVIDER_WRITE_TOKENS_PER_SEC).ceil() as u64;
    factory.max(Duration::from_secs(writing.min(MAX_SECS)))
}

/// How long post-processing `request` may take, retries included.
/// DanyWhere (user, 2026-12-05): the local model's limit grows with the
/// dictation, with plenty to spare: the limit from the settings plus
/// [`LOCAL_RESERVE`] times the time a slow computer takes to read the
/// request and write the answer (at most its [`local_answer_limit`]). It
/// does so only while the setting holds its factory value; a limit the
/// user set stays as it is. A server's own model gets the same, as the model
/// that computes (user, 2026-12-12, 312 a; `post_process_place::own_model`):
/// several testers share it, and a long Japanese dictation is three to four
/// times as many tokens as a German one of the same length. A provider's
/// limit grows at the factory value too, but only where that is too short to
/// write the answer ([`provider_limit`]).
pub fn post_process_timeout_for(settings: &AppSettings, request: RequestSize) -> Duration {
    let limit = post_process_timeout(settings);
    if settings.post_process_timeout_secs != default_post_process_timeout_secs() {
        return limit;
    }
    if crate::post_process_place::own_model(settings).is_none() {
        return provider_limit(limit, request);
    }
    let tokens = |bytes: usize| bytes.div_ceil(BYTES_PER_TOKEN) as f64;
    let read = tokens(request.read_bytes);
    let answer = tokens(request.answer_bytes).min(local_answer_limit(request) as f64);
    let estimate = read / LOCAL_READ_TOKENS_PER_SEC + answer / LOCAL_WRITE_TOKENS_PER_SEC;
    limit + Duration::from_secs((LOCAL_RESERVE * estimate).ceil() as u64)
}

/// How long the local model's helper may take to start and load its model
/// before the start counts as failed: a model read from a slow disk for the
/// first time. It doesn't count towards [`post_process_timeout_for`]
/// ([`within_limit_once_ready`]).
pub const LOCAL_START_LIMIT: Duration = Duration::from_secs(180);

/// What a helper's start takes beside reading its model: the program's own
/// start and, at a first load, compiling for the GPU.
const LOCAL_LOAD_BASE: Duration = Duration::from_secs(120);

/// The slowest disk a model is read from at its first load, in bytes a
/// second (an old hard disk or a USB stick): 25 MB/s.
const LOCAL_LOAD_SLOWEST_READ: u64 = 25_000_000;

/// The longest any helper may load before it counts as stuck.
pub const LOCAL_LOAD_LIMIT_AT_MOST: Duration = Duration::from_secs(20 * 60);

/// How long the local model's helper may load a model file of
/// `model_bytes` before it is ended as stuck: its start, and the file read
/// from the slowest disk, never less than [`LOCAL_START_LIMIT`] nor more
/// than [`LOCAL_LOAD_LIMIT_AT_MOST`] (a file of 7 GB gets about 6 min, one
/// of 16 GB about 13 min). A request waits for the load
/// [`LOCAL_START_LIMIT`] at most and goes the way of a failed
/// post-processing then; the helper loads on for the next one.
pub fn local_load_limit(model_bytes: u64) -> Duration {
    let read = Duration::from_secs(model_bytes.div_ceil(LOCAL_LOAD_SLOWEST_READ));
    (LOCAL_LOAD_BASE + read).clamp(LOCAL_START_LIMIT, LOCAL_LOAD_LIMIT_AT_MOST)
}

/// The longest one dictation's post-processing may take by its limits, as
/// a step of its own ("Forward typed keys", `typed_keys::Keeper::on_step`):
/// [`post_process_timeout_for`] with what its request may carry at most,
/// its `text`, its spoken `instruction`, the collected pieces that go along
/// (`pieces_bytes`) and the earlier dictations (`earlier_bytes`,
/// `dictation_context::earlier_bytes_at_most`), an answer as long as the
/// text and the pieces, and where the local model may compute it, its start
/// ([`LOCAL_START_LIMIT`]), which the limit doesn't count.
pub fn post_process_step(
    settings: &AppSettings,
    text: &str,
    instruction: Option<&str>,
    pieces_bytes: usize,
    earlier_bytes: usize,
) -> Duration {
    let request = RequestSize {
        read_bytes: text.len() + instruction.map_or(0, str::len) + pieces_bytes + earlier_bytes,
        answer_bytes: text.len() + pieces_bytes,
    };
    post_process_timeout_for(settings, request) + local_start(settings)
}

/// The local model's start where it may compute the post-processing, also
/// as the way back from a server's own model
/// (`post_process_place::may_start_local_model`), which its time limit
/// doesn't count; else nothing.
fn local_start(settings: &AppSettings) -> Duration {
    if crate::post_process_place::may_start_local_model(settings) {
        LOCAL_START_LIMIT
    } else {
        Duration::ZERO
    }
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

/// The limit of a task that runs under [`within_limit_once_ready`].
struct Limit {
    /// Its waits for the local model's server.
    waits: tokio::sync::watch::Sender<Waited>,
    started: tokio::time::Instant,
    limit: Duration,
}

tokio::task_local! {
    /// The limit of the task that runs under [`within_limit_once_ready`].
    static LIMIT: Limit;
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
    let started = tokio::time::Instant::now();
    let operation = LIMIT.scope(
        Limit {
            waits,
            started,
            limit,
        },
        operation,
    );
    tokio::pin!(operation);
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

/// What is left of the limit of the task that runs under
/// [`within_limit_once_ready`]: the limit less the time that counted so
/// far; `None` outside one, where nothing limits the task.
pub fn time_left() -> Option<Duration> {
    LIMIT
        .try_with(|limit| {
            let now = tokio::time::Instant::now();
            let waited = limit.waits.borrow().until(now);
            let counted = (now - limit.started).saturating_sub(waited);
            limit.limit.saturating_sub(counted)
        })
        .ok()
}

/// Says that the task waits for the local model's server until the result
/// is dropped. Outside [`within_limit_once_ready`] (the warm-up at the
/// start of a recording) it changes nothing.
pub fn waiting_for_local_server() -> ServerWait {
    let waits = LIMIT.try_with(|limit| limit.waits.clone()).ok();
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
pub fn set_post_process_timeout(settings: &mut AppSettings, secs: u64) -> Result<(), String> {
    check_range(secs)?;
    settings.post_process_timeout_secs = secs;
    Ok(())
}

/// Sets the time limit for the model list request, in whole seconds.
pub fn set_model_list_timeout(settings: &mut AppSettings, secs: u64) -> Result<(), String> {
    check_range(secs)?;
    settings.model_list_timeout_secs = secs;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_helper_s_load_limit_grows_with_its_model_within_bounds() {
        use super::{local_load_limit, LOCAL_LOAD_LIMIT_AT_MOST, LOCAL_START_LIMIT};
        use std::time::Duration;
        assert_eq!(local_load_limit(0), LOCAL_START_LIMIT);
        assert_eq!(local_load_limit(1_000_000_000), LOCAL_START_LIMIT);
        let gemma_12b = local_load_limit(7_300_000_000);
        assert_eq!(gemma_12b, Duration::from_secs(120 + 292));
        let gemma_26b = local_load_limit(16_000_000_000);
        assert!(gemma_26b > gemma_12b && gemma_26b < LOCAL_LOAD_LIMIT_AT_MOST);
        assert_eq!(local_load_limit(100_000_000_000), LOCAL_LOAD_LIMIT_AT_MOST);
        assert_eq!(local_load_limit(u64::MAX), LOCAL_LOAD_LIMIT_AT_MOST);
    }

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

    // ---- The local model's limit grows with the dictation -----------------
    //
    // User, 2026-12-05: "das Zeitlimit beim lokalen Modell, das würde ich
    // schon dynamisch machen und mit etwas Reserve, mit relativ viel
    // Reserve. Also mit dynamisch meine ich für längere Aufnahmen ein
    // höheres Zeitlimit."

    /// A minute of German dictation: about 130 words, 920 bytes.
    const ONE_MINUTE: usize = 920;

    fn local_settings() -> AppSettings {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = crate::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
        settings
    }

    /// A dictation of `bytes`, answered with as many.
    fn dictation(bytes: usize) -> RequestSize {
        RequestSize {
            read_bytes: bytes,
            answer_bytes: bytes,
        }
    }

    fn local_limit_secs(request: RequestSize) -> u64 {
        post_process_timeout_for(&local_settings(), request).as_secs()
    }

    #[test]
    fn the_local_model_s_limit_grows_with_the_dictation() {
        assert_eq!(
            [
                local_limit_secs(dictation(ONE_MINUTE)),
                local_limit_secs(dictation(3 * ONE_MINUTE)),
                local_limit_secs(dictation(10 * ONE_MINUTE)),
            ],
            [169, 386, 1147],
            "1, 3 and 10 minutes of dictation"
        );
        // The probe of 2026-12-05: 1892 words, 152 s on the M1 Pro.
        assert_eq!(local_limit_secs(dictation(11_719)), 1444, "14 minutes");
    }

    #[test]
    fn a_short_dictation_keeps_at_least_the_factory_limit() {
        assert_eq!(local_limit_secs(RequestSize::default()), 60);
        for bytes in [1, 50, 300] {
            let secs = local_limit_secs(dictation(bytes));
            assert!((60..120).contains(&secs), "{bytes} bytes: {secs} s");
        }
    }

    // Measured: 2048 tokens in 98.9 s with Ministral 3 3B, Gemma 4 12B
    // writes 16.5 tokens/s on the M1 Pro (124 s). The longest answer the
    // local model may write fills its context; a dictation that long gets
    // at least 2.5 times the time for it at a careful 8 tokens/s.
    #[test]
    fn the_longest_answer_the_local_model_may_write_fits_into_the_limit() {
        let longest = LOCAL_CONTEXT_TOKENS as usize * 3;
        let secs = local_limit_secs(dictation(longest));
        assert!(
            secs >= u64::from(LOCAL_CONTEXT_TOKENS) * 5 / 2 / 8,
            "{secs} s"
        );
    }

    #[test]
    fn the_answer_counts_no_more_than_the_context_holds() {
        // Past the context only the reading grows the limit.
        let longest = LOCAL_CONTEXT_TOKENS as usize * 3;
        let at_the_cap = RequestSize {
            read_bytes: longest,
            answer_bytes: longest,
        };
        let past_it = RequestSize {
            answer_bytes: 20 * longest,
            ..at_the_cap
        };
        assert_eq!(local_limit_secs(past_it), local_limit_secs(at_the_cap));
        assert!(local_limit_secs(at_the_cap) > local_limit_secs(dictation(longest / 2)));
    }

    #[test]
    fn an_answer_past_the_helper_s_default_counts_in_full() {
        // User, 2026-12-05 16:32 (option a): the answer limit grows with the
        // dictation, and the time limit with it (`local_answer_limit`).
        let three_thousand_tokens = RequestSize {
            read_bytes: 9_000,
            answer_bytes: 9_000,
        };
        let helper_s_default = RequestSize {
            answer_bytes: LOCAL_ANSWER_TOKENS as usize * 3,
            ..three_thousand_tokens
        };
        assert!(
            local_limit_secs(three_thousand_tokens) > local_limit_secs(helper_s_default),
            "{} s against {} s",
            local_limit_secs(three_thousand_tokens),
            local_limit_secs(helper_s_default)
        );
    }

    // ---- The local model's answer grows with the dictation -----------------
    //
    // User, 2026-12-05 16:32: "Alle wie empfohlen", option (a) of the time
    // limit's session: `max_tokens` about 1.25 times the dictation's tokens
    // plus 256, at most what the context of 8192 tokens holds.

    #[test]
    fn the_local_answer_limit_grows_with_the_dictation() {
        assert_eq!(
            [
                local_answer_limit(dictation(10 * ONE_MINUTE)),
                local_answer_limit(dictation(11_719)),
            ],
            [4090, 5140],
            "10 and 14 minutes of dictation"
        );
    }

    #[test]
    fn a_short_dictation_keeps_the_helper_s_answer_limit() {
        // A spoken instruction may ask a short dictation for a long text
        // ("schreib einen Brief an …"): never less than before.
        for bytes in [0, 1, ONE_MINUTE, 3 * ONE_MINUTE] {
            assert_eq!(
                local_answer_limit(dictation(bytes)),
                LOCAL_ANSWER_TOKENS,
                "{bytes} bytes"
            );
        }
    }

    #[test]
    fn the_local_answer_limit_is_at_most_the_context() {
        assert_eq!(
            local_answer_limit(dictation(30 * ONE_MINUTE)),
            u64::from(LOCAL_CONTEXT_TOKENS)
        );
    }

    #[test]
    fn the_expected_answer_fits_into_the_answer_limit_with_room_to_spare() {
        // Up to the context: a cleaned-up version is about as long as the
        // dictation, so it gets a quarter more and 256 tokens on top.
        for minutes in 1..=16 {
            let request = dictation(minutes * ONE_MINUTE);
            let expected = request.answer_bytes.div_ceil(3) as u64;
            let limit = local_answer_limit(request);
            assert!(
                limit >= expected * 5 / 4 + 256,
                "{minutes} min: {limit} tokens for an answer of {expected}"
            );
        }
    }

    #[test]
    fn the_context_constant_is_the_helper_s_default() {
        // `src-llm-host/HostArguments.cs`: the helper's own default context,
        // which DanyWhere also passes as `--ctx`.
        let arguments = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../src-llm-host/HostArguments.cs");
        let arguments = std::fs::read_to_string(&arguments).unwrap();
        assert!(
            arguments.contains(&format!(
                "Context {{ get; private init; }} = {LOCAL_CONTEXT_TOKENS};"
            )),
            "src-llm-host/HostArguments.cs has another default context"
        );
    }

    #[test]
    fn reading_counts_less_than_writing() {
        // Context is read, not written: about 60 tokens a second against 8.
        let read_only = RequestSize {
            read_bytes: 3 * ONE_MINUTE,
            answer_bytes: 0,
        };
        assert_eq!(local_limit_secs(read_only), 60 + 39);
    }

    #[test]
    fn a_limit_the_user_set_stays_as_it_is() {
        for own in [30, 90, 600] {
            let mut settings = local_settings();
            settings.post_process_timeout_secs = own;
            assert_eq!(
                post_process_timeout_for(&settings, dictation(10 * ONE_MINUTE)),
                Duration::from_secs(own)
            );
        }
    }

    // User, 2026-12-12, on 303 and 312 a: the limit grows for the model
    // that computes, on a server's way as on this computer's.
    #[test]
    fn a_server_s_own_model_gets_the_limit_that_grows_with_the_dictation() {
        let own = crate::post_process_place::ServerPostProcessing::Model {
            id: "gemma-4-26b-a4b".to_string(),
        };
        // A tester signed in to the Sharplight server, the factory's
        // provider in the profile.
        let mut sharplight = get_default_settings();
        sharplight.server_kind = crate::sharplight_server::ServerKind::Sharplight;
        sharplight.server_post_processing = own.clone();
        // A DanyWhere server's own model.
        let mut danywhere = get_default_settings();
        danywhere.server_address = "wss://server.example:8443".to_string();
        danywhere.server_post_processing = own;
        let grown = local_limit_secs(dictation(10 * ONE_MINUTE));
        assert!(grown > 60);
        for (name, settings) in [("sharplight", &sharplight), ("danywhere", &danywhere)] {
            assert_ne!(
                settings.post_process_provider_id,
                crate::settings::LOCAL_MODEL_PROVIDER_ID
            );
            assert_eq!(
                post_process_timeout_for(settings, dictation(10 * ONE_MINUTE)).as_secs(),
                grown,
                "{name}"
            );
            // A limit the user set stays as it is there too.
            let mut set = settings.clone();
            set.post_process_timeout_secs = 90;
            assert_eq!(
                post_process_timeout_for(&set, dictation(10 * ONE_MINUTE)),
                Duration::from_secs(90),
                "{name}"
            );
        }
        // Handed on to the profile's provider, it is the provider's, which
        // grows far less.
        let mut forwarded = danywhere.clone();
        forwarded.server_post_processing = crate::post_process_place::ServerPostProcessing::Forward;
        assert_eq!(
            post_process_timeout_for(&forwarded, dictation(10 * ONE_MINUTE)),
            Duration::from_secs(77)
        );
    }

    /// The server's own model with the way back to the profile's
    /// provider, which is the local model.
    fn server_model_falling_back_to_local() -> AppSettings {
        let mut settings = local_settings();
        settings.server_address = "wss://server.example:8443".to_string();
        settings.server_post_processing = crate::post_process_place::ServerPostProcessing::Model {
            id: "gemma-4-26b-a4b".to_string(),
        };
        settings.server_post_processing_fallback =
            crate::post_process_place::ServerFallback::ProfileProvider;
        settings
    }

    // Where the server's own model doesn't post-process and the way back
    // goes to the local model, the local model's start, which no limit
    // counts, belongs to the step; where the text stays as dictated, or
    // the profile's provider isn't the local model, it doesn't.
    #[test]
    fn a_server_model_falling_back_to_the_local_model_counts_its_start() {
        let text = "a short dictation";
        let request = RequestSize {
            read_bytes: text.len(),
            answer_bytes: text.len(),
        };
        let back = server_model_falling_back_to_local();
        assert_eq!(
            crate::post_process_place::own_model(&back),
            Some(crate::post_process_place::OwnModel::Server {
                id: "gemma-4-26b-a4b".to_string()
            })
        );
        assert_eq!(
            post_process_step(&back, text, None, 0, 0),
            post_process_timeout_for(&back, request) + LOCAL_START_LIMIT
        );
        let mut kept = back.clone();
        kept.server_post_processing_fallback = crate::post_process_place::ServerFallback::KeepText;
        assert_eq!(
            post_process_step(&kept, text, None, 0, 0),
            post_process_timeout_for(&kept, request)
        );
        let mut other = back.clone();
        other.post_process_provider_id = "openai".to_string();
        assert_eq!(
            post_process_step(&other, text, None, 0, 0),
            post_process_timeout_for(&other, request)
        );
    }

    // And the word lists' check, which asks the profile's provider
    // wherever the server's model doesn't take it, never waits for the
    // local model's start (`word_list_check::check`): its step is its
    // limit, whoever it asks.
    #[test]
    fn the_check_s_step_never_counts_the_local_model_s_start() {
        use crate::word_list_check::{step_limit, Asker};
        let back = server_model_falling_back_to_local();
        let mut kept = back.clone();
        kept.server_post_processing_fallback = crate::post_process_place::ServerFallback::KeepText;
        for settings in [&back, &kept] {
            assert_eq!(
                step_limit(settings, &Asker::Provider, "a text"),
                post_process_timeout(settings)
            );
        }
        let mut other = back.clone();
        other.post_process_provider_id = "openai".to_string();
        assert_eq!(
            step_limit(&other, &Asker::Provider, "a text"),
            post_process_timeout(&other)
        );
    }

    // A check the server takes never asks the local model, whatever the
    // profile's provider is (`word_list_check::check_by`): its start isn't
    // the check's.
    #[test]
    fn a_check_the_server_takes_counts_no_start_of_the_local_model() {
        use crate::post_process_job::JobModel;
        use crate::word_list_check::{step_limit, Asker};
        let settings = server_model_falling_back_to_local();
        let server = Asker::Server {
            name: "a server".to_string(),
            model: JobModel::Own {
                id: "gemma-4-26b-a4b".to_string(),
            },
        };
        assert_eq!(
            step_limit(&settings, &server, "a text"),
            post_process_timeout(&settings)
        );
    }

    // At 60 s an hour of dictation would have to be written with about 300
    // tokens a second.
    #[test]
    fn another_provider_s_limit_grows_only_for_a_dictation_too_long_for_it() {
        let mut settings = local_settings();
        for provider in [
            "openai",
            "openrouter",
            "custom",
            "anthropic",
            "apple_intelligence",
        ] {
            settings.post_process_provider_id = provider.to_string();
            let secs = |settings: &AppSettings, minutes: usize| {
                post_process_timeout_for(settings, dictation(minutes * ONE_MINUTE)).as_secs()
            };
            for minutes in [0, 1, 3, 7] {
                assert_eq!(secs(&settings, minutes), 60, "{provider} {minutes} min");
            }
            assert_eq!(
                [16, 30, 60, 600].map(|minutes| secs(&settings, minutes)),
                [123, 230, 460, 600],
                "{provider}"
            );
            // A limit the user set stays as it is.
            let mut set = settings.clone();
            set.post_process_timeout_secs = 30;
            assert_eq!(secs(&set, 60), 30, "{provider}");
        }
    }

    #[test]
    fn a_server_s_chat_model_is_asked_for_more_than_the_helper_s_context() {
        let hour = dictation(60 * ONE_MINUTE);
        assert_eq!(server_answer_limit(hour), 23_256);
        assert_eq!(local_answer_limit(hour), u64::from(LOCAL_CONTEXT_TOKENS));
        for bytes in [0, ONE_MINUTE, 10 * ONE_MINUTE] {
            let request = dictation(bytes);
            assert_eq!(server_answer_limit(request), local_answer_limit(request));
        }
    }

    #[test]
    fn the_answer_limit_is_the_helper_s() {
        let server = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../src-llm-host/Server.cs");
        let server = std::fs::read_to_string(&server).unwrap();
        assert!(
            server.contains(&format!("MaxTokens = {LOCAL_ANSWER_TOKENS}")),
            "src-llm-host/Server.cs sets another answer limit"
        );
        // A ceiling there would cut the answer limit that grows with the
        // dictation (`local_answer_limit`) back again.
        assert!(
            !server.contains("MaxTokensLimit ="),
            "src-llm-host/Server.cs caps the answer limit DanyWhere asks for"
        );
    }

    fn context(system: &str) -> ContextBlock {
        ContextBlock {
            text_parts: Vec::new(),
            system: system.to_string(),
            legacy: system.to_string(),
            entry_ids: Vec::new(),
            earlier: Vec::new(),
            word_replacements: Vec::new(),
            pieces: Vec::new(),
            kept_selection: None,
        }
    }

    #[test]
    fn a_dictation_s_request_reads_all_it_carries_and_answers_with_the_dictation() {
        assert_eq!(
            RequestSize::of_dictation("Hallo Welt", None, None),
            RequestSize {
                read_bytes: 10,
                answer_bytes: 10,
            }
        );
        // The spoken instruction and earlier dictations are read only.
        let earlier = "x".repeat(400);
        assert_eq!(
            RequestSize::of_dictation("Hallo Welt", Some("formeller"), Some(&context(&earlier))),
            RequestSize {
                read_bytes: 10 + 9 + 400,
                answer_bytes: 10,
            }
        );
    }

    /// A block of collected context alone: 9000 bytes in two pieces.
    fn with_pieces() -> ContextBlock {
        let mut block = context("");
        block.pieces = vec![
            crate::collected_context::ContextPiece {
                text: "x".repeat(8000),
                app: Some("Mail".to_string()),
            },
            crate::collected_context::ContextPiece {
                text: "ü".repeat(500),
                app: None,
            },
        ];
        block
    }

    #[test]
    fn collected_context_is_read_and_with_an_instruction_alone_may_come_back() {
        assert_eq!(
            RequestSize::of_dictation("Hallo Welt", None, Some(&with_pieces())),
            RequestSize {
                read_bytes: 10 + 9000,
                answer_bytes: 10,
            }
        );
        assert_eq!(
            RequestSize::of_dictation("", Some("fasse zusammen"), Some(&with_pieces())),
            RequestSize {
                read_bytes: 14 + 9000,
                answer_bytes: 9000,
            }
        );
    }

    #[test]
    fn the_answer_limit_grows_with_the_pieces_an_instruction_alone_works_on() {
        let without = RequestSize::of_dictation("", Some("fasse zusammen"), None);
        let with = RequestSize::of_dictation("", Some("fasse zusammen"), Some(&with_pieces()));
        // 9000 bytes are 3000 tokens, a quarter more and 256: 4006.
        assert_eq!(
            (local_answer_limit(without), local_answer_limit(with)),
            (2048, 4006)
        );
        // With a dictation the answer is the dictation's, pieces or not.
        let dictated = RequestSize::of_dictation("Hallo Welt", None, Some(&with_pieces()));
        assert_eq!(local_answer_limit(dictated), 2048);
    }

    #[test]
    fn the_time_limit_grows_with_the_pieces() {
        let without = RequestSize::of_dictation("Hallo Welt", None, None);
        let with = RequestSize::of_dictation("Hallo Welt", None, Some(&with_pieces()));
        // 3004 tokens to read at 60 a second, two and a half times over.
        assert_eq!(
            (local_limit_secs(without), local_limit_secs(with)),
            (62, 187)
        );
        // An instruction alone may write as much as the pieces hold.
        let alone = RequestSize::of_dictation("", Some("fasse zusammen"), Some(&with_pieces()));
        let alone_without = RequestSize::of_dictation("", Some("fasse zusammen"), None);
        assert_eq!(
            (local_limit_secs(alone_without), local_limit_secs(alone)),
            (61, 1123)
        );
    }

    // The local model's server takes up to a minute to start (Sharplight's
    // first start compiles its kernels), so the limit counts from the
    // moment it is ready (user, 2026-12-01, option a). On a paused clock,
    // which moves only when every task waits, so a busy machine changes
    // nothing: a limit of 400 ms, a start of 1200 ms.
    const LIMIT: Duration = Duration::from_millis(400);
    const START: Duration = Duration::from_millis(1200);

    /// What `local_llm::resolve` does while the server starts.
    async fn wait_for_the_server(wait: Duration) {
        let _waiting = waiting_for_local_server();
        tokio::time::sleep(wait).await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_start_of_the_local_server_does_not_count_toward_the_limit() {
        let started = tokio::time::Instant::now();
        let answer = within_limit_once_ready(LIMIT, async {
            wait_for_the_server(START).await;
            tokio::time::sleep(Duration::from_millis(200)).await;
            "answer"
        })
        .await;
        assert_eq!(answer, Ok("answer"), "after {:?}", started.elapsed());
        assert_eq!(started.elapsed(), START + Duration::from_millis(200));
    }

    #[tokio::test(start_paused = true)]
    async fn the_limit_counts_once_the_local_server_is_ready() {
        let started = tokio::time::Instant::now();
        let answer = within_limit_once_ready(LIMIT, async {
            wait_for_the_server(START).await;
            std::future::pending::<()>().await;
        })
        .await;
        assert_eq!(answer, Err(LimitReached));
        assert_eq!(started.elapsed(), START + LIMIT);
    }

    #[tokio::test(start_paused = true)]
    async fn the_time_before_the_wait_counts_too() {
        // 300 ms of the 400 ms are used before the start, 100 ms remain.
        let started = tokio::time::Instant::now();
        let answer = within_limit_once_ready(LIMIT, async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            wait_for_the_server(START).await;
            std::future::pending::<()>().await;
        })
        .await;
        assert_eq!(answer, Err(LimitReached));
        assert_eq!(started.elapsed(), START + LIMIT);
    }

    #[tokio::test(start_paused = true)]
    async fn without_the_local_server_the_limit_counts_from_the_start() {
        let started = tokio::time::Instant::now();
        let answer = within_limit_once_ready(LIMIT, std::future::pending::<()>()).await;
        assert_eq!(answer, Err(LimitReached));
        assert_eq!(started.elapsed(), LIMIT);
        assert_eq!(
            within_limit_once_ready(LIMIT, async { 7 }).await,
            Ok(7),
            "an answer in time"
        );
    }

    // What is left of the limit, for a retry that must end within it
    // (`danywhere_llm::flow`): the limit less the time that counted; a
    // wait for the local model's server counts as little here as for the
    // limit itself.
    #[tokio::test(start_paused = true)]
    async fn the_time_left_is_the_limit_less_what_counted() {
        assert_eq!(time_left(), None, "no limit outside one");
        let answer = within_limit_once_ready(LIMIT, async {
            assert_eq!(time_left(), Some(LIMIT));
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(time_left(), Some(Duration::from_millis(300)));
            {
                let _waiting = waiting_for_local_server();
                tokio::time::sleep(START).await;
                assert_eq!(time_left(), Some(Duration::from_millis(300)));
            }
            assert_eq!(time_left(), Some(Duration::from_millis(300)));
            tokio::time::sleep(Duration::from_millis(250)).await;
            time_left()
        })
        .await;
        assert_eq!(answer, Ok(Some(Duration::from_millis(50))));
    }

    #[tokio::test]
    async fn a_wait_outside_a_limit_changes_nothing() {
        // The warm-up at the start of a recording waits under no limit.
        wait_for_the_server(Duration::from_millis(10)).await;
    }
}
