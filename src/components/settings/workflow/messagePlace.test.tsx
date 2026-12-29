// DanyWhere: what came of a change on the page "Workflow" is said once, and
// in a field only what was changed there, while nothing in it waits for
// "Add": a form that says "Saved." reads as if it were done. Above the
// diagram it says the same, beside "Undo". The program's side is
// `pretendCore.ts`.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { useState } from "react";
import { ADD_ACTION, inActions } from "@/test/keyForm";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { useScopedDrafts } from "@/stores/scopedDraftStore";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";

setDefaultTimeout(120_000);
afterEach(() => {
  cleanup();
  useScopedDrafts.setState({ drafts: {} });
});

type Way = [from: number, on: string, keys: string, to: number];
const made = (ways: Way[], names: [number, string][]): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: [
      ...ways.map(
        ([from, on, keys, to]): WorkflowEdit => ({
          op: "add_exit",
          from: { circle: from },
          on,
          keys,
          to: { circle: to },
          steps: [],
          like: null,
        }),
      ),
      ...names.map(
        ([circle, name]): WorkflowEdit => ({
          op: "set_circle_name",
          circle: { circle },
          name,
        }),
      ),
    ],
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};

/** Into "Off" and back by ⌥ Space, and there the space bar down into a state
 * "Held" and, let go of, into another one, "Dead", with no way out. */
const WORKFLOW = made(
  [
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
    [2, "press", "alt+space", 3],
    [3, "release", "alt+space", 0],
    [2, "press", "space", 4],
    [4, "release", "space", 5],
  ],
  [
    [2, "Off"],
    [4, "Held"],
    [5, "Dead"],
  ],
);

/** What the page is shown of `workflow`: from "Dead" no key leads back to rest,
 * and an exit can be added there. */
const shown = (workflow: Pretended) => {
  const view = viewOf(workflow);
  const state = view.diagram.states.findIndex(({ circle }) => circle === 5);
  if (state !== -1 && !workflow.exits.some(({ from }) => from === 5))
    view.no_way_to_rest = [{ state, mend: state }];
  return view;
};

const WORK = "work";
/** The page of the defaults, or of the profile it is turned to. */
let turnTo: (scope: Scope) => void = () => {};
const Page = () => {
  const [scope, setScope] = useState<Scope>(DEFAULTS_SCOPE);
  turnTo = setScope;
  return (
    <SettingsScopeProvider scope={scope}>
      <WorkflowSettings />
    </SettingsScopeProvider>
  );
};

let stored = WORKFLOW;
/** What the program turns the next change down with. */
let refuses: string | null = null;
/** Holds the answer to a change back until it is given. */
let held: (() => void)[] | null = null;
const show = async () => {
  cleanup();
  setOsType("macos");
  stored = WORKFLOW;
  refuses = null;
  held = null;
  mockCommand("getWorkflowView", async () => ok(shown(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
  mockCommand("editWorkflow", async (_scope, edit) => {
    const [code, waits] = [refuses, held];
    if (waits) await new Promise<void>((resolve) => waits.push(resolve));
    if (code !== null) return err(code);
    const undone = (edit as { back?: Pretended }).back;
    const was = stored;
    const next = undone ?? editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" as const },
      undo: { back: was } as never,
    });
  });
  await renderPage(<Page />, {
    settings: settingsWith({ profiles: [{ id: WORK, name: "Work" }] }),
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};

const until = async (ready: () => boolean) => {
  for (let i = 0; i < 400 && !ready(); i++)
    await act(async () => {
      await new Promise((done) => setTimeout(done, 25));
    });
  expect(ready()).toBe(true);
};
const picture = () => screen.getByTestId("workflow-picture");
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
    [...picture().querySelectorAll("svg [data-box]")]
      .find((one) =>
        [...one.querySelectorAll("text")]
          .map((text) => text.textContent)
          .join(" ")
          .replace(/\s+/g, " ")
          .trim()
          .startsWith(event),
      )!
      .querySelector("rect")!,
  );
const openState = (name: string) =>
  point(
    [...picture().querySelectorAll("svg [data-state]")]
      .find((one) => one.textContent?.includes(name))!
      .querySelector("circle")!,
  );
const field = () => within(screen.getByTestId("workflow-field"));
const title = () =>
  screen.queryByTestId("workflow-field")?.getAttribute("aria-label") ?? null;
const button = (name: string) => field().getByRole("button", { name });
const choose = async (from: HTMLElement, label: string) => {
  await press(from);
  await press(
    screen
      .getAllByRole("option")
      .find(
        (one) =>
          document.getElementById(`${one.id}-label`)?.textContent === label,
      )!,
  );
  await settle();
};
/** Gives the box whose field is open the action `label`. */
const act1 = (label: string) =>
  choose(inActions().getByRole("combobox", { name: ADD_ACTION }), label);
const type = async (name: string) => {
  // The state's own name.
  const text = field().getAllByRole("textbox")[0];
  await act(async () => {
    text.focus();
    fireEvent.change(text, { target: { value: name } });
  });
  return text;
};
const rename = async (name: string) => {
  const text = await type(name);
  await act(async () => fireEvent.keyDown(text, { key: "Enter" }));
  await settle();
};
/** Begins a box in the field that is open, by its key. */
const begin = async () => {
  await press(button("Add a Box"));
  await press(button("Choose Key"));
  await pressKeys("F8");
};
/** Chooses in what is begun all that "Add" still waits for, and presses it. */
const addIt = async () => {
  const list = (name: string) => field().getByRole("combobox", { name });
  await choose(list("Event"), "tap");
  await choose(list("Leads to"), "a new state");
  await press(button("Add"));
};

const saysIn = (part: Element | null) =>
  part?.querySelector('[data-testid="workflow-message"]')?.textContent ?? null;
/** What the open field says came of a change, and what stands above the
 * diagram. */
const inField = () => saysIn(screen.queryByTestId("workflow-field"));
const above = () => saysIn(screen.getByTestId("workflow-messages"));

describe("a form that waits for “Add”", () => {
  /** The space bar's box gets a recording, and its end is to be added. */
  const askedForEnd = async () => {
    await show();
    await openBox("release Space");
    await act1("start text recording");
    // The state it leads to has no key yet; the person opens it for one.
    await openState("5");
    await begin();
  };

  test("doesn't say of itself that the action before it is saved", async () => {
    await askedForEnd();
    expect(button("Add")).toBeTruthy();
    // It was said in the field of that box, which is closed.
    expect([inField(), above()]).toEqual([null, null]);
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(false);
  });

  test("added at once after it, the second says so in the field of its own box", async () => {
    await askedForEnd();
    await addIt();
    await until(() => screen.queryByTestId("workflow-box") !== null);
    expect(field().getByTestId("workflow-box")).toBeTruthy();
    expect([inField(), above()]).toEqual(["Saved.", null]);
  });

  test("nor that the action was taken back", async () => {
    await show();
    await openState("Off");
    await rename("On");
    await begin();
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    await settle();
    // What is begun stays, and "Undone." below it would be read as its own.
    expect([inField(), above()]).toEqual([null, "Undone."]);
    await askedForEnd();
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    await settle();
    expect(title()).not.toBe(null);
    expect([inField(), above()]).toEqual([null, "Undone."]);
  });

  test("says itself why it wasn't added, and that goes once another one is begun", async () => {
    await askedForEnd();
    refuses = "key-already-held:f9";
    await addIt();
    await settle();
    expect(inField()).toMatch(/^Not saved: /);
    expect(above()).toBe(null);
    await press(button("Cancel"));
    await openState("Off");
    expect([inField(), above()]).toEqual([null, null]);
  });

  test("where no key leads back to rest none is begun by itself, so a change of that field is said in it", async () => {
    await show();
    await openState("Dead");
    await rename("End");
    expect(title()).toContain("End");
    expect(screen.queryByTestId("workflow-add") === null).toBe(true);
    expect([inField(), above()]).toEqual(["Saved.", null]);
  });

  test("begun after a change, it ends what was said of that one; a change still under way then is said above", async () => {
    await show();
    await openState("Off");
    await rename("On");
    expect([inField(), above()]).toEqual(["Saved.", null]);
    await begin();
    expect([inField(), above()]).toEqual([null, null]);
    await press(button("Cancel"));
    await openState("On");
    held = [];
    await rename("Off");
    expect(held.length).toBe(1);
    await begin();
    expect([inField(), above()]).toEqual([null, null]);
    await act(async () => held!.shift()!());
    await settle();
    expect(button("Add")).toBeTruthy();
    expect([inField(), above()]).toEqual([null, "Saved."]);
  });

  test("the one for a command waits as it is proposed; cancelled, it doesn't", async () => {
    await show();
    await openState("Off");
    await press(
      field().getByRole("button", { name: /^Commands from outside \(/ }),
    );
    await press(button("Add a Command"));
    await rename("On");
    expect([inField(), above()]).toEqual([null, "Saved."]);
    await press(
      field().getAllByRole("button", { name: "Cancel" }).slice(-1)[0],
    );
    await rename("Off");
    expect([inField(), above()]).toEqual(["Saved.", null]);
  });

  test("cancelled and opened again, nothing waits in the field any more", async () => {
    await show();
    await openState("Off");
    await begin();
    await press(button("Cancel"));
    await openState("Off");
    expect([inField(), above()]).toEqual([null, null]);
    await rename("On");
    expect([inField(), above()]).toEqual(["Saved.", null]);
  });
});

describe("the answer to a change that comes once another field is open", () => {
  const renamedLate = async () => {
    await show();
    await openState("Off");
    held = [];
    await rename("On");
    expect(held.length).toBe(1);
    await openState("Held");
    expect([inField(), above()]).toEqual([null, null]);
  };
  const answered = async () => {
    await act(async () => held!.shift()!());
    await settle();
  };

  test("is said above the diagram, not in that field", async () => {
    await renamedLate();
    await answered();
    expect(title()).toContain("Held");
    expect([inField(), above()]).toEqual([null, "Saved."]);
    // The next change is that field's own.
    held = null;
    await rename("Down");
    expect([inField(), above()]).toEqual(["Saved.", null]);
  });

  test("nor is why it was turned down", async () => {
    await show();
    await openState("Off");
    held = [];
    refuses = "gone";
    await rename("On");
    await openBox("release Space");
    await answered();
    expect(inField()).toBe(null);
    expect(above()).toMatch(/isn't there any more/);
  });

  test("is said nowhere once the page shows another layer", async () => {
    await renamedLate();
    await act(async () => turnTo({ kind: "profile", id: WORK }));
    await until(() => screen.queryByTestId("workflow-picture") !== null);
    await settle();
    await openState("Off");
    await answered();
    expect([inField(), above()]).toEqual([null, null]);
  });
});

test("what a layer's field said is not said in the other layer's", async () => {
  await show();
  await openState("Off");
  await rename("On");
  expect([inField(), above()]).toEqual(["Saved.", null]);
  await act(async () => turnTo({ kind: "profile", id: WORK }));
  await until(() => screen.queryByTestId("workflow-picture") !== null);
  await settle();
  expect(above()).toBe(null);
  await openState("On");
  expect([inField(), above()]).toEqual([null, null]);
});
