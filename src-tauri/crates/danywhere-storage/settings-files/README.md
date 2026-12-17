# Old settings files

One settings file per settings model since 0.8.0, as that version wrote
it, with every value set to something other than its default. The tests
in `src-tauri/crates/danywhere-storage/src/settings_disk/old_files.rs`
open each one as the app opens its file at the start and check that
nothing a person set is lost:

- every value is where it was, with the value it had, unless the folder's
  `today.json` says where it went, what it is now or why it is gone; a
  value that silently got its default is named with its full path;
- no value of a file equals its version's default, except those in
  `kept-defaults.json`, each with its reason;
- what the app writes after opening a file reads the same when it is
  opened again, and nothing is set aside or salvaged on the way;
- the settings model is still the newest file's (`model.txt`); a change
  of a comment or of code doesn't count.

They read only these folders: no network, no older checkout, no git
history.

## The versions

Versions with the same model share one file, named after the first of
them. The model is the types of `AppSettings` as `model.rs`
(`src-tauri/crates/danywhere-storage/src/settings_disk/old_files/model.rs`)
writes them, without doc comments.

| Version             | Commit that set it           | What changed in the settings model                                                                                                                                                                                                                                                                                                       | File     |
| ------------------- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| 0.8.0               | 4020b18e                     | (the start)                                                                                                                                                                                                                                                                                                                              | `0.8.0`  |
| 0.9.0, 0.9.1, 0.9.2 | 342118a1, 334422d5, e9def3c6 | nothing                                                                                                                                                                                                                                                                                                                                  | `0.8.0`  |
| 0.9.3               | 284c9a1a                     | added: an end shortcut's `post_processes`                                                                                                                                                                                                                                                                                                | `0.9.3`  |
| 0.9.4               | a3506bfa                     | nothing                                                                                                                                                                                                                                                                                                                                  | `0.9.3`  |
| 0.9.5               | 99100867                     | added: `live_preview_beside_model` (also a profile value), `server_address`, `server_access_key`, the trial switches `recognition_through_sharplight`, `whisper_through_sharplight`, `speech_worker_in_rust`                                                                                                                             | `0.9.5`  |
| 0.9.6               | 1cdb4303                     | added: `server_enabled`, `server_post_processing`, `server_post_processing_fallback`, the context's `scope` (`dictation_context.scope`, a profile's `context_scope`)                                                                                                                                                                     | `0.9.6`  |
| 0.9.7               | a2ffd667                     | added: `server_kind`, `sharplight_address`, `sharplight_access_key`                                                                                                                                                                                                                                                                      | `0.9.7`  |
| 0.9.8               | 31ae7b17                     | added: `server_model_switch_due`, `server_offer_seen`, `server_post_processing_chosen`, `remove_models_on_server`, an end shortcut's `prompt_id`                                                                                                                                                                                         | `0.9.8`  |
| 0.9.9               | a70bcca5                     | nothing                                                                                                                                                                                                                                                                                                                                  | `0.9.8`  |
| 0.9.10              | b66b2201                     | added: `forward_typed_keys`, `server_only_offer_seen`, `recognition_stage_c_applied`; removed: `transcribe_gpu_device`, and the variant `gpu` of `transcribe_accelerator` (read as `auto`)                                                                                                                                               | `0.9.10` |
| 0.10.0              | a1ab97a3                     | removed: `vad_backend`, `recognition_through_sharplight`, `whisper_through_sharplight`, `speech_worker_in_rust`, `recognition_stage_c_applied`                                                                                                                                                                                           | `0.10.0` |
| 0.10.1              | 5a8268a0                     | nothing                                                                                                                                                                                                                                                                                                                                  | `0.10.0` |
| 0.11.0              | db47d5ea                     | added: an end shortcut's `send_collected_context`, `raise_microphone_level` (also a profile value), `too_short_hold_told`, `elevated_programs_told`, `server_post_processing_choices`, `post_process_request_id`                                                                                                                         | `0.11.0` |
| after 0.11.0        | —                            | added: `update_checks` (replaces `update_checks_enabled`: on `daily`, off `never`), `update_notice`, `news_after_update` (replaces `show_whats_new_on_update`, with its value); the two switches are still written beside them, for an older version, and read only where the new settings are missing; `speech_models_chosen_by_person` | `0.11.1` |

No field was renamed or moved since 0.8.0. The repository has no tags;
the commits are those that set `version` in `src-tauri/tauri.conf.json`.
A model of main that no release has yet stands under the version it is
expected to ship in; should that release get another number, rename the
folder.

## A folder

- `settings_store.json` - the file, as the app keeps it (the settings
  under the key `settings`).
- `defaults.json` - the factory settings of the same version, for the
  test that no value is left at its default.
- `model.txt` - the version's settings model.
- `today.json` - what became of the file's values today:
  - `gone`: a path whose value has no place any more, with the reason;
  - `changed`: a path whose value is another one today (`now`), with the
    reason (`why`);
  - `moved`: a path whose value lies at another path today;
  - `salvaged`: why the file may not read as today's settings as a whole
    (none does so far).

  A path names an entry of a list by its id
  (`/profiles/[profile_1795300000001]/name`) and the order of such a list
  as `#order`; `*` stands for any one step. An entry that names no value
  of the file fails the test, so the list stays true.

## How a file is made

Each file was made by its version's own settings code, on Linux:

```bash
src-tauri/crates/danywhere-storage/settings-files/make.sh <commit> <folder>
# e.g.
src-tauri/crates/danywhere-storage/settings-files/make.sh 5a8268a0 0.10.0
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

## When the settings model changes

`the_settings_model_is_the_newest_files` fails and shows the lines of the
model that changed. Commit the change, make the file of the version it
ships in (`make.sh HEAD <version>`; again for the same folder when the
model changes once more before that release), and write its
`today.json`.
