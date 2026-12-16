## A selected text goes along only as a piece

- **A dictation no longer looks at what you have selected,** on no system and with no setting. Until now, on a Mac, the text you had selected when you started went along to post-processing with **Send Context**, and an instruction alone reworked it. **Send Context** now sends earlier dictations only.
- **To work on a text from another app, add it as a piece:** select it and press **Add Selected Text** (⌃⇧C on a Mac), then speak your instruction alone. The model works on your pieces, and the result goes in where the cursor is, as typed text does.
- **When an instruction alone brings nothing back,** the notice now says whether your pieces went along and the answer was empty, or whether there was nothing to work on, with the key that adds a piece.
- **Entries in History keep the selection an earlier version sent,** and the wand still sends it along again.

## Whisper loses text in long dictations far less often

- **With a word list, Whisper now rarely leaves out sentences of long dictations.** In 0.10.0 that could happen in every dictation of more than 30 seconds. In our test with 48 recordings of 48 seconds to 5 minutes, read aloud in English and German and transcribed with Whisper Small and Whisper Large v3 Turbo on the graphics card of a Mac, a passage was missing in 1 of 96 texts; with 0.10.0 it was 17, with 0.9.10 it was 4. You can use your word lists with Whisper again.
- **In such a dictation, your word list helps Whisper at the beginning only,** in the first 15 to 30 seconds. Up to 0.9.10 it was much the same.
- **A sentence you say several times in a row stays in the text.** 0.10.0 could take it for an error of the speech model and leave speech out.

## DanyWhere asks its server only when you use it

- **While nobody dictates, DanyWhere no longer asks your Sharplight server anything,** DanyWhere's own included. Until now it asked when it started and then every five minutes, so the server's records showed when your computer was running. Now it asks when you dictate or transcribe a recording again, when you open the page **Server**, and when you change the server's address, the key or your sign-in. While you wait for the server to unlock your account, DanyWhere still asks, so that it can tell you.
- **A server that stops answering holds you up for 5 seconds at most,** counted from the start of your dictation. In 0.10.0, when the server fell silent between two dictations, the text could take a minute or more longer; in our test it was 60 to 80 seconds. In return, your first dictation after DanyWhere's start can now wait these 5 seconds too, since DanyWhere finds out only when you dictate. When the server refuses the connection, you don't wait.
- **After 30 days without a dictation, your sign-in to DanyWhere's server ends.** The page **Server** then says that it has expired, and you sign in again. The dictation that meets an expired sign-in isn't lost: your computer transcribes it, or its recording waits in **History** if the speech model isn't on your computer.

## Also new

- **Your end shortcuts work while another app locks the keyboard.** On a Mac, an app can keep every keystroke to itself, as browsers do for a password. Until now, only canceling ended a dictation then, and the text was lost. Now your end and instruction shortcuts work there too. The other side of it: if you type a password while you are dictating, Return or the space bar in it ends the dictation when it is one of your end shortcuts.
- **On Windows, a key such as the space bar can be your hold shortcut and an end shortcut at once.** Until now it didn't end the dictation there.
- **If you're invited to DanyWhere's server,** the setup now says that you're in right away, and **Almost there** tells you to use the invited account if you signed in with another one.
- **The MSI for Windows x64 is smaller,** about 68 MB instead of 86 MB. The one of 0.10.0 still carried files of transcribe.cpp, which DanyWhere no longer used.
