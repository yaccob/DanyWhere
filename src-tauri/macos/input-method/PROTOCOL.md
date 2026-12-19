# DanyWhere's input method: names, link and protocol

DanyWhere inserts dictations on macOS through an input method of its own once the user has added its input source in System Settings (Keyboard → Input Sources). The input method is a small Objective-C bundle (InputMethodKit) that ships inside the app and is copied to `~/Library/Input Methods` when the user sets it up. This file is the contract between the input method (this folder) and the app (`src-tauri/src/input_method/`).

## The rule

1. If the DanyWhere input source is added, DanyWhere inserts through it, with or without Accessibility, without the clipboard.
2. Else, with Accessibility, it pastes with ⌘V as before.
3. Else the text waits as before without Accessibility (the "Insert Last Dictation" service, ⌃⇧V).

Only setups without Accessibility are guided to add the source; with Accessibility it is offered in the settings. DanyWhere selects its source only while a dictation runs (and for "Paste Last"), with the keyboard layout that was in use before, and selects the previous source again afterwards. Dictations and "Paste Last" overlap (a recording starts while the previous dictation's text is still being inserted): each holds the source from its start until its text is in, and the previous source comes back only when the last hold ends.

## Names

For an app with bundle id `<app id>` and product name `<name>` (release `com.yaccob.danywhere` / `DanyWhere`, Dev `com.pais.handy.dev` / `DanyWhere Dev`, NoAX `com.pais.handy.noax` / `DanyWhere NoAX`):

| What                                                                                | Value                                                                                       |
| ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| Bundle file name                                                                    | `<name> Input.app`                                                                          |
| `CFBundleIdentifier` = `TISInputSourceID`                                           | `<app id>.inputmethod.DanyWhere` (macOS requires `.inputmethod.` in the id)                 |
| `CFBundleName`, `CFBundleDisplayName` (shown in the input menu and System Settings) | `<name>`                                                                                    |
| `InputMethodConnectionName`                                                         | `<input method id>_Connection`                                                              |
| `DanyWhereAppID` (custom Info.plist key)                                            | `<app id>`                                                                                  |
| `CFBundleVersion`, `CFBundleShortVersionString`                                     | the app's version                                                                           |
| `TISIntendedLanguage`                                                               | `en` (System Settings lists it under English; its search finds only languages)              |
| Place in the app                                                                    | `Contents/Helpers/<name> Input.app`, signed before the app is signed                        |
| Installed copy                                                                      | `~/Library/Input Methods/<name> Input.app`                                                  |
| Log of the input method                                                             | `~/Library/Logs/<app id>/input-method.log` (events only, never typed keys or inserted text) |

The app finds its bundled input method as the `*.app` in `Contents/Helpers` whose `DanyWhereAppID` equals the app's own bundle id. A build without one (plain `tauri build`, `cargo test`, Windows, Linux) has no input method: rule 1 never applies.

## Installing and updating

- **Setup** (the user clicks the button): copy the bundled input method to `~/Library/Input Methods/` (into a temporary name, then rename over the old one), remove `com.apple.quarantine` from the copy, `TISRegisterInputSource(<copy>)`, ask a running System Settings to quit and remove its own cache of input sources (`com.apple.Keyboard-Settings.extension/com.apple.IntlDataCache.le` and `….le.kbdx` in `confstr(_CS_DARWIN_USER_CACHE_DIR)`; it is not renewed when a source is registered, so the new one would be missing under "+"), then open System Settings at Keyboard (macOS 13 and later `x-apple.systempreferences:com.apple.Keyboard-Settings.extension`, before that `x-apple.systempreferences:com.apple.preference.keyboard?InputSources`). `TISEnableInputSource` is not called: macOS ignores it (tried 2026-11-23); the user adds the source.
- **Update** (at every app start): if an installed copy exists and its executable or `Info.plist` differ from the bundled one, ask the running input method to quit (`quit`, else terminate the process with its bundle id), replace the copy as above and register it again. Without an installed copy nothing is installed at start.
- **Added** means: `TISCreateInputSourceList({kTISPropertyInputSourceID: <input method id>}, false)` is not empty (only enabled sources are listed).
- **The applications' caches** (found 2026-11-29): every application keeps its own cache of the input sources, `com.apple.IntlDataCache.le` and `….le.kbdx` in `<_CS_DARWIN_USER_CACHE_DIR><bundle id>/`. One written before the source was added doesn't list the source, and that application then neither starts the input method nor gives it a text field (`insert` ends with `NotConnected` or `no_client`). macOS rebuilds a cache only when it is missing at the application's start. So, while the source is added, the app removes once per run (at startup, else at the first `begin` after the source was added) every application's cache whose `.kbdx` lacks the input method id, regular files only, never through a symbolic link (`input_method::app_caches`). An application launched before its cache was removed, or whose cache lacks the source when an insertion into it fails, needs one restart; the dictation's notice says so.

## The link

- A Unix domain stream socket. The **app listens**, the input method connects.
- Path: `~/Library/Application Support/<app id>/input-method.sock`; if that is longer than 103 bytes, `<_CS_DARWIN_USER_TEMP_DIR><app id>.input-method.sock`. The directory is `0700`, the socket `0600`. The app removes a stale file before binding and binds again if the file disappears while it runs (checked every 60 s).
- The input method connects at launch, on every `activateServer` while not connected, and every 2 s while its source is selected and it is not connected.
- **Both ends check the peer** before reading or writing anything else: the peer's audit token (`getsockopt(fd, SOL_LOCAL, LOCAL_PEERTOKEN, …)`) → `SecCodeCopyGuestWithAttributes` with `kSecGuestAttributeAudit` → `SecCodeCheckValidity` against the requirement `identifier "<expected id>" and certificate leaf = H"<SHA-1 of the checking side's own leaf certificate>"`. The app expects the bundled input method's id, the input method expects `DanyWhereAppID`. A side whose own code has no certificate (ad hoc, unsigned) accepts no peer. Release builds are signed with the Developer ID, Dev and NoAX with the self-signed "DanyWhere Local Signing"; app and input method are always signed with the same certificate.
- One connection at a time; a new verified connection replaces the old one. A write that fails or times out closes the connection, so a half-written line never merges with the next message.
- **On every (re)connection** the app sends the current `layout` and `restore` (both `null` when nothing is selected), and the input method sends `hello` and then `active` for the text field it has, if any. `restore` belongs to the connection that sent it: the input method applies it once when that connection breaks and then forgets it.

## Messages

Newline-delimited JSON objects in UTF-8, each with a `"type"`. Unknown types and unknown fields are ignored, so either side can be newer.

Input method → app:

| Message                                                              | When                                                                                           |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `{"type":"hello","version":"0.3.3","pid":123}`                       | first, right after connecting                                                                  |
| `{"type":"active","client":"com.apple.TextEdit"}`                    | a text field of that app now has the input method: of the fields activated (`activateServer`) and not yet deactivated, the one activated last of the application in front (NSWorkspace's `frontmostApplication`; any, where that can't be told), told on its `activateServer` or when its application comes to the front |
| `{"type":"inactive","client":"com.apple.TextEdit"}`                  | no field has the input method any more (its `deactivateServer`, its controller closed, or its application went to the back); names the application its `active` named. A `deactivateServer` of another field (IMK may activate the next field first) tells nothing |
| `{"type":"inserted","id":7,"ok":true,"client":"com.apple.TextEdit"}` | after `insert` succeeded                                                                       |
| `{"type":"inserted","id":7,"ok":false,"reason":"no_client"}`         | after `insert` failed; `reason` is `no_client` (no text field has the input method) or `error` |
| `{"type":"caught","id":9,"code":36,"mods":0}`                        | stage 2: a key it was told to catch was pressed                                                |
| `{"type":"held","id":9,"outcome":"released","client":"com.apple.TextEdit"}` | stage 2: how the hold of the key caught for `catch` 9 ended, or the answer to a `release` (below) |

App → input method:

| Message                                                                | What the input method does                                                                                                                                                                                                                                   |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `{"type":"insert","id":7,"text":"…"}`                                  | `[client insertText:text replacementRange:NSMakeRange(NSNotFound, 0)]` into the text field that has the input method (`active`), then answers `inserted`                                                                                                           |
| `{"type":"layout","source":"com.apple.keylayout.German"}`              | while its source is selected, typing uses this keyboard layout (`TISSetInputMethodKeyboardLayoutOverride`), applied now if active and on every `activateServer`; `"source":null` clears it                                                                   |
| `{"type":"restore","source":"com.apple.keylayout.German"}`             | if the link breaks while its own source is the current one, select this source (`TISSelectInputSource`); `null` clears it                                                                                                                                    |
| `{"type":"catch","id":9,"keys":[{"code":36,"mods":0}],"hold_ms":1500}` | stage 2: on the next key-down matching one of `keys` (key code and device-independent modifier flags; no auto-repeat) while it has a client, send `caught` and hold the key: wait up to `hold_ms` for `release`. `{"type":"catch","id":9,"keys":[]}` disarms |
| `{"type":"release","id":9,"text":"…"}`                                 | stage 2: insert `text`, then let the held key through (`handle` returns `NO`); answered with `held`. An empty `text` inserts nothing and lets the key through at once. Without `release` in time the key is swallowed (`YES`) and the text comes later with `insert`.                                                         |
| `{"type":"quit"}`                                                      | exit (the app replaces the bundle)                                                                                                                                                                                                                           |

Outside stage 2's `catch` the input method lets every key through unchanged (`handle` returns `NO`) and counts nothing.

**An `insert` without a text field waits** up to 0.5 s for the next `activateServer` before it answers `no_client`: the app sends it right after selecting the source, and macOS activates the input method for the focused field a moment later. A newer `insert` ends an older waiting one with `no_client`; a broken link drops a waiting one without inserting it.

**`inserted` with `ok:true` means the client took the text.** Some apps (Chromium, Electron) accept `insertText` even without a focused input field and drop the text; the input method can't tell.

**An `insert` the input method doesn't answer in time, or whose link breaks before the answer, may still have arrived.** The app then inserts it no other way and presses no "Append" keys (`InsertFailure::Unanswered`).

## Stage 2 (an end shortcut's own key after the text)

"Insert and send" without Accessibility: an end shortcut whose "Append" value presses exactly its own combination after the text (↩ with `{Enter}`, ⇧↩ with `{Shift+Enter}`, `danywhere_core::input_method_catch`) has the input method catch the person's press, hold it while the text is made, insert the text and let the very key through. With Accessibility nothing changes: DanyWhere presses the keys after the text itself. Without the input method, or for any other end, the keys after the text go nowhere, as before.

- **Arming** (`src-tauri/src/shortcut/input_method_keys.rs`): each pass of the shortcuts during a recording sends `catch` for those ends of the profile that applies now (the same keys again send nothing; after the recording an empty `catch` disarms). While a text field has the input method (`active`, until `inactive` or the link breaks), their combinations stay unregistered as system shortcuts, which would take the press before the input method sees it; without one they are registered as before, so the key still ends the recording. Each `active`, `inactive` and broken link has the shortcuts pass again while a recording runs.
- **Caught**: `caught` is the end shortcut's press and release, handed to the shortcut handler as a system shortcut's are. The key is held up to `hold_ms` (`input_method_catch::HOLD_MS`). A `caught` for an older `catch` whose key is still armed (the shortcuts passed and armed anew in between) is taken all the same, and its text released under that older id. A `caught` the app no longer takes (disarmed: the recording ended between the press and the app reading it) is answered at once with an empty `release`, so the key goes to the field as if nothing had been armed, instead of being held for `hold_ms` and swallowed.
- **Released**: the dictation's next `insert` becomes `release` of the caught key, with the same text (the dictation's and its "Append" text); `held` says how it ended. Only one key is caught at a time: a second caught key replaces the first, which is swallowed when its hold runs out.

`held`'s `outcome`:

| `outcome`       | The key                       | The text                                   | The app                                                                 |
| --------------- | ----------------------------- | ------------------------------------------ | ----------------------------------------------------------------------- |
| `released`      | went through after the text   | inserted into `client`'s field             | the dictation is in                                                     |
| `insert_failed` | swallowed (`reason`)          | not inserted                               | goes on as after a failed `insert`: never Enter without the dictation   |
| `timed_out`     | swallowed, sent at the timeout | not inserted                              | inserts the text with `insert`, without the key                         |
| `not_held`      | (none held: late or unknown)  | not inserted                               | inserts the text with `insert`, without the key                         |

The review of 2026-11-23 left three points open; settled 2026-12-19:

- **`release` has no answer.** It has: `held`, sent when the hold ends whatever ends it (`timed_out` at once, without waiting for a `release`), and `not_held` for a `release` that found no hold. A `release` without any answer in time, or whose link breaks first, may have inserted: the app inserts the text no other way (`InsertFailure::Unanswered`), as for `insert`.
- **An Enter held past the key repeat delay repeats.** The caught key's auto-repeats are swallowed (`handle` returns `YES`) until any other key-down, a fresh press of the same key included; a key held past the hold repeats into nothing.
- **`hold_ms` is capped at 10 000 ms and `mods` compares only Shift, Control, Option and Command.** Both stay. The application in front waits while a key is held, but not for ever: on the test stand (2026-12-19) TextEdit handled a key held 3 s itself, its line break before the text, which the input method inserted after it although its own log said text first, then key. So the app asks for `input_method_catch::HOLD_MS` (1500 ms, a first choice below that, until the stand measured where an application stops waiting); a text that takes longer goes in without the key, never after it. The test builds (Dev, NoAX) hold a caught key's text back by `DANYWHERE_TEST_RELEASE_DELAY_MS` milliseconds and hold the key itself `DANYWHERE_TEST_HOLD_MS` milliseconds in place of `HOLD_MS` (each at most 10 000) for that measurement; every other build never reads them (`input_method_catch::test_release_delay`, `test_hold_ms`). The input method's log says, for each held key, the field's length and caret when it was caught and whether they changed while it was held (an application that went on without it), when `handleEvent` gave the key back or swallowed it, and a press of the same key within a second after it went through; numbers only, never the text. The app catches only Return and Tab, alone or with Shift and Option, either side (2026-12-19, after a review): Cocoa may take ⌘ and ⌃ combinations as key equivalents before an input method sees them, so an end with Command or Control, on Fn or on another key is never caught and stays a system shortcut, until the test stand shows that ⌘↩, ⌃↩ and ⌃⇥ reach the input method. The input method itself still compares all four.

Found on the test stand (2026-12-19): an end key left to the input method was registered as a system shortcut again 46 ms later. The input method now tells `inactive` only for the field that has it (and when that field's controller closes without one). The second run showed TextEdit's own field really deactivated 46 ms after the recording's start, with no other field activated, and nothing activated it again until the insertion selected the source once more. Why is open: the input method's log now names the application in front and the selected source at every `activate`, `deactivate`, change of the source (`source: …`) and of the application in front (`front: …`), and at its start the HIToolbox settings for per-document input sources and the input source indicator, so the next stand run tells apart a source switched back from a field taken without one. Meanwhile the app brings a field lost during a recording whose end keys are armed back, once per `catch` (`InputMethod::keep_field`): it waits 250 ms for one to come by itself, selects its source again where another became current, and otherwise takes the activation round the insertion takes.

Also found there: with System Settings' Keyboard pane open behind TextEdit, the selection of the source activated both fields in the same instant, TextEdit's first, and the text went into the pane. The field that has the input method is now always one of the application in front. A field in a panel of another process than the application in front (Spotlight, a pane of System Settings, which is an extension process) is never one: without Accessibility a dictation there goes the way it goes without the input method.

Without Accessibility the factory ends of variant b that press a key (↩ with `{Enter}`, ⇧↩ with `{Shift+Enter}`) follow the input source (`end_keys::follow_input_method`): they stay where it is added, go where it isn't (as onboarding's "Continue without Accessibility" did before), and come back, or go, when it is added or removed later (looked at at the start and at each look of the settings at the input method's state).

An "Append" line break (`\n`) is text, not a key press: it goes in with the dictation's text through `insert` or `release`, with or without Accessibility; only the key presses of an "Append" value fall away without Accessibility.

Also settled: a `release` whose text the field refuses swallows the key (before, the key went through without the text and could send what the field held without the dictation). Keys the person types while a key is held wait in the application in front and arrive after it, so after the text and the key.
