// DanyWhere: what is begun on the page "Workflow" and not added yet is in no
// field a restart into a package Homebrew, apt or dnf replaced would find:
// the page keeps it (`useScopedDraft`). The backend hears of it as of text
// typed and not saved (`useUnsavedInputNote`): the restart by itself waits
// for it, and "Restart Now" says that it goes.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { useUnsavedInputNote } from "@/hooks/useUnsavedInputNote";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { noteShown, useScopedDrafts } from "@/stores/scopedDraftStore";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { drawnAlone } from "@/test/workflowWays";
import { WorkflowSettings } from "./WorkflowSettings";
import states from "./testdata/states.json";

setDefaultTimeout(60_000);
// What a failed test leaves begun or asked is no other test's.
afterEach(async () => {
  await act(async () => useWorkflowGuard.getState().asked?.answer(false));
  cleanup();
  useScopedDrafts.setState({ drafts: {} });
});

const STATES = states as unknown as {
  view: WorkflowView;
  editing: WorkflowEditing;
}[];
/** Rest and circles with a recording alone, and the same with the state
 * "Letters" beside them (`testdata/state-edits.json`). */
const WITHOUT_STATE = 0;
const WITH_STATE = 2;
/** The same with a second state beside it, both without a name and with the
 * same way back, which the picture draws as one circle. */
const ONE_CIRCLE_FOR_TWO = STATES.length;
/** The state alone, without its name. */
const WITHOUT_NAME = STATES.length + 1;
const unnamed = structuredClone(STATES[WITH_STATE]);
unnamed.editing.circle_names = [];
const doubled = structuredClone(unnamed);
{
  const { states, transitions } = doubled.view.diagram;
  const at = states.findIndex(({ circle }) => circle === 9);
  states.push({ ...states[at], circle: 10 });
  const second = states.length - 1;
  const [into, back] = ["w1", "w2"].map(
    (id) => transitions.find(({ exit }) => exit === id)!,
  );
  transitions.push(
    {
      ...into,
      exit: "w3",
      keys: "ctrl+f10",
      main_key: "f10",
      to: second,
    },
    { ...back, exit: "w4", from: second },
  );
  const { circles, exits } = doubled.editing;
  circles.push(10);
  const [wayIn, wayBack] = ["w1", "w2"].map(
    (id) => exits.find((exit) => exit.id === id)!,
  );
  exits.push(
    { ...wayIn, id: "w3", keys: "ctrl+f10", to: 10 },
    { ...wayBack, id: "w4", from: 10 },
  );
}
STATES.push(doubled, unnamed);

const Window = () => {
  useUnsavedInputNote();
  return <WorkflowSettings />;
};

/** What the backend heard last: whether the window holds something a restart
 * by itself waits for, and whether one asked for loses any of it. */
const told = () => callsOf("noteUnsavedInput").slice(-1)[0];
const HELD: [boolean, boolean] = [true, true];
const NOTHING: [boolean, boolean] = [false, false];

/** The workflow the program has; the next change makes it `next`. */
let now = 0;
let next = 0;
const show = async (state: number) => {
  cleanup();
  setOsType("linux");
  now = next = state;
  mockCommand("getWorkflowView", async () => ok(STATES[now].view));
  mockCommand("getWorkflowEditing", async () => STATES[now].editing);
  mockCommand("editWorkflow", async () => {
    const undone = now;
    now = next;
    next = undone;
    return ok({ told: { kind: "changed" as const }, undo: { op: "replace" } });
  });
  await renderPage(<Window />, {
    settings: settingsWith(),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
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
const circles = () => [...svg().querySelectorAll("[data-state]")];
const letters = () =>
  circles().find((one) => (one.textContent ?? "").includes("Letters"));
const clickCircle = (circle: Element) =>
  clickOn(circle.querySelector("circle")!);
const rest = () => svg().querySelector('[data-state="0"]')!;
/** A circle in which a recording runs. */
const recording = () => svg().querySelector('[data-state="1"]')!;
const removeWayIn = async () => {
  const box = [...svg().querySelectorAll("[data-box]")].find((one) =>
    [...one.querySelectorAll("text")]
      .map((text) => text.textContent)
      .join("|")
      .startsWith("press Ctrl+F9"),
  )!;
  await clickOn(box.querySelector("rect")!);
  await press(button("Remove Exit"));
};

const field = () => within(screen.getByTestId("workflow-field"));
const button = (name: string) => field().getByRole("button", { name });
const choose = async (name: string, option: string) => {
  await press(field().getByRole("combobox", { name }));
  await press(
    screen
      .getAllByRole("option")
      .find((one) => (one.textContent ?? "").includes(option))!,
  );
};
const chooseKey = async () => {
  await press(button("Choose Key"));
  await pressKeys("ControlLeft", "F7");
};

describe("begun on the page Workflow and not added", () => {
  test("a key chosen for a new exit counts, also with its field closed, until it is cancelled", async () => {
    await show(WITHOUT_STATE);
    await clickCircle(rest());
    expect(told()).toEqual(NOTHING);
    await chooseKey();
    expect(told()).toEqual(HELD);
    await press(button("Close"));
    expect(told()).toEqual(HELD);
    // A restart asked for has the field left first, which adds nothing.
    await act(async () =>
      emitEvent("unsavedInputAsked", { asked: 4, leave_field: true }),
    );
    await until(() => callsOf("answerUnsavedInput").length > 0);
    expect(callsOf("answerUnsavedInput")).toEqual([[4, true]]);
    expect(callsOf("editWorkflow")).toEqual([]);
    await clickCircle(rest());
    await press(button("Cancel"));
    expect(told()).toEqual(NOTHING);
  });

  test("added, it counts no more", async () => {
    await show(WITHOUT_STATE);
    next = WITH_STATE;
    await clickCircle(rest());
    await chooseKey();
    expect(told()).toEqual(HELD);
    await press(button("Add"));
    expect(told()).toEqual(NOTHING);
  });

  test("a choice alone counts, and chosen back it doesn't", async () => {
    await show(WITHOUT_STATE);
    await clickCircle(rest());
    await choose("Does", "start text recording");
    expect(told()).toEqual(HELD);
    await choose("Does", "only switch");
    // What it leads to is what the page proposes again.
    expect(told()).toEqual(NOTHING);
  });

  test("what the page proposes anyway, chosen by hand, doesn't count", async () => {
    await show(WITHOUT_STATE);
    await clickCircle(rest());
    await choose("Where the new exit leads", "a new state");
    expect(told()).toEqual(NOTHING);
    await chooseKey();
    expect(told()).toEqual(HELD);
  });

  test("nor does the way back of a new circle that is no longer chosen", async () => {
    await show(WITH_STATE);
    await clickCircle(recording());
    await choose("Where the new exit leads", "a new state");
    await press(
      within(screen.getByTestId("workflow-new-state")).getByRole("button", {
        name: "Choose Key",
      }),
    );
    await pressKeys("ControlLeft", "F7");
    expect(told()).toEqual(HELD);
    await choose("Where the new exit leads", "rest");
    expect(told()).toEqual(NOTHING);
    await clickCircle(letters()!);
    await choose("Where the new exit leads", "a new state");
    await choose("After that back to", "rest");
    expect(told()).toEqual(HELD);
    await choose("Where the new exit leads", "rest");
    expect(told()).toEqual(NOTHING);
  });

  test("while the picture can't be drawn or its circles aren't known, it still counts", async () => {
    for (const fails of ["editing", "picture"]) {
      await show(WITH_STATE);
      await clickCircle(letters()!);
      await chooseKey();
      await press(button("Close"));
      expect(told()).toEqual(HELD);
      const asked = callsOf("getWorkflowEditing").length;
      if (fails === "editing")
        mockCommand("getWorkflowEditing", async () => {
          throw new Error("no answer");
        });
      else
        mockCommand("getWorkflowView", async () => {
          const view = structuredClone(STATES[now].view);
          view.diagram = null as never;
          return ok(view);
        });
      await removeWayIn();
      await until(() => callsOf("getWorkflowEditing").length > asked);
      await act(async () => {
        await new Promise((done) => setTimeout(done, 1500));
      });
      expect([fails, told()]).toEqual([fails, HELD]);
      await act(async () => useScopedDrafts.setState({ drafts: {} }));
    }
  });

  test("the picture draws its circle and another as one, or apart again: it is there and counts", async () => {
    await show(WITHOUT_NAME);
    next = ONE_CIRCLE_FOR_TWO;
    const state = () => svg().querySelector('[data-state="9"]')!;
    const drawnBefore = drawnAlone();
    await clickCircle(state());
    await chooseKey();
    await press(
      field().getByRole("button", { name: /^Commands from outside/ }),
    );
    await press(button("Add a Command"));
    const command = () => screen.queryByTestId("workflow-add-command");
    await press(within(command()!).getByRole("combobox", { name: "Command" }));
    await press(
      screen
        .getAllByRole("option")
        .find((one) => one.textContent === "--toggle-post-process")!,
    );
    // The second state comes by an exit at rest.
    await clickCircle(rest());
    await chooseKey();
    await press(button("Add"));
    await until(() => drawnAlone() !== drawnBefore);
    expect(told()).toEqual(HELD);
    const bothThere = async () => {
      await clickCircle(state());
      expect(field().getByText("Key: Ctrl+F7")).toBeTruthy();
      if (!command())
        await press(
          field().getByRole("button", { name: /^Commands from outside/ }),
        );
      expect(command()?.textContent).toContain("--toggle-post-process");
    };
    await bothThere();
    await press(screen.getByRole("button", { name: "Undo" }));
    await until(() => drawnAlone() === drawnBefore);
    expect(told()).toEqual(HELD);
    await bothThere();
    await press(within(command()!).getByRole("button", { name: "Cancel" }));
    expect(told()).toEqual(HELD);
    await press(button("Cancel"));
    expect(told()).toEqual(NOTHING);
  });

  test("so does a new exit out of a circle with a recording", async () => {
    await show(WITHOUT_STATE);
    await clickCircle(recording());
    expect(told()).toEqual(NOTHING);
    await chooseKey();
    expect(told()).toEqual(HELD);
    await press(button("Close"));
    expect(told()).toEqual(HELD);
    await clickCircle(recording());
    await press(button("Cancel"));
    expect(told()).toEqual(NOTHING);
  });

  test("a command from outside counts once something is chosen, not as its form opens", async () => {
    await show(WITH_STATE);
    await clickCircle(letters()!);
    await press(
      field().getByRole("button", { name: /^Commands from outside/ }),
    );
    await press(button("Add a Command"));
    expect(told()).toEqual(NOTHING);
    const form = within(screen.getByTestId("workflow-add-command"));
    await press(form.getByRole("combobox", { name: "Command" }));
    await press(
      screen
        .getAllByRole("option")
        .find((one) => one.textContent === "--toggle-post-process")!,
    );
    expect(told()).toEqual(HELD);
    await press(form.getByRole("button", { name: "Cancel" }));
    expect(told()).toEqual(NOTHING);
  });

  test("at a circle that is gone, where nobody can add or cancel it, it holds nothing up, and does again once the circle is back", async () => {
    await show(WITH_STATE);
    next = WITHOUT_STATE;
    await clickCircle(letters()!);
    await chooseKey();
    await press(button("Close"));
    expect(told()).toEqual(HELD);
    await removeWayIn();
    await until(() => letters() === undefined);
    expect(told()).toEqual(NOTHING);
    await press(screen.getByRole("button", { name: "Undo" }));
    await until(() => letters() !== undefined);
    expect(told()).toEqual(HELD);
    await clickCircle(letters()!);
    expect(field().getByText("Key: Ctrl+F7")).toBeTruthy();
    await press(button("Cancel"));
    expect(told()).toEqual(NOTHING);
  });
});

test("a change that waits for the answer whose workflow it replaces counts until it is answered", async () => {
  await show(WITH_STATE);
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers: ["default"],
    follows: [],
    undo: [],
  }));
  await removeWayIn();
  await until(() => useWorkflowGuard.getState().asked !== null);
  expect(told()).toEqual(HELD);
  await act(async () => useWorkflowGuard.getState().asked!.answer(false));
  expect(told()).toEqual(NOTHING);
  expect(callsOf("editWorkflow")).toEqual([]);
});

test("of two forms that come under one name, what is begun wins over what was chosen back, whichever is older", () => {
  const begun = { value: "begun", unsaved: true };
  const back = { value: "chosen back", unsaved: false };
  const cases: Record<string, typeof begun>[] = [
    { "9": begun, "9,10": back },
    { "9,10": back, "9": begun },
    { "9": back, "10": begun },
  ];
  for (const names of cases) {
    useScopedDrafts.setState({ drafts: { defaults: names } });
    noteShown("defaults", "", () => "9,10");
    const { drafts } = useScopedDrafts.getState();
    expect(drafts.defaults["9,10"].value).toBe("begun");
    expect(drafts.defaults["9,10"].outOfSight ?? false).toBe(false);
  }
});
