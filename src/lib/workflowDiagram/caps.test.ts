// A box names its event with keycaps: exactly the combination stored at it, up
// light, down dark, held past its hold time darker still; the levels stay apart
// without colour vision.
// Run with: bun src/lib/workflowDiagram/caps.test.ts
import assert from "node:assert/strict";
import ELK from "elkjs/lib/elk.bundled.js";
import { marked } from "@/lib/keyedText";
import { levelContrast, luminance } from "./caps";
import {
  DARK,
  draw,
  LIGHT,
  type DrawInput,
  type DrawnBox,
  type Graph,
  type KeyNames,
  type Moves,
} from "./draw";
import widths from "./widths.json";
import { DRAWING_KEYS, DRAWING_WORDS } from "./testdata/drawingModel";

const t = (
  from: number,
  on: Moves,
  key: string,
  to: number | null,
  sig: string,
  other = false,
) => ({ from, on, key, other, to, sig, text: "", muted: false });

// ⌃ Leertaste starts; held long it is a hold; ⇥ beside it is an
// instruction, from which either combination may go up first.
const graph: Graph = {
  states: [
    { held: [] },
    { held: ["⌃ Leertaste"] },
    { held: ["⌃ Leertaste"] },
    { held: ["⌃ Leertaste", "⌃⇥"] },
    { held: ["⌃⇥"] },
  ],
  trans: [
    t(0, "press", "⌃ Leertaste", 1, "start"),
    t(1, "time", "⌃ Leertaste", 2, "hold"),
    t(1, "press", "⌃⇥", 3, "instruct"),
    t(1, "release", "⌃ Leertaste", null, "tapped"),
    t(2, "release", "⌃ Leertaste", null, "held"),
    t(2, "press", "eine andere Taste", null, "other", true),
    t(3, "release", "⌃⇥", 1, "back"),
    t(3, "release", "⌃ Leertaste", 4, "tab alone"),
    t(4, "release", "⌃⇥", null, "end"),
  ],
};

const input = (over: Partial<DrawInput> = {}): DrawInput => ({
  graph,
  names: DRAWING_KEYS,
  words: DRAWING_WORDS,
  widths,
  startOrder: ["⌃ Leertaste"],
  ...over,
});

const drawn = await draw(input(), new ELK());
assert.deepEqual(drawn.problems, []);

// The boxes in the drawer's order are those of `graph.trans` merged and
// renumbered; find each by its event and the circle it leaves.
const byEvent = (event: string, from?: number) => {
  const found = drawn.boxes.filter(
    (b) => b.event === event && (from === undefined || b.from === from),
  );
  assert.equal(found.length, 1, `one box "${event}" from ${from}`);
  return found[0].caps.map((c) => `${c.label}:${c.level}`).join(" ");
};

assert.equal(byEvent("⌃ Leertaste drücken"), "⌃:down Leertaste:down");
assert.equal(byEvent("⌃ Leertaste festhalten"), "⌃:held Leertaste:held");
assert.equal((drawn.svg.match(/data-clock="1"/g) ?? []).length, 1);
// What is down there already doesn't stand beside it.
assert.equal(byEvent("⌃⇥ drücken"), "⌃:down ⇥:down");
const fromBoth = drawn.boxes.find((b) => b.event === "⌃⇥ drücken")!.to!;
assert.equal(byEvent("⌃⇥ loslassen", fromBoth), "⌃:up ⇥:up");
const long = drawn.boxes.find((b) => b.event === "⌃ Leertaste festhalten")!.to!;
assert.equal(byEvent("⌃ Leertaste loslassen", long), "⌃:up Leertaste:up");
// Any other key is a cap too.
assert.equal(byEvent("andere Taste drücken", long), "andere Taste:down");

// ⌃ Leertaste and Leertaste out of a state in which ⌃ is down are two, and look
// it: with ⌃ beside the one that doesn't need it they were drawn alike.
const beside = await draw(
  input({
    graph: {
      states: [{ held: [] }, { held: ["⌃"] }],
      trans: [
        t(0, "press", "⌃", 1, "down"),
        t(1, "press", "⌃ Leertaste", null, "with"),
        t(1, "press", "Leertaste", null, "without"),
      ],
    },
  }),
  new ELK(),
);
assert.deepEqual(
  beside.boxes
    .slice(1)
    .map(({ caps, event }) => [caps.map((c) => c.label).join(" "), event])
    .sort(),
  [
    ["Leertaste", "Leertaste drücken"],
    ["⌃ Leertaste", "⌃ Leertaste drücken"],
  ],
);

// Each cap is in the picture with its level.
const levels = (svg: string) =>
  [...svg.matchAll(/data-cap="(up|down|held)"/g)].map((m) => m[1]);
const all = drawn.boxes.flatMap((b) => b.caps);
assert.equal(levels(drawn.svg).length, all.length);
// the picture draws the boxes in its own order; compare as multisets
assert.deepEqual(levels(drawn.svg).sort(), all.map((c) => c.level).sort());

// The caps are named as the system names keys: Windows in English.
const windows: KeyNames = {
  ...DRAWING_KEYS,
  name: (mods, main) =>
    [...mods, main]
      .filter(Boolean)
      .map(
        (k) =>
          ({ "⌃": "Ctrl", "⇧": "Shift", Leertaste: "Space", "⇥": "Tab" })[k] ??
          k,
      )
      .join("+"),
};
const pc = await draw(input({ names: windows }), new ELK());
assert.ok(pc.svg.includes(">Ctrl</text>"));
assert.ok(pc.svg.includes(">Space</text>"));
assert.ok(pc.svg.includes(">Tab</text>"));
assert.ok(!pc.svg.includes(">⌃</text>"));
// A cap is as wide as its label: "Ctrl" and "Tab" are wider than ⌃ and ⇥.
const capWidth = (svg: string, label: string) => {
  const m = new RegExp(
    `data-cap="[^"]*"[^>]* width="([^"]*)"[^>]*/>\\s*<text [^>]*>${label}</text>`,
  ).exec(svg);
  assert.ok(m, `a cap "${label}"`);
  return Number(m[1]);
};
assert.ok(capWidth(pc.svg, "Ctrl") > capWidth(drawn.svg, "⌃"));
assert.ok(capWidth(pc.svg, "Tab") > capWidth(drawn.svg, "⇥"));

// Without colour vision: the three fills differ in brightness by a
// contrast of 2.5 at least between neighbours, up lightest and held
// darkest in either theme, and each ink reads on its fill (4.5).
for (const palette of [LIGHT, DARK]) {
  const c = levelContrast(palette);
  assert.ok(c.between >= 2.5, `levels apart: ${c.between.toFixed(2)}`);
  assert.ok(c.ink >= 4.5, `ink on fill: ${c.ink.toFixed(2)}`);
  assert.ok(luminance(palette.capUp) > luminance(palette.capDown));
  assert.ok(luminance(palette.capDown) > luminance(palette.capHeld));
}

// Every box has caps without asking for them, and no event stands in words.
const shown = (svg: string) =>
  [...svg.matchAll(/<text [^>]*>([^<]*)<\/text>/g)].map((m) => m[1]);
assert.ok(drawn.boxes.every((b) => b.caps.length > 0));
for (const { event } of drawn.boxes)
  assert.ok(!shown(drawn.svg).includes(event), `"${event}" in words`);

// The compact picture: the key a tap or a hold time begins with isn't down
// in the state they leave, and stands in their boxes all the same. A tap
// says so once beside its caps, which are split.
const compact = await draw(
  input({
    graph: {
      states: [{ held: [] }, { held: ["⇥"] }],
      trans: [
        t(0, "tap", "⌃ Leertaste", null, "tap"),
        t(0, "time", "⌃ Leertaste", 1, "hold"),
        t(1, "tap", "⌃⇥", null, "beside"),
      ],
    },
  }),
  new ELK(),
);
const capsAt = (event: string) =>
  compact.boxes
    .find((b) => b.event === event)!
    .caps.map((c) => `${c.label}:${c.level}`)
    .join(" ");
assert.equal(capsAt("⌃ Leertaste tippen"), "⌃:tapped Leertaste:tapped");
assert.equal(capsAt("⌃ Leertaste festhalten"), "⌃:held Leertaste:held");
assert.equal(capsAt("⌃⇥ tippen"), "⌃:tapped ⇥:tapped");
assert.equal(shown(compact.svg).filter((s) => s === "tippen").length, 2);
assert.equal((compact.svg.match(/data-clock="1"/g) ?? []).length, 1);

// The place of a missing release names its key as a cap too.
const place = await draw(
  input({
    graph: {
      states: [{ held: [] }, { held: ["↩"] }],
      trans: [
        t(0, "press", "↩", 1, "start"),
        { ...t(1, "release", "↩", null, "missing"), missing: true },
      ],
    },
    ids: true,
  }),
  new ELK(),
);
const [atPlace] = /<g data-place[^]*?<\/g>/.exec(place.svg)!;
assert.ok(atPlace.includes('data-cap="up"') && atPlace.includes(">↩</text>"));
assert.ok(!shown(place.svg).includes("↩ loslassen"));

// A key an action presses stands in its line as caps, the words around it
// beside them, below the line before and inside the box.
const sends = await draw(
  input({
    graph: {
      states: [{ held: [] }],
      trans: [
        {
          ...t(0, "press", "x", null, "sends"),
          actions: [
            { does: "einfügen", with: [] },
            {
              does: "die Taste (hier ⇧↩)",
              says: `die Taste (hier ${marked("⇧↩")})`,
              with: [],
            },
            { does: "fertig", with: [] },
          ],
        },
      ],
    },
  }),
  new ELK(),
);
const lines = shown(sends.svg);
assert.deepEqual(lines.slice(lines.indexOf("• einfügen")), [
  "• einfügen",
  "• die Taste (hier",
  "⇧",
  "↩",
  ")",
  "• fertig",
]);
const heightOf = (text: string) =>
  Number(new RegExp(`y="([^"]*)"[^>]*>${text}<`).exec(sends.svg)![1]);
assert.ok(heightOf("• fertig") - heightOf("• die Taste \\(hier") >= 20);
const [only] = sends.boxes;
assert.ok(heightOf("• fertig") < only.at.y + only.at.height);

console.log("workflow drawer, keycaps: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
