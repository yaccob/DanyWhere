// DanyWhere: after a transition is deleted the workflow holds only what one gets
// to from rest (user, 2026-12-31: "alle Knoten gelöscht werden, die nur über
// diesen Übergang erreicht werden konnten"), so nothing is ever left behind.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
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
import { LEADS } from "@/test/keyForm";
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
import { removal, type WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(() => {
  cleanup();
  localStorage.clear();
});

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
const waysOf = ({ exits }: Pretended) =>
  exits.map(({ from, on, keys, to }) => `${from} ${on} ${keys} ${to}`);

describe("what is left, by the file alone", () => {
  const FIRST: Way = [0, "press", "f5", 1];
  const SECOND: Way = [1, "press", "f6", 2];
  /** What is left of `ways` without `deleted`. */
  const without = (deleted: string, ways: Way[]) => {
    const workflow = made(ways);
    const { id } = workflow.exits[waysOf(workflow).indexOf(deleted)];
    const left = editedBy(workflow, removal(editingOf(workflow), [id]).edit);
    if (typeof left === "string") throw new Error(left);
    return waysOf(left);
  };

  test("where it was the only way, all behind it goes", () => {
    expect(
      without("0 press f5 1", [FIRST, SECOND, [2, "press", "f7", 0]]),
    ).toEqual([]);
  });

  test("where another way leads there, only the transition goes", () => {
    const OTHER: Way = [0, "press", "f9", 1];
    expect(without("0 press f5 1", [FIRST, OTHER, SECOND])).toEqual([
      "0 press f9 1",
      "1 press f6 2",
    ]);
  });

  test("a command from outside is such a way too", () => {
    const COMMAND: Way = [0, "command", "toggle", 1];
    expect(without("0 press f5 1", [FIRST, COMMAND, SECOND])).toEqual([
      "0 command toggle 1",
      "1 press f6 2",
    ]);
  });

  // No picture shows such a state: no key leads there, and none out of it.
  test("a command from outside keeps no state that nothing leads out of", () => {
    const UP: Way = [1, "release", "f5", 0];
    const COMMAND: Way = [1, "command", "toggle", 2];
    expect(
      without("2 release f5 0", [FIRST, UP, COMMAND, [2, "release", "f5", 0]]),
    ).toEqual(["0 press f5 1", "1 release f5 0"]);
  });

  test("who dictates by commands alone keeps them", () => {
    const BY_COMMAND: Way[] = [
      [0, "command", "toggle", 2],
      [2, "command", "toggle", 0],
    ];
    expect(
      without("0 press f5 1", [FIRST, [1, "release", "f5", 0], ...BY_COMMAND]),
    ).toEqual(["0 command toggle 2", "2 command toggle 0"]);
  });

  test("a loop behind it keeps nothing, though each state in it is led to", () => {
    expect(
      without("0 press f5 1", [FIRST, SECOND, [2, "press", "f7", 1]]),
    ).toEqual([]);
  });

  test("the state in which a key is held goes with the press before it", () => {
    expect(
      without("1 press f6 2", [
        FIRST,
        SECOND,
        [2, "time", "f6", 3],
        [3, "release", "f6", 0],
      ]),
    ).toEqual(["0 press f5 1"]);
  });

  test("what was loose before goes too, and rest stays", () => {
    expect(
      without("1 press f6 2", [
        FIRST,
        SECOND,
        [7, "press", "f7", 8],
        [8, "press", "f8", 0],
      ]),
    ).toEqual(["0 press f5 1"]);
  });
});

/** F5 tapped leads to state 2, F7 tapped from there to state 4, and F9 tapped
 * back to rest. */
const TAPS: Way[] = [
  [0, "press", "f5", 1],
  [1, "release", "f5", 2],
  [2, "press", "f7", 3],
  [3, "release", "f7", 4],
  [4, "press", "f9", 5],
  [5, "release", "f9", 0],
];

let stored = NOTHING_YET;
const show = async (workflow: Pretended, compact = false) => {
  setOsType("macos");
  stored = workflow;
  localStorage.setItem("danywhere.workflow.compact", String(compact));
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async () => null);
  mockCommand("editWorkflow", async (_scope, edit) => {
    const was = stored;
    const next =
      (edit as { back?: Pretended }).back ??
      editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" as const },
      undo: { back: was } as never,
    });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
};
const field = () => within(screen.getByTestId("workflow-field"));
const openPart = async (kind: "box" | "state", text: string) => {
  const at = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll(`svg [data-${kind}]`),
  ]
    .find((one) => drawnTexts(one)[0]?.textContent?.trim() === text)!
    .querySelector("rect, circle")!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const along = () =>
  field().queryByTestId("removal-goes-along")?.textContent ?? null;

describe("on the page", () => {
  test("the button says what goes along; one change takes it, and one Undo brings it back, names too", async () => {
    await show(
      { ...made(TAPS), names: [{ circle: 4, name: "Numbers" }] },
      true,
    );
    const was = stored;
    await openPart("box", "tap F7");
    expect(along()).toBe("also deletes 1 state and 1 transition");
    expect(rawTextIn()).toEqual([]);
    await press(field().getByRole("button", { name: "Delete Transition" }));
    await settle();
    expect(waysOf(stored)).toEqual(["0 press f5 1", "1 release f5 2"]);
    expect(stored.names).toEqual([]);
    expect(callsOf("editWorkflow").length).toBe(1);
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    await settle();
    expect(stored).toEqual(was);
  });

  test("in either diagram the button counts what one sees go", async () => {
    const drawn = () => {
      const at = screen.getByTestId("workflow-picture");
      const boxes = [...at.querySelectorAll("svg [data-box]")];
      return {
        // Rest may stand there twice, where it begins and where one is again.
        states: new Set(
          [...at.querySelectorAll("svg [data-state]")].map(
            (one) => one.textContent,
          ),
        ).size,
        boxes: boxes.filter((box) => box.querySelector("text")).length,
      };
    };
    const seen: string[] = [];
    for (const [compact, box] of [
      [true, "tap F7"],
      [false, "press F7"],
    ] as const) {
      await show(made(TAPS), compact);
      const before = drawn();
      await openPart("box", box);
      const says = along()!;
      await press(field().getByRole("button", { name: "Delete Transition" }));
      await settle();
      const now = drawn();
      expect(says.match(/\d+/g)!.map(Number)).toEqual([
        before.states - now.states,
        before.boxes - now.boxes - 1,
      ]);
      seen.push(says);
      cleanup();
    }
    expect(seen).toEqual([
      "also deletes 1 state and 1 transition",
      "also deletes 3 states and 3 transitions",
    ]);
  });

  test("where the transition goes alone the button says nothing", async () => {
    await show(made(TAPS), true);
    await openPart("box", "tap F9");
    expect(along()).toBe(null);
  });

  test("a command from outside takes along what only it leads to", async () => {
    await show(
      made([...TAPS, [0, "command", "toggle", 6], [6, "press", "f8", 0]]),
    );
    await openPart("state", "0");
    await press(
      field().getByRole("button", { name: /^Commands from outside/ }),
    );
    await settle();
    expect(along()).toBe("also deletes 1 state and 1 transition");
    await press(
      field().getByRole("button", { name: /^Remove .*--toggle-transcription/ }),
    );
    await settle();
    expect(waysOf(stored)).toEqual(waysOf(made(TAPS)));
  });

  test("another target deletes nothing: the old branch stays", async () => {
    await show(made(TAPS), true);
    await openPart("box", "tap F7");
    await press(field().getByRole("combobox", { name: LEADS }));
    await press(screen.getByRole("option", { name: /^rest/ }));
    await settle();
    expect(waysOf(stored)).toEqual(
      waysOf(made(TAPS)).map((way) =>
        way === "3 release f7 4" ? "3 release f7 0" : way,
      ),
    );
  });
});
