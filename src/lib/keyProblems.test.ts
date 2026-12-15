// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/keyProblems.test.ts
//
// DanyWhere: the problems a start, hold, instruction or end shortcut shows
// in its row, also while the row is collapsed (sidecar qa
// 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2: "never hide
// problems"). Each is the code the backend would refuse it with, so the
// row words it as the refusal's notice does.
import assert from "node:assert/strict";
import type { EndKey, StartKey } from "../bindings";
import { keyProblems, type KeyLists } from "./keyProblems";

const key = (id: string, shortcut: string): EndKey => ({
  id,
  name: "",
  shortcut,
  append_text: "",
  send_context: false,
  post_processes: false,
  prompt_id: "",
  send_collected_context: true,
});
const start = (id: string, shortcut: string): StartKey => ({ id, shortcut });

/** Out of the box on a Mac: ⌃ Space starts and is held, ⌃⇧ Space is held,
 * ⇥ is the instruction shortcut, and the ends have other keys. */
/** The lists, changeable for a case. */
type Lists = {
  start: StartKey[];
  hold: EndKey[];
  instruction: EndKey[];
  end: EndKey[];
};

const factory = (): Lists => ({
  start: [start("start_ctrl_space", "ctrl+space")],
  hold: [
    key("hold_ctrl_space", "ctrl+space"),
    key("hold_ctrl_shift_space", "ctrl+shift+space"),
  ],
  instruction: [key("instruction_tab", "tab")],
  end: [key("plain", "ctrl+space"), key("end_1795307754299", "option+enter")],
});

const codes = (
  kind: Parameters<typeof keyProblems>[0],
  id: string,
  lists: KeyLists,
  os = "macos",
  implementation: "tauri" | "handy_keys" | "none" = "handy_keys",
) => {
  const list = lists[kind];
  const entry = list.find((item) => item.id === id);
  if (!entry) throw new Error(`no ${kind} ${id}`);
  return keyProblems(kind, entry, lists, os, implementation).map(
    (problem) => `${problem.level} ${problem.code}`,
  );
};

const cases: Array<[string, () => void]> = [
  [
    "a start or hold shortcut without Ctrl, Alt or Cmd is left untaken where it would take the key from typing",
    () => {
      const lists = factory();
      lists.hold.push(key("hold_space", "space"));
      lists.start.push(start("start_f5", "f5"));
      for (const os of ["linux", "macos", "windows"]) {
        assert.deepEqual(codes("hold", "hold_space", lists, os, "tauri"), [
          "warning key-needs-modifier-on-system-shortcuts:hold_space",
        ]);
        assert.deepEqual(codes("start", "start_f5", lists, os, "tauri"), [
          "warning key-needs-modifier-on-system-shortcuts:start_f5",
        ]);
      }
      for (const os of ["linux", "windows"]) {
        assert.deepEqual(codes("hold", "hold_space", lists, os), [
          "warning key-needs-modifier-here:hold_space",
        ]);
      }
      // On macOS with Accessibility its tap reaches the app.
      assert.deepEqual(codes("hold", "hold_space", lists, "macos"), []);
      assert.deepEqual(codes("hold", "hold_space", lists, "linux", "none"), []);
      // With Ctrl it is taken everywhere.
      assert.deepEqual(
        codes("hold", "hold_ctrl_shift_space", lists, "linux", "tauri"),
        [],
      );
      assert.deepEqual(
        codes("start", "start_ctrl_space", lists, "windows"),
        [],
      );
    },
  ],
  [
    "out of the box no entry of any list has a problem",
    () => {
      const lists = factory();
      for (const kind of ["start", "hold", "instruction", "end"] as const) {
        for (const entry of lists[kind]) {
          assert.deepEqual(codes(kind, entry.id, lists), [], entry.id);
        }
      }
    },
  ],
  [
    "an entry without a combination needs one, in every list",
    () => {
      const lists = factory();
      lists.start.push(start("start_1795307800000", " "));
      lists.hold.push(key("hold_1795307800000", ""));
      lists.instruction.push(key("instruction_1795307800000", ""));
      lists.end.push(key("end_1795307800000", ""));
      assert.deepEqual(codes("start", "start_1795307800000", lists), [
        "error start-key-needs-shortcut:start_1795307800000",
      ]);
      assert.deepEqual(codes("hold", "hold_1795307800000", lists), [
        "error hold-key-needs-shortcut:hold_1795307800000",
      ]);
      assert.deepEqual(
        codes("instruction", "instruction_1795307800000", lists),
        ["error instruction-key-needs-shortcut:instruction_1795307800000"],
      );
      assert.deepEqual(codes("end", "end_1795307800000", lists), [
        "error end-key-needs-shortcut:end_1795307800000",
      ]);
    },
  ],
  [
    "two entries of one list with one combination both say so; spacing and case don't count",
    () => {
      const lists = factory();
      lists.end.push(key("end_1795307811111", "Option + Enter"));
      assert.deepEqual(codes("end", "end_1795307754299", lists), [
        "error end-key-shortcut-twice:end_1795307754299",
      ]);
      assert.deepEqual(codes("end", "end_1795307811111", lists), [
        "error end-key-shortcut-twice:end_1795307811111",
      ]);
      assert.deepEqual(codes("end", "plain", lists), []);
    },
  ],
  [
    "the same combination in two lists is no problem, except an end and an instruction shortcut",
    () => {
      const lists = factory();
      // ⌃ Space is a start, a hold and an end shortcut out of the box.
      assert.deepEqual(codes("end", "plain", lists), []);
      lists.end.push(key("end_1795307822222", "tab"));
      assert.deepEqual(codes("end", "end_1795307822222", lists), [
        "error conflict:instruction_key:instruction_tab",
      ]);
      assert.deepEqual(codes("instruction", "instruction_tab", lists), [
        "error conflict:end_key:end_1795307822222",
      ]);
    },
  ],
  [
    "a side of the keys is the same press as the keys without one",
    () => {
      // The left Ctrl with Space fires both, so the backend refuses the
      // pair (`key_sides::same_press`).
      const lists = factory();
      lists.end.push(key("end_1795307833333", "ctrl_left+space"));
      lists.instruction.push(key("instruction_1795307833333", "ctrl+tab"));
      assert.deepEqual(codes("end", "end_1795307833333", lists), [
        "error end-key-shortcut-twice:end_1795307833333",
      ]);
      assert.deepEqual(codes("end", "plain", lists), [
        "error end-key-shortcut-twice:plain",
      ]);
    },
  ],
  [
    "the left and the right side are two combinations",
    () => {
      const lists = factory();
      lists.end[0] = key("plain", "ctrl_right+space");
      lists.end.push(key("end_1795307833333", "ctrl_left+space"));
      lists.instruction.push(key("instruction_1795307833333", "control+Tab"));
      assert.deepEqual(codes("end", "end_1795307833333", lists), []);
      assert.deepEqual(codes("end", "plain", lists), []);
      // However it is written, Tab is Tab.
      assert.deepEqual(
        codes("instruction", "instruction_1795307833333", lists),
        [],
      );
      lists.end.push(key("end_1795307844444", "ctrl+tab"));
      assert.deepEqual(codes("end", "end_1795307844444", lists), [
        "error conflict:instruction_key:instruction_1795307833333",
      ]);
    },
  ],
  [
    "on Linux an instruction shortcut no start or hold shortcut has is a warning",
    () => {
      const lists = factory();
      assert.deepEqual(
        codes("instruction", "instruction_tab", lists, "linux"),
        ["warning instruction-key-needs-start-or-hold:instruction_tab"],
      );
      lists.instruction[0] = key("instruction_tab", "ctrl+shift+space");
      assert.deepEqual(
        codes("instruction", "instruction_tab", lists, "linux"),
        [],
      );
      // Elsewhere it is taken during a recording on its own.
      lists.instruction[0] = key("instruction_tab", "tab");
      assert.deepEqual(codes("instruction", "instruction_tab", lists), []);
      assert.deepEqual(
        codes("instruction", "instruction_tab", lists, "windows"),
        [],
      );
    },
  ],
  // DanyWhere: on Linux an end shortcut's own combination isn't taken
  // during a recording (`profile_sync.rs`, `END_KEYS_WHILE_RECORDING`), so
  // its row says it doesn't work there; one with a start or hold
  // shortcut's combination ends through that one's press.
  [
    "on Linux an end shortcut no start or hold shortcut has is a warning",
    () => {
      const lists = factory();
      lists.end.push(key("end_1795307844444", "return"));
      assert.deepEqual(codes("end", "end_1795307844444", lists, "linux"), [
        "warning end-key-needs-start-or-hold:end_1795307844444",
      ]);
      assert.deepEqual(codes("end", "plain", lists, "linux"), []);
      lists.end.push(key("end_1795307855555", "ctrl+shift+space"));
      assert.deepEqual(codes("end", "end_1795307855555", lists, "linux"), []);
      // Elsewhere it is taken during a recording on its own.
      assert.deepEqual(codes("end", "end_1795307844444", lists), []);
      assert.deepEqual(codes("end", "end_1795307844444", lists, "windows"), []);
    },
  ],
];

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
  console.error(`keyProblems: ${failed} of ${cases.length} checks failed`);
  process.exit(1);
}
console.log(`keyProblems: all ${cases.length} checks passed`);
