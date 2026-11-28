# llama-server helper (macOS)

DanyWhere's local post-processing runs [llama.cpp](https://github.com/ggml-org/llama.cpp)'s
`llama-server` (MIT) as a separate process. The macOS app ships it as
`Contents/Helpers/llama-server`. `build.sh` builds it from a pinned llama.cpp
release and signs it.

Why a separate process: transcribe.cpp already links its own copy of ggml, and
two copies of ggml in one program collide. A process of its own also keeps a
crash or a large model away from the app.

## What gets built

- **One static executable.** It links only system libraries and frameworks
  (`/usr/lib`, `/System/Library`); the build fails otherwise. The release
  archives of llama.cpp ship many dylibs and are neither signed nor notarized.
  This single file is signed with the app's identity and notarized with the app.
- **Pinned source:** release v1.1.0, the annotated tag on nightly b12774, commit
  `171527522610996f5f0acf12334e185156ca8f44`. GitHub's archive of that commit is
  checked against a fixed sha256 before anything is built.
- **arm64:** Metal, with the shaders embedded as source
  (`GGML_METAL_EMBED_LIBRARY`); Metal compiles them at run time, so no Xcode is
  needed. **x86_64:** CPU only, cross-compiled on Apple silicon, with an
  AVX2/FMA/F16C baseline (`GGML_NATIVE=OFF`). It exists so that the Intel build of
  the app has the same layout; the app does not offer the local model on Intel.
- **Deployment target:** the app's `minimumSystemVersion` from
  `src-tauri/tauri.conf.json`, raised to 11.0. That is the oldest macOS the
  SDK's libc++ still supports, and the first on Apple silicon. On an Intel Mac
  with 10.15 the app runs but this helper doesn't.
- **Left out:** the web UI (no embedded chat app, and no download of a prebuilt
  one during the build), TLS (`LLAMA_OPENSSL=OFF`, so the server cannot fetch
  models from Hugging Face; DanyWhere downloads the GGUF itself), OpenMP,
  llguidance, tests and every other tool. `LLAMA_CURL` no longer exists in this
  version.

## Usage

```sh
build.sh --arch arm64|x86_64 --out <dir> [--identity "<codesign identity>"] [--hardened] \
         [--app-id <app bundle id>] [--jobs <n>]
```

The script writes `<dir>/llama-server` and prints its path as the last line on
stdout. `--identity` defaults to `-` (ad hoc). `--hardened` adds the hardened
runtime and a secure timestamp, as notarization needs. The signing identifier
is `<app id>.llama-server`. Progress goes to stderr as `== phase: <name>` lines.

Who calls it (both skip it for a commit that doesn't have this file):

- `tools/release/release-macos.sh` in the sidecar: the release's architecture,
  signed with the Developer ID and `--hardened`, before the app is built.
  `bundle.macOS.files` then puts it into `Contents/Helpers`, and a check
  afterwards makes sure it kept its own signature.
- `tools/branding/build.sh` in the sidecar: Dev and NoAX test builds, signed with
  their local certificate.

## Cache

`~/Library/Caches/danywhere/llama-server/` (`LLAMA_SERVER_CACHE` overrides it)
holds the tarball, the extracted tree, one cmake build tree and the unsigned
binary per key `<version>-<arch>-<sha256 prefix>-<configuration hash>`. A change
of the cmake options, the compiler or the SDK gives a new key. A repeated run
only signs a fresh copy. Delete the folder to start over.

## Updating llama.cpp

1. Find the release's commit: `gh api repos/ggml-org/llama.cpp/git/ref/tags/vX.Y.Z`,
   then dereference the annotated tag with `gh api repos/ggml-org/llama.cpp/git/tags/<sha>`.
2. Download `https://github.com/ggml-org/llama.cpp/archive/<commit>.tar.gz` and
   take its `shasum -a 256`.
3. Change `llama_version`, `llama_build_number`, `llama_commit` and
   `llama_sha256` at the top of `build.sh` together.
4. Check the cmake options against the new `CMakeLists.txt` files. Options get
   renamed (`LLAMA_CURL` became `LLAMA_OPENSSL`, `LLAMA_BUILD_WEBUI` became
   `LLAMA_BUILD_UI`). A new option that downloads something at build time must be
   switched off.
