## The selected text as context

Select text before you dictate, and post-processing uses it as context. Select the email or chat message you're answering, start the recording, click into the reply field and dictate: the model understands what you're replying to and writes names as they are in the selection. Nothing of the selection itself is pasted.

- The selection goes along when the end shortcut has **Send Context** ticked, as all of them have out of the box, and the dictation is post-processed. Right after the start, the overlay shows the selection's length, crossed out while it doesn't go along.
- The text goes after the selection instead of replacing it, or where you clicked if you moved the cursor meanwhile. An end shortcut without **Send Context** replaces a selection as before.
- To rework a text, select it, start the recording and tap ⇥ right away (Ctrl+Alt+Shift+Space on Linux) without dictating anything, then say what should happen to it, such as “translate this into English”. The result replaces the selection.
- **History** keeps the selection with the entry, under **Selected text**, and post-processing the entry again sends it again.
- It works on macOS with Accessibility and on Linux, where it is the primary selection, not yet on Windows. Where an app doesn't share its selection through Accessibility, such as VS Code, DanyWhere copies it with ⌘C and puts your clipboard back. Password fields and the apps under **Excluded Apps** are never read.

## Also new

- A post-processed answer that is clearly no text, such as a lone placeholder, is no longer pasted: the transcript goes in as it is, and a notice says why.
