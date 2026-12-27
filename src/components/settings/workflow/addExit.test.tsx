// DanyWhere: the way to a new exit is to be seen (user, 2026-12-27: "ich
// finde hier keine Möglichkeit, aus dem Zustand 1 eine neue Taste zu
// definieren"): a "+" at the circle under the pointer, at the chosen one and
// at the one the keyboard stands on, a button in the field at a box, and a
// sentence above the diagram that says so. Where the "+" lies at each circle
// is in `addPlace.test.ts`.
import { beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { editingOfView } from "@/test/workflowEditing";
import { WorkflowSettings } from "./WorkflowSettings";
import { USERS_STATE } from "./testdata/usersState";
import stored from "./testdata/views.json";

setDefaultTimeout(60_000);

const FACTORY = (stored as unknown as Record<string, WorkflowView>)[
  "factory-macos"
];

beforeEach(() => {
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: 1000,
      clientHeight: 500,
      width: 1000,
    },
  });
});

const show = async (
  { view, editing }: { view: WorkflowView; editing: WorkflowEditing },
  editable = true,
) => {
  cleanup();
  setOsType("macos");
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  mockCommand("getWorkflowEditing", async () => ({ ...editing, editable }));
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: {} as never }),
  );
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await settle();
};
const showUsers = () => show(USERS_STATE);
const showFactory = () =>
  show({ view: FACTORY, editing: editingOfView(FACTORY) });

const frame = () => screen.getByTestId("workflow-picture");
const svg = () => screen.getByTestId("workflow-svg").querySelector("svg")!;
const scale = () =>
  parseFloat((frame().firstElementChild as HTMLElement).style.width) /
  Number(svg().getAttribute("viewBox")!.split(" ")[2]);
const circles = () => [...svg().querySelectorAll("[data-state]")];
const circle = (number: number) =>
  circles().find(
    (one) => one.querySelector("text")!.textContent === String(number),
  )!;
/** The box of that event out of the circle that comes `n`th in the list. */
const box = (event: string, n = 0) =>
  [...svg().querySelectorAll("[data-box]")].filter((one) =>
    one.textContent!.includes(event),
  )[n];

const point = (x: number, y: number) =>
  act(async () => {
    const at = { clientX: x * scale(), clientY: y * scale() };
    fireEvent.pointerMove(frame(), at);
  });
const pointAt = (part: Element) => {
  const round = part.querySelector("circle")!;
  const n = (name: string) => Number(round.getAttribute(name));
  return point(n("cx"), n("cy"));
};
const click = async (part: Element) => {
  await act(async () => {
    fireEvent.pointerDown(part, { button: 0, clientX: 9, clientY: 9 });
    fireEvent.pointerUp(part, { button: 0, clientX: 9, clientY: 9 });
  });
  await settle();
};
const key = async (name: string) => {
  await act(async () => {
    fireEvent.keyDown(document.activeElement!, { key: name });
  });
  await settle();
};

/** What the page calls each "+" it shows. */
const pluses = () =>
  [...document.querySelectorAll("[data-add-exit]")].map((one) =>
    one.getAttribute("aria-label"),
  );
const plus = () => document.querySelector("[data-add-exit]")!;
const field = () => screen.queryByRole("dialog");
const title = () => field()?.getAttribute("aria-label");
/** Where the keys are: the button that chooses the new exit's key. */
const onChooseKey = () =>
  expectSame(
    document.activeElement,
    within(screen.getByTestId("workflow-add")).getByRole("button", {
      name: "Choose Key",
    }),
  );
const edits = () => callsOf("editWorkflow").map(([, edit]) => edit as unknown);

test("a circle under the pointer has a “+” that names its state, rest too, and no box has one", async () => {
  await showUsers();
  expect(pluses()).toEqual([]);
  await pointAt(circle(1));
  expect(pluses()).toEqual(["Add an exit from state 1 · Off"]);
  await pointAt(circle(0));
  expect(pluses()).toEqual(["Add an exit from state 0"]);
  const rect = box("press").querySelector("rect")!;
  await point(
    Number(rect.getAttribute("x")) + 4,
    Number(rect.getAttribute("y")) + 4,
  );
  expect(pluses()).toEqual([]);
  expect(rawTextIn()).toEqual([]);
});

test("every circle of the factory's workflow has one", async () => {
  await showFactory();
  expect(circles().length).toBe(12);
  for (let n = 0; n < 12; n++) {
    await pointAt(circle(n));
    expect(pluses()).toEqual([`Add an exit from state ${n}`]);
  }
});

test("the “+” stays while the pointer goes over to it, and at the chosen circle", async () => {
  await showUsers();
  await pointAt(circle(1));
  await act(async () => {
    fireEvent.pointerMove(plus(), { clientX: 1, clientY: 1 });
  });
  expect(pluses().length).toBe(1);
  // The page may have scrolled since: a press on it still ends on it.
  const lies = frame().getBoundingClientRect;
  frame().getBoundingClientRect = () => new DOMRect(0, 60, 1000, 500);
  await act(async () => {
    fireEvent.pointerDown(plus(), { button: 0 });
    fireEvent.pointerUp(plus(), { button: 0 });
  });
  expect(pluses().length).toBe(1);
  frame().getBoundingClientRect = lies;
  await point(1, 1);
  expect(pluses()).toEqual([]);
  await click(circle(1));
  await point(1, 1);
  expect(pluses()).toEqual(["Add an exit from state 1 · Off"]);
  // A press beside every part closes the field.
  await click(svg());
  expect(field() === null).toBe(true);
  expect(pluses()).toEqual([]);
});

for (const [what, open] of [
  ["not opened yet", async () => {}],
  ["whose field is open", () => click(circle(1))],
] as const)
  test(`a press on the “+” of a circle ${what} opens the form there, ready to fill in, past the state's name`, async () => {
    await showUsers();
    await open();
    await pointAt(circle(1));
    await press(plus());
    expect(title()).toBe("Add an exit from state 1 · Off");
    onChooseKey();
    // It says where one stands, and nothing was changed.
    expect(screen.getByTestId("workflow-stand").textContent).toContain(
      "State 1 · Off",
    );
    expect(edits()).toEqual([]);
  });

test("so it does where a recording runs, and at rest", async () => {
  await showFactory();
  for (const n of [1, 0, 8]) {
    await pointAt(circle(n));
    await press(plus());
    expect(title()).toBe(`Add an exit from state ${n}`);
    onChooseKey();
  }
});

test("a click on a circle opens its field as before, the keys not in the form", async () => {
  await showUsers();
  await click(circle(1));
  expect(title()).toBe("Add an exit from state 1 · Off");
  expect(field()!.contains(document.activeElement)).toBe(false);
});

test("the keyboard has it: the “+” is at the circle one stands on, N does what it does, and it is no stop of the Tab key", async () => {
  await showUsers();
  await act(async () => frame().focus());
  expect(pluses()).toEqual(["Add an exit from state 0"]);
  await key("ArrowRight");
  expect(pluses()).toEqual([]);
  await key("ArrowRight");
  expect(pluses()).toEqual(["Add an exit from state 1 · Off"]);
  expect((plus() as HTMLElement).tabIndex).toBe(-1);
  expect(plus().getAttribute("aria-keyshortcuts")).toBe("N");
  // Nothing it hangs in keeps it from a screen reader.
  expect(plus().closest("[aria-hidden]") === null).toBe(true);
  expect(screen.getByTestId("workflow-keys").textContent).toContain(
    "N: new box",
  );
  await key("n");
  expect(title()).toBe("Add an exit from state 1 · Off");
  onChooseKey();
  // And back to the picture, where one stood.
  await key("Escape");
  expect(field() === null).toBe(true);
  expectSame(document.activeElement, frame());
  expect(pluses()).toEqual(["Add an exit from state 1 · Off"]);
});

const addButtons = () =>
  within(screen.getByTestId("workflow-box"))
    .getAllByRole("button")
    .filter((one) => one.textContent!.startsWith("Add an exit"));

test("the field at a box leads on to a new exit of the state it leads to, and where it leads to rest, of the one it is in", async () => {
  await showUsers();
  for (const n of [0, 1]) {
    await click(box("press ⌥ Space", n));
    expect(addButtons().map((one) => one.textContent)).toEqual([
      "Add an exit from state 1 · Off",
    ]);
    await press(addButtons()[0]);
    expect(title()).toBe("Add an exit from state 1 · Off");
    onChooseKey();
    await key("Escape");
    expect(field() === null).toBe(true);
  }
});

test("the box of a key going up that is no exit says to add one, and has the button for it", async () => {
  const view = (stored as unknown as Record<string, WorkflowView>)[
    "one-start-key"
  ];
  await show({ view, editing: editingOfView(view) });
  await click(box("release"));
  expect(field()!.textContent).toContain("isn't an exit of its own");
  expect(addButtons().map((one) => one.textContent)).toEqual([
    "Add an exit from state 1",
  ]);
});

test("the sentence above the diagram says both: what a click changes and what the “+” adds", async () => {
  await showUsers();
  expect(screen.getByTestId("workflow-click-hint").textContent).toBe(
    "Click a box or a circle to change it. Point at a circle and a “+” appears: it adds an exit there, a key and what it does.",
  );
});

test("the user's way: from state 1, ⌥ Space let go of leads to a new state", async () => {
  await showUsers();
  const before = edits().length;
  await pointAt(circle(1));
  await press(plus());
  const form = within(screen.getByTestId("workflow-add"));
  await press(form.getByRole("button", { name: "Choose Key" }));
  await pressKeys("AltLeft", "Space");
  const choose = async (name: string, option: string) => {
    await press(form.getByRole("combobox", { name }));
    await press(screen.getByRole("option", { name: option }));
  };
  await choose("Event of the new exit", "release");
  await choose("Where the new exit leads", "a new state");
  await press(form.getByRole("button", { name: "Add" }));
  const [edit] = edits().slice(before) as { edits: unknown[] }[];
  // Of the way back, which goes with it, `StateExitField.test.tsx` has more.
  expect(edit.edits[0]).toEqual({
    op: "add_exit",
    from: { circle: 1 },
    on: "release",
    keys: "option+space",
    to: { new: 0 },
    steps: [],
    like: null,
  });
});

test("the diagram stays what it was, byte for byte, and is neither drawn nor moved for the “+”", async () => {
  await showFactory();
  const drawing = svg();
  // But for the mark by which what the pointer isn't on recedes.
  const bytes = () =>
    svg().outerHTML.replace(
      / (?:[a-z-]*aside(?:="[^"]*")?|marker-end="[^"]*")/g,
      "",
    );
  const before = bytes();
  const size = frame().firstElementChild!.getAttribute("style");
  const asked = callsOf("getWorkflowView").length;
  // Without the pointer there is nothing of it in the frame.
  expect(frame().children.length).toBe(1);
  for (const n of [1, 5, 11]) {
    await pointAt(circle(n));
    expect(pluses().length).toBe(1);
    expectSame(svg(), drawing);
    expect(bytes() === before).toBe(true);
    expect(frame().firstElementChild!.getAttribute("style")).toBe(size);
  }
  expect(before).not.toContain("add-exit");
  expect(callsOf("getWorkflowView").length).toBe(asked);
  await act(async () => {
    fireEvent.pointerLeave(frame());
  });
  expect(frame().children.length).toBe(1);
});

test("there is none where nothing can be changed, nor while a circle is chosen as the target", async () => {
  await show(USERS_STATE, false);
  await pointAt(circle(1));
  expect(pluses()).toEqual([]);
  await act(async () => frame().focus());
  expect(pluses()).toEqual([]);
  expect(screen.queryByTestId("workflow-click-hint")?.textContent ?? "").toBe(
    "",
  );
  await showUsers();
  await click(box("press ⌥ Space"));
  await press(
    within(field()!).getByRole("button", { name: "Choose in the Picture" }),
  );
  await pointAt(circle(1));
  expect(pluses()).toEqual([]);
});

test("a name typed in the field is stored when the “+” is pressed from there", async () => {
  await showUsers();
  await click(circle(1));
  const name = field()!.querySelector("input")!;
  await act(async () => {
    name.focus();
    fireEvent.change(name, { target: { value: "Quiet" } });
  });
  await pointAt(circle(1));
  await act(async () => {
    // As in a browser: the press takes the focus away where the page lets it.
    if (fireEvent.mouseDown(plus(), { button: 0 })) name.blur();
  });
  await press(plus());
  expect(JSON.stringify(edits())).toContain('"name":"Quiet"');
  onChooseKey();
});
