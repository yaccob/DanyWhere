## A DanyWhere server can transcribe for you

A DanyWhere server transcribes instead of this computer and shows the words while you dictate, with the speech models it offers. You enter it on the new page **Server** under **App Settings**. You need an address and an access key from someone who runs a DanyWhere server.

- **Use Server.** Enter **Address** and **Access Key**. The page then says **Connected to …**, what the server offers, and for each speech model you chose whether the server or this computer transcribes. Switched off, this computer transcribes, and the address and the access key stay stored.
- **When the server can't.** If it doesn't answer or can't run a recording, this computer transcribes the same recording as before. The notice **Server Didn't Transcribe** says so and takes you to the page with **Open Server Settings**. A speech model the server doesn't offer is transcribed by this computer.
- **In the tray.** DanyWhere's menu has a line that says who transcribes, such as **Server … transcribes** or **⚠ Server not connected: this computer transcribes**. A click on it opens the page.
- **Not through the server yet.** Word lists and **Translate to English** don't go along. And Whisper Large v3 Turbo can leave out a passage of a long dictation there: in a two-minute recording, 42 of 339 words were missing. For long dictations, choose another speech model.
- **Encryption.** An address that starts with `ws://` isn't encrypted: the audio and the access key cross the network in the open. Use `wss://` or a VPN; the page warns you where it matters.

## Post-processing can run on the server too

**Post-Processing on the Server**, on the same page, decides who post-processes a dictation when a DanyWhere server is in use. The page also says what the server offers. **Post-processed by** has up to three choices:

- **The provider set in the profile, from this computer.** As before, and what you get until you choose otherwise.
- **A model on the server.** The dictation goes to the server; no other provider gets it. When a dictation is post-processed, the server does it with this model, in every profile, and post-processing counts as set up without a provider of your own.
- **The provider set in the profile, through the server.** The dictation and the profile's API key go to the server, which asks the provider.

**If the server doesn't post-process** says what happens then: **Insert the text as dictated**, or **Use the provider set in the profile, with a warning**. Either way a notice says so.

## History says where a dictation was computed

A dictation made with a server in use now says in **History** where its text was computed. A sign after the entry's time shows it, a cloud for the server and a laptop for this computer, and says the sentence when you point at it: **Transcribed with Parakeet Ultra on the server …**, or **… on this computer, because the server didn't answer**, couldn't do it, or doesn't offer the model. The line under a post-processed version says the same of post-processing.

What left this computer names the server as well: the opened entry lists what was sent, such as **Sent to the DanyWhere server …: recording**. When a provider post-processed through the server, the entry names both and says that the profile's API key went to the server with it.

## Context from one window or from the whole app

- **Earlier Dictations From.** Under **Defaults › Post Process › Context from Earlier Dictations**, choose whether earlier dictations go along as context from **the Same Window**, as before, or from **the Same App**, whatever its window. With **the Same App**, dictations from another tab, chat or document of that app go along too, and apps whose windows have no title of their own, such as Signal and WhatsApp, get context for the first time. Each profile can have its own choice.
- **History filters by app and by window.** The one field for app, window title or file is now two, **App** and **Window title or file**. In an opened entry, the app and the window title are links of their own: a click shows only the dictations from that app or from that window.
- **History says what became of the context.** A post-processed entry says in its line **Context:** how many earlier dictations went along, from this window or from this app, or why none did. **Show what was sent** now opens a request in parts that fold, such as **Your instructions**, **Known terms**, **Context** and **Dictation**; tick **Everything in one field, exactly as sent** to read it whole.

## Also new

- **A Sharplight that hangs gives way after 20 seconds.** On a Mac with Apple silicon, a dictation with Parakeet Ultra could wait up to three minutes for transcribe.cpp to take over when Sharplight hung while it loaded the model. Now it waits 20 seconds.
- **Arabic and Hebrew: the time stays behind the model's name** in an opened History entry. In 0.9.5 it stood before it.
