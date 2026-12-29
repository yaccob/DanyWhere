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
const newKey = async (state: number, key: string) => {
  await openState(state);
  await press(button("Choose Key"));
  await pressKeys(key);
  await settle();
};
const has = (one: string) => ways().filter((way) => way.includes(one));

const removeKey = async () => {
  const all = field().getAllByRole("button", { name: /^Remove (Key|Box)/ });
  await press(all[all.length - 1]);
  await settle();
};
const add = async () => {
  await press(button("Add"));
  await settle();
};
const news = (was: string[]) => ways().filter((way) => !was.includes(way));

describe("recordings over several states", () => {
  test("a key held to talk leads back where it was pressed", async () => {
    await show(PLAN);
    const was = ways();
    await newKey(2, "F9");
    await pick(addList("press"), /^start text/);
    await pick(addList("release"), /^finish text recording, insert|^finish/);
    await add();
    const stored = ways();
    await openBox("release F9");
    await removeKey();
    expect(ways()).toEqual(was);
    await undo();
    expect(ways()).toEqual(stored);
    expect(news(was).filter((way) => way.startsWith("7 "))).toEqual([
      "7 release f9 2 stop_recording recognize history insert",
    ]);
  });

  test("a recording over three states goes from its middle and comes back", async () => {
    await show(PLAN);
    const was = ways();
    await newKey(5, "F7");
    await clearAll("press");
    await pick(list(LEADS), /new state/);
    await add();
    const next = Math.max(
      ...stored.exits
        .filter((exit) => exit.on === "press")
        .map((exit) => exit.from),
    );
    await newKey(next, "F6");
    await clearAll("press");
    await pick(list(LEADS), /new state/);
    await add();
    const before = ways();
    await openBox("press F6");
    await removeKey();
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
    await newKey(5, "F9");
    await clearAll("press");
    await pick(addList("press"), /discard/);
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

  test("where a box is to lead, begun and not confirmed, is there again at either half of its tap", async () => {
    await show(PLAN);
    const was = ways();
    await openBox("press Space");
    await pick(list(LEADS), /new state/);
    const asks = () => field().queryAllByRole("button", { name: "Cancel" });
    const open = asks().length;
    expect(open).toBeGreaterThan(0);
    await openState(5);
    const waits = screen.getByTestId("workflow-begun");
    expect(waits.textContent).toMatch(/Space.* in state/);
    await press(waits);
    expect(asks().length).toBe(open);
    await openState(5);
    await openBox("release Space");
    expect(asks().length).toBe(open);
    expect(screen.queryByTestId("workflow-begun") === null).toBe(true);
    await press(asks()[0]);
    await openState(5);
    expect(screen.queryByTestId("workflow-begun") === null).toBe(true);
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
    const [first] = field().getAllByTestId(
      /^(workflow-boxes-to-state|workflow-add)$/,
    );
    expect(first.dataset.testid).toBe("workflow-boxes-to-state");
    expect(field().queryAllByText("No key chosen yet").length).toBe(1);
    // One with keys has it last, as before.
    await openState(2);
    expect(
      field().getAllByTestId(/^(workflow-boxes-to-state|workflow-add)$/)[0]
        .dataset.testid,
    ).toBe("workflow-add");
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

/** Takes every action of a half away. */
async function clearAll(half: "press" | "release") {
  for (let n = 0; n < 12; n += 1) {
    const [first] = [
      ...document.querySelectorAll<HTMLElement>(
        `[data-testid="box-steps"][data-half="${half}"] [data-removes]`,
      ),
    ];
    if (!first) return;
    await press(first);
    await settle();
  }
}
