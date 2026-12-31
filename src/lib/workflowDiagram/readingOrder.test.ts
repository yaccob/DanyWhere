// The states of the factory's workflow are numbered as its picture is read:
// from rest, which is 0, column by column to the right, each from top to
// bottom, on every system and in every language. The core gives them their
// numbers (`src-tauri/crates/danywhere-core/src/workflow/numbers.rs`) from
// `factory-numbers.json`; only the drawer knows where a state stands, so
// where the file is wrong this says what belongs into it. The pictures are
// those of the complete workflow, with the releases before rest. A line leads
// into each of its states, and into each of a template's.
// Run with: bun src/lib/workflowDiagram/readingOrder.test.ts
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { WorkflowDiagram, WorkflowView } from "@/bindings";
import { drawView } from "./drawView";
import { keptViews, systemOf } from "./testdata/pictures";

const read = (path: string) =>
  JSON.parse(readFileSync(join(import.meta.dir, path), "utf8"));

type Picture = WorkflowDiagram | { same_as: string };
const pictures = read("testdata/factoryPictures.json") as Record<
  string,
  Picture
>;
const numbers = read(
  "../../../src-tauri/crates/danywhere-core/src/workflow/factory-numbers.json",
) as Record<string, number[]>;
assert.deepEqual(Object.keys(pictures).sort(), Object.keys(numbers).sort());

const base = new Map(keptViews());
const LOCALES = "../../i18n/locales";
const wrong = new Map<string, string>();
/** The states of `picture` but rest that no line leads into. */
const loose = ({ states, transitions }: WorkflowDiagram) => {
  const ledTo = new Set(transitions.map((way) => way.to));
  return [...states.keys()].filter((at) => at > 0 && !ledTo.has(at));
};
const beside = new Map<string, number[]>();
let drawn = 0;
for (const language of readdirSync(join(import.meta.dir, LOCALES))) {
  await i18next.init({
    lng: language,
    interpolation: { escapeValue: false },
    resources: {
      [language]: {
        translation: read(`${LOCALES}/${language}/translation.json`),
      },
    },
  });
  const t = i18next.getFixedT(language);
  for (const [name, picture] of Object.entries(pictures)) {
    if ("same_as" in picture) {
      const same = numbers[picture.same_as];
      assert.deepEqual(numbers[name], same, `${name} is ${picture.same_as}`);
      continue;
    }
    const os = systemOf(name);
    const view: WorkflowView = {
      ...base.get(`factory-${os}`)!,
      diagram: picture,
    };
    const { states } = await drawView(view, os, t);
    drawn += 1;
    beside.set(name, loose(picture));
    // The states of one column stand under one another.
    const inOrder = [...states].sort((a, b) =>
      Math.abs(a.at.x - b.at.x) > a.at.width / 2
        ? a.at.x - b.at.x
        : a.at.y - b.at.y,
    );
    const order = inOrder.map((state) => state.number);
    if (order.every((number, i) => number === i)) continue;
    const file = [0, ...(numbers[name] ?? [])];
    const wanted = order.map((number) => file[number] ?? number).slice(1);
    const known = wrong.get(name);
    const found = JSON.stringify(wanted);
    if (!known) wrong.set(name, found);
    else assert.equal(found, known, `${name} is read otherwise in ${language}`);
  }
}
const templates = Object.entries(
  read("testdata/templates.json") as Record<string, WorkflowView>,
);
for (const [name, view] of templates) beside.set(name, loose(view.diagram));
assert.equal(beside.size, 3 + 3 * 3);
assert.deepEqual(
  [...beside].filter(([, states]) => states.length > 0),
  [],
  "states without a line into them",
);
assert.deepEqual(Object.fromEntries(wrong), {}, "factory-numbers.json");
assert.ok(drawn >= 28 * 3, `${drawn} drawn`);

console.log(`reading order of the factory's workflow: ok, ${drawn} pictures`);
// ELK's bundled worker keeps the process open.
process.exit(0);
