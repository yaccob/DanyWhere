// DanyWhere: what goes with a key is said beside its button as it is told once
// it is gone, state by state and word by word (played in the app, 2026-12-29:
// "Damit fällt weg: Zustand 59." and then "Mit verschwunden: Zustand 57 (1
// Kasten) und Zustand 59 …"). Every state the picture showed and no longer
// shows is named, one that was there only while a key is down too. The
// program's side is `pretendCore.ts`.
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
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  toldOf,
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
const ENDS = "stop_recording recognize history insert";
/** ⌥ Space into state 2, where a tap of the space bar starts a recording: the
 * state in between, 4, has a number of its own, as the one in which it goes
 * on, 5. */
const PLAN = made([
  [0, "press", "alt+space", 1],
  [1, "release", "alt+space", 2],
  [2, "press", "alt+space", 3],
  [3, "release", "alt+space", 0],
  [2, "press", "space", 4],
  [4, "release", "space", 5, "start_recording"],
  [5, "press", "space", 6, ENDS],
  [6, "release", "space", 2],
]);

let stored = NOTHING_YET;
const show = async () => {
  setOsType("macos");
  stored = PLAN;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async () => null);
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
  mockCommand("editWorkflow", async (_scope, edit) => {
    const [was, change] = [stored, edit as unknown as WorkflowEdit];
    stored = editedBy(was, change) as Pretended;
    return ok({ told: toldOf(was, stored, change), undo: null });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const statesDrawn = () =>
  [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-state]"),
  ].map((one) => one.textContent!.trim());
const openBox = async (from: number, key: string) => {
  const exit = PLAN.exits.find(
    (one) => one.from === from && one.on === "press" && one.keys === key,
  )!;
  const name = key === "space" ? "press Space" : "press ⌥ Space";
  const same = PLAN.exits.filter(
    (one) => one.on === "press" && one.keys === key,
  );
  const boxes = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-box]"),
  ].filter((one) =>
    [...one.querySelectorAll("text")]
      .map((line) => line.textContent)
      .join(" ")
      .replace(/\s+/g, " ")
      .trim()
      .startsWith(name),
  );
  const at = boxes[same.indexOf(exit)].querySelector("rect")!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};

for (const [from, key, gone] of [
  [2, "space", [4, 5, 6]],
  [0, "alt+space", [1, 2, 3, 4, 5, 6]],
  [5, "space", [6]],
] as const)
  test(`${key} in state ${from}: what is said before is what is told after`, async () => {
    await show();
    const before = statesDrawn();
    await openBox(from, key);
    const field = within(screen.getByTestId("workflow-field"));
    const said = field
      .getByTestId("removal-goes-along")
      .textContent!.replace(/^“Remove Key” also removes: (.*)\.$/, "$1");
    await press(field.getByRole("button", { name: "Remove Key" }));
    await settle();
    const told = screen.getByTestId("workflow-message").textContent!;
    expect(told).toContain(`Gone with it: ${said}. Undo brings it back.`);
    const after = statesDrawn();
    const left = before.filter((one) => !after.includes(one)).map(Number);
    expect(left.sort()).toEqual([...gone]);
    const named = [...said.matchAll(/state (\d+)/g)].map(([, n]) => Number(n));
    expect(named.sort()).toEqual([...gone]);
  });
