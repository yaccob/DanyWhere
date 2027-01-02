// The picture the page "Workflow" shows stays the one the user approved in
// the installed app (user, 2026-12-23: "ich will natürlich, dass die Grafik,
// also das Bild so ausschaut wie jetzt … keine Regression"): for the
// factory's keys, the user's keys and every view the program gives of the
// kept settings files, in English and German, light and dark, the SVG is
// byte for byte the one kept. The user's approval was of commit 1523511f8;
// since then only the needless steps of its lines have gone, as the user
// asked for the same evening (`straighten.ts`): with the lines as ELK
// routes them (`asLaidOut`) each picture was still that commit's. On
// 2026-12-27 the views' pictures changed on the user's word: one action per
// bullet with what it is done with below it, nothing said where nothing is
// done, the states' own numbers, more room between two circles. On
// 2027-01-01 the lines moved on the user's word: one alone at a side of a
// circle meets it in the middle; a day later too: a circle's ends are symmetric.
// That day every press that does nothing and stays came into them too, on the
// user's word.
// `testdata/unchanged.json` holds each picture's SHA-256 and size; only a
// change of the drawing on purpose writes it anew:
//   bun src/lib/workflowDiagram/unchanged.test.ts --write
// Run with: bun src/lib/workflowDiagram/unchanged.test.ts
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import i18next from "i18next";
import type { WorkflowView } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import { DARK, draw, LIGHT, type Palette } from "./draw";
import { drawView } from "./drawView";
import widths from "./widths.json";
import {
  DRAWING_KEYS,
  DRAWING_START,
  DRAWING_WORDS,
  drawingGraph,
  type DrawingModel,
} from "./testdata/drawingModel";

const here = import.meta.dir;
const read = (path: string) =>
  JSON.parse(readFileSync(join(here, path), "utf8"));

const locale = (language: string) => ({
  translation: read(`../../i18n/locales/${language}/translation.json`),
});
await i18next.init({
  lng: "en",
  fallbackLng: "en",
  interpolation: { escapeValue: false },
  resources: { en: locale("en"), de: locale("de") },
});

type Kept = WorkflowView | { same_as: string };
const views = read(
  "../../components/settings/workflow/testdata/views.json",
) as Record<string, Kept>;

const print = (svg: string) =>
  `${createHash("sha256").update(svg).digest("hex")} ${svg.length}`;

/** A picture without its colours and dashes: where everything lies. */
const places = (svg: string) =>
  svg
    .replace(/ (fill|stroke|stroke-dasharray)="[^"]*"/g, "")
    .replace(/<marker id="g".*?<\/marker>/g, "")
    .replace(/url\(#g\)/g, "url(#a)");
let greyed = 0;

/** The system a view is drawn for: the one its name says, else macOS. */
const systemOf = (name: string): OSType =>
  (["linux", "windows"] as const).find((os) => name.includes(os)) ?? "macos";

const pictures: Record<string, string> = {};
const LOOKS: [string, Palette][] = [
  ["light", LIGHT],
  ["dark", DARK],
];

// What the page inserts: a view drawn with its marks (`ids`).
for (const [name, view] of Object.entries(views)) {
  // The same view under another name is the same picture.
  if ("same_as" in view) {
    assert.ok(view.same_as in views, `${name} names a view`);
    continue;
  }
  for (const language of ["en", "de"]) {
    const t = i18next.getFixedT(language);
    for (const [look, palette] of LOOKS) {
      // As if a key led everywhere; grey changes colours only.
      const led = { ...view, unreached_states: [], unreached_transitions: [] };
      const drawn = await drawView(led, systemOf(name), t, palette, true);
      pictures[`${name} ${language} ${look}`] = print(drawn.svg);
      if (view.unreached_transitions.length === 0) continue;
      const grey = await drawView(view, systemOf(name), t, palette, true);
      assert.ok(places(grey.svg) === places(drawn.svg), `${name}: the places`);
      greyed++;
    }
  }
}

// Many start keys beside the factory's: the pictures as they were when one of
// 25 took ten seconds to lay out.
const many = read("testdata/manyKeys.json") as Record<string, WorkflowView>;
for (const [added, view] of Object.entries(many)) {
  const t = i18next.getFixedT("de");
  const drawn = await drawView(view, "macos", t, LIGHT, true);
  pictures[`${added} start keys added de light`] = print(drawn.svg);
}

// The user's keys as the approved drawing's own model says them.
const model = read("testdata/users-keys-model.json") as DrawingModel;
for (const [look, palette] of LOOKS) {
  const drawn = await draw(
    {
      graph: drawingGraph(model),
      names: DRAWING_KEYS,
      words: DRAWING_WORDS,
      widths,
      startOrder: DRAWING_START,
      palette,
    },
    new ELK(),
  );
  pictures[`users-keys-model.json ${look}`] = print(drawn.svg);
}

const FILE = "testdata/unchanged.json";
if (process.argv.includes("--write")) {
  writeFileSync(join(here, FILE), `${JSON.stringify(pictures, null, 2)}\n`);
  console.log(`${FILE}: ${Object.keys(pictures).length} pictures`);
  process.exit(0);
}
const kept = read(FILE) as Record<string, string>;
assert.ok(Object.keys(kept).length > 20);
assert.deepEqual(Object.keys(pictures), Object.keys(kept));
for (const [name, shown] of Object.entries(kept))
  assert.equal(pictures[name], shown, `the picture "${name}" is another one`);

assert.ok(greyed > 0, "a view with something no key leads to");

console.log(`unchanged pictures: ${Object.keys(kept).length} ok`);
// ELK's bundled worker keeps the process open.
process.exit(0);
