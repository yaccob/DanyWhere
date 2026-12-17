# Build Instructions

This guide covers how to set up the development environment and build DanyWhere from source across different platforms.

## Prerequisites

### All Platforms

- [Rust](https://rustup.rs/) (latest stable)
- [Bun](https://bun.sh/) package manager
- [Tauri Prerequisites](https://tauri.app/start/prerequisites/)
- Optional, only for the local post-processing model: the [.NET SDK](https://dotnet.microsoft.com/download) in the exact version `src-llm-host/global.json` names (see [The local model helper](#the-local-model-helper-src-llm-host))
- For speech recognition on this computer: the same .NET SDK (`src-live-host/global.json`) and the Sharplight packages that `src-live-host/sharplight.lock` pins, to build the speech helper (see [The speech helper](#the-speech-helper-src-live-host)). Without it the app builds and starts, but dictates through a server only

### Platform-Specific Requirements

#### macOS

- Xcode Command Line Tools
- Install with: `xcode-select --install`

#### Windows

- Microsoft C++ Build Tools: Visual Studio 2019/2022 with C++ development
  tools, or Visual Studio Build Tools 2019/2022
- [CMake](https://cmake.org/download/) (must be on `PATH`):

  ```powershell
  winget install Kitware.CMake
  ```

#### Linux

- Build essentials, among them `perl` and `make`: on Linux OpenSSL is compiled into the programs (native-tls's feature `vendored`, the `native-tls` entry in `src-tauri/Cargo.toml`), so a package needs no OpenSSL of the system and no `libssl-dev`; a clean build takes about a minute longer for it
- ALSA development libraries
- Install with:

  ```bash
  # Ubuntu/Debian
  sudo apt update
  sudo apt install build-essential libevdev-dev libasound2-dev pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libgtk-layer-shell0 libgtk-layer-shell-dev patchelf cmake

  # Fedora/RHEL
  sudo dnf groupinstall "Development Tools"
  sudo dnf install alsa-lib-devel pkgconf perl perl-FindBin perl-IPC-Cmd perl-File-Compare perl-File-Copy libevdev-devel \
    gtk3-devel webkit2gtk4.1-devel libappindicator-gtk3-devel librsvg2-devel \
    gtk-layer-shell gtk-layer-shell-devel cmake

  # Arch Linux
  sudo pacman -S base-devel libevdev alsa-lib pkgconf perl \
    gtk3 webkit2gtk-4.1 libappindicator-gtk3 librsvg gtk-layer-shell cmake
  ```

## Setup Instructions

### 1. Clone the Repository

```bash
git clone https://github.com/yaccob/DanyWhere.git
cd DanyWhere
```

### 2. Install Dependencies

```bash
bun install
```

### 3. Start Dev Server

```bash
bun tauri dev
```

### 4. Build for Production

```bash
bun run tauri build
```

This compiles a release binary and generates platform-specific bundles (deb, rpm, AppImage on Linux; dmg on macOS; msi on Windows).

### 5. Run the Tests

```bash
(cd src-tauri && cargo test --workspace)
bun run check:layers
bun run check:version
```

On macOS raise the limit of open files first, `ulimit -n 4096`: a shell there starts with 256, and the transcription's tests fail with "Too many open files".

`src-tauri/` is a Cargo workspace: the app crate plus the crates under `src-tauri/crates/` (see [AGENTS.md](AGENTS.md#backend-layers-crates)). `--workspace` tests all of them; [CONTRIBUTING.md](CONTRIBUTING.md#pull-requests) lists the other checks to run before a pull request.

### 6. Compile for Windows on Linux

Code under `cfg(windows)` isn't compiled by a build on Linux or macOS. On Linux (x86_64 or aarch64), `scripts/check-windows/` compiles the Rust code for Windows with `cargo check` or `cargo clippy` through [cargo-xwin](https://github.com/rust-cross/cargo-xwin), so that a wrong type or a missing import shows before the Windows build on GitHub. It compiles and runs nothing: it is no test, and refuses `cargo test`.

Once, without root (about 1.7 GB in `~/.local/share/danywhere-check-windows`, or `$DANYWHERE_CHECK_WINDOWS_HOME`):

```bash
scripts/check-windows/setup.sh --accept-microsoft-license
```

It installs the Rust targets `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc`, and the versions `scripts/check-windows/pins.sh` pins of LLVM (clang-cl, lld-link, llvm-lib, llvm-rc), cargo-xwin and Ninja. Its last step downloads Microsoft's CRT and Windows SDK, which come under [Microsoft's licence terms](https://go.microsoft.com/fwlink/?LinkId=2086102): they allow the files on your build devices "solely to compile, build, and verify applications", and don't allow handing them on. Without the option it stops there and says so. Running it again fetches only what is missing.

Then, as often as needed:

```bash
scripts/check-windows/check.sh check -p danywhere-platform --all-targets
scripts/check-windows/check.sh clippy -p danywhere --all-targets -- -D warnings
scripts/check-windows/check.sh check --target aarch64-pc-windows-msvc -p danywhere
```

Everything after `check` or `clippy` goes to cargo; without `--target` it compiles for `x86_64-pc-windows-msvc`, as the releases do. The build goes to `src-tauri/target/check-windows` (or `$DANYWHERE_WINDOWS_TARGET_DIR`), so the Linux build isn't rebuilt. The last line is always `== Windows: compiled, not tested: exit <code>`.

### 7. The X11 shortcut test

One test of Tauri's shortcut plugin needs a real X server, so `cargo test` skips it (`#[ignore]`): `shortcut::tauri_impl::tests::on_x11` in `src-tauri/src/shortcut/tauri_impl.rs`. It opens a window with the focus, grabs Enter as a shortcut through global-hotkey and presses Enter through XTest, as Enigo does: the shortcut gets the key while it is registered, the window gets the next key at once after the shortcut was unregistered and let go of, and the shortcut gets it again once registered anew. Linux only. It needs Xvfb, which brings `xkbcomp` along (the package `xvfb` on Debian and Ubuntu, `xorg-x11-server-Xvfb` on Fedora):

```bash
cd src-tauri
xvfb-run -a cargo test -p danywhere --lib shortcut::tauri_impl::tests::on_x11 -- --include-ignored
```

A second one, `shortcut::work::tests::on_x11` in `src-tauri/src/shortcut/work/tests.rs`, registers through global-hotkey on a thread that plays the main thread, as the plugin does: while a pass of the shortcuts' thread waits for it, that thread chooses another profile, and a press right after is the new profile's. It shares global-hotkey's one receiver of events with the first, so run them one after the other:

```bash
xvfb-run -a cargo test -p danywhere --lib on_x11 -- --include-ignored --test-threads=1
```

On a desktop with X11 the same command without `xvfb-run` runs it on the desktop's own server, whose window in front then loses the focus for a moment.

### 8. Files earlier Windows packages left

The NSIS template deletes only what its own package brings, so a file that leaves the package would stay in the program's folder after an update, and keep the folder after an uninstall. `src-tauri/nsis/old-files.nsh` names each such file exactly (transcribe.cpp's DLLs and `vcomp140.dll` up to 0.9.10, among others), and `src-tauri/nsis/installer.nsi` deletes them at an install over an earlier DanyWhere and at an uninstall. The MSI needs no list: its major upgrade removes the earlier product's files, and its uninstall all of its own. When a file leaves the package, add the file list of the last release that had it to `src-tauri/nsis/released-files.json` and its path to the list; the test says what's missing:

```bash
bun scripts/windows-old-files.test.ts
```

It compiles the list with `makensis` where it is on the `PATH` (the package `nsis` on Debian and Ubuntu, or `MAKENSIS=<path>`), and says so where it isn't; `DANYWHERE_REQUIRE_MAKENSIS=1` makes that a failure.

On Windows, without any DanyWhere on the computer (GitHub's `windows-latest` or one of ours), with Python 3 and a new installer built from the branch, the script `scripts/ci/windows-old-files-check.py` installs 0.9.10 (downloaded from its release and checked against its SHA-256), brings the new package over it, looks for the old files, starts `danywhere.exe --version` and compares the commit it names with `--commit`, uninstalls with `/S` and looks for the program's folder. It goes one of two ways:

- `--way update` (the default), as the updater goes: the new package with `/S /UPDATE` over 0.9.10;
- `--way uninstall-first`, as a person goes who updated 0.9.10 to 0.10.1 and starts the new setup by hand with "uninstall before installing" chosen: 0.10.1 (downloaded as 0.9.10 is) with `/S /UPDATE`, which leaves the old files, its uninstaller in place as the setup's page runs it (`/S _?=<folder>`), then the new package with `/S`. The setup then finds no `danywhere.exe` in the folder, only the registry's word that the folder is DanyWhere's (`${MANUPRODUCTKEY}`, or the folder the page uninstalled from).

```powershell
python scripts\ci\windows-old-files-check.py --new DanyWhere_<version>_x64-setup.exe --commit <commit>
python scripts\ci\windows-old-files-check.py --new DanyWhere_<version>_x64-setup.exe --commit <commit> --way uninstall-first
```

Each step prints one line. On x64, with the change, the first prints:

```
downloaded https://github.com/yaccob/DanyWhere/releases/download/danywhere-v0.9.10/DanyWhere_0.9.10_x64-setup.exe (SHA-256 checked)
install 0.9.10: exit 0, folder C:\Users\<user>\AppData\Local\DanyWhere
old files after 0.9.10: 20 of 20: transcribe.dll, ggml.dll, … resources\default_settings.json
update: exit 0
old files after the update: none
--version: exit 0: danywhere <version> (commit <commit>)
uninstall: exit 0
folder after the uninstall: gone (C:\Users\<user>\AppData\Local\DanyWhere)
RESULT: ok
```

and the second:

```
downloaded https://github.com/yaccob/DanyWhere/releases/download/danywhere-v0.9.10/DanyWhere_0.9.10_x64-setup.exe (SHA-256 checked)
downloaded https://github.com/yaccob/DanyWhere/releases/download/danywhere-v0.10.1/DanyWhere_0.10.1_x64-setup.exe (SHA-256 checked)
install 0.9.10: exit 0, folder C:\Users\<user>\AppData\Local\DanyWhere
old files after 0.9.10: 20 of 20: transcribe.dll, ggml.dll, … resources\default_settings.json
update to 0.10.1: exit 0
old files after 0.10.1: 20 of 20: transcribe.dll, ggml.dll, … resources\default_settings.json
uninstall first, as the new setup's page does: exit 0, danywhere.exe gone, old files left: 15: transcribe.dll, … resources\models\silero-vad-v6.2-F32.gguf
install: exit 0
old files after the install: none
--version: exit 0: danywhere <version> (commit <commit>)
uninstall: exit 0
folder after the uninstall: gone (C:\Users\<user>\AppData\Local\DanyWhere)
RESULT: ok
```

and each exits with 0; on ARM64 the old files are 6 of 20 (the ARM64 packages linked transcribe.cpp statically) and 1 is left after 0.10.1's uninstaller. A package without the list of old files ends with `RESULT: failed (old files left, folder left)` on either way, one whose setup looks only for `danywhere.exe` in the folder ends the second way with `RESULT: failed (old files left)`, and each exits with 1. So does a run where the old version left fewer old files than its package holds (`old files missing before`: nothing would be tested), and a build whose `--version` names another commit or none (`commit`). Where another DanyWhere is on the computer (installed for this user or for all users, NSIS or MSI, running, in the autostart or portable on the desktop), the script names what it found, touches nothing and exits with 2.

### 9. Try an update without a release

`scripts/update-try.ts` serves, on 127.0.0.1 only, a latest.json that offers a package of your own build as version 99.0.0, signed by a throwaway key it makes in a temporary folder and removes at the end; the real key is never needed. Only a **debug** build reads the two variables it prints (`DANYWHERE_UPDATE_TRY_ENDPOINT`, `DANYWHERE_UPDATE_TRY_PUBKEY`, `src-tauri/src/app_ports/update_install.rs`); a release build ignores them. The package may be the same build as the one that runs: the version in latest.json makes it an update, and the file that gets replaced shows that it was installed. `--mode` chooses what the server does: `ok`, `slow` (about 256 KB a second, to dictate while it loads), `cut-off` (the connection ends half-way), `bad-signature`, `missing` (404).

What to look at on every system: the announcement once (the system's notification, the tray's dot and top line, the window's bar), never while a dictation runs and only a minute after it; "What's new?" and the view's "Install … and restart"; the footer's progress while you dictate; nothing installs while a dictation records, is transcribed, post-processed or inserted, or while History transcribes an entry again; a dictation started in the moment the loading ends goes in first; the window closed and opened again shows the progress where it is; two clicks start one loading; every failure leaves the installed version running and names its reason in the footer, and a click starts anew. "Only at the next start" is the view's choice while it waits for a dictation (dictate while it loads, then press it), then Quit from the tray menu: it installs without starting again; the footer says "Installs when DanyWhere quits" until then, and the view installs it at once on a press, without the net. On macOS ⌘Q, the app menu's and the Dock's Quit install it the same way. A Quit while it installs waits for the end, and a second Quit does nothing more; from the Quit on, a dictation's key starts nothing and says why. A signal, a shutdown or a crash installs nothing then: the folder update in the cache folder keeps the package with `danywhere-<version>.wish.json`, and the next start installs it before its window opens and starts again as the new version, once (with `DANYWHERE_UPDATE_TRY_*` set for that start too, as it checks the package against the update file where its signature doesn't name its version). A deb or an rpm, or a try that failed, waits as loaded instead, and the footer says why the last try failed. Each start removes what isn't newer than the running version.

**Linux (AppImage):**

```bash
bun run tauri build --debug --bundles appimage
cp src-tauri/target/debug/bundle/appimage/DanyWhere_*_amd64.AppImage /tmp/DanyWhere-try.AppImage
bun scripts/update-try.ts --package src-tauri/target/debug/bundle/appimage/DanyWhere_*_amd64.AppImage --mode slow
# in another terminal, with the two lines it printed:
DANYWHERE_UPDATE_TRY_ENDPOINT=… DANYWHERE_UPDATE_TRY_PUBKEY=… /tmp/DanyWhere-try.AppImage
```

A full disk: start the copy with `XDG_CACHE_HOME` on a small tmpfs (`sudo mount -t tmpfs -o size=1M tmpfs /mnt/small`). deb and rpm: `--bundles deb` (or `rpm`), install the package, start `/usr/bin/danywhere` with the variables, and close the password question to see "the password wasn't given".

**macOS:** `bun run tauri build --debug --bundles app`, then `tar -czf /tmp/DanyWhere.app.tar.gz -C src-tauri/target/debug/bundle/macos DanyWhere.app`, copy the `.app` into a folder of your own, serve the `.tar.gz` (`--target darwin-aarch64-app` on Apple silicon) and start the program DanyWhere.app/Contents/MacOS/danywhere in that copy with the variables.

**Windows (a person, on a Windows computer):**

1. `bun run tauri build --debug --bundles nsis`, then run `src-tauri\target\debug\bundle\nsis\DanyWhere_<version>_x64-setup.exe` to install that build.
2. In PowerShell: `bun scripts/update-try.ts --package src-tauri\target\debug\bundle\nsis\DanyWhere_<version>_x64-setup.exe --mode slow`.
3. In a second PowerShell: `$env:DANYWHERE_UPDATE_TRY_ENDPOINT="…"; $env:DANYWHERE_UPDATE_TRY_PUBKEY="…"; & "$env:LOCALAPPDATA\DanyWhere\danywhere.exe"` (the folder the installer chose).
4. Click "Update available" in the footer (or "What's new?" in the bar), then "Install … and restart", and dictate while it loads. Once the dictation's text is in, the installer's window appears and DanyWhere starts again by itself. Check that a setting changed just before is still there and that what was on the clipboard before the last dictation is there again: the installer ends the process without Tauri's exit, so DanyWhere does both itself first.
5. Press the dictation key in the moment the installer's window appears: the overlay says "Restarting for Update" and nothing is recorded.
6. "Only at the next start" in the view while it waits for a dictation, then Quit from the tray: the installer runs and DanyWhere does not start again; the next start is the new build.
7. `--mode cut-off`, `bad-signature` and `missing`: the footer names the reason and the installed build runs on. The MSI: the same with `--bundles msi` and the `.msi`.

## The local model helper (`src-llm-host/`)

DanyWhere's local post-processing model runs in a helper program of its own, `danywhere-llm-host`: a .NET program built on [Sharplight](https://www.nuget.org/packages/Sharplight.Core) that loads one GGUF chat model and answers the app over HTTP on `127.0.0.1`. The release packages for Macs with Apple silicon, Windows and Linux (x64 and ARM64) carry it; Intel Macs have no local model.

**Without the helper** DanyWhere builds and runs as usual: `bun run tauri dev` and `bun run tauri build` don't build it, and the local model then shows "not in this build" in the settings. A provider's API or a server of your own (such as Ollama) still post-processes.

**What it needs:**

- the .NET SDK in the version of `src-llm-host/global.json`, exactly (`rollForward` is off); `src-llm-host/build.sh` looks for `dotnet` on `PATH`, then in `DOTNET_ROOT`, then in `~/.dotnet`
- the Sharplight packages, pinned to one version in `src-llm-host/DanyWhere.LlmHost.csproj` and restored from nuget.org only (`src-llm-host/nuget.config`)
- for Native AOT on Linux: `clang` and the zlib headers (`sudo apt install clang zlib1g-dev`)

**Building it:**

```bash
src-llm-host/build.sh --rid <rid> --out <dir> [--publish jit|aot] [--sign <identity> [--hardened] [--identifier <id>]]
```

- `--rid` is `osx-arm64`, `win-x64`, `win-arm64`, `linux-x64` or `linux-arm64`.
- Native AOT (`aot`) is the default (`DanyWhereHostPublish` in `src-llm-host/DanyWhere.LlmHost.csproj`); it compiles only for the system it runs on, so each platform builds its own helper. `jit` publishes a self-contained ReadyToRun build instead.
- `--sign` (macOS) signs every Mach-O file of the helper, since Tauri doesn't sign what `bundle.macOS.files` adds; `--hardened` adds the hardened runtime and a timestamp for notarization.

**How the app finds it**, first match wins (`src-tauri/src/local_llm/engine.rs`, `sharplight_locations`):

1. the executable named by the environment variable `DANYWHERE_LLM_HOST`, handy for a development build: `DANYWHERE_LLM_HOST=/path/to/helper/danywhere-llm-host bun run tauri dev`
2. `<resources>/danywhere-llm-host/` inside the installed app
3. `engines/danywhere-llm-host/<version>/` in the app's data folder, kept for a helper downloaded later (no release downloads one yet)

**How a package gets it:**

- Windows and Linux: build it into `src-tauri/llm-host/` (`src-llm-host/build.sh --rid linux-x64 --out src-tauri/llm-host`) before `bun run tauri build`; `src-tauri/tauri.windows.conf.json` and `src-tauri/tauri.linux.conf.json` bundle that folder as `<resources>/danywhere-llm-host/`. `src-tauri/build.rs` creates the folder empty when nothing was built into it.
- macOS: build it into a folder of its own, sign it (`--sign -` signs ad hoc, as a local build is), and add it to the build with a configuration of one line, as `Contents/Resources/danywhere-llm-host/` (not `Contents/Helpers/`, where codesign takes a JIT build's .NET assemblies for unsigned nested code):

  ```bash
  echo '{"bundle":{"macOS":{"files":{"Resources/danywhere-llm-host":"/abs/path/to/helper"}}}}' > /tmp/llm-host.conf.json
  bun run tauri build --config /tmp/llm-host.conf.json
  ```

- The CI does both in `.github/workflows/build.yml` (steps "Determine the danywhere-llm-host build", "Build danywhere-llm-host (Windows, Linux)" and "Build and sign danywhere-llm-host (macOS)"), with the SDK from `src-llm-host/global.json` through GitHub's setup-dotnet action.

**The contract run of the local model's helper** (`src-tauri/src/local_llm/tests/contract_run.rs`, run on macOS, Windows and Linux by `.github/workflows/llm-host-contract.yml`) takes the built helper through every step the app takes with it, with a model of 88 MiB, and reads every answer with the app's own code. At home: `scripts/ci/llm-host-contract-fetch.sh <dir>` fetches and checks the model and prints its path; then `DANYWHERE_LLM_HOST=<helper> DANYWHERE_CONTRACT_GGUF=<that path> cargo test -p danywhere --lib local_llm::tests::contract_run::the_helper_keeps_its_contract -- --ignored --exact --nocapture` in `src-tauri/`.

## The speech helper (`src-live-host/`)

All speech recognition on this computer runs in a helper program, `danywhere-live-host`: a .NET Native AOT program built on Sharplight that holds one speech model, read from its GGUF file. It is apart from `danywhere-llm-host`: a dictation must not wait behind a post-processing request, and it needs a newer Sharplight than that helper is pinned to. The app runs it in up to three processes.

The first holds the dictation's own speech model and transcribes its recordings, with every model DanyWhere offers and with model files of one's own of the same families. What it fails is tried again in a fresh process and then on the CPU; after that the dictation fails with a notice, and its recording waits in History. On an Intel Mac or an x86_64 processor without AVX2 the helper doesn't run, and such a computer dictates on a server only.

The second shows words while the recording runs: with the setting "Live Preview with Any Speech Model" (`live_preview_beside_model`, per profile), the Live overlay shows them whatever speech model writes the text that is inserted. It holds one streaming speech model, Nemotron Streaming 3.5 from the GGUF file the Models page downloads.

The app sends it binary frames on standard input (load a model, begin a stream, audio, drop the stream; for a whole recording `R`: a JSON header with the run's number and the language, then the samples) and reads one JSON object per line from its standard output (confirmed and tentative text; `transcript` with a whole recording's text). A load with `"live": false` leaves out the warm-up of the live path, for a model that only transcribes whole recordings. A third process of it holds the spoken-language identifier for Auto (SpeechBrain's VoxLingua107 ECAPA-TDNN, a folder of four files that Sharplight's PyTorch checkpoint importer reads, hence the package `Sharplight.Import.PyTorch` in the lock file) and answers `I` with every language and its probability (`language`). The head of `src-live-host/Program.cs` documents the protocol. The helper ends when its standard input closes, so it never outlives the app.

**Without the helper** DanyWhere builds and starts, but this computer recognizes no speech: a dictation needs a server, and without one it fails with a notice and its recording waits in History. `bun run tauri dev` and `bun run tauri build` don't build the helper.

**The packages for Macs with Apple silicon, Windows and Linux carry it; Intel Macs get none**, as with the other helper. `.github/workflows/build.yml` builds the helper on each of those runners (steps "Determine the danywhere-live-host build", "Fetch the Sharplight packages for danywhere-live-host", then "Build danywhere-live-host (Windows, Linux)" or "Build and sign danywhere-live-host (macOS)"):

- `scripts/ci/sharplight-feed.sh prebuilt <feed dir>` fills a NuGet feed with Sharplight's own prerelease packages of the commit `src-live-host/sharplight.lock` pins, and compares the archive and each package with the checksums there. GitHub hands out that archive only to a signed-in caller, so the script needs `GH_TOKEN`; a workflow run's own token is enough, no secret of the repository. `scripts/ci/sharplight-feed.sh check <feed dir>` downloads nothing: it says whether a folder already holds those packages with those checksums.
- `scripts/ci/build-live-host.sh <rid> <feed dir> <version> <out dir>` builds the helper against that feed, without debug symbols, and starts it once with `--info`.
- Windows and Linux: the folder is `src-tauri/live-host/`, which `src-tauri/tauri.windows.conf.json` and `src-tauri/tauri.linux.conf.json` bundle as `<resources>/danywhere-live-host/`. `src-tauri/build.rs` creates it empty, so that the app also builds without the helper.
- macOS: the folder is one of its own outside the checkout, and the build adds it as `Contents/Resources/danywhere-live-host/` with a configuration of one line, as for the other helper (`{"bundle":{"macOS":{"files":{"Resources/danywhere-live-host":"/abs/path/to/helper"}}}}`, passed with its own `--config`; Tauri merges the two). Tauri doesn't sign what `bundle.macOS.files` adds, so the script signs every Mach-O file of the folder before it starts the helper: the libraries first and the executable last, with the identity in `SIGN_IDENTITY` (`-` signs ad hoc, as a build without a certificate does), the identifier in `SIGN_IDENTIFIER` (`<app id>.live-host`) and, with `SIGN_HARDENED=1`, the hardened runtime and a timestamp for notarization. It needs no entitlements.
- The package checks start the helper from each package with `--info` and compare the Sharplight build it names with the commit in the lock file: `scripts/ci/live-host-info-smoke.sh` on Linux, PowerShell in the workflow on Windows, and on macOS `scripts/ci/macos-helper-audit.sh`, which also checks where both helpers lie in the app, the signature of each of their Mach-O files and the app's own signature around them.

With `bun run tauri dev` on any system, the app recognizes speech only where you build the helper yourself and point the app at it, as below.

**The app's side:**

- `src-tauri/crates/danywhere-core/src/speech_engine.rs` - the port `SpeechEngine`: a speech engine in a process of its own (load a model, begin a stream, feed it, let the model go)
- `src-tauri/crates/danywhere-core/src/live_preview.rs` - the preview's rules: which dictation gets its words from the helper (`preview_source`; the languages in `PREVIEW_LANGUAGES`, the model in `PREVIEW_MODEL_ID`) and why one doesn't (`PreviewUnavailable`, which the switch's row says)
- `src-tauri/crates/danywhere-transcription/src/speech_host.rs` - the process adapter: starts the helper and speaks its protocol; `src-tauri/crates/danywhere-transcription/src/transcription/preview.rs` feeds it the recording
- `src-tauri/src/app_managers.rs` - the wiring: finds the helper once for both uses (`live_host_locations`, `speech_helper`) and says what this computer and this build have (`AppPreviewHost`, `AppRecognitionHost`)
- for whole recordings: `src-tauri/crates/danywhere-core/src/recognition.rs` (the port `RunEngine`, why the helper can't run a model here: `Unavailable`), `src-tauri/crates/danywhere-transcription/src/speech_host/whole.rs` (the process as that port) and `src-tauri/crates/danywhere-transcription/src/transcription/recognition.rs` (the helper or a server holds the model; what the helper fails is tried another way)
- `src-tauri/crates/danywhere-transcription/src/speech_prepare.rs` - the preparation in the background: one helper run per model, noted in a marker under `danywhere-prepared` in the helper's Sharplight folder

**What it needs:**

- the .NET SDK in the version of `src-live-host/global.json`, exactly (`rollForward` is off)
- the Sharplight packages in the version `src-live-host/sharplight.lock` names (`version`). `src-live-host/DanyWhere.LiveHost.csproj` has no default, so the build fails until you name one with `-p:SharplightVersion=<version>`. The lock file names the Sharplight commit, where Sharplight's own prerelease packages of that commit come from, and the SHA-256 of each of them: put those `.nupkg` files into a NuGet feed of your own, such as a folder, after comparing each with its checksum (`scripts/ci/sharplight-feed.sh prebuilt <folder>` does both). The version pinned now is on nuget.org, which the lock file's line `nuget` names, and its download needs no sign-in; a lock file without that line takes the packages from an artifact of Sharplight's workflow run instead, which needs `GH_TOKEN` set to a GitHub token. Packages you pack from that commit yourself get the version `packed-version` instead, so nothing takes them for Sharplight's.
- for Native AOT, what the other helper's build needs too (on Linux `clang` and the zlib headers)
- a NuGet configuration outside the repository that adds this feed beside nuget.org and takes only the Sharplight packages from it:

  ```xml
  <?xml version="1.0" encoding="utf-8"?>
  <configuration>
    <packageSources>
      <clear />
      <add key="nuget.org" value="https://api.nuget.org/v3/index.json" />
      <add key="sharplight" value="/path/to/your/feed" />
    </packageSources>
    <packageSourceMapping>
      <packageSource key="sharplight">
        <package pattern="Sharplight" />
        <package pattern="Sharplight.*" />
      </packageSource>
      <packageSource key="nuget.org">
        <package pattern="*" />
      </packageSource>
    </packageSourceMapping>
  </configuration>
  ```

**Building it by hand** (Native AOT compiles only for the system it runs on, here a Mac with Apple silicon; the CI's `scripts/ci/build-live-host.sh` runs the same two commands, with a NuGet configuration it writes itself and its intermediate files inside the checkout):

```bash
cd src-live-host   # so that the SDK of its global.json is used
dotnet restore DanyWhere.LiveHost.csproj --configfile /path/to/nuget.config -r osx-arm64 \
  -p:SharplightVersion=<version> -p:ArtifactsPath=/path/to/artifacts
dotnet publish DanyWhere.LiveHost.csproj -c Release -r osx-arm64 --no-restore -o /path/to/helper \
  -p:SharplightVersion=<version> -p:ArtifactsPath=/path/to/artifacts
/path/to/helper/danywhere-live-host --info
```

- `-p:ArtifactsPath` keeps the build's intermediate files out of the checkout.
- `--info` prints the Sharplight build and each provider's devices as one JSON line, without a model: a quick check that the helper runs here.
- `danywhere-live-host --prepare --model <gguf>` loads the model, warms it up and exits; `--no-live` leaves out the live path, for a model that only transcribes whole recordings. The first start with a new Sharplight or a new system compiles for a while, so the app runs this in the background ahead of any dictation, never during a recording (`src-tauri/crates/danywhere-transcription/src/speech_prepare.rs`); until it is done, the preview shows no words and the first dictation with a model takes longer.

**How the app finds it**, first match wins (`src-tauri/src/app_managers.rs`, `live_host_locations`):

1. the executable named by the environment variable `DANYWHERE_LIVE_HOST`, the way to try a helper you built: `DANYWHERE_LIVE_HOST=/path/to/helper/danywhere-live-host bun run tauri dev`
2. `<resources>/danywhere-live-host/` inside the installed app, a folder of its own beside the other helper's: the two carry different Sharplight versions

The log's line "Live preview: its helper is …" names the one it found. Then set the overlay to Live, download Nemotron Streaming 3.5 with the button in the setting's row under Advanced (the Models page downloads it too, but then switches to it), switch the setting on and dictate in German or English: for now the app asks the helper for these two languages only (`PREVIEW_LANGUAGES`). The app starts the helper with the first such dictation and gives it a Sharplight folder of its own, `sharplight-speech` in the app's data folder (`SHARPLIGHT_HOME`).

To try the recognition of whole recordings without a window, `--transcribe-file <wav> --json` runs a file through the helper; its `bound_backend` tells what the model ran on.

## Linux Install (from source)

The raw binary (`src-tauri/target/release/danywhere`) cannot run standalone — it needs Tauri resource files (tray icons, sounds) and the helpers at the expected path.

**Install from the deb bundle** (works on any Linux distro):

```bash
cd /tmp
ar x /path/to/DanyWhere/src-tauri/target/release/bundle/deb/DanyWhere_*_amd64.deb data.tar.gz
tar xzf data.tar.gz
sudo cp usr/bin/danywhere /usr/bin/
sudo cp -a usr/lib/. /usr/lib/
sudo cp -r usr/share/icons/hicolor/* /usr/share/icons/hicolor/
sudo cp usr/share/applications/DanyWhere.desktop /usr/share/applications/
```

The app's resources and its helpers live in the app-private `/usr/lib/DanyWhere/`.

After subsequent rebuilds, copy the binary:

```bash
sudo cp src-tauri/target/release/danywhere /usr/bin/
```

Resources and helpers only need re-copying if they change.

## Troubleshooting

### macOS Accessibility remains enabled after a local rebuild

Local builds use the ad-hoc `signingIdentity: "-"`. A rebuild can have a new macOS code
identity while the old **System Settings > Privacy & Security > Accessibility** entry
remains visibly enabled, while DanyWhere still waits for the permission.

After installing the final bundle at `/Applications/DanyWhere.app`, quit DanyWhere, clear only its
stale Accessibility record, then reopen it:

```bash
osascript -e 'tell application id "com.yaccob.danywhere" to quit' || true
tccutil reset Accessibility com.yaccob.danywhere
open /Applications/DanyWhere.app
```

Grant Accessibility again when prompted. This does not reset Microphone or other TCC
services, and official releases normally do not need it.

For optional diagnosis, compare the designated requirements of the previous and rebuilt
bundles:

```bash
codesign -dr - /path/to/previous/DanyWhere.app 2>&1
codesign -dr - /Applications/DanyWhere.app 2>&1
```

An ad-hoc requirement contains a `cdhash`; a changed requirement confirms the rebuild is
not covered by the old grant. The reset procedure does not require this check.

Handy's [issue #1618](https://github.com/cjpais/Handy/issues/1618), from before DanyWhere went
its own way, has the background of this onboarding and stale-permission problem.

### AppImage build fails on Arch / rolling-release distros

`linuxdeploy` bundles its own `strip` binary which is too old to process system libraries built with newer toolchains on rolling-release distros (Arch, CachyOS, Manjaro, EndeavourOS).

The error from Tauri:

```
Bundling DanyWhere_*_amd64.AppImage
failed to bundle project `failed to run linuxdeploy`
```

Tauri swallows the real linuxdeploy error. To see it, run linuxdeploy manually:

```bash
cd src-tauri/target/release/bundle/appimage
~/.cache/tauri/linuxdeploy-x86_64.AppImage --appimage-extract-and-run \
  --appdir DanyWhere.AppDir --plugin gtk --output appimage
```

**Workaround:** The binary, deb, and rpm bundles all build fine — only the AppImage step fails. To skip it:

```bash
bun run tauri build -- --bundles deb
```

Then install using the deb extraction method above.
