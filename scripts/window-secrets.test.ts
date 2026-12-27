// DanyWhere: no command or event hands the window a stored key
// (`bun scripts/window-secrets.test.ts`).
//
// The settings hold the providers' API keys and a server's access key; the
// window gets a mark in their place (`danywhere_core::settings::secrets`,
// whose tests fill every secret and search what the window gets for it).
// This test finds, in the bindings the window is built against, every
// command whose answer and every event whose payload can carry the
// settings, a profile or a profile's values, and checks that each is one
// whose command hands them through the backend's hiding, or one that holds
// no key by construction. A new one fails here until it is looked at.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

let failed = 0;
const test = (name: string, body: () => void) => {
  try {
    body();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}\n  ${String(error).split("\n").join("\n  ")}`);
  }
};

const read = (path: string) =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), "utf8");

const BINDINGS = read("../src/bindings.ts");

/** The types that hold keys. */
const HOLDERS = ["AppSettings", "Profile", "ProfileValues", "TakenValues"];

/** The bindings without their comments, whose words aren't types. */
const CODE = BINDINGS.replace(/\/\*[\s\S]*?\*\//g, "").replace(
  /^\s*\/\/.*$/gm,
  "",
);

/** Every exported type's definition by name. */
const definitions = new Map<string, string>(
  CODE.split(/^export /m)
    .map((part) => /^type (\w+) = ([\s\S]*)$/.exec(part))
    .filter((match) => match !== null)
    .map((match) => [match[1], match[2]]),
);

/** Whether `type` (a type expression) reaches one of the holders. */
const reachesHolder = (type: string, seen = new Set<string>()): boolean => {
  for (const name of type.match(/\b[A-Z]\w*\b/g) ?? []) {
    if (HOLDERS.includes(name)) return true;
    if (seen.has(name) || !definitions.has(name)) continue;
    seen.add(name);
    if (reachesHolder(definitions.get(name)!, seen)) return true;
  }
  return false;
};

/** Each command's name and what it answers. */
const commands = [
  ...CODE.matchAll(/^async (\w+)\(.*\)\s*:\s*Promise<(.*)>\s*\{$/gm),
].map((match) => ({ name: match[1], answer: match[2] }));

/** Each event's name and payload type. */
const events = [
  ...(
    CODE.match(/export const events = __makeEvents__<\{([\s\S]*?)\}>/)?.[1] ??
    ""
  ).matchAll(/(\w+): (\w+)/g),
].map((match) => ({ name: match[1], payload: match[2] }));

/** The commands that answer with settings or a profile, and the Rust file
 * whose command passes them through the hiding (`*_for_window`) or hands
 * over to another of these commands, or `factory` for what holds no key
 * at all. */
const HIDDEN: Record<string, string> = {
  getAppSettings: "src-tauri/src/commands/mod.rs",
  createProfile: "src-tauri/src/commands/profiles.rs",
  duplicateProfile: "src-tauri/src/commands/profiles.rs",
  deleteProfile: "src-tauri/src/commands/profiles.rs",
  importProfile: "src-tauri/src/commands/profiles.rs",
  // What a reset took, for its "Undo".
  resetProfileValues: "src-tauri/src/commands/profile_values.rs",
  resetProfileEntry: "src-tauri/src/commands/profile_values.rs",
  resetWholeProfile: "src-tauri/src/commands/profile_values.rs",
  useProfileValueAsDefault: "src-tauri/src/commands/profile_values.rs",
  // The factory settings: every key empty (the core's test
  // `the_factory_settings_hold_no_secret`).
  getDefaultSettings: "factory",
};

test("the bindings are read", () => {
  assert.ok(commands.length > 100);
  assert.ok(events.length > 10);
  assert.ok(definitions.has("AppSettings"));
});

test("every command that answers with settings or a profile hides their keys", () => {
  const carrying = commands
    .filter((command) => reachesHolder(command.answer))
    .map((command) => command.name)
    .sort();
  assert.deepEqual(carrying, Object.keys(HIDDEN).sort());
  const snake = (name: string) =>
    name.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`);
  for (const [name, file] of Object.entries(HIDDEN)) {
    if (file === "factory") continue;
    const source = read(`../${file}`);
    const bodyOf = (fn: string) => {
      const start = source.indexOf(`fn ${fn}(`);
      assert.ok(start > -1, `fn ${fn} in ${file}`);
      return source.slice(start, source.indexOf("\n}\n", start));
    };
    let body = bodyOf(snake(name));
    // The way every reset goes hides what it answers with.
    if (/\breset\(/.test(body)) body = bodyOf("reset");
    if (/\bchange_taking\(/.test(body)) body = bodyOf("change_taking");
    // Hidden here, or by another of these commands it hands over to.
    const others = Object.keys(HIDDEN).filter((other) => other !== name);
    const through = others.some((other) => body.includes(`${snake(other)}(`));
    assert.ok(through || /_for_window\(/.test(body), name);
  }
});

test("no event carries settings or a profile", () => {
  const carrying = events.filter((event) => reachesHolder(event.payload));
  assert.deepEqual(carrying, []);
});

test("the eye's command answers with the server's key alone", () => {
  const eye = commands.find((command) => command.name === "getServerAccessKey");
  assert.equal(eye?.answer, "string");
});

if (failed > 0) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("ok");
