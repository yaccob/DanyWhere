// DanyWhere: the compact diagram in the page: a key tapped or held stands there
// as one, and its form changes the entries behind it together, which stay apart
// in the file.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/diagram/taps/cases.json";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import {
  actionsPart,
  ADD_ACTION,
  doesNow,
  inActions,
  LEADS,
  ONLY_LEADS,
} from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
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

const ENDS = "stop_recording recognize post_process history insert send_key";
/** F6 tapped starts a recording that F7, tapped, ends; held it records until it
 * is let go of. F8 tapped does nothing yet. */
const WAYS: Way[] = [
  [0, "press", "f6", 1],
  [1, "release", "f6", 2, "start_recording"],
  [1, "time", "f6", 3, "start_recording"],
  [3, "release", "f6", 0, ENDS],
  [2, "press", "f7", 4],
  [4, "release", "f7", 0, ENDS],
  [2, "press", "f8", 5],
  [5, "release", "f8", 2],
];
const SPLIT = [
  "hold F6",
  "press F6",
  "press F7",
  "press F8",
  "release F6",
  "release F6",
  "release F7",
  "release F8",
];
const WHOLE = ["hold F6", "release F6", "tap F6", "tap F7", "tap F8"];

let stored = NOTHING_YET;
const show = async (workflow: Pretended, compact: boolean) => {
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
const ways = () =>
  stored.exits
    .map(({ from, on, keys, to, steps }) =>
      [
        from,
        on,
        keys,
        to,
        ...(steps as { do: string }[]).map((one) => one.do),
      ].join(" "),
    )
    .sort();
/** The ways that went and the ones that came since `was`. */
const since = (was: string[]) => ({
  went: was.filter((way) => !ways().includes(way)),
  came: ways().filter((way) => !was.includes(way)),
});

const boxes = () =>
  [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-box]"),
  ].flatMap((at) => {
    const event = at.querySelector("text")?.textContent;
    return event ? [{ at, event: event.replace(/\s+/g, " ").trim() }] : [];
  });
const drawnNow = () =>
  boxes()
    .map(({ event }) => event)
    .sort();
const point = async (at: Element) => {
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const openBox = (event: string) =>
  point(
    boxes()
      .find((one) => one.event === event)!
      .at.querySelector("rect")!,
  );
const openState = (number: number) =>
  point(
    [
      ...screen
        .getByTestId("workflow-picture")
        .querySelectorAll("svg [data-state]"),
    ]
      .find((one) => one.textContent?.trim() === String(number))!
      .querySelector("circle")!,
  );
const field = () => screen.getByTestId("workflow-field");
const button = (name: string | RegExp) =>
  within(field()).getByRole("button", { name });
const list = (name: string | RegExp) =>
  within(field()).getByRole("combobox", { name });
const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;
const pick = async (from: HTMLElement, option: RegExp) => {
  await press(from);
  const all = screen.getAllByRole("option");
  const one = all.find((each) => option.test(labelOf(each)));
  if (!one) throw new Error(`no ${option} in ${all.map(labelOf).join("; ")}`);
  await press(one);
  await settle();
};
const undo = async () => {
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  await settle();
};
const turn = async () => {
  await press(screen.getByRole("button", { name: "Compact View" }));
  await settle();
};
const changeKey = async (key: string) => {
  await press(button(/^Change Key/));
  await pressKeys(key);
  await settle();
};

describe("the switch", () => {
  test("draws a key tapped or held as one and back, is remembered, and changes nothing in the file", async () => {
    await show(made(WAYS), false);
    const before = JSON.stringify(stored);
    expect(drawnNow()).toEqual(SPLIT);
    await turn();
    expect(drawnNow()).toEqual(WHOLE);
    expect(localStorage.getItem("danywhere.workflow.compact")).toBe("true");
    await turn();
    expect(drawnNow()).toEqual(SPLIT);
    expect(JSON.stringify(stored)).toBe(before);
    expect(callsOf("editWorkflow")).toEqual([]);
  });

  test("the form open stays at the entry it is for", async () => {
    await show(made(WAYS), false);
    for (const half of ["press F7", "release F7"]) {
      await openBox(half);
      await turn();
      expect(field().getAttribute("aria-label")).toContain("tap F7");
      const does = doesNow();
      expect(does).not.toBe(ONLY_LEADS);
      // Back at the release, whose actions the form showed.
      await turn();
      expect(field().getAttribute("aria-label")).toContain("release F7");
      expect(doesNow()).toBe(does);
    }
  });
});

describe("the form of a key that is tapped", () => {
  test("another key goes for the press and the release, and one Undo takes both back", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F7");
    await changeKey("F9");
    expect(since(was)).toEqual({
      went: ["2 press f7 4", `4 release f7 0 ${ENDS}`],
      came: ["2 press f9 4", `4 release f9 0 ${ENDS}`],
    });
    expect(field().getAttribute("aria-label")).toContain("tap F9");
    await undo();
    expect(ways()).toEqual(was);
  });

  test("beside a hold the key they share goes for all three", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F6");
    await changeKey("F9");
    expect(since(was).came).toEqual([
      "0 press f9 1",
      "1 release f9 2 start_recording",
      "1 time f9 3 start_recording",
    ]);
    // Letting go after the hold time stays on the old key, so nothing is one
    // any more; the form is at the half that holds the actions.
    const on = (key: string) =>
      drawnNow().filter((event) => event.endsWith(key));
    expect(on("F9")).toEqual(["hold F9", "press F9", "release F9"]);
    expect(on("F6")).toEqual(["release F6"]);
    expect(field().getAttribute("aria-label")).toContain("release F9");
    await undo();
    expect(ways()).toEqual(was);
  });

  test("an action comes and goes at the release, and so does where it leads", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F8");
    expect(doesNow()).toBe(ONLY_LEADS);
    await pick(inActions().getByRole("combobox", { name: ADD_ACTION }), /disc/);
    expect(since(was).went).toEqual(["5 release f8 2"]);
    expect(since(was).came).toEqual([
      expect.stringMatching(/^5 release f8 2 \w+/),
    ]);
    await press(actionsPart().querySelector<HTMLElement>("[data-removes]")!);
    await settle();
    expect(ways()).toEqual(was);
    await pick(list(LEADS), /^a new state$/);
    expect(since(was)).toEqual({
      went: ["5 release f8 2"],
      came: ["5 release f8 6"],
    });
  });

  test("its removal takes both entries, and one Undo brings them back", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F7");
    await press(button("Delete Transition"));
    await settle();
    expect(since(was)).toEqual({
      went: ["2 press f7 4", `4 release f7 0 ${ENDS}`],
      came: [],
    });
    await undo();
    expect(ways()).toEqual(was);
  });

  test("beside a hold its removal leaves the press, and nothing is added", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F6");
    await press(button("Delete Transition"));
    await settle();
    expect(since(was)).toEqual({
      went: ["1 release f6 2 start_recording"],
      came: [],
    });
    // One entry each again: no tap is left that the press could be a part of.
    expect(drawnNow().filter((event) => event.endsWith("F6"))).toEqual([
      "hold F6",
      "press F6",
      "release F6",
    ]);
  });

  test("the removal of the hold beside it leaves the tap", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("hold F6");
    await press(button("Delete Transition"));
    await settle();
    expect(since(was)).toEqual({
      went: ["1 time f6 3 start_recording"],
      came: [],
    });
    expect(drawnNow()).toContain("tap F6");
  });

  test("the key that removes in the picture takes what the button takes", async () => {
    for (const [box, went] of [
      ["tap F6", ["1 release f6 2 start_recording"]],
      ["hold F6", ["1 time f6 3 start_recording"]],
      ["tap F7", ["2 press f7 4", `4 release f7 0 ${ENDS}`]],
    ] as const) {
      await show(made(WAYS), true);
      const was = ways();
      await openBox(box);
      await act(async () => {
        fireEvent.keyDown(screen.getByTestId("workflow-picture"), {
          key: "Backspace",
        });
      });
      await settle();
      expect(since(was)).toEqual({ went: [...went], came: [] });
      cleanup();
    }
  });
});

test("a new key to tap is the same in the file from either view", async () => {
  const files: string[] = [];
  for (const compact of [false, true]) {
    await show(made(WAYS), compact);
    await openState(2);
    await press(button("Add a Transition"));
    await press(button("Choose Key"));
    await pressKeys("F9");
    await settle();
    await pick(list("Event"), /^tap$/);
    await pick(list(LEADS), /^state 2$/);
    await press(button("Add"));
    await settle();
    expect(field().getAttribute("aria-label")).toContain("F9");
    expect(drawnNow()).toContain(compact ? "tap F9" : "press F9");
    files.push(JSON.stringify(stored));
    cleanup();
  }
  expect(files[0]).toBe(files[1]);
  expect(files[0]).toContain("f9");
});

// The core's own test holds it to the same table (`diagram/taps/tests.rs`), so
// that what the tests here see as one, the program draws as one too.
test.each(cases)("as the core says: $what", ({ boxes, named, taps }) => {
  const { exits } = made(
    boxes.map((box): Way => {
      const [from, on, keys, to, ...does] = box.split(" ");
      return [Number(from), on, keys, Number(to), does.join(" ")];
    }),
  );
  const names = named ? [{ circle: named, name: "Held" }] : [];
  const { diagram, taps: found } = viewOf({ exits, names });
  const said = (way: number) => {
    const { from, on, keys } = diagram.transitions[way];
    return `${diagram.states[from].circle} ${on} ${keys}`;
  };
  expect(
    found.map(({ presses, release, hold }) =>
      [...presses, release, ...(hold === null ? [] : [hold])]
        .map(said)
        .join(", "),
    ),
  ).toEqual(taps);
});

describe("where a key is no longer tapped", () => {
  test("a press that got an action stands apart in the compact view too", async () => {
    await show(made(WAYS), false);
    await openBox("press F8");
    expect(doesNow()).toBe(ONLY_LEADS);
    await pick(inActions().getByRole("combobox", { name: ADD_ACTION }), /disc/);
    await turn();
    expect(drawnNow()).toEqual(
      // State 2 stands there twice: with the recording and, once F8 has
      // discarded it, without.
      ["hold F6", "press F8", "press F8", "release F6", "release F8"]
        .concat("tap F6", "tap F7", "tap F7")
        .sort(),
    );
    expect(field().getAttribute("aria-label")).toContain("press F8");
  });

  test("the form stays at an entry that is still there and says what doesn't run", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F8");
    const runs = () => screen.getByTestId("box-runs").textContent;
    expect(runs()).not.toContain("F8");
    // Held instead: nothing says what letting go of it does then.
    await pick(list("Event"), /^hold$/);
    expect(since(was)).toEqual({
      went: ["5 release f8 2"],
      came: ["5 time f8 2"],
    });
    expect(drawnNow()).toContain("press F8");
    expect(field().getAttribute("aria-label")).toContain("hold F8");
    expect(runs()).toContain("F8");
  });
});
