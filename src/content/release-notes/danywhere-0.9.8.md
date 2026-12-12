## Existing installations move to DanyWhere's server

- **One offer after the update.** If your DanyWhere dictates on this computer, it shows **Dictate on DanyWhere's server** once after the update. **Sign in with Google** signs you in as in the setup, and DanyWhere tells you as soon as you are let in. **Later** leaves everything as it is; you can sign in later under **App Settings › Server**.
- **Free the space of your speech models.** If you have downloaded speech models, the offer has the box **Delete the downloaded speech models**, with the space they take. It is off unless you tick it, and the models go only once you dictate on the server. A model one of your profiles chose stays.
- **Signed in means dictating on the server.** An app signed in to DanyWhere's server used to keep a speech model downloaded here, so your dictations could stay on this computer without your noticing. Once you are signed in, DanyWhere now switches once to the server's speech model for your languages. A model of the server you chose stays, and so does a model you choose afterwards.
- **Where your dictation is transcribed.** One line in the tray menu and at the foot of the main window now says it: **Dictation via DanyWhere's server**, **Local dictation** with the model's name, or a warning such as **⚠ Server not connected: dictations wait in History** when no speech model of yours is on this computer. A click on the line opens the page **Server**.

## Post-processing through DanyWhere's server

- **A spoken instruction comes first, on every provider.** An instruction you speak, such as “translate this into English”, was often ignored for long dictations post-processed on DanyWhere's server. Every provider, DanyWhere's own models as well as cloud providers, now gets it ahead of your prompts and once more after your dictation. On the server, long dictations were translated 16 times out of 16, against 0 out of 8 before.
- **Long dictations are post-processed again.** DanyWhere's server ended every answer after 1024 tokens, which a dictation of a few minutes can exceed, and DanyWhere does not insert a cut-off answer, so such a dictation stayed as you spoke it. DanyWhere now gives the server as much room as the dictation needs, as it does for its local model, and with the factory time limit it waits longer for a long dictation.
- **Spanish and Japanese tidied up better.** On the server, Gemma 4 26B now gets DanyWhere's factory prompt in Spanish and in Japanese, which removes filler words such as “o sea” or まあ more reliably than the English one. DanyWhere decides this by the model that does the work, also when your profile still names another provider.
- **Sooner.** Post-processing through a Sharplight server now uses the connection DanyWhere keeps open to the server anyway. That saves 0.1 to 0.2 s whenever the last post-processing was more than 30 s ago.

## Each end shortcut can post-process with a prompt of its own

- **A prompt per end shortcut.** In the editor of an end or hold shortcut, **Prompt** beside **Post-process** offers **Only the profile's prompts**, as before, or a prompt of your library. It goes beside the profile's prompts, in the place of a spoken instruction, and wins where they disagree. Choosing one ticks **Post-process**.
- **What follows, at a glance.** The row of an end shortcut now lists its steps in the order they run, for example **Post-process: Formal ▸ Insert**, followed by what it appends. A prompt that was deleted from the library shows as **Prompt missing**.
- **Several key presses.** **Append** takes several key presses one after the other, such as Tab, then Enter. **No key press** takes one out.
- **Redone with the same prompt.** When you transcribe a dictation again or post-process it again from **History**, it gets the prompt of the end shortcut it was dictated with. A prompt you choose there, or an instruction you type, takes its place.
- **On Linux,** an end shortcut whose combination no start or hold shortcut has now says in its row that it doesn't work there.

## The server's speech model gets your language where it needs it

With **Auto**, DanyWhere used to leave the language to every speech model that can detect it itself. Now it tells a server's model the language whenever the server's list of models says that model needs it. On DanyWhere's server this concerns Qwen3-ASR, which writes Japanese. With one spoken language it is told that one. With several, DanyWhere's language detector chooses among them.

## Also new

- **Sharplight 0.6.0-alpha.1721 in both helpers,** the one for the live preview and Sharplight's speech recognition, and the one for the local post-processing model. On Windows and Linux computers whose graphics are built into the processor, where Sharplight computes with Vulkan, input of a new length costs a little less time. Macs are unchanged.
- **A more precise log.** DanyWhere's log gives its times to the millisecond and has one line per post-processing saying how long it took. It never logs your text.
