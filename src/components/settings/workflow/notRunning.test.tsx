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
import i18n from "i18next";
import type {
  Lacks,
  OtherKey,
  WorkflowEditing,
  WorkflowView,
} from "@/bindings";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { saidText } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { graphOf, type T } from "@/lib/workflowDiagram/fromView";
import { KeepsHeight } from "./KeepsHeight";
import { commandAt, notRunningSentence } from "./notRunning";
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
    ? [{ id: START.exit!, state: 0, down: [], phase: "idle", lacks }]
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
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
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
    {
      id: release.exit!,
      state: AFTER.circle,
      down: [],
      phase: AFTER.phase,
      lacks: [RELEASE],
    },
  ];
  const lacks = graphOf(two, "linux", (key: string) => key)
    .trans.filter(({ exit }) => exit === release.exit)
    .map((box) => box.lacks ?? null);
  expect(lacks).toEqual([null, [RELEASE]]);
});

// The commands aren't drawn, so neither is what they record: the picture has the
// state as if nothing ran there.
test("a box in a state only a command leads to is drawn with what it lacks", () => {
  const F9: Lacks = { kind: "release", keys: ["f9"], state: AFTER.circle };
  const drawn = (more: WorkflowView["diagram"]["transitions"]) => {
    const one = view([]);
    const from = PLACES.length;
    const [circle, held, main_keys] = [99, [], []];
    one.diagram.states.push({ circle, held, main_keys, phase: "idle" });
    const press = { ...START, keys: "f9", main_key: "f9", steps: [] };
    one.diagram.transitions.push({ ...press, from, exit: "aside" }, ...more);
    one.not_running = [
      { id: "aside", state: 99, down: [], phase: "text", lacks: [F9] },
    ];
    const { trans } = graphOf(one, "linux", (key: string) => key);
    const aside = trans.find(({ exit }) => exit === "aside")!;
    const releases = aside.releases ?? [];
    return [
      aside.lacks ?? null,
      releases.map(({ from: at, keys }) => [at, keys]),
    ];
  };
  expect(drawn([])).toEqual([[F9], [[START.to!, "f9"]]]);
  // What leads back into it doesn't lead there from rest.
  const back = { ...START, from: PLACES.length, to: PLACES.length };
  expect(drawn([back])).toEqual([[F9], [[START.to!, "f9"]]]);
  // Where a key leads there, the picture has the state as that way has it, and
  // says nothing of the other.
  expect(drawn([{ ...START, to: PLACES.length }])).toEqual([null, []]);
});

test("its form says what is missing and draws it only as one presses the button", async () => {
  await show([RELEASE]);
  await openStopped();
  const says = field().getByTestId("box-runs");
  expect(says.textContent).toMatch(
    /Doesn’t run yet: “release .+” is missing in state \d+: what happens when the key is let go of there\./,
  );
  expect(rawTextIn()).toEqual([]);
  expect(callsOf("editWorkflow")).toEqual([]);
  await press(within(says).getByRole("button", { name: "Add the Release" }));
  await settle();
  // The new box, at the state named, with its key and nothing stored yet.
  expect(field().getByTestId("workflow-add").textContent).toContain("Space");
  expect(callsOf("editWorkflow")).toEqual([]);
});

// Only a tap leaves out the state in between, where its press is meant.
test("a release missing where only a command leads is missing there, not where the command is given", () => {
  const exit = {
    ...FIRST.editing.exits[0],
    id: "aside",
    from: AFTER.circle,
    on: "command",
    keys: "toggle",
    to: 99,
  } as WorkflowEditing["exits"][number];
  const t = i18n.getFixedT("en") as unknown as T;
  const says = notRunningSentence(
    commandAt(exit, undefined, [{ kind: "release", keys: ["f9"], state: 99 }]),
    {
      drawn: {
        states: [{ circles: [AFTER.circle], number: AFTER.circle }],
        boxes: [],
        missing: [],
      } as unknown as Drawn,
      editing: { ...FIRST.editing, exits: [...FIRST.editing.exits, exit] },
      scope: DEFAULTS_SCOPE,
      os: "linux",
      t,
      language: "en",
    },
  );
  expect(says).toContain("99");
});

// What an action lacks, and at which box, is in `missingInWords.test.tsx`.
for (const [lack, says] of [
  [
    { kind: "end-of-recording", state: AFTER.circle, keys: [] },
    /^Doesn’t run yet: No key ends the recording in state \d+\.$/,
  ],
  [
    { kind: "down-at-rest", keys: ["f9"], exit: START.exit! },
    "At rest F9 would still be down. Have the transition lead to a new state; from there “release F9” leads to rest.",
  ],
  [
    { kind: "way-to-rest", state: AFTER.circle },
    /^Doesn’t run yet: No way leads from state \d+ back to rest\.$/,
  ],
  [{ kind: "never-happens" }, "Ctrl+Alt+Shift+Space is already down here."],
  // What is wrong with the box itself.
  ...Object.entries({
    "unknown-step":
      "An action of Ctrl+Alt+Shift+Space this version doesn't know.",
    "step-value-of-wrong-kind":
      "An action of Ctrl+Alt+Shift+Space this version doesn't know.",
    "key-twice":
      "Two transitions of one state have the same trigger: Ctrl+Alt+Shift+Space.",
    "key-not-taken": "Ctrl+Alt+Shift+Space isn't registered on this computer.",
    "end-not-on-linux":
      "On Linux Ctrl+Alt+Shift+Space never ends the recording here: during a recording DanyWhere hears only keys there that also start one. Use the same key to start and to end.",
    "post-process-never":
      "Post-processing is off in the defaults. Switch it on first.",
    "of-a-later-day":
      "The workflow has a problem this version can't name (of-a-later-day).",
  }).map(([code, says]) => [{ kind: "fault", exit: START.exit, code }, says]),
  // A key no action can press here: which one, and why.
  ...(
    [
      [
        "shift",
        "modifiers_alone",
        "DanyWhere can’t press Shift alone, only together with another key.",
      ],
      ["Escape", "wayland", "DanyWhere can’t press Esc under Wayland."],
      ["fn+f5", "not_here", "DanyWhere can’t press Fn+F5 on this computer."],
    ] as const
  ).map(([keys, why, says]) => [
    { kind: "key-not-sent", exit: START.exit, keys, why },
    says,
  ]),
  // An action no box has, what the program can't carry out there, and
  // whatever it may name that this page doesn't know.
  ...[
    { kind: "step", action: "type_text", need: "insert", exit: START.exit },
    { kind: "not-carried-out", exit: START.exit },
    { kind: "of-a-later-day" },
  ].map((lack) => [
    lack as never,
    "DanyWhere can’t carry out this transition’s actions in rest (0).",
  ]),
] as [Lacks, string | RegExp][])
  test(`what is missing in a person's words: ${JSON.stringify(lack)}`, async () => {
    await show([lack]);
    await openStopped();
    const text = field().getByTestId("box-runs").textContent!.trim();
    if (typeof says === "string") expect(text).toBe(`Doesn’t run yet: ${says}`);
    else expect(text).toMatch(says);
    // Rest has no place for a release.
    expect(
      within(field().getByTestId("box-runs")).queryAllByRole("button"),
    ).toHaveLength(0);
    expect(rawTextIn()).toEqual([]);
  });

for (const [on, says] of [
  ["press", "F9 is already down here."],
  ["release", "Ctrl+Alt+Shift+Space is down here, not F9."],
  ["time", "Ctrl+Alt+Shift+Space is down here, not F9."],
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
        phase: AFTER.phase,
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
  expect(runs.textContent!.trim()).toBe("Runs.");
  expect(runs.className).toBe(room);
  expect(room).toMatch(/\bmin-h-15\b/);
});

// Only the words scroll; a long button makes the room higher.
test("no button beside the sentence has to be scrolled to", async () => {
  await withOther({ next: OTHERS.slice(0, 2), all: OTHERS });
  await openStopped();
  const scrolls = (part: Element) => part.className.includes("overflow-y-auto");
  expect(scrolls(field().getByTestId("box-runs"))).toBe(false);
  expect(scrolls(runs().getByRole("status"))).toBe(true);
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
/** The start, with what the program says of the boxes next to it; `lacks` its
 * release unless said otherwise. */
const withOther = (other: Partial<OtherKey>, lacks: Lacks[] = [RELEASE]) => {
  const shown = view(lacks);
  const said = { id: START.exit!, next: [], before: false, all: [] };
  shown.other_keys = [{ ...said, keys: ["f8"], ...other }];
  return show(lacks, shown);
};
const runs = () => within(field().getByTestId("box-runs"));
const buttons = () =>
  runs()
    .getAllByRole("button")
    .map((button) => saidText(button));

const mocked = () =>
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: null }),
  );
const said = () => runs().getByRole("status").textContent!.trim();
const KEY = "Ctrl+Alt+Shift+Space";

test("the next boxes on the old key are named first, and one press gives the new one to all", async () => {
  mocked();
  // Letting go begins no dictation here.
  const releases = transitions.filter(({ on }) => on === "release");
  const all = [...new Set(releases.flatMap(({ exit }) => exit ?? []))];
  await withOther({ next: OTHERS.slice(0, 2), all });
  await openStopped();
  expect(runs().getByRole("status").textContent).toMatch(
    /^\s*Still on F8: “.+” in .+, “.+” in .+Doesn’t run yet: .+/,
  );
  const [first, second, give, add, ...more] = buttons();
  expect([first, second].every((name) => /^“.+” in /.test(name))).toBe(true);
  expect(give).toBe(
    `Use ${KEY} Also at the ${all.length} Transitions Still on F8`,
  );
  expect(add).toBe("Add the Release");
  expect(more).toEqual([]);
  expect(rawTextIn()).toEqual([]);
  expect(callsOf("editWorkflow")).toEqual([]);
  await press(runs().getByRole("button", { name: give }));
  await settle();
  expect(callsOf("editWorkflow").map(([, edit]) => edit)).toEqual([
    {
      op: "several",
      edits: all.map((exit) => ({ op: "set_keys", exit, keys: [START.keys] })),
    },
  ]);
});

test("it says so where the old key also starts a dictation", async () => {
  const all = [OTHERS[0], START.exit!];
  await withOther({ next: [OTHERS[0]], all });
  await openStopped();
  expect(buttons()[1]).toBe(
    `Use ${KEY} Also at the 2 Transitions Still on F8, Including Where F8 Starts a Dictation`,
  );
});

test("a name opens its box, and one box is named once", async () => {
  await withOther({ next: [OTHERS[0], OTHERS[0]], all: [OTHERS[0]] });
  await openStopped();
  const [name, give, add] = buttons();
  expect(give).toBe(`Use ${KEY} Also at the Transition Still on F8`);
  expect(add).toBe("Add the Release");
  await press(runs().getByRole("button", { name }));
  await settle();
  expect(saidText(screen.getByTestId("workflow-field"))).toContain(name);
  expect(runs().getByRole("status").textContent).not.toMatch(/still on/i);
});

test("where no one key is meant, or the new one is used already, there is only the hint", async () => {
  await withOther({ next: OTHERS.slice(0, 2), keys: ["f8", "f9"] });
  await openStopped();
  expect(runs().getByRole("status").textContent).toContain(
    "Still on F8, F9: “",
  );
  expect(buttons()).toHaveLength(3);
  expect(buttons()[2]).toBe("Add the Release");
});

test("a box that runs has the hint and both buttons too", async () => {
  const next = transitions.find(({ from }) => from === START.to)!.exit!;
  await withOther({ next: [next], all: [next] }, []);
  await open('[data-box="0"]');
  expect(said()).toMatch(/^Still on F8: “.+” in .+Runs\.$/);
  expect(buttons().slice(1)).toEqual([
    `Use ${KEY} Also at the Transition Still on F8`,
    "Add the Release",
  ]);
});

test("where the next box waits further on, the state right after needs no release", async () => {
  const further = ({ from, to }: (typeof transitions)[number]) =>
    from !== START.to && to !== START.to && from !== START.from;
  const next = transitions.find(further)!.exit!;
  await withOther({ next: [next], all: [next] }, []);
  await open('[data-box="0"]');
  expect(buttons().slice(1)).toEqual([
    `Use ${KEY} Also at the Transition Still on F8`,
  ]);
});

test("a box that waits itself names what stands before it, and needs no release", async () => {
  const never: Lacks = { kind: "never-happens" };
  const other = { next: [OTHERS[0]], all: [OTHERS[0]], before: true };
  await withOther(other, [never]);
  await openStopped();
  expect(said()).toMatch(/^Before this, still on F8: “.+Doesn’t run yet: /);
  expect(buttons()).toHaveLength(2);
});
