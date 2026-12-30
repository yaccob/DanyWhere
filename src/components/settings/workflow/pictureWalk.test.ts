// Walking the workflow's diagram with the keyboard (`pictureWalk.ts`): what
// each arrow does, that every box of a large workflow is near, where one
// stands after a change, and the sentence that says so
// (`pictureSentence.ts`).
// Run with: bun src/components/settings/workflow/pictureWalk.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { createInstance } from "i18next";
import type { WorkflowView } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import { phasesOf, type T } from "@/lib/workflowDiagram/fromView";
import { circleBelow } from "@/test/circleBelow";
import de from "@/i18n/locales/de/translation.json";
import en from "@/i18n/locales/en/translation.json";
import {
  boxOf,
  changedBoxes,
  circleOf,
  followPicture,
  type Chosen,
} from "./followPicture";
import { standSentence } from "./pictureSentence";
import {
  atRest,
  boxesFrom,
  circleNumbered,
  standThere,
  walk,
  walkCircles,
  type Stand,
  type Step,
} from "./pictureWalk";

const VIEWS = JSON.parse(
  readFileSync(join(import.meta.dir, "testdata/views.json"), "utf8"),
) as Record<string, WorkflowView>;
/** The workflows made by hand in the tests, on macOS. */
const BY_HAND = Object.entries(
  (
    JSON.parse(
      readFileSync(join(import.meta.dir, "testdata/byHand.json"), "utf8"),
    ) as { states: Record<string, { view: WorkflowView }> }
  ).states,
).map(([key, { view }]) => [`by hand ${key}`, view] as const);
/** Two recordings, one begun by Space and one by F12, which F12 ends alike;
 * Space ends the first one too. Without that box both are the same circle. */
const ALIKE = (() => {
  const { view } = JSON.parse(
    readFileSync(join(import.meta.dir, "testdata/offState.json"), "utf8"),
  ) as { view: WorkflowView };
  const { transitions } = view.diagram;
  const by = (keys: string) =>
    transitions.find(
      (one) =>
        one.on === "press" &&
        one.keys === keys &&
        one.steps.some(({ action }) => action === "insert"),
    )!;
  transitions.push({ ...by("f12"), from: by("space").from, exit: "alike" });
  return view;
})();
/** The same two, one of them an instruction's, which F9 alone leads on from,
 * without ending either: they are two circles all the same. */
const RUNS_APART = (() => {
  const view = structuredClone(ALIKE);
  const { states, transitions } = view.diagram;
  view.diagram.transitions = transitions.filter(({ exit }) => exit !== "alike");
  const does = (one: (typeof transitions)[number], action: string) =>
    one.steps.some((step) => step.action === action);
  const F9 = { keys: "f9", main_key: "f9" };
  for (const one of view.diagram.transitions)
    if (does(one, "insert")) {
      Object.assign(one, F9, { steps: [] });
      Object.assign(states[one.to!], { held: ["f9"], main_keys: ["f9"] });
      for (const up of transitions)
        if (up.from === one.to) Object.assign(up, F9);
    } else if (one.keys === "f12" && does(one, "start_recording"))
      one.steps[0].action = "start_instruction";
  return view;
})();
const words = async (lng: string, translation: object) => {
  const i18n = createInstance();
  await i18n.init({
    lng,
    resources: { [lng]: { translation } },
    interpolation: { escapeValue: false },
  });
  return i18n.t as unknown as T;
};
const german = await words("de", de);
const english = await words("en", en);
const drawnOf = (view: WorkflowView, os: OSType = "macos") =>
  drawView(view, os, english, undefined, true);

const factory = await drawnOf(VIEWS["factory-macos"]);
const name = (drawn: Drawn, at: Chosen) => {
  if (at.kind === "circle")
    return `circle ${drawn.states.find((s) => s.id === at.id)!.number}`;
  const box = drawn.boxes.find((b) => b.k === at.k)!;
  return `${box.from}: ${box.event}`;
};
const go = (
  drawn: Drawn,
  steps: Step[],
  from: Stand = atRest(drawn)!,
  by = walk,
) => steps.reduce((stand, step) => by(drawn, stand, step), from);
const where = (steps: Step[]) => name(factory, go(factory, steps).at);

// Along the lines and back the way one came.
assert.equal(where([]), "circle 0");
assert.equal(where(["right"]), "0: press ⌃ Space");
assert.equal(where(["right", "right"]), "circle 1");
assert.equal(where(["right", "right", "left"]), "0: press ⌃ Space");
assert.equal(where(["right", "right", "left", "left"]), "circle 0");
// Nothing leads on from the ends: one stays, on the very same stand.
for (const step of ["left", "up"] as const)
  assert.equal(walk(factory, atRest(factory)!, step).at.kind, "circle");
const rest = atRest(factory)!;
assert.equal(walk(factory, rest, "left"), rest);
assert.equal(walk(factory, rest, "up"), rest);

// Up and down: the circle's boxes from the top of the picture down, and
// from circle to circle as they lie, whatever their numbers.
{
  const all = boxesFrom(factory, 1);
  assert.equal(all.length, 3);
  assert.ok(all.every((b, i) => !i || b.at.y > all[i - 1].at.y));
  const at = (steps: Step[]) => go(factory, ["right", "right", ...steps]).at;
  assert.deepEqual(at(["right"]), { kind: "box", k: all[0].k });
  assert.deepEqual(at(["right", "down", "down", "down"]), {
    kind: "box",
    k: all[2].k,
  });
  assert.deepEqual(at(["right", "down", "up", "up"]), {
    kind: "box",
    k: all[0].k,
  });
  const places = factory.states.map(({ number, at }) => ({
    number,
    x: at.x + at.width / 2,
    y: at.y + at.height / 2,
  }));
  const under = circleBelow(places, 1);
  assert.equal(name(factory, at(["down"])), `circle ${under}`);
  assert.equal(
    name(factory, at(["down", "down"])),
    `circle ${circleBelow(places, under)}`,
  );
  assert.equal(name(factory, at(["down", "up"])), "circle 1");
}
// A way back to rest ends there, and ← takes it back.
{
  const back = factory.boxes.find((b) => b.to === null)!;
  const on: Stand = { at: { kind: "box", k: back.k }, came: [] };
  const there = walk(factory, on, "right");
  assert.equal(name(factory, there.at), "circle 0");
  assert.deepEqual(walk(factory, there, "left").at, on.at);
  assert.equal(name(factory, walk(factory, there, "rest").at), "circle 0");
}
// Come to a circle otherwise, ← goes on to a box that leads there.
for (const state of factory.states.slice(1)) {
  const stand = walk(
    factory,
    { at: { kind: "circle", id: state.id }, came: [] },
    "left",
  );
  const box = factory.boxes.find(
    (b) => stand.at.kind === "box" && b.k === stand.at.k,
  );
  assert.equal(box?.to, state.number);
}

/** How many presses each part is away from rest, over all of them. */
const presses = (drawn: Drawn, by = walk) => {
  const far = new Map([[JSON.stringify(atRest(drawn)!.at), 0]]);
  let edge = [atRest(drawn)!];
  for (let n = 1; edge.length; n++) {
    const next: Stand[] = [];
    for (const stand of edge)
      for (const step of ["right", "left", "up", "down"] as const) {
        const there = by(drawn, stand, step);
        const key = JSON.stringify(there.at);
        if (far.has(key)) continue;
        far.set(key, n);
        next.push(there);
      }
    edge = next;
  }
  return far;
};

// Every box and circle is reached, in a large workflow too, in few presses.
const large = await drawnOf(VIEWS["users-keys"]);
assert.equal(
  large.boxes.length,
  VIEWS["users-keys"].diagram.transitions.length,
);
for (const [drawn, most] of [
  [factory, 9],
  [large, 19],
] as const) {
  const far = presses(drawn);
  assert.equal(far.size, drawn.boxes.length + drawn.states.length);
  assert.ok(Math.max(...far.values()) <= most, `${Math.max(...far.values())}`);
  // While a target is chosen only circles are, and each of them.
  const circles = presses(drawn, walkCircles);
  assert.equal(circles.size, drawn.states.length);
  assert.ok([...circles.keys()].every((key) => key.includes('"circle"')));
}
// Right and left go to that side.
for (const state of large.states)
  for (const [step, side] of [
    ["right", 1],
    ["left", -1],
  ] as const) {
    const from: Stand = { at: { kind: "circle", id: state.id }, came: [] };
    const to = walkCircles(large, from, step);
    if (to === from) continue;
    const there = large.states.find(
      (s) => to.at.kind === "circle" && s.id === to.at.id,
    )!;
    assert.ok((there.at.x - state.at.x) * side > 0);
  }

// ---- after a change ---------------------------------------------------------

const without = (view: WorkflowView, exits: string[]): WorkflowView => ({
  ...view,
  diagram: {
    ...view.diagram,
    transitions: view.diagram.transitions.filter(
      (t) => !t.exit || !exits.includes(t.exit),
    ),
  },
});
const boxNamed = (drawn: Drawn, from: number, event: string) =>
  drawn.boxes.find((b) => b.from === from && b.event === event)!;
{
  const gone = boxNamed(factory, 1, "press ⇥");
  const after = await drawnOf(without(VIEWS["factory-macos"], gone.exits));
  const followed = followPicture(factory, after);
  const redrawn = { before: factory, after, followed };
  const at = (k: number, came: number[] = []): Stand => ({
    at: { kind: "box", k },
    came,
  });
  // The box is gone: at the circle it left.
  const left = standThere(at(gone.k), redrawn)!;
  assert.deepEqual(left, {
    at: { kind: "circle", id: circleNumbered(after, 1)!.id },
    came: [],
  });
  // Another one: at that one still, and the way back too.
  const tap = boxNamed(factory, 1, "release ⌃ Space");
  const start = boxNamed(factory, 0, "press ⌃ Space");
  const stays = standThere(at(tap.k, [start.k]), redrawn)!;
  assert.equal(name(after, stays.at), "1: release ⌃ Space");
  assert.deepEqual(stays.came, [boxNamed(after, 0, "press ⌃ Space").k]);

  // Taken back, one stands at the box that is back, wherever one was.
  const again = followPicture(after, factory);
  const undone = changedBoxes(after, factory, again);
  const back = { before: after, after: factory, followed: again, undone };
  assert.deepEqual(standThere(atRest(after)!, back)!.at, at(gone.k).at);
  assert.deepEqual(standThere(stays, back)!.at, at(gone.k).at);
  // An exit added and taken back: at its circle, though one went elsewhere.
  const added = standThere(atRest(factory)!, {
    ...redrawn,
    undone: new Set(),
  })!;
  assert.equal(name(after, added.at), "circle 1");
  // Drawn anew without a change taken back, one stays.
  const plain = standThere(atRest(factory)!, redrawn)!;
  assert.equal(name(after, plain.at), "circle 0");
  // Its circle gone as well: at rest.
  const empty = await drawnOf(VIEWS["one-start-key"]);
  const away = standThere(at(factory.boxes.find((b) => b.from === 7)!.k), {
    before: factory,
    after: empty,
    followed: { boxes: new Map(), circles: new Map(), merged: new Map() },
  })!;
  assert.equal(name(empty, away.at), "circle 0");
}

// ---- the sentence -----------------------------------------------------------

const says = (
  view: string,
  drawn: Drawn,
  at: Chosen,
  os: OSType = "macos",
  t = german,
) => standSentence(drawn, VIEWS[view], at, os, t);
// A box taken away leaves one at the circle it left, whatever that is called
// now: where the keys lead that led there, also where another circle does the
// same from now on and both are drawn as one. Each box is taken away once, so
// the largest workflows are left out.
{
  let merged = 0;
  for (const [name, view, os] of [
    ["factory-macos", VIEWS["factory-macos"], "macos"],
    ["factory-windows", VIEWS["factory-windows"], "windows"],
    ["two recordings alike", ALIKE, "macos"],
    ...BY_HAND.filter(
      ([, { diagram }]) => diagram.transitions.length <= 45,
    ).map(([key, one]) => [key, one, "macos"] as const),
  ] as const) {
    const before = await drawnOf(view, os);
    for (const gone of before.boxes.filter((one) => one.exits.length)) {
      const after = await drawnOf(
        {
          ...view,
          diagram: {
            ...view.diagram,
            transitions: view.diagram.transitions.filter(
              (one) => !gone.exits.includes(one.exit ?? ""),
            ),
          },
        },
        os,
      );
      // From rest, and from each state no box leads to, which is there too.
      const pairs: [number, number][] = [[0, 0]];
      for (const { number } of before.states)
        if (number !== 0 && !before.boxes.some(({ to }) => to === number))
          pairs.push([number, number]);
      for (const [there, now] of pairs)
        for (const one of before.boxes.filter((b) => b.from === there)) {
          const same = after.boxes.find(
            (b) => b.from === now && b.on === one.on && b.key === one.key,
          );
          const to = [one.to ?? 0, same?.to ?? 0] as [number, number];
          if (same && !pairs.some(([a, b]) => a === to[0] && b === to[1]))
            pairs.push(to);
        }
      const led = pairs.filter(([a]) => a === gone.from).map(([, b]) => b);
      // A circle no way from rest leads to is the one with its number.
      const may = led.length ? led : [gone.from];
      const followed = followPicture(before, after);
      const from = before.states.find((s) => s.number === gone.from)!;
      if (!followed.circles.has(from.id)) merged += 1;
      const stand = standThere(
        { at: { kind: "box", k: gone.k }, came: [] },
        { before, after, followed },
      )!;
      // Or at the box, where the same key still does something there.
      const still = boxOf(after, stand.at);
      const is =
        still && still.on === gone.on && still.key === gone.key
          ? still.from
          : circleOf(after, stand.at)?.number;
      assert.ok(
        is !== undefined && may.includes(is),
        `${name}, ${gone.from}: ${gone.event} gone, one stands on ${is}, not on ${may}`,
      );
    }
  }
  // Two states of the file stay two in the picture, also where they do the same.
  assert.equal(merged, 0, "a circle was drawn as one with another one");
}

// A circle's sentence says what records in it, in every workflow of the tests,
// and no circle shows two states, also where they lead on alike.
{
  const wrong: string[] = [];
  let both = 0;
  for (const view of [
    ...["factory-macos", "factory-windows"].map((name) => VIEWS[name]),
    ...BY_HAND.map(([, view]) => view),
    RUNS_APART,
  ]) {
    const drawn = await drawnOf(view);
    const each = phasesOf(view);
    for (const { id, circles } of drawn.states) {
      const runs = new Set(
        view.diagram.states.flatMap((state, i) =>
          circles.includes(state.circle) ? [each[i]] : [],
        ),
      );
      if (runs.size > 1) both += 1;
      const said = standSentence(
        drawn,
        view,
        { kind: "circle", id },
        "macos",
        english,
      );
      for (const [phase, words] of [
        ["ahead", "text recording runs ahead"],
        ["text", "text recording runs,"],
        ["instruction", "instruction recording runs,"],
      ] as const)
        if (said.includes(words) !== (runs.size === 1 && runs.has(phase)))
          wrong.push(`${[...runs]}: ${said}`);
    }
  }
  assert.deepEqual(wrong, []);
  assert.equal(both, 0, "a circle shows two in which something else records");
}

const inGerman = await drawView(
  VIEWS["factory-macos"],
  "macos",
  german,
  undefined,
  true,
);
{
  const circle = (n: number): Chosen => ({
    kind: "circle",
    id: circleNumbered(inGerman, n)!.id,
  });
  const all = (of: Chosen[]) =>
    of.map((at) => says("factory-macos", inGerman, at));
  assert.deepEqual(all([circle(0), circle(1), circle(3)]), [
    "Ruhe (0), 1 Übergang.",
    "Zustand 1: Textaufnahme läuft, gehalten: Control+Leertaste, 3 Übergänge.",
    "Zustand 3: Textaufnahme läuft, 2 Übergänge.",
  ]);
  const box = (from: number, event: string): Chosen => ({
    kind: "box",
    k: boxNamed(inGerman, from, event).k,
  });
  assert.deepEqual(
    all([
      box(1, "⌃ Leertaste festhalten"),
      box(3, "⌃ Leertaste drücken"),
      box(1, "⇥ drücken"),
    ]).map((text) => text.replace(/\d (von \d)/, "n $1")),
    [
      "Control+Leertaste festhalten: nichts. Führt zu Zustand 2. Übergang n von 3 aus Zustand 1.",
      `Control+Leertaste drücken: Textaufnahme abschließen, nachbearbeiten (mit früheren Diktaten), einfügen, Leerzeichen. Führt zurück in die Ruhe (solange die Taste unten ist: Zustand ${boxNamed(inGerman, 3, "⌃ Leertaste drücken").to}). Übergang n von 2 aus Zustand 3.`,
      "Tab drücken: Textaufnahme abschließen, Anweisungsaufnahme starten. Führt zu Zustand 4. Übergang n von 3 aus Zustand 1.",
    ],
  );
}
// Nothing of what the list says of a box is missing, on any system; the
// boxes of a circle count through, as ↑ and ↓ go. The key of the box itself is
// said in words where it is pressed again, too.
{
  const view = structuredClone(VIEWS["users-keys"]);
  for (const { steps } of view.diagram.transitions)
    for (const step of steps)
      if (step.action === "send_key") step.key = "pressed";
  const drawn = await drawnOf(view, "macos");
  const said = drawn.boxes
    .map((box) =>
      standSentence(drawn, view, { kind: "box", k: box.k }, "macos", english),
    )
    .filter((text) => text.includes("the pressed key (here "));
  assert.ok(said.length > 0);
  for (const text of said) assert.doesNotMatch(text, /[⌃⌥⌘⇧⇥↩⌫]/u);
}
for (const [view, os] of [
  ["factory-macos", "macos"],
  ["factory-windows", "windows"],
  ["factory-linux", "linux"],
  ["windows-unregistered-f8", "windows"],
  ["users-keys", "macos"],
] as const) {
  const drawn = await drawnOf(VIEWS[view], os);
  for (const box of drawn.boxes) {
    const text = says(view, drawn, { kind: "box", k: box.k }, os, english);
    // No symbol is left that a screen reader may have no name for.
    assert.doesNotMatch(text, /[⌃⌥⌘⇧⇥↩⌫]/u);
    const list = boxesFrom(drawn, box.from);
    const circle = box.from === 0 ? "rest (0)" : `state ${box.from}`;
    assert.ok(
      text.endsWith(
        `Transition ${list.indexOf(box) + 1} of ${list.length} from ${circle}.`,
      ),
      text,
    );
    // Where all there is to do there is to let go of the key, it is where
    // that leads, and the state in between as the one while the key is down.
    const next = box.to === null ? [] : boxesFrom(drawn, box.to);
    const passes =
      box.on !== "release" &&
      next.length === 1 &&
      next[0].on === "release" &&
      next[0].key === box.key;
    const end = passes ? next[0].to : box.to;
    const leads = end === null ? "Leads back to rest" : `Leads to state ${end}`;
    const between = passes ? ` (while the key is down: state ${box.to})` : "";
    assert.ok(text.includes(` ${leads}${between}. Transition `), text);
    assert.equal(text.includes("(doesn't work here)"), box.muted);
    if (os === "macos") continue;
    assert.ok(text.toLowerCase().startsWith(box.event.toLowerCase()), text);
    for (const step of box.steps) assert.ok(text.includes(step), text);
  }
}

console.log("walking the diagram with the keyboard: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
