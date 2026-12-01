## The selected text as context, now without Accessibility too

Select text before you dictate, and post-processing uses it as context: select the message you're answering, start the recording and dictate, and the model understands what you're replying to and writes names as they are in the selection. Or select a text, start the recording, tap ⇥ right away and say what should happen to it, such as “make this more polite”: the result replaces the selection.

- **On a Mac without Accessibility** DanyWhere now reads the selection too, through its input source **DanyWhere**: in fields you can type into, such as a reply you're writing, a document or a chat's input field. Selected text you can't type into, such as a web page or a received mail in the reading pane, isn't read without Accessibility.
- **In iTerm2** it reads the terminal's selection too, when it may control iTerm2: the same permission it asks for to read iTerm2's window titles.
- With **Send Context** on the end shortcut, the text goes right after the selection, which stays.
- Without Accessibility, the list of end shortcuts shows how each one's text gets in: through the input source, or, for the second press of the start shortcut, through the macOS service, where the app inserts the text itself.
- The hint next to **Send Context** says where the selection is read; on Windows and Linux only earlier dictations go along for now.

## Also new

- When an instruction spoken on its own brings no text back, a notice, **Instruction Gave No Text**, says so instead of nothing happening, and, should the instruction have been meant for a selection, why none went along.
