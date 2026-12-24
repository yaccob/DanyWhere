// What "Find" finds of a circle without a recording: by the name a person
// gave it, itself first, and the name wherever its number stands.
import { expect, setDefaultTimeout, test } from "bun:test";
import type { CircleName } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { drawnName } from "./circleNames";
import { findEntries, narrowed } from "./findEntries";
import { before, drawnIn, named, STATES } from "./testdata/stateWorkflows";

setDefaultTimeout(120_000);

/** The workflows with a state one gets into. */
const WITH_STATE = [1, 2, 3, 4, 5, 6, 7];
const listed = async (n: number, lang: string, names?: CircleName[]) => {
  const { drawn, t, view } = await drawnIn(n, lang, names);
  return { drawn, t, entries: findEntries(drawn, view, "", "linux", t) };
};
/** The ids of what a circle's name leads to: itself, its boxes, and the
 * boxes that lead there. */
const around = (drawn: Drawn, name: string) => {
  const numbers = named(drawn, name).map(({ number }) => number);
  return [
    ...named(drawn, name).map(({ id }) => `circle-${id}`),
    ...drawn.boxes
      .filter(({ from, to }) =>
        [from, to].some((one) => one !== null && numbers.includes(one)),
      )
      .map(({ k }) => `box-${k}`),
  ].sort();
};

test("a state is found by its name, as it is written or begun, itself first, then its boxes, then what leads there", async () => {
  for (const n of WITH_STATE)
    for (const lang of ["en", "de", "ja", "ar", "tr"]) {
      const { drawn, t, entries } = await listed(n, lang);
      const { name } = STATES[n].editing.circle_names[0];
      const circles = named(drawn, name);
      expect(circles.length).toBeGreaterThan(0);
      const own = drawn.boxes.filter(({ from }) =>
        circles.some(({ number }) => number === from),
      );
      for (const typed of [
        name,
        name.toUpperCase(),
        name.slice(0, 5),
        ...circles.map(({ number }) => drawnName(number, drawn, t)),
      ]) {
        const found = narrowed(entries, typed, t);
        const said = [n, lang, typed];
        expect([...said, found[0]?.at.kind, found[0]?.id]).toEqual([
          ...said,
          "circle",
          `circle-${(circles.find((one) => typed === drawnName(one.number, drawn, t)) ?? circles[0]).id}`,
        ]);
        if (/\d/.test(typed)) continue;
        expect([...said, found.map(({ id }) => id).sort()]).toEqual([
          ...said,
          around(drawn, name),
        ]);
        const kinds = found.map(({ at, circle }) =>
          !circles.some(({ number }) => number === circle)
            ? 2
            : at.kind === "circle"
              ? 0
              : 1,
        );
        expect([...said, kinds]).toEqual([...said, [...kinds].sort()]);
        expect(kinds.filter((kind) => kind === 1).length).toBe(own.length);
      }
    }
});

test("the list says a state's name wherever it says its number", async () => {
  for (const lang of ["en", "de", "zh"]) {
    const { drawn, t, entries } = await listed(
      before("a dictation in the branch there is"),
      lang,
    );
    for (const { id, number } of named(drawn, "Letters")) {
      const name = drawnName(number, drawn, t);
      const { title } = entries.find((one) => one.id === `circle-${id}`)!;
      expect(title.toLowerCase()).toStartWith(name.toLowerCase());
      for (const box of drawn.boxes) {
        const place = entries.find((one) => one.id === `box-${box.k}`)!.place!;
        const [from, to] = place.split(" → ");
        expect([box.k, from === name, to === name]).toEqual([
          box.k,
          box.from === number,
          box.to === number,
        ]);
      }
    }
  }
});

test("a number in a name leads there after the circle of that number, the whole name to the state itself", async () => {
  const n = before("a dictation in the branch there is");
  const { circle } = STATES[n].editing.circle_names[0];
  const { drawn, t, entries } = await listed(n, "en", [
    { circle, name: "Mode 1" },
  ]);
  const [state] = named(drawn, "Mode 1");
  expect(state.number).not.toBe(1);
  const one = drawn.states.find(({ number }) => number === 1)!;
  for (const typed of ["1", "circle 1"])
    expect(narrowed(entries, typed, t)[0].id).toBe(`circle-${one.id}`);
  for (const typed of ["mode", "mode 1", "MODE 1", "circle mode 1"])
    expect([typed, narrowed(entries, typed, t)[0]?.id]).toEqual([
      typed,
      `circle-${state.id}`,
    ]);
});

test("a state is no answer to what its boxes do", async () => {
  const n = before("an instruction, back in the state");
  const { drawn, t, entries } = await listed(n, "en");
  const [state] = named(drawn, "Letters");
  const found = narrowed(entries, "start text recording", t);
  expect(found.length).toBeGreaterThan(1);
  expect(found.map(({ id }) => id)).not.toContain(`circle-${state.id}`);
});
