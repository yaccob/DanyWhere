#!/usr/bin/env bash
# Inside the virtual machine, as root: everything the measurement needs, the package under test included.
set -euxo pipefail
export DEBIAN_FRONTEND=noninteractive
systemctl disable --now unattended-upgrades apt-daily.timer apt-daily-upgrade.timer 2>/dev/null || true
echo force-unsafe-io > /etc/dpkg/dpkg.cfg.d/unsafe
apt-get update -q
apt-get install -y -q --no-install-recommends \
  xserver-xorg-core xserver-xorg-input-libinput xserver-xorg-video-fbdev x11-utils x11-xserver-utils xdotool openbox \
  sway xwayland wev seatd kbd libinput-tools \
  dbus dbus-user-session pulseaudio pulseaudio-utils libasound2-plugins \
  python3-evdev evtest procps psmisc util-linux \
  gsettings-desktop-schemas at-spi2-core fonts-dejavu-core xdg-utils
apt-get install -y -q --no-install-recommends /home/tester/kit/danywhere.deb
cp /usr/bin/danywhere /home/tester/kit/danywhere-released
chmod 755 /home/tester/kit/danywhere-watchman
# Built on another Ubuntu: every library it asks for has to be here.
if ldd /home/tester/kit/danywhere-watchman | grep 'not found'; then exit 1; fi
/home/tester/kit/danywhere-released --version
/home/tester/kit/danywhere-watchman --version
# DanyWhere's manual asks for both: the group input, and writing to /dev/uinput.
usermod -aG video,render,input,audio tester
modprobe uinput || true
echo 'KERNEL=="uinput", GROUP="input", MODE="0660"' > /etc/udev/rules.d/70-uinput.rules
udevadm control --reload
udevadm trigger --name-match=uinput || true
chgrp input /dev/uinput
chmod 0660 /dev/uinput
systemctl disable --now seatd 2>/dev/null || true
loginctl enable-linger tester
mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
for _ in $(seq 20); do [ -d /run/user/1000 ] && break; sleep 0.5; done
sudo -u tester XDG_RUNTIME_DIR=/run/user/1000 systemctl --user mask --now pulseaudio.service pulseaudio.socket || true
printf 'pcm.!default pulse\nctl.!default pulse\n' > /home/tester/.asoundrc
chown tester: /home/tester/.asoundrc
{ uname -a; dpkg-query -W xserver-xorg-core libinput10 sway xwayland seatd danywhere 'dany-where*' 2>/dev/null || true
  ls -l /dev/uinput /dev/input /dev/dri; id tester; cat /proc/bus/input/devices; } > /home/tester/kit/system.txt 2>&1
