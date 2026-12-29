// Every colour of the workflow picture comes from workflow-colors.json in
// the app's data folder, read each time a picture is drawn, so a colour
// changes without a new build. Without the file the approved colours hold;
// a value that doesn't read keeps its default and is named.
// Run with: bun src/lib/workflowDiagram/colours.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import { contrast } from "./caps";
import { draw, DARK, LIGHT, type Palette } from "./draw";
import {
  COLOURS_FILE,
  palettesFrom,
  readColours,
  type ColoursFile,
} from "./colours";
import widths from "./widths.json";
import { DRAWING_KEYS, DRAWING_WORDS } from "./testdata/drawingModel";

assert.equal(COLOURS_FILE, "workflow-colors.json");

// No file: the approved colours, nothing to say.
assert.deepEqual(palettesFrom(null), {
  light: LIGHT,
  dark: DARK,
  problems: [],
});

// Every colour of the palette can be set, light and dark apart, the
// keycaps' three levels and their edge among them.
const every = Object.keys(LIGHT) as (keyof Palette)[];
for (const name of [
  "capUp",
  "capDown",
  "capHeld",
  "capEdge",
  "circleFill",
  "boxFill",
  "line",
  "background",
] as const)
  assert.ok(every.includes(name), name);
const allSet = palettesFrom(
  JSON.stringify({
    light: Object.fromEntries(every.map((n) => [n, "#010203"])),
    dark: Object.fromEntries(every.map((n) => [n, "#A0B0C0"])),
  }),
);
for (const n of every) {
  assert.equal(allSet.light[n], "#010203", `light ${n}`);
  assert.equal(allSet.dark[n], "#A0B0C0", `dark ${n}`);
}

// One colour set: only that one changes, the other side stays.
const one = palettesFrom('{ "light": { "capHeld": "#000" } }');
assert.deepEqual(one.light, { ...LIGHT, capHeld: "#000" });
assert.deepEqual(one.dark, DARK);
assert.deepEqual(one.problems, []);

// What doesn't read keeps its default and is named, never a whole file lost.
const bad = palettesFrom(
  JSON.stringify({
    light: { capUp: "pink", boxFill: "#12345", circleFill: "#aBc123" },
    dark: { capDowm: "#000000", ink: 7 },
    medium: {},
  }),
);
assert.equal(bad.light.capUp, LIGHT.capUp);
assert.equal(bad.light.boxFill, LIGHT.boxFill);
assert.equal(bad.light.circleFill, "#aBc123");
assert.deepEqual(bad.dark, DARK);
assert.deepEqual(bad.problems, [
  'light.capUp: "pink" is no colour (#rgb or #rrggbb)',
  'light.boxFill: "#12345" is no colour (#rgb or #rrggbb)',
  "dark.capDowm: no such colour",
  "dark.ink: 7 is no colour (#rgb or #rrggbb)",
  "medium: only light and dark",
]);
for (const text of ["", "{", "[]", '"light"', "null", '{ "light": 3 }']) {
  const read = palettesFrom(text);
  assert.deepEqual([read.light, read.dark], [LIGHT, DARK], text);
  assert.equal(read.problems.length, 1, text);
}

// Levels that come too close to tell apart without colour are named; the
// colours chosen are drawn all the same.
const close = palettesFrom(
  '{ "dark": { "capDown": "#2a2a2a", "capHeldInk": "#202020" } }',
);
assert.equal(close.dark.capDown, "#2a2a2a");
assert.deepEqual(close.problems, [
  "dark: the keycaps' levels are 1.3 apart, 2.5 keep them apart without colour",
  "dark: a keycap's text has a contrast of 1.2, 4.5 reads",
]);
// The named colours are measured as the hex ones: black ink on a black
// cap is told, white on white too.
assert.deepEqual(
  palettesFrom('{ "light": { "capHeld": "black", "capHeldInk": "black" } }')
    .problems,
  ["light: a keycap's text has a contrast of 1.0, 4.5 reads"],
);
assert.deepEqual(
  palettesFrom('{ "light": { "capUp": "white", "capUpInk": "white" } }')
    .problems,
  ["light: a keycap's text has a contrast of 1.0, 4.5 reads"],
);

// The file is read each time: a change shows at the next picture.
let text: string | null = null;
let reads = 0;
const file: ColoursFile = {
  exists: async () => text !== null,
  read: async () => {
    reads += 1;
    if (text === null) throw new Error("gone");
    return text;
  },
};
assert.deepEqual((await readColours(file)).light, LIGHT);
assert.equal(reads, 0);
text = '{ "light": { "capHeld": "#102030" } }';
assert.equal((await readColours(file)).light.capHeld, "#102030");
text = '{ "light": { "capHeld": "#405060" } }';
assert.equal((await readColours(file)).light.capHeld, "#405060");
assert.equal(reads, 2);
// A file that is there and can't be read: the defaults, and why.
const locked: ColoursFile = {
  exists: async () => true,
  read: async () => {
    throw new Error("permission denied");
  },
};
const unread = await readColours(locked);
assert.deepEqual([unread.light, unread.dark], [LIGHT, DARK]);
assert.deepEqual(unread.problems, [
  "workflow-colors.json not read: Error: permission denied",
]);

// The picture draws in the colours read: each fill and stroke of a box,
// a circle and the keycaps comes from the file.
const chosen = palettesFrom(
  JSON.stringify({
    light: {
      circleFill: "#C0FFEE",
      boxFill: "#FACADE",
      capUp: "#FFFFF0",
      capDown: "#909090",
      capHeld: "#101010",
      capEdge: "#222222",
    },
  }),
);
assert.deepEqual(chosen.problems, []);
const drawn = await draw(
  {
    graph: {
      states: [{ held: [] }, { held: ["⌃ Leertaste"] }],
      trans: [
        {
          from: 0,
          on: "press",
          key: "⌃ Leertaste",
          other: false,
          to: 1,
          sig: "a",
          text: "",
          muted: false,
        },
        {
          from: 1,
          on: "time",
          key: "⌃ Leertaste",
          other: false,
          to: 1,
          sig: "b",
          text: "",
          muted: false,
        },
        {
          from: 1,
          on: "release",
          key: "⌃ Leertaste",
          other: false,
          to: null,
          sig: "c",
          text: "",
          muted: false,
        },
      ],
    },
    names: DRAWING_KEYS,
    words: DRAWING_WORDS,
    widths,
    startOrder: [],
    keys: "caps",
    palette: chosen.light,
  },
  new ELK(),
);
for (const c of ["#C0FFEE", "#FACADE", "#FFFFF0", "#909090", "#101010"])
  assert.ok(drawn.svg.includes(`fill="${c}"`), c);
assert.ok(drawn.svg.includes(`stroke="#222222"`));
for (const c of [LIGHT.circleFill, LIGHT.boxFill, LIGHT.capDown])
  assert.ok(!drawn.svg.includes(`"${c}"`), c);

// The place of a missing end has the app's error colour, and its words read
// on the picture's ground (WCAG's 4.5).
const theme = readFileSync(
  join(import.meta.dir, "../../styles/theme.css"),
  "utf8",
);
for (const [look, palette] of [
  ["light", LIGHT],
  ["dark", DARK],
] as const) {
  const [, error] = theme.match(
    new RegExp(`--${look}-color-error: (#[0-9a-f]{6});`),
  )!;
  assert.equal(palette.missing.toLowerCase(), error, `${look}: theme.css's`);
  const ground = palette.background.replace("white", "#ffffff");
  const reads = contrast(palette.missing, ground);
  assert.ok(reads >= 4.5, `${look}: ${reads.toFixed(1)} reads`);
}

console.log("workflow colours from workflow-colors.json: ok");
process.exit(0);
