## Dictate through DanyWhere's own server

DanyWhere runs a Sharplight server of its own at `https://api.danywhere.net/v1`. It turns your speech into text and shows the words while you talk, so you can dictate without downloading a speech model, also on a computer that is too slow for one. You sign in with Google, and we let testers in by hand.

- **In the setup.** A new step after your languages asks **Where should your speech become text?** **On DanyWhere's server** needs no download: your recordings go to the server, which sends the text back. **On this computer** downloads a speech model, and your recordings stay here. **Recommended for this computer** marks the server where this computer has no GPU or can't run DanyWhere's own post-processing model. If the server doesn't write one of your languages yet, its card says so.
- **Sign in with Google.** Your browser opens Google's page; when it says “Done”, come back. DanyWhere never sees your Google password. A sign-in lasts 90 days, or 30 days without use.
- **Until we let you in,** **Almost there** asks you to sign in once at account.danywhere.net with the same Google account. **Continue meanwhile** finishes the setup, where **Give it a try!** says **Waiting for approval**, and **Use this computer instead** downloads a speech model after all. Once you are in, the setup says **You're in**; after the setup, a notification of your system says **You can dictate now. DanyWhere's server has let you in.**
- **After an update,** choose **Sharplight Server** under **Server Type** on the page **Server** under **App Settings**: the address is already filled in. Where the server offers it, **Sign in with Google** or **Sign in with GitHub** opens the browser, and the page then names the account and offers **Sign out**. Without signing in, an access key from the server's console still works; DanyWhere keeps it outside its settings, so the field shows **Access key stored**.
- **Without a speech model on this computer,** the server transcribes every dictation. When it can't take one, before you are let in or when it can't be reached, the recording still goes to **History**, and the notice **Server Needed for Dictation** says why: transcribe it again there once the server works. With a speech model of your own, this computer transcribes whenever the server can't, as before.
- **Live words sooner.** Through the server, the first word of the live preview now shows after about 0.7 s instead of about 2 s.

## The server picks a speech model per language and improves your texts

- **A speech model for your languages.** The server says in a small file beside its API which of its speech models writes which language, so that can change without an update of DanyWhere. On DanyWhere's server, Qwen3-ASR writes Japanese. While you have no model that can run, DanyWhere chooses the server's model for your languages itself; under **Dictate With** on the page **Server** you pick another of the server's models, and **Models** shows it as **On the server**.
- **Post-processing on the server.** Once the server lets you in, it improves your texts too, as it comes with Gemma 4 26B: on the server's way, **Improve your texts** asks no questions and shows **On the server: Gemma 4 26B**. **Post-processed by**, under **Post-Processing on the Server** on the page **Server**, chooses another of its models or this computer, and DanyWhere keeps your choice while the server offers it. Which dictations it post-processes is still set under **Defaults › Post Process › When**.
- **Not through the server yet.** Word lists and **Translate to English** go along with Whisper only. A Sharplight server hands nothing on to your provider, so **The provider set in the profile, through the server** isn't offered.

## The live preview speaks every language its model knows

The words you see while you dictate now come in all 28 languages of the preview's model, not only German and English. Under **Auto**, the preview runs when one of the languages you speak is among them. When it can't run, the line under the switch says why.

The preview beside your speech model is now on from the start, on every computer but an Intel Mac. Once your speech model is downloaded, the setup downloads the preview's model along with it.

## Models come from DanyWhere's own address

Every speech model, the language detector and the local post-processing models now come from `danywhere.net` first, then from DanyWhere's mirror on GitHub, then from Hugging Face. Networks that block Hugging Face still get every model. A new installation that transcribes on this computer recommends **Whisper Large v3 Turbo**.

## Also new

- **Sharplight 0.6.0-alpha.1706 in both helpers,** the one for the live preview and Sharplight's speech recognition, and the one for the local post-processing model. On NVIDIA's GB10 (as in a DGX Spark), Vulkan no longer spends seconds on each new length of input, and Whisper through Sharplight, where it is switched on, is 7 to 9 % faster on an M1 Pro.
- **The local post-processing model answers sooner.** Its helper reuses the warmed-up start of the prompt again, keeps the model's recommended sampling and needs less memory.
- **Voice activity detection with Earshot.** DanyWhere now finds where a recording holds speech with Earshot instead of Silero. Existing installations switch over once; Silero stays on the Debug page.
- **Canary through Sharplight.** On a Mac with Apple silicon, Canary 1B v2 and Canary 180M Flash are recognized through Sharplight, where **Transcribe with Sharplight** is on (on the Debug page; on from the start on these Macs).
- **Post Process page.** The setup's status follows a provider you choose while the page is open. With a model of the server in use, the line beside **Set up** says that no provider is set up besides the server.
