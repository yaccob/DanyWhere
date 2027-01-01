// A key that is tapped looks like none that is let go of, also without the
// word beside it (user, 2027-01-01): its cap is split in the middle, pressed on
// the left and up again on the right, in both views, in light and dark, and
// where it doesn't run. No other cap is split.
// Run with: bun src/lib/workflowDiagram/tapCaps.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { WorkflowView } from "@/bindings";
import { tapsIn } from "@/components/settings/workflow/testdata/pretendCore";
import { contrast, levelContrast } from "./caps";
import { CAP_TEXT_READS, LEVELS_APART, palettesFrom } from "./colours";
import { DARK, LIGHT, type Drawn, type Moves, type Palette } from "./draw";
import { drawView } from "./drawView";
import { systemOf, testViews } from "./testdata/pictures";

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

/** A cap as it is drawn: its shapes without where they lie. */
interface Look {
  label: string;
  shapes: string;
  fills: string[];
  ink: string;
}

const attribute = (shape: string, name: string) =>
  new RegExp(` ${name}="([^"]*)"`).exec(shape)?.[1];

/** The caps in a part of the SVG, each with all that is drawn for it. */
const looksIn = (part: string): Look[] =>
  [
    ...part.matchAll(
      /((?:<(?:rect|path) data-(?:cap|half|drop)[^>]*>\s*)+)(<text[^>]*>)([^<]*)</g,
    ),
  ].map(([, shapes, text, label]) => ({
    label,
    shapes: shapes
      .replace(/ data-cap="[^"]*"/g, "")
      .replace(/ (?:x|y|d|width)="[^"]*"/g, ""),
    // Of a split one the halves, beside each other, and its edge without one.
    fills: [...shapes.matchAll(/<(?:rect data-cap|path data-half)[^>]*>/g)]
      .map(([shape]) => attribute(shape, "fill")!)
      .filter((fill) => fill !== "none"),
    ink: attribute(text, "fill")!,
  }));

/** The left half of one that doesn't run: a quarter of the grey ink. */
const greyOf = ({ mutedInk, mutedFill }: Palette) => {
  const [ink, fill] = [mutedInk, mutedFill].map((colour) =>
    [1, 3, 5].map((at) => parseInt(colour.slice(at, at + 2), 16)),
  );
  const mixed = ink.map((c, i) => Math.round((c + 3 * fill[i]) / 4));
  return `#${mixed.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
};

/** The caps of each box's event, and those of the keys its actions press. */
const boxesOf = (drawn: Drawn) =>
  drawn.boxes.map((box) => {
    const [whole] = new RegExp(`<g data-box="${box.k}"[^]*?\n</g>`).exec(
      drawn.svg,
    )!;
    const [head, ...actions] = whole.split("<line");
    const event = looksIn(head);
    assert.equal(event.length, box.caps.length, `${box.event}: its caps`);
    return { on: box.on, event, actions: looksIn(actions.join("<line")) };
  });

/** `view` where a press of a key that is let go of later does nothing, as in a
 * tap: in the kept views it starts or ends a recording, and the compact picture
 * keeps the two apart. */
const withTaps = (view: WorkflowView): WorkflowView => {
  const diagram = {
    ...view.diagram,
    transitions: view.diagram.transitions.map((way) =>
      way.on === "press" && way.to !== null ? { ...way, steps: [] } : way,
    ),
  };
  return { ...view, diagram, taps: tapsIn(diagram, new Set()) };
};
/** Every tap of it is on two more keys, one of them a combination. */
const onSeveral = (view: WorkflowView): WorkflowView => {
  const ways = new Set(
    view.taps!.flatMap(({ presses, release }) => [...presses, release]),
  );
  const more = ["shift+f17", "f18"].map((keys) => ({
    keys,
    main_key: keys.split("+").pop()!,
    modifiers: [],
  }));
  return {
    ...view,
    diagram: {
      ...view.diagram,
      transitions: view.diagram.transitions.map((way, i) =>
        ways.has(i) ? { ...way, more } : way,
      ),
    },
  };
};
const neverRunning = (view: WorkflowView): WorkflowView => ({
  ...view,
  unreached_states: view.diagram.states.map((_, i) => i),
  unreached_transitions: view.diagram.transitions.map((_, i) => i),
});

const views = testViews()
  .filter(([name]) => /^(template-|factory-)/.test(name))
  .map(([name, view]): [string, WorkflowView] => [name, withTaps(view)]);
// What the page makes of a workflow changed by hand, with the program's taps.
const { states: byHand } = JSON.parse(
  readFileSync(
    join(
      import.meta.dir,
      "../../components/settings/workflow/testdata/byHand.json",
    ),
    "utf8",
  ),
) as { states: Record<string, { view?: WorkflowView }> };
for (const [name, { view }] of Object.entries(byHand))
  if (view?.taps?.length) views.push([`by hand ${name}`, view]);
const templates = views.filter(([name]) => /^template-/.test(name));
assert.equal(templates.length, 9);
assert.ok(templates.every(([, { taps }]) => taps!.length > 0));
const [, MAC] = views.find(
  ([name]) => name === "template-one_key_as_spoken-macos",
)!;
views.push(["several keys", onSeveral(MAC)]);

const failures: string[] = [];
let taps = 0;
for (const [name, view] of views)
  for (const [runs, shown] of [
    ["runs", view],
    ["never", neverRunning(view)],
  ] as const)
    for (const compact of [false, true])
      for (const [theme, palette] of [
        ["light", LIGHT],
        ["dark", DARK],
      ] as const) {
        const drawn = await drawView(
          shown,
          systemOf(name),
          t,
          palette,
          true,
          undefined,
          [],
          compact,
        );
        const boxes = boxesOf(drawn);
        const on = (...which: Moves[]) =>
          boxes.filter((box) => which.includes(box.on));
        const where = `${name}, ${runs}, ${compact ? "compact" : "whole"}, ${theme}`;
        const tapped = on("tap").flatMap(({ event }) => event);
        // A tap stands as its press and its release in the whole picture.
        assert.equal(
          tapped.length > 0,
          compact && shown.taps!.length > 0,
          `${where}: taps`,
        );
        if (name.startsWith("template-"))
          assert.ok(on("release").length > 0, `${where}: releases`);
        taps += tapped.length;
        const others = [
          ...on("press", "release", "time").flatMap(({ event }) => event),
          ...boxes.flatMap(({ actions }) => actions),
        ];
        const looks = new Set(others.map(({ shapes }) => shapes));
        const alike = tapped.filter(({ shapes }) => looks.has(shapes));
        if (alike.length)
          failures.push(
            `${where}: ${alike.length} of ${tapped.length} tapped caps look like others`,
          );
        const whole = tapped.filter(({ fills }) => fills.length !== 2);
        if (whole.length)
          failures.push(
            `${where}: ${whole.length} of ${tapped.length} tapped caps are not split`,
          );
        assert.ok(
          others.every(({ fills }) => fills.length === 1),
          `${where}: another cap is split`,
        );
        for (const { fills, shapes } of tapped) {
          const grey = shapes.includes("stroke-dasharray");
          assert.ok(grey || runs === "runs", `${where}: not grey`);
          if (fills.length === 2)
            assert.deepEqual(
              fills,
              grey
                ? [greyOf(palette), palette.mutedFill]
                : [palette.capDown, palette.capUp],
            );
        }
        if (name === "several keys" && compact)
          assert.ok(
            ["⇧", "F17", "F18"].every((key) =>
              tapped.some(({ label }) => label === key),
            ),
            where,
          );
      }
assert.ok(taps > 100, `${taps} tapped caps`);
assert.deepEqual(failures, []);

/** A tapped cap of `MAC`, drawn in `palette`. */
const tapIn = async (palette: Palette) => {
  const drawn = await drawView(
    MAC,
    "macos",
    t,
    palette,
    true,
    undefined,
    [],
    true,
  );
  return boxesOf(drawn).find(({ on }) => on === "tap")!.event[0];
};

// The letters read on both halves and the halves are as far apart as two
// levels, with the approved colours and with a person's own.
const own = palettesFrom(
  '{ "light": { "capUp": "#ffe", "capDown": "#6f9fd8" } }',
);
assert.deepEqual(own.problems, []);
for (const palette of [LIGHT, DARK, own.light]) {
  const { fills, ink } = await tapIn(palette);
  assert.deepEqual(fills, [palette.capDown, palette.capUp]);
  assert.ok(contrast(fills[0], fills[1]) >= LEVELS_APART);
  for (const fill of fills) assert.ok(contrast(fill, ink) >= CAP_TEXT_READS);
}
// Where it doesn't run, pale as all that is grey: the halves still differ, and
// the letters read on the darker one too (at least 3).
for (const palette of [LIGHT, DARK]) {
  assert.ok(contrast(greyOf(palette), palette.mutedFill) >= 1.3);
  assert.ok(contrast(greyOf(palette), palette.mutedInk) >= 3);
}
// Letters that read on a pressed key and not on the half that is up are told.
const unread = { ...LIGHT, capUp: "#303030", capUpInk: "#ffffff" };
assert.ok(contrast(unread.capUp, unread.capDownInk) < 1.5);
assert.ok(levelContrast(unread).ink < 1.5);

console.log(`tapped caps: ${taps} are split and like no other, ok`);
process.exit(0);
