// DanyWhere: after a transition is deleted the workflow holds only what one gets
// to from rest (user, 2026-12-31: "alle Knoten gelöscht werden, die nur über
// diesen Übergang erreicht werden konnten"), so nothing is ever left behind.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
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
import { useSettingsStore } from "@/stores/settingsStore";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  triedBy,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import removals from "./testdata/removals.json";
import type { WorkflowEdit } from "./workflowEdits";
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

describe("what the program leaves of a file, as these tests pretend it", () => {
  // The program's own test reads the same table (`edit/tests.rs`).
  test.each(removals)("$name", ({ ways, deleted, left }) => {
    const workflow = made(
      ways.map((way): Way => {
        const [from, on, keys, to] = way.split(" ");
        return [Number(from), on, keys, Number(to)];
      }),
    );
    const ids = deleted.map(
      (way) => workflow.exits[waysOf(workflow).indexOf(way)].id,
    );
    const now = editedBy(workflow, {
      op: "several",
      edits: ids.map((exit) => ({ op: "remove_exit", exit })),
    });
    if (typeof now === "string") throw new Error(now);
    expect(waysOf(now)).toEqual(left);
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
  mockCommand("checkWorkflowEdit", async (_scope, edit) =>
    triedBy(stored, edit as unknown as WorkflowEdit),
  );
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
    // What goes along the program says and does; the page names what was pressed.
    const pressed = was.exits.filter(({ keys }) => keys === "f7");
    expect(callsOf("editWorkflow").map(([, edit]) => edit)).toEqual([
      {
        op: "several",
        edits: pressed.map(({ id }) => ({ op: "remove_exit", exit: id })),
      },
    ]);
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    await settle();
    expect(stored).toEqual(was);
  });

  test("a release that can't come any more goes along from a state that stays", async () => {
    await show(
      made([
        [0, "press", "f5", 1],
        [0, "press", "f7", 1],
        [1, "release", "f5", 0],
        [1, "release", "f7", 0, "cancel_recording"],
      ]),
    );
    const was = stored;
    await openPart("box", "press F7");
    expect(along()).toBe("also deletes 1 transition");
    await press(field().getByRole("button", { name: "Delete Transition" }));
    await settle();
    expect(waysOf(stored)).toEqual(["0 press f5 1", "1 release f5 0"]);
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

  test("the number is the program's: where it takes nothing along, none stands there", async () => {
    for (const answer of [ok([]), err("not-editable")]) {
      await show(made(TAPS), true);
      mockCommand("checkWorkflowEdit", async () => answer);
      await openPart("box", "tap F5");
      expect(along()).toBe(null);
      cleanup();
    }
  });

  test("the number is the one of the workflow as it is by then", async () => {
    await show(made(TAPS), true);
    await openPart("box", "tap F7");
    expect(along()).toBe("also deletes 1 state and 1 transition");
    // F9 takes the state behind it along by another way now.
    const another = editedBy(stored, {
      op: "add_exit",
      from: { circle: 2 },
      on: "press",
      keys: "f8",
      to: { circle: 4 },
      steps: [],
      like: null,
    });
    if (typeof another === "string") throw new Error(another);
    stored = another;
    await act(async () => {
      const { settings } = useSettingsStore.getState();
      useSettingsStore.setState({ settings: structuredClone(settings) });
    });
    await settle();
    await waitFor(() => expect(along()).toBe(null), { timeout: 60_000 });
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
