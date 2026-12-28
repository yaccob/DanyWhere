// The name a person gave a circle in the picture (`Drawn.states`, `name`):
// below the one state that is called so, the circle with no key down, broken into lines, clear of every box and line; without
// one the picture is the one it was, byte for byte; and what runs in a
// circle a recording's end leads to: nothing. The views are the program's
// own (`states.json`, a state added, named and used).
// Run with: bun src/lib/workflowDiagram/names.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import {
  NOTHING_YET,
  viewOf,
} from "@/components/settings/workflow/testdata/pretendCore";
import { nameLines } from "./draw";
import { drawView } from "./drawView";
import { phasesOf } from "./fromView";

const read = (path: string) =>
  JSON.parse(readFileSync(join(import.meta.dir, path), "utf8"));
await i18next.init({
  lng: "en",
  interpolation: { escapeValue: false },
  resources: {
    en: { translation: read("../../i18n/locales/en/translation.json") },
  },
});
const t = i18next.getFixedT("en");

assert.deepEqual(nameLines("English"), ["English"]);
assert.deepEqual(nameLines("  "), []);
assert.deepEqual(nameLines("Notes for the meeting on Monday"), [
  "Notes for the",
  "meeting on Monday",
]);
assert.deepEqual(nameLines("Donaudampfschifffahrtsgesellschaft"), [
  "Donaudampfschifffa",
  "hrtsgesellschaft",
]);

// The picture of nothing but rest is as wide as the words above it.
const nothing = { ...viewOf(NOTHING_YET), cancel_keys: "escape" };
for (const lng of ["en", "de"]) {
  i18next.addResourceBundle(
    lng,
    "translation",
    read(`../../i18n/locales/${lng}/translation.json`),
  );
  const { svg, width } = await drawView(
    nothing,
    "macos",
    i18next.getFixedT(lng),
  );
  const [title, corner] = [
    ...svg.matchAll(/<text x="([\d.]+)" y="32(?:\.0)?"[^>]*>([^<]*)</g),
  ].map(([, x, words]) => ({ x: Number(x), words }));
  assert.ok(corner.words.length > 0);
  // Bold type of 18 pixels is wider than 9 for a letter, one of 12 than 5.
  assert.ok(
    title.x + title.words.length * 9 < corner.x - corner.words.length * 5,
  );
  assert.ok(corner.x <= width);
}

const states = read(
  "../../components/settings/workflow/testdata/states.json",
) as { view: WorkflowView; editing: WorkflowEditing }[];
for (const { view, editing } of states.slice(1)) {
  const draw = (names?: { circle: number; name: string }[]) =>
    drawView(view, "linux", t, undefined, true, undefined, names);
  const plain = await draw();
  assert.equal((await draw([])).svg, plain.svg);
  assert.ok(plain.states.every((state) => !("name" in state)));
  if (!editing.circle_names.length) continue;

  const [{ circle }] = editing.circle_names;
  const name = "Notes for the meeting & more";
  const named = await draw([{ circle, name }]);
  assert.deepEqual(named.problems, []);
  assert.equal(named.states.length, plain.states.length);
  const at = named.states.filter((state) => state.circles.includes(circle));
  const called = named.states.filter((state) => state.name !== undefined);
  assert.equal(called.length, 1);
  assert.deepEqual([called[0].name, called[0].held], [name, []]);
  assert.ok(at.includes(called[0]));
  assert.ok(named.svg.includes("meeting &amp; more</text>"));
  // The room of two lines below each stays free of boxes, circles and lines.
  for (const { at: ring } of called) {
    const room = {
      left: ring.x + ring.width / 2 - 45,
      right: ring.x + ring.width / 2 + 45,
      top: ring.y + ring.height + 2,
      bottom: ring.y + ring.height + 34,
    };
    const meets = (x: number, y: number, width: number, height: number) =>
      x < room.right &&
      x + width > room.left &&
      y < room.bottom &&
      y + height > room.top;
    for (const { at: other } of [...named.boxes, ...named.states])
      assert.ok(!meets(other.x, other.y, other.width, other.height));
    for (const { points } of named.lines)
      points.slice(1).forEach(([x, y], i) => {
        const [x0, y0] = points[i];
        assert.ok(
          !meets(
            Math.min(x, x0),
            Math.min(y, y0),
            Math.abs(x - x0),
            Math.abs(y - y0),
          ),
          "a line runs through the name",
        );
      });
  }
}

// A recording that ends in a state: nothing runs there any more.
const led = structuredClone(states[0].view);
const end = led.diagram.transitions.find(
  (way) =>
    way.to === null &&
    way.steps.some(({ action }) => action === "stop_recording"),
)!;
led.diagram.states.push({ ...led.diagram.states[0], circle: 90 });
end.to = led.diagram.states.length - 1;
assert.equal(phasesOf(led)[end.to], "rest");

console.log("workflow drawer, names of circles: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
