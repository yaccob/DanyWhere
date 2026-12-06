## History shows the same details for every dictation

Every History entry now has the same details in the same places: its versions, how it was post-processed, a spoken instruction and what was sent.

- **Show what was sent** shows each request word for word, with DanyWhere's fixed frame and every tag that marks context, selection and the dictation, for every new post-processing step.
- **For every new dictation, History keeps** the profile, the shortcut that ended it, why a requested post-processing failed and the text exactly as it went into the app; **Show what was sent** shows that text even when nothing went to a provider.
- **✨ with an instruction of your own** works even when no prompt is active: the instruction then runs alone, and its result is added as a new version.
- Deleting an entry whose text went out as context says that the text stays in the later requests that carried it.

## Servers in your local network, reached directly

Post-processing servers in your local network, such as Ollama on another computer at home or one you reach over Tailscale, are now reached directly instead of through a proxy; on a Mac, so are the hosts your proxy settings list under **Bypass proxy settings for these Hosts & Domains**.

## Also new

- **Long dictations with the model on this computer:** its answer may now grow with the recording instead of stopping after about 10 minutes of speech, and a dictation too long for the model gets a notice that says so.
- **Pasting on a busy computer:** on macOS and Windows, DanyWhere now gives an app that is slow to pick up a pasted dictation a full second before it puts back what you had copied, so a busy computer no longer pastes your old clipboard instead of the dictation. On Windows, a password copied from a password manager also stays out of the clipboard history (Win+V) after a dictation.
- **Nothing recognised is lost** if DanyWhere quits, crashes or restarts for an update while a dictation is post-processed: the next start puts its text in History.
- A cancel at the very moment the next recording starts no longer leaves the microphone on or the end shortcuts taken.
- A shortcut field keeps the keyboard focus after Escape.
- DanyWhere starts twice as fast when another program holds its History.
- In Arabic and Hebrew the recording overlay mirrors properly, and shortcuts such as ⌘V read left to right; in every language the instruction's check mark no longer runs into the cancel button.
- Under the hood, DanyWhere moves to Tauri 2.12 and a newer updater, which closes six security advisories in how Windows updates are unpacked, and the log names the exact build.
