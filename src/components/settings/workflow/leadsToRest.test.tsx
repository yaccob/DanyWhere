// DanyWhere: a state in which only the keys an end left down are still to go up
// is no place to lead a transition to: it is on the way to rest.
import { expect, test } from "bun:test";
import type { EditableExit } from "@/bindings";
import { canBeLedTo } from "./circleFacts";

const exit = (id: string, from: number, on: string, to: number, does = "") =>
  ({
    id,
    from,
    on,
    keys: "f9",
    to,
    steps: does ? [{ do: does }] : [],
  }) as unknown as EditableExit;

const STARTS = exit("x1", 0, "press", 1, "start_recording");
const ENDS = exit("x2", 1, "press", 2, "stop_recording");
const GOES_UP = exit("x3", 2, "release", 0);

test("a state is on the way to rest where only the release of its keys comes between", () => {
  const isPlace = (...exits: EditableExit[]) =>
    canBeLedTo({ exits, circles: [0, 1, 2, 3] }).includes(ENDS.to);
  expect(isPlace(STARTS, ENDS, GOES_UP)).toBe(false);
  // Two keys down, the one after the other.
  const both = exit("x3", 2, "release", 3);
  expect(isPlace(STARTS, ENDS, both, exit("x4", 3, "release", 0))).toBe(false);
  // Not where a person drew something in between, nor where nothing leads on.
  expect(
    isPlace(STARTS, ENDS, exit("x3", 2, "release", 1, "start_recording")),
  ).toBe(true);
  expect(isPlace(STARTS, ENDS, GOES_UP, exit("x4", 2, "press", 1))).toBe(true);
  expect(isPlace(STARTS, ENDS)).toBe(true);
});

test("no exit is led to such a state on purpose, only the one that leads there names it", () => {
  const editing = { exits: [STARTS, ENDS, GOES_UP], circles: [0, 1, 2] };
  expect(canBeLedTo(editing)).toEqual([0, 1]);
  expect(canBeLedTo(editing, ENDS.to)).toEqual([0, 1, 2]);
});
