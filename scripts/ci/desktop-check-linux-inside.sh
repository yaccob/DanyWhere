#!/usr/bin/env bash
# Runs one dictation of the installed DanyWhere under a compositor without a screen, inside the container that
# scripts/ci/desktop-check-linux.sh starts, and leaves what scripts/ci/desktop-check-verdict.py reads.
#
#   desktop-check-linux-inside.sh <variant> <out folder> <recording.wav> <model file>
#
#   variant: layer   the overlay through gtk-layer-shell
#            window  DANYWHERE_NO_GTK_LAYER_SHELL=1: the overlay as a regular Wayland window, as under GNOME
#            x11     DANYWHERE_GDK_BACKEND=x11: the overlay as an X11 window through Xwayland
#
# What happens, in this order:
#   1. The model is linked into the app's models folder, and a settings file chooses it with the Live overlay. It
#      pastes nothing and watches no key (the container has no text field and no keyboard), plays no sound, looks for
#      no update.
#   2. A session bus, PulseAudio with a virtual microphone (a null sink whose monitor is the default source) and sway
#      with the headless backend and software rendering.
#   3. The app, started hidden. When its log says that it listens for signals: one picture of the idle screen, then
#      SIGUSR2 starts a recording, the recording file plays into the virtual microphone, SIGUSR2 stops it. grim takes
#      a picture of the screen about four times a second from the start signal until some seconds after the stop.
#   4. The app's log, History (a copy the database writes itself, so that nothing still in its journal is missing),
#      the pictures and the logs of sway, PulseAudio and the app's standard output go to the out folder.
#
# Nothing here judges the dictation: the verdict does, from the out folder. Exit code 0 when the dictation ran to its
# end (also when the app died in it: events.log says so), 1 when the compositor or the app did not come up, 2 on wrong
# use.
#
# Environment, for trials and for the test (scripts/ci/desktop-check-linux.test.ts):
#   DESKTOP_CHECK_APP         the program, default /usr/bin/danywhere
#   DESKTOP_CHECK_IDENTIFIER  the app's identifier, which names its data folder, default com.yaccob.danywhere
#   DESKTOP_CHECK_LANGUAGE    the language the recording is in, default en
#   DESKTOP_CHECK_PAUSES      four pauses in seconds: after the app is up, between the start signal and the audio,
#                             between the audio's end and the stop signal, after the stop signal; default "8 3 2 10"
#   DESKTOP_CHECK_PATIENCE    how many seconds the compositor and the app may each take to come up, default 60
set -u

usage() {
  echo "usage: $0 layer|window|x11 <out folder> <recording.wav> <model file>" >&2
  exit 2
}

if [ "${1:-}" = "--session" ]; then
  session=1
  shift
else
  session=0
fi
[ $# -eq 4 ] || usage
variant=$1
out=$2
recording=$3
model=$4
case "$variant" in
  layer | window | x11) ;;
  *) usage ;;
esac

app=${DESKTOP_CHECK_APP:-/usr/bin/danywhere}
identifier=${DESKTOP_CHECK_IDENTIFIER:-com.yaccob.danywhere}
language=${DESKTOP_CHECK_LANGUAGE:-en}
read -r pause_up pause_before pause_after pause_end <<< "${DESKTOP_CHECK_PAUSES:-8 3 2 10}"
patience=${DESKTOP_CHECK_PATIENCE:-60}
data="$HOME/.local/share/$identifier"
model_file=$(basename "$model")
# The id the catalog gives the preview's model (PREVIEW_MODEL_ID in src-tauri/crates/danywhere-core/src/live_preview.rs).
model_id="handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/$model_file"

# The clock with milliseconds, the same for the events and the pictures; date's %N is not everywhere.
stamp() { python3 -c 'import datetime; print(datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S.%f")[:-3])'; }
now_ms() { python3 -c 'import time; print(int(time.time() * 1000))'; }
event() {
  echo "$(stamp) $*" >> "$out/events.log"
  echo "$variant: $*"
}

if [ "$session" -eq 0 ]; then
  [ -f "$recording" ] || { echo "no recording at $recording" >&2; exit 2; }
  [ -f "$model" ] || { echo "no model at $model" >&2; exit 2; }
  rm -rf "$out"
  mkdir -p "$out/shots" "$data/models"
  export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/tmp/desktop-check-xdg}
  mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
  mkdir -p /tmp/.X11-unix 2> /dev/null && chmod 1777 /tmp/.X11-unix 2> /dev/null
  ln -sf "$model" "$data/models/$model_file"
  cat > "$data/settings_store.json" << EOF
{
  "settings": {
    "onboarding_completed": true,
    "selected_model": "$model_id",
    "selected_language": "$language",
    "spoken_languages": ["$language"],
    "overlay_style": "live",
    "keyboard_implementation": "none",
    "paste_method": "none",
    "audio_feedback": false,
    "update_checks_enabled": false,
    "autostart_enabled": false,
    "start_hidden": true
  }
}
EOF
  cp "$data/settings_store.json" "$out/settings-before.json"
  mkdir -p "$HOME/.config/sway"
  printf 'output HEADLESS-1 resolution 1280x720 scale 1\noutput * bg #303030 solid_color\nxwayland enable\nfor_window [app_id="danywhere"] floating enable\n' > "$HOME/.config/sway/config"
  dbus-run-session -- bash "$0" --session "$variant" "$out" "$recording" "$model"
  code=$?
  # The container runs as root; whoever reads the folder outside does not.
  chmod -R a+rwX "$out" 2> /dev/null
  exit "$code"
fi

# --- inside the session bus -------------------------------------------------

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

# A container cannot start sway with its file capability; a copy has none.
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
compositor="$XDG_RUNTIME_DIR/sway"
cp "$(command -v sway)" "$compositor"
"$compositor" > "$out/sway.log" 2>&1 &
sway_pid=$!
app_pid=""

finish() {
  [ -n "$app_pid" ] && kill "$app_pid" 2> /dev/null
  swaymsg exit > /dev/null 2>&1
  kill "$sway_pid" 2> /dev/null
  pulseaudio --kill > /dev/null 2>&1
}

up=0
for _ in $(seq 1 "$patience"); do
  if [ -S "$XDG_RUNTIME_DIR/wayland-1" ]; then
    up=1
    break
  fi
  sleep 1
done
if [ "$up" -eq 0 ]; then
  event "the compositor did not come up within $patience s"
  echo "ERROR: sway opened no Wayland socket within $patience s; its log:" >&2
  tail -20 "$out/sway.log" >&2
  finish
  exit 1
fi
export WAYLAND_DISPLAY=wayland-1
case "$variant" in
  window) export DANYWHERE_NO_GTK_LAYER_SHELL=1 ;;
  x11)
    export DANYWHERE_GDK_BACKEND=x11
    export DISPLAY=:0
    ;;
esac

event "app start"
"$app" --start-hidden > "$out/app-stdout.log" 2> "$out/app-stderr.log" &
app_pid=$!
up=0
for _ in $(seq 1 "$patience"); do
  if grep -q -s "Signal handler registered" "$data"/logs/*.log; then
    up=1
    break
  fi
  kill -0 "$app_pid" 2> /dev/null || break
  sleep 1
done
if [ "$up" -eq 0 ]; then
  event "the app did not start: no log line that it listens for signals within $patience s"
  echo "ERROR: the app did not start; its standard error and its log:" >&2
  tail -20 "$out/app-stderr.log" >&2
  cp "$data"/logs/*.log "$out/" 2> /dev/null
  tail -20 "$out"/danywhere*.log >&2 2> /dev/null
  finish
  exit 1
fi
sleep "$pause_up"

grim -t ppm "$out/shots/idle.ppm" 2>> "$out/grim.log"
event "idle picture"

# Pictures all through the dictation, each named after the milliseconds since the start signal.
touch "$out/shooting"
signal_ms=$(now_ms)
(
  n=0
  while [ -f "$out/shooting" ]; do
    n=$((n + 1))
    grim -t ppm "$(printf '%s/shots/shot-%03d_%06dms.ppm' "$out" "$n" "$(($(now_ms) - signal_ms))")" 2>> "$out/grim.log"
    sleep 0.2
  done
) &
shooter=$!
kill -USR2 "$app_pid" 2> /dev/null
event "signal start"
sleep "$pause_before"
event "audio start"
paplay --device=micfeed "$recording"
event "audio end"
sleep "$pause_after"
kill -USR2 "$app_pid" 2> /dev/null
event "signal stop"
sleep "$pause_end"
rm -f "$out/shooting"
wait "$shooter" 2> /dev/null
event "shots done"

if kill -0 "$app_pid" 2> /dev/null; then
  event "app alive at the end: yes"
else
  event "app alive at the end: no"
fi
cp "$data"/logs/*.log "$out/" 2> /dev/null
cp "$data/settings_store.json" "$out/settings-after.json" 2> /dev/null
if [ -f "$data/history.db" ]; then
  python3 -c 'import sqlite3, sys
database = sqlite3.connect(sys.argv[1])
database.execute("VACUUM INTO ?", (sys.argv[2],))' "$data/history.db" "$out/history.db" 2>> "$out/history-copy.log" ||
    cp "$data/history.db" "$out/history.db"
fi
finish
exit 0
