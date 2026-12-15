# AGENTS.md

This file provides guidance to AI coding assistants working with code in this repository.

## Development Commands

**Prerequisites:**

- [Rust](https://rustup.rs/) (latest stable)
- [Bun](https://bun.sh/) package manager
- Only for the local post-processing model: the [.NET SDK](https://dotnet.microsoft.com/download) named in `src-llm-host/global.json`, to build the helper `src-llm-host/` (see [BUILD.md](BUILD.md#the-local-model-helper-src-llm-host))
- Only for the live preview beside any speech model: the same .NET SDK (`src-live-host/global.json`) and the Sharplight packages that `src-live-host/sharplight.lock` pins, to build the helper `src-live-host/` (see [BUILD.md](BUILD.md#the-live-previews-helper-src-live-host))
- Only for the trial of the speech worker in Rust: Sharplight's native library, built from its source, and the crate `src-speech-worker/`, which no build of the app compiles (see [BUILD.md](BUILD.md#the-speech-worker-in-rust-src-speech-worker))

**Core Development:**

```bash
# Install dependencies
bun install

# Run in development mode
bun run tauri dev
# If cmake error on macOS:
CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run tauri dev

# Build for production
bun run tauri build

# Frontend only development
bun run dev        # Start Vite dev server
bun run build      # Build frontend (TypeScript + Vite)
bun run preview    # Preview built frontend
```

**Linting and Formatting (run before committing):**

```bash
bun run lint              # ESLint for frontend
bun run lint:fix          # ESLint with auto-fix
bun run format            # Prettier + cargo fmt
bun run format:check      # Check formatting without changes
bun run format:frontend   # Prettier only
bun run format:backend    # cargo fmt only
```

**Tests and checks (run before committing):**

```bash
(cd src-tauri && cargo test --workspace)   # every crate; plain `cargo test --lib` tests only the app crate
bun run check:layers        # no crate reaches past its layer
bun run check:translations  # every locale has every key
bun run check:docs          # every path AGENTS.md, CONTRIBUTING.md and BUILD.md name exists
bun run test:components     # component tests (see Component tests)
```

**Models:** nothing to download for development. The voice activity model (`src-tauri/resources/models/silero-vad-v6.2-F32.gguf`) is checked in and bundled with the other resources. Speech models are not part of the repository: the app downloads the one the user picks (see [Application Flow](#application-flow)).

For detailed platform-specific build setup, see [BUILD.md](BUILD.md).

## Architecture Overview

DanyWhere is a cross-platform desktop speech-to-text application built with Tauri 2.x (Rust backend + React/TypeScript frontend). It began as a fork of [Handy](https://github.com/cjpais/Handy) and is an independent project now; a few internal names still carry Handy's name.

### Backend Layers (crates)

The Rust backend is split into crates by layer. Logic lives in the core and reaches the outside world only through ports (traits); adapters implement the ports for one kind of outside world; the app crate wires everything to Tauri. `bun run check:layers` (`scripts/check-layers.ts`, run by the `test` workflow) fails when a crate reaches past its layer.

| Crate                                                    | Holds                                                                                                                                                                                                                                                                                                                                                                            | May depend on                                                                                |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| app (`src-tauri/`, crate `danywhere`)                    | all Tauri commands (`commands/<domain>.rs`), windows, tray, overlay, shortcut registration, wiring in `src-tauri/src/lib.rs`, the ports' app side (`AppSide`, `app_ports/`), settings file and events through Tauri, autostart, updater, license notices; for now also the keeping of the local models and the sign-ins, until `danywhere-llm` takes them as well                | every crate below                                                                            |
| `danywhere-server` (`src-tauri/crates/danywhere-server`) | the program `danywhere-server`, beside the app and without a window: speech recognition and post-processing for the app over one WebSocket session per dictation (sessions, the engines' places and queues, the post-processing's queue per model and its handing on to a provider, access keys, the configuration file); it keeps no audio, no text and no key                  | core, transcription (and with it audio and storage), `danywhere-llm`; no Tauri               |
| `danywhere-llm` (`src-tauri/crates/danywhere-llm`)       | the flow of one post-processing from its values to its checked text, the providers' HTTP client for a provider whose address, format, key and model are resolved (OpenAI's chat completions, Anthropic's Messages, the model list, the warm-up), which way a request takes, past a proxy or through it, and how the helper `danywhere-llm-host` is started and known to be ready | core                                                                                         |
| `danywhere-platform`                                     | Accessibility, input method, reading the selection, window titles, clipboard, pasting and key presses, Secure Input, primary selection, system languages and memory                                                                                                                                                                                                              | core                                                                                         |
| `danywhere-audio`                                        | `audio_toolkit` (devices, resampling, VAD), the recorder, feedback sounds                                                                                                                                                                                                                                                                                                        | core                                                                                         |
| `danywhere-transcription`                                | models and downloads, the transcription manager and jobs, the engine supervisor, language detection, the live preview's helper process                                                                                                                                                                                                                                           | core, audio, storage                                                                         |
| `danywhere-storage`                                      | History in SQLite, the recording files and the settings file (`settings_disk`: atomic writes, backups, an unreadable file set aside)                                                                                                                                                                                                                                             | core                                                                                         |
| `danywhere-core` (`src-tauri/crates/danywhere-core`)     | the settings model and its migrations, profiles and layers, start, end and instruction shortcuts, prompts, word lists, History versions and search, the dictation flow and start, the coordinator, delivery logic, notices; the ports for everything outside                                                                                                                     | none of the above: no Tauri, no OS bindings, no network, audio, engine or database libraries |

**Rules for new code:**

1. New logic takes no `AppHandle`. It gets values (settings, paths) and ports passed in. An `AppHandle` exists only in commands, wiring and app-side adapters.
2. Settings are written only through `update_settings` (under its lock). New calls of `get_settings`/`write_settings` belong in commands and adapters only.
3. No new global state (`static` with a mutex, or thread-local) for domain data.
4. New events are typed, not `emit("name", json!(…))`.
5. A command holds no logic: get the state, call a core function, map the result.
6. Platform code sits behind a trait, not as a `cfg` block inside logic.
7. A file grown past 2000 lines is split by responsibility the next time it is worked on.

**Ports and `AppSide`:** a port is a trait in the core (`EventSink`, `Surface`, `SettingsAccess`, `SettingsFile`, `NoticeStoreHost`, `Machinery`, …). The app can't implement a core trait for Tauri's `AppHandle` (the orphan rule, E0117), so it implements them on `app_ports::AppSide(AppHandle)` and passes `&AppSide::of(&app)` where a port is expected. `EventSinkExt` and `SurfaceExt` keep `app.send(…)` and similar calls working on an `AppHandle`. Tests use the core's fakes instead of an app.

**Test helpers across crates:** `cfg(test)` doesn't cross crate boundaries, so each crate puts its fakes and test helpers behind a `test-support` feature (`#[cfg(any(test, feature = "test-support"))]`). The app enables it only as a dev-dependency, so release builds don't contain them.

**Where things go:** a new command goes into `commands/<domain>.rs` and is registered in `collect_commands!` in `src-tauri/src/lib.rs`; its logic goes into the core. A new top-level module in the app is wiring or an adapter; if it decides anything, the deciding part belongs in the core.

### Backend Structure

Where to look first in each crate. The doc comment at the top of each crate's lib.rs says what the crate holds and what it may depend on.

#### App (`src-tauri/src/`)

- `main.rs` - the process entry: environment fixes per platform, the transcription worker's own entry, then the CLI and `run`; `lib.rs` - Tauri setup, plugins, the managers in Tauri state, every command registered in `collect_commands!`
- `commands/` - the Tauri commands, one file per domain; `app_ports/` - the app side of the core's ports (`AppSide`); `coordinator_effects.rs` - what the coordinator's decisions do to recordings and windows
- `app_managers.rs` - builds the managers' hosts (their side of the core's ports), the live preview and Sharplight's recognition of whole recordings: `live_host_locations` says where the helper `danywhere-live-host` is looked for (the environment variable `DANYWHERE_LIVE_HOST`, then `<resources>/danywhere-live-host/`), and `speech_worker_locations` says the same for the worker `danywhere-speech-worker` (`DANYWHERE_SPEECH_WORKER`, then `<resources>/danywhere-speech-worker/`); `speech_helper` looks for both once, reads the setting `speech_worker_in_rust` and takes the program the core's rule names (`danywhere_core::speech_program`), for both uses (`SpeechHelper`: the program, its Sharplight folder and its preparation in the background); `live_preview` and `sharplight_recognition` each give it a process of its own
- `shortcut/` - registering the shortcuts through one of two backends behind `backend.rs`, chosen by the setting `keyboard_implementation` (`handy_keys.rs`: the handy-keys library; `tauri_impl.rs`: Tauri's global-shortcut plugin); `overlay.rs`, `tray.rs` - the recording overlay and the tray; `settings_store.rs` - opens the settings file (`danywhere-storage`'s `settings_disk`) and reports what it found
- `chosen_server.rs` - the link to the server of the kind the settings choose (`server_kind`: a DanyWhere server's or a Sharplight server's), which the page Server and the tray's line ask; `PostProcessServer` makes the same choice for a dictation's post-processing, and `sharplight_post_process.rs` is the link to a Sharplight server as the core's `ServerPostProcess`: its chat models, asked through the flow of `danywhere-llm` at `/chat/completions` with the key or the sign-in's token, as a DanyWhere server's own models are, on the link's runtime and over its connections, which its model list keeps open (`SharplightClient::on_link`, `danywhere_llm::client::over_connections`); `server_model_choice.rs` asks the core's rule `danywhere_core::server_model_choice` each time the link to a Sharplight server changes and when the person's languages change, and chooses the model it names, so a tester who finished the onboarding before being let in gets the server's model once the server lets them in, without a window open (the commands `choose_server_model` for the onboarding and `use_server_model` for the page Server's group "Dictate With"); `server_post_process_choice.rs` does the same for the model a Sharplight server post-processes with (`danywhere_core::server_post_process_choice`), so that the onboarding's screen "Improve your texts" finds post-processing set up on the server's way
- `cli.rs`, `headless.rs`, `signal_handle.rs` - the command line, the windowless `--transcribe-file`, `--stream-file`, `--list-devices` and `--list-models`, and remote control (see [CLI Parameters](#cli-parameters))
- `build_info.rs` - the commit the binary was built from, which `src-tauri/build.rs` takes from git (or from `DANYWHERE_BUILD_COMMIT` in a build without `.git`); `--version` and the log's first line name it, and the CI's package checks compare it with the commit they built
- `dictation_place.rs` - asks the core's rule where a dictation with the selected model is transcribed now (`src-tauri/crates/danywhere-core/src/dictation_place.rs`) with the settings, the link `chosen_server` names and whether the model's files are here; the tray's line shows it, and each of the tray's looks tells the main window's footer with the event `DictationPlaceChanged` when it changed (the footer asks `get_dictation_place` when it opens)
- `llm_client.rs` - the providers' HTTP client as the app asks it, under the names its callers know: the local model's helper goes into the provider's place and ChatGPT's plan is asked with the sign-in's session, anything else is the client of `danywhere-llm`; `http_route.rs` - hands that crate the hosts the system's proxy settings exempt, and holds the test of what reaches a proxy
- `actions.rs` - the shortcuts' actions and a dictation's post-processing as the app runs it, with the profile's provider through the flow of `danywhere-llm`; `actions/on_server.rs` - the same post-processing through a DanyWhere server: it asks the core's rule where the dictation is post-processed (`src-tauri/crates/danywhere-core/src/post_process_place.rs`), builds the job from the dictation's values, waits for the server's answer inside the dictation's one time limit and says what the server's part was for History's step; a server that is to post-process and has no session open is waited for first, three seconds at most, as the recognition waits for it; whether the profile's provider takes over from this computer when the server didn't run the job is the user's setting, and the recording's warm-up asks the same rule (`model_warmup.rs`); `actions/timing.rs` - the log's line for each post-processing, here or at a server: how long it took from the request to the answer, and what the server reports of its own times (a DanyWhere server does, a Sharplight server doesn't), never a text
- Still here until the crate `danywhere-llm` takes them: `local_llm/` (the local post-processing model and its helper process; the helper's start itself lives in `danywhere_llm::helper`, `local_llm/server.rs` re-exports its names and keeps `LocalServer`), `post_process_signin/` (sign-ins with OpenRouter and ChatGPT; what a request to OpenRouter gets by what its sign-in was for is the core's `src-tauri/crates/danywhere-core/src/openrouter_way.rs`, and OpenRouter's key info is `danywhere-llm`'s `src-tauri/crates/danywhere-llm/src/openrouter.rs`, since a DanyWhere server needs both too), `managers/model/local_model.rs` (the local model's download); `dictation_tests/` runs a dictation as a whole in `cargo test`

#### Core (`src-tauri/crates/danywhere-core/src/`)

- `settings/` - the settings model, factory defaults and migrations; `profiles.rs`, `profile_layers.rs` - profiles and how a profile's own values lie over the defaults; `settings_access.rs` - the port settings are read and changed through (`update_settings`)
- `start_keys.rs`, `end_keys.rs`, `instruction_keys.rs` - the shortcuts that start, end and instruct a dictation; `prompt_library.rs`, `factory_prompts.rs`, `post_processing.rs` - prompts and post-processing; `word_lists.rs`
- `dictation_start.rs`, `dictation_flow/`, `transcription_coordinator.rs`, `delivery.rs` - a dictation from the shortcut to the inserted text: the coordinator's state machine decides, the flow transcribes, post-processes, stores and delivers
- `live_preview.rs` - where a recording's live preview comes from: the dictation's own streaming model, or, with the profile's setting `live_preview_beside_model`, the preview's model beside it (which languages, and why not: `PreviewUnavailable`); `speech_engine.rs` - the port `SpeechEngine` for a speech engine in a process of its own, which that model runs behind; a stream that ends with its whole text (`SpeechStream::finish`, the worker's `Finalize`) writes a dictation's text where the dictation's own model streams, and an engine that can't keeps the default, which drops the stream and gives none
- `recognition.rs` - which engine recognizes a recording once it has ended: the transcription worker (transcribe.cpp), or the same helper on Sharplight: with the application's setting `recognition_through_sharplight` for the models and computers the table `SHARPLIGHT_RECOGNIZES` names (only what was measured to be at least as good there), and with `whisper_through_sharplight` for the two Whisper models (`WHISPER_MODELS`, their word lists as the model's prompt). A model file neither names (one of the person's own, another quantization, a model DanyWhere doesn't offer) goes by the family its header names (`src-tauri/crates/danywhere-core/src/recognition/own_files.rs`, `switch_of_file`, `src-tauri/crates/danywhere-core/src/model_families.rs`): a Whisper file with Whisper's setting, every other family that stays with the first, on the same computers, but Qwen3-ASR, which the worker runs faster (`WORKERS_FAMILIES`); NVIDIA's own files (`asr`), which transcribe.cpp can't read, don't wait for the helper's preparation (`FileFamily::worker_runs`); a file the helper refused stays with the worker (`Unavailable::FileRefused`, `RecognitionHost::refuses`), and the app remembers that (`SharplightRecognition::file_refused`). Both settings are on the Debug page and go when transcribe.cpp leaves the package. The first is on out of the box where Sharplight's recognition has run (`TRIED_ON`, `on_from_the_factory`: Macs with Apple silicon, Windows and Linux on x64 and ARM64) and off elsewhere; switching it off is the way back to the worker. Whisper's is off out of the box everywhere: through Sharplight, Whisper Large v3 Turbo left out part of a long recording. Also here: why Sharplight doesn't take a model now (`Unavailable`, which the switch's row says) and the port `RunEngine` for whole recordings, beside `SpeechEngine` for streams. A model whose own stream writes the text (`OWN_STREAM_IN_HELPER`: Parakeet Unified and Nemotron 3.5) streams in the same helper process while the helper holds it (`RunEngine::begin_stream`, loaded and prepared with its live path, `LoadRequest::live`); both have a row on Apple silicon, Windows and Linux, so the setting hands them over there, and elsewhere only a run that names Sharplight (`--engine`) does. Each such stream has the update interval measured for its model where that isn't the helper's 320 ms (`OWN_STREAM_UPDATE_MS`, `own_stream_update_ms`: Parakeet Unified 1040 ms, Nemotron 3.5 the helper's), which the model's load for whole recordings asks for and its preparation warms its live path up at; `decode_policy.rs` - how a model's long recordings are decoded, and how long their pieces are for each engine (`PieceLimits`: Sharplight gets pieces of 30 s at most, which it takes whole, and Whisper there, in the helper as on a server, a recording of up to nine minutes whole, since in pieces of 30 s it left out a passage before the start of a piece's text; a recording that isn't to be cut, with `long_form_chunking` off or as a streaming model's whole clip, stays with Sharplight too, past nine minutes in pieces of up to that length, `whole_limits`)
- `speech_capabilities.rs` - what a loaded speech model can do in DanyWhere's own words (`Capabilities`: its languages, and whether it translates, streams and detects the language), and the port that settles it after a load (`CapabilityCheck`): the catalog's word (`CatalogCheck`) replaces an engine's claims for a model the catalog knows
- `speech_program.rs` - which program holds the speech models in a process of its own: the helper `danywhere-live-host`, or, with the application's setting `speech_worker_in_rust` (Debug page, off out of the box, applied at the app's next start) in a build that has one, the worker `danywhere-speech-worker` (`src-speech-worker/`), which speaks the same protocol (`choose`: with the setting off, the helper and its folder exactly as before); what the setting's row says (`row`)
- `speech_here.rs` - whether this computer turns speech into text itself (`SpeechHere`): not on an Intel Mac nor on an x86_64 processor without AVX2 (x86-64-v3), where Sharplight's Native AOT helpers don't run (the user's 172 a); there the onboarding goes the server's way only (`speechModelsRunHere` and `chosenWayOf` in `src/components/onboarding/serverWay.ts`), the Models page offers nothing to download and says why (`src/components/settings/models/ServerOnlyNotice.tsx`), `download_model` refuses a speech model (`download_refused`), and the offer to dictate on DanyWhere's server comes once more, saying why (`server_offer::due`, the setting `server_only_offer_seen`); speech models already there keep working while transcribe.cpp is in the package. The app reads it with the local model's facts (`local_llm::engine::speech_here`, the command `get_speech_here`, the hook `src/hooks/useSpeechHere.ts`)
- `server_protocol.rs` - the protocol between the app and a DanyWhere server (`src-tauri/crates/danywhere-server`): the messages of both sides, the head of a binary message with audio, the version as the WebSocket's subprotocol, the codes of what was refused, and what a job requires of the server that runs it (`required_by`, `REQUIREMENTS`, `unmet`): a reader skips a field it doesn't know, so a job that carries a value a server must not leave out names it under `requires`, and a server that doesn't know the name refuses the job. The first such value is the way a request takes at OpenRouter (`OPENROUTER_WAY`)
- `speech_server.rs` - a DanyWhere server as the app uses it: what the server offers while a session with it is open (the port `ServerLink`), the preview that asks the server first and this computer's own wherever the server shows no words (`PreviewThroughServer`), and what says whether the server holds a dictation's model (`ServerRecognition`); which server the settings want used (`server_in_use`: none without an address or with the switch `server_enabled` off), and who transcribes with a speech model now, said beforehand for the page Server and the tray's line (`place_of`, `chosen_models`); without a server set nothing changes, and the way back goes from the server to this computer only
- `sharplight_server.rs` - a Sharplight server as the other kind of server (`ServerKind`, the application's setting `server_kind`, `danywhere` out of the box): which catalog models it runs under which names and for what (`SHARPLIGHT_MODELS`: live, pieces, a prompt, translation), the offer read from its `/v1/models` through that table (`offer_of`), its base address with the addresses of its endpoints (`Endpoint`, `live` for the live WebSocket), whether the settings choose one (`sharplight_in_use`: with `sharplight` no DanyWhere server is in use), the chat models its list names as the models it post-processes with (`post_process_offer_of`: kind `chat`, by the short names its operator gave them) and which failure of a chat request is the server's doing (`server_fault`), the word lists as a prompt and the wait after a 429; `speech_model_map.rs` - which of a Sharplight server's models writes and shows which language, from the file speech-models.json beside its API (`Endpoint::speech_models`), so that the choice changes without an update of the app: the models by the names the server lists, what each reads, an order per language and a default one, and which model is to be told the language although it finds it itself (`needs_language`: with Auto its language is then planned as with "Always", `src-tauri/crates/danywhere-transcription/src/language_detection/policy.rs`); only a model the server lists counts, and without a file it can read the app's own map applies (`SpeechModelMap::built_in`, the table `SHARPLIGHT_MODELS` with Parakeet Ultra writing); the link reads it with the model list (`MAP_EVERY`) and keeps the last one read; `server_choice.rs` - the kind the settings choose, for whoever asks a server: `ChosenServer` as the same `ServerLink` and `RunEngine` as before there were two kinds, `ChosenStreams` as the live preview's `SpeechEngine`; a run or a stream stays with the engine that began it
- `server_model_choice.rs` - which of a Sharplight server's models writes the person's dictation languages (`writer_for`, by the server's map `speech_model_map.rs`, the same rule as the onboarding's `serverModelFor` in `src/components/onboarding/serverWay.ts`), and whether the app chooses it now (`model_to_choose`): only while a Sharplight server is in use and its link is open, and only where the choice can't go now (no model, or one without files here that the server doesn't write the languages with); a model with files here, or another model the server writes the languages with, stays. While the switch is due (`server_model_switch_due`: set by every sign-in that ends well and in a store from before 0.9.8, ended once the person dictates with a model the server writes or chose a model themselves, `switch_settled`, `signed_in`, `chosen_by_person`), a model with files here gives way too, so a signed-in person who dictated on this computer moves to the server once
- `server_offer.rs` - the one-time offer to dictate on DanyWhere's server for an installation from before it (the user's 298 b): whether it is due at this start (`due`: the onboarding is finished, the offer was never shown, `server_offer_seen`, and no server is in use, signed in to or holding a key), and which speech models its box deletes (`removable`: those the app downloaded, without the person's own files and the models a profile chose). The app's commands are `src-tauri/src/commands/server_offer.rs`; the box's choice, `remove_models_on_server`, is carried out by `src-tauri/src/server_model_choice.rs` once the person dictates with the server's model, through the Models page's way of deleting; the screen is `src/components/onboarding/screens/ServerOffer.tsx`, which `src/App.tsx` shows once at start
- `server_post_process_choice.rs` - the model a Sharplight server post-processes with as it comes (`PREFERRED_MODEL`, Gemma 4 26B, where `/v1/models` lists it as a chat model, else the first chat model; the user's 253 a), and whether the app chooses it now (`model_to_choose`, `apply`): only while a Sharplight server is in use and its link is open, and only where `server_post_processing` is off and was never set by the person (`server_post_processing_chosen`, set by `set_by_person`) or names a model the server doesn't offer; filling an off setting makes the defaults usable as a finished setup does (`post_process_setup::make_usable`), so the same dictations are post-processed as after a setup
- `post_process_job.rs` - one post-processing as a job of resolved values (`Job`: the text, the spoken instruction, the prompts, the word lists' terms, the context as texts, the time limit; `JobModel`: a model of the server's own, or a provider with its model and key), what came of it (`JobDone`, `JobFailure`), and nothing of the settings model: no profile and no id. Whoever resolves a profile builds one, whoever holds a model runs it, so these types are the wire's. A job handed on to OpenRouter also says the way its request takes there (`Job::openrouter_way`, set in `src-tauri/src/actions/on_server.rs` from the profile's sign-in, `openrouter_way.rs`), and no other job does; one for OpenRouter that says none may not be handed on (`says_its_way_to`)
- `post_process_place.rs` - where a dictation is post-processed once a server is in use, a DanyWhere server (`speech_server::server_in_use`, as for the recognition: with the switch `server_enabled` off, every dictation is post-processed as without a server) or a Sharplight server (`sharplight_server::sharplight_in_use`), whose chat models count as models of its own and which hands nothing on: `place` and `place_for` decide from the application's setting `server_post_processing` (off out of the box, a model of the server's own, or the profile's provider handed on with its key), from what the server offers right now and from the profile's provider; what only this computer can ask (`stays_here`) is never handed on, and no other model stands in for one the server doesn't offer. `server_post_processing_fallback` says what follows a server that didn't post-process: out of the box the text as dictated with a notice, and only when switched on the profile's provider from this computer, with a warning. A dictation the server is to post-process waits for a session that isn't open yet, as long as a run of a whole recording does (`SESSION_WAIT`, `waits_for_session`). The settings show post-processing as set up by the same condition, copied for the frontend and kept in step by hand: `serverModelInUse` (a server is in use and a model of its own is chosen) and `providerBesideServer` (what a provider of one's own is for then) in `src/lib/postProcessSetup/serverModel.ts`. The port `ServerPostProcess` is the app's session with the server as this rule needs it. Which of DanyWhere's own models computes a dictation (`own_model`: the local model, or the server's own model whatever the profile's provider is) and whether a request goes to one (`asks_own_model`: the local model's helper or a Sharplight server's chat model) decide what goes with the model rather than with the way to it: the factory prompt's language (`local_models/prompt_choice.rs`), the time limit that grows with the dictation (`llm_timeouts.rs`) and the answer limit (`src-tauri/crates/danywhere-llm/src/flow.rs`, `answer_limit`; a Sharplight server asked for none ends every answer at 1024 tokens)
- `openrouter_way.rs` - the way a request to OpenRouter takes by what is known of its key (`OpenRouterWay`: a key entered by hand, the free models with the models to fall back on, or credit, where a request goes only to providers that don't collect data), read from the sign-in's connection (`of`, `for_provider`), and the fields it adds to a request (`request_fields`). Whoever sends a request to OpenRouter builds its fields with this one function
- `dictation_place.rs` - where a dictation with the selected model is transcribed now, in the one line the tray's menu and the main window's footer show (`src/components/footer/DictationPlace.tsx`): DanyWhere's own server (a Sharplight server in use at the host of `sharplight_server::FACTORY_ADDRESS`, `own_service`), another server by its name, this computer with the model's name, or, where the model's files aren't here and no server takes it, that the recording waits in History; never "local" without the files, and nothing while the first connection is still being made
- `notices.rs` - errors and warnings for the user (see [Error notices](#error-notices)); `history_versions.rs`, `history_search.rs` - History's versions and search; a version's step also says what a DanyWhere server had to do with it while one was set (`VersionStep::server`: the server computed the step, or why this computer did, whether what the step was made from reached the server, and for a post-processing whether the job carried the profile's API key there, `with_key`: a job to hand on that went out, handed on or not). For a transcription, `src-tauri/crates/danywhere-transcription/src/transcription/recognition.rs` says it of every run, the runs' sum goes along in `Transcription::server`, and a preview that ran in the server counts as audio sent; for a post-processing, `src-tauri/src/actions/on_server.rs` says it of the job (`AiStepDetails::server`)
- `catalog/`, `model_selection.toml` - the speech models on offer and which one is recommended; `local_models/` - the local post-processing models on offer, and the models a server runs that were measured there (`server_model` in `src-tauri/crates/danywhere-core/data/local-models.toml`, offered nowhere); the ports (`events.rs`, `surface.rs`, `machinery.rs`, …) and `fake_app.rs`, the fake app for tests

#### LLM adapter (`src-tauri/crates/danywhere-llm/src/`)

What the app and the program `danywhere-server` both need to post-process with a language model, so that neither builds a request its own way. It names no platform and no sign-in: a caller hands it a provider as it is to be asked.

- `flow.rs` - one post-processing from its values to its checked text, against whoever holds the model (the port `Model`): `ask` and `checked` for the app, which brings its own values and context block, `run_job` for a job off the wire (`src-tauri/crates/danywhere-core/src/post_process_job.rs`); `warm_up_system` gives the fixed start of a job's system message, which a model reads ahead while the recording still runs
- `helper.rs` - the helper process `danywhere-llm-host`: its command line and variables, a free port and a key per start, the wait for `/health/live` (`start`), and the process behind `Launcher` and `Process`. The app holds one in `src-tauri/src/local_llm/server.rs`; `danywhere-server` holds one per model and never lets it unload (`arguments_unloading_after`)
- `http_stub.rs`, `helper/testing.rs` (feature `test-support`) - a local HTTP server on threads of its own that answers what a test scripted, and a launcher that starts it in the helper's place
- `client.rs` - the providers' HTTP client: a post-processing request, a model list or a warm-up for a provider whose address, format, key and model are resolved, in OpenAI's or Anthropic's format; a provider in the format `Responses` (ChatGPT's plan) gets an error, since its sign-in is the app's; `client/` - what a request looks like (`client/body.rs`), which requests are tried in which order (`client/attempts.rs`), the shared connections or those a caller hands over (`over_connections`), the headers and the error texts (`client/transport.rs`); `without_providers_words_in_the_log` keeps a provider's answer out of the client's log lines for the requests run inside it: the server sends every request through it, the app none
- `http_route.rs` - which way a request takes: straight to this computer and the local network, through the system's proxy elsewhere; who reads the hosts the system's settings exempt is handed over at a program's start (`set_system_exceptions`), and a program that hands nothing over has none
- `openrouter.rs` - OpenRouter beside a chat completion: what it says about a key (`key_info`, `GET /api/v1/key` at the site of the provider's address, `site_of`), and the free models' daily limit behind a 429 on the way to them (`refine_failure`: the key info is asked once, within three seconds, and only on that way, `danywhere_core::openrouter_way`). It writes nothing of an answer to the log: why the key info could not be read comes back to the caller, whose log it is

#### Platform adapter (`src-tauri/crates/danywhere-platform/src/`)

- `accessibility.rs`, `secure_input.rs` - the Accessibility permission and Secure Input
- `clipboard.rs`, `input.rs`, `paste_tx/`, `insert_service.rs`, `input_method/` - inserting text: clipboard and key presses, the receipt-sequenced paste, the "Insert Last Dictation" service and DanyWhere's input method on macOS
- `selected_text.rs`, `title_query.rs`, `window_capture.rs`, `primary_selection.rs` - the selection and the window title of the application in front
- `system_languages.rs`, `system_memory.rs`, `system_proxy.rs` - what the system says about its languages, its memory and the hosts its proxy settings exempt; `utils.rs` - small platform helpers (the GTK display backend on Linux, the window in front running as administrator on Windows); `platform_host.rs` - the port the app implements for this crate

#### Audio adapter (`src-tauri/crates/danywhere-audio/src/`)

- `audio_toolkit/` - devices, the recording sink and decoding of audio files (`audio/`), voice activity detection (`vad/`: Earshot from the factory, with Silero through transcribe.cpp as the way back while transcribe.cpp is in the package, setting `vad_backend`), splitting long audio at pauses with each detector's own thresholds (`chunking.rs`)
- `recorder.rs`, `recorder/` - the microphone recorder, which hands its frames to the core's port `audio_stream::LiveFrames`
- `audio_feedback.rs`, `sound_file.rs` - the feedback sounds and the user's sound file; `test_audio.rs` - the test builds' switch `DANYWHERE_TEST_AUDIO_FILE`

#### Transcription adapter (`src-tauri/crates/danywhere-transcription/src/`)

- `model.rs` - the speech models on disk: the list of models, the chosen model, deleting a model and where its file is; `model/discovery.rs` - the models found on disk, placed in the models folder or in Hugging Face's cache, with what their GGUF headers advertise; `model/hf_cache.rs` - where a file lies in Hugging Face's caches, and deleting one file's copies without another file's bytes; `model/fetch.rs`, `model/download.rs` - the models' downloads (DanyWhere's own server, then the mirror, then Hugging Face; the language detector first where a model needs it), `model/download.rs` the transfer over HTTP; `model/progress.rs` - a download's progress as the app's events; `model/language.rs` - the language a model is told (`effective_language`); `model/retired.rs` - the retired ONNX models still on disk; `model/dropped.rs` - the files on disk DanyWhere no longer runs (Whisper files in GGML's old `.bin` format, GGUF files of other families, by the core's rule `src-tauri/crates/danywhere-core/src/model_families.rs`): no models in the list, named on the Models page with a delete, and a choice that named one is given up at the start with the notice `ModelNoLongerSupported`; `model/identifier_files.rs` - which spoken-language detector this computer keeps for Auto (the speech helper's identifier, SpeechBrain's folder named in `src-tauri/crates/danywhere-core/src/model_selection.toml` as `language_identifier`, where the helper runs; transcribe.cpp's GGUF elsewhere), where its folder is (the models dir or Hugging Face's cache) and how it is fetched, file by file; and whether the app fetches it by itself in the background (`language_identifier_due`, called a while after the start by `app_managers::fetch_due_language_identifier` in `src-tauri/src/`): an installation from before the helper's identifier has only transcribe.cpp's GGUF, and a model download, which brings the identifier along, may never come
- `transcription.rs`, `transcription/` - the transcription manager: loads a model, transcribes a dictation, a file or the live preview; `transcription/loading.rs` loads and lets go of the model, `transcription/stream.rs` is a recording's live side (the recorder's frames, the stream worker), `transcription/batch.rs` transcribes a recording as a whole, `transcription/run_setup.rs` sets the runs up on the loaded model and `transcription/text.rs` cleans up what they decoded, all for whichever engine holds the model; `transcription/acceleration.rs` says where a model is loaded ("Hardware Acceleration"); `transcription/worker.rs` holds everything the manager has of transcribe.cpp alone and goes when the worker does; `transcription/preview.rs` feeds a recording to the preview's model beside the dictation's model; `transcription/live.rs` decodes a recording while it runs: the model's own stream in the worker, or in the helper where the helper holds a model that streams there (`transcription/live/helper_stream.rs`, its end the recording's text, else a run of the whole recording), or chunks; `transcription/ahead.rs` hands the chunk being spoken to a server's engine as it is spoken (`RunEngine::begin_run`), only while that server also shows the recording's live preview and so gets its samples anyway, and sends the same chunk whole whenever that gives no text; `transcription/live/stream_file.rs` sends a file through that path for `--stream-file`; `transcription/recognition.rs` holds the dictation's model in the worker or in Sharplight (what the helper has of it alone is in `transcription/recognition/helper.rs`, what a server has in `transcription/recognition/server.rs`), one engine at a time (there a model file that isn't the catalog's has the family its GGUF header names, `family_of`, so a Whisper of the person's own gets what the catalog's gets), and goes back to the worker in silence (a model the helper doesn't load, a run it fails: the worker runs the same audio and every run after it until the model is loaded again; a cancel is no failure); a DanyWhere server that is set and offers the model holds it before either, and hands it back to this computer with the notice `ServerDidNotTranscribe` when it doesn't answer or fails a run
- `speech_host.rs` - the helper process `danywhere-live-host` (`src-live-host/`) as the core's `SpeechEngine`: starts it and speaks its protocol over standard input and output (the program it is handed may as well be the worker `danywhere-speech-worker`, which speaks that protocol); `speech_host/whole.rs` - the same process as the core's `RunEngine` for whole recordings (load, run, cancel, let go); `speech_host/stream.rs` - a stream's end with its text (`E`, then the helper's `end` of that stream; a failed stream, an ended process or a passed limit give none) and a stream on the model for whole recordings; the load for whole recordings asks for the model's own update interval of its streams (`run_load_payload`, `"update_ms"`, by the core's `own_stream_update_ms`), the live preview's keeps the helper's, and the log's line for a loaded model names the interval its streams have; `speech_host/language.rs` - a process of it as the identifier of a recording's spoken language (`HostEngine::identify`, the request `I`, on the CPU)
- `server_client.rs`, `server_client/` - the app's session with a DanyWhere server, open before any dictation: `server_client/link.rs` is the task that holds it (signs of life, a connection that says nothing for two seconds is dead, dialling again; a run or a job that reaches it while no session is open is answered as not sent, rather than left without an answer), on a thread and a runtime of the client's own, so that no thread of the app's runtime that waits for a text keeps it from fetching that text, `server_client/wire.rs` the connection over any stream of bytes with the app's key and versions (encrypted for `wss://`), `ServerStreams` the server's streams as the core's `SpeechEngine`, and `server_client/runs.rs` its runs of whole recordings as the core's `RunEngine` (a run whose connection is lost is sent again in a new session and gives up three seconds after the loss; a run without a text says whether the server had it and failed it, or wasn't reached, and whether a session was handed the audio, which History keeps). `server_client/post_process.rs` makes `ServerClient` itself the core's `ServerPostProcess`: a job goes out once over the open session and its answer reaches whoever waits, on the caller's runtime (lost without a session or when the session ends first, and never sent again; a lost job says whether a session took it, `ServerJobError::Lost { sent }`, which History keeps; `cancel` on the time limit or a dropped future; a message past the offer's `request_bytes` is not sent and says so, `ServerJobError::NotSent`, apart from a job the server got and refused); before a job, `offer_within` waits for a session the way a run does, and has the link dial meanwhile. A warm-up is sent and forgotten. A waiting job counts as busy for the link's signs of life, a warm-up doesn't; `ServerState` names the server's own post-processing models and the providers it hands on to
- `sharplight_client.rs`, `sharplight_client/` - the app's link to a Sharplight server over its OpenAI-style HTTP API, on a thread and a runtime of its own: it reads the server's models when a server is set, then every 5 min, after a failure again after 5 s and then less and less often up to every 5 min, before a dictation whose last read is older than 30 s (the dictation's start, `before_use`, in `src-tauri/src/app_ports/dictation_start.rs`, so its pieces and its post-processing find a connection open), and at once while the window shows the server's state, every 10 s at most (`ask_now`, through `get_server_state`); and it says its state as `LinkState`, the same as the DanyWhere server's link, so the page Server, the tray and History speak alike (a 429 there is `Busy`); `SharplightRuns` recognizes a dictation's pieces as the core's `RunEngine` (`POST /v1/audio/transcriptions`, each piece a 16 kHz WAV; a 429 or a lost connection is tried once more); `sharplight_client/spoken.rs` (`SpokenPiece`, the core's `RunAhead`) sends the piece being spoken as one such request whose body grows with the recording, so that its upload is done when the recording ends; `sharplight_client/live.rs` (`SharplightStreams`) shows a recording's words as the core's `SpeechEngine` over the server's live WebSocket, the audio queued until the handshake, which has 3 s: a server that refuses or doesn't answer shows no words for that recording, and this computer's preview doesn't stand in
- `speech_devices.rs` - the compute devices the helper sees (`danywhere-live-host --info`, its `devices`), read once: whether this computer has a GPU for speech (a discrete or an integrated one, never a virtual GPU such as llvmpipe), which the machine's tier follows (`src/hooks/useMachineTier.ts`, the command `get_speech_devices`), the log's line at the start and `--list-devices`; and whether a load asks the helper for the CPU, for streams and whole recordings alike (`helper_on_cpu`, the setting `transcribe_accelerator`: the Debug page's "Hardware Acceleration", "Auto" or "CPU" and no particular card, for the transcription worker too, `worker_load_target` in `transcription/acceleration.rs`; a store that chose a card before reads as "Auto")
- `speech_prepare.rs` - prepares the helper for its models in the background (`danywhere-live-host --prepare`, with `--no-live` for a model that only transcribes whole recordings, and `--update-ms` for a model whose own stream has an update interval of its own, `Item::update_ms`): its first start with a new Sharplight, model or system compiles for a quarter of a minute, which no dictation should wait for; a marker per model says it is done, and until then the worker transcribes. The tables' models are prepared as soon as they are there; a file they don't name once it is in use: chosen in the settings at the app's start (`chosen_models`) or asked for by a load (`speech_prepare/own_files.rs`, which also says which catalog's model a file is, `model_of`, so that another quantization of Nemotron 3.5 or Parakeet Unified streams in the helper as the model does). A file the helper refuses, on the GPU and on the CPU, is noted beside the markers (`speech_prepare/refusal.rs`) and not asked for again until the file, the helper or the system is another one; a refusal for want of memory or a locked file isn't noted. A file the tables don't name that makes the helper fail is given up by itself after two tries (`Kind::OwnFile`) and holds no other model up
- `engine_supervisor/` - runs transcribe.cpp in a worker process (the same executable started again, see `src-tauri/src/main.rs`), so a driver fault, an abort or a hang ends the worker, not the app. The supervisor, the wire to the worker and the transcription manager speak DanyWhere's own types (`src-tauri/crates/danywhere-transcription/src/engine_types.rs`: where a model loads, a run's options, its transcript, a stream's place and text, the devices); only the worker process, `src-tauri/crates/danywhere-transcription/src/engine_supervisor/worker.rs`, turns them into transcribe.cpp's and back, and `bun run check:layers` lets transcribe.cpp's crate be named only there, in transcribe.cpp's language detector, in Silero and in its CPU engine (`TRANSCRIBE_CPP_ADAPTERS` in `scripts/check-layers.ts`). What a loaded model can do is settled after every load through the core's port `CapabilityCheck` (`src-tauri/crates/danywhere-core/src/speech_capabilities.rs`; the catalog's `CatalogCheck` overrules what the worker reads from an older file)
- `transcription_jobs.rs` - background jobs that transcribe and post-process History entries again; `language_detection/` - spoken language detection (a model a server holds and wants told the language is planned for as with "Always": `Loaded::needs_language` from the server's map); the detector is asked through the port `LanguageIdentifier` (`language_detection/identifier.rs`): the speech helper's identifier on Sharplight where the helper runs, transcribe.cpp's in this process where it doesn't or when the helper fails, both ranking the person's allowed languages alike; `language_detection/need.rs` says whether a dictation on this computer may ask a detector at all (a downloaded model that doesn't find the language itself, or a profile whose Auto has the detector choose for one that does); `language_detection/compare.rs` holds an ignored test that runs both on the same speech

#### Server (`src-tauri/crates/danywhere-server/src/`)

The program `danywhere-server --config <file> [--listen <address:port>]`: it holds speech models and recognizes what the app sends it over one session per dictation (`src-tauri/crates/danywhere-core/src/server_protocol.rs`). Where its configuration says so it post-processes a dictation's text as well: with a language model it holds itself, or with a provider's, to whom it hands the job on with the key that came with it. It keeps nothing: no audio, text, prompt or key reaches a file or the log, a log line never says what a provider answered, and its log has no level below Info.

- `session.rs` - one session as logic without a network and without a clock: the app's messages in, calls to the engines, messages out; a stream's audio comes once and the app's cuts hand its pieces over; a cancel stops no engine; a post-processing job or its warm-up is handed to the server's post-processing, and what becomes of it goes back under the job's number
- `engines.rs`, `pool.rs` - the engines as a session sees them, and the engines the server holds: a place per live stream (an engine each) and a queue per model that writes text
- `post_process.rs`, `post_process_queue.rs` - post-processing as a session sees it (the port `PostProcessing`) and the ports of what computes (`OwnModel`, `Forwarder`, whose calls block); the post-processing the server holds: a queue per model of its own, where only so many jobs may wait and a warm-up never waits, and a thread per job handed on to a provider
- `llm_host.rs` - a post-processing model of the server's own (`OwnModel`) in a process of the helper `danywhere-llm-host`: loaded before the server listens, started once more when it has ended, asked as the app asks its local model. `HostLauncher` starts the real helper and hands only the helper's own lines to the log
- `forward.rs` - a job handed on to its provider (`Forwarder`): address, format and schema come from the core's factory list, never from the request, and what the core's `post_process_place::stays_here` names is never handed on. OpenRouter is asked as the app asks it: the fields its sign-in asks for (the data policy with credit, the free models to fall back on) are built here from the way the job says, with the core's `OpenRouterWay::request_fields`, a job for OpenRouter that says no way is not handed on at all (the queue refuses it with `NotForwarded`), and a 429 on the way to the free models asks OpenRouter's key info whether it is their daily limit (`job_run.rs`, `danywhere_llm::openrouter`)
- `job_run.rs` - what both runners share: the provider as the flow asks it, the flow run on the program's runtime from a thread that blocks (time limit, cancel), and its outcome on the wire. A provider's error text never leaves it
- `access.rs` - the access keys, known by their checksum alone, and how many sessions each has open
- `transport.rs` - a session over a connection: a WebSocket over any stream of bytes, the request let in or refused by its version and its key
- `config.rs`, `host.rs`, `program.rs`, `main.rs` - the configuration file (TOML), its pool in processes of the helper `danywhere-live-host`, and the program's command line; for post-processing the file names `[[llm]]`, `[llm_helper]`, `[forward]` and the limits `post_process_queue` and `post_process_request_kb`, `program.rs` builds the queue the sessions share, and a file without these keys gives the server it gave before
- `log_capture.rs` (tests) - the one logger of the crate's tests, with each line's level, for the tests that say what the log never holds

#### Speech worker (`src-speech-worker/src/`)

The program `danywhere-speech-worker`, a trial: a speech model in a process of its own on Sharplight's C API, through Sharplight's Rust bindings, which load Sharplight's native library at run time. It speaks the protocol and the command line of the helper `danywhere-live-host`, so the app starts it in that helper's place where `danywhere_core::speech_program` says so. A crate of its own outside the workspace of `src-tauri/`, with a lock file of its own: `cargo test --workspace` there neither builds nor tests it, no workflow does, and no package holds it. Its tests run with `(cd src-speech-worker && cargo test)` and need neither the library nor a model.

- `protocol.rs`, `serve.rs` - the frames and events of the helper's protocol, and what the worker does with them, against the port `engine.rs`; `device_choice.rs` - which device runs a model; none of them names Sharplight
- `sharplight_engine.rs` - the port's one implementation and the only module that names Sharplight; `system.rs` - what the worker asks of the computer it runs on
- `pin.rs`, with `src-speech-worker/build.rs` and `src-speech-worker/sharplight.lock` - the lock file is the one place that says which Sharplight commit the bindings and the library come from and how the library gets here (`scripts/ci/sharplight-native.sh` reads it); the build refuses a `src-speech-worker/Cargo.toml` that names another commit for the bindings, and the worker refuses a library of another commit
- `args.rs`, `main.rs` - the command line and the program

#### Storage adapter (`src-tauri/crates/danywhere-storage/src/`)

- `history.rs` - the History database (SQLite): entries, their versions, the window and selection they were dictated in
- `history_query.rs`, `history_stack.rs` - History's search and each entry's stack of versions in the database (what matches and how a stack changes is decided in the core)
- `recording.rs`, `recording/` - the recording files History keeps (Ogg Opus, older WAV)
- `settings_disk.rs` - the settings file `settings_store.json`: written atomically, backups in `settings-backups` beside it, a file that can't be read set aside and never overwritten

### Frontend Structure (src/)

- `App.tsx` - Main component with onboarding flow
- `components/` - React UI components:
  - `settings/` - Settings UI
  - `model-selector/` - Model management interface
  - `onboarding/` - First-run experience (its steps in `onboarding/onboardingStore.ts`) and its screens shown again later (`onboarding/StandaloneScreens.tsx`), among them the one-time offer to dictate on DanyWhere's server after an update (`onboarding/screens/ServerOffer.tsx`)
  - `notices/`, `whats-new/`, `update-checker/` - Notices, the release notes after an update, app update notifications
  - `shared/`, `ui/`, `icons/`, `footer/` - Shared components
- `hooks/useSettings.ts` - Settings state management hook
- `stores/settingsStore.ts` - Zustand store for settings
- `bindings.ts` - Auto-generated Tauri type bindings (via tauri-specta)
- `overlay/` - Recording overlay window entry point and its UI
- `lib/notices.ts` - Maps each notice code to its text
- `stores/noticeStore.ts` - The one place notices are handled: what's active and what's on screen
- `components/notices/NoticePanel.tsx` - The one place notices are drawn, as a toast or the full list
- `lib/types/events.ts` - Types of the events the backend sends
- `test/` - The component test environment (see [Component tests](#component-tests))

### Key Architecture Patterns

**Managers:** the long-lived services live in the adapter crates (`AudioRecordingManager` in danywhere-audio, `ModelManager` and `TranscriptionManager` in danywhere-transcription, `HistoryManager` in danywhere-storage). `src-tauri/src/lib.rs` creates them at startup and keeps them in Tauri state for the commands.

**Command-Event Architecture:** Frontend → Backend via Tauri commands; Backend → Frontend via typed events.

**Pipeline Processing:** Audio → voice activity detection → transcribe.cpp (Whisper, Parakeet, …) in its worker process → optional post-processing (a provider's API or the local model) → History → paste or another way of delivery. While the recording runs, a streaming model shows its words in the Live overlay; with the setting `live_preview_beside_model`, a second model in the helper `danywhere-live-host` shows them beside any other model and never writes the inserted text (`src-tauri/crates/danywhere-core/src/live_preview.rs`). With the settings `recognition_through_sharplight` (on out of the box on Macs with Apple silicon, Windows and Linux, off elsewhere) and `whisper_through_sharplight` (off out of the box), a second process of that helper recognizes the recording instead of transcribe.cpp, for the models the core's table names and for Whisper, and transcribe.cpp takes over in silence whenever it can't (`src-tauri/crates/danywhere-core/src/recognition.rs`). With the setting `speech_worker_in_rust` (a trial, off out of the box), the program behind both of these is the worker `danywhere-speech-worker` instead of that helper, in a build that has one; no package has one yet (`src-tauri/crates/danywhere-core/src/speech_program.rs`). With a DanyWhere server's address in the application's settings (`server_address` and `server_access_key`, empty out of the box, and the switch `server_enabled`, on out of the box; the page Server of the application settings, `src/components/settings/application/ServerSettings.tsx`), that server shows the words and writes the text with the models it offers, and this computer does both whenever the server doesn't answer (`src-tauri/crates/danywhere-core/src/speech_server.rs`); the page, a line of the tray's menu and the notice `ServerDidNotTranscribe` say who transcribes. With the application's setting `server_kind` at `sharplight` (`danywhere` out of the box; the choice "Server Type" on the same page), a Sharplight server takes that server's place: it has its own base address and key (`sharplight_address`, `https://api.danywhere.net/v1` out of the box, and `sharplight_access_key`), the page shows and stores those of the kind chosen, and the page and the tray's line ask the link of that kind (`src-tauri/src/chosen_server.rs`); a Sharplight server post-processes with its chat models as a DanyWhere server does with its own, through `/chat/completions` with the same key or sign-in (`src-tauri/src/sharplight_post_process.rs`, chosen by `chosen_server::PostProcessServer`). With the application's setting `server_post_processing` (off out of the box; the group "Post-Processing on the Server" of the same page, `src/components/settings/ServerPostProcessing.tsx`, which the page hands the link's state instead of it asking a second time, and which stays, locked, while no server is in use), that server post-processes the dictation as well, with a model of its own or by handing the profile's provider the job with the profile's key; a server that doesn't leaves the text as dictated with a notice, unless `server_post_processing_fallback` lets the profile's provider take over from this computer (`src-tauri/crates/danywhere-core/src/post_process_place.rs`)

**State Flow:** Zustand store → Tauri command → `update_settings` in the core, under its lock → `settings_store.json` through `danywhere-storage`'s `settings_disk`

### Technology Stack

**Core Libraries:**

- `transcribe-cpp` - Local speech recognition (Whisper, Parakeet, Moonshine, SenseVoice, etc.; GGML/GGUF) with GPU acceleration
- `handy-recorder` - Microphone capture: device selection, resampling to 16 kHz, failure detection
- `earshot` (pure Rust, the factory's) / `transcribe-cpp` (Silero VAD v6, CPU-only, in-process; the way back) - Voice Activity Detection
- `handy-keys` - Global keyboard shortcuts
- `rodio` - Audio playback for feedback sounds
- `rusqlite` - The History database
- Sharplight (.NET, in the helper `src-llm-host/`) - Runs the local post-processing model; the app talks to the helper over HTTP on `127.0.0.1`
- Sharplight (.NET, a newer state in the helper `src-live-host/`, pinned by `src-live-host/sharplight.lock`) - Runs the streaming speech model of the live preview beside any speech model, in a second process the dictation's own model where `recognition_through_sharplight` or `whisper_through_sharplight` hands it over, and in a third the spoken-language identifier for Auto; the app talks to the helper over its standard input and output
- Sharplight's C API through its Rust bindings (in the worker `src-speech-worker/`, a trial, pinned by `src-speech-worker/sharplight.lock`) - Runs the same speech models in that helper's place where the setting `speech_worker_in_rust` asks for it and a build has the worker

### Application Flow

1. **Initialization:** the app loads and migrates the settings, starts the managers and registers the shortcuts; the main window stays hidden with `start_hidden` or `--start-hidden`.
2. **First run:** onboarding asks for the spoken languages, then where speech becomes text: on DanyWhere's server, which needs a sign-in and no download, or on this computer, which needs a speech model (`src/components/onboarding/onboardingStore.ts` has the steps, `src/components/onboarding/serverWay.ts` the choice's rules and which of the server's models writes the languages, by the server's map speech-models.json, `src-tauri/crates/danywhere-core/src/speech_model_map.rs`). The model is downloaded when the user clicks for it, here or later under Models. Downloads come from DanyWhere's own server (`own_server` in `src-tauri/crates/danywhere-core/src/model_selection.toml`), then from the mirror named there, then from Hugging Face, into the `models` folder of the app's data; the local post-processing models from that server, then from Hugging Face (`src-tauri/src/local_llm/catalog.rs`). Once the chosen model is on disk, the setup downloads the live preview's model too wherever the preview can run (`src/components/onboarding/previewModelAlong.ts`). Onboarding recommends Whisper large-v3-turbo for every language choice it speaks (`src/lib/models/offerPicks.ts`). The list of models is `src-tauri/crates/danywhere-core/src/catalog/catalog.json`, a copy that `bun run sync:catalog` takes from the `@handy-computer/models` package.
3. **Recording:** a start shortcut (toggle or hold) starts the recorder; voice activity detection leaves out the silence. With the Live overlay, a streaming model shows the words while the recording runs; with the profile's setting `live_preview_beside_model` (on out of the box), the preview's model in the helper `danywhere-live-host` shows them beside any other model once it is downloaded.
4. **Transcription:** the transcription manager runs the selected model in the engine's worker process, or, with the setting `recognition_through_sharplight` and a model of the core's table or with `whisper_through_sharplight` and a Whisper model, in the helper `danywhere-live-host`; the worker runs whatever the helper can't. A DanyWhere server that is set and offers the model runs it before either.
5. **Post-processing (optional, per profile):** an LLM provider, or the local model through the helper `danywhere-llm-host`, reworks the text with the profile's prompts, a spoken instruction or the selected text as context. A DanyWhere server that is set does it instead where the setting `server_post_processing` says so.
6. **Output:** the shortcut that ended the dictation decides what follows the text (such as Enter). With Accessibility the text is pasted into the application in front; without it, on macOS, it waits for the input method or the "Insert Last Dictation" service (`src-tauri/crates/danywhere-core/src/delivery.rs`). Every dictation goes to History.

### Settings System

- The settings model, its factory defaults and migrations are in `src-tauri/crates/danywhere-core/src/settings/`. Most values exist once as a default and, per profile, as the profile's own value (`src-tauri/crates/danywhere-core/src/profile_layers.rs`); a profile can follow the application in front.
- `src-tauri/src/settings_store.rs` keeps them in `settings_store.json` in the app's data folder through `danywhere-storage`'s `settings_disk`: written atomically, with backups in `settings-backups` beside it; a file that can't be read is set aside, never overwritten. Every change goes through `update_settings` (rule 2 above).
- The frontend reads and changes them through commands (`src-tauri/src/commands/app_settings.rs`, `src-tauri/src/commands/profile_values.rs`) and holds them in `src/stores/settingsStore.ts`.

### Single Instance Architecture

The app enforces single instance behavior — launching when already running brings the settings window to front rather than creating a new process. Remote control flags (`--toggle-transcription`, etc.) work by launching a second instance that sends args to the running instance via `tauri_plugin_single_instance`, then exits.

## Error notices

`notices::raise` is the one way to report a failure that happens while the user isn't looking at the settings window. Don't add a new event, toast or overlay state for one. A new error should take a few lines and need no new UI.

**Adding a new error:**

1. Add a `NoticeCode` in `src-tauri/crates/danywhere-core/src/notices.rs`, with its level in `NoticeCode::level` and its title in `NoticeCode::tray_title`. **Error** means nothing came out, or DanyWhere can't do its job. **Warning** means the user got a result, but not the one they set up.
2. Add the title as `errors.<name>Title` in `src/i18n/locales/en/translation.json`, in Title Case and using the app's terms, then add the key to the other locales (`bun run check:translations` fails otherwise). The `Title` suffix is what makes `src-tauri/build.rs` give the tray `strings.<name>_title`. A dictation title has to fit the overlay pill, at most 215px of 12px text.
3. Map the code to its title and optional explanation in `NOTICE_DISPLAY` in `src/lib/notices.ts`. TypeScript won't compile until you do.
4. Call `notices::raise` where the failure happens, and regenerate `src/bindings.ts` by running the app in debug:

```rust
notices::raise(
    &AppSide::of(app),
    Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation),
);
```

**Rules:**

- Rust sends codes, never display strings. Use `with_detail` for what only Rust knows, such as a model name or a raw error.
- DanyWhere keeps one notice per `NoticeSource`, and a newer one replaces it. A notice ends when its source next succeeds or when the user dismisses it in the footer. When a source next succeeds, call `notices::clear` before raising anything about that session, or the clear wipes the session's own notice.
- A message from the frontend goes through `notify` in `stores/noticeStore.ts`, the app's only toast. Without a `key` it's a click's result and ends with its pop-up, such as a failed copy. With one it stays in the footer until dismissed or cleared, such as a file DanyWhere can't read. It's text the frontend already translated, so it needs no `NoticeCode`, and it doesn't show in the tray.
- A dictation notice replaces the overlay, so call `raise` instead of hiding the overlay. If a newer session owns the overlay by then, call `raise_without_overlay`.
- A raised notice pops up in the window as a toast. Its X dismisses the notice; otherwise the toast times out and the notice stays in the tray and footer, where the user can bring it back up. During onboarding it pops up below the top bar, and the footer lists it once onboarding ends. Only dictation notices show on the overlay.

## Internationalization (i18n)

All user-facing strings must use i18next translations. ESLint enforces this (no hardcoded strings in JSX).

**Adding new text:**

1. Add key to `src/i18n/locales/en/translation.json`
2. Use in component: `const { t } = useTranslation(); t('key.path')`

**File structure:**

```
src/i18n/
├── index.ts           # i18n setup
├── languages.ts       # Language metadata
└── locales/
    ├── en/translation.json  # English (source)
    ├── de/, es/, fr/, ja/, ru/, zh/, ...
    └── ...
```

For translation contribution guidelines, see [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Component tests

Settings pages and other components are tested in a DOM (happy-dom) with `@testing-library/react`, without the app or a window. Use them for what a user sees and clicks: texts, state lines, names instead of ids, which command a click sends, where a jump goes. Logic that needs no component stays a standalone `*.test.ts` script (run with `bun <file>`).

```bash
bun run test:components            # every *.test.tsx under src/
bun test ProfileOverview           # files whose path contains the filter
```

**Writing one:** name it `<Component>.test.tsx` next to the component and use `bun:test` (`describe`, `test`, `expect`). The preload `src/test/setup.ts` (from `bunfig.toml`) gives every file a DOM and resets everything after each test.

- `renderPage(ui, { settings, scope, acceptWrites })` (`src/test/render.tsx`) renders with settings in the store and as `get_app_settings` answers them; `scope` is `DEFAULTS_SCOPE` or `{ kind: "profile", id }`; `acceptWrites` lets `set_profile_value` change what the next refresh reads. `press(element)` and `pressKeys("ControlLeft", "KeyE")` click and type and let what they start finish inside `act`. `raisedNotices()` lists the toasts raised with `notify`.
- `settingsWith({ defaults, profiles, app })` (`src/test/fixtures.ts`) builds layered settings: the defaults' values, each profile with its own fields (`own`) and entries (`ownEntries`). Use realistic ids (`profile_1795300000001`, `end_1795307930035`) so a leaked id shows.
- `visibleText()`, `isVisible(element)` and `rawTextIn()` (`src/test/visible.ts`) read only what the markup shows (happy-dom applies no stylesheet, so `hidden`, `aria-hidden` and the `hidden` attribute count as hidden). `rawTextIn()` lists every readable text, tooltips and labels included, that holds an unfilled `{{placeholder}}`, a translation key or an internal id; expect it to be `[]`.
- The texts are the real English locale (`src/test/i18n.ts`); `switchTestLanguage("de")` switches for one test.

**How `src/bindings.ts` is replaced:** `src/test/bindings-mock.ts` stands in for it (`mock.module` in the preload). Every command of the real `src/bindings.ts` exists, records its call and answers with a default by its return type (`{ status: "ok", data: [] }` for a list, `false`, `null`, …). In a test, `mockCommand("setProfileValue", async () => err("end-key-last"))` sets an answer, `callsOf("resetProfileEntry")` gives the arguments of each call, `emitEvent("noticesChanged", payload)` sends an event. Tauri plugins stay real; their IPC goes to Tauri's `mockIPC` (`src/test/tauri-mock.ts`: `mockIpc("plugin:dialog|open", …)`, `ipcCalls()`), and `setOsType("linux")` changes what `@tauri-apps/plugin-os` reports (macOS by default). A module that needs Vite's `import.meta.glob` gets a stand-in in the preload, as `src/i18n/index.ts` and the release notes do.

## Code Style

**Rust:**

- Run `cargo fmt` and `cargo clippy` before committing
- Handle errors explicitly (avoid unwrap in production)
- Use descriptive names, add doc comments for public APIs

**TypeScript/React:**

- Strict TypeScript, avoid `any` types
- Functional components with hooks
- Tailwind CSS for styling
- Path aliases: `@/` → `./src/`

## CLI Parameters

DanyWhere supports command-line parameters on all platforms for integration with scripts, window managers, and autostart configurations.

**Implementation:** `src-tauri/src/cli.rs` (definitions), `src-tauri/src/main.rs` (parsing), `src-tauri/src/lib.rs` (applying), `src-tauri/src/signal_handle.rs` (shared logic), `src-tauri/src/headless.rs` (the windowless one-shot)

**Remote control** (sent to the running instance, then the second process exits):

| Flag                     | Description                                  |
| ------------------------ | -------------------------------------------- |
| `--toggle-transcription` | Toggle recording on/off                      |
| `--toggle-post-process`  | Toggle recording with post-processing on/off |
| `--cancel`               | Cancel the current operation                 |

**Launch options:**

| Flag             | Description                                                |
| ---------------- | ---------------------------------------------------------- |
| `--start-hidden` | Launch without showing the main window (tray icon visible) |
| `--no-tray`      | Launch without system tray (closing window quits the app)  |
| `--debug`        | Enable debug mode with verbose (Trace) logging             |

**Headless one-shot** (no window; runs as its own instance even when the app is open, prints the result on stdout and logs on stderr, exits 0 on success, 1 on a runtime failure, 2 on bad input):

| Flag                            | Description                                                                                                                  |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `-f`, `--transcribe-file <WAV>` | Transcribe a 16 kHz mono WAV through the app's batch path and exit (no microphone, no download: the model must be installed) |
| `--stream-file <WAV>`           | Stream a 16 kHz mono WAV through a dictation's live path in 32 ms frames at a recording's pace, end it as a dictation ends   |
| `--model <ID>`                  | The model for `--transcribe-file` or `--stream-file` (default: the selected one)                                             |
| `--device-index <N>`            | The compute device for `--transcribe-file`, by its index in transcribe.cpp's part of `--list-devices` (transcribe.cpp only)  |
| `--engine <ENGINE>`             | Who recognizes the file: `worker` (transcribe.cpp) or `sharplight`, whatever the setting and the table say                   |
| `--language <CODE>`             | The language of the file's runs (`de`, `en`, `auto`), over the stored one                                                    |
| `--repeat <N>`                  | Transcribe or stream N times; `best_ms` and `best_after_last_frame_ms` report the fastest run                                |
| `--json`                        | Print the results of `--transcribe-file`, `--stream-file` and `--list-models` as JSON                                        |
| `--list-devices`                | List the speech helper's compute devices, then transcribe.cpp's, with their indices, and exit                                |
| `--list-models`                 | List the available models with their ids and exit                                                                            |

`--engine` is for measuring one engine against the other. The result of `--transcribe-file` names the engine that held the model in the end (`engine` in the JSON, `engine=` in the text line): `worker` although `sharplight` was asked for means the helper wasn't there or failed, and the log says why. The JSON also gives the language the runs were set up with (`language`, `null` when the model detects it itself, and `language_source`) and `cut_short` (`repetition` or `limit` when the model stopped before the end of the audio). `--stream-file` is for a model whose own stream writes the text: its result names, per run, the engine whose stream wrote the text (`streamed_by`; `null` when no stream gave one and the recording was run as a whole) the time from the last frame to the text (`after_last_frame_ms`), and the seconds of audio handed over when the model's own stream first showed text, in the worker or in the helper (`first_text_after_audio_s`; `null` when it showed none); every sample goes, without voice activity detection.

**Signals (macOS and Linux):** `SIGUSR2` toggles recording like `--toggle-transcription`. On macOS `SIGUSR1` toggles recording with post-processing; on Linux it is left to WebKitGTK's garbage collector, so use `--toggle-post-process` there.

**Key design decisions:**

- CLI flags are runtime-only overrides — they do NOT modify persisted settings
- Remote control flags work via `tauri_plugin_single_instance`: second instance sends args, then exits
- `send_transcription_input()` in `src-tauri/src/signal_handle.rs` is shared between signal handlers and CLI

## Debug Mode

Access debug features: `Cmd+Shift+D` (macOS) or `Ctrl+Shift+D` (Windows/Linux)

## Platform Notes

- **macOS**: Metal acceleration. Accessibility lets DanyWhere watch the keyboard (handy-keys) and paste; "Continue without Accessibility" in onboarding switches to Tauri's shortcut plugin, and the text then waits for the input method or the "Insert Last Dictation" service (`src-tauri/crates/danywhere-core/src/accessibility_choice.rs`)
- **Windows**: Vulkan acceleration, code signing. Implicit Vulkan layers (overlays, capture hooks) are disabled for the DanyWhere process via `VK_LOADER_LAYERS_DISABLE=~implicit~` set in `src-tauri/src/main.rs`; opt out with `DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS=1` or by setting `VK_LOADER_LAYERS_DISABLE` yourself
- **Linux**: OpenBLAS + Vulkan, limited Wayland support, overlay uses GTK layer shell (disable with `DANYWHERE_NO_GTK_LAYER_SHELL=1`). The factory overlay follows what `setup` finds: "Live" where the overlay shows through the layer shell, "None" where it would be an ordinary window (`overlay::layer_shell_found`, `SystemFacts::overlay_layer_shell`, `src-tauri/crates/danywhere-core/src/overlay_look.rs`); for that, Linux hands the settings' facts over at the start of `setup` instead of the start of `run`
- **Nix/NixOS**: the Nix package sets `DANYWHERE_DISABLE_UPDATER=1` to force-disable the self-updater at runtime without touching the persisted setting (self-update can't work against an immutable `/nix/store`)
- **Test builds (Dev, NoAX)**: started with `DANYWHERE_TEST_AUDIO_FILE=<absolute path>` (e.g. `open -g --env DANYWHERE_TEST_AUDIO_FILE=/path/to/dictation.wav "DanyWhere Dev.app"`), every recording plays that file at real-time pace instead of opening the microphone, so scripted checks need neither the microphone nor a quiet room (`danywhere_core::test_audio`, `danywhere_audio::test_audio`). A file that can't be read makes every recording fail rather than fall back to the microphone. Only the test builds' bundle identifiers honour it; the release ignores it
- **Environment variables** are named `DANYWHERE_*`. Up to 0.6.2 they were `HANDY_*`; `utils::env_var_os` and `utils::env_flag_enabled` read the new name and fall back to the old one, and a test fails on code that reads a `HANDY_*` name directly. `DANYWHERE_LLM_HOST`, `DANYWHERE_LIVE_HOST` and `DANYWHERE_SPEECH_WORKER` each name a program to try in a development build, before the one inside the app: the local model's helper, the speech helper and the speech worker in Rust (see [BUILD.md](BUILD.md))

## Troubleshooting

For users, the manual's troubleshooting chapters (`docs/manual/src/content/docs/troubleshooting/`, linked from the app through `MANUAL_PAGES` in `src/lib/manual.ts`); for known limitations and technical workarounds, [docs/troubleshooting/README.md](docs/troubleshooting/README.md). Don't link Handy's documentation for DanyWhere questions: it describes a different app.

## GitHub workflow for AI coding assistants

This repository is DanyWhere, an independent project that began as a fork of [Handy](https://github.com/cjpais/Handy). Its contribution rules are its own; issues, pull requests and translations for DanyWhere go here, not to Handy.

- **Opening a PR or issue here:** read [`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md) or the matching template in [`.github/ISSUE_TEMPLATE/`](.github/ISSUE_TEMPLATE/) and fill in every section; tick the AI-assistance box when it applies.
- **Before a pull request:** see [CONTRIBUTING.md](CONTRIBUTING.md) for the checks to run.
- **Translations:** see [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

**Commits:** Use conventional commit prefixes (`feat:`, `fix:`, `docs:`, `refactor:`, `chore:`). Focus the message on _why_, not _what_.
