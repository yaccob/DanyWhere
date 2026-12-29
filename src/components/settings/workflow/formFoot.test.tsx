// DanyWhere: what adds or changes something in the field of the page "Workflow"
// is in sight wherever a form asks for it, through the real page. Three people
// new to it led a key to a new state and took it for done: "Add" lay below what
// they saw of the form; two pressed "Add" without having seen where the key
// leads (2026-12-29). The foot is `FormFoot`, what scrolls `fieldScroll.ts`.
// What the forms ask is `KeyForm.test.tsx`'s; the program's side is
// `pretendCore.ts`.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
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

setDefaultTimeout(120_000);
afterEach(cleanup);

type Way = [from: number, on: string, keys: string, to: number, does?: string];
const ENDS = "stop_recording recognize post_process history insert";
/** ⌥ Space into "Off"; there the space bar tapped starts a recording and,
 * tapped again in state 5, ends it. */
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
const PLAN = (() => {
  const plan = editedBy(NOTHING_YET, {
    op: "several",
    edits: [
      ...WAYS.map(
        ([from, on, keys, to, does = ""]): WorkflowEdit => ({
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
      { op: "set_circle_name", circle: { circle: 2 }, name: "Off" },
    ],
  });
  if (typeof plan === "string") throw new Error(plan);
  return plan;
})();

const show = async (workflow: Pretended = PLAN) => {
  cleanup();
  setOsType("macos");
  mockCommand("getWorkflowView", async () => ok(viewOf(workflow)));
  mockCommand("getWorkflowEditing", async () => editingOf(workflow));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(workflow, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(workflow, edit as unknown as WorkflowEdit),
  );
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};

const parts = (which: "box" | "state") => [
  ...screen
    .getByTestId("workflow-picture")
    .querySelectorAll(`svg [data-${which}]`),
];
const point = async (at: Element) => {
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const openState = (name: string) =>
  point(
    parts("state")
      .find((one) => one.textContent?.includes(name))!
      .querySelector("circle")!,
  );
/** The box that ends the recording. */
const openEnd = () =>
  point(
    parts("box")
      .filter((one) =>
        [...one.querySelectorAll("text")]
          .map((text) => text.textContent)
          .join(" ")
          .startsWith("press Space"),
      )[1]
      .querySelector("rect")!,
  );
const field = () => within(screen.getByTestId("workflow-field"));
const button = (name: string | RegExp) => field().getByRole("button", { name });
const LEADS = "Leads to";
const leads = () => field().getByRole("combobox", { name: LEADS });
const pick = async (from: HTMLElement, option: string) => {
  await press(from);
  await press(
    screen
      .getAllByRole("option")
      .find(
        (one) =>
          document.getElementById(`${one.id}-label`)!.textContent === option,
      )!,
  );
  await settle();
};
const NEW_STATE = "a new state";
const newBoxAt = async (state: string) => {
  await openState(state);
  await press(button("Add a Box"));
};
const addCommand = async () => {
  await press(button(/^Commands from outside/));
  await press(button("Add a Command"));
};
/** The buttons that stay in sight, "Add" and "Cancel", in the form `testId`. */
const footOf = (testId: string) => {
  const form = within(screen.getByTestId(testId));
  const foot = form
    .getByRole("button", { name: "Add" })
    .closest<HTMLElement>("[data-form-foot]")!;
  expect(foot === null).toBe(false);
  const cancel = form.getByRole("button", { name: "Cancel" });
  expect(cancel.closest("[data-form-foot]") === foot).toBe(true);
  return foot;
};
const body = () => document.querySelector<HTMLElement>("[data-field-body]")!;
/** Whether `one` stands before `other`, by the keys too. */
const isBefore = (one: Element, other: Element) =>
  (one.compareDocumentPosition(other) & one.DOCUMENT_POSITION_FOLLOWING) !== 0;

test("a new box and a command have the same foot, which stays in sight, in a low window its buttons alone", async () => {
  await show();
  await newBoxAt("5");
  const buttons = footOf("workflow-add");
  const [foot, around] = [buttons.className, buttons.parentElement!.className];
  expect(around).toContain("sticky bottom-0");
  expect(around).toContain("low:contents");
  expect(foot).toContain("low:sticky low:bottom-0");
  await press(button("Cancel"));
  await openState("Off");
  await addCommand();
  const command = footOf("workflow-add-command");
  expect(command.className).toBe(foot);
  expect(command.parentElement!.className).toBe(around);
});

test("what “Add” still waits for, and why it can't be, stand in it above the buttons", async () => {
  await show();
  await newBoxAt("5");
  const inFoot = (testId: string) => {
    const said = field().getByTestId(testId);
    const buttons = footOf("workflow-add");
    expect(buttons.parentElement!.contains(said)).toBe(true);
    expect(buttons.contains(said)).toBe(false);
    expect(isBefore(said, buttons)).toBe(true);
  };
  inFoot("workflow-still-missing");
  await press(button("Choose Key"));
  await pressKeys("Space");
  await pick(field().getByRole("combobox", { name: "Event" }), "press down");
  await pick(leads(), NEW_STATE);
  // The space bar has its box there.
  inFoot("workflow-impossible");
  expect(field().queryAllByTestId("workflow-still-missing").length).toBe(0);
});

test("in a low window what is said comes into sight above the buttons as it comes", async () => {
  withSizes({
    "[data-field-body]": { top: 0, height: 300 },
    "[data-form-foot] > [data-form-foot]": { top: 260, height: 40 },
    // What is said, once it is the reason why a box can't be.
    "[data-form-foot] > :has([data-testid=workflow-impossible])": {
      top: () => 250 - body().scrollTop,
      height: 60,
    },
  });
  await show();
  await newBoxAt("5");
  await press(button("Choose Key"));
  await pressKeys("Space");
  await pick(field().getByRole("combobox", { name: "Event" }), "press down");
  expect(body().scrollTop).toBe(0);
  await pick(leads(), NEW_STATE);
  expect(body().scrollTop).toBe(50);
});

test("where a new box leads stands in that foot, once, also as it leads to a new state", async () => {
  await show();
  await newBoxAt("5");
  for (const asksMore of [false, true]) {
    if (asksMore) await pick(leads(), NEW_STATE);
    const buttons = footOf("workflow-add");
    const foot = buttons.parentElement!;
    const form = within(screen.getByTestId("workflow-add"));
    expect(form.getAllByRole("combobox", { name: LEADS }).length).toBe(1);
    expect(foot.className).toContain("sticky");
    expect(foot.contains(leads())).toBe(true);
    expect(foot.contains(button("Choose in the Picture"))).toBe(true);
    // By the keys one comes to it before the buttons.
    expect(isBefore(leads(), button("Add"))).toBe(true);
    // A low window has no room for it beside the form: there only the
    // buttons stay.
    expect(foot.className).toContain("low:contents");
    expect(buttons.contains(leads())).toBe(false);
    // What is asked of the new state is none of what stays.
    const asked = screen.queryByTestId("workflow-new-state");
    expect(asked !== null).toBe(asksMore);
    expect(foot.contains(asked)).toBe(false);
  }
});

test("what is asked of a new state comes into sight above that foot once one chooses it, not as the form opens", async () => {
  withSizes({
    "[data-field-body]": { top: 0, height: 300 },
    "[data-form-foot]": { offsetHeight: 120 },
    "[data-testid=workflow-new-state]": {
      top: () => 290 - body().scrollTop,
      height: 100,
    },
  });
  await show();
  await newBoxAt("Off");
  await press(button("Choose Key"));
  await pressKeys("F9");
  await pick(leads(), "rest (0)");
  expect(body().scrollTop).toBe(0);
  await pick(leads(), NEW_STATE);
  expect(body().scrollTop).toBe(210);
  // Begun and come back to, it is there already and stays where it is.
  await press(button("Close"));
  await openState("Off");
  expect(screen.queryByTestId("workflow-new-state") !== null).toBe(true);
  expect(body().scrollTop).toBe(0);
});

test("at a box that is there, where it leads comes before its removal", async () => {
  await show();
  await openEnd();
  expect(isBefore(leads(), button("Delete Box"))).toBe(true);
});

for (const [what, testId, ask] of [
  [
    "another target takes something along",
    "box-asked-first",
    () => pick(leads(), NEW_STATE),
  ],
  [
    "an action can't go alone",
    "action-not-changed",
    async () => {
      await press(button("Remove “finish text recording”"));
      await settle();
    },
  ],
] as const)
  test(`the question comes into sight as it is asked, as far as it fits below the row it follows: ${what}`, async () => {
    for (const [height, scrolled] of [
      [100, 90],
      [200, 190],
      [600, 254],
    ]) {
      withSizes({
        "[data-field-body]": { top: 0, height: 300 },
        [`[data-testid=${testId}]`]: {
          top: () => 290 - body().scrollTop,
          height,
        },
      });
      await show();
      await openEnd();
      expect(body().scrollTop).toBe(0);
      await ask();
      expect(screen.queryByTestId(testId) !== null).toBe(true);
      expect(body().scrollTop).toBe(scrolled);
    }
  });

test("a field one types into comes to a stop above it, however high it is", async () => {
  withSizes({ "[data-form-foot]": { offsetHeight: 120 } });
  await show();
  await newBoxAt("Off");
  expect(body().style.scrollPaddingBottom).toBe("124px");
  await press(button("Cancel"));

  await openState("Off");
  expect(body().style.scrollPaddingBottom).toBe("");
  // The foot stands on the room below the field's rows, which is its too.
  body().style.paddingBottom = "8px";
  await addCommand();
  expect(body().style.scrollPaddingBottom).toBe("132px");
  // Then nothing stands there any more.
  await press(button("Cancel"));
  expect(screen.queryByTestId("workflow-add-command") === null).toBe(true);
  expect(body().style.scrollPaddingBottom).toBe("");
});
