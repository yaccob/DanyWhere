// DanyWhere: an end whose key goes up before rest is still an end that leads
// to rest: a new command is proposed to do as it, and what is added beside it
// goes where it always went.
import { expect, test } from "bun:test";
import type { EditableExit } from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { goesOnFrom } from "./AddFromBox";
import { canBeLedTo, leadsTo } from "./circleFacts";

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

test("an end leads to rest where only the release of its key comes between", () => {
  const to = (...exits: EditableExit[]) => leadsTo({ exits }, ENDS);
  expect(to(STARTS, ENDS, GOES_UP)).toBe(0);
  // Two keys down, the one after the other.
  const both = exit("x3", 2, "release", 3);
  expect(to(STARTS, ENDS, both, exit("x4", 3, "release", 0))).toBe(0);
  // Not where a person drew something in between, nor where nothing leads on.
  expect(to(STARTS, ENDS, exit("x3", 2, "release", 1, "start_recording"))).toBe(
    2,
  );
  expect(to(STARTS, ENDS, GOES_UP, exit("x4", 2, "press", 1))).toBe(2);
  expect(to(STARTS, ENDS)).toBe(2);
  expect(leadsTo({ exits: [STARTS, ENDS] }, STARTS)).toBe(1);
});

test("no exit is led to such a state on purpose, only the one that leads there names it", () => {
  const editing = { exits: [STARTS, ENDS, GOES_UP], circles: [0, 1, 2] };
  expect(canBeLedTo(editing)).toEqual([0, 1]);
  expect(canBeLedTo(editing, ENDS.to)).toEqual([0, 1, 2]);
});

test("beside such an end one goes on from the state it leaves", () => {
  const boxes = [STARTS, ENDS, GOES_UP].map((one, k) => ({
    k,
    from: one.from,
    to: one.to || null,
    on: one.on,
    key: one.keys,
    exits: [one.id],
    actions: one.steps,
  })) as unknown as DrawnBox[];
  const states = [0, 1, 2].map((number) => ({ id: number, number }));
  const drawn = { states, boxes } as unknown as Drawn;
  const from = boxes.map((box) => goesOnFrom(drawn, box)?.number);
  // From the start one goes on, from the end one doesn't, whichever half of the
  // tap one stands at: nobody goes on in the state its key is down in.
  expect(from).toEqual([1, 1, 1]);
});
