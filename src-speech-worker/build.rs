//! Hands the worker the Sharplight commit it is pinned to (`sharplight.lock`)
//! and refuses to build when `Cargo.toml` names another commit for the
//! bindings: the bindings and the native library are a pair of one commit.

#[path = "src/pin.rs"]
#[allow(dead_code)]
mod pin;

fn main() {
    println!("cargo:rerun-if-changed=sharplight.lock");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=src/pin.rs");
    let lock =
        std::fs::read_to_string("sharplight.lock").expect("sharplight.lock beside Cargo.toml");
    let cargo_toml = std::fs::read_to_string("Cargo.toml").expect("Cargo.toml");
    match pin::check(&lock, &cargo_toml) {
        Ok(pin) => {
            println!("cargo:rustc-env=SHARPLIGHT_COMMIT={}", pin.commit);
            println!("cargo:rustc-env=SHARPLIGHT_ABI={}", pin.abi);
        }
        Err(problem) => {
            eprintln!("danywhere-speech-worker: {problem}");
            std::process::exit(1);
        }
    }
}
