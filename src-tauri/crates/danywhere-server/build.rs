//! How the program `danywhere-server` is linked, so that it starts from
//! where a package puts it: the app's resource folder
//! (`scripts/ci/build-server.sh`). Only the program gets these arguments,
//! never the library or a test.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        // A deb or rpm puts the program into `/usr/lib/DanyWhere`, beside the
        // libraries the package brings; in an AppImage it lies in
        // `usr/lib/DanyWhere` and those libraries one folder up, in
        // `usr/lib`. So it looks beside itself and one folder up before it
        // asks the system, as the app's own program looks in
        // `../lib/DanyWhere` and `../lib` (`src-tauri/build.rs`).
        Ok("linux") => {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN:$ORIGIN/..");
        }
        // CPAL, which the audio adapter brings along, links two CoreAudio
        // functions that only exist on macOS 14.2 and later. Linked weakly,
        // the framework doesn't keep the program from starting on an older
        // macOS; the server never opens an audio device. The app's program
        // does the same (`src-tauri/build.rs`).
        Ok("macos") => {
            println!("cargo:rustc-link-arg-bins=-Wl,-weak_framework,CoreAudio");
            link_clang_rt_osx();
        }
        _ => {}
    }
}

/// Links clang's compiler runtime, which holds `__isPlatformVersionAtLeast`:
/// C code built for an older macOS than its SDK calls it for every
/// availability check, and rustc doesn't link it by itself. The app's build
/// script does the same for its program. Where clang or the library isn't
/// found, nothing is added and a program that needs the function fails to
/// link, naming it.
fn link_clang_rt_osx() {
    let Ok(output) = std::process::Command::new("clang")
        .arg("--print-resource-dir")
        .output()
    else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let Ok(resource_dir) = String::from_utf8(output.stdout) else {
        return;
    };
    let darwin_dir = std::path::Path::new(resource_dir.trim()).join("lib/darwin");
    if !darwin_dir.join("libclang_rt.osx.a").exists() {
        return;
    }
    println!("cargo:rustc-link-search=native={}", darwin_dir.display());
    println!("cargo:rustc-link-lib=static=clang_rt.osx");
}
