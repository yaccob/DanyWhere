// DanyWhere: no log line prints an answer's body, a helper's error output or
// a provider's error text as it came (`bun scripts/log-words.test.ts`).
//
// A provider's or a server's answer to a request it refused may repeat the
// request, and people send their log when something doesn't work. A log line
// names such a text only through `words_left_out` or `error_without_words`
// (`danywhere_core::log_without_words`), which give its length and a known
// code. This finds every log macro of the Rust code outside its tests and
// fails on one whose arguments hand one of the names an answer's text goes by
// here (`body`, `error_text`, `response_text`, `stderr`) or a text that only
// `redact_secrets` went over, to the line by itself. Its length may go
// (`body.len()`).
//
// A line whose text is no one's words (a system tool's error output) says so
// in a comment just above it that begins with `log-words:` and gives the
// reason.
//
// What it can't see: a text under another name. The rule for that is in
// `log_without_words`'s doc comment, and the reviewer reads the log lines.
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("..", import.meta.url));

/** The names an answer's text goes by in the Rust code. */
const SUSPECTS = [
  "body",
  "error_text",
  "response_text",
  "stderr",
  "redact_secrets",
];

/** The calls a suspect may stand inside: they leave its words out. */
const GUARDS = ["words_left_out", "error_without_words", "denial_for_the_log"];

const LOG_MACRO = /\b(?:log::)?(?:error|warn|info|debug|trace)!\s*\(/g;

/** The Rust files of the app and its crates, without test files. */
function rustFiles(folder: string): string[] {
  const found: string[] = [];
  for (const name of readdirSync(folder)) {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) {
      if (name === "tests" || name === "target") continue;
      found.push(...rustFiles(path));
    } else if (
      name.endsWith(".rs") &&
      name !== "tests.rs" &&
      !name.endsWith("_tests.rs")
    ) {
      found.push(path);
    }
  }
  return found;
}

/** `source` up to its test module: the tests stand at the end of a file. */
function withoutTests(source: string): string {
  const at = source.search(
    /^#\[cfg\((?:all\()?test\b[^\]]*\]\s*\n\s*mod tests\b/m,
  );
  return at === -1 ? source : source.slice(0, at);
}

/** The arguments of the macro whose `(` is at `open`. */
function argumentsAt(source: string, open: number): string {
  let depth = 0;
  for (let at = open; at < source.length; at += 1) {
    const c = source[at];
    if (c === "(") depth += 1;
    if (c === ")") {
      depth -= 1;
      if (depth === 0) return source.slice(open + 1, at);
    }
  }
  return source.slice(open + 1);
}

/** Whether the suspect at `at` in `args` stands inside a guard's call, or
 * only its length goes. */
function guarded(args: string, at: number, name: string): boolean {
  const after = args.slice(at + name.length);
  if (/^\s*\.\s*(?:len|is_empty)\s*\(\)/.test(after)) return true;
  if (/^\s*\.\s*chars\s*\(\)\s*\.\s*count\s*\(\)/.test(after)) return true;
  let depth = 0;
  for (let back = at - 1; back >= 0; back -= 1) {
    const c = args[back];
    if (c === ")") depth += 1;
    if (c === "(") {
      if (depth === 0) {
        const before = args.slice(0, back).trimEnd();
        if (GUARDS.some((guard) => before.endsWith(guard))) return true;
      } else {
        depth -= 1;
      }
    }
  }
  return false;
}

export type Finding = {
  file: string;
  line: number;
  name: string;
  text: string;
};

/** The log lines of `source` that hand a suspect over as it is. */
export function findings(file: string, source: string): Finding[] {
  const code = withoutTests(source);
  const found: Finding[] = [];
  for (const match of code.matchAll(LOG_MACRO)) {
    const open = (match.index ?? 0) + match[0].length - 1;
    const args = argumentsAt(code, open);
    const above = code
      .slice(0, match.index)
      .split("\n")
      .slice(-3, -1)
      .join("\n");
    if (/\/\/\s*log-words:\s*\S/.test(above)) continue;
    for (const name of SUSPECTS) {
      // A name as an argument, and inside the format string as `{name}`.
      const pattern = new RegExp(`(?<![\\w.])${name}\\b`, "g");
      for (const hit of args.matchAll(pattern)) {
        const at = hit.index ?? 0;
        const inString = args.slice(0, at).split('"').length % 2 === 0;
        if (inString && args[at - 1] !== "{") continue;
        if (!inString && guarded(args, at, name)) continue;
        found.push({
          file,
          line: code.slice(0, match.index).split("\n").length,
          name,
          text: args.replace(/\s+/g, " ").trim().slice(0, 160),
        });
      }
    }
  }
  return found;
}

let failed = 0;
const test = (name: string, body: () => void) => {
  try {
    body();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}\n  ${String(error).split("\n").join("\n  ")}`);
  }
};

test("the check finds what it is for, and leaves the guarded alone", () => {
  const caught = (line: string) =>
    findings("x.rs", `fn f() {\n${line}\n}\n`).map((f) => f.name);
  assert.deepEqual(caught(`warn!("failed: {}", body);`), ["body"]);
  assert.deepEqual(caught(`log::error!("failed: {body}");`), ["body"]);
  assert.deepEqual(
    caught(`info!("rejected: {}", redact_secrets(&error_text));`),
    ["error_text", "redact_secrets"],
  );
  assert.deepEqual(caught(`warn!("hook: {}", stderr.trim());`), ["stderr"]);
  assert.deepEqual(caught(`warn!("{}", words_left_out(&body));`), []);
  assert.deepEqual(
    caught(
      `warn!("{}", danywhere_core::log_without_words::error_without_words(&error_text));`,
    ),
    [],
  );
  assert.deepEqual(caught(`debug!("{} bytes", body.len());`), []);
  assert.deepEqual(caught(`debug!("the body is gone");`), []);
  assert.deepEqual(caught(`debug!("{}", self.body_id);`), []);
  // A line that says why its text is no one's words.
  assert.deepEqual(
    findings(
      "x.rs",
      `fn f() {\n    // log-words: xdotool's own complaint\n    warn!("{}", stderr.trim());\n}\n`,
    ),
    [],
  );
  assert.deepEqual(
    findings(
      "x.rs",
      `fn f() {\n    // log-words:\n    warn!("{}", stderr.trim());\n}\n`,
    ).length,
    1,
  );
  // The tests at a file's end may log what they like.
  assert.deepEqual(
    findings(
      "x.rs",
      `fn f() {}\n#[cfg(test)]\nmod tests {\n warn!("{body}");\n}\n`,
    ),
    [],
  );
});

test("no log line hands an answer's text over as it came", () => {
  const folders = [join(ROOT, "src-tauri/src"), join(ROOT, "src-tauri/crates")];
  const all = folders
    .flatMap(rustFiles)
    .flatMap((path) =>
      findings(relative(ROOT, path), readFileSync(path, "utf8")),
    );
  assert.deepEqual(
    all.map((f) => `${f.file}:${f.line} (${f.name}): ${f.text}`),
    [],
    "Leave its words out with words_left_out or error_without_words (danywhere_core::log_without_words)",
  );
});

if (failed > 0) {
  console.error(`log-words: ${failed} failed`);
  process.exit(1);
}
console.log("log-words: all checks passed");
