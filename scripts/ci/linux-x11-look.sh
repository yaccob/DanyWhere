#!/usr/bin/env bash
# Starts an X11 session without a screen, with a real window manager and a virtual microphone, and runs
# scripts/ci/linux-x11-look.py in it.
#
#   linux-x11-look.sh xfwm4|openbox <out folder> <arguments of linux-x11-look.py>...
#
# Its exit code is the script's: 0 when everything was as expected.
set -euo pipefail

if [ "${1:-}" != "--session" ]; then
  wm=$1
  mkdir -p "$2"
  out=$(cd "$2" && pwd)
  shift 2
  export DISPLAY=:77
  Xvfb :77 -screen 0 1600x1000x24 -noreset > "$out/xvfb.log" 2>&1 &
  xvfb=$!
  trap 'kill "$xvfb" 2> /dev/null || true' EXIT
  for _ in $(seq 1 40); do
    xdpyinfo > /dev/null 2>&1 && break
    sleep 0.25
  done
  unset WAYLAND_DISPLAY
  export XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=XFCE GDK_BACKEND=x11 QT_QPA_PLATFORM=xcb MOZ_ENABLE_WAYLAND=0
  export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp/look-runtime}"
  mkdir -p "$XDG_RUNTIME_DIR" 2> /dev/null || { export XDG_RUNTIME_DIR=/tmp/look-runtime; mkdir -p "$XDG_RUNTIME_DIR"; }
  chmod 700 "$XDG_RUNTIME_DIR" || true
  code=0
  dbus-run-session -- bash "$0" --session "$wm" "$out" "$@" || code=$?
  exit "$code"
fi

wm=$2
out=$3
shift 3

pulseaudio -n --daemonize=yes --exit-idle-time=-1 --log-target="file:$out/pulseaudio.log" \
  -L "module-native-protocol-unix" \
  -L "module-null-sink sink_name=speakers" \
  -L "module-null-sink sink_name=micfeed" \
  -L "module-remap-source master=micfeed.monitor source_name=virtmic"
for _ in $(seq 1 20); do
  pactl info > /dev/null 2>&1 && break
  sleep 0.5
done
pactl set-default-sink speakers
pactl set-default-source virtmic

case "$wm" in
  xfwm4)
    xfwm4 --compositor=on > "$out/wm.log" 2>&1 &
    xfce4-panel > "$out/panel.log" 2>&1 &
    ;;
  openbox) openbox > "$out/wm.log" 2>&1 & ;;
  *)
    echo "ERROR: no window manager $wm" >&2
    exit 2
    ;;
esac
sleep 3
xprop -root _NET_SUPPORTING_WM_CHECK _NET_ACTIVE_WINDOW || true

code=0
python3 "$(dirname "$0")/linux-x11-look.py" "$@" || code=$?
pulseaudio --kill > /dev/null 2>&1 || true
exit "$code"
