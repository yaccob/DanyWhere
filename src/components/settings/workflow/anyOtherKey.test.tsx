// DanyWhere: "any other key" as the key of a box of the page "Workflow" (user,
// 2026-12-27: while a recording runs, tapping any other key ends it and puts
// the text in): chosen beside the button that records a key, where a box is
// added and where one is changed, grey with why where it can't be. The
// program's side is `pretendCore.ts`; what it really does with such a box is
// `workflow_any_other_key_tests.rs`'s.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";
import i18n from "@/i18n";
import { toNamed } from "./anyOtherKey";
import { effectsOf } from "./boxActions";
import { addingOf, filled, NEW, NOTHING_CHOSEN } from "./stateExit";
import { refusalSentence, type WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";

setDefaultTimeout(120_000);
afterEach(async () => {
  cleanup();
  await switchTestLanguage("en");
});

const steps = (does: string) =>
  does
    .split(" ")
    .filter(Boolean)
    .map((action) => ({ do: action }));
type Way = [from: number, on: string, keys: string, to: number, does?: string];
const made = (ways: Way[], names: [number, string][] = []): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: [
      ...ways.map(
        ([from, on, keys, to, does = ""]): WorkflowEdit => ({
          op: "add_exit",
          from: { circle: from },
          on,
          keys,
          to: { circle: to },
          steps: steps(does),
          like: null,
        }),
      ),
      ...names.map(
        ([circle, name]): WorkflowEdit => ({
          op: "set_circle_name",
          circle: { circle },
          name,
        }),
      ),
    ],
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};
const INSERTS = "stop_recording recognize history insert";

/** ⌥ Space into "Off" and back; the space bar tapped there starts a recording,
 * which F8 ends. F9 held goes on otherwise than tapped. */
const HIS = made(
  [
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
    [2, "press", "alt+space", 3],
    [3, "release", "alt+space", 0],
    [2, "press", "space", 4],
    [4, "release", "space", 5, "start_recording"],
    [5, "press", "f8", 6, INSERTS],
    [6, "release", "f8", 2],
    [5, "press", "f9", 7],
    [7, "time", "f9", 8],
    [7, "release", "f9", 5],
    [8, "release", "f9", 5],
  ],
  [
    [2, "Off"],
    [5, "Speaking"],
  ],
);

let stored = NOTHING_YET;
let clicks = 0;
let before = 0;
/** `unheard`: why any other key does nothing on this computer, if so. */
const show = async (workflow: Pretended, unheard: string | null = null) => {
  cleanup();
  setOsType("macos");
  stored = workflow;
  clicks = 0;
  before = callsOf("editWorkflow").length;
  const hints = () =>
    stored.exits
      .filter(({ keys }) => unheard !== null && keys === "other")
      .map((exit) => ({
        code: unheard!,
        error: false,
        exit: exit.id,
        keys: "other",
        command: null,
      }));
  mockCommand("getWorkflowView", async () =>
    ok({ ...viewOf(stored), hints: hints() }),
  );
  mockCommand("getWorkflowEditing", async () => ({
    ...editingOf(stored),
    others_unheard: unheard,
  }));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("editWorkflow", async (_scope, edit) => {
    const undone = (edit as { back?: Pretended }).back;
    const was = stored;
    const next = undone ?? editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" as const },
      undo: { back: was } as never,
    });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const edits = () => callsOf("editWorkflow").slice(before);

const until = async (ready: () => boolean) => {
  for (let i = 0; i < 600 && !ready(); i++)
    await act(async () => {
      await new Promise((done) => setTimeout(done, 25));
    });
  expect(ready()).toBe(true);
};
const click = async (element: Element) => {
  clicks += 1;
  await press(element);
};
const picture = () => screen.getByTestId("workflow-picture");
const field = () => within(screen.getByTestId("workflow-field"));
const point = async (at: Element) => {
  clicks += 1;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const boxes = (event: string) =>
  [...picture().querySelectorAll("svg [data-box]")].filter((one) =>
    [...one.querySelectorAll("text")]
      .map((text) => text.textContent)
      .join(" ")
      .replace(/\s+/g, " ")
      .trim()
      .startsWith(event),
  );
/** The box that says `event`, clicked. */
const openBox = async (event: string) => {
  await until(() => boxes(event).length > 0);
  await point(boxes(event)[0].querySelector("rect")!);
  expect(field().getByTestId("workflow-box")).toBeTruthy();
};
const openState = (name: string) =>
  point(
    [...picture().querySelectorAll("svg [data-state]")]
      .find((one) => one.textContent?.includes(name))!
      .querySelector("circle")!,
  );

const way = (keys: string, on = "press", from = 5) => {
  const exit = stored.exits.find(
    (one) => one.from === from && one.on === on && one.keys === keys,
  );
  return (
    exit && [
      exit.to,
      (exit.steps as { do: string }[]).map((step) => step.do).join(" "),
    ]
  );
};
const add = () => within(screen.getByTestId("workflow-add"));
const ANY = { name: "Any other key" };
const anyOf = (within: { getByRole: typeof screen.getByRole }) =>
  within.getByRole("button", ANY) as HTMLButtonElement;
const says = () =>
  field()
    .getAllByTestId("workflow-any-other")
    .map((one) => one.textContent);
const startAdding = async (name: string) => {
  await openState(name);
  if (!screen.queryByTestId("workflow-add"))
    await click(field().getByRole("button", { name: /^Add an Exit/ }));
};
const choose = async (list: string, option: string) => {
  await click(add().getByRole("combobox", { name: list }));
  await click(
    screen
      .getAllByRole("option")
      .find((one) => one.textContent?.startsWith(option))!,
  );
  await settle();
};
const MEANS =
  "For example E, ↩ or ←: every key without a box of its own here, also with ⇧, but none with ⌘, ⌃, or ⌥ and not esc, F3, or F11. It isn't typed.";

test("the user's example: in the recording any other key ends it and puts the text in", async () => {
  await show(HIS);
  await startAdding("Speaking");
  expect(says()).toEqual([MEANS]);
  await click(anyOf(add()));
  expect(add().getByText("Key: any other key")).toBeTruthy();
  expect(says()).toEqual([MEANS]);
  // Its press and its release aren't added together: only one is.
  expect(add().queryAllByText(/are added together/).length).toBe(0);
  await choose("Does", "finish text recording, insert");
  await click(add().getByRole("button", { name: "Add" }));
  await settle();
  expect(way("other")).toEqual([2, INSERTS]);
  expect(stored.exits.length).toBe(HIS.exits.length + 1);
  // The picture, the list and the box call it the same.
  await until(() => boxes("press any other key").length === 1);
  expect(field().getByTestId("workflow-box").textContent).toContain(
    "any other key",
  );
  expect(rawTextIn()).toEqual([]);
  // Without the box everything is as before.
  await click(screen.getByRole("button", { name: "Undo" }));
  await settle();
  expect(stored.exits).toEqual(HIS.exits);
});

test("where nothing is recorded it is grey and says why", async () => {
  await show(HIS);
  for (const state of ["Off", "0"]) {
    await startAdding(state);
    expect(anyOf(add()).disabled).toBe(true);
    expect(says()).toEqual([
      "Any other key works only in a state where a recording runs and shows. Elsewhere you couldn't type anything any more.",
    ]);
  }
});

test("held down and any other key exclude each other, each grey with why", async () => {
  const only =
    "Any other key can only be tapped: DanyWhere doesn't hear when it is let go of.";
  await show(HIS);
  await startAdding("Speaking");
  await choose("Event of the new exit", "press down");
  expect(anyOf(add()).disabled).toBe(true);
  expect(says()).toEqual([only]);
  await choose("Event of the new exit", "tap");
  await click(anyOf(add()));
  await click(add().getByRole("combobox", { name: "Event of the new exit" }));
  const down = screen
    .getAllByRole("option")
    .find((one) => one.textContent?.startsWith("press down"))!;
  expect(down.getAttribute("aria-disabled")).toBe("true");
  expect(down.textContent).toContain(only);
});

/** Why it does nothing here, by the program's code. */
const UNHEARD = {
  "other-key-not-through-system":
    "Any other key does nothing while Accessibility › Keyboard Implementation is on “System shortcuts”: if DanyWhere hung, your keyboard would stay blocked. Choose “Read the keyboard directly” to use it.",
  "other-key-not-on-linux":
    "Any other key can't be used on Linux yet: if DanyWhere stood still, your whole keyboard would stay dead until it ended.",
};

test("where it does nothing on this computer it is grey everywhere and says why", async () => {
  for (const [code, why] of Object.entries(UNHEARD)) {
    await show(HIS, code);
    // Where nothing is recorded too: there no other place would do.
    for (const state of ["Speaking", "Off"]) {
      await startAdding(state);
      expect(anyOf(add()).disabled).toBe(true);
      expect(says()).toEqual([why]);
    }
    expect(rawTextIn()).toEqual([]);
    await show(HIS, code);
    await openBox("press F8");
    expect(anyOf(field()).disabled).toBe(true);
    expect(says()).toEqual([why]);
    // A refusal of the program says the same.
    const t = i18n.t.bind(i18n) as Parameters<typeof refusalSentence>[1];
    expect(refusalSentence(`${code}:other`, t, true, "macos")).toBe(why);
  }
});

test("a box that is there says that it does nothing on this computer", async () => {
  const there = made(
    [
      [0, "press", "f9", 1, "start_recording"],
      [1, "release", "f9", 2],
      [2, "press", "other", 0, INSERTS],
    ],
    [[2, "Speaking"]],
  );
  for (const code of [null, ...Object.keys(UNHEARD)]) {
    await show(there, code);
    await openBox("press any other key");
    for (const [one, why] of Object.entries(UNHEARD)) {
      const said = field().queryAllByText(why).length;
      expect(said).toBe(code === one ? 1 : 0);
    }
    expect(rawTextIn()).toEqual([]);
  }
});

test("a state has it once: then it is grey", async () => {
  await show(
    made(
      [
        [0, "press", "f9", 1, "start_recording"],
        [1, "release", "f9", 2],
        [2, "press", "other", 0, INSERTS],
      ],
      [[2, "Speaking"]],
    ),
  );
  await startAdding("Speaking");
  expect(anyOf(add()).disabled).toBe(true);
  expect(says()).toEqual(["Any other key already has its box in this state."]);
});

test("a box there is becomes one of any other key, and one of a key again", async () => {
  await show(HIS);
  await openBox("press F8");
  await click(anyOf(field()));
  await settle();
  // What its press did, to where its release led; that state is gone.
  expect(way("other")).toEqual([2, INSERTS]);
  expect(way("f8")).toBe(undefined);
  expect(stored.exits.some(({ keys }) => keys === "f8")).toBe(false);
  expect(edits().length).toBe(1);
  await until(() => boxes("press any other key").length === 1);
  await until(() => screen.queryAllByTestId("workflow-box").length === 1);
  expect(field().queryAllByRole("button", ANY).length).toBe(0);
  expect(says()).toEqual([MEANS]);
  const other = stored.exits.filter(({ keys }) => keys === "other");
  const back = editedBy(stored, toNamed(other, "f8"));
  if (typeof back === "string") throw new Error(back);
  stored = back;
  const [down, steps] = way("f8")!;
  expect(steps).toBe(INSERTS);
  expect(way("f8", "release", down as number)).toEqual([2, ""]);
  expect(way("other")).toBe(undefined);
});

test("a box it can't take the place of says why: held it does something else, or nothing is recorded, or the key goes up", async () => {
  await show(HIS);
  for (const [event, why] of [
    ["press F9", "Held down, this key does something else here than tapped."],
    ["press Space", "Any other key works only in a state"],
    ["release F8", "Any other key works only in a state"],
  ]) {
    await openBox(event);
    expect(anyOf(field()).disabled).toBe(true);
    expect(says()[0]).toContain(why);
  }
});

test("a new recording can be ended by it, and a new state without one asks for a key", () => {
  const editing = editingOf(HIS);
  const form = { ...NOTHING_CHOSEN, keys: "f7", to: NEW };
  const starts = { ...form, does: "start_recording" };
  const recording = effectsOf(editing, [2]).find(({ steps }) =>
    steps.some((step) => step.do === "start_recording"),
  )!.id;
  const edit = addingOf(editing, [2], {
    ...starts,
    does: recording,
    backKeys: "other",
  });
  const next = editedBy(HIS, edit!);
  if (typeof next === "string") throw new Error(next);
  const others = next.exits.filter(({ keys }) => keys === "other");
  expect(others.length).toBe(1);
  expect(others[0].to).toBe(2);
  // Into a state without a recording it isn't proposed for the way back.
  const quiet = { ...NOTHING_CHOSEN, keys: "other", to: NEW };
  const ends = effectsOf(editing, [5]).find(({ steps }) =>
    steps.some((step) => step.do === "insert"),
  )!.id;
  const asked = { ...quiet, does: ends };
  expect(filled(editing, [5], asked).back.keys).toBe("");
  expect(addingOf(editing, [5], asked)).toBe(null);
  expect(addingOf(editing, [5], { ...asked, backKeys: "f7" })).not.toBe(null);
});

test("in German it is called the same everywhere", async () => {
  await switchTestLanguage("de");
  await show(HIS);
  await openBox("F8 drücken");
  await click(field().getByRole("button", { name: "Irgendeine andere Taste" }));
  await settle();
  await until(() => boxes("irgendeine andere Taste drücken").length === 1);
  expect(field().getByTestId("workflow-any-other").textContent).toBe(
    "Zum Beispiel E, ↩ oder ←: jede Taste, die hier keinen eigenen Kasten hat, auch mit ⇧, aber keine mit ⌘, ⌃ oder ⌥ und nicht esc, F3 oder F11. Getippt wird sie dabei nicht.",
  );
  expect(rawTextIn()).toEqual([]);
});
