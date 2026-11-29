# DanyWhere on Ubuntu 26.04 GNOME Wayland

Written for Ubuntu 26.04.1 LTS with GNOME on Wayland and tested there with Handy 0.9.8, the app DanyWhere began as; the steps below are adapted to DanyWhere but not tested with it yet. The manual's chapter [Setting up DanyWhere on Linux](https://yaccob.github.io/DanyWhere/troubleshooting/linux/) explains the background.

The fix is to use `ydotool` for the paste keys and DanyWhere's keyboard implementation **Read the keyboard directly** for shortcuts.

_Note: Run commands one by one in terminal_

## 1. Check Wayland and uinput

```bash
echo "$XDG_SESSION_TYPE"
id
ls -l /dev/uinput
grep -R 'uinput' /etc/udev/rules.d /usr/lib/udev/rules.d 2>/dev/null
```

You should be using `Wayland`, be in the `input` group, and have `/dev/uinput` owned by `root:input` with mode `0660`. Ubuntu provides the required udev rule in `80-uinput.rules`.

If you are not in `input`:

```bash
sudo usermod -aG input "$USER"
```

Log out, back in — **and check the user manager**, because with autologin it survives logout and spawns every new session with the old group list, so logging out and back in is not enough:

```bash
# was the manager started before the group change?
ps -o pid,lstart -p "$(systemctl show --property=MainPID --value user@$(id -u))"

# if it predates the change (or the group is still missing after re-login):
sudo systemctl restart user@$(id -u)
```

A reboot also works. Restart DanyWhere afterwards.

## 2. Install and test ydotool

```bash
sudo apt install ydotool
systemctl --user start ydotool
systemctl --user status ydotool --no-pager
ydotool type "HELLO FROM YDOTOOL"
```

The service should show `active (running)` and the test should type into the focused application. DanyWhere then presses the paste keys with `ydotool` by itself; on GNOME it doesn't try `wtype`, which GNOME doesn't support.

## 3. Configure DanyWhere

1. Open **Application Settings → Accessibility** and set **Keyboard Implementation** to **Read the keyboard directly** (up to 0.6.2: **Handy Keys**).
2. Only if you use the **Direct** paste method: open **Defaults → Advanced → Output** and set **Typing Tool** to `ydotool`.

Restart DanyWhere:

```bash
pkill danywhere
danywhere --start-hidden &
```

For the AppImage, run the AppImage file with `--start-hidden` instead of `danywhere`.

Check DanyWhere's log (**Application Settings → Storage → Log Directory** shows where it is) for:

```text
handy-keys manager thread started
handy-keys shortcuts initialized
```

Then use your DanyWhere shortcut and test dictation.

## 4. Keep the overlay hidden

On GNOME, the overlay is a regular window that can take the focus, so nothing is pasted. Keep **Defaults → Advanced → Output → Overlay** on **None**, the factory setting on Linux.

## 5. Install wl-clipboard

DanyWhere uses `wl-copy` on Wayland when it is installed:

```bash
sudo apt install wl-clipboard
```

## 6. Non-QWERTY keyboard layouts

`ydotool` sends physical keys, so the built-in paste methods fail on layouts such as bépo or Dvorak: Ctrl+V presses the QWERTY `V` key, and Shift+Insert breaks while a modifier of your shortcut is still held.

Use an external script instead: it presses Ctrl and the key that types `v` on your layout, `KEY_U` (22) on bépo or `KEY_DOT` (52) on Dvorak (codes in `/usr/include/linux/input-event-codes.h`). DanyWhere passes the text to the script as its first argument.

Create `~/.local/bin/danywhere-paste`, here for bépo:

```sh
#!/bin/sh
printf '%s' "$1" | wl-copy
sleep 0.1
ydotool key 29:1 22:1 22:0 29:0
```

```bash
chmod +x ~/.local/bin/danywhere-paste
```

Set **Defaults → Advanced → Output → Paste Method** to **External Script** with this path.
