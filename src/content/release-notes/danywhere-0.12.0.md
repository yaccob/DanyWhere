## Your workflow as a picture

- **The page Workflow shows what your keys do:** the states DanyWhere can be in and the transitions between them. Each transition says which key leads from one state to the next and what happens on the way. Click a transition or a state to change it, add a key or remove one. Every change counts at once.
- **Your key says what happens to your text.** You can add a key of your own that uses another prompt, or that presses Return after the text to send the message; the manual has the recipe under **Start, hold, instruction and end shortcuts**. What a key does you set for that key alone; your other keys stay as they are. A transition that still lacks something, such as the end of its recording, doesn't run and says what is missing.
- **Keys can also switch without recording.** Press one, and your other keys mean something else until you switch back or let go of it. The overlay and the menu bar's menu show the state by its name.
- **Nothing gets lost while you try things out:** **Undo** takes back your changes one by one, **Previous State** brings back the workflow from before the last one, even after a restart, and **Template …** gives you a whole workflow to begin with. **Find** leads you to a transition by a word or by pressing its key. The whole picture works with the keyboard too.

## Windows for what you do

- **DanyWhere opens with History.** In a wide window, the entry you choose stands beside the list with all its versions. The settings and the manual have windows of their own.
- **The editor (⌘3, or Ctrl+3 on Windows and Linux) is a window to type and dictate in.** Your text stays there until you clear it, even after a restart.
- **⌘+, ⌘− and ⌘0 (Ctrl on Windows and Linux) make any window larger, smaller and normal again.** On a Mac, DanyWhere has a menu bar of its own.
- **On a Mac, the windows open where you are,** also over another app in full screen. With several screens, they may open on another one than the one you're working on.

## Collect texts on Windows and Linux too

- **Select a text in any app and press Alt+Shift+X: your next dictation puts it in together with what you say.** With **Alt+Shift+C**, you collect a text that only helps the language model understand you, such as the email you're answering.
- **On Windows, an app may not give its selection away.** DanyWhere then says so; copy the text first and press the shortcut again. Passwords and apps you have excluded are never taken.
- **On Linux, this works with X11 and with Wayland desktops that share the selection** (KDE Plasma, Sway and others). GNOME on Wayland doesn't let apps read it. On Wayland, DanyWhere can't tell which app a text comes from, so **Excluded Apps** don't apply there.

## Updates

- **DanyWhere tells you when there is a new version and shows what is new since yours** before you install it. You install it right away or later. If a dictation is running, DanyWhere waits for its end. With **Install at the next start**, it installs the new version when you quit it.
- **A download that stops moving fails after a minute, and you can start it again.** Until now, it could wait forever.
- **If you update with Homebrew, apt or dnf, one button restarts DanyWhere into the new version.** If you aren't using its windows, it restarts by itself. Either way, it waits until your dictation is done.
- **On Windows, updating with the MSI never restarts your computer by itself.**

## What changes when you update

- **Your shortcuts are on the page Workflow now, and they do what they did before.** The pages for shortcuts, for when to post-process and for the values of a profile are gone; everything in them is in the workflow, for the defaults and for each profile. Sounds, the overlay and the paste method are there behind **Defaults …**.
- **What you type during a dictation arrives after its text,** in the order you typed it. This works on a Mac with the Accessibility permission and on Linux with **Read the keyboard directly**; elsewhere, what you type goes to the app at once. The switch **Forward Typed Keys** is gone: in your workflow, every end of a dictation has the action **append everything pressed so far**, also if the switch was off. Take it away from an end, and what you type before that end is discarded; take it away everywhere, and what you type goes to the app at once.
- **A shortcut such as ⌃Space ends when you let go of Space,** not when you let go of ⌃. If you hold it to dictate, you can let go of ⌃ early.
- **If you hold a key to dictate, the recording ends when you let go,** even if you have switched to an app whose profile doesn't use that key. The profile of the app in front says what happens to the text.
- **On Windows and Linux, Alt+Shift+C no longer copies your last transcript; it collects context now.** To get a shortcut for copying again, choose one for **End Without Inserting** under **App Settings › General › Shortcuts for the Whole App**. If you had chosen a shortcut of your own for it, you keep it. On Linux with GNOME on Wayland, Alt+Shift+C still copies.
- **Copy Last Transcript is no longer in the menu bar's menu.** **Open History** is there instead, and each entry can be copied from it.

## Also new

- **History:** choose the app, the window or the profile whose dictations you want to see. **Clear…** deletes all entries, old ones or only the recordings, and you have ten seconds to undo it; a deleted version comes back the same way. If a dictation is filed under the wrong app or window, you can move it to the right one. If you quit DanyWhere in the middle of a recording, the recording is in History at the next start.
- **Below each prompt, one sentence says what DanyWhere sends along with it.** Click a part to read the exact words.
- **The text comes faster when a server fails.** If the connection breaks off during a dictation or the server is too busy, speech recognition on your computer takes over after about four seconds; until now, it could take a minute.
- **If you switch to an app whose profile recognizes speech on this computer, the server hears nothing more while that app is in front.** This also holds in the middle of a dictation: the live words stop then, and at the end you still get everything you said.
- **The start sound and the noise of a room rarely turn into words now** when you start with an instruction or say nothing.
- **Names:** if a surname fits two people in your context, or you say only the surname, DanyWhere now rarely adds a first name that may be wrong.
- **On Linux with Wayland, dictations now arrive in apps made with GTK 3 too.** Until now, History said “inserted”, and nothing was there.
- **Keys are named the way your keyboard shows them.** On a German keyboard, Z is now shown as Z and Ö as Ö, instead of Y and “;”. The keys themselves do what they did before.
- **On Windows and Linux, the shortcut fields take the key you press on a German or French keyboard.** Ctrl+Z was recorded as Ctrl+Y there. Backspace and Delete are two different keys on every system.
- **On a Mac, DanyWhere says which of your shortcuts don't work while a password field holds the keyboard.** Shortcuts with ⌃ or ⌘ keep working.
- **When you switch to a window on another screen, the overlay moves along,** on a Mac and on Windows.
- **Gemma 4 26B runs on your own computer too,** if its graphics have enough memory. The setup starts with DanyWhere's server when speech recognition and post-processing don't both fit on your computer.
- **App Settings › Storage › Reset All Settings…** removes your profiles and puts your shortcuts, the workflow and the settings back to how DanyWhere comes, after a backup you can restore. Your History, word lists, own prompts, API keys and sign-ins stay. **Report a Problem…** under **About** fills in the version and the system for you; you see it all before anything is sent.
- **On a Mac, Show in Dock can keep DanyWhere's icon in the Dock for good.** Closing the window doesn't quit DanyWhere.

## License

- **From this version on, DanyWhere is under the [Functional Source License (FSL-1.1-MIT)](https://github.com/yaccob/DanyWhere/blob/danywhere-v0.12.0/LICENSE).** You can use it free of charge, at work too, and read, change and share its source code; only a competing commercial product or service may not be made from it. Two years after a version comes out, that version is under the MIT License.
- **Versions up to 0.11.1 stay under the MIT License,** and so does what comes from Handy.
