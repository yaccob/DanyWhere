// DanyWhere: a state two ways come to, one with a recording and one without, is
// drawn twice, and what a new transition can do there goes by the one clicked.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { ADD_ACTION, doesNow, inActions, LEADS, TYPED } from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import rules from "../../../../src-tauri/crates/danywhere-core/src/workflow/workflow-rules.json";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(() => {
  cleanup();
  localStorage.clear();
});

type Way = [from: number, on: string, keys: string, to: number, does?: string];
const ENDS = "stop_recording recognize history insert";
const SPOKEN =
  "stop_recording recognize post_process_with_instruction history insert";
/** Two ways lead from 2 to 4: F6 tapped, which starts a recording, and F8 going
 * down, which starts none before it is let go of. With F8 down, 4 is the first
 * way's; without it, 7 in the picture, the recording runs. */
const twoWays = (starts: string, ends: string): Way[] => [
  [0, "press", "f5", 1],
  [1, "release", "f5", 2],
  [2, "press", "f8", 4],
  [4, "release", "f8", 5, starts],
  [2, "press", "f6", 3],
  [3, "release", "f6", 4, starts],
  [5, "press", "f7", 6],
  [6, "release", "f7", 0, ends],
];
/** The state as it is drawn: with F8 down, and without a key down. */
const [WITHOUT_RECORDING, WITH_RECORDING] = [4, 7];

let stored: Pretended = NOTHING_YET;
const show = async (ways: Way[], compact: boolean) => {
  setOsType("macos");
  const made = editedBy(NOTHING_YET, {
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
  if (typeof made === "string") throw new Error(made);
  stored = made;
  localStorage.setItem("danywhere.workflow.compact", String(compact));
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async () => ok([]));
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

const circles = () => [
  ...screen
    .getByTestId("workflow-picture")
    .querySelectorAll("svg [data-state]"),
];
const field = () => within(screen.getByTestId("workflow-field"));
/** The form of a new transition at the state drawn as `number`. */
const addAt = async (number: number) => {
  const at = circles()
    .find((one) => one.textContent?.trim() === String(number))!
    .querySelector("circle")!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
  await press(field().getByRole("button", { name: "Add a Transition" }));
  await settle();
};
const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;
const adding = () => inActions().getByRole("combobox", { name: ADD_ACTION });
/** What the list of actions lets one choose. */
const offered = async () => {
  await press(adding());
  const can = screen
    .getAllByRole("option")
    .filter((one) => one.getAttribute("aria-disabled") !== "true")
    .map(labelOf);
  await press(adding());
  return can;
};
const choose = async (list: HTMLElement, label: string) => {
  await press(list);
  await press(
    screen.getAllByRole("option").find((one) => labelOf(one) === label)!,
  );
  await settle();
};

const STARTS = ["start text recording", "start instruction recording"];

describe.each([
  ["whole", false],
  ["compact", true],
])("in the %s picture", (_, compact) => {
  test("the state is drawn once with the text recording and once without", async () => {
    await show(twoWays("start_recording", ENDS), compact);
    await addAt(WITH_RECORDING);
    const inRecording = await offered();
    expect(inRecording).toEqual(
      expect.arrayContaining([
        "finish text recording, insert",
        "finish text recording, post-process, insert",
        "discard text recording",
      ]),
    );
    for (const one of STARTS) expect(inRecording).not.toContain(one);
  });

  test("with an instruction recording it is that one", async () => {
    await show(twoWays("start_instruction", SPOKEN), compact);
    await addAt(WITH_RECORDING);
    const inRecording = await offered();
    expect(inRecording).toContain(
      "finish instruction recording, post-process, insert",
    );
    expect(inRecording).toContain("discard the recording");
    for (const one of STARTS) expect(inRecording).not.toContain(one);
  });

  test("with the same keys down on both ways it is drawn once for each", async () => {
    const [start, down, , , ...rest] = twoWays("start_recording", ENDS);
    await show(
      [start, down, ...rest, [2, "press", "f9", 7], [7, "release", "f9", 4]],
      compact,
    );
    await addAt(4);
    const one = await offered();
    await press(field().getByRole("button", { name: "Cancel" }));
    await addAt(8);
    const other = await offered();
    const [before, inRecording] = one.includes(STARTS[0])
      ? [one, other]
      : [other, one];
    expect(before).toEqual(expect.arrayContaining(STARTS));
    expect(inRecording).toContain("finish text recording, insert");
    expect(inRecording).not.toContain(STARTS[0]);
  });
});

// With F8 down one is in the middle of a tap, a state the compact picture hides.
test("with the key down that begins no recording before it goes up, one can only begin", async () => {
  await show(twoWays("start_recording", ENDS), false);
  await addAt(WITHOUT_RECORDING);
  const before = await offered();
  expect(before).toEqual(expect.arrayContaining(STARTS));
  expect(before.filter((one) => /finish|discard/.test(one))).toEqual([]);
});

test("an instruction recording isn't there before it begins either", async () => {
  await show(twoWays("start_instruction", SPOKEN), false);
  await addAt(WITHOUT_RECORDING);
  const before = await offered();
  expect(before).toEqual(expect.arrayContaining(STARTS));
  expect(before.filter((one) => /finish|discard/.test(one))).toEqual([]);
});

test("the form says that it is the same state, and what tells the two apart", async () => {
  await show(twoWays("start_recording", ENDS), false);
  await addAt(WITH_RECORDING);
  expect(field().getByTestId("workflow-same-state").textContent).toBe(
    "The same state as 4, but here: text recording runs, no key held. A new transition is added in each of these places where its trigger is possible.",
  );
  await press(field().getByRole("button", { name: "Cancel" }));
  await addAt(WITHOUT_RECORDING);
  expect(field().getByTestId("workflow-same-state").textContent).toBe(
    "The same state as 7, but here: no recording runs, held: F8. A new transition is added in each of these places where its trigger is possible.",
  );
  await press(field().getByRole("button", { name: "Cancel" }));
  await addAt(2);
  expect(field().queryByTestId("workflow-same-state") === null).toBe(true);
});

/** What the list named `name` lets one choose. */
const inList = async (name: string) => {
  const list = field().getByRole("combobox", { name });
  await press(list);
  const all = screen.getAllByRole("option");
  const can = all.filter((one) => one.getAttribute("aria-disabled") !== "true");
  const labels = can.map(labelOf);
  await press(list);
  return labels;
};

test("a key held on one way alone is let go of or held only where it is down", async () => {
  await show(twoWays("start_recording", ENDS), false);
  await addAt(WITHOUT_RECORDING);
  expect(await inList("Event")).toEqual([
    "tap",
    "press down",
    "hold",
    "let go",
  ]);
  await choose(field().getByRole("combobox", { name: "Event" }), "let go");
  expect(await inList("Key")).toEqual(["F8"]);
  await press(field().getByRole("button", { name: "Cancel" }));
  await addAt(WITH_RECORDING);
  expect(await inList("Event")).toEqual(["tap", "press down"]);
});

test("a transition added at one of them stands at both only where its key can do that at both", async () => {
  const boxes = (event: string) =>
    [
      ...screen
        .getByTestId("workflow-picture")
        .querySelectorAll("svg [data-box]"),
    ].filter((one) => drawnTexts(one)[0]?.textContent === event).length;
  const add = async (key: string | null, event: string) => {
    await show(
      twoWays("start_recording", ENDS).filter(
        ([from, on]) => from !== 4 || on !== "release",
      ),
      false,
    );
    await addAt(WITHOUT_RECORDING);
    expect(field().getByTestId("workflow-same-state").textContent).toMatch(
      / A new transition is added in each of these places where its trigger is possible\.$/,
    );
    await choose(field().getByRole("combobox", { name: "Event" }), event);
    if (key) {
      await press(field().getByRole("button", { name: /Key/ }));
      await pressKeys(key);
    } else await choose(field().getByRole("combobox", { name: "Key" }), "F8");
    await press(field().getByRole("combobox", { name: LEADS }));
    await press(screen.getAllByRole("option")[0]);
    await press(field().getByRole("button", { name: "Add" }));
    await settle();
  };
  await add("F9", "press down");
  expect(boxes("press F9")).toBe(2);
  cleanup();
  await add(null, "let go");
  expect(boxes("release F8")).toBe(1);
});

test("so it is where the state has no transition for its release yet", async () => {
  // F8 held records, F9 tapped leads there without a recording.
  await show(
    [
      [0, "press", "f8", 1, "start_recording"],
      [0, "press", "f9", 2],
      [2, "release", "f9", 1],
      [1, "press", "f7", 0, ENDS],
    ],
    false,
  );
  await addAt(1);
  expect(await inList("Event")).toContain("let go");
  await press(field().getByRole("button", { name: "Cancel" }));
  await addAt(3);
  expect(await inList("Event")).toEqual(["tap", "press down"]);
});

test("a transition may lead to every state, whatever is recorded there", async () => {
  await show(twoWays("start_recording", ENDS), false);
  await addAt(WITH_RECORDING);
  await press(field().getByRole("combobox", { name: LEADS }));
  const all = screen.getAllByRole("option").map(labelOf);
  // Rest and a new state, then the six there are; the one drawn twice is one.
  expect(all).toHaveLength(8);
});

test("the end added at the state with the recording is stored as it was chosen", async () => {
  await show(twoWays("start_recording", ENDS), false);
  const before = stored.exits;
  await addAt(WITH_RECORDING);
  await press(field().getByRole("button", { name: /Key/ }));
  await pressKeys("F9");
  await choose(field().getByRole("combobox", { name: "Event" }), "press down");
  await choose(adding(), "finish text recording, insert");
  await press(field().getByRole("combobox", { name: LEADS }));
  await press(screen.getAllByRole("option")[0]);
  await press(field().getByRole("button", { name: "Add" }));
  await settle();
  const [added, ...more] = stored.exits.filter(
    ({ id }) => !before.some((one) => one.id === id),
  );
  expect(more).toEqual([]);
  expect(added).toMatchObject({ from: 4, on: "press", keys: "f9", to: 0 });
  expect((added.steps as { do: string }[]).map((one) => one.do)).toEqual(
    ENDS.split(" "),
  );
  expect(stored.exits).toHaveLength(before.length + 1);
  // It stands at both, and the one that opens is at the state clicked.
  const text = document.body.textContent!;
  expect(/Transition \d+ of \d+ from state (\d+)/i.exec(text)?.[1]).toBe(
    String(WITH_RECORDING),
  );
});

test.each([
  ["whole", false, ["press down F9", "let go F9"]],
  ["compact", true, ["tap F9"]],
])(
  "a tap does what it does as its key goes up, in the %s picture",
  async (_, compact, drawn) => {
    await show(
      [
        [0, "press", "f5", 1],
        [1, "release", "f5", 2, "start_recording"],
      ],
      compact,
    );
    await addAt(2);
    await press(field().getByRole("button", { name: /Key/ }));
    await pressKeys("F9");
    const event = () => field().getByRole("combobox", { name: "Event" });
    await choose(event(), "tap");
    // One list, of all that can be done with the recording that runs.
    expect(field().getAllByTestId("box-steps")).toHaveLength(1);
    const can = await offered();
    expect(can).toEqual(
      expect.arrayContaining([
        `finish text recording, insert, ${TYPED}`,
        `finish text recording, post-process, insert, ${TYPED}`,
        "discard text recording",
      ]),
    );
    for (const one of STARTS) expect(can).not.toContain(one);
    await choose(adding(), `finish text recording, insert, ${TYPED}`);
    // What is chosen stays, whichever of the two one means.
    const chosen = doesNow();
    for (const on of ["press down", "tap"]) {
      await choose(event(), on);
      expect(field().getAllByTestId("box-steps")).toHaveLength(1);
      expect(doesNow()).toBe(chosen);
    }
    await press(field().getByRole("combobox", { name: LEADS }));
    await press(screen.getAllByRole("option")[0]);
    await press(field().getByRole("button", { name: "Add" }));
    await settle();
    const added = stored.exits
      .filter(({ keys }) => keys === "f9")
      .map(({ on, steps }) => [
        on,
        (steps as { do: string }[]).map((one) => one.do).join(" "),
      ]);
    expect(added).toEqual([
      ["press", ""],
      ["release", `${ENDS} append_typed`],
    ]);
    expect(rules.editor.tap.steps_at).toBe("release");
    const boxes = [
      ...screen
        .getByTestId("workflow-picture")
        .querySelectorAll("svg [data-box]"),
    ].map((box) => box.textContent!);
    expect(boxes.filter((text) => text.includes("F9"))).toHaveLength(
      drawn.length,
    );
  },
);
