## Sign in to DanyWhere's own server

DanyWhere now works with a Sharplight server as well, and DanyWhere runs one of its own at `https://api.danywhere.net/v1`. Choose **Sharplight Server** under **Server Type** on the page **Server** under **App Settings**: the address is already filled in.

- **Sign in instead of pasting a key.** Where the server offers it, **Sign in with Google** or **Sign in with GitHub** opens the browser. Once you are back, the page names the account and offers **Sign out**. A sign-in lasts 90 days, or 30 days without use.
- **A new account must be unlocked first.** Until then the page says that the server doesn't let this account in yet. Once it is unlocked, DanyWhere goes on without a new sign-in.
- **What the server does.** It transcribes with the speech models it offers and shows the words while you dictate. A speech model must still be downloaded on this computer, and the page says for each of yours whether the server or this computer transcribes it. If the server can't, this computer transcribes, as with a DanyWhere server.
- **What it doesn't do yet.** A Sharplight server doesn't post-process for DanyWhere: the provider set in the profile still does it from this computer. Word lists and **Translate to English** go along with Whisper only.
- **Without signing in,** an access key from the server's console still works. DanyWhere keeps it outside its settings, so the field shows **Access key stored**.

## The live preview speaks every language its model knows

The words you see while you dictate now come in all 28 languages of the preview's model, not only German and English. Under **Auto**, the preview runs when one of the languages you speak is among them. When it can't run, the line under the switch says why.

The preview beside your speech model is now on from the start, on every computer but an Intel Mac. Once your speech model is downloaded, the setup downloads the preview's model along with it.

## Models come from DanyWhere's own address

Every speech model, the language detector and the local post-processing models now come from `danywhere.net` first, then from DanyWhere's mirror on GitHub, then from Hugging Face. Networks that block Hugging Face still get every model. A new installation recommends **Whisper Large v3 Turbo**.

## Also new

- **Voice activity detection with Earshot.** DanyWhere now finds where a recording holds speech with Earshot instead of Silero. Existing installations switch over once; Silero stays on the Debug page.
- **The local post-processing model answers sooner.** Its helper now runs on Sharplight 0.6.0-alpha.1667, which reuses the warmed-up start of the prompt again. It keeps the model's recommended sampling and needs less memory.
- **Canary through Sharplight.** On a Mac with Apple silicon, Canary 1B v2 and Canary 180M Flash are recognized through Sharplight, where **Transcribe with Sharplight** is on (on the Debug page; on from the start on these Macs).
- **Post Process page.** The setup's status follows a provider you choose while the page is open. With a model of the server in use, the line beside **Set up** says that no provider is set up besides the server.
