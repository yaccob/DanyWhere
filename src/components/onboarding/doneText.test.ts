import { describe, expect, test } from "bun:test";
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

describe("what the last screen of the setup says", () => {
  test("set up, a tap improves and a hold inserts as said", () => {
    expect(doneHow(newInstallation(true), KEYS, false)).toBe("both");
  });

  test("put off with Later, it doesn't promise an improved text", () => {
    expect(doneHow(newInstallation(false), KEYS, false)).toBe("noSetup");
  });

  test("a server's own model counts as set up", () => {
    const settings: DoneSettings = {
      ...newInstallation(false),
      server_kind: "sharplight",
      server_enabled: true,
      sharplight_address: "https://sharplight.example/v1",
      server_post_processing: { kind: "model", id: "gemma" },
    };
    expect(doneHow(settings, KEYS, false)).toBe("both");
  });

  test("where only a tap works, it says a tap only, which inserts as said", () => {
    expect(doneHow(newInstallation(true), KEYS, true)).toBe("tap");
    expect(doneHow(newInstallation(false), KEYS, true)).toBe("tap");
  });

  test("the keys of an installation from before hold or tap to talk", () => {
    const before: DoneSettings = {
      ...newInstallation(true),
      end_keys: [end("direct_space", KEYS, false)],
    };
    expect(doneHow(before, KEYS, false)).toBe("old");
  });

  test("keys practised elsewhere than the one combination", () => {
    expect(doneHow(newInstallation(true), "ctrl+alt+f9", false)).toBe("old");
  });

  test("with Never, a tap improves nothing", () => {
    const never: DoneSettings = {
      ...newInstallation(true),
      post_process_mode: "never",
    };
    expect(doneHow(never, KEYS, false)).toBe("old");
  });
});
