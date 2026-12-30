// DanyWhere: a box that lacks something to run (`WorkflowView.not_running` of
// the core): the picture tells it from one that runs and marks it, its form and
// its state's say what is missing, and what is missing is drawn only by a press.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import type {
  Lacks,
  OtherKey,
  WorkflowEditing,
  WorkflowView,
} from "@/bindings";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { graphOf } from "@/lib/workflowDiagram/fromView";
import { KeepsHeight } from "./KeepsHeight";
import { WorkflowSettings } from "./WorkflowSettings";
import states from "./testdata/states.json";

setDefaultTimeout(60_000);
afterEach(cleanup);

const FIRST = (
  states as unknown as { view: WorkflowView; editing: WorkflowEditing }[]
)[0];
const { states: PLACES, transitions } = FIRST.view.diagram;
/** The press at rest that leads to the second state of the drawing. */
const START = transitions[0];
/** The circle it leads to, where its release is said to be missing. */
const AFTER = PLACES[START.to!];

const view = (lacks: Lacks[]): WorkflowView => ({
  ...structuredClone(FIRST.view),
  not_running: lacks.length
    ? [{ id: START.exit!, state: 0, down: [], lacks }]
    : [],
});
const show = async (
  lacks: Lacks[],
  shown = view(lacks),
  editing = FIRST.editing,
) => {
  setOsType("linux");
  mockCommand("getWorkflowView", async () => ok(shown));
  mockCommand("getWorkflowEditing", async () => editing);
  await renderPage(<WorkflowSettings />, { settings: settingsWith({}) });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await settle();
};
const RELEASE: Lacks = {
  kind: "release",
  keys: [START.keys],
  state: AFTER.circle,
};
const marks = () => screen.getByTestId("workflow-marks");
const signs = () => [...marks().querySelectorAll("[data-stopped]")];
const open = async (part: string) => {
  const at = marks().querySelector(part)!;
  const where = { button: 0, clientX: 10, clientY: 10 };
  await act(async () => {
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const openStopped = () =>
  open(`[data-box="${signs()[0]?.getAttribute("data-stopped")}"]`);
const field = () => within(screen.getByTestId("workflow-field"));

test("the picture dashes the one box that doesn't run and marks it by its shape", async () => {
  await show([]);
  expect(signs()).toHaveLength(0);
  const dashed = () =>
    [
      ...screen
        .getByTestId("workflow-picture")
        .querySelectorAll("svg g[data-box]"),
    ]
      .filter((box) =>
        box.querySelector("rect")!.hasAttribute("stroke-dasharray"),
      )
      .map((box) => box.getAttribute("data-box"));
  expect(dashed()).toEqual([]);
  cleanup();
  await show([RELEASE]);
  expect(signs()).toHaveLength(1);
  // The triangle with its exclamation mark, the one there is.
  expect(signs()[0].querySelectorAll("path")).toHaveLength(2);
  expect(dashed()).toEqual([signs()[0].getAttribute("data-stopped")]);
});

test("one entry runs where it comes to an end and not at the other place", () => {
  const two = view([RELEASE]);
  const [release] = transitions.filter(({ from }) => from === START.to);
  two.diagram.states.push({ ...AFTER, held: [], main_keys: [] });
  two.diagram.transitions.push({ ...release, from: PLACES.length });
  two.not_running = [
    { id: release.exit!, state: AFTER.circle, down: [], lacks: [RELEASE] },
  ];
  const lacks = graphOf(two, "linux", (key: string) => key)
    .trans.filter(({ exit }) => exit === release.exit)
    .map((box) => box.lacks ?? null);
  expect(lacks).toEqual([null, [RELEASE]]);
});

test("its form says what is missing and draws it only as one presses the button", async () => {
  await show([RELEASE]);
  await openStopped();
  const says = field().getByTestId("box-runs");
  expect(says.textContent).toMatch(
    /Doesn’t run yet: “release .+” is missing in state \d+\./,
  );
  expect(rawTextIn()).toEqual([]);
  expect(callsOf("editWorkflow")).toEqual([]);
  await press(within(says).getByRole("button", { name: "Add the Release" }));
  await settle();
  // The new box, at the state named, with its key and nothing stored yet.
  expect(field().getByTestId("workflow-add").textContent).toContain("Space");
  expect(callsOf("editWorkflow")).toEqual([]);
});

for (const [lack, says] of [
  [
    { kind: "end-of-recording", state: AFTER.circle },
    "No key ends this recording.",
  ],
  [
    // Its own way on, which leaves the recording running.
    { kind: "end-of-recording", state: 0 },
    "The recording would go on. An action that finishes or discards it is missing.",
  ],
  [
    { kind: "release", keys: ["f9"], state: 0 },
    "At rest F9 would still be down. A state with “release F9” is missing before it.",
  ],
  [
    { kind: "way-to-rest", state: AFTER.circle },
    /^Doesn’t run yet: No way leads from state \d+ back to rest\.$/,
  ],
  [
    { kind: "recording", action: "stop_recording" },
    "“finish the text recording” isn’t possible here, since no recording runs.",
  ],
  [
    { kind: "step", action: "insert", need: "recognize" },
    "“insert” needs “recognize speech”.",
  ],
  [
    { kind: "step", action: "recognize", need: "history" },
    "“save to History” is missing.",
  ],
  [
    { kind: "step", action: "send_key", need: "key" },
    "“press a key” has no key yet.",
  ],
  [
    { kind: "step", action: "insert", need: "insert_or_clipboard" },
    "“insert” isn’t possible in this place.",
  ],
  [{ kind: "never-happens" }, "The key is already down here."],
  // What the program can't carry out there, and whatever it may name that this
  // page doesn't know.
  [{ kind: "not-carried-out" } as never, "That can’t be done in this state."],
  [{ kind: "of-a-later-day" } as never, "That can’t be done in this state."],
] as [Lacks, string | RegExp][])
  test(`what is missing in a person's words: ${JSON.stringify(lack)}`, async () => {
    await show([lack]);
    await openStopped();
    const text = field()
      .getByTestId("box-runs")
      .textContent!.trim()
      .replace(/“finish[^”]*”/i, "“finish the text recording”");
    if (typeof says === "string") expect(text).toBe(`Doesn’t run yet: ${says}`);
    else expect(text).toMatch(says);
    // Rest has no place for a release.
    expect(
      within(field().getByTestId("box-runs")).queryAllByRole("button"),
    ).toHaveLength(0);
    expect(rawTextIn()).toEqual([]);
  });

for (const [on, says] of [
  ["press", "The key is already down here."],
  ["release", "The key isn’t down here."],
  ["time", "The key’s hold time doesn’t run here."],
] as const)
  test(`why a box never happens goes by its event: ${on}`, async () => {
    const shown = view([]);
    shown.diagram.transitions.push({
      ...START,
      from: START.to!,
      on,
      keys: "f9",
      main_key: "f9",
      to: null,
      exit: "never",
    });
    shown.not_running = [
      {
        id: "never",
        state: AFTER.circle,
        down: AFTER.held,
        lacks: [{ kind: "never-happens" }],
      },
    ];
    const [like] = FIRST.editing.exits;
    const never = { ...like, id: "never", from: AFTER.circle, on, keys: "f9" };
    await show([], shown, {
      ...FIRST.editing,
      exits: [...FIRST.editing.exits, never],
    });
    expect(signs()).toHaveLength(1);
    await openStopped();
    expect(field().getByTestId("box-runs").textContent!.trim()).toBe(
      `Doesn’t run yet: ${says}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

test("of two keys each has its sentence and its button, which draws that one", async () => {
  await show([{ ...RELEASE, keys: [START.keys, "f9"] } as Lacks]);
  await openStopped();
  const says = field().getByTestId("box-runs");
  expect(says.textContent!.match(/“release [^”]+” is missing/g)).toHaveLength(
    2,
  );
  const buttons = within(says).getAllByRole("button");
  expect(buttons.map((one) => one.textContent)).toEqual([
    expect.stringMatching(/^Add the Release: .+Space$/),
    "Add the Release: F9",
  ]);
  await press(buttons[1]);
  await settle();
  const form = field().getByTestId("workflow-add");
  expect(form.textContent).toContain("F9");
  expect(callsOf("editWorkflow")).toEqual([]);
});

test("the state says it once at each box of its that doesn't run", async () => {
  await show([RELEASE]);
  await open('[data-state="0"]');
  const said = field().getAllByTestId("key-not-running");
  expect(said).toHaveLength(1);
  expect(said[0].textContent).toContain("Doesn’t run yet: “release");
});

test("the sentence has the same room whether the box runs or not", async () => {
  await show([RELEASE]);
  await openStopped();
  const room = field().getByTestId("box-runs").className;
  cleanup();
  await show([]);
  await open('[data-box="0"]');
  const runs = field().getByTestId("box-runs");
  expect(runs.textContent).toBe("Runs.");
  expect(runs.className).toBe(room);
  expect(room).toMatch(/\bh-\d+\b/);
});

test("what stands above the diagram keeps its height while a field is open", () => {
  const own = Object.getOwnPropertyDescriptor(
    HTMLElement.prototype,
    "offsetHeight",
  );
  const LINE = "one";
  const MORE = "one and a line more";
  let high = 24;
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
    configurable: true,
    get: () => high,
  });
  try {
    const { container, rerender } = render(
      <KeepsHeight still={false}>{LINE}</KeepsHeight>,
    );
    const height = () =>
      (container.firstElementChild as HTMLElement).style.height;
    expect(height()).toBe("");
    rerender(<KeepsHeight still>{LINE}</KeepsHeight>);
    expect(height()).toBe("24px");
    high = 48;
    rerender(<KeepsHeight still>{MORE}</KeepsHeight>);
    expect(height()).toBe("24px");
    rerender(<KeepsHeight still={false}>{MORE}</KeepsHeight>);
    expect(height()).toBe("");
  } finally {
    if (own) Object.defineProperty(HTMLElement.prototype, "offsetHeight", own);
    else
      delete (HTMLElement.prototype as { offsetHeight?: number }).offsetHeight;
  }
});

/** Other boxes of the picture, each on an entry of its own. */
const OTHERS = [
  ...new Set(transitions.slice(1).flatMap(({ exit }) => exit ?? [])),
];
/** The start, which lacks its release, with what the program says beside it. */
const withOther = (other: Partial<OtherKey>, lacks = [RELEASE]) => {
  const shown = view(lacks);
  const other_key = { boxes: [], keys: null, needed_by: [], ...other };
  shown.not_running[0].other_key = other_key;
  return show(lacks, shown);
};
const runs = () => within(field().getByTestId("box-runs"));
const buttons = () =>
  runs()
    .getAllByRole("button")
    .map((button) => button.textContent!);

test("the boxes on another key are named, and one press gives them the key", async () => {
  const boxes = OTHERS.slice(0, 3);
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: null }),
  );
  await withOther({ boxes, keys: START.keys });
  await openStopped();
  const named = buttons();
  expect(named.slice(0, 3).every((name) => /^“.+” in /.test(name))).toBe(true);
  expect(named[3]).toBe("Use the Same Key at the 3 Boxes after It");
  expect(runs().getByRole("status").textContent).toContain(
    "Still on another key: “",
  );
  expect(rawTextIn()).toEqual([]);
  expect(callsOf("editWorkflow")).toEqual([]);
  await press(runs().getByRole("button", { name: named[3] }));
  await settle();
  expect(callsOf("editWorkflow").map(([, edit]) => edit)).toEqual([
    { op: "change_key", exits: boxes, keys: START.keys },
  ]);
});

test("a name opens its box", async () => {
  await withOther({ boxes: [OTHERS[0]], keys: START.keys });
  await openStopped();
  const [name, button] = buttons();
  expect(button).toBe("Use the Same Key at the Box after It");
  await press(runs().getByRole("button", { name }));
  await settle();
  expect(screen.getByTestId("workflow-field").textContent).toContain(name);
  expect(runs().getByRole("status").textContent).not.toContain("another key");
});

test("where a release waits for the key, no second one is offered", async () => {
  const waiting = transitions.find(({ from }) => from === START.to)!.exit!;
  await withOther({ boxes: [waiting], keys: START.keys });
  expect(marks().querySelectorAll("[data-missing]")).toHaveLength(0);
  await openStopped();
  expect(
    field().queryAllByRole("button", { name: /Add the Release/ }),
  ).toHaveLength(0);
  cleanup();
  // On several keys nothing says which: it is named, and the release offered.
  await withOther({ boxes: [waiting] });
  expect(marks().querySelectorAll("[data-missing]")).toHaveLength(1);
  await openStopped();
  expect(buttons()).toEqual([
    expect.stringMatching(/^“.+” in /),
    "Add the Release",
  ]);
});

test("a release others need is said to be needed, five of them by name", async () => {
  await withOther({ needed_by: OTHERS.slice(0, 8) });
  await openStopped();
  expect(runs().getByRole("status").textContent).toMatch(
    /The release is still needed by: “.+ and 3 more$/,
  );
  expect(buttons()).toHaveLength(6);
  expect(buttons()[5]).toBe("Add the Release");
});
