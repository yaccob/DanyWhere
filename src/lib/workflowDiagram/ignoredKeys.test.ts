// A press that does nothing and stays in its state: it stands in the picture as
// any other transition does, led back to its state, and says there what becomes
// of its key, without a bullet, since each bullet is an action.
// Run with: bun src/lib/workflowDiagram/ignoredKeys.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { WorkflowView } from "@/bindings";
import { BULLET, draw as drawWith, ignoresKey, type DrawnBox } from "./draw";
import { drawView } from "./drawView";
import {
  drawWords,
  graphOf,
  keyNames,
  OTHER_KEY,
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
const viewOf = (all: string[], unregistered: string[] = []): WorkflowView => {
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
    unregistered,
    unreached_states: [],
    unreached_transitions: [],
    exit_pieces: [],
    not_running: [],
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

// Back to its state, and without a bullet; the two others have theirs. Its key
// is caught, but for one that is registered nowhere.
for (const [language, keys, unregistered, says] of [
  ["en", ["f6"], [], "no action, key is caught"],
  ["en", ["f6", "f7"], [], "no action, key is caught"],
  ["en", [OTHER_KEY], [], "no action, key goes to the app in front"],
  ["en", ["f6"], ["nothing"], "no action, key goes to the app in front"],
  ["de", ["f6"], [], "keine Aktion, Taste wird abgefangen"],
  ["de", [OTHER_KEY], [], "keine Aktion, Taste geht an die App vorn"],
] as const) {
  const drawn = await draw(viewOf([...keys], [...unregistered]), language);
  assert.deepEqual(drawn.problems, []);
  const box = drawn.boxes.find(({ exits }) => exits.includes("nothing"))!;
  assert.deepEqual([box.from, box.to, box.actions], [1, 1, []]);
  assert.deepEqual(linesOf(drawn.svg, box), [says]);
  for (const other of drawn.boxes.filter((one) => one !== box))
    for (const line of linesOf(drawn.svg, other))
      assert.ok(line.startsWith(BULLET), line);
}

// The picture is laid out once, with these boxes among the others.
{
  const view = viewOf(["f6"]);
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

// Every way the core draws stands in the picture, large and compact, and each
// that does nothing and stays says what becomes of its key.
let ignored = 0;
for (const [name, view] of keptViews())
  for (const compact of [false, true]) {
    const { boxes } = await draw(view, "en", compact);
    const stand = new Set(boxes.flatMap(({ exits }) => exits));
    for (const { exit, on, from, to, steps } of view.diagram.transitions) {
      assert.ok(stand.has(exit!), `${name}: ${exit}`);
      if (on !== "press" || (to ?? 0) !== from || steps.length > 0) continue;
      const own = boxes.filter(({ exits }) => exits.includes(exit!));
      for (const box of own) {
        assert.ok(ignoresKey(box), `${name}: ${exit}`);
        assert.match(box.text, /^no action, key /, `${name}: ${exit}`);
      }
      ignored += own.length;
    }
  }
assert.ok(ignored > 0);

console.log("ignoredKeys: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
