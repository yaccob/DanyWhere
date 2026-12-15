## Macs with an Intel processor now need a server

**Speech models no longer run on a Mac with an Intel processor, nor on a processor without AVX2.** That includes the models already on such a computer: from this update on, they no longer transcribe, and you can delete them on the page **Models**. To go on dictating there, connect DanyWhere to a server on the page **Server** of the App Settings: DanyWhere's own, which has to unlock your account once you have signed in, or one that you or your company runs.

## Every speech model on your computer runs through Sharplight

- **transcribe.cpp is gone,** the engine DanyWhere fell back on until now. Every speech model on your computer now runs through Sharplight, Whisper too, and the packages are smaller: the Debian package for x64, for example, takes 87 MB instead of 108 MB.
- **If you had switched Sharplight off,** your dictations go through it from now on. The switches **Transcribe with Sharplight** and **Whisper with Sharplight** on the page **Debug** are gone, and with them the way back to transcribe.cpp.
- **Whisper keeps your text whole.** The passages Whisper lost through Sharplight were the reason to leave it with transcribe.cpp. In our test with 1,383 short recordings in 18 languages, Whisper Large v3 Turbo now writes the same words as with transcribe.cpp in 1,373 of them, and leaves out a passage in 2, where it was 145 before. It takes more memory than with transcribe.cpp: on the processor up to 1.4 GB instead of 1 GB.
- **Windows on ARM64 runs every model through Sharplight.** Until now it was Nemotron Streaming 3.5 only. All six models we measured there were faster than with transcribe.cpp; Parakeet Ultra, for example, took 11 s for two minutes of speech instead of 22 s.

## Your text is there sooner

- **Through a Sharplight server,** DanyWhere's own among them, the last piece of your dictation is uploaded while you are still speaking, as long as the live preview runs on the same server. In our test, the text of a 28-second dictation was there 0.2 s after the stop instead of 0.4 s, and on a slow connection 0.2 s instead of 1.7 s.
- **The graphics card doesn't keep you waiting.** After a download and after some updates, DanyWhere has to prepare a speech model for your graphics card. Until that is done, the processor transcribes, which takes longer, and the page **Models** says so. The preparation starts right after the download, with the model you dictate with, and pauses while you dictate.
- **Speech models fit on the graphics card more often.** On Windows and Linux, DanyWhere now leaves 512 MB of a graphics card's own memory free instead of 1 GB. Where a model still doesn't fit, the processor runs it.
- **When a speech model hangs,** DanyWhere notices it much sooner and tries the dictation again by itself, on the processor if need be. In our test with 21 seconds of speech, the text came after 22 s instead of 214 s.

## Long recordings and speech model files of your own

- **Long recordings in one go.** With **Long Audio Chunking** switched off, a recording of more than nine minutes now goes through Sharplight too, cut only at pauses into pieces of up to nine minutes. On an almost full graphics card, such a dictation with Parakeet Unified could end without any text in 0.9.10; that no longer happens.
- **Your own speech model files run through Sharplight too:** Whisper, Parakeet, Canary and Qwen3-ASR as GGUF files, and now also NVIDIA's own Nemotron files. When Sharplight can't read a file, the page **Models** says so.
- **Some of them take longer without a graphics card.** On an x64 processor, Qwen3-ASR takes five to six times as long as with transcribe.cpp, and your own Parakeet and Canary files mostly take 20 to 60 % longer for two minutes of speech.

## Also new

- **Parakeet Ultra is recommended without a graphics card.** On such a computer, the setup and the page **Models** now recommend Parakeet Ultra if it knows all your languages, since Whisper Large v3 Turbo is very slow there. Models you already use stay as they are.
- **A dictation without text says what helps:** too little free memory, a damaged speech model, or a part of DanyWhere that is missing. The recording stays in **History**, where you can transcribe it again.
- **Auto finds your language through Sharplight only.** The language detector it needs (85 MB) now comes by itself where a speech model needs it, and the old one is deleted.
- **Gone from the page Debug:** the choice of **Voice Activity Backend**. DanyWhere finds the pauses with Earshot, as it did out of the box. On the command line, `--engine` and `--device-index` are gone.
