// DanyWhere: how a state goes, said in its field (user, 2026-12-28: "Am Kreis
// gibt es kein Entfernen"): it has no button that takes it away with all that
// leads to it; the boxes that lead to it stand there, and each opens.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(cleanup);

type Way = [from: number, on: string, keys: string, to: number, does?: string];
const made = (ways: Way[]): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(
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
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};
/** F5 tapped, or F6 held and let go of, leads to state 2; from there F7 leads
 * on, and back, and F9 tapped there leads back at once. */
const PLAN = made([
  [0, "press", "f5", 1],
  [1, "release", "f5", 2],
  [0, "press", "f6", 3],
  [3, "time", "f6", 4],
  [3, "release", "f6", 0],
  [4, "release", "f6", 2],
  [2, "press", "f7", 5],
  [5, "release", "f7", 6],
  [6, "press", "f7", 7],
  [7, "release", "f7", 2],
  [2, "press", "f8", 8],
  [8, "release", "f8", 0],
  [2, "press", "f9", 9],
  [9, "release", "f9", 2],
]);
const held = PLAN.exits.find(({ from }) => from === 4)!.id;

const show = async (stays: string[]) => {
  setOsType("macos");
  mockCommand("getWorkflowView", async () => ok(viewOf(PLAN)));
  mockCommand("getWorkflowEditing", async () => editingOf(PLAN));
  mockCommand("checkWorkflowEdit", async () => null);
  mockCommand("foreseeWorkflowEdit", async () =>
    ok({
      told: { kind: "changed" as const },
      stays,
      stays_to: [],
      without_end: [],
      shared: [],
      handing_on: 0,
      pressed_at: 0,
    }),
  );
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const openState = async (number: number) => {
  const state = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-state]"),
  ].find((one) => one.textContent?.trim() === String(number))!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(state.querySelector("circle")!, where);
    fireEvent.pointerUp(state.querySelector("circle")!, where);
  });
  await settle();
};
const field = () => within(screen.getByTestId("workflow-field"));
const section = () => field().queryByRole("group", { name: "Remove State" });
const names = () =>
  within(section()!)
    .getAllByRole("button")
    .map((one) => one.textContent);

test("a state names the boxes one comes to it by, a tap once, and each opens; not those one reaches only from it", async () => {
  await show([held]);
  await openState(2);
  expect(names().sort()).toEqual([
    "Show: “release F6” in state 4",
    "Show: “tap F5” in rest (0)",
  ]);
  expect(section()!.textContent).toContain(
    "A state goes once you can no longer get to it from rest.",
  );
  expect(callsOf("foreseeWorkflowEdit").slice(-1)).toEqual([
    [DEFAULTS_SCOPE, { op: "remove_exit", exit: held }],
  ]);
  expect(section()!.textContent).toContain(
    "Where letting go of a key leads here, remove the box in which that key is pressed: the release alone always stays in the diagram.",
  );
  expect(rawTextIn()).toEqual([]);
  await press(
    within(section()!).getByRole("button", { name: /^Show: “tap F5”/ }),
  );
  await settle();
  expect(screen.getByTestId("workflow-field").getAttribute("aria-label")).toBe(
    "“press F5” in rest (0)",
  );
});

test("where no release leads to it nothing is said of one, and nothing is asked", async () => {
  await show([]);
  const asked = callsOf("foreseeWorkflowEdit").length;
  await openState(6);
  expect(names()).toEqual(["Show: “tap F7” in state 2"]);
  expect(section()!.textContent).not.toContain("the release alone");
  expect(callsOf("foreseeWorkflowEdit").length).toBe(asked);
});

test("rest never goes, and the form of a new box holds no removal", async () => {
  await show([]);
  await openState(0);
  expect(section() === null).toBe(true);
  await openState(2);
  expect(section() === null).toBe(false);
  await press(field().getByRole("button", { name: "Add a Box" }));
  await settle();
  expect(field().getByTestId("workflow-add")).toBeTruthy();
  expect(section() === null).toBe(true);
});
