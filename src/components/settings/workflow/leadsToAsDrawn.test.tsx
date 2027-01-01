// DanyWhere: the list "Leads to" offers every state one can choose in the
// diagram and no other (user, 2027-01-01), counted at every transition of the
// three templates on each system and of a workflow with many keys, and in the
// compact diagram, which leaves out the states a tapped key is down in.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import storedTemplates from "@/lib/workflowDiagram/testdata/templates.json";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { editingOfView } from "@/test/workflowEditing";
import tapCases from "../../../../src-tauri/crates/danywhere-core/src/workflow/page/tests/tap_instead_cases.json";
import { pretended, type Stored } from "./testdata/factoryWorkflows";
import { editingOf as pretendedEditing, viewOf } from "./testdata/pretendCore";
import storedViews from "./testdata/views.json";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(600_000);
afterEach(() => {
  cleanup();
  localStorage.clear();
});

const TEMPLATES = storedTemplates as unknown as Record<string, WorkflowView>;
const VIEWS = {
  ...TEMPLATES,
  "users-keys": (storedViews as unknown as Record<string, WorkflowView>)[
    "users-keys"
  ],
};

/** What the page reads beside `view`: as in the program's files, no command
 * stands where only the release of an end's keys is still to come. */
const editingOf = (view: WorkflowView): WorkflowEditing => {
  const editing = editingOfView(view);
  const idle = view.diagram.states
    .filter(({ circle, phase }) => circle !== 0 && phase === "idle")
    .map(({ circle }) => circle);
  return {
    ...editing,
    exits: editing.exits.filter(
      ({ on, from }) => on !== "command" || !idle.includes(from),
    ),
  };
};

const show = async (
  view: WorkflowView,
  editing: WorkflowEditing,
  compact = false,
) => {
  setOsType("macos");
  localStorage.setItem("danywhere.workflow.compact", String(compact));
  mockCommand("getWorkflowView", async () => ok(view));
  mockCommand("getWorkflowEditing", async () => editing);
  mockCommand("checkWorkflowEdit", async () => null);
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
};
/** The boxes or states one can click, which have a shape. */
const parts = (kind: "box" | "state") =>
  [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll(`svg [data-${kind}]`),
  ].filter((part) => part.querySelector("rect, circle"));
const click = async (part: Element) => {
  const on = part.querySelector("rect, circle")!;
  const at = { button: 0, clientX: 10, clientY: 10 };
  await act(async () => {
    fireEvent.pointerDown(on, at);
    fireEvent.pointerUp(on, at);
  });
};
const field = () => within(screen.getByTestId("workflow-field"));
const byNumber = (a: number, b: number) => a - b;
/** The numbers of the states in the diagram, any of which a click chooses; rest
 * has none there. */
const numberOf = (state: Element) =>
  Number(/\d+/.exec(drawnTexts(state)[0]?.textContent ?? "")?.[0] ?? 0);
const drawn = () => [...new Set(parts("state").map(numberOf))].sort(byNumber);
/** The numbers a list names; of a state drawn several times each. */
const offered = async (name: string | RegExp) => {
  const list = field().getByRole("combobox", { name });
  await press(list);
  const all = screen
    .getAllByRole("option")
    .map((one) => document.getElementById(`${one.id}-label`)!.textContent!);
  await press(list);
  return [...new Set(all.join(" ").match(/\d+/g)!.map(Number))].sort(byNumber);
};

/** The transitions whose list offers other states than the diagram shows:
 * which it leaves out, and which it has more. */
const unlikeDrawn = async () => {
  const states = drawn();
  const boxes = parts("box").length;
  expect(boxes).toBeGreaterThan(3);
  const other: unknown[] = [];
  for (let at = 0; at < boxes; at += 1) {
    await click(parts("box")[at]);
    const list = await offered("Leads to");
    if (list.join() !== states.join())
      other.push([
        screen.getByTestId("workflow-field").getAttribute("aria-label"),
        states.filter((one) => !list.includes(one)),
        list.filter((one) => !states.includes(one)),
      ]);
  }
  return other;
};

for (const [name, view] of Object.entries(VIEWS))
  test(`${name}: list and diagram offer the same states at every transition`, async () => {
    await show(view, editingOf(view));
    expect(await unlikeDrawn()).toEqual([]);
  });

test("the same in the compact diagram", async () => {
  const workflow = pretended({
    exits: tapCases[2].after as Stored["exits"],
  });
  const view = viewOf(workflow);
  await show(view, pretendedEditing(workflow), true);
  expect(drawn().length).toBeLessThan(view.diagram.states.length);
  expect(await unlikeDrawn()).toEqual([]);
});

const MACOS = TEMPLATES["template-one_key_tap_post_processes-macos"];

test("every state of the diagram is taken as one clicks it there", async () => {
  await show(MACOS, editingOf(MACOS));
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: null }),
  );
  await click(parts("box")[0]);
  const before = callsOf("editWorkflow").length;
  const states = parts("state").map(numberOf);
  for (let at = 0; at < states.length; at += 1) {
    await press(field().getByRole("button", { name: "Choose in the Picture" }));
    await click(parts("state")[at]);
    await settle();
  }
  const led = callsOf("editWorkflow").slice(before);
  const { states: all } = MACOS.diagram;
  expect(led.map(([, edit]) => (edit as { to: unknown }).to)).toEqual(
    states.map((number) => ({
      circle: all.find((one) => (one.number ?? one.circle) === number)!.circle,
    })),
  );
});

test("a new transition, a new command and a command there is are led to the same states", async () => {
  await show(MACOS, editingOf(MACOS));
  const states = drawn();
  await click(parts("state")[1]);
  await press(field().getByRole("button", { name: "Add a Transition" }));
  expect(await offered("Leads to")).toEqual(states);
  await press(field().getByRole("button", { name: "Cancel" }));
  await click(parts("state")[1]);
  await press(field().getByRole("button", { name: /^Commands from/ }));
  expect(await offered(/^--toggle-transcription in .*: Leads to$/)).toEqual(
    states,
  );
  // A new one where there is none yet.
  const { circle } = MACOS.diagram.states.find(
    ({ circle, phase }) => circle !== 0 && phase === "idle",
  )!;
  await click(parts("state").find((one) => numberOf(one) === circle)!);
  await press(field().getByRole("button", { name: /^Commands from/ }));
  await press(field().getByRole("button", { name: "Add a Command" }));
  expect(await offered("Where the new transition leads")).toEqual(states);
});
