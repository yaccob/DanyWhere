// DanyWhere: whatever changes more than what one clicked says so on a button
// before it does (user, 2026-12-29: nothing goes by itself): "Add" at a new
// box, ⌫ on a box of the picture and the removal of an entry the picture
// doesn't show. Where nothing else goes each stays one press. The program's
// side is `pretendCore.ts`; that a second press of a key goes once its release
// is there is the program's own rule (`edit/taken_away.rs`, `never_again`) and
// told here as it tells it.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { EditableExit } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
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
const exitOf = (
  id: string,
  [from, on, keys, to, does = ""]: Way,
): EditableExit =>
  ({
    id,
    from,
    on,
    keys,
    ms: null,
    to,
    steps: does
      .split(" ")
      .filter(Boolean)
      .map((action) => ({ do: action })),
    pieces: null,
    end: does.includes("stop_recording") ? `own ${id}` : null,
    phase: "text",
    entry: null,
  }) as EditableExit;

let stored = NOTHING_YET;
/** `workflow` with `unseen`, entries the picture doesn't show; once a change
 * adds a box, the program takes `never` away with it. */
const show = async (
  workflow: Pretended,
  {
    unseen = [],
    never = [],
  }: { unseen?: EditableExit[]; never?: string[] } = {},
) => {
  setOsType("macos");
  stored = { ...workflow, exits: [...workflow.exits, ...unseen] };
  const hidden = new Set(unseen.map(({ id }) => id));
  const adds = (edit: WorkflowEdit): boolean =>
    edit.op === "several" ? edit.edits.some(adds) : edit.op === "add_exit";
  const gone = (edit: WorkflowEdit) => (adds(edit) ? never : []);
  mockCommand("getWorkflowView", async () =>
    ok(
      viewOf({
        ...stored,
        exits: stored.exits.filter(({ id }) => !hidden.has(id)),
      }),
    ),
  );
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async () => null);
  mockCommand("foreseeWorkflowEdit", async (_scope, asked) => {
    const edit = asked as unknown as WorkflowEdit;
    const foreseen = foreseenBy(stored, edit);
    const exits = gone(edit);
    if (foreseen.status === "ok" && exits.length > 0)
      foreseen.data.told = {
        kind: "removed_with",
        circles: [],
        exits,
        by_command: { circles: [], exits: [] },
      };
    return foreseen;
  });
  mockCommand("editWorkflow", async (_scope, made) => {
    const edit = made as unknown as WorkflowEdit;
    const next = editedBy(stored, edit);
    if (typeof next === "string") return err(next);
    const out = gone(edit);
    stored = {
      ...next,
      exits: next.exits.filter(({ id }) => !out.includes(id)),
    };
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
const field = () => within(screen.getByTestId("workflow-field"));
const button = (name: string | RegExp) => field().getByRole("button", { name });
const noButton = (name: string | RegExp) =>
  field().queryByRole("button", { name }) === null;
const edits = () => callsOf("editWorkflow").length;
const ids = () => stored.exits.map(({ id }) => id);
const openState = async (number: number) => {
  const at = [...picture().querySelectorAll("svg [data-state]")]
    .find((one) => one.textContent?.trim() === String(number))!
    .querySelector("circle")!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const key = async (name: string) => {
  await act(async () => {
    const on = document.activeElement ?? document.body;
    fireEvent.keyDown(on, { key: name });
    fireEvent.keyUp(document.activeElement ?? document.body, { key: name });
  });
  await settle();
};
const leadTo = async (option: string) => {
  await press(field().getByRole("combobox", { name: /leads to$/i }));
  const all = screen.getAllByRole("option");
  await press(
    all.find(
      (one) =>
        document.getElementById(`${one.id}-label`)!.textContent === option,
    )!,
  );
  await settle();
};

/** Space starts a recording and, pressed once more, ends it; nothing says yet
 * what its release does. */
const HELD = made([[0, "press", "space", 1, "start_recording"]]);
const AGAIN = exitOf("again", [1, "press", "space", 0, ENDS]);
const beginRelease = async () => {
  await openState(1);
  await press(button("Add the Release"));
  await leadTo("a new state");
};

test("“Add” with which another box goes says so on the button first", async () => {
  await show(HELD, { unseen: [AGAIN], never: ["again"] });
  await beginRelease();
  await press(button("Add"));
  await settle();
  expect(edits()).toBe(0);
  expect(ids()).toContain("again");
  const all = button(/^Add; This Goes with It: “press Space” in state 1$/);
  // The short one, which would say less, is away as long as that one is there.
  expect(noButton("Add")).toBe(true);
  expect(rawTextIn()).toEqual([]);
  await press(all);
  await settle();
  expect(edits()).toBe(1);
  expect(ids()).not.toContain("again");
  expect(stored.exits.map(({ on }) => on).sort()).toEqual(["press", "release"]);
});

test("Escape leaves the question, and the new box stays as it was filled in", async () => {
  await show(HELD, { unseen: [AGAIN], never: ["again"] });
  await beginRelease();
  await press(button("Add"));
  await settle();
  await key("Escape");
  expect(edits()).toBe(0);
  expect(noButton(/This Goes with It/)).toBe(true);
  expect(button("Add")).toBeTruthy();
  expect(
    field().getByRole("combobox", { name: /leads to$/i }).textContent,
  ).toContain("a new state");
});

test("another choice in the form takes the question back", async () => {
  await show(HELD, { unseen: [AGAIN], never: ["again"] });
  await beginRelease();
  await press(button("Add"));
  await settle();
  await leadTo("state 1");
  expect(noButton(/This Goes with It/)).toBe(true);
  expect(button("Add")).toBeTruthy();
  expect(edits()).toBe(0);
});

test("“Add” with which nothing goes stays one press", async () => {
  await show(HELD);
  await beginRelease();
  await press(button("Add"));
  await settle();
  expect(edits()).toBe(1);
  expect(stored.exits).toHaveLength(2);
});

/** ⌥ Space into state 2, where the space bar tapped starts a recording. */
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

for (const name of ["Backspace", "Delete"])
  test(`${name} on a box with which others go opens its form, which says so`, async () => {
    await show(PLAN);
    await act(async () => picture().focus());
    await key("ArrowRight");
    expect(screen.getByTestId("workflow-stand").textContent).toStartWith(
      "Press Option+Space: ",
    );
    await key(name);
    expect(edits()).toBe(0);
    expect(stored.exits).toHaveLength(8);
    expect(
      screen.getByTestId("workflow-field").getAttribute("aria-label"),
    ).toBe("“press ⌥ Space” in rest (0)");
    expect(field().getByTestId("removal-goes-along").textContent).toContain(
      "“Delete Box” also removes: ",
    );
    await press(button("Delete Box"));
    await settle();
    expect(edits()).toBe(1);
    expect(stored.exits).toHaveLength(0);
  });

test("Delete on a box with which nothing goes takes it away at once", async () => {
  await show(
    made([
      [0, "press", "alt+space", 1],
      [1, "release", "alt+space", 2],
      [2, "press", "alt+space", 3],
      [3, "release", "alt+space", 0],
    ]),
  );
  await act(async () => picture().focus());
  for (const _ of [1, 2, 3, 4, 5]) await key("ArrowRight");
  expect(screen.getByTestId("workflow-stand").textContent).toMatch(
    /^Press Option\+Space: .* in state 2\.$/,
  );
  await key("Delete");
  expect(edits()).toBe(1);
  // Its press and the release that belongs to it.
  expect(stored.exits).toHaveLength(2);
  expect(screen.queryByTestId("workflow-field") === null).toBe(true);
});

/** F12 at state 5, which the picture doesn't show, and what only it leads to. */
const F12 = exitOf("f12", [5, "press", "f12", 9]);
const AFTER = exitOf("after", [9, "release", "f12", 0, ENDS]);
const REMOVES = "Remove “press F12”";

test("the removal of an entry the picture doesn't show names what goes with it", async () => {
  await show(PLAN, { unseen: [F12, AFTER] });
  await openState(5);
  await press(button(REMOVES));
  await settle();
  expect(edits()).toBe(0);
  const all = button(/^Remove “press F12”; This Goes with It: .*release F12/);
  expect(noButton(REMOVES)).toBe(true);
  expect(rawTextIn()).toEqual([]);
  await press(all);
  await settle();
  expect(edits()).toBe(1);
  expect(ids()).not.toContain("f12");
  expect(ids()).not.toContain("after");
  expect(stored.exits).toHaveLength(8);
});

test("the removal of an entry the picture doesn't show, alone, stays one press", async () => {
  await show(PLAN, { unseen: [{ ...F12, to: 5 }] });
  await openState(5);
  await press(button(REMOVES));
  await settle();
  expect(edits()).toBe(1);
  expect(stored.exits).toHaveLength(8);
});
