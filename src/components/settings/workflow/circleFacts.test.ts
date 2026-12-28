// Whether a command from outside ends the recording of a circle
// (`noCommandEnds` in `circleFacts.ts`), for the circles one of the picture
// stands for.
// Run with: bun src/components/settings/workflow/circleFacts.test.ts
import assert from "node:assert/strict";
import type { EditableExit } from "@/bindings";
import { noCommandEnds } from "./circleFacts";

const exit = (
  from: number,
  on: string,
  phase: string,
  end: string | null,
  to = 0,
): EditableExit => ({
  id: `${from}-${on}-${to}-${end}`,
  from,
  on,
  keys: on === "command" ? "toggle" : "f8",
  ms: null,
  to,
  steps: [],
  pieces: null,
  end,
  phase,
  entry: null,
});

const exits = [
  // Rest and circle 1: no recording, a command that starts one in rest only.
  exit(0, "command", "idle", null, 2),
  exit(0, "press", "idle", null, 1),
  exit(1, "press", "idle", null),
  // 2: a key ends it, no command.
  exit(2, "press", "text", "send"),
  // 3: a command ends it.
  exit(3, "press", "text", "send"),
  exit(3, "command", "text", "send"),
  // 4: a command only leads on in the recording.
  exit(4, "press", "text", "send"),
  exit(4, "command", "text", null, 5),
  // 5: a spoken instruction a command ends beside one that leads on.
  exit(5, "command", "instruction", null, 6),
  exit(5, "command", "instruction", "said"),
  // 6: a spoken instruction, 7: a secret recording, no command in either.
  exit(6, "press", "instruction", "said"),
  exit(7, "release", "secret", null),
];

const cases: [string, number[], boolean][] = [
  ["rest", [0], false],
  ["a circle without a recording", [1], false],
  ["a recording without a command", [2], true],
  ["a recording a command ends", [3], false],
  ["a command that only leads on", [4], true],
  ["one that ends beside one that leads on", [5], false],
  ["a spoken instruction without a command", [6], true],
  ["a secret recording without a command", [7], true],
  ["several recordings, none ended", [2, 4, 6], true],
  ["several, a command ends the first", [3, 2], false],
  ["several, a command ends the last", [2, 3], false],
  ["a recording and a circle without one", [2, 1], false],
  ["a circle nothing leaves", [99], false],
  ["no circle", [], false],
];
for (const [what, circles, says] of cases)
  assert.equal(noCommandEnds({ exits, keys_at: [] }, circles), says, what);
console.log(`circleFacts.test.ts: ${cases.length} cases passed`);
