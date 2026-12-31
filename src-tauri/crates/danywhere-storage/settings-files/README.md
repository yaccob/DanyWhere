# Old settings files

One settings file per settings model since 0.8.0, as that version wrote
it, with every value set to something other than its default. The tests
in `src-tauri/crates/danywhere-storage/src/settings_disk/old_files.rs`
open each one as the app opens its file at the start, on Linux in each
of three sessions (see [The system](#the-system)), and check that
nothing a person set is lost:

- every value is where it was, with the value it had, unless the folder's
  `today.json` says where it went, what it is now or why it is gone; a
  value that silently got its default is named with its full path;
- no value of a file equals its version's default, except those in
  `kept-defaults.json`, each with its reason;
- what the app writes after opening a file reads the same when it is
  opened again, and nothing is set aside or salvaged on the way;
- an installation keeps its start, hold, end and instruction shortcuts
  and the keys of the whole app's shortcuts (`bindings`), both as the
  version's factory left them (`defaults.json`) and as the person set
  them (the file), unless `today.json` moves a shortcut, says why it is
  gone or names what the start makes of it (`factory` for the factory's
  keys, `changed` for the file's);
- the settings model is still the newest file's (`model.txt`); a change
  of a comment or of code doesn't count.

They read only these folders: no network, no older checkout, no git
history.

## The versions

Versions with the same model share one file, named after the first of
them. The model is the types of `AppSettings` as `model.rs`
(`src-tauri/crates/danywhere-storage/src/settings_disk/old_files/model.rs`)
writes them, without doc comments.

| Version             | Release commit               | What changed in the settings model                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | File     |
| ------------------- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| 0.8.0               | 4020b18e                     | (the start)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | `0.8.0`  |
| 0.9.0, 0.9.1, 0.9.2 | 342118a1, 994604a8, 2eb7a2f1 | nothing                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `0.8.0`  |
| 0.9.3               | d119cf0d                     | added: an end shortcut's `post_processes`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | `0.9.3`  |
| 0.9.4               | 5ae3e363                     | nothing                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `0.9.3`  |
| 0.9.5               | 4fe35533                     | added: `live_preview_beside_model` (also a profile value), `server_address`, `server_access_key`, the trial switches `recognition_through_sharplight`, `whisper_through_sharplight`, `speech_worker_in_rust`                                                                                                                                                                                                                                                                                                                                                                                                                                                           | `0.9.5`  |
| 0.9.6               | 1cdb4303                     | added: `server_enabled`, `server_post_processing`, `server_post_processing_fallback`, the context's `scope` (`dictation_context.scope`, a profile's `context_scope`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | `0.9.6`  |
| 0.9.7               | 03867b34                     | added: `server_kind`, `sharplight_address`, `sharplight_access_key`, `server_post_processing_chosen`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | `0.9.7`  |
| 0.9.8               | 7c45fb96                     | added: `server_model_switch_due`, `server_offer_seen`, `remove_models_on_server`, an end shortcut's `prompt_id`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | `0.9.8`  |
| 0.9.9               | 2c49d074                     | nothing                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `0.9.8`  |
| 0.9.10              | 45dc62a6                     | added: `forward_typed_keys`, `server_only_offer_seen`, `recognition_stage_c_applied`; removed: `transcribe_gpu_device`, and the variant `gpu` of `transcribe_accelerator` (read as `auto`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | `0.9.10` |
| 0.10.0              | a50fe7e7                     | removed: `vad_backend`, `recognition_through_sharplight`, `whisper_through_sharplight`, `speech_worker_in_rust`, `recognition_stage_c_applied`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | `0.10.0` |
| 0.10.1              | 4950a8fa                     | nothing                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `0.10.0` |
| 0.11.0              | 5f9d166d                     | added: an end shortcut's `send_collected_context`, `raise_microphone_level` (also a profile value), `too_short_hold_told`, `elevated_programs_told`, `server_post_processing_choices`, `post_process_request_id`                                                                                                                                                                                                                                                                                                                                                                                                                                                       | `0.11.0` |
| 0.11.1              | fa0da1fc                     | nothing                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `0.11.0` |
| after 0.11.1        | —                            | added: `update_checks` (replaces `update_checks_enabled`: on `daily`, off `never`), `update_notice`, `news_after_update` (replaces `show_whats_new_on_update`, with its value); the two switches are still written beside them, for an older version, and read only where the new settings are missing; `speech_models_chosen_by_person`; `workflow` (also a profile value; kept beside the settings in workflows.json too, made from the four key lists, which stay in the file); `history_keep_for`; `start_page`, `last_shown_page`, `last_shown_manual`, `last_shown_editor`; `show_in_dock`, `keeps_running_told`; `window_zoom`; removed: `experimental_enabled` | `0.12.0` |
| after 0.12.0        | —                            | added: a profile's `came_from`, `gone` beside `own` and `off` of its `own_entries`; `signed_in_server`, `speech_model_places_known`, a workflow's exit's `more_keys`; removed: `forward_typed_keys` (a step of the workflows, schema 6)                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | `0.13.0` |

No field was renamed or moved since 0.8.0. A release's commit is the one
its tag `danywhere-v<version>` names in the public repository
(github.com/yaccob/DanyWhere); this repository has the commits, not the
tags, so `check-all.sh` names each by its full hash. A release's folder is
made from that commit, never from a state of main before or after it: main
may already hold what only the next release brings (a shortcut, a factory
key), and a file made from it would test a migration from a version nobody
has. A model of main that no release has yet stands under the version it
is expected to ship in, made from main (`make.sh HEAD <version>`); once
that release is out, its folder is made again from the release commit
(should the release get another number, rename the folder first).

## A folder

- `settings_store.json` - the file, as the app keeps it (the settings
  under the key `settings`).
- `defaults.json` - the factory settings of the same version, for the
  test that no value is left at its default.
- `model.txt` - the version's settings model. A field that `AppSettings`
  leaves out of the bindings (`#[specta(skip)]`, the workflow) counts as
  well: `AppSettings.<field>` lines and the types they name. Every such
  field is listed in `skipped_fields` of the core.
- `today.json` - what became of the file's values today:
  - `gone`: a path whose value has no place any more, with the reason;
  - `changed`: a path whose value is another one today (`now`), with the
    reason (`why`);
  - `moved`: a path whose value lies at another path today;
  - `salvaged`: why the file may not read as today's settings as a whole
    (none does so far);
  - `factory`: what a start makes of a key of the whole app's shortcuts
    of the version's factory installation (`defaults.json`,
    `/bindings/<id>/current_binding`), as `changed` says it; it is checked
    also for a shortcut the version didn't have yet.

  An entry of `changed` or `factory` that holds in some sessions only
  names them in `on` (`x11`, `kde-wayland`, `gnome-wayland`); a value
  that differs by session is a list of such entries. In a session no
  entry names, the value must be where it was.

  A path names an entry of a list by its id
  (`/profiles/[profile_1795300000001]/name`) and the order of such a list
  as `#order`; `*` stands for any one step. An entry that names no value
  of the file fails the test, so the list stays true.

## How a file is made

Each file was made by its version's own settings code, from its release
commit, on Linux:

```bash
src-tauri/crates/danywhere-storage/settings-files/make.sh <commit> <folder>
# e.g.
src-tauri/crates/danywhere-storage/settings-files/make.sh 5f9d166dc 0.11.0
```

`check-all.sh` makes every folder anew from its release commit and
compares it with what is here: a version with a folder of its own must
give the folder's three files (the random `post_process_request_id` of
`defaults.json` left out), a version that shares one its `model.txt`.
It is started by hand, on Linux, and builds each version once
(`check-all.sh 0.10.1 0.11.0` checks only those):

```bash
CARGO_TARGET_DIR=/tmp/settings-files-target \
  src-tauri/crates/danywhere-storage/settings-files/check-all.sh
```

`make.sh` checks the commit out into a git worktree of its own, copies
`make_file.rs` and `model.rs` into it as an example of its danywhere-core
and runs that (`cargo run -p danywhere-core --example make_settings_file`;
`CARGO_TARGET_DIR` may point to a folder shared by all runs, which makes
the later ones fast). The program:

1. asks the version for its factory settings (`settings::load` of an
   empty file, as at a first start) and its model;
2. gives every value something else, by the model's types (a switch the
   other way, a number a little higher, another variant, a list with an
   entry more, an empty option filled) and, for values with a meaning, by
   its own rules (`special` in `make_file.rs`): speech models of the
   catalog, languages, made-up names ("Example Person"), keys
   (`test-key-1`), addresses under `example.invalid`, a path under
   `/opt/example`, a shortcut of its own for every binding, start, hold,
   end and instruction shortcut;
3. adds two profiles: "Example Writing" holds every value as its own and a
   word list of its own and is tied to `com.example.writer`; "Example
   Mail" holds every second value as its own and follows the defaults in
   the rest, tied to `org.example.mail`. "Example Writing" is in use;
4. stores that through the version's `settings::update`, then opens it
   with `settings::load` until it changes nothing more, as the next starts
   of that version would, and writes the three files.

The file is written as `{"settings": …}`, the shape every version reads,
not by the store plugin that wrote it up to 0.9.0.

Then write the folder's `today.json`: run the tests
(`cargo test -p danywhere-storage --lib old_files`), and for every value
they name, find out why it is not where it was. A value the person loses
is a bug to mend, not an entry.

## The system

The system matters: a version's factory shortcuts differ by system (on
macOS "Add to Context" has ⌃⇧C; on Linux up to 0.11.0, where no
selection could be read on request, the collected context's shortcuts
came without keys and "End Without Inserting" kept Alt+Shift+C), and the
migrations ask the system too: on Linux since the version after 0.11.0,
whether the session lets a request read the primary selection
(`context_keys::migrate`). Every folder is made on Linux, by the facts a
run without the app has (`make.sh` hands none over: the build's platform,
and a selection read as `selection_request::reads_on_request` says for
it, so a folder made from main since then is a session that reads).

The tests start each file as the app starts on Linux in three sessions
(`Session` in `old_files.rs`, the facts `setup` in
`src-tauri/src/lib.rs` hands over), whichever system they run on, each in
a process of its own, since the settings take the system's facts once per
process:

| Session         | Reads the primary selection | Layer shell |
| --------------- | --------------------------- | ----------- |
| `x11`           | yes                         | no          |
| `kde-wayland`   | yes (data-control)          | yes         |
| `gnome-wayland` | no                          | no          |

A failure names the session. What a macOS or Windows installation of a
version does is not tested by these files.

## When the settings model changes

`the_settings_model_is_the_newest_files` fails and shows the lines of the
model that changed. Commit the change, make the file of the version it
ships in (`make.sh HEAD <version>`; again for the same folder when the
model changes once more before that release), and write its
`today.json`. Once that release is out, make the folder again from its
release commit (`make.sh <release commit> <version>`), add the commit to
the table above and to `check-all.sh`, and look at its `today.json`
again.
