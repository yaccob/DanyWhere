// DanyWhere: a recording that a key starts and nothing ends yet (user,
// 2026-12-29: one box is one entry of the file). Its state stands in the picture
// once, by the number the file has for it, with one warning triangle, and behind
// it an empty, dashed place says which end is missing: no box, and a click on it
// is the button "Add the Release". What the program says of it is held in
// `page/tests/missing_end.rs`; its side here is `pretendCore.ts`.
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
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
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
const ENDS = "stop_recording recognize history insert";

let stored = NOTHING_YET;
const show = async (workflow: Pretended) => {
  setOsType("macos");
  stored = workflow;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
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
  [...part.querySelectorAll("text")]
    .map((text) => text.textContent)
    .join(" | ");
const parts = (of: "box" | "state" | "place") =>
  [...picture().querySelectorAll(`svg [data-${of}]`)].filter((part) =>
    part.querySelector("text"),
  );
const said = (of: "box" | "state" | "place") => parts(of).map(textOf);
const marks = () => screen.getByTestId("workflow-marks");
const areas = () => [...marks().querySelectorAll("[data-missing]")];
const warned = () => marks().querySelectorAll("[data-warned]").length;

test("the state is there once, by the file's number, with the place of its end", async () => {
  await show(made([STARTS]));
  expect(said("state")).toEqual(["0", "1"]);
  expect(warned()).toBe(1);
  expect(said("box")).toEqual(["press Space | • start text recording"]);
  expect(said("place")).toEqual(["Missing end | release Space"]);
  expect(areas()).toHaveLength(1);
  expect(rawTextIn()).toEqual([]);
});

test("its place is no box: dashed, without a fill, without a way back to rest", async () => {
  await show(made([STARTS]));
  const [place] = parts("place");
  const frame = place.querySelector("rect")!;
  expect(frame.getAttribute("fill")).toBe("none");
  expect(frame.getAttribute("stroke-dasharray")).toBeTruthy();
  expect(place.querySelectorAll("circle, line")).toHaveLength(0);
  // The list below the picture has the boxes that are stored, and this is none.
  expect(document.body.textContent).not.toContain("release Space: ");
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
  expect(field.getByText("New box in state 1")).toBeTruthy();
  expect(field.getByText("Not saved yet")).toBeTruthy();
  expect(field.getByRole("combobox", { name: "Event" }).textContent).toBe(
    "let go",
  );
  expect(callsOf("editWorkflow")).toHaveLength(0);
});

test("with the release there it is gone, and the state keeps its number", async () => {
  await show(made([STARTS, [1, "release", "space", 0, ENDS]]));
  expect(said("state")).toEqual(["0", "1"]);
  expect(said("place")).toEqual([]);
  expect(areas()).toHaveLength(0);
  expect(warned()).toBe(0);
});
