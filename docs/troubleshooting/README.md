# Troubleshooting DanyWhere

The [manual](https://yaccob.github.io/DanyWhere/) has chapters for the common cases, and DanyWhere opens them itself where they apply:

- [Shortcuts stop working on a Mac](https://yaccob.github.io/DanyWhere/troubleshooting/secure-input/) (macOS Secure Input)
- [Setting up DanyWhere on Linux](https://yaccob.github.io/DanyWhere/troubleshooting/linux/) (pasting tools, shortcuts on Wayland, the overlay)

This page collects known limitations and the more technical workarounds. Guides for one system: [Ubuntu 26.04 with GNOME on Wayland](ubuntu-26-04-gnome-wayland/README.md). If none of this helps, open an [issue](https://github.com/yaccob/DanyWhere/issues) with your DanyWhere version, your system and the relevant part of the log (**App Settings → Storage → Log Directory** shows where it is; remove private dictated text first).

Several workarounds below use environment variables that start with `DANYWHERE_`. Up to version 0.6.2 they started with `HANDY_`, because DanyWhere began as a fork of Handy: newer versions still read the old names, and 0.6.2 and older know only those.

## Known limitations

### Bluetooth headset microphones (macOS)

Recording with the microphone of a Bluetooth headset makes macOS switch the headset to two-way audio, which can lower the quality or volume of what you hear while you record. Keep the headset as the output, and choose the Mac's own microphone or an external one under **Defaults → General → Sound**.

### fn and Globe key shortcuts (macOS)

Shortcuts with the fn (Globe) key work only on Apple keyboards, the Mac's built-in one or an Apple external keyboard. Other keyboards handle their Fn key in their own firmware and send nothing to the Mac, so there is no key press for DanyWhere to notice. If you switch between keyboards, choose a shortcut built from ⌃, ⌥, ⇧, ⌘ and a regular key.

### Apps running as administrator (Windows)

Windows doesn't let an app send keys to an app that runs as administrator. DanyWhere then can't paste there: it shows a notice, and the transcript stays in History. With the keyboard implementation **Read the keyboard directly** (up to 0.6.2: **Handy Keys**), DanyWhere's shortcuts also don't react while such an app is in front. To dictate into it, run DanyWhere as administrator too.

### Workflow changes of an imported profile

If you changed a profile's workflow in the diagram, such as a hold time, the steps of a key or a circle of your own, that change is missing after you export the profile and import it. Its start, hold, end and instruction shortcuts, its prompts and its other settings do come along. Make the change again on the page **Workflow** after the import. The profile you exported stays as it is.

### A hold shortcut without its release box

If you remove the box **release** of a hold shortcut on the page **Workflow**, a recording you make by holding that key can run on after you let go, and pressing the key again doesn't end it. The command [`danywhere --toggle-transcription`](../../README.md#command-line) ends it and inserts the text; **Cancel** in the tray menu discards it. A key that starts a recording only by being held starts nothing any more. Add the box again, or bring the workflow back with **Previous State**.

## The previous clipboard content is pasted instead of the transcript

If History has the right text but the app received what you had copied before, the app read the clipboard only after DanyWhere had put your old content back. On macOS and Windows DanyWhere puts it back a second after the paste keys at the earliest, in the background, so the next dictation doesn't wait for it; on Linux after **Paste Delay (After)**. If it still happens, press <kbd>⌘⇧D</kbd> on a Mac or <kbd>Ctrl+Shift+D</kbd> on Windows and Linux in the settings window to show **App Settings → Debug**, then:

1. On macOS and Windows, try **Reliable Paste (Beta)**: DanyWhere then waits until the app has read the transcript before it restores the clipboard.
2. Otherwise raise **Paste Delay (After)**, the wait before DanyWhere restores your previous clipboard (on macOS and Windows a second at least, whatever it says). **Paste Delay (Before)** is the wait before it presses the paste keys and helps when nothing is pasted at all.

## Models of your own

DanyWhere picks up speech models as `.gguf` files that you put into its models folder (the folders are listed in the README under [Networks that block model downloads](../../README.md#networks-that-block-model-downloads)), as well as models already in the shared Hugging Face cache (`~/.cache/huggingface/hub`). Restart DanyWhere if a new file doesn't show up under **Models**. Keep the file names as they are.

Only the model families DanyWhere runs itself are picked up: Whisper, Parakeet with a transducer head (TDT or RNN-T, Nemotron among them), Canary and Qwen3-ASR. Whisper files in the old `.bin` format and models of other families (Moonshine, SenseVoice, GigaAM, Cohere, Granite, Voxtral and others) no longer run. **Models** names those in its folder and deletes them on request; a model of the Hugging Face cache stays there for the tools that share it.

## Linux: crashes at startup or an unstable window

Try these in order. Quit DanyWhere completely, its tray icon included, before trying a setting.

1. **Install or reinstall `gtk-layer-shell`**, which DanyWhere uses for its recording overlay: `libgtk-layer-shell0` on Debian and Ubuntu, `gtk-layer-shell` on Fedora and Arch Linux. A broken copy, for example after a partial upgrade, can crash DanyWhere before its window shows.
2. **Start without the layer shell:** `DANYWHERE_NO_GTK_LAYER_SHELL=1 danywhere`. The overlay then is an ordinary window kept on top. This was reported to help on KDE Plasma with Wayland. A new installation started this way has **Overlay** set to **None** out of the box, as on any desktop without the layer shell; an installation that exists keeps the overlay it has stored.
3. **Choose the WebKit renderer yourself.** DanyWhere picks one from the WebKitGTK version it runs with: from 2.54 on it sets `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`, before that `WEBKIT_DISABLE_DMABUF_RENDERER=1`. A value you set yourself wins:

   ```bash
   # the renderer without the compositor (on 2.54 the overlay may lose parts of its picture)
   WEBKIT_DISABLE_DMABUF_RENDERER=1 danywhere
   # let WebKit use DMA-BUF (may bring back crashes with some graphics drivers)
   WEBKIT_DISABLE_DMABUF_RENDERER=0 danywhere
   ```

4. **The AppImage's window on Wayland:** on a Wayland session the AppImage runs as a Wayland app. `DANYWHERE_GDK_BACKEND=x11` in front of the AppImage's path runs it through Xwayland instead.

To keep a setting, put the variable into the launcher that starts DanyWhere, for example `Exec=env DANYWHERE_NO_GTK_LAYER_SHELL=1 danywhere` in a `.desktop` file of your own; an export in your shell profile doesn't reach apps started from the desktop menu. DanyWhere's own autostart writes its entry itself, so switch it off and use an entry of your own if the variable must apply at login too. If a workaround helps, tell us in an [issue](https://github.com/yaccob/DanyWhere/issues) with your distribution, desktop and session type.

## Windows: overlays and capture tools (`DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS`)

On Windows, DanyWhere tells the Vulkan loader to skip implicit layers, which overlay and screen capture tools install and which have caused crashes. Graphics acceleration stays on, and nothing changes for other apps. To keep the layers, for example for a tool that picks the graphics card, quit DanyWhere with its tray icon, then start it from PowerShell:

```powershell
$env:DANYWHERE_KEEP_VULKAN_IMPLICIT_LAYERS = "1"
& "$env:LOCALAPPDATA\DanyWhere\danywhere.exe"
```

For a portable installation, use the path of its `danywhere.exe`. The setting applies only to DanyWhere started from that PowerShell window. A `VK_LOADER_LAYERS_DISABLE` you set yourself is kept as it is.
