// The one command a pattern or a proposal is drawn with
// (`bun scripts/workflow-draw.ts`): the drawer of the app, its model in,
// SVG out (`bun scripts/workflow-draw.test.ts`).
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import { DARK, draw, LIGHT } from "../src/lib/workflowDiagram/draw";
import { excerpt } from "../src/lib/workflowDiagram/excerpt";
import {
  numbersOf,
  patternGraph,
  patternKeysOn,
  withSteps,
  type Pattern,
} from "../src/lib/workflowDiagram/pattern";
import widths from "../src/lib/workflowDiagram/widths.json";
import { drawCommand, WORDS } from "./workflow-draw";

const lib = join(import.meta.dir, "../src/lib/workflowDiagram");
const MODEL = join(lib, "testdata/issue-86-modell-berichtigt.json");
const model = JSON.parse(readFileSync(MODEL, "utf8")) as Pattern;
const approved = readFileSync(join(lib, "testdata/issue-296-B.svg"), "utf8");
const START = "⌃ Leertaste,Leertaste,⇧ Leertaste,↩,⌃↩,⌃⇧↩";
const FOOTER =
  "Tasten für die ganze App, in jedem Kreis: ⌃⇧C Zum Kontext · " +
  "⌃⇧V Letzte Transkription einfügen · ⌃⇧L Profil wechseln · " +
  "⌃⇧A Profil nach Anwendung wählen";
const dir = mkdtempSync(join(tmpdir(), "workflow-draw-"));

// The approved picture comes out of the command byte for byte: words, the
// actions in one line, the approved colours.
const words = await drawCommand([
  MODEL,
  "--keys",
  "words",
  "--one-line",
  "--start",
  START,
  "--footer",
  FOOTER,
]);
assert.ok(words.svg === approved, "issue-296-B.svg byte for byte");
assert.deepEqual(words.problems, []);

// Keycaps named as the app names them on Windows in English, the actions
// one per line, dark colours from a colours file, an excerpt: the same
// picture as the drawer gives for the same input.
const colours = join(dir, "workflow-colors.json");
writeFileSync(colours, '{ "dark": { "capHeld": "#000000" } }');
const spec = join(dir, "excerpt.json");
writeFileSync(
  spec,
  JSON.stringify({
    whole: [8, 15, 24],
    wayIn: [
      [0, 1],
      [1, 8],
    ],
    added: [{ from: 8, on: "release", key: "⌃", to: null, text: "offen" }],
  }),
);
const cut = await drawCommand([
  MODEL,
  "--system",
  "windows",
  "--language",
  "en",
  "--colors",
  colours,
  "--dark",
  "--excerpt",
  spec,
  "--title",
  "Excerpt",
]);
const en = JSON.parse(
  readFileSync(
    join(import.meta.dir, "../src/i18n/locales/en/translation.json"),
    "utf8",
  ),
);
const t = (k: string) => en.keyNames[k.replace("keyNames.", "")] ?? k;
const direct = await draw(
  {
    graph: excerpt(withSteps(patternGraph(model)), {
      numbers: numbersOf(model),
      whole: [8, 15, 24],
      wayIn: [
        [0, 1],
        [1, 8],
      ],
      added: [
        {
          from: 8,
          on: "release",
          key: "⌃",
          other: false,
          to: null,
          sig: "offen",
          text: "offen",
          steps: ["offen"],
          muted: true,
        },
      ],
    }),
    names: patternKeysOn("windows", t),
    words: { ...WORDS.en, title: "Excerpt" },
    widths,
    startOrder: [],
    palette: { ...DARK, capHeld: "#000000" },
    keys: "caps",
  },
  new ELK(),
);
assert.ok(cut.svg === direct.svg, "the drawer's picture");
assert.ok(cut.svg.includes('fill="#000000"'));
assert.ok(cut.svg.includes(">Ctrl<") && cut.svg.includes(">Space<"));
assert.ok(!cut.svg.includes(">⌃<"));
assert.ok(cut.svg.includes("stroke-dasharray"), "the added box is dashed");
assert.deepEqual(
  [...new Set(cut.circles)],
  [0, 1, 8, 15, 16, 22, 23, 24, 38, 39],
);

// macOS in German names the caps with symbols and Leertaste.
const mac = await drawCommand([MODEL]);
assert.ok(mac.svg.includes(">⌃<") && mac.svg.includes(">Leertaste<"));
assert.ok(mac.svg.includes(`fill="${LIGHT.capDown}"`));

// A colours file with a mistake draws with the rest and names it.
writeFileSync(colours, '{ "light": { "capUp": "pink" } }');
const named = await drawCommand([MODEL, "--colors", colours]);
assert.deepEqual(named.problems, [
  'light.capUp: "pink" is no colour (#rgb or #rrggbb)',
]);

// The drawer's own graph is taken as it is, for a proposal no pattern
// writes.
const graphFile = join(dir, "graph.json");
writeFileSync(
  graphFile,
  JSON.stringify({
    states: [{ held: [] }, { held: ["↩"] }],
    trans: [
      { from: 0, on: "press", key: "↩", to: 1, text: "Mikrofon an" },
      { from: 1, on: "release", key: "↩", to: null, text: "Mikrofon aus" },
    ],
  }),
);
const own = await drawCommand([graphFile]);
assert.equal(own.boxes.length, 2);
assert.deepEqual(own.boxes[0].steps, ["Mikrofon an"]);
assert.ok(own.svg.includes(">↩<"));

// The approved colours as a file to start from, which reads back as they are.
const printed = await drawCommand(["--default-colors"]);
assert.deepEqual(JSON.parse(printed.text), { light: LIGHT, dark: DARK });

// What it can't do it says, rather than draw something else.
for (const wrong of [
  [],
  [MODEL, "--system", "beos"],
  [MODEL, "--keys", "both"],
  [MODEL, "--colors"],
  [MODEL, "--nonsense"],
  [join(dir, "missing.json")],
])
  await assert.rejects(drawCommand(wrong), JSON.stringify(wrong));

console.log("workflow-draw: ok");
process.exit(0);
