// DanyWhere: recordings over several states, keys to hold and forms left open,
// played through the real page.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { ADD_ACTION, doesNow, inActions, LEADS } from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";
import i18n from "i18next";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { T } from "@/lib/workflowDiagram/fromView";
import { followPicture } from "./followPicture";
import { firstMoved } from "./useDrawnWorkflow";

setDefaultTimeout(120_000);
afterEach(cleanup);

type Way = [from: number, on: string, keys: string, to: number, does?: string];
const adding = ([from, on, keys, to, does = ""]: Way): WorkflowEdit => ({
  op: "add_exit",
  from: { circle: from },
  on,
  keys,
  to: { circle: to },
  steps: does
    .split(" ")
    .filter(Boolean)
    .map((action) => ({ do: action })),
  like: null,
});
const made = (ways: Way[]): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(adding),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};

const ENDS = "stop_recording recognize post_process history insert send_key";
/** ⌥ Space into state 2; there the space bar tapped starts a recording and,
 * tapped again, ends it. */
const WAYS: Way[] = [
  [0, "press", "alt+space", 1],
  [1, "release", "alt+space", 2],
  [2, "press", "alt+space", 3],
  [3, "release", "alt+space", 0],
  [2, "press", "space", 4, "start_recording"],
  [4, "release", "space", 5],
  [5, "press", "space", 6, ENDS],
  [6, "release", "space", 2],
];
const PLAN = made(WAYS);

let stored = NOTHING_YET;
/** The layer shown, where it isn't the defaults', and who hears of each scope. */
let layer: { kind: "profile"; id: string; follows: boolean } | null = null;
let told: (scope: unknown) => void = () => {};
const show = async (workflow: Pretended) => {
  setOsType("macos");
  stored = workflow;
  mockCommand("getWorkflowView", async () =>
    ok({
      ...viewOf(stored),
      follows_defaults: layer?.follows ?? false,
    }),
  );
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("foreseeWorkflowEdit", async (scope, edit) => {
    told(scope);
    return foreseenBy(stored, edit as unknown as WorkflowEdit);
  });
  mockCommand("editWorkflow", async (scope, edit) => {
    told(scope);
    const was = stored;
    const next =
      (edit as { back?: Pretended }).back ??
      editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" as const },
      undo: { back: was } as never,
    });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith(
      layer ? { profiles: [{ id: layer.id, name: "Work" }] } : {},
    ),
    scope: layer ? { kind: "profile", id: layer.id } : DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const ways = () =>
  stored.exits
    .map(({ from, on, keys, to, steps }) =>
      [
        from,
        on,
        keys,
        to,
        ...(steps as { do: string }[]).map((one) => one.do),
      ].join(" "),
    )
    .sort();
const picture = () => screen.getByTestId("workflow-picture");
const field = () => within(screen.getByTestId("workflow-field"));
const point = async (at: Element) => {
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const openBox = async (event: string, n = 0) => {
  const all = [...picture().querySelectorAll("svg [data-box]")].filter((one) =>
    [...one.querySelectorAll("text")]
      .map((line) => line.textContent)
      .join(" ")
      .replace(/\s+/g, " ")
      .trim()
      .startsWith(event),
  );
  await point(all[n].querySelector("rect")!);
};
const openState = (number: number) =>
  point(
    [...picture().querySelectorAll("svg [data-state]")]
      .find((one) => one.textContent?.trim() === String(number))!
      .querySelector("circle")!,
  );
const button = (name: string | RegExp) => field().getByRole("button", { name });
const list = (name: string | RegExp) => field().getByRole("combobox", { name });
const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;
const pick = async (from: HTMLElement, option: RegExp) => {
  await press(from);
  const all = screen.getAllByRole("option");
  const one = all.find((each) => option.test(labelOf(each)));
  if (!one) throw new Error(`no ${option} in ${all.map(labelOf).join("; ")}`);
  await press(one);
  await settle();
};
const undo = async () => {
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  await settle();
};

const addList = (half?: "press" | "release") =>
  inActions(half).getByRole("combobox", { name: ADD_ACTION });
/** The form of a new box in `state` with its key and event, and where it leads
 * unless that is null; nothing of it is added yet. */
const newKey = async (
  state: number,
  key: string,
  event = /^tap$/,
  to: RegExp | null = /^a new state$/,
) => {
  await openState(state);
  await press(button("Add a Box"));
  await press(button("Choose Key"));
  await pressKeys(key);
  await settle();
  await pick(list("Event"), event);
  if (to) await pick(list(LEADS), to);
};
const has = (one: string) => ways().filter((way) => way.includes(one));

const removeKey = async () => {
  await press(button("Delete Box"));
  await settle();
};
const add = async () => {
  await press(button("Add"));
  await settle();
};
const news = (was: string[]) => ways().filter((way) => !was.includes(way));

describe("recordings over several states", () => {
  test("a key held to talk is two boxes: its release goes alone, and with its press what only that led to", async () => {
    await show(PLAN);
    const was = ways();
    await newKey(2, "F9", /^tap$/, null);
    await pick(addList("press"), /^start text/);
    await pick(addList("release"), /^finish text recording, insert$/);
    await pick(list(LEADS), /^state 2$/);
    await add();
    const stored = ways();
    const release = "7 release f9 2 stop_recording recognize history insert";
    const start = "2 press f9 7 start_recording";
    expect(news(was)).toEqual([start, release]);
    await openBox("release F9");
    await removeKey();
    expect(news(was)).toEqual([start]);
    await undo();
    expect(ways()).toEqual(stored);
    await openBox("press F9");
    await removeKey();
    expect(ways()).toEqual(was);
  });

  test("a recording over three states goes from its middle and comes back", async () => {
    await show(PLAN);
    const was = ways();
    await newKey(5, "F7");
    await add();
    const next = stored.exits.find(
      ({ on, keys }) => on === "release" && keys === "f7",
    )!.to;
    await newKey(next, "F6");
    await add();
    const before = ways();
    expect(news(was).length).toBe(4);
    await openBox("press F6");
    await removeKey();
    expect(has("f6")).toEqual([]);
    await undo();
    expect(ways()).toEqual(before);
    await openBox("press F7");
    await removeKey();
    expect(ways()).toEqual(was);
    await undo();
    expect(ways()).toEqual(before);
  });

  test("one key does another thing in each of two states, and each goes alone", async () => {
    await show(PLAN);
    await newKey(2, "F9");
    await add();
    const first = has("f9");
    await newKey(5, "F9", /^tap$/, null);
    await pick(addList("press"), /discard/);
    await pick(list(LEADS), /^rest/);
    await add();
    expect(has("f9")).toEqual(expect.arrayContaining(first));
    const both = has("f9");
    await openBox("press F9", 0);
    await removeKey();
    expect(has("f9")).toEqual(both.filter((way) => !first.includes(way)));
    await undo();
    expect(has("f9")).toEqual(both);
  });

  test("what is chosen in a form isn't lost without a word by a click on another state", async () => {
    await show(PLAN);
    const was = ways();
    await newKey(2, "F9");
    await pick(addList("press"), /^start text/);
    const chosen = doesNow("press");
    await openState(5);
    expect(ways()).toEqual(was);
    await openState(2);
    expect(doesNow("press")).toBe(chosen);
  });

  test("where a box leads, chosen at one that is there, counts at once or not at all: nothing of it waits, and Undo takes it back", async () => {
    await show(PLAN);
    const was = ways();
    // Nothing else leads to state 5, so that is asked first; left, it is over.
    await openBox("release Space");
    await pick(list(LEADS), /^a new state$/);
    expect(field().getByTestId("box-asked-first")).toBeTruthy();
    expect(ways()).toEqual(was);
    await openState(2);
    expect(screen.queryByTestId("workflow-begun") === null).toBe(true);
    await openBox("release Space");
    expect(list(LEADS).textContent).toBe("state 5");
    expect(field().queryByTestId("box-asked-first") === null).toBe(true);
    expect(ways()).toEqual(was);
    // State 2 has another way in, so nothing goes with this one.
    await openBox("release Space", 1);
    await pick(list(LEADS), /^a new state$/);
    const now = ways();
    expect(news(was)).toEqual(["6 release space 7"]);
    expect(field().queryAllByRole("button", { name: "Cancel" }).length).toBe(0);
    await openState(2);
    expect(screen.queryByTestId("workflow-begun") === null).toBe(true);
    expect(ways()).toEqual(now);
    await undo();
    expect(ways()).toEqual(was);
  });

  test("two forms one after the other each add their own key", async () => {
    await show(PLAN);
    const was = ways();
    await newKey(2, "F9");
    await add();
    const first = news(was);
    await newKey(5, "F8");
    await add();
    expect(news(was)).toEqual(expect.arrayContaining(first));
    expect(has("f8").length).toBe(2);
    await undo();
    await undo();
    expect(ways()).toEqual(was);
  });
});

describe("a key taken away", () => {
  const F12: Way[] = [
    [2, "press", "f12", 7],
    [7, "release", "f12", 8],
  ];
  const NEXT: Way[] = [
    [8, "press", "f12", 9],
    [9, "release", "f12", 2],
  ];
  const drawnOf = (ways: Way[]) =>
    drawView(viewOf(made(ways)), "macos", i18n.t as T, undefined, true);

  test("the state it left stays in place, whichever half of its tap one was at", async () => {
    const before = await drawnOf([...WAYS, ...F12, ...NEXT]);
    const after = await drawnOf([...WAYS, ...F12]);
    const left = before.boxes.find(
      ({ on, key, from }) => on === "press" && key === "f12" && from !== 2,
    )!;
    const middleOf = (drawn: Drawn, circle: number) => {
      const { x, y, width, height } = drawn.states.find((state) =>
        state.circles.includes(circle),
      )!.at;
      return { x: x + width / 2, y: y + height / 2, width: 0, height: 0 };
    };
    const followed = followPicture(before, after);
    for (const box of before.boxes.filter(
      ({ from, k }) => k === left.k || from === left.to,
    ))
      expect(
        firstMoved(before, after, { kind: "box", k: box.k }, followed),
      ).toEqual({
        from: middleOf(before, 8),
        to: middleOf(after, 8),
        gone: true,
      });
  });

  test("a state with no key left has its way out first, and the form no key", async () => {
    await show(made(WAYS.filter(([from]) => from !== 5 && from !== 6)));
    await openState(5);
    /** Whether how the state goes stands before the button for a new box. */
    const goesFirst = () => {
      const goes = field().getByTestId("workflow-boxes-to-state");
      const after = goes.compareDocumentPosition(button("Add a Box"));
      return (after & goes.DOCUMENT_POSITION_FOLLOWING) !== 0;
    };
    expect(goesFirst()).toBe(true);
    expect(field().getByText("No key yet.")).toBeTruthy();
    // One with keys has it last, as before.
    await openState(2);
    expect(goesFirst()).toBe(false);
    await openState(5);
    await press(button("Add a Box"));
    expect(field().getByTestId("workflow-still-missing").textContent).toContain(
      "“Key”",
    );
  });
});

describe("the layer one sees", () => {
  const says = async (scope: typeof layer) => {
    layer = scope;
    try {
      await show(PLAN);
      await openState(2);
      const inState = field().getByTestId("workflow-layer").textContent;
      await openBox("press Space");
      expect(field().getByTestId("workflow-layer").textContent).toBe(inState);
      return inState;
    } finally {
      layer = null;
    }
  };
  test("the field says for whom a change in it counts, and that a profile that follows gets a workflow of its own", async () => {
    const work = { kind: "profile", id: "work" } as const;
    expect(await says(null)).toBe(
      "Changes here apply to the defaults and to every profile that follows them.",
    );
    cleanup();
    expect(await says({ ...work, follows: false })).toBe(
      "Changes here apply to this profile alone.",
    );
    cleanup();
    expect(await says({ ...work, follows: true })).toBe(
      "With the first change here this profile gets a workflow of its own.",
    );
  });

  for (const follows of [true, false])
    test(`a profile ${follows ? "that follows the defaults" : "with its own workflow"}`, async () => {
      const scopes: unknown[] = [];
      layer = { kind: "profile", id: "work", follows };
      told = (scope) => scopes.push(scope);
      try {
        await show(PLAN);
        await newKey(2, "F9");
        await add();
        await openBox("press F9");
        await removeKey();
        await undo();
        expect(new Set(scopes.map((one) => JSON.stringify(one)))).toEqual(
          new Set([JSON.stringify({ kind: "profile", id: "work" })]),
        );
        expect(scopes.length).toBeGreaterThan(3);
      } finally {
        layer = null;
        told = () => {};
      }
    });
});
