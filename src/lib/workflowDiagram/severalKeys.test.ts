// A transition on several combinations, any of which does it: one box with a
// row of caps for each, in the file's order, and once beside them what happens;
// one state behind it, one release out of that. A combination that doesn't work
// is dashed alone, a missing release has one place for all it is missing of.
// Run with: bun src/lib/workflowDiagram/severalKeys.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type {
  NotRunning,
  WorkflowState,
  WorkflowTransition,
  WorkflowView,
} from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import type { DrawnBox } from "./draw";
import { drawView } from "./drawView";
import { keptViews } from "./testdata/pictures";

await i18next.init({
  lng: "en",
  interpolation: { escapeValue: false },
  resources: {
    en: {
      translation: JSON.parse(
        readFileSync(
          join(import.meta.dir, "../../i18n/locales/en/translation.json"),
          "utf8",
        ),
      ),
    },
  },
});
const t = i18next.getFixedT("en");

const combo = (keys: string) => ({
  keys,
  main_key: mainKeyOf(keys),
  modifiers: [],
});
const way = (
  from: number,
  on: WorkflowTransition["on"],
  [keys, ...more]: string[],
  to: number | null,
  ...steps: { action: string; key?: string }[]
): WorkflowTransition => ({
  ...combo(keys),
  from,
  on,
  ...(more.length > 0 && { more: more.map(combo) }),
  to,
  exit: `${from} ${on} ${keys}`,
  steps: steps.map(({ action, key = null }) => ({
    action,
    key,
    prompt_id: null,
    earlier_dictations: null,
    text: null,
    values: [],
  })),
});
const state = (
  circle: number,
  phase: WorkflowState["phase"],
  down: string[] = [],
  oneOf?: string[],
): WorkflowState => ({
  circle,
  phase,
  held: down,
  main_keys: down.map(mainKeyOf),
  ...(oneOf && { one_of: [oneOf.map(combo)] }),
});
const viewOf = (
  states: WorkflowState[],
  transitions: WorkflowTransition[],
  rest: Partial<WorkflowView> = {},
): WorkflowView => ({
  ...keptViews()[0][1],
  diagram: { states, transitions },
  taps: [],
  unregistered: [],
  unreached_states: [],
  unreached_transitions: [],
  exit_pieces: [],
  not_running: [],
  ...rest,
});
const draw = async (view: WorkflowView, compact = false) => {
  const drawn = await drawView(
    view,
    "macos",
    t,
    undefined,
    true,
    undefined,
    [],
    compact,
  );
  assert.deepEqual(drawn.problems, []);
  return drawn;
};

/** The rows of caps of a box, from the top, a dashed one marked, and the words
 * beside them with how far down they stand. */
const headOf = (svg: string, { k }: Pick<DrawnBox, "k">, kind = "box") => {
  const [box] = new RegExp(`<g data-${kind}="${k}"[^]*?\n</g>`).exec(svg)!;
  const [head] = box.split("<line");
  const rows = new Map<number, string[]>();
  for (const [, y, dash, label] of head.matchAll(
    /<rect data-cap[^>]* y="([\d.]+)"[^>]*?( stroke-dasharray="3 2")?\/>\s*(?:<path data-cap[^>]*>\s*)?<text[^>]*>([^<]*)</g,
  ))
    rows.set(Number(y), [
      ...(rows.get(Number(y)) ?? []),
      `${label}${dash ? "-" : ""}`,
    ]);
  const words = [
    ...head
      .replace(/<(?:rect|path) data-cap[^>]*>\s*<text[^>]*>[^<]*<\/text>/g, "")
      .matchAll(/<text x="([\d.]+)" y="([\d.]+)"[^>]*>([^<]*)</g),
  ].map(([, x, y, text]) => ({ x: Number(x), y: Number(y), text }));
  return {
    rows: [...rows].sort(([a], [b]) => a - b).map(([, row]) => row.join(" ")),
    ys: [...rows.keys()].sort((a, b) => a - b),
    words,
  };
};

const START = [{ action: "start_recording" }];
const PRESSED = { action: "send_key", key: "pressed" };
const END = [{ action: "stop_recording" }, { action: "insert" }, PRESSED];
const THREE = ["return", "shift+return", "space"];

/** Rest, a recording, and the state in which one of `keys` is down. */
const ended = (keys: string[], rest: Partial<WorkflowView> = {}) =>
  viewOf(
    [state(0, "idle"), state(1, "text"), state(2, "text", [], keys)],
    [
      way(0, "press", ["f9"], 1, ...START),
      way(1, "press", keys, 2),
      way(2, "release", keys, null, ...END),
    ],
    rest,
  );

const three = await draw(ended(THREE));
assert.equal(three.boxes.length, 3);
assert.equal(three.states.length, 3);
const [, press, release] = three.boxes;
assert.equal(press.event, "press ↩, ⇧↩, or Space");
assert.equal(release.event, "release ↩, ⇧↩, or Space");
assert.deepEqual([press.key, press.more], ["return", THREE.slice(1)]);
for (const [box, word] of [
  [press, "press"],
  [release, "release"],
] as const) {
  const { rows, ys, words } = headOf(three.svg, box);
  assert.deepEqual(rows, ["↩", "⇧ ↩", "Space"]);
  assert.deepEqual(
    words.map(({ text }) => text),
    [word],
  );
  // Beside the middle row, and right of the widest.
  assert.ok(words[0].y > ys[1] && words[0].y < ys[2]);
  const wide = [
    ...three.svg.matchAll(
      /<rect data-cap[^>]* x="([\d.]+)"[^>]* width="([\d.]+)"/g,
    ),
  ]
    .map(([, x, width]) => Number(x) + Number(width))
    .filter((end) => end > box.at.x && end < box.at.x + box.at.width);
  assert.ok(words[0].x > Math.max(...wide));
}
// Which one is appended nobody can say beforehand.
assert.deepEqual(
  release.actions.map(({ says, does }) => says ?? does),
  ["finish text recording", "insert", "append the pressed key"],
);
assert.equal(release.own, "");
// One of them is down in the state, each main key once.
assert.deepEqual(three.states[2].oneOf, [THREE]);

// Two and eight combinations; the box grows by a row for each.
const two = await draw(ended(THREE.slice(0, 2)));
const EIGHT = ["a", "b", "c", "d", "e", "f", "g", "h"].map((k) => `ctrl+${k}`);
const eight = await draw(ended(EIGHT));
const heights = [two, three, eight].map(({ boxes }) => boxes[1].at.height);
assert.equal(heights[1] - heights[0], (heights[2] - heights[0]) / 6);
assert.equal(headOf(eight.svg, eight.boxes[1]).rows.length, 8);

// Tapped, they are one box in the compact picture, with one word.
const tap = await draw(
  ended(THREE, { taps: [{ state: 2, presses: [1], release: 2, hold: null }] }),
  true,
);
assert.equal(tap.boxes.length, 2);
assert.equal(tap.boxes[1].event, "tap ↩, ⇧↩, or Space");
assert.deepEqual(headOf(tap.svg, tap.boxes[1]).words.length, 1);
assert.equal(headOf(tap.svg, tap.boxes[1]).rows.length, 3);

// One that isn't registered here, or lacks something, is dashed alone.
const oneOff = await draw(
  ended(THREE, {
    unregistered_keys: [{ exit: "1 press return", keys: "shift+return" }],
  }),
);
assert.deepEqual(headOf(oneOff.svg, oneOff.boxes[1]).rows, [
  "↩",
  "⇧- ↩-",
  "Space",
]);
assert.equal(oneOff.boxes[1].muted, false);
assert.deepEqual(
  oneOff.boxes[1].stopped?.map(({ keys, lacks }) => [keys, lacks[0].kind]),
  [["shift+return", "fault"]],
);

/** The press leads to a state with the release of the keys `up` alone. */
const lacking = (up: string[], not_running: Partial<NotRunning>[]) =>
  viewOf(
    [state(0, "idle"), state(1, "text"), state(2, "text", [], THREE)],
    [
      way(0, "press", ["f9"], 1, ...START),
      way(1, "press", THREE, 2),
      ...(up.length ? [way(2, "release", up, null, ...END)] : []),
    ],
    {
      not_running: not_running.map((one) => ({
        id: "1 press return",
        state: 1,
        down: [],
        phase: "text",
        lacks: [],
        ...one,
      })),
    },
  );
const space = await draw(
  lacking(THREE.slice(0, 2), [
    { keys: "space", lacks: [{ kind: "release", keys: ["space"], state: 2 }] },
  ]),
);
assert.equal(space.boxes[1].lacks, undefined);
assert.deepEqual(headOf(space.svg, space.boxes[1]).rows, [
  "↩",
  "⇧ ↩",
  "Space-",
]);
assert.deepEqual(
  space.missing.map(({ from, key, more }) => [from, key, more]),
  [[2, "space", undefined]],
);
// A state drawn once for two keys that may be down in it says what one of
// several doesn't do with either.
const alike = await draw(
  viewOf(
    [
      state(0, "idle"),
      state(1, "text"),
      state(3, "text", ["f7"]),
      state(3, "text", ["f8"]),
    ],
    [
      way(0, "press", ["f9"], 1, ...START),
      way(1, "press", ["f7"], 2),
      way(1, "press", ["f8"], 3),
      { ...way(2, "press", THREE, null, ...END), exit: "end" },
      { ...way(3, "press", THREE, null, ...END), exit: "end" },
    ],
    {
      not_running: [
        {
          id: "end",
          state: 3,
          down: ["f8"],
          phase: "text",
          keys: "space",
          lacks: [{ kind: "fault", exit: "end", code: "key-not-taken" }],
        },
      ],
    },
  ),
);
assert.equal(alike.states.length, 3);
assert.deepEqual(
  alike.boxes.flatMap(({ stopped }) => stopped?.map(({ keys }) => keys) ?? []),
  ["space"],
);
// The program names each key that lacks its release by itself, and the start,
// which nothing ends then, only the first: it is one place all the same.
const eachAlone = await draw(
  lacking(
    [],
    [
      {
        lacks: THREE.map((key) => ({
          kind: "end-of-recording",
          keys: [key],
          state: 2,
        })),
      },
      {
        id: "0 press f9",
        state: 0,
        phase: "idle",
        lacks: [{ kind: "end-of-recording", keys: ["return"], state: 2 }],
      },
    ],
  ),
);
assert.deepEqual(
  eachAlone.missing.map(({ key, more }) => [key, more]),
  [["return", THREE.slice(1)]],
);
assert.deepEqual(
  eachAlone.boxes.map(({ releases }) => releases?.length),
  [1, 1],
);
// None of them has its release: one place for the three.
const none = await draw(
  lacking([], [{ lacks: [{ kind: "release", keys: THREE, state: 2 }] }]),
);
assert.equal(none.boxes[1].lacks?.length, 1);
assert.deepEqual(
  none.missing.map(({ key, more }) => [key, more]),
  [["return", THREE.slice(1)]],
);
assert.deepEqual(headOf(none.svg, none.missing[0], "place").rows, [
  "↩",
  "⇧ ↩",
  "Space",
]);

// Two presses of one key each lead there, and only elsewhere one press is on
// both: that says nothing of this state. Of a key pressed on the way there it
// does.
const placesAt = async (last: WorkflowTransition[], keys: string[]) => {
  const { missing } = await draw(
    viewOf(
      [state(0, "idle"), ...[1, 2, 3].map((circle) => state(circle, "text"))],
      [
        way(0, "press", ["f9"], 1, ...START),
        ...last,
        way(1, "press", ["f1"], null, { action: "discard_recording" }),
      ],
      {
        not_running: last.map(({ exit }) => ({
          id: exit!,
          state: Number(exit!.split(" ")[0]),
          down: [],
          phase: "text",
          lacks: keys.map((key) => ({
            kind: "release",
            keys: [key],
            state: 3,
          })),
        })),
      },
    ),
  );
  return missing.map(({ key, more = [] }) => [key, ...more]);
};
assert.deepEqual(
  await placesAt(
    [
      way(1, "press", ["return", "space"], 2),
      way(2, "press", ["return"], 3),
      way(2, "press", ["space"], 3),
    ],
    ["return", "space"],
  ),
  [["return"], ["space"]],
);
assert.deepEqual(
  await placesAt(
    [way(1, "press", ["return", "space"], 2), way(2, "press", ["f5"], 3)],
    ["return", "space"],
  ),
  [["return", "space"]],
);

// A release that names its key alone, of one pressed with another, presses
// that; come to with two of them, neither is named.
const own = async (held: string[], oneOf?: string[]) => {
  const { boxes } = await draw(
    viewOf(
      [state(0, "idle"), state(2, "text", held, oneOf)],
      [
        way(0, "press", ["shift+return"], 1, ...START),
        way(1, "release", ["return"], null, PRESSED),
      ],
    ),
  );
  return boxes[1].own;
};
assert.equal(await own(["shift+return"]), "shift+return");
assert.equal(await own([], ["return", "shift+return"]), "");

console.log("several keys at one transition: ok");
process.exit(0);
