# Build Instructions

This guide covers how to set up the development environment and build DanyWhere from source across different platforms.

## Prerequisites

### All Platforms

- [Rust](https://rustup.rs/) (latest stable)
- [Bun](https://bun.sh/) package manager
- [Tauri Prerequisites](https://tauri.app/start/prerequisites/)
- Optional, only for the local post-processing model: the [.NET SDK](https://dotnet.microsoft.com/download) in the exact version `src-llm-host/global.json` names (see [The local model helper](#the-local-model-helper-src-llm-host))
- Optional, only for the live preview beside any speech model: the same .NET SDK (`src-live-host/global.json`) and the Sharplight packages that `src-live-host/sharplight.lock` pins (see [The live preview's helper](#the-live-previews-helper-src-live-host))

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

- [Vulkan SDK](https://vulkan.lunarg.com/sdk/home) from LunarG — required to
  build the Vulkan GPU backend (`vulkan-shaders-gen` needs the SDK's headers
  and `glslc`):

  ```powershell
  winget install KhronosGroup.VulkanSDK
  ```

  Open a new terminal afterward so `VULKAN_SDK` is set.

> [!NOTE]
> Windows' 260-character path limit used to break the native Vulkan build in
> most checkouts. Since `transcribe-cpp` 0.1.3 the build works around it
> automatically (it compiles through a short NTFS junction — no admin rights
> or setup needed), so a normal checkout just builds. If you still hit
> path-limit errors, see
> [Windows build fails with path-limit errors](#windows-build-fails-with-path-limit-errors-msb3491--ftk1011--msb6003)
> in Troubleshooting.

#### Linux

- Build essentials
- ALSA development libraries
- Install with:

  ```bash
  # Ubuntu/Debian
  sudo apt update
  sudo apt install build-essential clang libclang-dev libevdev-dev libasound2-dev pkg-config libssl-dev libvulkan-dev vulkan-tools glslc spirv-headers glslang-tools libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libgtk-layer-shell0 libgtk-layer-shell-dev patchelf cmake libopenblas-dev

  # Fedora/RHEL
  sudo dnf groupinstall "Development Tools"
  sudo dnf install alsa-lib-devel pkgconf openssl-devel vulkan-devel glslc \
    clang clang-devel libevdev-devel \
    spirv-headers-devel spirv-tools-devel glslang \
    gtk3-devel webkit2gtk4.1-devel libappindicator-gtk3-devel librsvg2-devel \
    gtk-layer-shell gtk-layer-shell-devel \
    cmake openblas-devel

  # Arch Linux
  sudo pacman -S base-devel clang libevdev shaderc spirv-headers glslang alsa-lib pkgconf openssl vulkan-devel \
    gtk3 webkit2gtk-4.1 libappindicator-gtk3 librsvg gtk-layer-shell \
    cmake blas-openblas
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
```

`src-tauri/` is a Cargo workspace: the app crate plus the crates under `src-tauri/crates/` (see [AGENTS.md](AGENTS.md#backend-layers-crates)). `--workspace` tests all of them; [CONTRIBUTING.md](CONTRIBUTING.md#pull-requests) lists the other checks to run before a pull request.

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

## The live preview's helper (`src-live-host/`)

With the setting "Live Preview with Any Speech Model" (`live_preview_beside_model`, per profile, off out of the box), the Live overlay shows a dictation's words while the recording runs, whatever speech model writes the text that is inserted. The words come from a second helper program, `danywhere-live-host`: a .NET Native AOT program built on Sharplight that holds one streaming speech model, Nemotron Streaming 3.5 from the GGUF file the Models page downloads. It is a process of its own, apart from `danywhere-llm-host`: the preview must not wait behind a post-processing request, and it needs a newer Sharplight than that helper is pinned to.

The same program has a second use: with the application's settings `recognition_through_sharplight` ("Transcribe with Sharplight" on the Debug page) and `whisper_through_sharplight` ("Whisper with Sharplight"), a second process of it holds the dictation's own speech model and transcribes its recordings instead of transcribe.cpp: for the models and computers the table `SHARPLIGHT_RECOGNIZES` names, and for Whisper large-v3-turbo and Whisper small. The first is on out of the box where this has run: on Macs with Apple silicon and on Windows and Linux, on x64 and ARM64; switching it off is the way back for as long as transcribe.cpp is in the package. Whisper's is off out of the box everywhere: through Sharplight, Whisper Large v3 Turbo left out part of a long recording. Whatever the helper can't do, transcribe.cpp does as before, with one line in the log.

The app sends it binary frames on standard input (load a model, begin a stream, audio, drop the stream; for a whole recording `R`: a JSON header with the run's number and the language, then the samples) and reads one JSON object per line from its standard output (confirmed and tentative text; `transcript` with a whole recording's text). A load with `"live": false` leaves out the warm-up of the live path, for a model that only transcribes whole recordings. A third process of it holds the spoken-language identifier for Auto (SpeechBrain's VoxLingua107 ECAPA-TDNN, a folder of four files that Sharplight's PyTorch checkpoint importer reads, hence the package `Sharplight.Import.PyTorch` in the lock file) and answers `I` with every language and its probability (`language`). The head of `src-live-host/Program.cs` documents the protocol. The helper ends when its standard input closes, so it never outlives the app.

**Without the helper** DanyWhere builds and runs as usual: `bun run tauri dev` and `bun run tauri build` don't build it. The switch's row then says "Not possible on this computer.", and only a speech model that streams itself shows words while you talk.

**The packages for Macs with Apple silicon, Windows and Linux carry it; Intel Macs get none**, as with the other helper. `.github/workflows/build.yml` builds the helper on each of those runners (steps "Determine the danywhere-live-host build", "Fetch the Sharplight packages for danywhere-live-host", then "Build danywhere-live-host (Windows, Linux)" or "Build and sign danywhere-live-host (macOS)"):

- `scripts/ci/sharplight-feed.sh prebuilt <feed dir>` fills a NuGet feed with Sharplight's own prerelease packages of the commit `src-live-host/sharplight.lock` pins, and compares the archive and each package with the checksums there. GitHub hands out that archive only to a signed-in caller, so the script needs `GH_TOKEN`; a workflow run's own token is enough, no secret of the repository. `scripts/ci/sharplight-feed.sh check <feed dir>` downloads nothing: it says whether a folder already holds those packages with those checksums.
- `scripts/ci/build-live-host.sh <rid> <feed dir> <version> <out dir>` builds the helper against that feed, without debug symbols, and starts it once with `--info`.
- Windows and Linux: the folder is `src-tauri/live-host/`, which `src-tauri/tauri.windows.conf.json` and `src-tauri/tauri.linux.conf.json` bundle as `<resources>/danywhere-live-host/`. `src-tauri/build.rs` creates it empty, so a build without the helper works as before.
- macOS: the folder is one of its own outside the checkout, and the build adds it as `Contents/Resources/danywhere-live-host/` with a configuration of one line, as for the other helper (`{"bundle":{"macOS":{"files":{"Resources/danywhere-live-host":"/abs/path/to/helper"}}}}`, passed with its own `--config`; Tauri merges the two). Tauri doesn't sign what `bundle.macOS.files` adds, so the script signs every Mach-O file of the folder before it starts the helper: the libraries first and the executable last, with the identity in `SIGN_IDENTITY` (`-` signs ad hoc, as a build without a certificate does), the identifier in `SIGN_IDENTIFIER` (`<app id>.live-host`) and, with `SIGN_HARDENED=1`, the hardened runtime and a timestamp for notarization. It needs no entitlements.
- The package checks start the helper from each package with `--info` and compare the Sharplight build it names with the commit in the lock file: `scripts/ci/live-host-info-smoke.sh` on Linux, PowerShell in the workflow on Windows, and on macOS `scripts/ci/macos-helper-audit.sh`, which also checks where both helpers lie in the app, the signature of each of their Mach-O files and the app's own signature around them.

With `bun run tauri dev` on any system, the preview runs only where you build the helper yourself and point the app at it, as below.

**The app's side:**

- `src-tauri/crates/danywhere-core/src/speech_engine.rs` - the port `SpeechEngine`: a speech engine in a process of its own (load a model, begin a stream, feed it, let the model go)
- `src-tauri/crates/danywhere-core/src/live_preview.rs` - the preview's rules: which dictation gets its words from the helper (`preview_source`; the languages in `PREVIEW_LANGUAGES`, the model in `PREVIEW_MODEL_ID`) and why one doesn't (`PreviewUnavailable`, which the switch's row says)
- `src-tauri/crates/danywhere-transcription/src/speech_host.rs` - the process adapter: starts the helper and speaks its protocol; `src-tauri/crates/danywhere-transcription/src/transcription/preview.rs` feeds it the recording
- `src-tauri/src/app_managers.rs` - the wiring: finds the helper once for both uses (`live_host_locations`, `speech_helper`) and says what this computer and this build have (`AppPreviewHost`, `AppRecognitionHost`)
- for whole recordings: `src-tauri/crates/danywhere-core/src/recognition.rs` (the table, the port `RunEngine`, why Sharplight doesn't take a model: `Unavailable`), `src-tauri/crates/danywhere-transcription/src/speech_host/whole.rs` (the process as that port) and `src-tauri/crates/danywhere-transcription/src/transcription/recognition.rs` (one engine holds the model; what the helper fails is tried another way, the worker last)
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
- `danywhere-live-host --prepare --model <gguf>` loads the model, warms it up and exits; `--no-live` leaves out the live path, for a model that only transcribes whole recordings. The first start with a new Sharplight or a new system compiles for a while, so the app runs this in the background ahead of any dictation, once a setting wants the model and never during a recording (`src-tauri/crates/danywhere-transcription/src/speech_prepare.rs`); until it is done, the preview shows no words and transcribe.cpp transcribes.

**How the app finds it**, first match wins (`src-tauri/src/app_managers.rs`, `live_host_locations`):

1. the executable named by the environment variable `DANYWHERE_LIVE_HOST`, the way to try a helper you built: `DANYWHERE_LIVE_HOST=/path/to/helper/danywhere-live-host bun run tauri dev`
2. `<resources>/danywhere-live-host/` inside the installed app, a folder of its own beside the other helper's: the two carry different Sharplight versions

The log's line "Live preview: its helper is …" names the one it found. Then set the overlay to Live, download Nemotron Streaming 3.5 with the button in the setting's row under Advanced (the Models page downloads it too, but then switches to it), switch the setting on and dictate in German or English: for now the app asks the helper for these two languages only (`PREVIEW_LANGUAGES`). The app starts the helper with the first such dictation and gives it a Sharplight folder of its own, `sharplight-speech` in the app's data folder (`SHARPLIGHT_HOME`).

To try the recognition of whole recordings, switch "Transcribe with Sharplight" on (Debug page) with a model of the table chosen; the row says which engine has the model or why Sharplight doesn't take it. Without a window, `--transcribe-file <wav> --engine sharplight --json` runs a file through the helper whatever the setting and the table say, and its `engine` tells who held the model in the end.

## The speech worker in Rust (`src-speech-worker/`)

A trial. `danywhere-speech-worker` is a third program beside the two helpers: it holds a speech model in a process of its own, like `danywhere-live-host`, but it is written in Rust and reaches Sharplight through its C API (Sharplight's Rust bindings, which load Sharplight's native library at run time) instead of through its .NET packages. It speaks the helper's protocol and takes the helper's command line (`--info`, `--prepare --model <gguf> [--no-live]`, `--update-ms`), so whatever starts the helper can start the worker in its place, for the live preview and for whole recordings.

**The switch:** the application's setting `speech_worker_in_rust` ("Rust Worker for Speech Models" on the Debug page, off out of the box). With it on, in a build that has a worker, the app starts the worker wherever it would start `danywhere-live-host`; the setting is read once when the app starts, so a change applies from the next start, and the row says which program holds the models now. With it off the app does exactly what it did before there was a worker.

**No package holds the worker**, and no workflow builds it: `bun run tauri dev`, `bun run tauri build` and the CI leave `src-speech-worker/` alone. The setting's row then says "This build of DanyWhere has no Rust worker." and the switch stays off. So far the library and the worker were built and run on a Mac with Apple silicon only.

**A crate of its own.** `src-speech-worker/` is outside the Cargo workspace of `src-tauri/`, with its own `Cargo.lock`: the app's lock file, its license notices and `cargo test --workspace` don't know it. Its tests need neither the library nor a model:

```bash
(cd src-speech-worker && cargo test)
```

**Where Sharplight comes from** is said in one place, `src-speech-worker/sharplight.lock`: the repository, one commit for the bindings and the library (they are a pair), the ABI the worker asks for, and the way the library gets here. Today that is `library build`, a build from the commit's source; `library download` takes Sharplight's own package of the commit and its checksums, once there is one. Cargo wants the commit a second time, as the `rev` of the bindings in `src-speech-worker/Cargo.toml`; `src-speech-worker/build.rs` refuses to build when the two differ.

**What it needs:**

- Rust, and the network once: Cargo fetches the bindings from Sharplight's repository
- for the library: git, the .NET SDK Sharplight builds with and a C toolchain, since `scripts/ci/sharplight-native.sh` runs Sharplight's own two steps on the commit, as Sharplight's workflow for its C API does: its publish script (Native AOT) and its package script
- on Linux also `AOT_SYSROOT`, the folder of Sharplight's glibc 2.27 sysroot; the script refuses a Linux build without it. No Linux or Windows build of the library has run here yet.

**Building it by hand** (here on a Mac with Apple silicon):

```bash
scripts/ci/sharplight-native.sh /path/to/native      # its last line is the library's folder, /path/to/native/osx-arm64/lib
(cd src-speech-worker && cargo build --release)      # src-speech-worker/target/release/danywhere-speech-worker
src-speech-worker/target/release/danywhere-speech-worker --library /path/to/native/osx-arm64/lib --info
```

- `scripts/ci/sharplight-native.sh <out dir> [--runtime <rid>] [--repository <url or local repository>] [--work <dir>]` reads the lock file and lays the library out as `<out dir>/<rid>/` in the form of Sharplight's package (the folders lib and include, the licenses), with two files of its own beside them: `SHA256SUMS` for every file of the lib folder, and `SOURCE`, which names the repository, the commit and the way.
- `--info` prints the Sharplight build and each provider's devices as one JSON line, without a model.
- The worker looks for the library where `--library <file or folder>` says, else in the environment variable `SHARPLIGHT_LIBRARY`, beside itself and on the system's search path. The app starts it without arguments, so behind the app it is `SHARPLIGHT_LIBRARY` or the worker's own folder.
- The worker refuses a library that isn't from the commit it was built for. A library Sharplight builds names its commit in its version. One built here from a bare commit can't (Sharplight's versioning counts its git history), so the worker reads the file `SOURCE` in the library's folder or the one above. That file says where the library came from; it proves nothing about a library someone else put beside it. The bindings check the ABI and every function as they load the library, whatever the file says.

**How the app finds it**, first match wins (`src-tauri/src/app_managers.rs`, `speech_worker_locations`):

1. the executable named by the environment variable `DANYWHERE_SPEECH_WORKER`, the only way today: `DANYWHERE_SPEECH_WORKER=/path/to/danywhere-speech-worker SHARPLIGHT_LIBRARY=/path/to/native/osx-arm64/lib bun run tauri dev`
2. `<resources>/danywhere-speech-worker/` inside the installed app, where no package puts one yet

With the setting on, the log's line "Live preview: the speech worker in Rust holds the speech models: …" names the worker; with the setting on and no worker found, a line says that it was asked for and isn't used, and the helper works as before. The worker gets a Sharplight folder of its own, `sharplight-speech-worker` in the app's data folder (`SHARPLIGHT_HOME`), apart from the helper's `sharplight-speech`: the two carry different Sharplight states.

**The app's side:**

- `src-tauri/crates/danywhere-core/src/speech_program.rs` - the rule, from values to values: which of the two programs holds the speech models (`choose`) and what the setting's row says (`row`)
- `src-tauri/src/app_managers.rs` - finds both programs and asks the rule, once, for the windowed app and for a run without a window alike (`speech_worker_locations`, `speech_helper`)
- `src-tauri/src/commands/transcription_settings.rs` - the commands of the setting and its row; `src/components/settings/SpeechWorkerInRust.tsx` - the row
- `src-tauri/crates/danywhere-transcription/src/speech_host.rs` and everything above it are the same for both programs

**What a package would still need:** a build of the library and the worker on each system in `.github/workflows/build.yml`, the signature of every Mach-O file on macOS, the worker's Rust dependencies and Sharplight's library in the license notices, and a check that starts the worker from the package.

## Linux Install (from source)

The raw binary (`src-tauri/target/release/danywhere`) cannot run standalone — it needs Tauri resource files (tray icons, sounds, VAD model) to be co-located at the expected path.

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

The runtime libraries live in the app-private `/usr/lib/DanyWhere/` (on the binary's rpath), so no `ldconfig` step is needed.

After subsequent rebuilds, copy the binary and any refreshed runtime libraries:

```bash
sudo cp src-tauri/target/release/danywhere /usr/bin/
sudo mkdir -p /usr/lib/DanyWhere
sudo cp -a src-tauri/transcribe-libs/. /usr/lib/DanyWhere/
```

Resources only need re-copying if they change (new icons, sounds, models, etc.).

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

### Windows build fails with path-limit errors (`MSB3491` / `FTK1011` / `MSB6003`)

On Windows the native build can fail partway through `transcribe-cpp-sys` with
any of these (all the same root cause):

```
error MSB3491: Could not write lines to file "...VCTargetsPath.tlog\VCTargetsPath.lastbuildstate".
Path: ... exceeds the OS max path limit. The fully qualified file name must be less than 260 characters.
```

```
FileTracker : error FTK1011: could not create the new file tracking log file:
...\vulkan-shaders-gen-build\...\cmTC_xxxxx.tlog\link.write.1.tlog.
The system cannot find the path specified.
```

```
error MSB6003: The specified task executable "CL.exe" could not be run.
System.IO.DirectoryNotFoundException: Could not find a part of the path ...
```

This is **not** a code or toolchain problem — it's Windows' legacy 260-character
path limit (`MAX_PATH`), overflowed by the Vulkan shader generator's nested
CMake build tree on top of Cargo's already-deep
`target\release\build\<crate>-<hash>\out\build\...` directory.

Since `transcribe-cpp` 0.1.3 this is mitigated automatically: the native build
compiles through a short NTFS junction under `%LOCALAPPDATA%\tcs` (created
without admin rights), so a normal checkout builds with no setup. Enabling
Windows long paths does **not** reliably help here — MSBuild's native
`FileTracker` (`tracker.exe`) ignores the long-paths flag — which is why the
junction, not the registry flag, is the fix.

If you still see the errors above, junction creation was likely blocked
(filesystem or corporate policy) — the failing build's log then contains a
`transcribe-cpp-sys: could not create short build junction ...` warning — or
your checkout is deep enough to overflow even the shortened layout. Work
around either case with a short Cargo target directory:

```powershell
# Per-shell:
$env:CARGO_TARGET_DIR = "C:\h"

# Or persist it for all future terminals (note: redirects ALL your
# Rust projects' build output, not just DanyWhere's):
[Environment]::SetEnvironmentVariable('CARGO_TARGET_DIR', 'C:\h', 'User')
```

Artifacts then land in `C:\h\release\...` instead of the repo's
`src-tauri\target\`. Open a **new terminal** if you persisted the variable —
it is only picked up by freshly started processes. Then `bun run tauri dev`
and `bun run tauri build` work normally.
