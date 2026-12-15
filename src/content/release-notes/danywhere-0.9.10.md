## Sharplight turns your speech into text on Windows and Linux too

- **On out of the box.** On Windows and Linux, DanyWhere now transcribes through Sharplight, as it already did on Macs with Apple silicon: with Parakeet Ultra, Canary 1B v2, Canary 180M Flash, Nemotron Streaming 3.5 and Parakeet Unified. On Windows on ARM64 it is Nemotron Streaming 3.5 only. transcribe.cpp, the engine until now, still takes over whenever Sharplight can't.
- **Your installation switches over once.** If you already use DanyWhere on Windows or Linux, this update switches **Transcribe with Sharplight** on once. DanyWhere first prepares Sharplight for your speech model in the background; until that is done, transcribe.cpp transcribes as before.
- **Longer dictations can take longer.** In our test on Windows in early December, on the processor alone, Sharplight took 8 to 32 % longer than transcribe.cpp for longer dictations with Parakeet Ultra, and 16 to 34 % longer with Canary 180M Flash. With a graphics card on Windows or Linux, nobody has measured it yet.
- **The way back.** If you notice it, go back to transcribe.cpp: press Ctrl+Shift+D in the settings window (⌘⇧D on a Mac) to show the page **Debug**, and switch off **Transcribe with Sharplight** there. Once you have switched it off, it stays off.
- **Two more models on Macs with Apple silicon.** Nemotron Streaming 3.5 and Parakeet Unified now run through Sharplight there too. In our test, Nemotron showed its first words after 0.7 s of speech instead of 1.2 s.
- **Whisper stays with transcribe.cpp,** unless you switch on **Whisper with Sharplight** on the page **Debug**. With it on, Sharplight now gets a recording of up to nine minutes in one piece, and the long recordings that lost a passage in our tests keep all of it. A recording of 30 seconds or less can still lose one, so the switch stays off out of the box.

## Auto finds your language through Sharplight

Some speech models, such as Canary, have to be told which language you speak. With **Auto**, DanyWhere now finds that out through Sharplight. The language detector it needs for this (85 MB) comes along the next time you download a speech model that needs it. Until then, the detector you already have keeps working.

## Intel Macs and processors without AVX2 dictate on a server

Sharplight doesn't run on Macs with an Intel processor, nor on processors without AVX2. On such a computer, DanyWhere now sets itself up for dictating on a server and no longer offers speech models to download. The models already there keep working for now; coming versions will need a server. DanyWhere says so once after the update and offers its own server.

## Speech models DanyWhere no longer runs

DanyWhere now runs only speech models that Sharplight can load too: Whisper, Parakeet (TDT or RNN-T), Canary and Qwen3-ASR, as GGUF files. All models DanyWhere offers are among them. Whisper files in the old `.bin` format and models of other families that you put into the models folder yourself no longer appear in the list; the page **Models** names them and deletes them if you like. If you had chosen one, DanyWhere tells you at the start.

## It says why a dictation waits

- **Signed out, or not let in yet.** When your dictations go to a server and you are signed out, the tray, the foot of the main window and the message after a dictation now say exactly that, with a **Sign In** button, instead of “not connected”. The same goes for an expired sign-in and for an account the server hasn't unlocked yet.
- **In History too.** A dictation that got no text says what to do before you transcribe it again.

## Type on while DanyWhere is still writing (macOS, off out of the box)

With **Forward Typed Keys** on the page **Accessibility** of the App Settings, the keys you type while a dictation records and is processed reach the app after its text, in the order you typed them. DanyWhere's own shortcuts, a mouse click and switching windows still act at once; what you typed before switching goes to the window you left. It needs Accessibility, and it is not available on Windows and Linux yet.

## Also new

- **Hardware Acceleration** on the page **Debug** now offers **Auto** and **CPU** only. If you had chosen a particular graphics card there, it is **Auto** now.
- **Fewer requests to your server.** DanyWhere asks a Sharplight server for its models every 5 minutes instead of every 15 seconds, and before a dictation when its list is older than 30 seconds.
