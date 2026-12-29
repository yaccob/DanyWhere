// DanyWhere: a key typed as such leaves no line in the log
// (`bun scripts/tapped-key-log.test.ts`).
//
// On macOS with handy-keys a hold shortcut on Space, Return or ⇧ Space is a
// tap-through key: every typed space starts a dictation secretly and drops
// it again. `danywhere_core::tapped_key_log` holds what the coordinator's
// thread logs below Warn from such a press until it is a hold, and the
// keyboard thread logs the library's report only from the hold on. Its
// tests play a typed sentence through the coordinator; this script holds
// the parts those tests can't reach, in the app crate, and the way of a
// typed key before the coordinator's hold begins:
//
// - the app's logger keeps a held line and no target takes it;
// - handy-keys' report on a press is logged only behind `key_event_logged`;
// - the coordinator begins, writes out and forgets the hold, and so does the
//   run by the workflow's rules, whose registrations are as quiet;
// - on the way from the keyboard to the coordinator's step (`WAY`) no line
//   below Warn is logged at all: a warning says something went wrong, never
//   which key was typed or when. A new `debug!` there fails here.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const read = (path: string) => readFileSync(join(ROOT, path), "utf8");

/** The functions every tap-through press passes before the coordinator's
 * thread holds its lines, by file. */
const WAY: Record<string, string[]> = {
  "src-tauri/src/shortcut/handler.rs": [
    "handle_tap_through_event",
    "hand_on_tap_through",
    "sent_by_danywhere",
  ],
  "src-tauri/crates/danywhere-core/src/transcription_coordinator/handle.rs": [
    "send_tap_through",
    "send",
  ],
  "src-tauri/crates/danywhere-core/src/own_keys.rs": ["heard", "heard_then"],
};

const QUIET_MACRO = /\b(?:log::)?(?:info|debug|trace)!\s*\(/g;

/** The body of the first `fn name` in `source`, braces counted; strings
 * and comments with braces are rare enough on this way to be ignored. */
export function bodyOf(source: string, name: string): string {
  const head = new RegExp(`\\bfn ${name}\\b[^{;]*\\{`).exec(source);
  assert.ok(head, `fn ${name} is there`);
  let depth = 0;
  for (let i = head.index + head[0].length - 1; i < source.length; i++) {
    if (source[i] === "{") depth++;
    if (source[i] === "}" && --depth === 0) {
      return source.slice(head.index, i + 1);
    }
  }
  throw new Error(`fn ${name} has no end`);
}

/** The lines below Warn that `body` logs. */
export function quietLines(body: string): string[] {
  return [...body.matchAll(QUIET_MACRO)].map((found) =>
    body.slice(found.index, body.indexOf("\n", found.index)).trim(),
  );
}

// The rule finds a line it is meant to find, and leaves a warning alone.
assert.deepEqual(
  quietLines(
    bodyOf(
      'fn way() {\n    warn!("no coordinator");\n    debug!("pressed {key}");\n}\n',
      "way",
    ),
  ),
  ['debug!("pressed {key}");'],
);

for (const [file, names] of Object.entries(WAY)) {
  const source = read(file);
  for (const name of names) {
    const found = quietLines(bodyOf(source, name));
    assert.deepEqual(
      found,
      [],
      `${file}: fn ${name} lies on the way of every typed key and logs below Warn`,
    );
  }
}

// handy-keys' report on a press: only behind `key_event_logged`.
{
  const loop = bodyOf(
    read("src-tauri/src/shortcut/handy_keys.rs"),
    "manager_thread",
  );
  const events = loop.slice(
    loop.indexOf("report_waiting("),
    loop.indexOf("cmd_rx.recv_timeout"),
  );
  assert.ok(events.length > 0, "handy-keys' event loop is found");
  const lines = quietLines(events);
  assert.deepEqual(
    lines.length,
    1,
    `the event loop logs one line, the report: ${lines.join(" | ")}`,
  );
  const guard = events.indexOf("tapped_key_log::key_event_logged(");
  assert.ok(
    guard >= 0 && guard < events.indexOf(lines[0]),
    "the report is logged only behind tapped_key_log::key_event_logged",
  );
}

// A key taken as any other key is one a person types: whatever a backend says
// of a binding, its registration, its events or its end, it says behind
// `is_binding_of_other`; `profile_sync` says how many there are.
{
  const GUARD = "is_binding_of_other(";
  const guarded: [string, string][] = [
    ["src-tauri/src/shortcut/handy_keys.rs", "manager_thread"],
    ["src-tauri/src/shortcut/handy_keys.rs", "register_through"],
    ["src-tauri/src/shortcut/handy_keys.rs", "unregister_through"],
    ["src-tauri/src/shortcut/tauri_impl.rs", "register_shortcut"],
  ];
  const SAYS = /(?:event: |egistered handy-keys shortcut: )/;
  for (const [file, name] of guarded) {
    const body = bodyOf(read(file), name);
    const lines = [...body.matchAll(/debug!\([\s\S]*?\);/g)].filter(([line]) =>
      SAYS.test(line),
    );
    assert.equal(lines.length, 1, `${file}: fn ${name} says one such line`);
    for (const { index } of lines)
      assert.ok(
        body.slice(Math.max(0, index - 500), index).includes(GUARD),
        `${file}: fn ${name} logs a binding without asking ${GUARD}…)`,
      );
  }
  const sync = read("src-tauri/src/shortcut/profile_sync.rs");
  assert.ok(
    bodyOf(sync, "sync").includes("decide::for_the_log(&plan.register)"),
    "a pass says of the other keys how many",
  );
}

// The app's logger: a held line is kept, and no target takes it.
{
  const lib = read("src-tauri/src/lib.rs");
  const builder = lib.slice(
    lib.indexOf("LogBuilder::new()"),
    lib.indexOf(".build()", lib.indexOf("LogBuilder::new()")),
  );
  assert.ok(
    builder.includes("logging::keep_if_held(record, message)"),
    "the log's format keeps a held line",
  );
  const targets = builder.split("Target::new(").slice(1);
  assert.equal(targets.length, 3, "stdout or stderr, the file, the webview");
  for (const target of targets) {
    assert.ok(
      /logging::held\(metadata\)|logging::file_takes/.test(target),
      `every target leaves a held line out: ${target.slice(0, 60)}`,
    );
  }
  const fileTakes = bodyOf(read("src-tauri/src/logging.rs"), "file_takes");
  assert.ok(
    fileTakes.includes("!held(metadata)"),
    "file_takes leaves a held line out",
  );
}

// Whoever decides holds from a press that may be typed: the coordinator, with
// the run by the rules beside it or not, and that run (`by_rules/control.rs`).
{
  const COORDINATOR =
    "src-tauri/crates/danywhere-core/src/transcription_coordinator";
  const steps: [string, string][] = [
    [`${COORDINATOR}.rs`, "take_step"],
    [`${COORDINATOR}/by_rules/control.rs`, "take"],
  ];
  for (const [file, name] of steps) {
    const step = bodyOf(read(file), name);
    for (const call of ["begin()", "write_out()", "forget()"]) {
      assert.ok(
        step.includes(`tapped_key_log::${call}`),
        `${file}: ${name} calls ${call}`,
      );
    }
  }
  // What the run reckons beside the coordinator goes nowhere, and what it
  // says of a deviation names no key that may have been typed.
  const beside = read(`${COORDINATOR}/by_rules/beside.rs`);
  assert.ok(
    bodyOf(beside, "guarded").includes("tapped_key_log::without_lines("),
    "the run beside the coordinator logs nothing of its own",
  );
  assert.ok(
    bodyOf(beside, "differs").includes("self.to_say = !typed"),
    "a deviation at a key that may have been typed isn't said",
  );
}

// The reports of the keys and the evaluator log nothing at all: they hear
// every key.
for (const file of ["key_reports.rs", "workflow/evaluator.rs"]) {
  const path = `src-tauri/crates/danywhere-core/src/${file}`;
  assert.deepEqual(quietLines(read(path)), [], `${path} logs below Warn`);
}

// By the rules a typed key registers other shortcuts, twice: every pass goes
// through `quiet_while_typed`, on whose thread alone its lines are; those of
// handy-keys' own thread would name the shortcuts.
{
  const sync = read("src-tauri/src/shortcut/profile_sync.rs");
  assert.ok(
    bodyOf(sync, "pass").includes("quiet_while_typed("),
    "a pass of the registration is quiet while a key may be typed",
  );
  assert.equal(
    sync.split("carry_out(app, following)").length,
    2,
    "nobody but pass carries one out",
  );
  const keys = read("src-tauri/src/shortcut/handy_keys.rs");
  for (const name of ["do_register", "do_unregister"]) {
    assert.deepEqual(
      quietLines(bodyOf(keys, name)),
      [],
      `${name} runs on handy-keys' thread, which holds no lines`,
    );
  }
}

console.log("tapped-key-log: the way of a typed key logs nothing below Warn");
