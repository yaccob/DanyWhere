// DanyWhere: a transition on several keys, any of which does it (user,
// 2026-12-31): its form has a row for each, where a key is changed, taken away
// or added without another one, says at the row of one that doesn't work why,
// and adds nothing by itself.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { keysOfExit } from "@/lib/keyPress";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts, saidText } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { openPanel } from "@/test/workflowPanels";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import type { WorkflowView } from "@/bindings";
import { combosOf } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { T } from "@/lib/workflowDiagram/fromView";
import i18n, { SUPPORTED_LANGUAGES } from "@/test/i18n";
import { boxTitle } from "./circleNames";
import { shownEvent } from "./wayWords";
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
    edits: ways.flatMap(([from, on, all, to, does = ""]): WorkflowEdit[] => {
      const keys = all.split(" ");
      return [
        {
          op: "add_exit",
          from: { circle: from },
          on,
          keys: keys[0],
          to: { circle: to },
          steps: does
            .split(" ")
            .filter(Boolean)
            .map((name) =>
              name === "pressed"
                ? { do: "send_key", key: "pressed" }
                : { do: name },
            ),
          like: null,
        },
        { op: "set_keys", keys },
      ];
    }),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};
const ENDS = "stop_recording recognize post_process history insert pressed";
/** F9 starts; ↩, ⇧↩ or Space, tapped, end; F8 does something else. */
const HIS: Way[] = [
  [0, "press", "f9", 1, "start_recording"],
  [1, "release", "f9", 2],
  [2, "press", "return shift+return space", 3],
  [3, "release", "return shift+return space", 0, ENDS],
  [2, "press", "f8", 0, "discard_recording"],
];

let stored = NOTHING_YET;
const show = async (
  ways: Way[],
  { compact = false, more = {} as Partial<WorkflowView> } = {},
) => {
  setOsType("macos");
  stored = made(ways);
  localStorage.setItem("danywhere.workflow.compact", String(compact));
  mockCommand("getWorkflowView", async () =>
    ok({ ...viewOf(stored), ...more }),
  );
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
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
/** The combinations of each entry of the file on `on` out of `from`. */
const keysOn = (from: number, on: string) =>
  stored.exits
    .filter((exit) => exit.from === from && exit.on === on)
    .map((exit) => keysOfExit(exit).join(" "));

const boxes = () =>
  [...screen.getByTestId("workflow-svg").querySelectorAll("[data-box]")].map(
    (at) => ({ at, event: drawnTexts(at)[0].textContent }),
  );
const open = async (event: string) => {
  const { at } = boxes().find((one) => one.event === event)!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at.querySelector("rect")!, where);
    fireEvent.pointerUp(at.querySelector("rect")!, where);
  });
  await settle();
};
const field = () => within(screen.getByTestId("workflow-field"));
const button = (name: string | RegExp) => field().getByRole("button", { name });
const rows = () =>
  field()
    .queryAllByRole("group", { name: /^Key: / })
    .map((row) => saidText(row).trim());
const message = () => screen.queryByTestId("workflow-message")?.textContent;

const PRESS = "press ↩, ⇧↩, or Space";
const RELEASE = "release ↩, ⇧↩, or Space";

test("the form has a row for each key, in the file's order; its title, the list and “Find” name them all", async () => {
  await show(HIS);
  await open(PRESS);
  expect(rows()).toEqual(["↩×", "⇧↩×", "Space×"]);
  expect(screen.getByTestId("workflow-field").getAttribute("aria-label")).toBe(
    `“${PRESS}” in state 2`,
  );
  // Which one is appended isn't named: any may have been pressed.
  await open(RELEASE);
  expect(field().getByTestId("box-steps").textContent).toContain(
    "append the pressed key",
  );
  expect(field().getByTestId("box-steps").textContent).not.toContain(
    "pressed key:",
  );
  expect(screen.getByTestId("workflow-stand").textContent).toContain(
    "Release Enter, Shift+Enter, or Space",
  );
  const listed = [
    ...screen.getByTestId("workflow-list").querySelectorAll("tbody tr"),
  ].map((row) => saidText(row));
  expect(listed.filter((row) => row.includes("↩⇧↩Space"))).toHaveLength(2);
  const panel = await openPanel("find");
  for (const typed of ["shift+enter", "space"]) {
    await act(async () => {
      fireEvent.change(panel.getByRole("combobox"), {
        target: { value: typed },
      });
    });
    // Pressed and let go of; beside them the state in which it is down.
    const found = panel.getAllByRole("option").map((one) => saidText(one));
    expect(found.filter((one) => /^(press|release) /.test(one))).toHaveLength(
      2,
    );
  }
  expect(rawTextIn()).toEqual([]);
});

test("a click on a key changes that one alone", async () => {
  await show(HIS);
  await open(PRESS);
  await press(button("Change Key: ⇧↩"));
  await pressKeys("F7");
  await settle();
  expect(keysOn(2, "press")).toEqual(["return f7 space", "f8"]);
  expect(callsOf("editWorkflow")[0][1]).toMatchObject({
    op: "set_keys",
    keys: ["return", "f7", "space"],
  });
  expect(rows()).toHaveLength(3);
});

test("× takes one away; the last has none", async () => {
  await show(HIS);
  await open(PRESS);
  await press(button("Remove “↩”"));
  await settle();
  expect(keysOn(2, "press")).toEqual(["shift+return space", "f8"]);
  await press(button("Remove “Space”"));
  await settle();
  expect(rows()).toEqual(["⇧↩"]);
  expect(keysOn(2, "press")).toEqual(["shift+return", "f8"]);
  await press(button("Undo"));
  await settle();
  expect(keysOn(2, "press")).toEqual(["shift+return space", "f8"]);
  expect(rows()).toEqual(["⇧↩×", "Space×"]);
});

test("“+ Key” adds one, whose missing release stands at its row and goes in with a click, as one step of Undo", async () => {
  await show(HIS);
  await open(PRESS);
  await press(button("+ Key"));
  await pressKeys("F5");
  await settle();
  expect(keysOn(2, "press")).toEqual(["return shift+return space f5", "f8"]);
  // Nothing goes along by itself.
  expect(keysOn(3, "release")).toEqual(["return shift+return space"]);
  const said = field().getByTestId("key-stopped");
  expect(said.textContent).toContain(
    "“release F5” is missing in state 3: what happens when the key is let go of there right away.",
  );
  expect(rows()[3]).toContain("F5×");
  // The others go: the box itself says that it runs.
  expect(field().getByTestId("box-runs").textContent!.trim()).toBe("Runs.");
  await press(within(said).getByRole("button", { name: "Add the Release" }));
  await settle();
  expect(keysOn(3, "release")).toEqual(["return shift+return space f5"]);
  expect(field().queryByTestId("key-stopped") === null).toBe(true);
  await press(button("Undo"));
  await settle();
  expect(keysOn(3, "release")).toEqual(["return shift+return space"]);
  expect(keysOn(2, "press")).toEqual(["return shift+return space f5", "f8"]);
});

test("a key another transition of the state has is turned down, and that one is named; so is one it has itself", async () => {
  await show(HIS);
  await open(PRESS);
  await press(button("+ Key"));
  await pressKeys("F8");
  await settle();
  expect(keysOn(2, "press")).toEqual(["return shift+return space", "f8"]);
  expect(message()).toContain(
    "“press F8: discard text recording” in state 2 already has that key",
  );
  for (const at of ["+ Key", "Change Key: ↩"]) {
    await press(button(at));
    await pressKeys("Space");
    await settle();
    expect(keysOn(2, "press")).toEqual(["return shift+return space", "f8"]);
    expect(message()).toContain(`“${PRESS}” in state 2 already has that key`);
  }
});

test("a key this computer doesn't register says so at its row, and the others go", async () => {
  const press = made(HIS).exits.find(({ more_keys }) => more_keys)!;
  await show(HIS, {
    more: { unregistered_keys: [{ exit: press.id, keys: "space" }] },
  });
  await open(PRESS);
  const [, , space] = field().getAllByRole("group", { name: /^Key: / });
  expect(within(space).getByTestId("key-stopped").textContent).toContain(
    "Space isn't registered on this computer.",
  );
  expect(field().queryAllByTestId("key-stopped")).toHaveLength(1);
  expect(field().getByTestId("box-runs").textContent!.trim()).toBe("Runs.");
});

test("in the compact diagram the form of a tap changes press and release together", async () => {
  await show(HIS, { compact: true });
  await open("tap ↩, ⇧↩, or Space");
  expect(rows()).toEqual(["↩×", "⇧↩×", "Space×"]);
  await press(button("+ Key"));
  await pressKeys("F5");
  await settle();
  const four = "return shift+return space f5";
  expect([keysOn(2, "press")[0], keysOn(3, "release")[0]]).toEqual([
    four,
    four,
  ]);
  await press(button("Remove “⇧↩”"));
  await settle();
  expect([keysOn(2, "press")[0], keysOn(3, "release")[0]]).toEqual([
    "return space f5",
    "return space f5",
  ]);
  await press(button("Change Key: ↩"));
  await pressKeys("F7");
  await settle();
  expect([keysOn(2, "press")[0], keysOn(3, "release")[0]]).toEqual([
    "f7 space f5",
    "f7 space f5",
  ]);
  expect(rows()).toEqual(["F7×", "Space×", "F5×"]);
});

test("the form stays open as its first key is changed or taken away, and as that is undone", async () => {
  await show([
    [0, "press", "f9 f10 f11", 1, "start_recording"],
    [1, "release", "f9 f10 f11", 0, ENDS],
  ]);
  const keyRows = () => rows().map((row) => row.split("×")[0]);
  await open("press F9, F10, or F11");
  await press(button("Change Key: F9"));
  await pressKeys("F7");
  await settle();
  expect(keyRows()).toEqual(["F7", "F10", "F11"]);
  expect(field().getAllByTestId("key-stopped")).toHaveLength(1);
  await press(button("Remove “F7”"));
  await settle();
  expect(keyRows()).toEqual(["F10", "F11"]);
  await press(button("Undo"));
  await settle();
  expect(keyRows()).toEqual(["F7", "F10", "F11"]);
  await press(button("Undo"));
  await settle();
  expect(keyRows()).toEqual(["F9", "F10", "F11"]);
});

/** Two transitions on F9 or F10 into one state, which lets go of either. */
const SHARED: Way[] = [
  [0, "press", "f1", 1, "start_recording"],
  [1, "release", "f1", 2],
  [2, "press", "f9 f10", 3],
  [2, "press", "f8", 4],
  [4, "press", "f9 f10", 3],
  [3, "release", "f9 f10", 0, ENDS],
];

test("in the compact diagram a key another transition into the state is on stays at the release they share", async () => {
  await show(SHARED, { compact: true });
  await open("tap F9 or F10");
  await press(button("Remove “F10”"));
  await settle();
  expect(keysOn(2, "press")).toEqual(["f9", "f8"]);
  expect(keysOn(4, "press")).toEqual(["f9 f10"]);
  expect(keysOn(3, "release")).toEqual(["f9 f10"]);
  await press(button("Change Key: F9"));
  await pressKeys("F7");
  await settle();
  expect(keysOn(2, "press")).toEqual(["f7", "f8"]);
  expect(keysOn(4, "press")).toEqual(["f9 f10"]);
  expect(keysOn(3, "release")).toEqual(["f7 f9 f10"]);
});

test("in the detailed diagram × takes a key from the release it stands at, whatever is pressed", async () => {
  await show(SHARED);
  await open("release F9 or F10");
  await press(button("Remove “F10”"));
  await settle();
  expect(keysOn(3, "release")).toEqual(["f9"]);
  await press(button("Change Key: F9"));
  await pressKeys("F7");
  await settle();
  expect(keysOn(3, "release")).toEqual(["f7"]);
  expect([keysOn(2, "press")[0], keysOn(4, "press")[0]]).toEqual([
    "f9 f10",
    "f9 f10",
  ]);
});

test("in the compact diagram a tap's release names what its press does, also two keys with one main key", async () => {
  const both = () => [keysOn(2, "press")[0], keysOn(3, "release")[0]];
  const TAPPED: Way[] = [
    ...HIS.slice(0, 2),
    [2, "press", "return space", 3],
    [3, "release", "return space", 0, ENDS],
  ];
  await show(TAPPED, { compact: true });
  await open("tap ↩ or Space");
  await press(button("+ Key"));
  await pressKeys("ShiftLeft", "Enter");
  await settle();
  const three = "return space shift+enter";
  expect(both()).toEqual([three, three]);
  await press(button("Remove “↩”"));
  await settle();
  expect(both()).toEqual(["space shift+enter", "space shift+enter"]);
});

test("in the compact diagram a changed key brings the release and the hold none that only another press names", async () => {
  await show(
    [
      ...SHARED.slice(0, 4),
      [4, "press", "shift+f9", 3],
      [3, "release", "f9 f10", 0, ENDS],
      [3, "time", "f9 f10", 5],
    ],
    { compact: true },
  );
  const both = () => [keysOn(3, "release"), keysOn(3, "time")];
  await open("tap F9 or F10");
  await press(button("Change Key: F10"));
  await pressKeys("F7");
  await settle();
  expect(keysOn(2, "press")).toEqual(["f9 f7", "f8"]);
  expect(both()).toEqual([["f9 f7"], ["f9 f7"]]);
  await press(button("Remove “F7”"));
  await settle();
  expect(both()).toEqual([["f9"], ["f9"]]);
  expect(keysOn(4, "press")).toEqual(["shift+f9"]);
});

test("in the compact diagram a release gets the key added to the tap, no other it lacks, and keeps its last", async () => {
  await show(
    [
      ...HIS.slice(0, 2),
      [2, "press", "return shift+return", 3],
      [3, "release", "return", 0, ENDS],
    ],
    { compact: true },
  );
  const both = () => [keysOn(2, "press")[0], keysOn(3, "release")[0]];
  await open("tap ↩ or ⇧↩");
  await press(button("Remove “↩”"));
  await settle();
  expect(both()).toEqual(["return shift+return", "return"]);
  expect(message()).toBe("Not saved: the transition needs a key.");
  await press(button("+ Key"));
  await pressKeys("F7");
  await settle();
  expect(both()).toEqual(["return shift+return f7", "return f7"]);
  await press(button("Remove “↩”"));
  await settle();
  expect(both()).toEqual(["shift+return f7", "f7"]);
});

test("a tap made of a press on several keys lets go of each of them", async () => {
  await show([
    ...HIS.slice(0, 2),
    [2, "press", "return shift+return space", 0, ENDS],
  ]);
  await open("press ↩, ⇧↩, or Space");
  await choose("Event", "tap");
  await settle();
  const all = "return shift+return space";
  const on = (event: string) =>
    stored.exits
      .filter((exit) => exit.on === event && exit.keys !== "f9")
      .map((exit) => keysOfExit(exit).join(" "));
  expect([on("press"), on("release")]).toEqual([[all], [all]]);
});

test("in the compact diagram a new key in the place of the only one leaves the release its others", async () => {
  await show(
    [
      ...HIS.slice(0, 2),
      [2, "press", "return", 3],
      [3, "release", "return shift+return", 0, ENDS],
    ],
    { compact: true },
  );
  await open("tap ↩");
  await press(button("Change Key: ↩"));
  await pressKeys("F7");
  await settle();
  expect(keysOn(2, "press")).toEqual(["f7"]);
  expect(keysOn(3, "release")).toEqual(["f7 shift+return"]);
  expect(rows()).toEqual(["F7"]);
  // A key more at the release does the tap no harm, and it doesn't show it.
  expect(field().getByTestId("box-runs").textContent!.trim()).toBe("Runs.");
  const signs = screen
    .getByTestId("workflow-picture")
    .querySelectorAll("[data-warning]");
  expect(signs).toHaveLength(0);
});

test("a missing release is offered once in the form, and its place in the diagram adds the key there too", async () => {
  await show(HIS);
  await open(PRESS);
  await press(button("+ Key"));
  await pressKeys("F5");
  await settle();
  expect(
    field().getAllByRole("button", { name: /^Add the Release/ }),
  ).toHaveLength(1);
  const place = screen
    .getByTestId("workflow-picture")
    .querySelector("[data-missing]")!;
  await act(async () => {
    fireEvent.pointerDown(place, { button: 0, clientX: 1, clientY: 1 });
    fireEvent.pointerUp(place, { button: 0, clientX: 1, clientY: 1 });
  });
  await settle();
  expect(keysOn(3, "release")).toEqual(["return shift+return space f5"]);
  expect(screen.queryByTestId("workflow-add") === null).toBe(true);
});

test("where its other keys are let go of in two ways, the person says where the new one leads", async () => {
  await show([
    ...HIS.slice(0, 2),
    [2, "press", "return space", 3],
    [3, "release", "return", 0, ENDS],
    [3, "release", "space", 2],
  ]);
  await open("press ↩ or Space");
  await press(button("+ Key"));
  await pressKeys("F5");
  await settle();
  await press(button("Add the Release"));
  await settle();
  expect(keysOn(3, "release")).toEqual(["return", "space"]);
  expect(field().queryByTestId("workflow-add") === null).toBe(false);
  expect(field().getAllByRole("group", { name: "Key: F5" })).toHaveLength(1);
});

test("another event keeps all its keys", async () => {
  await show([
    [0, "press", "f9 f10", 1, "start_recording"],
    [1, "release", "f9 f10", 0, ENDS],
  ]);
  await open("release F9 or F10");
  await press(field().getByRole("combobox", { name: "Event" }));
  await press(screen.getByRole("option", { name: "hold" }));
  await settle();
  expect(keysOn(1, "time")).toEqual(["f9 f10"]);
});

const choose = async (list: string, option: string | RegExp) => {
  await press(field().getByRole("combobox", { name: list }));
  await press(screen.getByRole("option", { name: option }));
};

test("a new one is added on several keys at once, and its release has one place for all", async () => {
  await show(HIS.slice(0, 2));
  const state = screen
    .getByTestId("workflow-svg")
    .querySelector('[data-state="2"] circle')!;
  await act(async () => {
    fireEvent.pointerDown(state, { button: 0, clientX: 1, clientY: 1 });
    fireEvent.pointerUp(state, { button: 0, clientX: 1, clientY: 1 });
  });
  await settle();
  await press(button("Add a Transition"));
  await press(button("Choose Key"));
  await pressKeys("Enter");
  await press(button("+ Key"));
  await pressKeys("Space");
  expect(rows()).toEqual(["↩×", "Space×"]);
  await choose("Event", "press down");
  await choose("Leads to", "a new state");
  await press(button("Add"));
  await settle();
  expect(keysOn(2, "press")).toEqual(["enter space"]);
  // One way behind it, one release for both.
  const places = screen
    .getByTestId("workflow-svg")
    .querySelectorAll("[data-place]");
  expect(places).toHaveLength(1);
  expect(drawnTexts(places[0])[0].textContent).toBe("release ↩ or Space");
  await press(button("Add the Release"));
  expect(rows().map((row) => row.replace(/^.*?(?=↩|Space)/, ""))).toEqual([
    "↩×",
    "Space×",
  ]);
  await choose("Leads to", /^rest/);
  await press(button("Add"));
  await settle();
  expect(keysOn(3, "release")).toEqual(["enter space"]);
});

test("two releases on one key stand beside each other, each for the combination it was pressed as", async () => {
  await show([
    [0, "press", "f9", 1, "start_recording"],
    [1, "release", "f9", 2],
    [2, "press", "return shift+return", 3],
    [3, "release", "return", 0, ENDS],
  ]);
  const state = screen
    .getByTestId("workflow-svg")
    .querySelector('[data-state="3"] circle')!;
  await act(async () => {
    fireEvent.pointerDown(state, { button: 0, clientX: 1, clientY: 1 });
    fireEvent.pointerUp(state, { button: 0, clientX: 1, clientY: 1 });
  });
  await settle();
  await press(button("Add a Transition"));
  await press(button("Choose Key"));
  await pressKeys("ShiftLeft", "Enter");
  await choose("Event", "let go");
  await choose("Leads to", /^rest/);
  expect(field().queryByTestId("workflow-impossible") === null).toBe(true);
  await press(button("Add"));
  await settle();
  expect(keysOn(3, "release")).toEqual(["return", "shift+enter"]);
});

const openState = async (number: number) => {
  const state = screen
    .getByTestId("workflow-svg")
    .querySelector(`[data-state="${number}"] circle`)!;
  await act(async () => {
    fireEvent.pointerDown(state, { button: 0, clientX: 1, clientY: 1 });
    fireEvent.pointerUp(state, { button: 0, clientX: 1, clientY: 1 });
  });
  await settle();
};

test("that one of several doesn't work is said at its sign, in the list, where the keyboard stands and at both states", async () => {
  await show([
    ...HIS.slice(0, 3),
    [3, "release", "return shift+return", 0, ENDS],
  ]);
  const why =
    "“release Space” is missing in state 3: what happens when the key is let go of there right away.";
  const sign = screen
    .getByTestId("workflow-picture")
    .querySelector("[data-warning] title")!;
  expect(sign.textContent).toBe(why);
  const rowsOf = [
    ...screen.getByTestId("workflow-list").querySelectorAll("tbody tr"),
  ].map((row) => saidText(row).replace(/\s+/g, " "));
  expect(
    rowsOf.filter((row) => row.includes("Space (doesn’t run yet)")),
  ).toHaveLength(1);
  await open(PRESS);
  expect(screen.getByTestId("workflow-stand").textContent).toContain(
    "Space (doesn’t run yet)",
  );
  await openState(3);
  const elsewhere = field().getByTestId("stopped-elsewhere").textContent;
  expect(elsewhere).toContain(PRESS);
  expect(elsewhere).toContain(why);
  await openState(2);
  expect(screen.getByTestId("workflow-field").textContent).toContain(why);
  expect(rawTextIn()).toEqual([]);
});

/** What the row of the list whose transition is `event` says of its key. */
const listedAt = (event: string) =>
  [...screen.getByTestId("workflow-list").querySelectorAll("tbody tr")]
    .map((row) =>
      saidText(row.querySelector("td"), (name) => `[${name}]`)
        .replace(/\s+/g, " ")
        .trim(),
    )
    .find((said) => said.startsWith(event));

/** Which of its keys doesn't run yet: one, two, or the whole transition. */
const NOT_YET: { ways: Way[]; stand: string; listed: string }[] = [
  {
    ways: [...HIS.slice(0, 3), [3, "release", "return", 0, ENDS]],
    stand: "Press Enter, Shift+Enter, or Space, Space (doesn’t run yet): ",
    listed: "press [↩][⇧↩][Space], [Space] (doesn’t run yet)",
  },
  {
    ways: [
      ...HIS.slice(0, 2),
      [2, "press", "return f6 space", 3],
      [3, "release", "return", 0, ENDS],
    ],
    stand:
      "Press Enter, F6, or Space, F6 (doesn’t run yet), Space (doesn’t run yet): ",
    listed:
      "press [↩][F6][Space], [F6] (doesn’t run yet), [Space] (doesn’t run yet)",
  },
  {
    ways: HIS.slice(0, 3),
    stand: "Press Enter, Shift+Enter, or Space (doesn’t run yet): ",
    listed: "press [↩][⇧↩][Space] (doesn’t run yet)",
  },
  {
    ways: HIS,
    stand: "Press Enter, Shift+Enter, or Space: ",
    listed: "press [↩][⇧↩][Space]",
  },
];

test("in the sentence above the diagram a key that doesn't run yet stands apart from the event before it", async () => {
  for (const { ways, stand } of NOT_YET) {
    await show(ways);
    await open(
      boxes().find(({ event }) => event.startsWith("press ↩"))!.event,
    );
    expect(screen.getByTestId("workflow-stand").textContent).toStartWith(stand);
    cleanup();
  }
});

test("in the list a key that doesn't run yet stands apart from the event before it", async () => {
  for (const { ways, listed } of NOT_YET) {
    await show(ways);
    expect(listedAt("press [↩]")).toBe(listed);
    cleanup();
  }
});

test("the title has no quotation marks around keys that stand one below the other, and has them around one, in every language", async () => {
  await show(HIS);
  const title = () =>
    saidText(
      screen.getByTestId("workflow-field").querySelector("[data-field-title]"),
      (name) => `[${name}]`,
    );
  await open(PRESS);
  expect(title()).toBe("press [↩][⇧↩][Space] in state 2");
  await open("press F8");
  expect(title()).toBe("“press [F8]” in state 2");
  for (const { code } of SUPPORTED_LANGUAGES) {
    const t = i18n.getFixedT(code) as unknown as T;
    const drawn = await drawView(viewOf(stored), "macos", t, undefined, true);
    const says = drawn.boxes
      .filter(({ from, on }) => from === 2 && on === "press")
      .map((box) => {
        const event = shownEvent(box, t);
        const shown = boxTitle(box, drawn, t, true);
        expect([code, shown.includes(event)]).toEqual([code, true]);
        const quoted = /[\p{Pi}\p{Pf}\p{Ps}\p{Pe}]/u.test(
          shown.replace(event, ""),
        );
        return [combosOf(box).length, quoted];
      });
    expect([code, Object.fromEntries(says)]).toEqual([
      code,
      { 3: false, 1: true },
    ]);
  }
});

test("the search finds a state by each key one of which is down there", async () => {
  await show(HIS);
  const panel = await openPanel("find");
  for (const typed of ["shift+enter", "space"]) {
    await act(async () => {
      fireEvent.change(panel.getByRole("combobox"), {
        target: { value: typed },
      });
    });
    const found = panel.getAllByRole("option").map((one) => saidText(one));
    expect(found.filter((one) => /^state 3/i.test(one))).toHaveLength(1);
  }
});

test("a letter alone is no key for a release whose press is at rest, whichever of its keys comes first", async () => {
  await show([
    [0, "press", "f10 f9", 1, "start_recording"],
    [1, "release", "f9 f10", 0, ENDS],
  ]);
  await open("release F9 or F10");
  await press(button("+ Key"));
  await pressKeys("F7");
  await settle();
  // The program takes no letter alone for what is recorded as at rest.
  expect(callsOf("checkKeyChoice")[0][0]).toMatch(/^workflow:/);
});

test("what each of several keys lacks is said once for all of them", async () => {
  const [, , end] = made([
    ...HIS.slice(0, 2),
    [2, "press", "return space", 0, ENDS],
  ]).exits;
  const lacks = ["return", "space"].map((key) => ({
    kind: "down-at-rest" as const,
    keys: [key],
    exit: end.id,
  }));
  await show([...HIS.slice(0, 2), [2, "press", "return space", 0, ENDS]], {
    more: {
      not_running: [{ id: end.id, state: 2, down: [], phase: "text", lacks }],
    },
  });
  await open("press ↩ or Space");
  expect(field().getByTestId("box-runs").textContent!.trim()).toBe(
    "Doesn’t run yet: At rest ↩ or Space would still be down. Have the transition lead to a new state; from there “release ↩ or Space” leads to rest.",
  );
  cleanup();
  await show(HIS.slice(0, 3));
  await open(PRESS);
  const runs = field().getByTestId("box-runs");
  expect(
    runs.textContent!.match(/is missing|ends the recording/g),
  ).toHaveLength(1);
  expect(within(runs).getAllByRole("button")).toHaveLength(1);
});

test("the key of the next transition too is given to those the button means, and to no list", async () => {
  const ways: Way[] = [
    ...HIS.slice(0, 2),
    [2, "press", "f7", 3],
    [3, "release", "f10", 0, ENDS],
    [2, "press", "f8", 4],
    [4, "press", "f10 f11", 0, ENDS],
  ];
  const [, , own, next] = made(ways).exits;
  await show(ways, {
    more: {
      other_keys: [
        {
          id: own.id,
          next: [next.id],
          before: false,
          keys: ["f10"],
          all: [next.id],
        },
      ],
    },
  });
  await open("press F7");
  await press(button(/^Use F7 Also/));
  await settle();
  expect(keysOn(3, "release")).toEqual(["f7"]);
  expect(keysOn(4, "press")).toEqual(["f10 f11"]);
});

test("the release of the main key alone takes a key that is missing there, whatever is held at the press", async () => {
  await show([
    ...HIS.slice(0, 2),
    [2, "press", "shift+return space", 3],
    [3, "release", "return", 0, ENDS],
  ]);
  await open("press ⇧↩ or Space");
  await press(button("Add the Release"));
  await settle();
  expect(keysOn(3, "release")).toEqual(["return space"]);
});

test("in the compact diagram a key with a modifier more takes the place of the one before at both halves", async () => {
  const TAPPED: Way[] = [
    ...HIS.slice(0, 2),
    [2, "press", "return", 3],
    [3, "release", "return", 0, ENDS],
    [3, "time", "return", 4],
  ];
  await show(TAPPED, { compact: true });
  await open("tap ↩");
  const both = () => [
    keysOn(2, "press"),
    keysOn(3, "release"),
    keysOn(3, "time"),
  ];
  await press(button("Change Key: ↩"));
  await pressKeys("ShiftLeft", "Enter");
  await settle();
  expect(both()).toEqual([["shift+enter"], ["shift+enter"], ["shift+enter"]]);
  await press(button("Change Key: ⇧↩"));
  await pressKeys("F9");
  await settle();
  expect(both()).toEqual([["f9"], ["f9"], ["f9"]]);
});

test("a key still down at rest is named once, however often the program does", async () => {
  const ways: Way[] = [...HIS.slice(0, 2), [2, "press", "f7 f8", 0, ENDS]];
  const [, , end] = made(ways).exits;
  const lacks = [["f7"], ["f7", "f8"]].map((keys) => ({
    kind: "down-at-rest" as const,
    keys,
    exit: end.id,
  }));
  await show(ways, {
    more: {
      not_running: [{ id: end.id, state: 2, down: [], phase: "text", lacks }],
    },
  });
  await open("press F7 or F8");
  expect(field().getByTestId("box-runs").textContent).toContain(
    "At rest F7 or F8 would still be down.",
  );
});
