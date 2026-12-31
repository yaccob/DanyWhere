// Whether a command from outside ends the recording of a circle
// (`noCommandEnds` in `circleFacts.ts`), for the circles one of the picture
// stands for.
// Run with: bun src/components/settings/workflow/circleFacts.test.ts
import assert from "node:assert/strict";
import type { EditableExit, Lacks, StatePhase } from "@/bindings";
import { noCommandEnds } from "./circleFacts";

const exit = (
  from: number,
  on: string,
  end: string | null,
  to = 0,
  does = end ? ["stop_recording", "recognize", "history", "insert"] : [],
): EditableExit => ({
  id: `${from}-${on}-${to}-${end}`,
  from,
  on,
  keys: on === "command" ? "toggle" : "f8",
  ms: null,
  to,
  steps: does.map((action) => ({ do: action })),
  pieces: null,
  end,
  entry: null,
});

const exits = [
  // Rest and circle 1: no recording, a command that starts one in rest only.
  exit(0, "command", null, 2),
  exit(0, "press", null, 1),
  exit(1, "press", null),
  // 2: a key ends it, no command.
  exit(2, "press", "send"),
  // 3: a command ends it.
  exit(3, "press", "send"),
  exit(3, "command", "send"),
  // 4: a command only leads on in the recording.
  exit(4, "press", "send"),
  exit(4, "command", null, 5),
  // 5: a spoken instruction a command ends beside one that leads on.
  exit(5, "command", null, 6),
  exit(5, "command", "said"),
  // 6: a spoken instruction, 7: a secret recording, no command in either.
  exit(6, "press", "said"),
  exit(7, "release", null),
  // 8: a command that carries the name of an end and does nothing: to rest it
  // doesn't run, elsewhere the recording goes on.
  exit(8, "command", "send", 0, []),
  exit(9, "command", "send", 2, []),
  // 10: one that ends it by its actions and doesn't run there.
  exit(10, "command", "send"),
];
/** What the program says of those that don't run. */
const LACKS: Record<string, Lacks[]> = {
  "8-command-0-send": [{ kind: "end-of-recording", state: 8, keys: [] }],
  "10-command-0-send": [
    { kind: "down-at-rest", keys: ["f8"], exit: "10-command-0-send" },
  ],
};
const lacks = (id: string) => LACKS[id] ?? [];

const cases: [string, StatePhase, number[], boolean][] = [
  ["rest", "idle", [0], false],
  ["a circle without a recording", "idle", [1], false],
  ["a recording without a command", "text", [2], true],
  ["a recording a command ends", "text", [3], false],
  ["a command that only leads on", "text", [4], true],
  ["one that ends beside one that leads on", "instruction", [5], false],
  ["a spoken instruction without a command", "instruction", [6], true],
  ["a secret recording without a command", "secret", [7], true],
  ["several recordings, none ended", "text", [2, 4], true],
  ["several, a command ends the first", "text", [3, 2], false],
  ["several, a command ends the last", "text", [2, 3], false],
  ["a command to rest without an action", "text", [8], true],
  ["a command to another state without an action", "text", [9], true],
  ["one that would end it and doesn't run", "text", [10], true],
  ["one that doesn't run beside one that ends it", "text", [10, 3], false],
  ["the same circle, come to without a recording", "idle", [2], false],
];
for (const [what, phase, circles, says] of cases)
  assert.equal(noCommandEnds({ exits }, { circles, phase }, lacks), says, what);
console.log(`circleFacts.test.ts: ${cases.length} cases passed`);
