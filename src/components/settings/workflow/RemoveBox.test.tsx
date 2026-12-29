// DanyWhere: what the field at a box says of its removal before one presses
// it (user, 2026-12-28: "Remove" at the release that ended a recording left
// the box there and a recording no key ends). What comes of it the program
// says (`foresee_workflow_edit`); here its answers stand in for it, and what
// it answers its own tests hold (`page/tests/foreseen.rs`).
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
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
  stays: [],
  stays_to: [],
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
const said = (id: string) =>
  field().queryByTestId(id)?.textContent?.replace(/\s+/g, " ").trim() ?? null;
const releaseOf = (workflow: Pretended, from: number) =>
  workflow.exits.find((exit) => exit.from === from && exit.on === "release")!
    .id;

describe("a release whose box stays", () => {
  test("says so before the press, with the recording that goes on and the state without an end", async () => {
    const exit = releaseOf(HELD, 1);
    await show(HELD, {
      ...NOTHING,
      stays: [exit],
      without_end: [{ circle: 1, number: null }],
    });
    await openBox("release");
    expect(said("removal-stays")).toBe(
      "After “Delete Box” an empty release of the key stays in the diagram, which does nothing.",
    );
    expect(said("removal-leaves-no-end")).toContain(
      "After “Delete Box” no key ends the recording in state 1.",
    );
    expect(rawTextIn()).toEqual([]);
    expect(callsOf("editWorkflow").length).toBe(edits);
    await press(button("Delete Box")!);
    await settle();
    expect(callsOf("editWorkflow").slice(edits)).toEqual([
      [DEFAULTS_SCOPE, { op: "remove_exit", exit }],
    ]);
  });

  test("names a state that isn't in the picture yet by its number to come", async () => {
    await show(HELD, {
      ...NOTHING,
      stays: [releaseOf(HELD, 2)],
      without_end: [{ circle: 2, number: 8 }],
    });
    await openBox("release", 1);
    expect(said("removal-leaves-no-end")).toContain("in state 8.");
  });

  test("where another key still ends the recording warns of nothing", async () => {
    await show(HELD, { ...NOTHING, stays: [releaseOf(HELD, 1)] });
    await openBox("release");
    expect(said("removal-stays")).not.toBe(null);
    expect(said("removal-leaves-no-end")).toBe(null);
  });
});

describe("a box that goes", () => {
  test("is removed as before, and what goes along is said first", async () => {
    await show(HELD, {
      ...NOTHING,
      told: {
        kind: "removed_with",
        circles: [2],
        exits: [releaseOf(HELD, 2)],
        by_command: { circles: [], exits: [] },
      },
    });
    await openBox("hold");
    expect(button("Delete Box") === null).toBe(false);
    expect(said("removal-goes-along")).toContain("state 2");
    expect(said("removal-stays")).toBe(null);
  });

  test("with nothing to say, or refused beforehand, has its button alone", async () => {
    for (const answer of [NOTHING, "layer-not-found"]) {
      cleanup();
      await show(HELD, answer);
      await openBox("hold");
      expect(button("Delete Box") === null).toBe(false);
      for (const id of [
        "removal-stays",
        "removal-goes-along",
        "removal-leaves-picture",
        "removal-leaves-no-end",
      ])
        expect(said(id)).toBe(null);
    }
  });
});

test("a release that does nothing says why its box stands there, and leads to the form of the box that is missing", async () => {
  await show(LET_GO, NOTHING);
  await openBox("release");
  expect(field().getByTestId("workflow-box").textContent).toContain(
    "Here the key only goes up, and nothing else happens. The box stays, since every release of a key is drawn.",
  );
  await press(button("Add the Release")!);
  await settle();
  expect(screen.getByTestId("workflow-field").getAttribute("aria-label")).toBe(
    "New box in state 1",
  );
  expect(field().getByRole("combobox", { name: "Event" }).textContent).toBe(
    "let go",
  );
  expect(rawTextIn()).toEqual([]);
  // Its key and its event are all that is filled in.
  expect(button("Add")!.disabled).toBe(true);
  expect(said("workflow-still-missing")).toBe("Still to choose: “Leads to”.");
  expect(callsOf("editWorkflow").length).toBe(edits);
  await press(field().getByRole("combobox", { name: "Leads to" }));
  await press(screen.getByRole("option", { name: /^a new state/ }));
  await press(button("Add")!);
  await settle();
  const [, edit] = callsOf("editWorkflow").slice(edits)[0] as [
    unknown,
    WorkflowEdit,
  ];
  expect(JSON.stringify(edit)).toContain(
    '"from":{"circle":1},"on":"release","keys":"ctrl+space"',
  );
});
