//! The one-shot runs without a window: `--transcribe-file` and
//! `--list-devices` drive the app's transcription and print the result
//! (moved out of lib.rs, phase 4 of the backend rework). DanyWhere:
//! `--stream-file` sends a file through a dictation's live path instead.

use crate::cli::CliArgs;
use crate::settings_store::get_settings;
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::transcription::TranscriptionManager;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Convert an unexpected panic on the headless worker into a normal CLI
/// failure. Without this guard the Tauri event loop remains alive after the
/// worker exits, leaving `--transcribe-file` hung indefinitely.
pub(crate) fn run_headless_guarded<F>(operation: F) -> i32
where
    F: FnOnce() -> i32,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation)) {
        Ok(code) => code,
        Err(payload) => {
            let message = if let Some(message) = payload.downcast_ref::<&str>() {
                (*message).to_string()
            } else if let Some(message) = payload.downcast_ref::<String>() {
                message.clone()
            } else {
                "unknown panic".to_string()
            };
            eprintln!("error: headless transcription panicked: {message}");
            1
        }
    }
}

/// Headless one-shot transcription for the `--transcribe-file` / `--list-devices`
/// path. Drives the same `TranscriptionManager::transcribe` the app uses; no
/// mic, no VAD, no download. Returns a process exit code (0 ok, 1 runtime
/// failure, 2 bad input/usage).
pub(crate) fn run_headless_transcription(app: &AppHandle, args: &CliArgs) -> i32 {
    use std::time::Instant;

    // --list-devices: print registered compute devices (with indices) and exit.
    // DanyWhere: first the speech helper's, which the app reads its GPU from
    // without transcribe.cpp (a computer without the helper says so and goes
    // on), then transcribe.cpp's, whose indices --device-index takes.
    if args.list_devices {
        match app
            .try_state::<crate::app_managers::SpeechHelper>()
            .map(|speech| speech.devices().get())
        {
            Some(Ok(devices)) => {
                println!("Speech helper compute devices:");
                for device in &devices {
                    println!("  {}", device.list_line());
                }
            }
            Some(Err(error)) => println!("No speech helper compute devices: {error}"),
            None => println!("No speech helper compute devices: no helper in this run"),
        }
        let tm = app.state::<Arc<TranscriptionManager>>();
        let devices = match danywhere_transcription::transcription::describe_compute_devices(&tm) {
            Ok(devices) => devices,
            Err(e) => {
                eprintln!("error: {}", e);
                return 1;
            }
        };
        if devices.is_empty() {
            println!("No transcribe-cpp compute devices registered.");
        } else {
            println!("transcribe-cpp compute devices:");
            for d in &devices {
                println!("  {}", d);
            }
        }
        if args.transcribe_file.is_none() && args.stream_file.is_none() {
            return 0;
        }
    }

    // --list-models: print the model registry (catalog + on-disk + custom) with
    // their ids — the same ids `--model` accepts — then exit. `--json` emits the
    // full ModelInfo array for scripting.
    if args.list_models {
        let model_manager = app.state::<Arc<ModelManager>>();
        let models = model_manager.get_available_models();
        if args.json {
            match serde_json::to_string_pretty(&models) {
                Ok(s) => println!("{}", s),
                Err(e) => {
                    eprintln!("error: failed to serialize models: {}", e);
                    return 1;
                }
            }
        } else if models.is_empty() {
            println!("No models available.");
        } else {
            println!("Available models (✓ = installed):");
            let width = models.iter().map(|m| m.id.len()).max().unwrap_or(0);
            for m in &models {
                let mark = if m.is_downloaded { "✓" } else { " " };
                let rec = if m.is_recommended {
                    "  [recommended]"
                } else {
                    ""
                };
                println!(
                    "  {}  {:<width$}  {}{}",
                    mark,
                    m.id,
                    m.name,
                    rec,
                    width = width
                );
            }
        }
        if args.transcribe_file.is_none() && args.stream_file.is_none() {
            return 0;
        }
    }

    // DanyWhere: --stream-file reads its WAV as --transcribe-file does.
    let Some(wav) = args
        .transcribe_file
        .clone()
        .or_else(|| args.stream_file.clone())
    else {
        return 0;
    };

    // read_wav_samples reads 16-bit int samples and does no validation; the app
    // only ever saves 16 kHz mono 16-bit PCM, so reject anything else rather than
    // transcribe garbage / mis-time / mis-decode.
    match hound::WavReader::open(&wav) {
        Ok(reader) => {
            let spec = reader.spec();
            if spec.sample_rate != 16_000
                || spec.channels != 1
                || spec.bits_per_sample != 16
                || spec.sample_format != hound::SampleFormat::Int
            {
                eprintln!(
                    "error: expected 16 kHz mono 16-bit PCM WAV, got {} Hz / {} ch / {}-bit {:?}",
                    spec.sample_rate, spec.channels, spec.bits_per_sample, spec.sample_format
                );
                return 2;
            }
        }
        Err(e) => {
            eprintln!("error: cannot open {}: {}", wav.display(), e);
            return 2;
        }
    }

    let samples = match danywhere_storage::recording::read_wav_samples(&wav) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to read {}: {}", wav.display(), e);
            return 2;
        }
    };
    let audio_secs = samples.len() as f64 / 16_000.0;

    let tm = app.state::<Arc<TranscriptionManager>>();

    let model_id = args
        .model
        .clone()
        .unwrap_or_else(|| get_settings(app).selected_model);
    if model_id.is_empty() {
        eprintln!("error: no model selected (pass --model or pick one in the app)");
        return 2;
    }

    // --device-index hard-selects a compute device by its --list-devices registry
    // index (transcribe-cpp / whisper-family models only; not persisted). Omit it
    // to use the persisted accelerator setting.
    let device_index = args.device_index;
    let requested_device = match device_index {
        Some(idx) => format!("index {}", idx),
        None => "settings".to_string(),
    };

    // DanyWhere: `--engine` names who recognizes this file's speech, whatever
    // the setting and the rule say (`danywhere_core::recognition`).
    if let Some(engine) = args.engine() {
        tm.force_engine(Some(engine));
    }

    // Cold load (timed).
    let load_start = Instant::now();
    if let Err(e) = tm.load_model_with_device(&model_id, device_index) {
        eprintln!("error: load_model('{}') failed: {}", model_id, e);
        return 1;
    }
    let load_ms = load_start.elapsed().as_millis() as u64;
    // DanyWhere: --stream-file goes through the live path instead.
    if args.stream_file.is_some() {
        let loaded = Loaded {
            model_id: &model_id,
            device_index,
            load_ms,
        };
        return stream_runs(app, &tm, args, &loaded, &samples);
    }
    let mut bound_backend = tm.current_backend();
    // DanyWhere: the engine that holds the model. Read again after each run:
    // a run Sharplight fails gives the model to the worker.
    let mut engine = tm.holding_engine();

    let runs = args.repeat.unwrap_or(1).max(1);
    let mut times_ms: Vec<u64> = Vec::new();
    let mut text = String::new();
    let mut language = None;
    let mut cut_short = None;
    for i in 0..runs {
        // If the model's unload-timeout is "Immediately", transcribe() unloads
        // the engine after each run; reload (untimed) so repeats keep working
        // and the inference timing below stays clean.
        if !tm.is_model_loaded() {
            if let Err(e) = tm.load_model_with_device(&model_id, device_index) {
                eprintln!("error: reload before run {} failed: {}", i + 1, e);
                return 1;
            }
        }
        let t = Instant::now();
        // The stored settings: no dictation runs in a headless run.
        match tm.transcribe_batch(samples.clone(), &run_settings(app, args)) {
            Ok(out) => {
                text = out.text;
                language = out.language;
                cut_short = out.cut_short;
            }
            Err(e) => {
                eprintln!("error: transcribe failed: {}", e);
                return 1;
            }
        }
        times_ms.push(t.elapsed().as_millis() as u64);
        // Unless the model was unloaded at once after the run (the unload
        // timeout "Immediately"): then what held it before the run stands.
        if let Some(holding) = tm.holding_engine() {
            engine = Some(holding);
            bound_backend = tm.current_backend().or(bound_backend);
        }
    }
    let best_ms = times_ms.iter().copied().min().unwrap_or(0);
    let rtf = if best_ms > 0 {
        audio_secs / (best_ms as f64 / 1000.0)
    } else {
        0.0
    };

    if args.json {
        println!(
            "{}",
            serde_json::json!({
                "model": model_id,
                "requested_device": requested_device,
                "bound_backend": bound_backend,
                // "worker" or "sharplight": who held the model in the end.
                "engine": engine,
                "audio_secs": audio_secs,
                "load_ms": load_ms,
                "transcribe_ms": times_ms,
                "best_ms": best_ms,
                "rtf": rtf,
                "text": text,
                // The language the last run ran in (null: the model's own
                // detection) and how it was chosen.
                "language": language.as_ref().and_then(|l| l.language.clone()),
                "language_source": language.as_ref().map(|l| l.source.as_str()),
                // "repetition" or "limit" when the model stopped early.
                "cut_short": cut_short.map(|cut| cut.code()),
            })
        );
    } else {
        println!(
            "model={} device={} backend={} engine={} audio={:.2}s load={}ms best={}ms rtf={:.2}x",
            model_id,
            requested_device,
            bound_backend.as_deref().unwrap_or("?"),
            match engine {
                Some(danywhere_core::recognition::Engine::Worker) => "worker",
                Some(danywhere_core::recognition::Engine::Sharplight) => "sharplight",
                // A run without a window has no link to a server; the name
                // is the settings' and the windowed app's.
                Some(danywhere_core::recognition::Engine::Server) => "server",
                None => "?",
            },
            audio_secs,
            load_ms,
            best_ms,
            rtf,
        );
        println!("text: {}", text);
    }
    0
}

/// DanyWhere: the stored settings with `--language` over their language, for
/// the runs of a file; nothing is stored.
fn run_settings(app: &AppHandle, args: &CliArgs) -> danywhere_core::settings::AppSettings {
    let mut settings = get_settings(app);
    if let Some(language) = &args.language {
        settings.selected_language = language.clone();
    }
    settings
}

/// DanyWhere: the model of a run of `--stream-file`, as it was loaded.
struct Loaded<'a> {
    model_id: &'a str,
    device_index: Option<usize>,
    load_ms: u64,
}

/// DanyWhere: `--stream-file`: `samples` through the live path of the model
/// loaded now (`TranscriptionManager::stream_file`), at the pace of a
/// recording, `--repeat` times; prints the text, the engine whose stream
/// wrote it in each run (`null`: none did, the recording was run as a
/// whole), the time from the last frame to the text, and the seconds of
/// audio handed over when the model's own stream first showed text, in the
/// worker or in the helper (`null`: it showed none). Exit codes as for
/// `--transcribe-file`.
fn stream_runs(
    app: &AppHandle,
    tm: &TranscriptionManager,
    args: &CliArgs,
    loaded: &Loaded,
    samples: &[f32],
) -> i32 {
    use danywhere_transcription::transcription::RECORDING_PACE;
    let mut settings = run_settings(app, args);
    settings.selected_model = loaded.model_id.to_string();
    let audio_secs = samples.len() as f64 / 16_000.0;
    let runs = args.repeat.unwrap_or(1).max(1);
    let mut after_ms = Vec::new();
    let mut streamed_by = Vec::new();
    // Seconds of audio, to the millisecond, before the first text showed.
    let mut first_text_s: Vec<Option<f64>> = Vec::new();
    let mut text = String::new();
    for i in 0..runs {
        // As for --transcribe-file: a model that unloads right after use
        // is loaded again, untimed.
        if !tm.is_model_loaded() {
            if let Err(e) = tm.load_model_with_device(loaded.model_id, loaded.device_index) {
                eprintln!("error: reload before run {} failed: {}", i + 1, e);
                return 1;
            }
        }
        match tm.stream_file(samples, &settings, RECORDING_PACE) {
            Ok(out) => {
                after_ms.push(out.after_last_frame.as_millis() as u64);
                streamed_by.push(out.streamed_by);
                first_text_s.push(
                    out.first_text_after_audio
                        .map(|audio| audio.as_millis() as f64 / 1000.0),
                );
                text = out.text;
            }
            Err(e) => {
                eprintln!("error: streaming failed: {}", e);
                return 1;
            }
        }
    }
    let best_ms = after_ms.iter().copied().min().unwrap_or(0);
    let engine = tm.holding_engine();
    if args.json {
        println!(
            "{}",
            serde_json::json!({
                "model": loaded.model_id,
                "language": settings.selected_language,
                // Who held the model in the end.
                "engine": engine,
                // Whose stream wrote each run's text; null: none did.
                "streamed_by": streamed_by,
                "audio_secs": audio_secs,
                "load_ms": loaded.load_ms,
                "after_last_frame_ms": after_ms,
                "best_after_last_frame_ms": best_ms,
                // Per run, the seconds of audio handed over when the
                // model's own stream first showed text; null: it showed
                // none.
                "first_text_after_audio_s": first_text_s,
                "text": text,
            })
        );
    } else {
        println!(
            "model={} engine={:?} streamed_by={:?} audio={:.2}s load={}ms best_after_last_frame={}ms \
             first_text_after_audio_s={:?}",
            loaded.model_id,
            engine,
            streamed_by,
            audio_secs,
            loaded.load_ms,
            best_ms,
            first_text_s
        );
        println!("text: {}", text);
    }
    0
}

#[cfg(test)]
mod headless_guard_tests {
    use super::run_headless_guarded;

    #[test]
    fn preserves_normal_exit_codes() {
        assert_eq!(run_headless_guarded(|| 2), 2);
    }

    #[test]
    fn converts_worker_panics_to_runtime_failures() {
        assert_eq!(run_headless_guarded(|| panic!("simulated failure")), 1);
    }
}
