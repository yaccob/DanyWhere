## Silent from the moment you press your shortcut

- **Muted before the microphone opens.** With **Mute While Recording** on, DanyWhere used to silence your computer only once the microphone had opened, so whatever played in the first second or two could end up in your dictation. Now the sound goes off as soon as you press a start or hold shortcut with Ctrl, Alt or Cmd: on a Mac, 7 to 28 ms after the key press. A hold shortcut without one of these keys mutes as soon as DanyWhere knows you are holding it; a short tap never mutes.
- **You still hear the start sound.** DanyWhere lifts the mute for the start sound and puts it back right after it.
- **Nothing stays muted by mistake.** If the microphone can't open, or you cancel while it opens, the sound comes back.
- **On macOS,** DanyWhere now mutes through Core Audio directly instead of through two AppleScript calls.
