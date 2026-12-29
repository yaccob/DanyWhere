// DanyWhere: the way to a new box is to be seen (user, 2026-12-27: "ich
// finde hier keine Möglichkeit, aus dem Zustand 1 eine neue Taste zu
// definieren"): a "+" at the circle under the pointer, at the chosen one and
// at the one the keyboard stands on, a button in the field at a state, and a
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
/** Where the keys are: at the first the form asks, which is the key. */
const onForm = () =>
  expectSame(
    document.activeElement,
    within(screen.getByTestId("workflow-add")).getAllByRole("button", {
      name: /^(Choose|Change) Key/,
    })[0],
  );
const edits = () => callsOf("editWorkflow").map(([, edit]) => edit as unknown);

test("a circle under the pointer has a “+” that names its state, rest too, and no box has one", async () => {
  await showUsers();
  expect(pluses()).toEqual([]);
  await pointAt(circle(1));
  expect(pluses()).toEqual(["New box in state 1 · Off"]);
  await pointAt(circle(0));
  expect(pluses()).toEqual(["New box in rest (0)"]);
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
  const numbers = [
    ...new Set(FACTORY.diagram.states.map((state) => state.circle)),
  ];
  expect(circles().length).toBe(numbers.length);
  for (const n of numbers) {
    await pointAt(circle(n));
    expect(pluses()).toEqual([`New box in ${n ? `state ${n}` : "rest (0)"}`]);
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
  expect(pluses()).toEqual(["New box in state 1 · Off"]);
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
    expect(title()).toBe("New box in state 1 · Off");
    onForm();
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
    expect(title()).toBe(`New box in ${n ? `state ${n}` : "rest (0)"}`);
    onForm();
  }
});

test("a click on a circle opens its field as before, the keys not in the form", async () => {
  await showUsers();
  await click(circle(1));
  expect(title()).toBe("State 1 · Off");
  expect(field()!.contains(document.activeElement)).toBe(false);
});

test("the keyboard has it: the “+” is at the circle one stands on, N does what it does, and it is no stop of the Tab key", async () => {
  await showUsers();
  await act(async () => frame().focus());
  expect(pluses()).toEqual(["New box in rest (0)"]);
  await key("ArrowRight");
  expect(pluses()).toEqual([]);
  await key("ArrowRight");
  expect(pluses()).toEqual(["New box in state 1 · Off"]);
  expect((plus() as HTMLElement).tabIndex).toBe(-1);
  expect(plus().getAttribute("aria-keyshortcuts")).toBe("N");
  // Nothing it hangs in keeps it from a screen reader.
  expect(plus().closest("[aria-hidden]") === null).toBe(true);
  expect(screen.getByTestId("workflow-keys").textContent).toContain(
    "N: new box",
  );
  await key("n");
  expect(title()).toBe("New box in state 1 · Off");
  onForm();
  // And back to the picture, where one stood.
  await key("Escape");
  expect(field() === null).toBe(true);
  expectSame(document.activeElement, frame());
  expect(pluses()).toEqual(["New box in state 1 · Off"]);
});

/** The buttons for a new box in the field that is open. */
const addButtons = () =>
  within(field()!)
    .getAllByRole("button")
    .map((one) => one.textContent!)
    .filter((text) => /^(Add a (Box|key)|New box)/.test(text));

test("the field at a box has no button for another one: that stands at the state, and opens the form there, ready to fill in", async () => {
  await showUsers();
  for (const n of [0, 1]) {
    await click(box("press ⌥ Space", n));
    expect(addButtons()).toEqual([]);
  }
  for (const n of [1, 0]) {
    await click(circle(n));
    expect(addButtons()).toEqual(["Add a Box"]);
    await press(within(field()!).getByRole("button", { name: "Add a Box" }));
    expect(title()).toBe(`New box in ${n ? "state 1 · Off" : "rest (0)"}`);
    onForm();
    await key("Escape");
    expect(field() === null).toBe(true);
  }
  expect(edits()).toEqual([]);
});

test("the box of a key going up that is no exit says why it is there, and has the button to give it something to do", async () => {
  const view = (stored as unknown as Record<string, WorkflowView>)[
    "file-0.11.0-profile_1795300000001"
  ];
  const editing = editingOfView(view);
  // Another key ends that recording: its own release is drawn, without an exit.
  const { transitions, states } = view.diagram!;
  const { keys, main_key, from } = transitions.find(
    (way) => way.on === "release" && !way.exit,
  )!;
  // What the program says of the state the key was pressed into.
  editing.keys_at = [
    {
      circle: states[from].circle,
      phase: "text",
      leads_to_rest: true,
      down: [
        {
          keys,
          main_key,
          always: true,
          held: false,
          pressable: true,
        },
      ],
    },
  ];
  await show({ view, editing });
  const before = edits().length;
  // The box that says nothing but that key's release.
  const upAlone = /^release \S*U$/;
  await click(
    [...svg().querySelectorAll("[data-box]")].find((one) =>
      upAlone.test(one.textContent!.trim()),
    )!,
  );
  expect(field()!.textContent).toContain("Here the key only goes up");
  expect(addButtons()).toEqual([]);
  await press(
    within(field()!).getByRole("button", { name: "Add the Release" }),
  );
  expect(title()).toMatch(/^New box in state \d+$/);
  const form = within(screen.getByTestId("workflow-add"));
  expect(form.getByRole("combobox", { name: "Event" }).textContent).toBe(
    "let go",
  );
  expect(form.getAllByText(/^Key: ./).length).toBe(1);
  expect(edits().length).toBe(before);
});

test("the sentence above the diagram says both: what a click changes and what the “+” adds", async () => {
  await showUsers();
  expect(screen.getByTestId("workflow-click-hint").textContent).toBe(
    "Click a box or a state to change it. Point at a state and a “+” appears: it adds a box there.",
  );
});

test("the user's way: from state 1, ⌥ Space let go of leads to a new state, and nothing else is added", async () => {
  await showUsers();
  const before = edits().length;
  await pointAt(circle(1));
  await press(plus());
  const form = within(screen.getByTestId("workflow-add"));
  const add = form.getByRole("button", { name: "Add" }) as HTMLButtonElement;
  // The key is down there, and still nothing of it is proposed.
  expect(form.queryAllByText("Key: ⌥ Space").length).toBe(0);
  for (const [list, option] of [
    ["Event", "let go"],
    ["Key", "⌥ Space"],
    ["Leads to", "a new state"],
  ]) {
    expect(add.disabled).toBe(true);
    const chosen = form.getByRole("combobox", { name: list });
    expect(chosen.textContent).toBe("Choose…");
    await press(chosen);
    await press(
      screen
        .getAllByRole("option")
        .find((one) => one.textContent!.startsWith(option))!,
    );
  }
  await press(add);
  expect(edits().slice(before)).toEqual([
    {
      op: "add_exit",
      from: { circle: 1 },
      on: "release",
      keys: "alt+space",
      to: { new: 0 },
      steps: [],
      like: null,
    },
  ]);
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
  onForm();
});

// macOS lays a scroll bar over the picture while it scrolls and for a while
// after, and then gives every press on it to the frame. The picture shows its
// parts there as everywhere, so a press is on them.
/** A press at a place of the picture that the browser gives to the frame. */
const pressFrame = async (x: number, y: number) => {
  const at = { button: 0, clientX: x * scale(), clientY: y * scale() };
  await act(async () => {
    fireEvent.pointerDown(frame(), at);
    fireEvent.pointerUp(frame(), at);
  });
  await settle();
};
const middle = (part: Element): [number, number] => {
  const n = (of: Element, name: string) => Number(of.getAttribute(name));
  const rect = part.querySelector("rect");
  if (rect)
    return [
      n(rect, "x") + n(rect, "width") / 2,
      n(rect, "y") + n(rect, "height") / 2,
    ];
  const round = part.querySelector("circle")!;
  return [n(round, "cx"), n(round, "cy")];
};

test("a press where a scroll bar lies over the picture opens the box or circle there at once, also from another field", async () => {
  await showUsers();
  const titles: unknown[] = [];
  const parts = () => [box("press"), circle(1), box("press", 1), circle(0)];
  for (const part of parts()) {
    await click(part);
    titles.push(title());
  }
  expect(new Set(titles).size).toBe(4);
  await showUsers();
  const pressed: unknown[] = [];
  for (const part of parts()) {
    await pressFrame(...middle(part));
    pressed.push(title());
  }
  expect(pressed).toEqual(titles);
  await pressFrame(1, 1);
  expectSame(field(), null);
});

test("there the “+” opens the form, and a circle can be chosen as the target", async () => {
  await showUsers();
  await pointAt(circle(1));
  const [x, y] = middle(circle(1)).map((n) => n * scale());
  plus().getBoundingClientRect = () => new DOMRect(x - 6, y - 6, 12, 12);
  await pressFrame(...middle(circle(1)));
  onForm();

  await showUsers();
  await click(box("press ⌥ Space"));
  await press(
    within(field()!).getByRole("button", { name: "Choose in the Picture" }),
  );
  await pressFrame(...middle(circle(1)));
  expect(edits().length).toBe(1);
});
