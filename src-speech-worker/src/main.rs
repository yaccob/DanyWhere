//! `danywhere-speech-worker`: see the crate's documentation (`lib.rs`) and
//! `args.rs` for the command line.

use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use danywhere_speech_worker::args::{self, Args};
use danywhere_speech_worker::protocol::{Emitter, Event, Load};
use danywhere_speech_worker::serve::Worker;
use danywhere_speech_worker::sharplight_engine::SharplightEngine;
use danywhere_speech_worker::system;

fn main() -> ExitCode {
    let out = Emitter::new(io::stdout());
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(problem) => {
            eprintln!("danywhere-speech-worker: {problem}");
            return ExitCode::from(2);
        }
    };
    if args.prepare && args.model.is_none() {
        eprintln!(
            "usage: danywhere-speech-worker --prepare --model <gguf> \
             [--provider auto|metal|vulkan|cpu] [--no-live]"
        );
        return ExitCode::from(2);
    }
    match run(&args, &out) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            out.emit(Event::new("error").with("message", problem));
            ExitCode::from(1)
        }
    }
}

fn run(args: &Args, out: &Emitter) -> Result<(), String> {
    // What the app names as the helper's Sharplight folder, where the
    // engine keeps what it compiled.
    let storage = std::env::var_os("SHARPLIGHT_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let gpu_provider = system::gpu_provider();
    let engine = SharplightEngine::open(
        args.library.as_deref(),
        storage,
        gpu_provider,
        env!("SHARPLIGHT_COMMIT"),
    )?;
    let os = system::runtime();
    let worker = Worker {
        engine: &engine,
        out: out.clone(),
        footprint: &system::footprint_mb,
        gpu_provider,
        update_ms: args.update_ms,
        os: &os,
    };
    if args.info {
        worker.info();
        return Ok(());
    }
    if args.prepare {
        let model = args.model.clone().unwrap_or_default();
        return worker.prepare(&Load {
            model,
            provider: args.provider.clone(),
            live: !args.no_live,
        });
    }
    worker.hello();
    worker
        .serve(&mut io::stdin().lock())
        .map_err(|error| error.to_string())
}
