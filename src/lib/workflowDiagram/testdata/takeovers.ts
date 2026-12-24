/**
 * Three keys to hold, each of which takes over from the others, with some of
 * them taken away at rest: the others' circles still lead to their circles
 * then, and the ways between those run in a circle.
 */
import type { DrawInput, DrawTransition, Graph, Moves } from "../draw";
import widths from "../widths.json";
import { DRAWING_KEYS, DRAWING_WORDS } from "./drawingModel";

export const HOLD = ["⌃ A", "⌥ B", "⇧ C"];
/** Rest, a circle for each key that is down, and the recording. */
const RECORDING = HOLD.length + 1;

const way = (
  from: number,
  on: Moves,
  key: string,
  to: number | null,
  text: string,
): DrawTransition => ({
  from,
  on,
  key,
  other: false,
  to,
  sig: text,
  text,
  muted: false,
});

/** The workflow with only the keys `atRest` of `HOLD` starting at rest. */
const graphWith = (atRest: number[]): Graph => ({
  states: [
    { held: [], circle: 0 },
    ...HOLD.map((key, i) => ({ held: [key], circle: i + 1 })),
    { held: [], circle: RECORDING },
  ],
  trans: [
    ...atRest.map((i) => way(0, "press", HOLD[i], i + 1, "Aufnahme beginnt")),
    ...HOLD.flatMap((key, i) => [
      way(i + 1, "time", key, RECORDING, "Aufnahme läuft"),
      way(i + 1, "release", key, null, "Aufnahme verwerfen"),
      ...HOLD.flatMap((other, j) =>
        j === i ? [] : [way(i + 1, "press", other, j + 1, "neue Aufnahme")],
      ),
    ]),
    way(RECORDING, "press", "↩", null, "Text einfügen"),
  ],
});

/** The picture with only the keys `atRest` of `HOLD` starting at rest. */
export const takeoverInput = (atRest: number[]): DrawInput => ({
  graph: graphWith(atRest),
  names: DRAWING_KEYS,
  words: DRAWING_WORDS,
  widths,
  startOrder: HOLD,
});

/** Every choice of the keys at rest, by its name. */
export function takeovers(): [string, DrawInput][] {
  const all: [string, DrawInput][] = [];
  for (let chosen = 1; chosen < 1 << HOLD.length; chosen++) {
    const atRest = HOLD.map((_, i) => i).filter((i) => chosen & (1 << i));
    const named = atRest.map((i) => HOLD[i]).join(", ");
    all.push([`takeovers from ${named}`, takeoverInput(atRest)]);
  }
  return all;
}
