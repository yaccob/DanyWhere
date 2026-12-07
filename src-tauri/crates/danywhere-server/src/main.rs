//! The program `danywhere-server` (`danywhere_server::program`).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match danywhere_server::program::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failed) => {
            eprintln!("danywhere-server: {}", failed.message);
            ExitCode::from(failed.code)
        }
    }
}
