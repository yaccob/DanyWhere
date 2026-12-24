// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/desktop-check-linux.test.ts
//
// The desktop check for Linux against stand-ins, without a container, a
// compositor, a sound server or the app:
//   - scripts/ci/desktop-check-linux-inside.sh, which runs one dictation
//     inside the container, against stand-ins for sway, grim, PulseAudio and
//     DanyWhere. What it leaves must be what
//     scripts/ci/desktop-check-verdict.py reads, so each run ends with that
//     script's verdict.
//   - scripts/ci/desktop-check-linux.sh, which builds the image and runs the
//     variants, against a stand-in for docker.
//   - scripts/ci/desktop-check-linux-install.sh, which puts the package into
//     the image, an rpm or an AppImage, against stand-ins for dnf, rpm and
//     an AppImage.
//
// No verdict here hangs on how fast the computer is. The inside script's
// pauses are words ("before", "audio", …) for a stand-in for sleep, which
// ends each when what the pause is there for has happened: the app took the
// signal, enough pictures were taken, the text is in History. The clock only
// ends a wait for something that never comes (GIVE_UP_S), and then the test
// says what was waited for. (With pauses of fixed length a busy computer
// took 6 pictures where the test asks for 8.)
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const INSIDE = resolve(import.meta.dir, "desktop-check-linux-inside.sh");
const OUTSIDE = resolve(import.meta.dir, "desktop-check-linux.sh");
const VERDICT = resolve(import.meta.dir, "desktop-check-verdict.py");
const INSTALL = resolve(import.meta.dir, "desktop-check-linux-install.sh");
const CONTAINERFILE = resolve(
  import.meta.dir,
  "desktop-check-linux.Containerfile",
);
const SPOKEN =
  "And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country.";
const MODEL_FILE = "nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";
const MODEL_ID = `handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/${MODEL_FILE}`;
const IDENTIFIER = "com.yaccob.danywhere";

/** How many pictures of a dictation the test asks for. */
const PICTURES = 8;
/** How long a stand-in waits for something before it gives up, in seconds:
 * only an end for what never comes. */
const GIVE_UP_S = 25;
/** How often the script looks for a compositor or an app that never comes. */
const PATIENCE = 3;
const REAL_SLEEP = Bun.which("sleep") ?? "/bin/sleep";

const sandboxes: string[] = [];

function sandbox(): string {
  const dir = mkdtempSync(join(tmpdir(), "desktop-check-linux-"));
  sandboxes.push(dir);
  return dir;
}

function program(dir: string, name: string, body: string): void {
  writeFileSync(join(dir, name), body);
  chmodSync(join(dir, name), 0o755);
}

// --- the dictation inside the container ------------------------------------

/** The stand-in for DanyWhere: writes the log the app writes, toggles a
 * recording on SIGUSR2, lets its overlay's text grow while it records and
 * stores the sentence in History. `FAKE_APP` names what goes wrong. Its log
 * says that it listens for signals only once it does. */
const FAKE_APP = `#!/usr/bin/env python3
import datetime, json, os, signal, sqlite3, sys, time

fault = os.environ.get("FAKE_APP", "")
state = os.environ["FAKE_STATE"]
data = os.path.join(os.environ["HOME"], ".local/share/${IDENTIFIER}")
with open(os.path.join(state, "app-calls"), "a") as calls:
    calls.write(json.dumps({
        "args": sys.argv[1:],
        "layer_off": os.environ.get("DANYWHERE_NO_GTK_LAYER_SHELL", ""),
        "backend": os.environ.get("DANYWHERE_GDK_BACKEND", ""),
        "wayland": os.environ.get("WAYLAND_DISPLAY", ""),
        "settings": json.load(open(os.path.join(data, "settings_store.json"))),
        "model": os.path.exists(os.path.join(data, "models", "${MODEL_FILE}")),
    }) + "\\n")
if fault == "no-start":
    time.sleep(30)
    sys.exit(1)
os.makedirs(os.path.join(data, "logs"), exist_ok=True)
log = open(os.path.join(data, "logs", "danywhere.log"), "a", buffering=1)
def say(module, level, text):
    log.write(datetime.datetime.now().strftime("[%Y-%m-%d][%H:%M:%S]") + f"[{module}][{level}] {text}\\n")
x11 = os.environ.get("DANYWHERE_GDK_BACKEND") == "x11"
say("danywhere_app_lib", "INFO", "DanyWhere 0.9.5 (commit 0123456789abcdef0123456789abcdef01234567)")
say("danywhere_app_lib", "INFO", 'GTK backend: GDK_BACKEND=Some("x11")' if x11 else "GTK backend: GDK_BACKEND=None")
if x11 or os.environ.get("DANYWHERE_NO_GTK_LAYER_SHELL") == "1":
    say("danywhere_app_lib::overlay", "DEBUG", "GTK layer shell not available, falling back to regular window")
else:
    say("danywhere_app_lib::overlay", "DEBUG", "GTK layer shell initialized for overlay window")

signals = []
signal.signal(signal.SIGUSR2, lambda *_: signals.append(time.time()))
with open(os.path.join(state, "app-pid"), "w") as noted:
    noted.write(str(os.getpid()))
say("danywhere_app_lib::signal_handle", "DEBUG", "Signal handler registered (SIGUSR2; SIGUSR1 is left to WebKitGTK)")
overlay = os.path.join(state, "overlay")
recording = False
updates = 0
handled = 0
while True:
    time.sleep(0.1)
    if len(signals) > handled:
        handled += 1
        say("danywhere_app_lib::signal_handle", "DEBUG", "Received SIGUSR2")
        with open(os.path.join(state, "signals"), "a") as seen:
            seen.write("SIGUSR2\\n")
        if not recording:
            recording = True
            if fault == "dies":
                sys.exit(1)
            say("danywhere_transcription::transcription::live::helper_stream", "INFO", "Live streaming transcription started in the helper (model '${MODEL_ID}', backend 'cpu', language None)")
        else:
            recording = False
            if os.path.exists(overlay):
                os.remove(overlay)
            say("danywhere_transcription::transcription::live::helper_stream", "INFO", "Live transcription in the helper: 2.00 s of audio, its text 60 ms after the end")
            say("danywhere_transcription::speech_host", "INFO", f"Speech host: stream 1 of process 1 ended after 2.00 s of audio and {updates} updates; first text: after 0.30 s of audio (0.40 s after its start); first confirmed text: after 2.00 s of audio (2.06 s after its start)")
            db = sqlite3.connect(os.path.join(data, "history.db"))
            db.execute("CREATE TABLE IF NOT EXISTS transcription_history (id INTEGER PRIMARY KEY AUTOINCREMENT, transcription_text TEXT NOT NULL)")
            db.execute("INSERT INTO transcription_history (transcription_text) VALUES (?)", ("${SPOKEN}",))
            db.commit()
            db.close()
            open(os.path.join(state, "stored"), "w").close()
    if recording and time.time() - signals[handled - 1] > 0.3:
        updates += 1
        with open(overlay + ".new", "w") as picture:
            picture.write(str(updates))
        os.replace(overlay + ".new", overlay)
`;

/** What the stand-ins for sleep and paplay wait with: `wait.py <pause>` ends
 * when what the pause is there for has happened. It reads the journal, to
 * which each stand-in adds a line for what it did. */
const WAIT = `#!/usr/bin/env python3
import datetime, os, re, sys, time

pause = sys.argv[1]
state = os.environ["FAKE_STATE"]
out = os.environ["FAKE_OUT"]
app_dies = os.environ.get("FAKE_APP") == "dies"
journal = os.path.join(state, "journal")
gave_up = os.path.join(state, "gave-up")

def note(line):
    with open(journal, "a") as lines:
        lines.write(line + "\\n")

def pictures():
    """The dictation's pictures so far: the milliseconds in the name, and the overlay's update it shows."""
    with open(journal) as lines:
        found = re.findall(r"^picture shot-\\d+_(\\d+)ms\\.ppm (\\d+)$", lines.read(), re.M)
    return [(int(ms), int(update)) for ms, update in found]

def event(name):
    with open(os.path.join(out, "events.log")) as lines:
        for line in lines:
            if line.rstrip().endswith(" " + name):
                return datetime.datetime.strptime(line[:23], "%Y-%m-%d %H:%M:%S.%f")

def app_took_the_signal():
    if not app_dies:
        return os.path.exists(os.path.join(state, "signals"))
    with open(os.path.join(state, "app-pid")) as noted:
        try:
            os.kill(int(noted.read()), 0)
        except ProcessLookupError:
            return True
    return False

def text_is_stored():
    return app_dies or os.path.exists(os.path.join(state, "stored"))

def two_more_pictures():
    # Two: the first may have been begun before the pause.
    return len(pictures()) >= before + 2

def pictures_enough():
    return len(pictures()) >= ${PICTURES}

def overlay_changed():
    # What the verdict asks for, by its own reckoning: three different pictures within the audio's time.
    if app_dies:
        return True
    start = event("signal start")
    begin = (event("audio start") - start).total_seconds() * 1000
    end = (datetime.datetime.now() - start).total_seconds() * 1000
    return len({update for ms, update in pictures() if update and begin <= ms <= end}) >= 3

def words_before_the_end():
    # The verdict reads the log's times to the second, so the first words count as up to 1.4 s after the stream's
    # start. The app's stand-in updates its overlay every 0.1 s at most: the 16th comes later than that.
    return app_dies or any(update >= 16 for _, update in pictures())

def compositor_is_up():
    return os.path.exists(os.path.join(os.environ["XDG_RUNTIME_DIR"], "wayland-1"))

wanted = {
    "compositor": [compositor_is_up],
    "before": [app_took_the_signal],
    "audio": [overlay_changed, words_before_the_end],
    "after": [],
    "end": [text_is_stored],
}[pause]
if os.environ["FAKE_PICTURES"] == "all through" and pause != "compositor":
    wanted.append(two_more_pictures)
    if pause == "audio":
        wanted.append(pictures_enough)
note("pause " + pause)
before = len(pictures())
until = time.monotonic() + ${GIVE_UP_S}
for came in wanted:
    # Once one wait was in vain, the rest of the dictation is not waited for.
    while not os.path.exists(gave_up) and not came():
        if time.monotonic() > until:
            with open(gave_up, "w") as said:
                said.write(f"in the pause '{pause}' this never came: {came.__name__}")
        time.sleep(0.05)
`;

/** The stand-ins for what the image brings. sway opens the socket a
 * compositor opens; grim writes the screen as the app's stand-in has it: 64 by
 * 36 pixels of the digit 0, the overlay's update in the last of them. */
function toolbox(dir: string): string {
  const bin = join(dir, "bin");
  mkdirSync(bin);
  program(
    bin,
    "sway",
    `#!/usr/bin/env python3
import os, socket, sys, time
if os.environ.get("FAKE_SWAY") == "no-socket":
    time.sleep(30)
    sys.exit(1)
sock = socket.socket(socket.AF_UNIX)
sock.bind(os.path.join(os.environ["XDG_RUNTIME_DIR"], "wayland-1"))
sock.listen(1)
time.sleep(120)
`,
  );
  program(
    bin,
    "grim",
    `#!/bin/sh
[ "$1 $2" = "-t ppm" ] || exit 9
update=$(cat "$FAKE_STATE/overlay" 2> /dev/null)
printf 'P6\\n64 36\\n255\\n%06912d' "\${update:-0}" > "$3"
echo "picture \${3##*/} \${update:-0}" >> "$FAKE_STATE/journal"
`,
  );
  program(bin, "wait.py", WAIT);
  // The script's own short pauses are noted and cut short, and a compositor
  // that comes is up after the first look for it; the script's long pauses
  // (DESKTOP_CHECK_PAUSES) are words, and end with what they are there for.
  program(
    bin,
    "sleep",
    `#!/bin/sh
case "$1" in
  1)
    if grep -q "app start" "$FAKE_OUT/events.log" 2> /dev/null; then
      echo "look for the app" >> "$FAKE_STATE/journal"
    else
      echo "look for the compositor" >> "$FAKE_STATE/journal"
      [ -n "$FAKE_SWAY" ] || exec wait.py compositor
    fi
    exec "${REAL_SLEEP}" 0.1 ;;
  [0-9]*) echo "sleep $1" >> "$FAKE_STATE/journal"; exec "${REAL_SLEEP}" 0.1 ;;
  up) exit 0 ;;
esac
exec wait.py "$1"
`,
  );
  const noted = (name: string, then: string) =>
    program(
      bin,
      name,
      `#!/bin/sh\necho "${name} $*" >> "$FAKE_STATE/tool-calls"\n${then}\n`,
    );
  noted("pulseaudio", "exit 0");
  noted("pactl", "exit 0");
  noted("swaymsg", "exit 0");
  noted("paplay", "exec wait.py audio");
  // dbus-run-session -- <command>: the command, in this session.
  program(bin, "dbus-run-session", `#!/bin/sh\nshift\nexec "$@"\n`);
  program(bin, "danywhere", FAKE_APP);
  return bin;
}

type Dictation = {
  code: number | null;
  output: string;
  out: string;
  state: string;
  appCalls: Array<Record<string, unknown>>;
  toolCalls: string[];
  /** What the stand-ins did, in its order: "picture <file> <the overlay's
   * update>", "sleep <seconds>", "look for <the compositor or the app>" and
   * "pause <name>". */
  journal: string[];
  /** What a stand-in waited for in vain, or "". */
  gaveUp: string;
};

function dictate(
  variant: string,
  faults: Record<string, string> = {},
): Dictation {
  const dir = sandbox();
  const bin = toolbox(dir);
  const out = join(dir, "out");
  const state = join(dir, "state");
  for (const folder of ["home", "state", "xdg", "speech"])
    mkdirSync(join(dir, folder));
  writeFileSync(join(dir, "speech", MODEL_FILE), "a model");
  writeFileSync(join(dir, "speech", "jfk.wav"), "a recording");
  writeFileSync(join(state, "journal"), "");
  const good = Object.keys(faults).length === 0;
  const neverUp = faults.FAKE_SWAY || faults.FAKE_APP === "no-start";
  const result = spawnSync(
    "bash",
    [
      INSIDE,
      variant,
      out,
      join(dir, "speech", "jfk.wav"),
      join(dir, "speech", MODEL_FILE),
    ],
    {
      encoding: "utf8",
      timeout: 60_000,
      env: {
        ...process.env,
        ...faults,
        PATH: `${bin}:${process.env.PATH}`,
        HOME: join(dir, "home"),
        XDG_RUNTIME_DIR: join(dir, "xdg"),
        FAKE_STATE: state,
        FAKE_OUT: out,
        // One dictation is held up until pictures were taken in each of its
        // parts; the others go on once the verdict has what it reads.
        FAKE_PICTURES: good && variant === "layer" ? "all through" : "",
        DESKTOP_CHECK_APP: join(bin, "danywhere"),
        // The pauses of a real run, by name: before the dictation, before the
        // audio, after it, after the stop signal.
        DESKTOP_CHECK_PAUSES: "up before after end",
        // How many looks the compositor and the app get to come up: a few
        // where they never do, else more than a busy computer needs.
        DESKTOP_CHECK_PATIENCE: String(neverUp ? PATIENCE : 500),
      },
    },
  );
  const lines = (path: string) =>
    existsSync(path)
      ? readFileSync(path, "utf8").split("\n").filter(Boolean)
      : [];
  return {
    code: result.status,
    output: `${result.stdout ?? ""}${result.stderr ?? ""}`,
    out,
    state,
    appCalls: lines(join(state, "app-calls")).map((text) => JSON.parse(text)),
    toolCalls: lines(join(state, "tool-calls")),
    journal: lines(join(state, "journal")),
    gaveUp: lines(join(state, "gave-up")).join("\n"),
  };
}

const dictations = new Map<string, Dictation>();

/** The dictation of a variant in which nothing goes wrong: one run, which
 * every test that asks for it reads. */
function goodDictation(variant: string): Dictation {
  const run = dictations.get(variant) ?? dictate(variant);
  dictations.set(variant, run);
  return run;
}

function verdictOf(run: Dictation, variant: string) {
  const result = spawnSync(
    "python3",
    [VERDICT, run.out, "--variant", variant, "--expect", SPOKEN],
    { encoding: "utf8", timeout: 60_000 },
  );
  return {
    code: result.status,
    output: `${result.stdout ?? ""}${result.stderr ?? ""}`,
  };
}

const tests: Array<[string, () => void]> = [];
const test = (name: string, body: () => void) => tests.push([name, body]);

for (const variant of ["layer", "window", "x11"]) {
  test(`one dictation leaves what the verdict reads, and it passes (${variant})`, () => {
    const run = goodDictation(variant);
    assert.equal(run.gaveUp, "", run.output);
    assert.equal(run.code, 0, run.output);
    const verdict = verdictOf(run, variant);
    assert.equal(verdict.code, 0, `${verdict.output}\n${run.output}`);
    assert.match(verdict.output, /VERDICT passed/);
  });
}

test("the app is started hidden, with the model, the settings and the variant's switch", () => {
  const layer = goodDictation("layer");
  assert.equal(layer.appCalls.length, 1, layer.output);
  const call = layer.appCalls[0] as {
    args: string[];
    layer_off: string;
    backend: string;
    wayland: string;
    model: boolean;
    settings: { settings: Record<string, unknown> };
  };
  assert.deepEqual(call.args, ["--start-hidden"]);
  assert.equal(call.layer_off, "");
  assert.equal(call.backend, "");
  assert.equal(call.wayland, "wayland-1");
  assert.equal(call.model, true);
  const settings = call.settings.settings;
  assert.equal(settings.selected_model, MODEL_ID);
  assert.equal(settings.overlay_style, "live");
  assert.equal(settings.selected_language, "en");
  assert.equal(settings.onboarding_completed, true);
  // Nothing is pasted and no key is watched: the check has no text field.
  assert.equal(settings.paste_method, "none");
  assert.equal(settings.keyboard_implementation, "none");
  assert.equal(settings.update_checks_enabled, false);

  const window = goodDictation("window").appCalls[0] as {
    layer_off: string;
    backend: string;
  };
  assert.equal(window.layer_off, "1");
  assert.equal(window.backend, "");
  const x11 = goodDictation("x11").appCalls[0] as {
    layer_off: string;
    backend: string;
  };
  assert.equal(x11.backend, "x11");
});

test("the events come in their order, the idle picture before the start signal", () => {
  const run = goodDictation("layer");
  assert.equal(run.gaveUp, "", run.output);
  const events = readFileSync(join(run.out, "events.log"), "utf8")
    .split("\n")
    .filter(Boolean);
  const names = events.map((text) => {
    const found = text.match(
      /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3} (.+)$/,
    );
    assert.ok(found, `an event with its date and time: ${text}`);
    return found[1];
  });
  const order = [
    "app start",
    "idle picture",
    "signal start",
    "audio start",
    "audio end",
    "signal stop",
    "shots done",
    "app alive at the end: yes",
  ];
  assert.deepEqual(
    names.filter((name) => order.includes(name)),
    order,
    run.output,
  );
  assert.deepEqual(
    readFileSync(join(run.state, "signals"), "utf8").trim().split("\n"),
    ["SIGUSR2", "SIGUSR2"],
  );
  const shots = readdirSync(join(run.out, "shots")).sort();
  assert.ok(shots.includes("idle.ppm"));
  const taken = shots.filter((name) => /^shot-\d{3}_\d{6}ms\.ppm$/.test(name));
  assert.ok(
    taken.length >= PICTURES,
    `pictures all through the dictation: ${taken.length}`,
  );
  // None is left out: they are numbered without a gap, and between two of
  // them the script pauses once, for a fifth of a second.
  assert.deepEqual(
    taken.map((name) => Number(name.slice(5, 8))),
    taken.map((_, index) => index + 1),
  );
  const shooting = run.journal
    .filter((line) => /^(picture shot-|sleep )/.test(line))
    .map((line) => line.replace(/^picture .*/, "picture"));
  const first = shooting.indexOf("picture");
  assert.deepEqual(
    shooting.slice(first),
    taken.flatMap(() => ["picture", "sleep 0.2"]),
  );
  // The recording goes into the virtual microphone, and the sound server has one.
  assert.ok(
    run.toolCalls.some((call) =>
      /^paplay --device=micfeed .*jfk\.wav$/.test(call),
    ),
  );
  assert.ok(
    run.toolCalls.some(
      (call) => call.startsWith("pulseaudio ") && call.includes("virtmic"),
    ),
  );
  assert.ok(run.toolCalls.includes("pactl set-default-source virtmic"));
  for (const kept of [
    "danywhere.log",
    "history.db",
    "app-stderr.log",
    "sway.log",
  ]) {
    assert.ok(existsSync(join(run.out, kept)), `${kept} is kept`);
  }
});

test("a variant that does not exist", () => {
  const run = dictate("kde");
  assert.equal(run.code, 2, run.output);
  assert.equal(run.appCalls.length, 0);
});

/** How often the script looked for something in vain. */
const looks = (run: Dictation, what: string) =>
  run.journal.filter((line) => line === `look for ${what}`).length;

test("the compositor does not come up", () => {
  const run = dictate("layer", { FAKE_SWAY: "no-socket" });
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /compositor|sway/i);
  assert.equal(run.appCalls.length, 0, "no app without a compositor");
  assert.equal(
    looks(run, "the compositor"),
    PATIENCE,
    "gives up after its patience",
  );
});

test("the app does not come up", () => {
  const run = dictate("layer", { FAKE_APP: "no-start" });
  assert.equal(run.code, 1, run.output);
  assert.match(run.output, /did not start|no log/i);
  assert.ok(
    !existsSync(join(run.state, "signals")),
    "no signal to an app that is not up",
  );
  assert.equal(looks(run, "the app"), PATIENCE, "gives up after its patience");
});

test("the app dies in the dictation: the run ends, and the verdict says so", () => {
  const run = dictate("layer", { FAKE_APP: "dies" });
  assert.equal(run.gaveUp, "", run.output);
  assert.equal(run.code, 0, run.output);
  assert.match(
    readFileSync(join(run.out, "events.log"), "utf8"),
    /app alive at the end: no/,
  );
  const verdict = verdictOf(run, "layer");
  assert.equal(verdict.code, 1, verdict.output);
  assert.match(verdict.output, /app: FAILED/);
});

// --- the image and the variants, from outside ------------------------------

/** The stand-in for docker: notes every call, and what a build's context
 * holds. A run writes what a dictation
 * leaves by calling the inside script's stand-in, or fails as FAKE_DOCKER
 * says: "build" (the image doesn't build) or "<variant>:setup" (that
 * variant's container ends with 1). */
const FAKE_DOCKER = `#!/bin/sh
echo "docker $*" >> "$FAKE_STATE/docker-calls"
case "$1" in
  build)
    for last in "$@"; do :; done
    ls "$last" > "$FAKE_STATE/context"
    [ "$FAKE_DOCKER" = build ] && { echo "the image does not build" >&2; exit 1; }
    exit 0 ;;
  run)
    for last in "$@"; do :; done
    variant=$(echo "$*" | sed -E 's/.* (layer|window|x11) .*/\\1/')
    [ "$FAKE_DOCKER" = "$variant:setup" ] && { echo "the compositor did not come up" >&2; exit 1; }
    echo "$variant" >> "$FAKE_STATE/variants"
    exit 0 ;;
esac
exit 0
`;

/** The stand-in for the verdict: passes, or fails for FAKE_VERDICT's variant. */
const FAKE_VERDICT = `#!/bin/sh
echo "verdict $*" >> "$FAKE_STATE/verdict-calls"
variant=$(echo "$*" | sed -E 's/.*--variant ([a-z0-9]+).*/\\1/')
if [ "$FAKE_VERDICT" = "$variant" ]; then
  echo "$variant: VERDICT FAILED: 1 of 5 checks"
  exit 1
fi
echo "$variant: VERDICT passed"
`;

type Outside = {
  code: number | null;
  output: string;
  docker: string[];
  verdicts: string[];
  context: string[];
  dir: string;
};

function outside(
  faults: Record<string, string> = {},
  args: string[] = [],
  packageName = "DanyWhere-0.9.5-1.x86_64.rpm",
): Outside {
  const dir = sandbox();
  const bin = join(dir, "bin");
  const state = join(dir, "state");
  for (const folder of ["bin", "state", "speech", "packages", "out"])
    mkdirSync(join(dir, folder));
  program(bin, "docker", FAKE_DOCKER);
  program(bin, "fake-verdict", FAKE_VERDICT);
  writeFileSync(join(dir, "speech", MODEL_FILE), "a model");
  writeFileSync(join(dir, "speech", "jfk.wav"), "a recording");
  writeFileSync(join(dir, "packages", packageName), "a package");
  const result = spawnSync(
    "bash",
    [
      OUTSIDE,
      "--package",
      join(dir, "packages", packageName),
      "--speech",
      join(dir, "speech"),
      "--expect",
      SPOKEN,
      "--out",
      join(dir, "out"),
      "--label",
      "sway on Fedora 44, x64",
      ...args,
    ],
    {
      encoding: "utf8",
      timeout: 60_000,
      env: {
        ...process.env,
        ...faults,
        PATH: `${bin}:${process.env.PATH}`,
        FAKE_STATE: state,
        DESKTOP_CHECK_VERDICT: join(bin, "fake-verdict"),
      },
    },
  );
  const lines = (name: string) =>
    existsSync(join(state, name))
      ? readFileSync(join(state, name), "utf8").split("\n").filter(Boolean)
      : [];
  return {
    code: result.status,
    output: `${result.stdout ?? ""}${result.stderr ?? ""}`,
    docker: lines("docker-calls"),
    verdicts: lines("verdict-calls"),
    context: lines("context").sort(),
    dir,
  };
}

test("the image is built once with the package, then each variant runs and is judged", () => {
  const run = outside();
  assert.equal(run.code, 0, run.output);
  const builds = run.docker.filter((call) => call.startsWith("docker build "));
  assert.equal(builds.length, 1, run.docker.join("\n"));
  assert.match(builds[0], /desktop-check-linux\.Containerfile/);
  const runs = run.docker.filter((call) => call.startsWith("docker run "));
  assert.equal(runs.length, 3, run.docker.join("\n"));
  for (const [index, variant] of ["layer", "window", "x11"].entries()) {
    assert.match(runs[index], new RegExp(` ${variant} `));
    // A container that is removed afterwards and reaches no network: the check needs none.
    assert.match(runs[index], / --rm /);
    assert.match(runs[index], / --network none /);
    assert.match(run.verdicts[index], new RegExp(`--variant ${variant}`));
    assert.ok(run.verdicts[index].includes(`--expect ${SPOKEN}`));
    assert.match(
      run.verdicts[index],
      /--label sway on Fedora 44, x64, layer|window|x11/,
    );
    assert.match(run.verdicts[index], /--frames /);
  }
  assert.match(run.output, /Desktop check of DanyWhere-0\.9\.5-1\.x86_64\.rpm/);
  for (const variant of ["layer", "window", "x11"]) {
    assert.match(run.output, new RegExp(`  ${variant}: passed`));
  }
});

test("the commit asked for goes on to the verdict", () => {
  const run = outside({}, ["--commit", "0123456789abcdef"]);
  assert.equal(run.verdicts.length, 3, run.output);
  for (const call of run.verdicts)
    assert.match(call, /--commit 0123456789abcdef/);
  for (const call of outside().verdicts) assert.doesNotMatch(call, /--commit/);
});

test("a variant that fails does not keep the others from running", () => {
  const run = outside({ FAKE_VERDICT: "window" });
  assert.equal(run.code, 1, run.output);
  assert.equal(run.verdicts.length, 3);
  assert.match(run.output, /  layer: passed/);
  assert.match(run.output, /  window: FAILED/);
  assert.match(run.output, /  x11: passed/);
});

test("a container that could not set the dictation up is a failure, judged all the same", () => {
  const run = outside({ FAKE_DOCKER: "layer:setup" });
  assert.equal(run.code, 1, run.output);
  assert.equal(
    run.docker.filter((call) => call.startsWith("docker run ")).length,
    3,
  );
  assert.match(run.output, /  layer: FAILED/);
  assert.match(run.output, /  window: passed/);
});

test("an image that does not build ends the check before any container", () => {
  const run = outside({ FAKE_DOCKER: "build" });
  assert.equal(run.code, 1, run.output);
  assert.equal(
    run.docker.filter((call) => call.startsWith("docker run ")).length,
    0,
  );
  assert.match(run.output, /image/);
});

test("only the variants asked for", () => {
  const run = outside({}, ["--variants", "x11 layer"]);
  assert.equal(run.code, 0, run.output);
  const runs = run.docker.filter((call) => call.startsWith("docker run "));
  assert.equal(runs.length, 2);
  assert.match(runs[0], / x11 /);
  assert.match(runs[1], / layer /);
});

test("wrong use from outside", () => {
  const dir = sandbox();
  const none = spawnSync("bash", [OUTSIDE], { encoding: "utf8" });
  assert.equal(none.status, 2);
  const noPackage = spawnSync(
    "bash",
    [
      OUTSIDE,
      "--package",
      join(dir, "nothing.rpm"),
      "--speech",
      dir,
      "--expect",
      "x",
      "--out",
      dir,
    ],
    { encoding: "utf8" },
  );
  assert.equal(noPackage.status, 2, `${noPackage.stdout}${noPackage.stderr}`);
});

test("an AppImage goes into the image's context with the script that puts it there", () => {
  const run = outside({}, [], "DanyWhere_0.9.5_amd64.AppImage");
  assert.equal(run.code, 0, run.output);
  assert.deepEqual(run.context, [
    "DanyWhere_0.9.5_amd64.AppImage",
    "desktop-check-linux-install.sh",
  ]);
  assert.equal(
    run.docker.filter((call) => call.startsWith("docker run ")).length,
    3,
  );
  assert.match(
    run.output,
    /Desktop check of DanyWhere_0\.9\.5_amd64\.AppImage/,
  );
});

test("an rpm goes into the context the same way", () => {
  const run = outside();
  assert.equal(run.code, 0, run.output);
  assert.deepEqual(run.context, [
    "DanyWhere-0.9.5-1.x86_64.rpm",
    "desktop-check-linux-install.sh",
  ]);
});

test("a package that is neither an rpm nor an AppImage is wrong use", () => {
  const run = outside({}, [], "DanyWhere_0.9.5_amd64.deb");
  assert.equal(run.code, 2, run.output);
  assert.equal(run.docker.length, 0, run.docker.join("\n"));
});

test("the Containerfile leaves the package to the install script", () => {
  const text = readFileSync(CONTAINERFILE, "utf8");
  assert.match(text, /^RUN bash \/package\/desktop-check-linux-install\.sh /m);
  assert.doesNotMatch(text, /\*\.rpm/);
});

// --- the package in the image ----------------------------------------------

/** The stand-in for an AppImage: unpacks itself as an AppImage's runtime
 * does, into squashfs-root in the folder it is called from, with an AppRun
 * that says who it runs as. `FAKE_APPIMAGE=broken` does not unpack. */
const FAKE_APPIMAGE = `#!/bin/sh
[ "$1" = "--appimage-extract" ] || exit 9
[ "$FAKE_APPIMAGE" = broken ] && exit 1
mkdir -p squashfs-root
cat > squashfs-root/AppRun << 'RUN'
#!/bin/sh
{
  echo "pid $$"
  echo "args $*"
  echo "appimage $APPIMAGE"
  echo "appdir $APPDIR"
} > "$FAKE_STATE/apprun"
RUN
chmod +x squashfs-root/AppRun
`;

/** The stand-in for dnf: notes its call. An rpm it installs leaves the
 * program, as the package does. `FAKE_DNF` names what goes wrong: "fails",
 * or "no-program" (the rpm installs and brings no program). */
const FAKE_DNF = `#!/bin/sh
echo "dnf $*" >> "$FAKE_STATE/dnf-calls"
[ "$FAKE_DNF" = fails ] && exit 1
case "$*" in
  *.rpm)
    [ "$FAKE_DNF" = no-program ] && exit 0
    mkdir -p "$DESKTOP_CHECK_ROOT/usr/bin"
    echo '#!/bin/sh' > "$DESKTOP_CHECK_ROOT/usr/bin/danywhere"
    chmod +x "$DESKTOP_CHECK_ROOT/usr/bin/danywhere" ;;
esac
exit 0
`;

/** The stand-in for rpm: notes its call; `FAKE_RPM=missing` knows no package. */
const FAKE_RPM = `#!/bin/sh
echo "rpm $*" >> "$FAKE_STATE/rpm-calls"
[ "$FAKE_RPM" = missing ] && exit 1
exit 0
`;

type Installed = {
  code: number | null;
  output: string;
  root: string;
  state: string;
  dnf: string[];
  rpm: string[];
};

/** Runs the install script over a folder with these packages, as the image's
 * build does, with a folder in the place of the image's root. */
function install(
  packages: string[],
  faults: Record<string, string> = {},
): Installed {
  const dir = sandbox();
  const bin = join(dir, "bin");
  const state = join(dir, "state");
  const root = join(dir, "root");
  const folder = join(dir, "package");
  for (const made of [bin, state, root, folder]) mkdirSync(made);
  program(bin, "dnf", FAKE_DNF);
  program(bin, "rpm", FAKE_RPM);
  for (const name of packages) {
    if (name.endsWith(".AppImage")) {
      // As a downloaded artifact has it: not executable.
      writeFileSync(join(folder, name), FAKE_APPIMAGE);
    } else {
      writeFileSync(join(folder, name), "a package");
    }
  }
  // What the build's context holds beside the package.
  writeFileSync(join(folder, "desktop-check-linux-install.sh"), "the script");
  const result = spawnSync("bash", [INSTALL, folder], {
    encoding: "utf8",
    timeout: 60_000,
    env: {
      ...process.env,
      ...faults,
      PATH: `${bin}:${process.env.PATH}`,
      FAKE_STATE: state,
      DESKTOP_CHECK_ROOT: root,
    },
  });
  const lines = (name: string) =>
    existsSync(join(state, name))
      ? readFileSync(join(state, name), "utf8").split("\n").filter(Boolean)
      : [];
  return {
    code: result.status,
    output: `${result.stdout ?? ""}${result.stderr ?? ""}`,
    root,
    state,
    dnf: lines("dnf-calls"),
    rpm: lines("rpm-calls"),
  };
}

const RPM = "DanyWhere-0.9.5-1.x86_64.rpm";
const APPIMAGE = "DanyWhere_0.9.5_amd64.AppImage";

test("an rpm is installed with dnf, as README.md tells a user", () => {
  const run = install([RPM]);
  assert.equal(run.code, 0, run.output);
  assert.equal(run.dnf.length, 1, run.dnf.join("\n"));
  assert.match(
    run.dnf[0],
    /^dnf -y install \S*\/DanyWhere-0\.9\.5-1\.x86_64\.rpm$/,
  );
  assert.deepEqual(run.rpm, ["rpm -q dany-where"]);
  assert.ok(existsSync(join(run.root, "usr/bin/danywhere")));
});

test("an rpm that is not installed, or that brings no program, fails", () => {
  const refused = install([RPM], { FAKE_DNF: "fails" });
  assert.equal(refused.code, 1, refused.output);
  assert.match(
    refused.output,
    /DanyWhere-0\.9\.5-1\.x86_64\.rpm could not be installed/,
  );
  const unknown = install([RPM], { FAKE_RPM: "missing" });
  assert.equal(unknown.code, 1, unknown.output);
  assert.match(unknown.output, /dany-where/);
  const empty = install([RPM], { FAKE_DNF: "no-program" });
  assert.equal(empty.code, 1, empty.output);
  assert.match(empty.output, /no program/);
});

test("an AppImage is unpacked, not installed, beside a desktop's libraries and nothing the rpm would pull in", () => {
  const run = install([APPIMAGE]);
  assert.equal(run.code, 0, run.output);
  assert.equal(run.dnf.length, 1, run.dnf.join("\n"));
  for (const library of [
    "libwayland-client.so.0()(64bit)",
    "libEGL.so.1()(64bit)",
    "libasound.so.2()(64bit)",
  ]) {
    assert.ok(run.dnf[0].includes(library), `${library} in: ${run.dnf[0]}`);
  }
  assert.match(run.dnf[0], /install_weak_deps=False/);
  assert.doesNotMatch(run.dnf[0], /AppImage|webkit|layer-shell/i);
  assert.deepEqual(run.rpm, [], "nothing asks rpm for a package");
  assert.ok(
    existsSync(join(run.root, "opt/danywhere-appimage/squashfs-root/AppRun")),
  );
});

test("the launcher of an AppImage becomes its AppRun, with what an AppImage's runtime sets", () => {
  const run = install([APPIMAGE]);
  assert.equal(run.code, 0, run.output);
  // A shell that notes its process and becomes the launcher: what the check
  // signals later is this process.
  const started = spawnSync(
    "sh",
    [
      "-c",
      'echo $$ > "$FAKE_STATE/launcher-pid"; exec "$0" "$@"',
      join(run.root, "usr/bin/danywhere"),
      "--start-hidden",
      "--debug",
    ],
    { encoding: "utf8", env: { ...process.env, FAKE_STATE: run.state } },
  );
  assert.equal(started.status, 0, `${started.stdout}${started.stderr}`);
  const said = new Map(
    readFileSync(join(run.state, "apprun"), "utf8")
      .trim()
      .split("\n")
      .map((line): [string, string] => {
        const at = line.indexOf(" ");
        return [line.slice(0, at), line.slice(at + 1)];
      }),
  );
  assert.equal(said.get("args"), "--start-hidden --debug");
  assert.equal(
    said.get("pid"),
    readFileSync(join(run.state, "launcher-pid"), "utf8").trim(),
    "the AppRun runs in the launcher's process",
  );
  const home = join(run.root, "opt/danywhere-appimage");
  assert.equal(said.get("appdir"), join(home, "squashfs-root"));
  assert.equal(said.get("appimage"), join(home, APPIMAGE));
  assert.ok(existsSync(join(home, APPIMAGE)));
});

test("an AppImage that does not unpack, or whose libraries can't be installed, fails", () => {
  const broken = install([APPIMAGE], { FAKE_APPIMAGE: "broken" });
  assert.equal(broken.code, 1, broken.output);
  assert.match(
    broken.output,
    /DanyWhere_0\.9\.5_amd64\.AppImage could not be unpacked/,
  );
  assert.ok(!existsSync(join(broken.root, "usr/bin/danywhere")));
  const bare = install([APPIMAGE], { FAKE_DNF: "fails" });
  assert.equal(bare.code, 1, bare.output);
  assert.match(bare.output, /libraries of a desktop/);
  assert.ok(!existsSync(join(bare.root, "usr/bin/danywhere")));
});

test("the folder must hold exactly one rpm or AppImage", () => {
  for (const packages of [[], [RPM, APPIMAGE], ["DanyWhere_0.9.5_amd64.deb"]]) {
    const run = install(packages);
    assert.equal(run.code, 2, `${packages.join(" ")}: ${run.output}`);
    assert.equal(run.dnf.length, 0, run.dnf.join("\n"));
  }
  const none = spawnSync("bash", [INSTALL], { encoding: "utf8" });
  assert.equal(none.status, 2);
});

let failed = 0;
for (const [name, body] of tests) {
  try {
    body();
  } catch (error) {
    failed++;
    console.error(
      `FAIL ${name}\n${String(error).split("\n").slice(0, 14).join("\n")}\n`,
    );
  }
}
for (const dir of sandboxes) rmSync(dir, { recursive: true, force: true });
if (failed > 0) {
  console.error(
    `desktop-check-linux: ${failed} of ${tests.length} checks failed`,
  );
  process.exit(1);
}
console.log(`desktop-check-linux: all ${tests.length} checks passed`);
