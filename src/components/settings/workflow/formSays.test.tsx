// DanyWhere: what the form of a box says without being asked (user, 2026-12-29):
// why an action can't go, at its line; what always goes with an end, in one grey
// line; what lies folded away, by its name; and of a key that has no action only
// once one knows which key it is and where it leads. Its buttons stay in sight.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { WorkflowForeseen } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  viewOf,
} from "./testdata/pretendCore";

setDefaultTimeout(120_000);
afterEach(cleanup);

const adds = (
  from: number,
  on: string,
  to: number,
  steps: { do: string; text?: string }[],
): WorkflowEdit => ({
  op: "add_exit",
  from: { circle: from },
  on,
  keys: "space",
  to: { circle: to },
  steps,
  like: null,
});

/** Space held records; let go of it ends that, inserts it and adds a space. */
const show = async (foreseen: Partial<WorkflowForeseen> = {}) => {
  const workflow = editedBy(NOTHING_YET, {
    op: "several",
    edits: [
      adds(0, "press", 1, [{ do: "start_recording" }]),
      adds(1, "release", 0, [
        { do: "stop_recording" },
        { do: "recognize" },
        { do: "history" },
        { do: "insert" },
        { do: "type_text", text: " " },
      ]),
    ],
  });
  if (typeof workflow === "string") throw new Error(workflow);
  setOsType("macos");
  mockCommand("getWorkflowView", async () => ok(viewOf(workflow)));
  mockCommand("getWorkflowEditing", async () => editingOf(workflow));
  mockCommand("checkWorkflowEdit", async () => null);
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) => {
    const said = foreseenBy(workflow, edit as unknown as WorkflowEdit);
    return said.status === "ok" ? ok({ ...said.data, ...foreseen }) : said;
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
};
const click = async (part: "box" | "state", says: string) => {
  const found = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll(`svg [data-${part}]`),
  ].find((one) => one.querySelector("text")?.textContent === says)!;
  await act(async () => {
    const at = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(found.firstElementChild!, at);
    fireEvent.pointerUp(found.firstElementChild!, at);
  });
  await settle();
};
const field = () => within(screen.getByTestId("workflow-field"));

test("a × that can't be pressed has its reason at its line, before one presses it", async () => {
  await show();
  await click("box", "release Space");
  const remove = field().getByRole("button", { name: "Remove “insert”" });
  expect(remove.getAttribute("aria-disabled")).toBe("true");
  const [why, ...others] = field().getAllByTestId("action-stays");
  expect(others).toHaveLength(0);
  expect(why.textContent).toContain("needs it. Remove that first.");
  expect(remove.getAttribute("aria-describedby")).toBe(why.id);
});

test("what always goes with an end stands below it, and one button opens what is folded away", async () => {
  await show();
  await click("box", "release Space");
  expect(field().getByTestId("action-always-along").textContent).toBe(
    "Always part of it: recognize speech, save to History",
  );
  expect(field().queryByRole("button", { name: "More" }) === null).toBe(true);
  // Read out as it is written.
  const more = field().getByRole("button", {
    name: "More Settings for This Key…",
  });
  expect(more.textContent).toBe("More Settings for This Key…");
  expect(more.getAttribute("aria-expanded")).toBe("false");
  expect(rawTextIn()).toEqual([]);
});

test("the buttons of a box that is there stay in sight at the form's end", async () => {
  await show();
  await click("box", "release Space");
  for (const name of ["Delete Box", "Undo"])
    expect(
      field().getByRole("button", { name }).closest("[data-form-foot]") !==
        null,
    ).toBe(true);
});

test("an empty release that stays in the picture is said, and where it leads", async () => {
  await show({
    stays: ["exit-2"],
    stays_to: [{ circle: 1, number: null }],
    without_end: [],
  });
  await click("box", "release Space");
  expect(field().getByTestId("removal-stays").textContent).toBe(
    "After “Delete Box” an empty release of the key stays in the diagram, which does nothing. Leads to state 1",
  );
});

test("where the release goes, only that no key ends the recording is said", async () => {
  await show({ stays: [], without_end: [{ circle: 1, number: null }] });
  await click("box", "release Space");
  expect(field().queryByTestId("removal-stays") === null).toBe(true);
  expect(field().getByTestId("removal-leaves-no-end").textContent).toContain(
    "no key ends the recording in state 1.",
  );
});

test("an empty new box doesn't say what a key does that isn't chosen yet", async () => {
  await show();
  await click("state", "0");
  await press(field().getByRole("button", { name: /Add a Box/ }));
  await settle();
  expect(field().getByTestId("workflow-add")).toBeTruthy();
  expect(screen.getByTestId("workflow-field").textContent).not.toContain(
    "only leads on",
  );
});
