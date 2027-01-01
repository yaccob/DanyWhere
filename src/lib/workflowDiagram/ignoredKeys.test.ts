// A press that does nothing and stays in its state: it stands in the picture as
// any other transition does, led back to its state, and says there what becomes
// of its key, without a bullet, since each bullet is an action.
// Run with: bun src/lib/workflowDiagram/ignoredKeys.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { IgnoredKey, WorkflowView } from "@/bindings";
import { BULLET, draw as drawWith, type DrawnBox } from "./draw";
import { drawView } from "./drawView";
import {
  drawWords,
  graphOf,
  ignoredWords,
  keyNames,
  startOrder,
} from "./fromView";
import { layouter } from "./layouter";
import { keptViews } from "./testdata/pictures";
import widths from "./widths.json";

const LANGUAGES = ["en", "de"];
await i18next.init({
  lng: "en",
  interpolation: { escapeValue: false },
  resources: Object.fromEntries(
    LANGUAGES.map((language) => [
      language,
      {
        translation: JSON.parse(
          readFileSync(
            join(
              import.meta.dir,
              `../../i18n/locales/${language}/translation.json`,
            ),
            "utf8",
          ),
        ),
      },
    ]),
  ),
});

const combo = (keys: string) => ({ keys, main_key: keys, modifiers: [] });
/** Rest, and a recording with a press on `all` that does nothing there. */
const viewOf = (
  all: string[],
  ignored: Omit<IgnoredKey, "exit">[],
): WorkflowView => {
  const [keys, ...more] = all.map(combo);
  const start = { ...combo("f9"), from: 0, on: "press", to: 1, exit: "start" };
  const nothing = {
    ...keys,
    ...(more.length > 0 && { more }),
    from: 1,
    on: "press",
    to: 1,
    exit: "nothing",
  };
  const end = { ...combo("return"), from: 1, on: "press", to: null, exit: "e" };
  const step = { prompt_id: null, text: null, key: null, values: [] };
  const does = (action: string) => [
    { ...step, action, earlier_dictations: null },
  ];
  const states = [
    { circle: 0, phase: "idle", held: [], main_keys: [] },
    { circle: 1, phase: "text", held: [], main_keys: [] },
  ];
  return {
    ...keptViews()[0][1],
    diagram: {
      states,
      transitions: [
        { ...start, steps: does("start_recording") },
        { ...nothing, steps: [] },
        { ...end, steps: does("discard_recording") },
      ],
    } as unknown as WorkflowView["diagram"],
    taps: [],
    unregistered: [],
    unreached_states: [],
    unreached_transitions: [],
    exit_pieces: [],
    not_running: [],
    ignored: ignored.map((one) => ({ exit: "nothing", ...one })),
  };
};
const draw = (view: WorkflowView, language = "en", compact = false) =>
  drawView(
    view,
    "macos",
    i18next.getFixedT(language),
    undefined,
    true,
    undefined,
    [],
    compact,
  );
/** The words of `box` below its event, line by line as they are drawn. */
const linesOf = (svg: string, { k }: DrawnBox) => {
  const [box] = new RegExp(`<g data-box="${k}"[^]*?\n</g>`).exec(svg)!;
  const [, ...below] = box.split("<line");
  return [...below.join("").matchAll(/<text[^>]*>([^<]*)</g)].map(
    ([, text]) => text,
  );
};

const TO_APP = { goes: "to_app", keeps_off: null } as const;
const CAUGHT = { goes: "caught", keeps_off: null } as const;
const HERE = { goes: "caught_here", keeps_off: null } as const;

// Each in its words, back to its state, and without a bullet; the two others
// have theirs.
for (const [language, goes, says] of [
  ["en", TO_APP, "no action, key goes to the app in front"],
  ["en", CAUGHT, "no action, key is caught"],
  ["en", HERE, "no action, key is caught"],
  ["de", TO_APP, "keine Aktion, Taste geht an die App vorn"],
  ["de", CAUGHT, "keine Aktion, Taste wird abgefangen"],
  ["de", HERE, "keine Aktion, Taste wird abgefangen"],
] as const) {
  const drawn = await draw(viewOf(["f6"], [{ keys: "f6", ...goes }]), language);
  assert.deepEqual(drawn.problems, []);
  const box = drawn.boxes.find(({ exits }) => exits.includes("nothing"))!;
  assert.deepEqual([box.from, box.to, box.actions], [1, 1, []]);
  assert.deepEqual(linesOf(drawn.svg, box), [says]);
  for (const other of drawn.boxes.filter((one) => one !== box))
    for (const line of linesOf(drawn.svg, other))
      assert.ok(line.startsWith(BULLET), line);
}

// On several keys it says once what is so for all of them, and else of which.
for (const [second, expected] of [
  [CAUGHT, ["no action, key is caught"]],
  [
    TO_APP,
    [
      "F6: no action, key is caught",
      "F7: no action, key goes to the app in front",
    ],
  ],
] as const) {
  const view = viewOf(
    ["f6", "f7"],
    [
      { keys: "f6", ...CAUGHT },
      { keys: "f7", ...second },
    ],
  );
  const drawn = await draw(view);
  const box = drawn.boxes.find(({ exits }) => exits.includes("nothing"))!;
  assert.deepEqual(linesOf(drawn.svg, box), expected);
}

// Its field says why, and which end it keeps off.
const end = { keys: "ctrl+space", while_down: "tab" };
for (const [language, one, expected] of [
  [
    "de",
    { ...CAUGHT, keeps_off: end },
    [
      "Tut hier nichts. Die App vorn bekommt die Taste nicht, weil sie in einem anderen Zustand etwas tut.",
      "Ohne diesen Übergang würde „⌃ Leertaste drücken“ gelten, solange ⇥ unten ist.",
    ],
  ],
  ["de", TO_APP, ["Tut hier nichts und geht an die App vorn."]],
  ["en", HERE, ["Does nothing here. The app in front doesn't get the key."]],
] as const) {
  const view = viewOf(["f6"], [{ keys: "f6", ...one }]);
  const t = i18next.getFixedT(language);
  const says = (exit: string) => ignoredWords(view, [exit], "says", "macos", t);
  assert.deepEqual(says("nothing"), expected);
  assert.deepEqual(says("start"), []);
}

// The picture is laid out once, with these boxes among the others.
{
  const view = viewOf(["f6"], [{ keys: "f6", ...CAUGHT }]);
  const t = i18next.getFixedT("en");
  let layouts = 0;
  await drawWith(
    {
      graph: graphOf(view, "macos", t),
      names: keyNames("macos", t),
      words: drawWords(view, "macos", t),
      widths,
      startOrder: startOrder(view),
    },
    {
      layout: (graph) => {
        layouts++;
        return layouter.layout(graph);
      },
    },
  );
  assert.equal(layouts, 1);
}

// Every way the core draws stands in the picture, and each of these says what
// becomes of its key. The boxes that do nothing and stay, as the page tells them
// (`keyWayOf`), are those the core names.
let ignored = 0;
for (const [name, view] of keptViews())
  for (const compact of [false, true]) {
    const { boxes } = await draw(view, "en", compact);
    const stand = new Set(boxes.flatMap(({ exits }) => exits));
    for (const { exit } of view.diagram.transitions)
      assert.ok(stand.has(exit!), `${name}: ${exit}`);
    for (const { exit } of view.ignored ?? []) {
      const own = boxes.filter(({ exits }) => exits.includes(exit));
      assert.ok(own.length > 0, `${name}: ${exit}`);
      for (const { from, to, text, actions } of own) {
        assert.deepEqual([to, actions], [from, []], `${name}: ${exit}`);
        assert.match(text, /^no action, key /, `${name}: ${exit}`);
      }
      ignored += own.length;
    }
    const named = new Set((view.ignored ?? []).map(({ exit }) => exit));
    for (const { from, to, actions, exits } of boxes)
      if (to === from && actions.length === 0)
        assert.ok(
          exits.every((exit) => named.has(exit)),
          `${name}: ${exits}`,
        );
  }
assert.ok(ignored > 0);

console.log("ignoredKeys: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
