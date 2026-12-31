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
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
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
afterEach(cleanup);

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
const show = async (workflow: Pretended) => {
  setOsType("macos");
  stored = workflow;
  mockCommand("getWorkflowView", async () =>
    ok({
      ...viewOf(stored),
      not_running: [
        {
          id: stored.exits[0].id,
          state: 0,
          down: [],
          phase: "idle" as const,
          lacks: [{ kind: "release" as const, keys: ["space"], state: 1 }],
        },
      ],
    }),
  );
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
const parts = (of: "box" | "state" | "place") =>
  [...picture().querySelectorAll(`svg [data-${of}]`)].filter((part) =>
    part.querySelector("text"),
  );
const said = (of: "box" | "state" | "place") => parts(of).map(textOf);
const marks = () => screen.getByTestId("workflow-marks");
const areas = () => [...marks().querySelectorAll("[data-missing]")];

test("the release is shown once, at its state, and is no box", async () => {
  await show(made([STARTS]));
  expect(said("state")).toEqual(["0", "1"]);
  expect(said("box")).toEqual(["press Space | • start text recording"]);
  expect(said("place")).toEqual(["release Space"]);
  expect(areas()).toHaveLength(1);
  const frame = parts("place")[0].querySelector("rect")!;
  expect(frame.getAttribute("fill")).toBe("none");
  expect(frame.getAttribute("stroke-dasharray")).toBeTruthy();
  // The list below the picture has the boxes that are stored, and this is none.
  expect(document.body.textContent).not.toContain("release Space: ");
  expect(rawTextIn()).toEqual([]);
});

test("a click on it begins the box for the release, with nothing but its key", async () => {
  await show(made([STARTS]));
  await act(async () => {
    const at = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(areas()[0], at);
    fireEvent.pointerUp(areas()[0], at);
  });
  await settle();
  const field = within(screen.getByTestId("workflow-field"));
  expect(field.getByText("New transition from state 1")).toBeTruthy();
  expect(field.getByText("Not saved yet")).toBeTruthy();
  expect(field.getByRole("combobox", { name: "Event" }).textContent).toBe(
    "let go",
  );
  expect(callsOf("editWorkflow")).toHaveLength(0);
});
