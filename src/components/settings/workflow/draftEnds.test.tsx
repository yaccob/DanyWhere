// DanyWhere: nothing stands in a field of the page "Workflow" that the person
// didn't put there. What is begun in the form of a new exit and not added
// belongs to the field it was begun in, not to the number of its state: the
// program gives the number of a deleted state to the next new one. And what
// the page notes by a number (the form's choices, the box or circle chosen,
// the steps opened, the list's button) goes along where a picture drawn anew
// has other numbers.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { anyDraftHeld } from "@/lib/heldDrafts";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useScopedDrafts } from "@/stores/scopedDraftStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { openPanel } from "@/test/workflowPanels";
import { WorkflowSettings } from "./WorkflowSettings";
import states from "./testdata/states.json";
import { keysUp } from "./testdata/stateWorkflows";

setDefaultTimeout(60_000);
afterEach(() => {
  cleanup();
  useScopedDrafts.setState({ drafts: {} });
});

interface State {
  view: WorkflowView;
  editing: WorkflowEditing;
}
const STATES = (states as unknown as State[]).map(keysUp);
/** The workflow without a state of one's own. */
const PLAIN = STATES[0];
/** The one with the state "Letters" beside it, by Ctrl+F9. */
const LETTERS = STATES[2];
/** Its circle, and with it the one in which the key that leads out of it is
 * still to come up. */
const STATE = LETTERS.editing.circle_names[0].circle;
const byItsKey = ({ keys }: { keys: string | null }) => keys === "ctrl+f9";
const OWN = [
  ...new Set(
    LETTERS.editing.exits.filter(byItsKey).flatMap((one) => [one.from, one.to]),
  ),
].filter((circle) => circle !== 0);
const LAST = Math.max(...LETTERS.editing.circles);
/** A number no circle has. */
const FREE = LAST + OWN.length + 1;

/** `value` with `key` in the place of the state's. */
const withKey = <V,>(value: V, key: string): V =>
  JSON.parse(
    JSON.stringify(value)
      .replace(/"ctrl\+f9"/g, `"ctrl+${key}"`)
      .replace(/"f9"/g, `"${key}"`),
  );

/** `LETTERS` with another state in its place, which has the same number and
 * the same ids, as the program gives them again. */
const stateBy = (name: string, key: string): State => {
  const state = withKey(LETTERS, key);
  state.editing.circle_names = [{ circle: STATE, name }];
  return state;
};
const SECOND = stateBy("Second", "f10");
/** `LETTERS` once its state has another name. */
const RENAMED = stateBy("Other", "f9");

/** The number in "Second" of a circle of "Letters". */
const second = (circle: number) =>
  OWN.includes(circle) ? LAST + 1 + OWN.indexOf(circle) : circle;
const SECOND_ID = "second-";

/** `state` with the state "Second" beside its own, by Ctrl+F10. */
const withSecond = (state: State): State => {
  const both = structuredClone(state);
  const { states, transitions } = both.view.diagram;
  const own = states.filter(({ circle }) => OWN.includes(circle));
  const all = states.length;
  const at = (n: number) => {
    const i = own.indexOf(states[n]);
    return i < 0 ? n : all + i;
  };
  transitions.push(
    ...transitions.filter(byItsKey).map((one) => ({
      ...withKey(one, "f10"),
      exit: SECOND_ID + one.exit,
      from: at(one.from),
      to: one.to === null ? null : at(one.to),
    })),
  );
  states.push(
    ...own.map((one) => ({
      ...withKey(one, "f10"),
      circle: second(one.circle),
    })),
  );
  const { circles, circle_names, exits, keys_at } = both.editing;
  circles.push(...OWN.map(second));
  circle_names.push({ circle: second(STATE), name: "Second" });
  exits.push(
    ...exits.filter(byItsKey).map((one) => ({
      ...withKey(one, "f10"),
      id: SECOND_ID + one.id,
      from: second(one.from),
      to: second(one.to),
    })),
  );
  keys_at.push(
    ...keys_at
      .filter(({ circle }) => OWN.includes(circle))
      .map((one) => ({
        ...withKey(one, "f10"),
        circle: second(one.circle),
      })),
  );
  return both;
};
const BOTH = withSecond(LETTERS);
/** `LETTERS` without one of the boxes at rest, so that those behind it have
 * other numbers. */
const FEWER = structuredClone(LETTERS);
FEWER.view.diagram.transitions = FEWER.view.diagram.transitions.filter(
  ({ exit }) => exit !== "x4",
);

/** `state` with the numbers of its circle and `other` exchanged, and the ids
 * of the exits likewise: the same workflow, numbered anew. */
const numberedAnew = (state: State, other: number): State => {
  const anew = structuredClone(state);
  const circle = (n: number) => (n === STATE ? other : n === other ? STATE : n);
  const own = LETTERS.editing.exits.filter(byItsKey).map((one) => one.id);
  const id = (was: string) =>
    was.startsWith(SECOND_ID)
      ? was.slice(SECOND_ID.length)
      : own.includes(was)
        ? SECOND_ID + was
        : was;
  for (const one of anew.view.diagram.states) one.circle = circle(one.circle);
  for (const one of anew.view.diagram.transitions)
    one.exit = one.exit && id(one.exit);
  const { editing } = anew;
  editing.circles = editing.circles.map(circle);
  for (const one of [...editing.circle_names, ...editing.keys_at])
    one.circle = circle(one.circle);
  for (const one of editing.exits)
    Object.assign(one, {
      id: id(one.id),
      from: circle(one.from),
      to: circle(one.to),
    });
  return anew;
};

/** What the program has; each change made on the page puts the next of
 * `coming` in its place. */
let now = PLAIN;
let coming: State[] = [];
const show = async (state: State, ...then: State[]) => {
  cleanup();
  setOsType("linux");
  now = state;
  coming = then;
  mockCommand("getWorkflowView", async () => ok(now.view));
  mockCommand("getWorkflowEditing", async () => now.editing);
  mockCommand("editWorkflow", async () => {
    now = coming.shift() ?? now;
    return ok({ told: { kind: "changed" as const }, undo: { op: "replace" } });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith(),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
};
/** The workflow becomes `state` by a change made elsewhere. */
const becomes = async (state: State) => {
  const read = callsOf("getWorkflowView").length;
  now = state;
  await act(async () => useSettingsStore.getState().refreshSettings());
  await until(() => callsOf("getWorkflowView").length > read);
  await pictureThere();
};
/** The picture of what was read last is drawn. */
const pictureThere = async () => {
  for (let i = 0; i < 8; i++)
    await act(async () => {
      await new Promise((done) => setTimeout(done, 100));
    });
};
const until = async (ready: () => boolean) => {
  for (let i = 0; i < 400 && !ready(); i++)
    await act(async () => {
      await new Promise((done) => setTimeout(done, 25));
    });
  expect(ready()).toBe(true);
};

const svg = () => screen.getByTestId("workflow-picture").querySelector("svg")!;
const clickOn = async (element: Element) => {
  await act(async () => {
    fireEvent.pointerDown(element, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerUp(element, { button: 0, clientX: 10, clientY: 10 });
  });
  await act(async () => {});
};
const circleNamed = (name: string) =>
  [...svg().querySelectorAll("[data-state]")].find((one) =>
    (one.textContent ?? "").includes(name),
  );
const thereIs = (name: string) => until(() => circleNamed(name) !== undefined);
const isGone = (name: string) => until(() => circleNamed(name) === undefined);
const clickCircle = (name: string) =>
  clickOn(circleNamed(name)!.querySelector("circle")!);
const clickRest = () =>
  clickOn(svg().querySelector('[data-state="0"] circle')!);
const clickBox = (starts: string) =>
  clickOn(
    [...svg().querySelectorAll("[data-box]")]
      .find((one) =>
        [...one.querySelectorAll("text")]
          .map((text) => text.textContent)
          .join("|")
          .startsWith(starts),
      )!
      .querySelector("rect")!,
  );
const isOpen = () => screen.queryByTestId("workflow-field") !== null;
const field = () => within(screen.getByTestId("workflow-field"));
const button = (name: string) => field().getByRole("button", { name });
const undo = () => press(screen.getByRole("button", { name: "Undo" }));
const choose = async (name: string, option: string) => {
  await press(field().getByRole("combobox", { name }));
  await press(
    screen
      .getAllByRole("option")
      .find((one) => (one.textContent ?? "").includes(option))!,
  );
};
const chooseF12 = async () => {
  await press(button("Choose Key"));
  await pressKeys("F12");
  expect(field().queryAllByText("Key: F12").length).toBe(1);
};
const stands = () => expect(field().queryAllByText("Key: F12").length).toBe(1);
const isEmpty = () => {
  expect(field().queryAllByText("Key: F12").length).toBe(0);
  expect(field().getAllByText("No key chosen yet").length).toBe(1);
};
const removeState = async () => {
  await clickBox("press Ctrl+F9");
  await press(button("Remove Exit"));
};
const addState = async (key: string) => {
  await clickRest();
  await press(button("Choose Key"));
  await pressKeys("ControlLeft", key);
  await press(button("Add"));
};

describe("a new exit begun and not added", () => {
  test("a state deleted and a new one with its number: the form is empty", async () => {
    await show(PLAIN, LETTERS, PLAIN, SECOND);
    await addState("F9");
    await thereIs("Letters");
    await clickCircle("Letters");
    await chooseF12();
    await removeState();
    await isGone("Letters");
    await addState("F10");
    await thereIs("Second");
    await clickCircle("Second");
    isEmpty();
    expect(callsOf("editWorkflow").length).toBe(3);
  });

  test("the field closed, by its cross, Escape or a click on another part: it is over", async () => {
    for (const how of ["cross", "Escape", "another state", "a box"]) {
      await show(BOTH);
      await clickCircle("Letters");
      await chooseF12();
      expect(anyDraftHeld()).toBe(true);
      if (how === "cross") await press(button("Close"));
      else if (how === "Escape")
        await act(async () => {
          fireEvent.keyDown(document.body, { key: "Escape" });
        });
      else if (how === "a box") await clickBox("press Ctrl+F9");
      else {
        await clickCircle("Second");
        isEmpty();
      }
      // Nothing holds a restart up that nobody could see.
      expect([how, anyDraftHeld()]).toEqual([how, false]);
      await clickCircle("Letters");
      isEmpty();
    }
  });

  test("a key and a name begun at rest: nothing is there after a click on a box, on another state, the cross or the page left", async () => {
    const nameOfNew = () =>
      field().getByLabelText("Name of the new state") as HTMLInputElement;
    for (const way of ["box", "state", "cross", "page"]) {
      await show(BOTH);
      await clickRest();
      await chooseF12();
      await act(async () => {
        nameOfNew().focus();
        fireEvent.change(nameOfNew(), { target: { value: "English" } });
      });
      if (way === "box") await clickBox("press Ctrl+F9");
      else if (way === "state") await clickCircle("Second");
      else if (way === "cross") await press(button("Close"));
      else await show(BOTH);
      expect([way, anyDraftHeld()]).toEqual([way, false]);
      await clickRest();
      isEmpty();
      expect([way, nameOfNew().value]).toEqual([way, ""]);
      expect([way, callsOf("editWorkflow").length]).toEqual([way, 0]);
    }
  });

  test("so is a command from outside", async () => {
    await show(LETTERS);
    const begin = async () => {
      await clickCircle("Letters");
      await press(
        field().getByRole("button", { name: /^Commands from outside/ }),
      );
    };
    await begin();
    await press(button("Add a Command"));
    await press(button("Close"));
    await begin();
    expect(screen.queryAllByTestId("workflow-add-command").length).toBe(0);
  });

  test("the page left: it is over", async () => {
    await show(LETTERS);
    await clickCircle("Letters");
    await chooseF12();
    cleanup();
    expect(anyDraftHeld()).toBe(false);
    expect(
      Object.values(useScopedDrafts.getState().drafts).flatMap(Object.keys),
    ).toEqual([]);
  });

  test("Undo takes it along, with its state there and the field open", async () => {
    await show(LETTERS, RENAMED, LETTERS);
    await clickCircle("Letters");
    const name = field().getByLabelText("Name of this state");
    await act(async () => {
      name.focus();
      fireEvent.change(name, { target: { value: "Other" } });
    });
    await act(async () => name.blur());
    await thereIs("Other");
    await chooseF12();
    await undo();
    await thereIs("Letters");
    expect(isOpen()).toBe(true);
    isEmpty();
    expect(anyDraftHeld()).toBe(false);
  });

  test("the previous state brought back, it is over", async () => {
    await show(LETTERS);
    mockCommand("getPreviousWorkflow", async () =>
      ok({
        id: "5f1c",
        at_ms: null,
        changes: {
          keys: [],
          commands: false,
          hold_ms: null,
          defaults: false,
          mode: null,
          follows_again: false,
          names: [],
          otherwise: true,
        },
        missing: [],
        blocked: null,
      }),
    );
    mockCommand("restorePreviousWorkflow", async () => {
      now = SECOND;
      return ok({});
    });
    await becomes(LETTERS);
    await clickCircle("Letters");
    await chooseF12();
    await openPanel("template");
    await press(screen.getByRole("button", { name: "Previous State" }));
    await press(screen.getByRole("button", { name: "Bring Back" }));
    await thereIs("Second");
    expect(isOpen()).toBe(false);
    expect(anyDraftHeld()).toBe(false);
    await clickCircle("Second");
    isEmpty();
  });

  test("a picture drawn anew takes nothing: not after a change in the same field, nor with other numbers, nor once it couldn't be drawn", async () => {
    await show(LETTERS, RENAMED);
    await clickCircle("Letters");
    await chooseF12();
    const name = field().getByLabelText("Name of this state");
    await act(async () => {
      name.focus();
      fireEvent.change(name, { target: { value: "Other" } });
    });
    await act(async () => name.blur());
    await thereIs("Other");
    stands();
    await becomes(numberedAnew(RENAMED, FREE));
    stands();
    const broken = structuredClone(RENAMED);
    broken.view.diagram = null as never;
    now = broken;
    await act(async () => useSettingsStore.getState().refreshSettings());
    await until(() => screen.queryByTestId("workflow-picture") === null);
    expect(anyDraftHeld()).toBe(true);
    await becomes(RENAMED);
    expect(isOpen()).toBe(true);
    stands();
    // A click on the same state again leaves its field open.
    await clickCircle("Other");
    stands();
  });

  test("an exit still being added at another state takes nothing of what is begun since", async () => {
    await show(LETTERS);
    let store = () => {};
    mockCommand("editWorkflow", async () => {
      await new Promise<void>((done) => {
        store = done;
      });
      return ok({ told: { kind: "changed" as const }, undo: { op: "x" } });
    });
    await addState("F8");
    await clickCircle("Letters");
    await chooseF12();
    await act(async () => store());
    await pictureThere();
    expect(isOpen()).toBe(true);
    stands();
  });

  test("what is chosen in it is the same state and the same end where the numbers are others", async () => {
    await show(BOTH);
    await clickRest();
    const chosen = (name: string) =>
      field().getByRole("combobox", { name }).textContent;
    await choose("Where the new exit leads", "Letters");
    await becomes(numberedAnew(BOTH, second(STATE)));
    expect(chosen("Where the new exit leads")).toContain("Letters");
    // One that is gone is what the page proposes.
    await becomes(PLAIN);
    expect(chosen("Where the new exit leads")).toContain("a new state");
    await becomes(BOTH);
    expect(chosen("Where the new exit leads")).toContain("a new state");
  });
});

describe("what is chosen in the picture", () => {
  test("two changes taken back at once: a field stays at no other state with the same number", async () => {
    await show(LETTERS, PLAIN, SECOND, PLAIN, LETTERS);
    await removeState();
    await isGone("Letters");
    await addState("F10");
    await thereIs("Second");
    await clickCircle("Second");
    // The picture between the two is never drawn.
    let read = () => {};
    const gate = new Promise<void>((done) => {
      read = done;
    });
    mockCommand("getWorkflowView", async () => {
      await gate;
      return ok(now.view);
    });
    await undo();
    await undo();
    await act(async () => read());
    await thereIs("Letters");
    expect(isOpen()).toBe(false);
  });

  test("a picture that couldn't be read between two: the field is at its own box, or closed where that is gone", async () => {
    for (const next of [FEWER, PLAIN]) {
      await show(LETTERS);
      await clickBox("press Ctrl+F9");
      mockCommand("getWorkflowView", async () => {
        throw new Error("no answer");
      });
      await choose("Leads to", "Letters");
      await until(() => screen.queryByTestId("workflow-picture") === null);
      mockCommand("getWorkflowView", async () => ok(now.view));
      await becomes(next);
      if (next === FEWER)
        expect(
          screen.getByTestId("workflow-field").getAttribute("aria-label"),
        ).toContain("press Ctrl+F9");
      else expect(isOpen()).toBe(false);
    }
  });

  test("its state taken back while a target is chosen: the picture opens fields again", async () => {
    await show(PLAIN, LETTERS, PLAIN);
    await addState("F9");
    await thereIs("Letters");
    await clickCircle("Letters");
    await press(button("Choose in the Picture"));
    await act(async () => {
      fireEvent.keyDown(document.body, {
        key: "z",
        code: "KeyZ",
        ctrlKey: true,
      });
    });
    await isGone("Letters");
    await clickRest();
    expect(isOpen()).toBe(true);
    isEmpty();
  });

  test("closed, the field gives the focus back to its own box in the list, wherever that stands now", async () => {
    await show(LETTERS);
    const list = screen.getByTestId("workflow-list");
    list.closest("details")!.open = true;
    const rows = () => [...list.querySelectorAll("tbody tr")];
    const at = rows().findIndex((row) =>
      (row.textContent ?? "").includes("press Ctrl+F9"),
    );
    await press(
      within(rows()[at] as HTMLElement).getByRole("button", {
        name: /^Change .press/,
      }),
    );
    // Its row is another one's now.
    await becomes(FEWER);
    expect((rows()[at].textContent ?? "").includes("press Ctrl+F9")).toBe(
      false,
    );
    await press(button("Close"));
    expect(document.activeElement?.closest("tr")?.textContent).toContain(
      "press Ctrl+F9",
    );
  });
});

test("a step opened in a box stays the one opened when a step before it is taken back", async () => {
  const without = structuredClone(PLAIN);
  for (const one of [
    ...without.editing.exits,
    ...without.view.diagram.transitions,
  ])
    one.steps = (one.steps as never[]).filter(
      (step: { do?: string; action?: string }) =>
        (step.do ?? step.action) !== "post_process",
    ) as never;
  await show(PLAIN, without, PLAIN);
  const end = [...svg().querySelectorAll("[data-box]")].find((one) =>
    /post-process/.test(one.textContent ?? ""),
  )!;
  await clickOn(end.querySelector("rect")!);
  const steps = () => within(screen.getByTestId("box-steps"));
  const opened = () =>
    steps()
      .getAllByRole("button", { expanded: true })
      .map((one) => one.textContent);
  await press(steps().getByRole("button", { name: /insert/, expanded: false }));
  const before = opened();
  expect(before.length).toBe(1);
  await press(steps().getByRole("button", { name: /^Remove.*post-process/ }));
  const postProcesses = () =>
    (screen.getByTestId("box-steps").textContent ?? "").includes(
      "post-process",
    );
  await until(() => !postProcesses());
  expect(opened()).toEqual(before);
  await undo();
  await until(postProcesses);
  expect(opened()).toEqual(before);
});

/** `BOTH` with numbers and ids none of its circles and exits had before. */
const NEW_NUMBERS = structuredClone(BOTH);
{
  const circle = (n: number) => (n >= 9 ? n + 20 : n);
  const own = BOTH.editing.exits.filter(
    (one) => byItsKey(one) || one.id.startsWith(SECOND_ID),
  );
  const id = (was: string) =>
    own.some((one) => one.id === was) ? `new-${was}` : was;
  const { view, editing } = NEW_NUMBERS;
  for (const one of view.diagram.states) one.circle = circle(one.circle);
  for (const one of view.diagram.transitions)
    one.exit = one.exit && id(one.exit);
  editing.circles = editing.circles.map(circle);
  for (const one of [...editing.circle_names, ...editing.keys_at])
    one.circle = circle(one.circle);
  for (const one of editing.exits)
    Object.assign(one, {
      id: id(one.id),
      from: circle(one.from),
      to: circle(one.to),
    });
}

describe("numbers no circle had before", () => {
  test("a form open meanwhile names the same states and is drawn at once", async () => {
    await show(BOTH);
    await clickRest();
    await chooseF12();
    await choose("Where the new exit leads", "Second");
    const leads = () =>
      field().getByRole("combobox", { name: "Where the new exit leads" })
        .textContent;
    expect(leads()).toContain("Second");
    for (const state of [NEW_NUMBERS, BOTH, NEW_NUMBERS]) {
      await becomes(state);
      stands();
      expect(leads()).toContain("Second");
    }
    await clickCircle("Letters");
    await press(
      field().getByRole("button", { name: /^Commands from outside/ }),
    );
    await press(button("Add a Command"));
    const command = () => screen.getByTestId("workflow-add-command");
    const said = () =>
      within(command())
        .getAllByRole("combobox")
        .map((one) => one.textContent)
        .join("|")
        .replace(/State \d+/g, "State");
    const before = said();
    await becomes(BOTH);
    expect(said()).toBe(before);
    await becomes(NEW_NUMBERS);
    expect(said()).toBe(before);
  });
});

describe("whatever one does in whatever order", () => {
  // The second description of what holds, beside the page's own: what is begun
  // is there exactly as long as the field stays open at the part it was begun
  // at, and "Undo" ends it.
  test("a form shows what was begun since it opened, and nothing else", async () => {
    let seed = 1;
    const oneOf = <T,>(all: T[]): T => {
      seed = (seed * 48271) % 2147483647;
      return all[seed % all.length];
    };
    for (seed of [789, 31, 4242]) {
      await show(BOTH);
      let at: string | null = null;
      let begun = false;
      let leads = false;
      let undoes = 0;
      const did: string[] = [];
      const opens = (part: string) => {
        if (at !== part) begun = leads = false;
        at = part;
      };
      for (let step = 0; step < 45; step++) {
        const ways = ["rest", "Letters", "Second", "box", "drawn", "numbers"];
        if (at !== null) ways.push("cross", "Escape");
        if (at !== null && at !== "box" && !begun) ways.push("key", "key");
        if (at === "rest" && !leads) ways.push("leads", "leads");
        if (undoes > 0) ways.push("undo");
        if (at === "rest" && begun) ways.push("add");
        const way = oneOf(ways);
        did.push(way);
        if (way === "rest") {
          await clickRest();
          opens("rest");
        } else if (way === "Letters" || way === "Second") {
          await clickCircle(way);
          opens(way);
        } else if (way === "box") {
          await clickBox("press Ctrl+F9");
          opens("box");
        } else if (way === "drawn") await becomes(now);
        else if (way === "numbers")
          await becomes(
            oneOf(
              [BOTH, NEW_NUMBERS, numberedAnew(BOTH, second(STATE))].filter(
                (one) => one !== now,
              ),
            ),
          );
        else if (way === "cross") {
          await press(button("Close"));
          at = null;
        } else if (way === "Escape") {
          await act(async () => {
            fireEvent.keyDown(document.body, { key: "Escape" });
          });
          at = null;
        } else if (way === "key") {
          await chooseF12();
          begun = true;
        } else if (way === "leads") {
          await choose("Where the new exit leads", "Second");
          leads = true;
        } else if (way === "undo") {
          await undo();
          await pictureThere();
          undoes -= 1;
          begun = leads = false;
        } else {
          // The program answers with the workflow as it is, without a box for
          // the key, so none opens.
          await press(button("Add"));
          await pictureThere();
          undoes += 1;
          at = null;
        }
        if (at === null) begun = leads = false;
        const form = at !== null && at !== "box";
        const target = () =>
          field().getByRole("combobox", { name: "Where the new exit leads" })
            .textContent ?? "";
        expect({
          did: did.slice(-6),
          open: isOpen(),
          key: form && field().queryAllByText("Key: F12").length > 0,
          leads: at === "rest" && target().includes("Second"),
          held: anyDraftHeld(),
        }).toEqual({
          did: did.slice(-6),
          open: at !== null,
          key: begun,
          leads,
          held: begun || leads,
        });
      }
    }
  });
});
