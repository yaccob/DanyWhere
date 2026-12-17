## Collect texts, then dictate (on a Mac)

- **Select a text in any app and press ⌃⇧T: your next dictation puts it in together with what you say.** You can also say only an instruction: collect an email with **⌃⇧T**, press your instruction shortcut and say “translate that into English”. The result goes in where your cursor is. The text you collected stays, marked as disabled, so you can say one more instruction about it.
- **With ⌃⇧C you collect a text that only helps the language model understand you,** such as the email you're answering. It goes along with every post-processed dictation until you remove it. **⌃⇧⌫** removes the last text you collected.
- **You always see what you have collected:** in the overlay, in the menu bar and under **Defaults › Post Process › Pieces**, where you can also move and remove each text.
- **Collecting needs a Mac and the Accessibility permission.** On Windows and Linux, you can't collect texts yet.

## What changes when you update

- **On a Mac, ⌃⇧C no longer copies your last transcript; it collects context now.** **Copy Last Transcript** is still in the menu bar's menu. To get a shortcut for it again, choose one for **End Without Inserting** under **App Settings › General › Shortcuts for the Whole App**. If you had chosen a shortcut of your own for it, you keep it.
- **On a Mac, a dictation no longer reads the text you have selected.** Until now, a selected text could go along as context, and an instruction on its own reworked it. Now only the texts you collect go along. If a text is selected where your dictation goes in, the dictation replaces it, as typing does.
- **⌃⇧L, or Alt+Shift+L on Windows and Linux, now switches the profile instead of the word list.** You choose a word list in the settings or in the menu bar's menu. The shortcuts for the whole app are the same in every profile now.
- **New installations start with one shortcut:** tap it to dictate with post-processing, hold it to insert what you said as it is. If you already use DanyWhere, your start and end shortcuts stay as they are.

## You see where your words go

- **The overlay shows it while you dictate.** A cloud means that your recording goes to a server. A paper plane with a name means that your text goes to somebody else, such as your post-processing provider. Point at a sign to read who gets it and what for. Without a sign, everything stays on your computer.
- **The settings, the menu bar's menu and the bottom of the window say it too,** in one sentence with the provider's name and, where it is known, the country.
- **History also says who got your text when nothing came back,** and why a dictation wasn't transcribed.

## Names and word lists

- **When Whisper on DanyWhere's server transcribes your dictations, it now knows your word list.** Versions up to 0.10.1 don't send it along, so update if you dictate through the server.
- **Post-processing rarely replaces a name you said correctly with a similar one from your word list.** It now gets only the entries that sound like something you said. In return, a name that is spelled very differently from how it sounds may no longer be corrected.
- **The setup asks how your name is spelled** and puts it on your word list, with other names and terms if you like. DanyWhere now also finds names with umlauts, accents and letters of other scripts.

## Also new

- **An instruction that needs a text no longer inserts nonsense when there is none.** “Translate that into English” could come back as “Please translate this into English” and replace what you had selected. Now nothing is inserted, and DanyWhere tells you why.
- **Made-up words are rare now when you press your instruction shortcut without having said anything first.** Speech recognition could make them up from the silence or from DanyWhere's own start sound. If you press the shortcut during the start sound or up to 0.8 seconds after it, whatever came before counts as not said, even a very quick word. If you press it later, a noise can still bring a wrong word. After the shortcut, do say an instruction: if you say nothing, made-up words can come instead of your text.
- **A dictation in which you say nothing inserts something less often,** and a text that is far too long for its short recording is thrown away.
- **Your clipboard comes back as it was after a dictation,** with formatted text, pictures and files. On Linux with GNOME on Wayland, only text and pictures come back.
- **A dictation is in History as soon as its recording ends,** so you don't lose it if DanyWhere is closed before the text is there. Quiet recordings play louder there.
- **If your microphone is too quiet,** **Raise Microphone Level** under **Sound** turns it up while you dictate. It's off at first.
- **App Settings › Storage lists your speech models** with their size, and you can delete them there.
- **If keys do nothing, DanyWhere says why,** in the setup and while you work: held too short, for example, or a program in front that runs as administrator on Windows.
- **If DanyWhere's server refuses a sign-in that is still valid, DanyWhere renews it by itself** and sends your dictation once more. A wrong clock on your computer no longer gets you turned away either.
- **On a Mac, a short tap starts a recording and no longer ends it at once,** also while another app locks the keyboard.
- **On Linux, the rpm starts on Fedora 45 too.** Letting go of the hold shortcut ends the recording even while DanyWhere is still inserting the text before.
