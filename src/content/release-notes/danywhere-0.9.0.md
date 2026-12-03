## A language model on this computer, now on Windows and Linux too

Post-processing can run on your own computer on Windows and Linux too, not only on a Mac with Apple silicon: with 16 GB of memory or more, setup offers Gemma 4 12B. **Download and set up** fetches it once (6.5 GB), and DanyWhere runs it itself, so your texts never leave the computer. There is nothing else to install.

- **On Windows and Linux** the model runs on the graphics card, or more slowly on the processor where there is no graphics card DanyWhere can use. After the download, DanyWhere checks that the model fits the memory and graphics memory; if it doesn't, or if the processor lacks AVX2, as some older or low-cost ones do, setup says so and offers a server of your own instead.
- **Intel Macs** get no model of their own; a server you run, such as Ollama or LM Studio, works there.
- **Prepared once, in the background.** After the download, and after an update of DanyWhere or of the system, DanyWhere prepares the model once, never during a recording, so post-processing doesn't wait for that later.
- **Loaded ahead.** The model loads when DanyWhere starts in a profile that uses it and when you switch to such a profile, by hand or through the app in front, not only when a recording starts. It still frees the memory after 30 minutes without a request.
- **On a Mac with Apple silicon** a model you already downloaded stays and runs on the new engine; DanyWhere prepares it once after the update.

## Also new

- Starting the model on this computer no longer counts toward post-processing's time limit: the limit counts from the moment the model is ready, so the first dictation after a pause isn't left without post-processing because the model took a while to load.
