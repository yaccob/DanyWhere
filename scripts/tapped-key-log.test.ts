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
import { readdirSync, readFileSync } from "node:fs";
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

// A key taken as any other key is one a person types. Its binding's number, its
// name and what went wrong with it would each say which one, so everything
// written about a binding of the shortcuts goes through `decide::Said`, whose
// `Display` and `Debug` give none of them away: in a line of the log, and in an
// error, which somebody else may log.
{
  const SHORTCUTS = "src-tauri/src/shortcut";
  /** Not these: the door of a debug build, whose keys no person types. */
  const LEFT_OUT = /(?:^|\/)(?:door|tests?)(?:\/|\.rs$)|_tests\.rs$/;
  const files = [
    ...readdirSync(join(ROOT, SHORTCUTS), { recursive: true, encoding: "utf8" })
      .map((name) => name.replaceAll("\\", "/"))
      .filter((name) => name.endsWith(".rs") && !LEFT_OUT.test(name))
      .map((name) => `${SHORTCUTS}/${name}`),
    "src-tauri/src/app_ports/own_keys.rs",
  ];
  const MACRO = /\b(?:debug|info|warn|error|trace|format)!\s*\(/g;
  const SAID = /\b(?:said_id|said_keys|Said::of)\s*\(/;
  const RAW =
    /\bbinding\.id\b|\bbinding_id\w*|\bcurrent_binding\b|\bhotkey_string\b|\bshortcut_string\b|\{(?:failed|still):\?\}/;
  /** Of these every one is a binding registered at rest or one a person
   * records, never any other key. */
  const NEVER_OTHER: [string, RegExp][] = [
    ["backend.rs", /is invalid for/],
    ["lifecycle.rs", /during init|during switch|for \{:\?\}/],
    ["mod.rs", /goes to the app in front, not to DanyWhere/],
    ["input_method_keys.rs", /end\.binding_id/],
  ];
  const callAt = (source: string, open: number): string => {
    let depth = 0;
    for (let i = open; i < source.length; i++) {
      if (source[i] === "(") depth++;
      if (source[i] === ")" && --depth === 0) return source.slice(open, i + 1);
    }
    return source.slice(open);
  };
  /** `code` without what goes through `Said`. */
  const withoutSaid = (code: string): string => {
    let left = code;
    for (let at = SAID.exec(left); at; at = SAID.exec(left)) {
      const open = at.index + at[0].length - 1;
      const call = callAt(left, open);
      left = left.slice(0, at.index) + left.slice(open + call.length);
    }
    return left;
  };
  /** The lines and errors of `source` that write a binding as it is. */
  const givenAway = (source: string): string[] => {
    const code = withoutSaid(
      source
        .split(/\n#\[cfg\(test\)\]\n(?:pub\(crate\) )?mod \w+ \{/)[0]
        .replace(/\/\/.*$/gm, ""),
    );
    return [...code.matchAll(MACRO)].flatMap((found) => {
      const said = callAt(code, found.index + found[0].length - 1);
      // Or there is no line at all of such a one.
      const before = code.slice(Math.max(0, found.index - 500), found.index);
      const none = /(?:let other = |if !)is_binding_of_other\(/.test(before);
      return RAW.test(said) && !none ? [said.replace(/\s+/g, " ")] : [];
    });
  };
  // The rule finds what it is meant to find.
  assert.equal(
    givenAway(
      'log::debug!("Unregistering {}: {err}", binding.id);\n' +
        'warn!("{binding_id} counts as let go of");\n' +
        "Err(format!(\"'{}' is taken\", binding.current_binding));\n" +
        'warn!("again: {failed:?}");\n' +
        'warn!("{} ({})", said_id(&binding.id), said_keys(binding));',
    ).length,
    4,
  );
  const found = files.flatMap((file) =>
    givenAway(read(file))
      .filter(
        (line) =>
          !NEVER_OTHER.some(
            ([name, says]) => file.endsWith(`/${name}`) && says.test(line),
          ),
      )
      .map((line) => `${file}: ${line}`),
  );
  assert.deepEqual(
    found,
    [],
    "a binding is written without said_id, said_keys or Said::of",
  );
  // What a backend answers is an error whoever asked may log.
  const lease = read(`${SHORTCUTS}/lease.rs`);
  for (const name of ["register_as", "unregister_noting"])
    assert.ok(
      bodyOf(lease, name).includes("map_err(|error| said(binding, error))"),
      `${name} hands on what the backend says of any other key`,
    );
  assert.ok(
    bodyOf(read(`${SHORTCUTS}/backend.rs`), "for_implementation").includes(
      "lease::wrap(app, backend)",
    ),
    "every backend answers through it",
  );
  const sync = read(`${SHORTCUTS}/profile_sync.rs`);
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
