# Notices for the User

Read this before you add or change an error or a warning the user sees. The first item also describes History's versions and search (`history_versions.rs`, `history_search.rs`).

#### Core (`src-tauri/crates/danywhere-core/src/`)

- `notices.rs` - errors and warnings for the user (see [Error notices](#error-notices)); `history_versions.rs`, `history_search.rs` - History's versions and search; History's choice "Profile" goes by the id of the profile an entry's dictation ended in (`ProfileFilter`, `DictationRecord::profile`), never one a later post-processing ran in, and the database applies it as it applies the "same app" filter, through an index on the profile's id, since the column lies behind a post-processing's whole request (`src-tauri/crates/danywhere-storage/src/history_query.rs`, `create_profile_index`, whose `known_profiles` lists the profiles the entries name; an index that can't be made is only logged, since every query is right without it, and the next start tries again); the window names those the settings no longer have as deleted (`src/components/settings/history/profileChoice.ts`); a chain of kept steps (`VersionStep::replaced`) keeps each way a request took once, at the first time, with every earlier dictation any of its requests took (`history_versions/replaced.rs`, `compact`), and a stack stored deeper than serde_json's 128 levels by a build before is read again on a thread of its own and comes back compacted (`history_versions/deep.rs`); a version's step also says what a DanyWhere server had to do with it while one was set (`VersionStep::server`: the server computed the step, or why this computer did, whether what the step was made from reached the server, and for a post-processing whether the job carried the profile's API key there, `with_key`: a job to hand on that went out, handed on or not). For a transcription, `src-tauri/crates/danywhere-transcription/src/transcription/recognition.rs` says it of every run, the runs' sum goes along in `Transcription::server`, and a preview that ran in the server counts as audio sent; for a post-processing, `src-tauri/src/actions/on_server.rs` says it of the job (`AiStepDetails::server`)

### Frontend Structure (src/)

- `lib/notices.ts` - Maps each notice code to its text
- `stores/noticeStore.ts` - The one place notices are handled: what's active and what's on screen
- `components/notices/NoticePanel.tsx` - The one place notices are drawn, as a toast or the full list

## Error notices

`notices::raise` is the one way to report a failure that happens while the user isn't looking at the settings window. Don't add a new event, toast or overlay state for one. A new error should take a few lines and need no new UI.

**Adding a new error:**

1. Add a `NoticeCode` in `src-tauri/crates/danywhere-core/src/notices.rs`, with its level in `NoticeCode::level` and its title in `NoticeCode::tray_title`. **Error** means nothing came out, or DanyWhere can't do its job. **Warning** means the user got a result, but not the one they set up. Sort it in `NoticeCode::cause` too: `Person` where the person can put it right (a microphone, a key, a model, a server that is away, a field that takes no text) or nothing is wrong, `App` where it is DanyWhere's fault and the person can do nothing about it; only the latter offers "Report a Problem…" in the notice's panel (`src/components/notices/NoticePanel.tsx`), which opens the page About's preview asked for that notice by its code and source (`get_problem_report`'s `asked`, `notices::for_report_asked`, which names a notice only where the last raising of its code and source was `App`), never its detail, and never on the overlay or in the tray. Where one code covers failures of both kinds, the raising site says what happened with `Notice::with_origin` (`NoticeOrigin`: the microphone or the recorder for `RecordingFailed` and `RecordingInterrupted`, by the recorder's `ErrorKind`, `danywhere-audio`'s `fault_of_failure`; DanyWhere's own way of pressing keys for `PasteFailed`, by the typed error `insertion::InsertError`'s `ours`, which stays the person's where an earlier way failed for a reason of theirs, `InsertError::of_ways`; a speech model that isn't there, `speech_failure::ModelMissing`, for the transcription codes, by the error's kind and never its words, `speech_failure::notice_origin`), and `cause` alone sorts it. A failure of the shortcuts the window asked for comes as `ShortcutsFailure`, whose kind says whose it is (a thread not in time and a keyboard the system keeps from DanyWhere are the person's). `NoticeCode::ALL` is made from the enum's own list (`enum_with_all!`), so it can't miss a code.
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
- A message from the frontend goes through `notify` in `stores/noticeStore.ts`, the app's only toast. Without a `key` it's a click's result and ends with its pop-up, such as a failed copy. With one it stays in the footer until dismissed or cleared, such as a file DanyWhere can't read. It's text the frontend already translated, so it needs no `NoticeCode`, and it doesn't show in the tray. Its `cause` is required: `"person"`, or `{ app: <WindowFault> }` for a fault of the app only the window sees (a command that failed or broke off without a reason the person can act on), whose panel then offers "Report a Problem…" for that fault by its name in the core (`notices::WindowFault`), never its detail.
- A dictation notice replaces the overlay, so call `raise` instead of hiding the overlay. If a newer session owns the overlay by then, call `raise_without_overlay`.
- A raised notice pops up as a toast, in one window: the one in front, else the main one. Its X dismisses the notice; otherwise the toast times out and the notice stays in the tray and footer, where the user can bring it back up. During onboarding it pops up below the top bar, and the footer lists it once onboarding ends. Only dictation notices show on the overlay.
