import assert from "node:assert/strict";
import type { EndKey } from "@/bindings";
import { doneHow, type DoneSettings } from "./doneText";

const KEYS = "ctrl+space";

const end = (id: string, shortcut: string, postProcesses: boolean): EndKey => ({
  id,
  name: "",
  shortcut,
  append_text: " ",
  send_context: true,
  post_processes: postProcesses,
  prompt_id: "",
  send_collected_context: true,
});

/** A new installation's keys: the end on the combination post-processes,
 * the hold on it doesn't. */
const newInstallation = (finished: boolean): DoneSettings => ({
  end_keys: [end("press", KEYS, true)],
  hold_keys: [end("hold_space", KEYS, false)],
  post_process_mode: "with_instruction_key",
  post_process_setup: { answers: null, finished, skipped: !finished },
  server_post_processing: { kind: "off" },
});

const cases: [string, () => void][] = [];
const test = (name: string, check: () => void) => cases.push([name, check]);

test("set up, a tap improves and a hold inserts as said", () => {
  assert.equal(doneHow(newInstallation(true), KEYS, false), "both");
});

test("put off with Later, it doesn't promise an improved text", () => {
  assert.equal(doneHow(newInstallation(false), KEYS, false), "noSetup");
});

test("a server's own model counts as set up", () => {
  const settings: DoneSettings = {
    ...newInstallation(false),
    server_kind: "sharplight",
    server_enabled: true,
    sharplight_address: "https://sharplight.example/v1",
    server_post_processing: { kind: "model", id: "gemma" },
  };
  assert.equal(doneHow(settings, KEYS, false), "both");
});

test("where only a tap works, it says a tap only, which inserts as said", () => {
  assert.equal(doneHow(newInstallation(true), KEYS, true), "tap");
  assert.equal(doneHow(newInstallation(false), KEYS, true), "tap");
});

test("the keys of an installation from before hold or tap to talk", () => {
  const before: DoneSettings = {
    ...newInstallation(true),
    end_keys: [end("direct_space", KEYS, false)],
  };
  assert.equal(doneHow(before, KEYS, false), "old");
});

test("keys practised elsewhere than the one combination", () => {
  assert.equal(doneHow(newInstallation(true), "ctrl+alt+f9", false), "old");
});

test("with Never, a tap improves nothing", () => {
  const never: DoneSettings = {
    ...newInstallation(true),
    post_process_mode: "never",
  };
  assert.equal(doneHow(never, KEYS, false), "old");
});

let failed = 0;
for (const [name, check] of cases) {
  try {
    check();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}: ${(error as Error).message.split("\n")[0]}`);
  }
}
if (failed > 0) {
  console.error(`doneText: ${failed} of ${cases.length} checks failed`);
  process.exit(1);
}
console.log(`doneText: all ${cases.length} checks passed`);
