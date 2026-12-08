## A live preview with any speech model

**Live Preview with Any Speech Model** shows your words in the **Live** overlay while you talk, whatever speech model you chose: Nemotron Streaming 3.5 listens along for the preview only, and the inserted text still comes from your own model. It works for dictations in German and English on Macs with Apple silicon and stays off until you switch it on under **Advanced**. It needs Nemotron Streaming 3.5: while the model is missing, the switch's row offers **Download (716 MB)**, which leaves your own speech model chosen.

## Parakeet Ultra runs on Sharplight on Macs with Apple silicon

On a Mac with Apple silicon, DanyWhere now turns your recordings into text with Sharplight instead of transcribe.cpp when your speech model is **Parakeet Ultra**. Every other speech model, Intel Macs, Windows and Linux stay with transcribe.cpp.

- **After the update.** About 15 seconds after it has started, DanyWhere prepares Parakeet Ultra once in the background, never during a recording. Until then transcribe.cpp transcribes as before.
- **What to expect.** Measured on an M1 Pro, the text of a two-minute dictation arrived 0.9 seconds after the end shortcut instead of 3.7 seconds, and no word was missing. Parakeet Ultra takes more memory this way: about 0.9 GB instead of 0.2 GB.
- **If Sharplight can't.** transcribe.cpp transcribes the same recording instead: the text comes later, and nothing is lost.
- **The way back.** Press ⌘⇧D in the settings window to show the page **Debug**, and switch off **Transcribe with Sharplight** there.

## Also new

- **Linux: the overlay shows out of the box where it can.** A new installation starts with **Overlay** on **Live** when DanyWhere finds a layer shell at start, and on **None** where it doesn't. An installation you already have keeps its setting. Where the overlay is an ordinary window, its row now says so.
- **Shortcut rows show what gets post-processed.** The row of a hold or end shortcut carries the mark **Post-process** when a dictation that ends this way is post-processed without an instruction shortcut. While **Post Processing** is set to **Never**, **Context** is greyed out and says why.
- **Free post-processing without ERNIE 5.5 Flash.** OpenRouter no longer offers it for free. The free way now tries Particle 1 first, then Nemotron 3.5 Super.
- **Linux: paste tools are found without `which`.** On a system without the `which` command, DanyWhere took `wtype`, `wl-copy` and its other tools for missing although they were installed.
- **Shortcuts from the start.** DanyWhere now registers your shortcuts itself when it starts, without waiting for the page of its window.
