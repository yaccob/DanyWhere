import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { WorkflowForeseen, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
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
const STARTS = "start_recording";
const ENDS = "stop_recording recognize history insert";

/** A recording while ⌃ Space is down, which two boxes lead on from. */
const HELD = made([
  [0, "press", "ctrl+space", 1, STARTS],
  [1, "release", "ctrl+space", 0, ENDS],
  [1, "time", "ctrl+space", 2],
  [2, "release", "ctrl+space", 0, ENDS],
]);
/** The same without the release that ends it: the program draws it. */
const LET_GO = made([
  [0, "press", "ctrl+space", 1, STARTS],
  [1, "time", "ctrl+space", 2],
  [2, "release", "ctrl+space", 0, ENDS],
]);

/** `view` with the release of each key that is down, as the program draws it
 * where nothing waits for it. */
const withReleases = (view: WorkflowView): WorkflowView => {
  const { states, transitions } = structuredClone(view.diagram);
  view.diagram.states.forEach(({ circle, held, main_keys }, from) =>
    held.forEach((keys, at) => {
      const known = transitions.some(
        (way) =>
          way.from === from &&
          way.on === "release" &&
          way.main_key === main_keys[at],
      );
      if (known) return;
      const to = states.push({
        circle,
        number: 9,
        held: held.filter((_, i) => i !== at),
        main_keys: main_keys.filter((_, i) => i !== at),
      } as WorkflowView["diagram"]["states"][number]);
      transitions.push({
        from,
        on: "release",
        keys,
        main_key: main_keys[at],
        modifiers: [],
        to: to - 1,
        exit: null,
        steps: [],
      });
    }),
  );
  return { ...view, diagram: { states, transitions, missing_ends: [] } };
};

const NOTHING: WorkflowForeseen = {
  told: { kind: "changed" },
  without_end: [],
  shared: [],
  handing_on: 0,
  pressed_at: 0,
};
let edits = 0;
const show = async (
  workflow: Pretended,
  foresees: WorkflowForeseen | string,
) => {
  setOsType("macos");
  edits = callsOf("editWorkflow").length;
  mockCommand("getWorkflowView", async () =>
    ok(withReleases(viewOf(workflow))),
  );
  mockCommand("getWorkflowEditing", async () => editingOf(workflow));
  mockCommand("checkWorkflowEdit", async () => null);
  mockCommand("foreseeWorkflowEdit", async () =>
    typeof foresees === "string" ? err(foresees) : ok(foresees),
  );
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: null }),
  );
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const field = () => within(screen.getByTestId("workflow-field"));
const textOf = (part: Element) =>
  [...part.querySelectorAll("text")]
    .map((text) => text.textContent)
    .join(" ")
    .replace(/\s+/g, " ")
    .trim();
/** Clicks the `n`th box that says `event`. */
const openBox = async (event: string, n = 0) => {
  const boxes = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-box]"),
  ].filter((one) => textOf(one).startsWith(event));
  const at = boxes[n].querySelector("rect")!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const button = (name: string) =>
  field().queryByRole("button", { name }) as HTMLButtonElement | null;
const changeKey = () =>
  field().queryAllByRole("button", { name: /Change Key/ }).length;
const said = (id: string) =>
  field().queryByTestId(id)?.textContent?.replace(/\s+/g, " ").trim() ?? null;
const releaseOf = (workflow: Pretended, from: number) =>
  workflow.exits.find((exit) => exit.from === from && exit.on === "release")!
    .id;

test("below the key stands before one changes it where it is let go of beside others", async () => {
  await show(HELD, {
    ...NOTHING,
    shared: [{ state: { circle: 1, number: null }, others: 7 }],
  });
  await openBox("press ⌃ Space");
  expect(said("key-shared-state")).toBe(
    "Other ways lead to state 1 too, 1 box in all. There the new key gets a release of its own.",
  );
  const press = HELD.exits.find((exit) => exit.on === "press")!.id;
  expect(callsOf("foreseeWorkflowEdit")).toContainEqual([
    DEFAULTS_SCOPE,
    { op: "change_key", exits: [press], keys: "" },
  ]);
  expect(rawTextIn()).toEqual([]);
});

test("the shared state has the one number the program names, also where the picture draws it again for other keys", async () => {
  const again = made([
    [0, "press", "f9", 1],
    [1, "press", "f8", 2],
    [1, "release", "f9", 3],
    [3, "press", "f8", 2],
    [2, "release", "f9", 3],
  ]);
  const shared = (number: number | null) => ({
    ...NOTHING,
    shared: [{ state: { circle: 2, number }, others: 1 }],
  });
  await show(again, shared(null));
  await openBox("press F8", 1);
  expect(said("key-shared-state")).toMatch(/lead to state 2 too/);
  cleanup();
  await show(again, shared(4));
  await openBox("press F8", 0);
  expect(said("key-shared-state")).toMatch(/lead to state 4 too/);
});

test("where no other key leads there, nothing is said of it", async () => {
  await show(HELD, NOTHING);
  await openBox("press ⌃ Space");
  expect(said("key-shared-state")).toBe(null);
  expect(said("key-handed-on")).toBe(null);
  expect(said("key-pressed-at")).toBe(null);
  expect(changeKey()).toBe(1);
});

test("boxes that let the key through are said, with how many", async () => {
  await show(HELD, { ...NOTHING, handing_on: 2 });
  await openBox("press ⌃ Space");
  expect(said("key-handed-on")).toBe(
    "Boxes behind it that let ⌃ Space through (2) then let the new key through.",
  );
  expect(rawTextIn()).toEqual([]);
});

test("the key of a release several presses lead to is changed at those, and why stands there", async () => {
  await show(HELD, { ...NOTHING, pressed_at: 15 });
  await openBox("release ⌃ Space");
  expect(said("key-pressed-at")).toBe(
    "This key is pressed in 15 places. Change it where it is pressed.",
  );
  expect(changeKey()).toBe(0);
  expect(rawTextIn()).toEqual([]);
});
