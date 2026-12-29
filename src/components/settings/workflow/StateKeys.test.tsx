// DanyWhere: a state on the page "Workflow" added, named, found, chosen as a
// target and taken away without a mouse, on macOS, where the page itself
// goes to each control with Tab: what one stands on, what a screen reader
// hears there, and what goes to the program. The workflows and the changes
// are those of `StateExitField.test.tsx`.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
} from "@testing-library/react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { settingsWith } from "@/test/fixtures";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { setOsType } from "@/test/tauri-mock";
import { pressKeys, renderPage, settle } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { WorkflowSettings } from "./WorkflowSettings";
import changes from "./testdata/state-edits.json";
import states from "./testdata/states.json";

setDefaultTimeout(60_000);
afterEach(cleanup);

const STATES = states as unknown as {
  names: Record<string, unknown>;
  view: WorkflowView;
  editing: WorkflowEditing;
}[];
const UNDO = { op: "replace", workflow: { format: 1 }, entries: [] };
const at = (name: string) => changes.findIndex((one) => one.name === name);
/** The change `n` of the file, with this system's exits and circles. */
const change = (n: number): unknown =>
  JSON.parse(JSON.stringify(changes[n].edit), (_, value: unknown) =>
    typeof value === "string" && value.startsWith("$")
      ? STATES[n].names[value]
      : value,
  );

/** The number of the state with a name of its own in the workflow `n`. */
const own = (n: number) => STATES[n].editing.circle_names[0].circle;
/** The number of the state that pressing `key` leads to from there. */
const downFrom = (n: number, key: string) => {
  const { states: circles, transitions } = STATES[n].view.diagram;
  const press = transitions.find(
    ({ from, on, main_key }) =>
      circles[from].circle === own(n) && on === "press" && main_key === key,
  )!;
  return circles[press.to!].circle;
};

let before = 0;
const edits = () =>
  callsOf("editWorkflow")
    .slice(before)
    .map(([, edit]) => edit as unknown);
/** The page before the change `n`, the keyboard at rest in the picture; the
 * next workflow is there once a change was made. */
const show = async (n: number) => {
  setOsType("macos");
  let now = n;
  before = callsOf("editWorkflow").length;
  mockCommand("getWorkflowView", async () => ok(STATES[now].view));
  mockCommand("getWorkflowEditing", async () => STATES[now].editing);
  mockCommand("editWorkflow", async () => {
    now += 1;
    return ok({ told: { kind: "changed" as const }, undo: UNDO });
  });
  await renderPage(<WorkflowSettings />, { settings: settingsWith({}) });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await act(async () => frame().focus());
  await key("Home");
};
const frame = () => screen.getByTestId("workflow-picture");
const inPicture = () => document.activeElement === frame();
const sentence = () => screen.getByTestId("workflow-stand").textContent ?? "";
const drawnWith = (name: string, there = true) =>
  waitFor(
    () =>
      expect(
        [...frame().querySelectorAll("text")].some((one) =>
          one.textContent?.includes(name),
        ),
      ).toBe(there),
    { timeout: 20_000 },
  ).then(settle);

/** A key pressed on what has the focus; on a button Enter and Space press
 * it, as in a browser, unless the page took the key. */
const key = async (name: string, init: KeyboardEventInit = {}) => {
  await act(async () => {
    const on = document.activeElement ?? document.body;
    const left = fireEvent.keyDown(on, { key: name, ...init });
    if (left && on instanceof HTMLButtonElement && /^(Enter| )$/.test(name))
      on.click();
    fireEvent.keyUp(document.activeElement ?? document.body, {
      key: name,
      ...init,
    });
  });
  await settle();
};
const onNow = () => {
  const on = document.activeElement as HTMLElement;
  const label = on instanceof HTMLInputElement ? on.labels?.[0] : null;
  return (label ?? on).getAttribute("aria-label") ?? (label ?? on).textContent;
};
/** Tab until one is on `name`; with Shift in `init` back to it. */
const tabTo = async (name: string | RegExp, init: KeyboardEventInit = {}) => {
  const seen: (string | null)[] = [onNow()];
  const there = () =>
    typeof name === "string" ? onNow() === name : name.test(onNow() ?? "");
  for (let i = 0; i < 40 && !there(); i++) {
    await key("Tab", init);
    seen.push(onNow());
  }
  expect([there(), there() ? [] : seen]).toEqual([true, []]);
};
/** Tab to the list `name`, and on it to `label`, which Enter takes. */
const choose = async (name: string, label: string) => {
  await tabTo(name);
  await key("Enter");
  const on = () =>
    document.getElementById(
      `${document.activeElement!.getAttribute("aria-activedescendant")}-label`,
    )?.textContent;
  await key("Home");
  for (let i = 0; i < 40 && on() !== label; i++) await key("ArrowDown");
  expect(on()).toBe(label);
  await key("Enter");
};
const type = async (text: string) => {
  await act(async () => {
    fireEvent.change(document.activeElement!, { target: { value: text } });
  });
};
/** From box to box until the sentence starts with `starts`. */
const walkTo = async (starts: string) => {
  const heard = [sentence()];
  for (let i = 0; i < 40 && !sentence().startsWith(starts); i++) {
    await key("ArrowDown");
    heard.push(sentence());
  }
  const there = sentence().startsWith(starts);
  expect([there, there ? [] : heard]).toEqual([true, []]);
};

test("a state is added by keyboard alone: N, the key, its event, a new state, its name, Add; the keyboard goes on from there and hears the state", async () => {
  const n = at("a key that switches, and back");
  await show(n);
  expect(sentence()).toStartWith("Rest (0)");
  await key("n");
  await tabTo("Choose Key");
  await key("Enter");
  await pressKeys("ControlLeft", "F9");
  await choose("Event", "tap");
  await choose("Leads to", "a new state");
  await tabTo("Name (optional)", { shiftKey: true });
  await type("English");
  await tabTo("Add");
  await key("Enter");
  // A tap in and the name; the way out is a box of its own.
  const { edits: made } = edits()[0] as { edits: { op: string }[] };
  expect(made.map(({ op }) => op)).toEqual([
    "add_exit",
    "add_exit",
    "set_circle_name",
  ]);
  await drawnWith("English");
  // Out of the field of what was added, into the picture, on it.
  if (!inPicture()) await key("Escape");
  expect(inPicture()).toBe(true);
  const english = own(n + 1);
  expect(sentence()).toStartWith(
    `Press Control+F9: nothing. Leads to state ${english} · English.`,
  );
  // The way back: the press leads to where the key is down, its release to rest.
  const down = downFrom(n + 1, "f9");
  await key("ArrowRight");
  expect(sentence()).toBe(
    `State ${english} · English: no recording runs, 1 box. Press Control+F9: leads back to rest (while the key is down: state ${down}).`,
  );
  await key("ArrowRight");
  expect(sentence()).toBe(
    `Press Control+F9: nothing. Leads back to rest (while the key is down: state ${down}). Box 1 of 1 in state ${english} · English.`,
  );
  await key("ArrowRight");
  expect(sentence()).toStartWith(
    `State ${down}: no recording runs, held: Control+F9, 1 box.`,
  );
  await key("ArrowRight");
  expect(sentence()).toBe(
    `Release Control+F9: nothing. Leads back to rest. Box 1 of 1 in state ${down}.`,
  );
  expect(rawTextIn()).toEqual([]);
});

test("a state is found by its name and named anew by keyboard", async () => {
  const n = at("another name");
  await show(n);
  await key("f");
  await type("engl");
  await settle();
  await key("Enter");
  expect(inPicture()).toBe(true);
  expect(sentence()).toStartWith(
    `State ${own(n)} · English: no recording runs`,
  );
  await key("Enter");
  await tabTo("Name of this state");
  await type("Letters");
  await key("Enter");
  expect(edits()).toEqual([change(n)]);
  await drawnWith("Letters");
  // Enter stored it and left the keyboard in the name.
  expect(onNow()).toBe("Name of this state");
  await key("Escape");
  expect(inPicture()).toBe(true);
  expect(sentence()).toStartWith(
    `State ${own(n + 1)} · Letters: no recording runs`,
  );
});

test("a state's boxes are heard at its circle, what they do or where they lead", async () => {
  const n = at("an instruction, back in the state");
  await show(n);
  await key("f");
  await type("letters");
  await settle();
  await key("Enter");
  expect(sentence()).toMatch(
    /^State \d+ · Letters: no recording runs, 3 boxes\. /,
  );
  for (const said of [
    `Press Control+F8: leads back to rest (while the key is down: state ${downFrom(n, "f8")}).`,
    "Press T: start text recording.",
    "Press E: start text recording.",
  ])
    expect(sentence()).toContain(said);
  // Whoever sees the diagram has them beside the circle.
  const alone = screen
    .getByTestId("workflow-stand")
    .querySelector(".sr-only")?.textContent;
  expect(alone).toContain("Press T:");
  // Neither rest nor a recording's circle says them.
  await key("Home");
  expect(sentence()).toMatch(/^Rest \(0\), \d+ boxes\.$/);
});

test("a state is the target of another box by keyboard, by its name in the list and in the picture", async () => {
  await show(at("a dictation in the branch there is"));
  await key("ArrowRight");
  await walkTo("Press Option+Control+Space");
  await key("Enter");
  await tabTo("Choose in the Picture");
  await key("Enter");
  expect(inPicture()).toBe(true);
  // The arrows go from circle to circle now.
  await key("Home");
  const heard = [sentence()];
  for (let i = 0; i < 20 && !sentence().includes("Letters:"); i++) {
    await key("ArrowDown");
    heard.push(sentence());
  }
  const there = sentence().includes("Letters:");
  expect([there, there ? [] : heard]).toEqual([true, []]);
  await key("Enter");
  const { circle } = STATES[5].editing.circle_names[0];
  expect(edits().length).toBe(1);
  expect(JSON.stringify(edits()[0])).toContain(`{"circle":${circle}}`);
});
test("a state goes with its way in, by one key at the box, and comes back by another", async () => {
  const n = at("the way in taken away");
  await show(n);
  await key("ArrowRight");
  await walkTo("Press Control+F8: nothing. Leads to state");
  await key("Backspace");
  expect(edits()).toEqual([change(n)]);
  await drawnWith("Letters", false);
  expect(inPicture()).toBe(true);
  expect(sentence()).toStartWith("Rest (0)");
  await key("z", { metaKey: true });
  expect(edits()[1]).toEqual(UNDO);
});
