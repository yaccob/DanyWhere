// DanyWhere: what the stand-in of the program in tests (`pretendCore.ts`) takes
// of a change: the actions of the one exit it names, a state nothing leads out
// of, and another key for a box, as the program has it (`key_of_box.rs`).
import { expect, test } from "bun:test";
import type { EditableExit } from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import { stepsOf } from "../stepsOfExit";
import type { WorkflowEdit } from "../workflowEdits";
import { FACTORY, withArea } from "./factoryWorkflows";
import { isWaiting, pressesBefore } from "./otherWays";
import {
  editedBy,
  editingOf,
  foreseenBy,
  nameOf,
  NOTHING_YET,
  stepTo,
  type Place,
  type Pretended,
} from "./pretendCore";

const does = (steps: string) =>
  steps
    .split(" ")
    .filter(Boolean)
    .map((step) => ({ do: step }));
const add = (
  from: number,
  on: string,
  keys: string,
  to: number,
  steps = "",
  like: string | null = null,
): WorkflowEdit => ({
  op: "add_exit",
  from: { circle: from },
  on,
  keys,
  to: { circle: to },
  steps: does(steps),
  like,
});
const after = (workflow: Pretended, ...edits: WorkflowEdit[]): Pretended => {
  const made = editedBy(workflow, { op: "several", edits });
  if (typeof made === "string") throw new Error(made);
  return made;
};

const ENDS = "stop_recording recognize history insert";
/** Holding ⌥ Space records, and so does F9; ⌥ Space is let go of at an end that
 * F9 shares. */
const SHARED = after(
  NOTHING_YET,
  add(0, "press", "alt+space", 1, "start_recording"),
  add(1, "release", "alt+space", 0, ENDS),
  add(0, "press", "f9", 2, "start_recording"),
  add(2, "release", "f9", 0, ENDS, "w2"),
);

test("the actions of one exit change alone, whichever of an end it is", () => {
  const [, first, , second] = SHARED.exits;
  expect(first.end).toBe(second.end);
  for (const [changed, other] of [
    [first, second],
    [second, first],
  ]) {
    const next = after(SHARED, {
      op: "set_steps_of_end",
      exit: changed.id,
      steps: does(`${ENDS} send_key`),
    });
    const now = (id: string) => next.exits.find((exit) => exit.id === id)!;
    expect(stepsOf(now(changed.id)).length).toBe(5);
    // From then on it is an end of its own.
    expect(now(changed.id).end).not.toBe(other.end);
    expect(next.exits.filter(({ id }) => id !== changed.id)).toEqual(
      SHARED.exits.filter(({ id }) => id !== changed.id),
    );
  }
});

test("a key may lead to a state nothing leads out of", () => {
  const toNothing: WorkflowEdit[] = [
    { ...add(0, "press", "f8", 0), to: { new: 0 } } as WorkflowEdit,
    // Where no key is down either.
    {
      op: "several",
      edits: [
        { op: "set_steps_of_end", exit: "w2", steps: [] },
        { op: "set_target", exit: "w2", to: { new: 0 } },
      ],
    },
  ];
  for (const edit of toNothing) {
    const next = after(SHARED, edit);
    const circles = editingOf(next).circles;
    expect(circles).toContain(3);
    expect(next.exits.some(({ from }) => from === 3)).toBe(false);
  }
  const foreseen = foreseenBy(SHARED, toNothing[1]);
  expect(foreseen.status === "ok" && foreseen.data.without_end).toEqual([
    { circle: 1, number: null },
    { circle: 3, number: null },
  ]);
});

// ---- Another key for a box ---------------------------------------------------

const changing = (exit: string, keys: string): WorkflowEdit => ({
  op: "change_key",
  exits: [exit],
  keys,
});
const exitAt = (
  { exits }: Pretended,
  from: number,
  on: string,
  keys: string,
): EditableExit =>
  exits.find(
    (exit) => exit.from === from && exit.on === on && exit.keys === keys,
  )!;
const brief = ({ from, on, keys, to }: EditableExit) =>
  `${from} ${on} ${keys} to ${to}`;
/** Each entry of `next` that is another than in `was`, and each that is new;
 * none may have gone. */
const othersIn = (was: Pretended, next: Pretended) => {
  const before = new Map(was.exits.map((exit) => [exit.id, exit]));
  const ids = new Set(next.exits.map(({ id }) => id));
  expect([...before.keys()].filter((id) => !ids.has(id))).toEqual([]);
  return {
    other: next.exits
      .filter(
        (exit) =>
          before.has(exit.id) &&
          JSON.stringify(exit) !== JSON.stringify(before.get(exit.id)),
      )
      .map(brief),
    added: next.exits.filter(({ id }) => !before.has(id)),
  };
};

/** The workflows the page is played in (`onlyThisBox.test.tsx`). */
const PLAYED: [string, Pretended][] = [
  ...Object.entries(FACTORY),
  ["second area", withArea(FACTORY.macos, "ctrl+space")],
];

test("another key goes along all the way its press alone leads", () => {
  const { macos } = FACTORY;
  const start = exitAt(macos, 0, "press", "ctrl+space");
  const { other, added } = othersIn(
    macos,
    after(macos, changing(start.id, "f9")),
  );
  expect(other).toEqual([
    "0 press f9 to 1",
    "1 release f9 to 3",
    "1 time f9 to 2",
    "4 release f9 to 9",
    "4 time f9 to 5",
    "2 release f9 to 0",
    "6 release f9 to 11",
    "6 time f9 to 8",
    "5 release f9 to 9",
    "8 release f9 to 0",
    "7 release f9 to 10",
  ]);
  // A command ends the recording while it is down, where the end keys lead too.
  expect(added.map(brief)).toEqual([
    "12 release f9 to 14",
    "13 release f9 to 0",
  ]);
});

test("in a state others lead to, too, the new key is let go of beside theirs", () => {
  const { macos } = FACTORY;
  const cut = exitAt(macos, 3, "press", "tab");
  const { other, added } = othersIn(
    macos,
    after(macos, changing(cut.id, "f9")),
  );
  expect(other).toEqual(["3 press f9 to 9"]);
  expect(added.map(brief)).toEqual([
    "9 release f9 to 11",
    "9 time f9 to 10",
    "10 release f9 to 0",
    "12 release f9 to 13",
    "14 release f9 to 0",
  ]);
  for (const own of added) {
    const theirs = exitAt(macos, own.from, own.on, "tab");
    expect(own.steps).toEqual(theirs.steps);
    expect(own.pieces).toEqual(theirs.pieces);
    // An end of its own, like no other.
    expect(own.end === null).toBe(theirs.end === null);
    expect(own.end === null || own.end !== theirs.end).toBe(true);
  }
});

test("a key let through to the app in front is named anew only where the changed press alone leads", () => {
  const lets = (keys: string) => [
    { do: "discard_recording" },
    { do: "pass_key", key: keys },
  ];
  const doing = (edit: WorkflowEdit, steps: object[]) =>
    ({ ...edit, steps }) as WorkflowEdit;
  const secret = [
    add(0, "press", "alt+space", 1, "start_secret"),
    add(1, "time", "alt+space", 2, "reveal_recording"),
    doing(add(1, "release", "alt+space", 0), lets("alt+space")),
    add(2, "release", "alt+space", 0, ENDS),
  ];
  const typed = [
    doing(add(1, "press", "tab", 3), lets("alt+space")),
    add(3, "release", "tab", 0),
  ];
  const alone = after(NOTHING_YET, ...secret, ...typed);
  const keysLetThrough = ({ exits }: Pretended) =>
    exits
      .filter(({ from }) => from === 1)
      .map((exit) => [exit.on, exit.keys, stepsOf(exit)[1]?.key ?? null]);
  expect(keysLetThrough(after(alone, changing("w1", "f9")))).toEqual([
    ["time", "f9", null],
    ["release", "f9", "f9"],
    ["press", "tab", "f9"],
  ]);
  // From a second state without a recording the same key leads there, too.
  const second = [
    add(0, "press", "f8", 4),
    add(4, "release", "f8", 5),
    add(5, "press", "alt+space", 1, "start_secret"),
    add(5, "press", "f7", 6),
    add(6, "release", "f7", 0),
  ];
  const shared = after(NOTHING_YET, ...secret, ...second);
  expect(keysLetThrough(after(shared, changing("w1", "f9")))).toEqual([
    ["time", "alt+space", null],
    ["release", "alt+space", "alt+space"],
    ["time", "f9", null],
    ["release", "f9", "f9"],
  ]);
  // There a third key lets theirs through alone, and the new one would be down
  // at rest, also in a workflow as it is stored.
  const three = after(NOTHING_YET, ...secret, ...typed, ...second);
  for (const workflow of [three, { ...three, complete: true }])
    expect(editedBy(workflow, changing("w1", "f9"))).toBe(
      "rest-with-key-down:f9",
    );
});

test("a key a box of the state is on is refused with that box", () => {
  const { macos } = FACTORY;
  const cut = exitAt(macos, 3, "press", "tab");
  const end = exitAt(macos, 3, "press", "ctrl+space");
  expect(editedBy(macos, changing(cut.id, "ctrl+space"))).toBe(
    `key-in-state:${end.id}`,
  );
});

test("a release or a hold time changes the one press it belongs to, or says of how many it is", () => {
  const counts: Record<string, number[]> = {};
  for (const [name, workflow] of PLAYED) {
    const presses = pressesBefore(workflow);
    counts[name] = [0, 0];
    for (const [exit, before] of presses) {
      const made = editedBy(workflow, changing(exit, "f9"));
      if (before.size > 1) {
        counts[name][1] += 1;
        expect([name, exit, made]).toEqual([
          name,
          exit,
          `several-presses:${before.size}`,
        ]);
      } else {
        const [press] = before;
        counts[name][0] += 1;
        expect([name, exit, made]).toEqual([
          name,
          exit,
          editedBy(workflow, changing(press, "f9")),
        ]);
      }
    }
  }
  // Of both there are some in each.
  expect(Object.values(counts).flat()).not.toContain(0);
});

/** What `after_` does otherwise than `before`, whose box `changed` is on `to`
 * there: both are walked side by side, and as long as the key is down by that
 * box, the other one is down in `after_`. */
const playedOtherwise = (
  before: Pretended,
  after_: Pretended,
  changed: string,
  to: string,
): string[] => {
  const old = before.exits.find(({ id }) => id === changed)!.keys!;
  const isOld = (keys: string | null) =>
    keys !== null && mainKeyOf(keys) === mainKeyOf(old);
  const eventOf = ({ on }: EditableExit, keys: string | null) =>
    `${on} ${on === "press" || on === "command" ? keys : mainKeyOf(keys ?? "")}`;
  const does = ({ to, steps, pieces, ms }: EditableExit) =>
    JSON.stringify([to, steps, pieces, ms]);
  const found: string[] = [];
  const open = [{ place: { circle: 0, down: [] } as Place, mine: false }];
  const seen = new Set<string>();
  for (const { place, mine } of open) {
    const now: Place = {
      ...place,
      down: place.down.map((one) =>
        mine && isOld(one.keys) ? { ...one, keys: to } : one,
      ),
    };
    const can = ({ exits }: Pretended, at: Place) =>
      exits.filter((exit) => exit.from === at.circle && stepTo(exit, at));
    const has = can(after_, now);
    const same = new Set<string>();
    for (const exit of can(before, place)) {
      const isMine =
        exit.id === changed || (mine && isWaiting(exit) && isOld(exit.keys));
      const event = eventOf(exit, isMine ? to : exit.keys);
      const theirs = has.filter((one) => eventOf(one, one.keys) === event);
      if (theirs.length !== 1 || does(theirs[0]) !== does(exit))
        found.push(`${brief(exit)} is ${theirs.map(brief).join(" and ")}`);
      for (const { id } of theirs) same.add(id);
      const step = stepTo(exit, place)!;
      const next = step.circle === 0 ? { ...step, down: [] } : step;
      const goesOn =
        (mine || exit.id === changed) &&
        next.down.some(({ keys }) => isOld(keys));
      const name = `${nameOf(next)} ${goesOn}`;
      if (seen.has(name)) continue;
      seen.add(name);
      open.push({ place: next, mine: goesOn });
    }
    // Two keys can be down now where one could: each press beside the other.
    for (const exit of has)
      if (
        !same.has(exit.id) &&
        !(exit.on === "press" && (exit.id === changed || isOld(exit.keys)))
      )
        found.push(`${brief(exit)} is new`);
  }
  return found;
};

test("with another key a box does what it did, every other one too, and put back all is as it was", () => {
  for (const [name, workflow] of PLAYED) {
    const presses = workflow.exits.filter(({ on }) => on === "press");
    expect(presses.length).toBeGreaterThan(5);
    for (const { id, keys } of presses) {
      const there = after(workflow, changing(id, "f9"));
      expect([name, id, playedOtherwise(workflow, there, id, "f9")]).toEqual([
        name,
        id,
        [],
      ]);
      const back = changing(id, keys!);
      expect([name, id, after(there, back).exits]).toEqual([
        name,
        id,
        workflow.exits,
      ]);
      // What goes on the way back is the key's own, and nothing to tell of.
      const foreseen = foreseenBy(there, back);
      expect(foreseen.status === "ok" && foreseen.data.told).toEqual({
        kind: "changed",
      });
    }
  }
});
