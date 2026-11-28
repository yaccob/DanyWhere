## Post-processing, set up by answering questions

A language model can tidy every dictation: punctuation, filler words, names. You no longer need to know about providers or keys to set it up. After installing, and any time under **Defaults › Post Process**, DanyWhere asks where your texts may go and whether you already have a subscription, then suggests one way with one button.

- If they may also go to free services, **Connect OpenRouter** signs you in in the browser: click “Authorize”, for up to 50 free dictations a day.
- If they may only go to a service that processes them and doesn't keep them, DanyWhere uses your subscription, such as **Continue with ChatGPT** for ChatGPT Go, Plus, Pro or Business, or a key with step-by-step help. Without a subscription, you top up OpenRouter once from $5, get a free key from Groq, or use this computer.
- If they may go nowhere, DanyWhere suggests Gemma 4 12B on this computer, on a Mac with Apple silicon and 16 GB of memory or more. **Download and set up** fetches 6.5 GB, with progress, cancel and resume, and sets it up; there is nothing else to install. DanyWhere loads the model when a recording starts in a profile that uses it and unloads it after 30 idle minutes, so the first answer after a pause takes longer; after that it is quicker. **Application Settings › Storage** lists it and deletes it. On Intel Macs, Windows and Linux it comes with a later version.
- A sample sentence shows right away what the model makes of a dictation. If you had post-processing set up before, it stays as it is; **Answer the questions again** shows the questions again.

## The spoken instruction

During a recording, tap ⇥ (Tab; Ctrl+Alt+Shift+Space on Linux) and say what should happen to the text, such as “translate this into Polish” or “make it friendlier”, then end as usual. Or hold ⇥ while you speak and let go. The text is transcribed in the meantime, and the instruction applies to this one dictation only.

- Whether a dictation is post-processed is now set per profile, in **Post Processing** under **Defaults › Advanced**: **Never**, **With Instruction Shortcut** (out of the box) or **Always**. End shortcuts no longer decide it. On the update, post-processing that was on becomes **With Instruction Shortcut**: if you post-processed with an end shortcut, press ⇥ during the dictation now, or choose **Always**.
- An instruction with no text before it writes from scratch, such as a polite reply.
- **History** shows the instruction after **Spoken instruction:**, with its audio. **Re-transcribe** hears both parts, and the wand also offers **Without the spoken instruction**.

## Shortcuts in four lists

**General** now has **Start Shortcuts**, **Hold Shortcuts**, **Instruction Shortcuts** and **End Shortcuts**, as many of each as you like. **Shortcut Behavior**, **Second Start Shortcut** and **When Held** are gone. The update turns them into start and hold shortcuts that start and hold as before, but a profile's own values for them follow the defaults again.

- On a Mac, ↩ now sends Enter after the text and ⇧↩ Shift+Enter, while ⌥↩ ends with a paragraph and ⌥⇧↩ with a line. If your Mac still has the twelve end shortcuts that 0.5 brought, they become these six; a list of your own stays.

## Also new

- Each step of a dictation has its own sound, rising from the start through the instruction shortcut and the end of the recording to the text arriving; a cancel sounds low. New installations have **Audio Feedback** on, under **General › Sound**.
- The interface is available in Slovenian, and Polish, Russian, Ukrainian, Czech, Arabic and Hebrew no longer show English for some counts.
- When your credit with a provider has run out, the notice says so instead of naming an HTTP status.
