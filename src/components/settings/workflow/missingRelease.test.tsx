// DanyWhere: the place of a release a box lacks to run (user, 2026-12-29: what is
// missing is said, and nothing is put in by the program). Which one it is the
// program says (`WorkflowView.not_running`); the picture shows it as an empty,
// dashed place at its state, no box, and a click on it begins the box for it.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import type { Lacks, WorkflowView } from "@/bindings";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";

setDefaultTimeout(120_000);
afterEach(() => {
  cleanup();
  localStorage.removeItem("danywhere.workflow.compact");
});

/** `ways` one after the other, each to the state with that number. */
const made = (
  ways: [from: number, on: string, keys: string, to: number, does: string][],
): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(
      ([from, on, keys, to, does]): WorkflowEdit => ({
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
      }),
    ),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};
const STARTS: Parameters<typeof made>[0][number] = [
  0,
  "press",
  "space",
  1,
  "start_recording",
];
let stored = NOTHING_YET;
/** What the core says while the release of Space is missing in state 1. */
const onlyStarts = () => ({
  not_running: [
    {
      id: stored.exits[0].id,
      state: 0,
      down: [],
      phase: "idle" as const,
      lacks: [{ kind: "release" as const, keys: ["space"], state: 1 }],
    },
  ],
});
const show = async (
  workflow: Pretended,
  says: (view: WorkflowView) => Partial<WorkflowView> = onlyStarts,
) => {
  setOsType("macos");
  stored = workflow;
  mockCommand("getWorkflowView", async () => {
    const view = viewOf(stored);
    return ok({ ...view, ...says(view) });
  });
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("editWorkflow", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({ told: { kind: "changed" as const }, undo: null });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
};

const picture = () => screen.getByTestId("workflow-picture");
const textOf = (part: Element) =>
  drawnTexts(part)
    .map((text) => text.textContent)
    .join(" | ");
const parts = (of: "box" | "state") =>
  [...picture().querySelectorAll(`svg [data-${of}]`)].filter((part) =>
    part.querySelector("text"),
  );
const said = (of: "box" | "state") => parts(of).map(textOf);

test("the picture shows what is stored, and no place for the release", async () => {
  await show(made([STARTS]));
  expect(said("state")).toEqual(["0", "1"]);
  expect(said("box")).toEqual(["press Space | • start text recording"]);
  expect(picture().innerHTML).not.toContain("data-place");
  expect(picture().textContent).not.toContain("let go of Space");
  expect(rawTextIn()).toEqual([]);
});

/** The key `name` where the keyboard is. As a browser does, Enter on a button
 * clicks it. */
const key = async (name: string) => {
  const on = document.activeElement!;
  await act(async () => {
    if (fireEvent.keyDown(on, { key: name }) && on.matches("button"))
      fireEvent.click(on);
  });
  await settle();
};
/** "Add the Release", pressed by the keyboard, begins the box and stores none. */
const addsByKeyboard = async (state = 1) => {
  const add = screen.getByRole("button", { name: "Add the Release" });
  expect(add.tabIndex).toBe(0);
  await act(async () => add.focus());
  await key("Enter");
  const field = within(screen.getByTestId("workflow-field"));
  expect(field.getByText(`New transition from state ${state}`)).toBeTruthy();
  expect(field.getByText("Not saved yet")).toBeTruthy();
  expect(field.getByRole("combobox", { name: "Event" }).textContent).toBe(
    "let go",
  );
  expect(callsOf("editWorkflow")).toHaveLength(0);
};

const openState = async (number: string) => {
  const at = { button: 0, clientX: 1, clientY: 1 };
  const state = parts("state").find((one) => textOf(one) === number)!;
  const circle = state.querySelector("circle")!;
  await act(async () => {
    fireEvent.pointerDown(circle, at);
    fireEvent.pointerUp(circle, at);
  });
  await settle();
};

test("the button at its state begins the box for the release, by the keyboard too", async () => {
  await show(made([STARTS]));
  await openState("1");
  await addsByKeyboard();
});

test("in the compact picture the keyboard alone reaches the button, at the box", async () => {
  localStorage.setItem("danywhere.workflow.compact", "true");
  await show(made([STARTS]));
  await act(async () => picture().focus());
  for (const name of ["Home", "ArrowRight", "Enter"]) await key(name);
  await addsByKeyboard();
});

/** F5 pressed in state 38 and held records; let go of before, nothing is
 * stored. Around it F6 leads there and back. */
const HELD = made([
  [0, "press", "f6", 1, ""],
  [1, "release", "f6", 38, ""],
  [38, "press", "f6", 2, ""],
  [2, "release", "f6", 0, ""],
  [38, "press", "f5", 62, ""],
  [62, "time", "f5", 79, "start_recording"],
  [79, "release", "f5", 38, "stop_recording recognize insert"],
]);
/** What the core says of them, as its test
 * `nobody_comes_behind_a_press_without_its_release` has it: nothing once state
 * 62 has the release. */
const behindThePress = ({ diagram }: WorkflowView): Partial<WorkflowView> => {
  if (stored.exits.some(({ from, on }) => from === 62 && on === "release"))
    return { not_running: [], unreached_states: [] };
  const lacking = (state: number, on: string, lack: Lacks) => {
    const is = (one: (typeof stored.exits)[number]) =>
      one.from === state && one.on === on && one.keys === "f5";
    const { held, phase } = diagram.states.find((s) => s.circle === state)!;
    const { id } = stored.exits.find(is)!;
    return { id, state, down: held, phase, lacks: [lack] };
  };
  return {
    not_running: [
      lacking(38, "press", { kind: "release", keys: ["f5"], state: 62 }),
      lacking(62, "time", { kind: "nobody-comes" }),
      lacking(79, "release", { kind: "nobody-comes" }),
    ],
    unreached_states: diagram.states.flatMap(({ circle }, at) =>
      circle === 62 || circle === 79 ? [at] : [],
    ),
  };
};
const isPale = (part: Element) =>
  part.querySelector("circle, rect")!.hasAttribute("stroke-dasharray");
const pale = (of: "box" | "state") => parts(of).filter(isPale).map(textOf);

test("what lies behind a press without its release is pale, until the button's box is there", async () => {
  await show(HELD, behindThePress);
  expect(pale("state")).toEqual(["62", "79"]);
  expect(
    pale("box")
      .map((text) => text.split(" | ")[0])
      .sort(),
  ).toEqual(["hold F5", "press F5", "release F5"]);
  expect(said("box")).toHaveLength(HELD.exits.length);
  expect(picture().innerHTML).not.toContain("data-place");
  await openState("62");
  await addsByKeyboard(62);
  await press(screen.getByRole("combobox", { name: "Leads to" }));
  const to38 = screen
    .getAllByRole("option")
    .find((one) => /^state 38\b/.test(one.textContent!))!;
  await press(to38);
  await press(screen.getByRole("button", { name: "Add" }));
  await settle();
  expect(said("box")).toHaveLength(HELD.exits.length + 1);
  expect([...pale("state"), ...pale("box")]).toEqual([]);
  expect(rawTextIn()).toEqual([]);
});
