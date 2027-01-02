// DanyWhere: the compact diagram in the page: a key tapped or held stands there
// as one, and its form changes the entries behind it together, which stay apart
// in the file.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/diagram/taps/cases.json";
import type { Lacks, WorkflowView } from "@/bindings";
import { keysOfExit } from "@/lib/keyPress";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import {
  actionsPart,
  ADD_ACTION,
  doesNow,
  inActions,
  LEADS,
  ONLY_LEADS,
} from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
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
      // Several keys, any of which does it, as the core's table writes them.
      const keys = all.split("|");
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
            .map((action) => ({ do: action })),
          like: null,
        },
        { op: "set_keys", keys },
      ];
    }),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};

const ENDS = "stop_recording recognize post_process history insert send_key";
/** F6 tapped starts a recording that F7, tapped, ends; held it records until it
 * is let go of. F8 tapped does nothing yet. */
const WAYS: Way[] = [
  [0, "press", "f6", 1],
  [1, "release", "f6", 2, "start_recording"],
  [1, "time", "f6", 3, "start_recording"],
  [3, "release", "f6", 0, ENDS],
  [2, "press", "f7", 4],
  [4, "release", "f7", 0, ENDS],
  [2, "press", "f8", 5],
  [5, "release", "f8", 2],
];
/** What only F6 tapped leads to. */
const BEHIND_TAP = [
  "2 press f7 4",
  "2 press f8 5",
  `4 release f7 0 ${ENDS}`,
  "5 release f8 2",
];
const SPLIT = [
  "hold F6",
  "press F6",
  "press F7",
  "press F8",
  "release F6",
  "release F6",
  "release F7",
  "release F8",
];
const WHOLE = ["hold F6", "release F6", "tap F6", "tap F7", "tap F8"];

/** What entries lack to run, each by the state it leaves and its event. */
type Stops = Record<string, Lacks[]>;
/** `view` with what the core says of those that don't run. */
const stoppedBy = (view: WorkflowView, stops: Stops): WorkflowView => ({
  ...view,
  not_running: [
    ...view.not_running,
    ...view.diagram.transitions.flatMap(({ from, on, exit }) => {
      const { circle, held, phase } = view.diagram.states[from];
      const lacks = stops[`${circle} ${on}`];
      return lacks
        ? [{ id: exit!, state: circle, down: held, phase, lacks }]
        : [];
    }),
  ],
});

let stored = NOTHING_YET;
const show = async (
  workflow: Pretended,
  compact: boolean,
  stops: Stops = {},
) => {
  setOsType("macos");
  stored = workflow;
  localStorage.setItem("danywhere.workflow.compact", String(compact));
  mockCommand("getWorkflowView", async () =>
    ok(stoppedBy(viewOf(stored), stops)),
  );
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async () => null);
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
const ways = () =>
  stored.exits
    .map(({ steps, ...exit }) =>
      [
        exit.from,
        exit.on,
        keysOfExit(exit).join("|") || null,
        exit.to,
        ...(steps as { do: string }[]).map((one) => one.do),
      ].join(" "),
    )
    .sort();
/** The ways that went and the ones that came since `was`. */
const since = (was: string[]) => ({
  went: was.filter((way) => !ways().includes(way)),
  came: ways().filter((way) => !was.includes(way)),
});

const boxes = () =>
  [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-box]"),
  ].flatMap((at) => {
    const event = drawnTexts(at)[0]?.textContent;
    return event ? [{ at, event: event.replace(/\s+/g, " ").trim() }] : [];
  });
const drawnNow = () =>
  boxes()
    .map(({ event }) => event)
    .sort();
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
    boxes()
      .find((one) => one.event === event)!
      .at.querySelector("rect")!,
  );
const openState = (number: number) =>
  point(
    [
      ...screen
        .getByTestId("workflow-picture")
        .querySelectorAll("svg [data-state]"),
    ]
      .find((one) => one.textContent?.trim() === String(number))!
      .querySelector("circle")!,
  );
const field = () => screen.getByTestId("workflow-field");
const button = (name: string | RegExp) =>
  within(field()).getByRole("button", { name });
const list = (name: string | RegExp) =>
  within(field()).getByRole("combobox", { name });
const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;
const pick = async (from: HTMLElement, option: RegExp) => {
  await press(from);
  const all = screen.getAllByRole("option");
  const one = all.find((each) => option.test(labelOf(each)));
  if (!one) throw new Error(`no ${option} in ${all.map(labelOf).join("; ")}`);
  await press(one);
  await settle();
};
const undo = async () => {
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  await settle();
};
const turn = async () => {
  await press(screen.getByRole("button", { name: "Compact View" }));
  await settle();
};
const changeKey = async (key: string) => {
  await press(button(/^Change Key/));
  await pressKeys(key);
  await settle();
};

describe("the switch", () => {
  test("draws a key tapped or held as one and back, is remembered, and changes nothing in the file", async () => {
    await show(made(WAYS), false);
    const before = JSON.stringify(stored);
    expect(drawnNow()).toEqual(SPLIT);
    await turn();
    expect(drawnNow()).toEqual(WHOLE);
    expect(localStorage.getItem("danywhere.workflow.compact")).toBe("true");
    await turn();
    expect(drawnNow()).toEqual(SPLIT);
    expect(JSON.stringify(stored)).toBe(before);
    expect(callsOf("editWorkflow")).toEqual([]);
  });

  test("the form open stays at the entry it is for", async () => {
    await show(made(WAYS), false);
    for (const half of ["press F7", "release F7"]) {
      await openBox(half);
      await turn();
      expect(field().getAttribute("aria-label")).toContain("tap F7");
      const does = doesNow();
      expect(does).not.toBe(ONLY_LEADS);
      // Back at the release, whose actions the form showed.
      await turn();
      expect(field().getAttribute("aria-label")).toContain("release F7");
      expect(doesNow()).toBe(does);
    }
  });
});

describe("the switch with the state open in which a key is down", () => {
  test("goes on at the tap, with a hold beside it too", async () => {
    for (const [state, tap] of [
      [4, "tap F7"],
      [1, "tap F6"],
    ] as const) {
      await show(made(WAYS), false);
      await openState(state);
      expect(field().getAttribute("aria-label")).toBe(`State ${state}`);
      const turned = screen.getByRole("button", { name: "Compact View" });
      turned.focus();
      await turn();
      expect(field().getAttribute("aria-label")).toStartWith(`“${tap}” in `);
      // The keyboard stays at the switch.
      expect(document.activeElement === turned).toBe(true);
      expect(within(field()).getByTestId("workflow-box")).toBeTruthy();
      cleanup();
    }
  });

  test("says that what was begun there is gone", async () => {
    await show(made(WAYS), false);
    await openState(4);
    await press(button("Add a Transition"));
    await pick(list("Event"), /^press down$/);
    await turn();
    expect(field().getAttribute("aria-label")).toStartWith("“tap F7” in ");
    expect(screen.queryByTestId("workflow-add") === null).toBe(true);
    expect(document.body.textContent).toContain(
      "Begun, not added and now gone: state 4.",
    );
  });

  test("any other state stays open", async () => {
    await show(made(WAYS), false);
    await openState(2);
    await turn();
    expect(field().getAttribute("aria-label")).toBe("State 2");
  });
});

describe("the form of a key that is tapped", () => {
  // F6 leads into state 1 from rest and from state 2, and its release is one.
  const TWO_PRESSES: Way[] = [
    [0, "press", "f6", 1],
    [2, "press", "f6", 1],
    [1, "release", "f6", 2, "discard_recording"],
    [1, "time", "f6", 3],
    [2, "press", "f7", 4],
    [4, "release", "f7", 0],
    [3, "release", "f6", 0],
  ];
  test("another key leaves the press in another state, and at what they share the key that one has", async () => {
    await show(made(TWO_PRESSES), true);
    const was = ways();
    const taps = () =>
      drawnNow().filter((event) => /^(tap|press) F(6|9)$/.test(event));
    expect(taps()).toEqual(["tap F6", "tap F6"]);
    await openBox("tap F6");
    const [, from] = /in (rest|state 2)/.exec(
      field().getAttribute("aria-label")!,
    )!;
    await changeKey("F9");
    const pressed = from === "rest" ? 0 : 2;
    expect(since(was)).toEqual({
      went: [
        `${pressed} press f6 1`,
        "1 release f6 2 discard_recording",
        "1 time f6 3",
      ].sort(),
      came: [
        `${pressed} press f9 1`,
        "1 release f9|f6 2 discard_recording",
        "1 time f9|f6 3",
      ].sort(),
    });
    await undo();
    expect(ways()).toEqual(was);
  });

  test("another key goes for the press and the release, and one Undo takes both back", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F7");
    await changeKey("F9");
    expect(since(was)).toEqual({
      went: ["2 press f7 4", `4 release f7 0 ${ENDS}`],
      came: ["2 press f9 4", `4 release f9 0 ${ENDS}`],
    });
    expect(field().getAttribute("aria-label")).toContain("tap F9");
    await undo();
    expect(ways()).toEqual(was);
  });

  test("beside a hold the key they share goes for all three", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F6");
    await changeKey("F9");
    expect(since(was).came).toEqual([
      "0 press f9 1",
      "1 release f9 2 start_recording",
      "1 time f9 3 start_recording",
    ]);
    // Letting go after the hold time stays on the old key, so the hold doesn't
    // run; tap and hold stand there all the same.
    const on = (key: string) =>
      drawnNow().filter((event) => event.endsWith(key));
    expect(on("F9")).toEqual(["hold F9", "tap F9"]);
    expect(on("F6")).toEqual(["release F6"]);
    expect(field().getAttribute("aria-label")).toContain("tap F9");
    await undo();
    expect(ways()).toEqual(was);
  });

  test("an action comes and goes at the release, and so does where it leads", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F8");
    expect(doesNow()).toBe(ONLY_LEADS);
    await pick(inActions().getByRole("combobox", { name: ADD_ACTION }), /disc/);
    expect(since(was).went).toEqual(["5 release f8 2"]);
    expect(since(was).came).toEqual([
      expect.stringMatching(/^5 release f8 2 \w+/),
    ]);
    await press(actionsPart().querySelector<HTMLElement>("[data-removes]")!);
    await settle();
    expect(ways()).toEqual(was);
    await pick(list(LEADS), /^a new state$/);
    expect(since(was)).toEqual({
      went: ["5 release f8 2"],
      came: ["5 release f8 6"],
    });
  });

  test("its removal takes both entries, and one Undo brings them back", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F7");
    await press(button("Delete Transition"));
    await settle();
    expect(since(was)).toEqual({
      went: ["2 press f7 4", `4 release f7 0 ${ENDS}`],
      came: [],
    });
    await undo();
    expect(ways()).toEqual(was);
  });

  test("beside a hold its removal leaves the press, and nothing is added", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F6");
    await press(button("Delete Transition"));
    await settle();
    expect(since(was)).toEqual({
      went: ["1 release f6 2 start_recording", ...BEHIND_TAP],
      came: [],
    });
    // One entry each again: no tap is left that the press could be a part of.
    expect(drawnNow().filter((event) => event.endsWith("F6"))).toEqual([
      "hold F6",
      "press F6",
      "release F6",
    ]);
  });

  test("the removal of the hold beside it leaves the tap", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("hold F6");
    await press(button("Delete Transition"));
    await settle();
    expect(since(was)).toEqual({
      went: ["1 time f6 3 start_recording", `3 release f6 0 ${ENDS}`],
      came: [],
    });
    expect(drawnNow()).toContain("tap F6");
  });

  test("the key that removes in the picture takes what the button takes", async () => {
    for (const [box, went] of [
      ["tap F6", ["1 release f6 2 start_recording", ...BEHIND_TAP]],
      ["hold F6", ["1 time f6 3 start_recording", `3 release f6 0 ${ENDS}`]],
      ["tap F7", ["2 press f7 4", `4 release f7 0 ${ENDS}`]],
    ] as const) {
      await show(made(WAYS), true);
      const was = ways();
      await openBox(box);
      await act(async () => {
        fireEvent.keyDown(screen.getByTestId("workflow-picture"), {
          key: "Backspace",
        });
      });
      await settle();
      expect(since(was)).toEqual({ went: [...went], came: [] });
      cleanup();
    }
  });
});

test("a new key to tap is the same in the file from either view", async () => {
  const files: string[] = [];
  for (const compact of [false, true]) {
    await show(made(WAYS), compact);
    await openState(2);
    await press(button("Add a Transition"));
    await press(button("Choose Key"));
    await pressKeys("F9");
    await settle();
    await pick(list("Event"), /^tap$/);
    await pick(list(LEADS), /^state 2$/);
    await press(button("Add"));
    await settle();
    expect(field().getAttribute("aria-label")).toContain("F9");
    expect(drawnNow()).toContain(compact ? "tap F9" : "press F9");
    files.push(JSON.stringify(stored));
    cleanup();
  }
  expect(files[0]).toBe(files[1]);
  expect(files[0]).toContain("f9");
});

// The core's own test holds it to the same table (`diagram/taps/tests.rs`), so
// that what the tests here see as one, the program draws as one too.
test.each(cases)("as the core says: $what", ({ boxes, named, taps }) => {
  const { exits } = made(
    boxes.map((box): Way => {
      const [from, on, keys, to, ...does] = box.split(" ");
      return [Number(from), on, keys, Number(to), does.join(" ")];
    }),
  );
  const names = named ? [{ circle: named, name: "Held" }] : [];
  const { diagram, taps: found } = viewOf({ exits, names });
  const said = (way: number) => {
    const { from, on, keys, more = [] } = diagram.transitions[way];
    const all = [keys, ...more.map((one) => one.keys)].join("|");
    return `${diagram.states[from].circle} ${on} ${all}`;
  };
  expect(
    found.map(({ presses, release, hold }) =>
      [...presses, release, ...(hold === null ? [] : [hold])]
        .map(said)
        .join(", "),
    ),
  ).toEqual(taps);
});

describe("a key tapped or held that doesn't run yet", () => {
  const TAP: Way[] = [
    [0, "press", "f6", 1],
    [1, "release", "f6", 2, "start_recording"],
  ];
  const endIn = (state: number): Lacks => ({
    kind: "end-of-recording",
    state,
    keys: [],
  });
  const NO_END = "No key ends the recording in state 2.";

  /** The events of the boxes drawn dashed, all of them with the triangle. */
  const stopped = () => {
    const signs = [
      ...screen
        .getByTestId("workflow-marks")
        .querySelectorAll("[data-stopped]"),
    ].map((sign) => sign.getAttribute("data-stopped"));
    const dashed = boxes().filter(({ at }) =>
      at.querySelector("rect")!.hasAttribute("stroke-dasharray"),
    );
    expect(dashed.map(({ at }) => at.getAttribute("data-box")).sort()).toEqual(
      signs.sort(),
    );
    return dashed.map(({ event }) => event).sort();
  };
  const runs = () => screen.getByTestId("box-runs").textContent!.trim();

  test("is one all the same, and its form says once what is missing", async () => {
    await show(made(TAP), true, {
      "0 press": [endIn(2)],
      "1 release": [endIn(2)],
    });
    expect(drawnNow()).toEqual(["tap F6"]);
    expect(stopped()).toEqual(["tap F6"]);
    await openBox("tap F6");
    expect(runs()).toBe(`Doesn’t run yet: ${NO_END}`);
  });

  test("its key changes and it goes as a whole, and one Undo takes that back", async () => {
    await show(made(TAP), true, {
      "0 press": [endIn(2)],
      "1 release": [endIn(2)],
    });
    const was = ways();
    await openBox("tap F6");
    await changeKey("F9");
    expect(ways()).toEqual(["0 press f9 1", "1 release f9 2 start_recording"]);
    expect(stopped()).toEqual(["tap F9"]);
    await undo();
    expect(ways()).toEqual(was);
    await openBox("tap F6");
    await press(button("Delete Transition"));
    await settle();
    expect(ways()).toEqual([]);
    await undo();
    expect(ways()).toEqual(was);
    expect(stopped()).toEqual(["tap F6"]);
  });

  test("a hold that doesn't run says nothing of the tap beside it", async () => {
    await show(made(WAYS.filter(([from]) => from !== 3)), true);
    expect(stopped()).toEqual(["hold F6"]);
    await openBox("hold F6");
    expect(runs()).toBe(
      "Doesn’t run yet: No key ends the recording in state 3.Add the Release",
    );
    await openBox("tap F6");
    expect(runs()).toBe("Runs.");
  });

  const END: Way[] = [...TAP, [2, "press", "f7", 4], [4, "release", "f7", 0]];
  const DISCARDS: Way[] = [
    ...END.slice(0, 3),
    [4, "release", "f7", 0, "discard_recording"],
  ];
  const everywhere = [endIn(4)];
  const start = { "0 press": everywhere, "1 release": everywhere };
  test.each([
    [
      "each its own of two that don't run",
      WAYS.filter(([from]) => from !== 3),
      { "0 press": [endIn(2)], "1 release": [endIn(2)] },
      { "tap F6": NO_END },
    ],
    [
      "the release leaves the recording running",
      END,
      { ...start, "2 press": everywhere, "4 release": everywhere },
      {
        "tap F7":
          "The recording would go on. “finish text recording” or “discard text recording” is missing.",
        "tap F6":
          "“tap F7” in state 2 doesn’t run. The recording would go on. “finish text recording” or “discard text recording” is missing.",
      },
    ],
    [
      // The press is the tap's and the hold's, and so is what it lacks.
      "a tap leaves the recording running that the hold beside it ends",
      [...END, [4, "time", "f7", 6], [6, "release", "f7", 0, ENDS]],
      { "2 press": everywhere, "4 release": everywhere },
      {
        "tap F7":
          "The recording would go on. “finish text recording” or “discard text recording” is missing.",
        "hold F7":
          "“tap F7” in state 2 doesn’t run. The recording would go on. “finish text recording” or “discard text recording” is missing.",
      },
    ],
    [
      "the release only discards",
      DISCARDS,
      { ...start, "2 press": everywhere },
      { "tap F7": NO_END, "tap F6": NO_END },
    ],
    [
      "its key is down already",
      DISCARDS,
      {
        "2 press": [{ kind: "never-happens" }],
        "4 release": [{ kind: "nobody-comes" }],
      },
      { "tap F7": "F7 is already down here." },
    ],
    [
      "nobody comes to the state it is pressed in",
      [...WAYS, [8, "press", "f9", 9], [9, "release", "f9", 0]],
      {},
      {
        "tap F9":
          "No transition that runs and that this one can follow leads to state 8.",
      },
    ],
  ] as [string, Way[], Stops, Record<string, string>][])(
    "what it lacks is said of what the picture draws: %s",
    async (_, workflow, stops, says) => {
      await show(made(workflow), true, stops);
      expect(stopped()).toEqual(expect.arrayContaining(Object.keys(says)));
      for (const [box, why] of Object.entries(says)) {
        await openBox(box);
        expect(runs()).toBe(`Doesn’t run yet: ${why}`);
      }
    },
  );

  test("while another key is held whose release is missing, the place for it stays in sight", async () => {
    await show(
      made([...WAYS, [3, "press", "f9", 9], [9, "release", "f9", 3]]),
      true,
    );
    expect(drawnNow()).toEqual(
      expect.arrayContaining(["press F9", "release F9", "tap F6", "tap F7"]),
    );
    const places = screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-place]");
    expect(places).toHaveLength(1);
    await openBox("press F9");
    expect(runs()).toMatch(
      /^Doesn’t run yet: “release F6” is missing in state \d+: what happens when the key is let go of there\./,
    );
    await press(button("Add the Release"));
    await settle();
    expect(field().getAttribute("aria-label")).toMatch(
      /^New transition from state \d+$/,
    );
  });

  test("the state the key is pressed in says what stops elsewhere for want of an end", async () => {
    await show(made(DISCARDS), true, { ...start, "2 press": everywhere });
    await openState(2);
    const elsewhere = within(field()).getAllByTestId("stopped-elsewhere");
    expect(elsewhere.map(({ textContent }) => textContent)).toEqual([
      expect.stringMatching(
        /^“tap F6” in rest .+: No key ends the recording in state 2\.$/,
      ),
    ]);
  });
});

describe("where a key is no longer tapped", () => {
  test("a press that got an action stands apart in the compact view too", async () => {
    await show(made(WAYS), false);
    await openBox("press F8");
    expect(doesNow()).toBe(ONLY_LEADS);
    await pick(inActions().getByRole("combobox", { name: ADD_ACTION }), /disc/);
    await turn();
    expect(drawnNow()).toEqual(
      // State 2 stands there twice: with the recording and, once F8 has
      // discarded it, without.
      ["hold F6", "press F8", "press F8", "release F6", "release F8"]
        .concat("tap F6", "tap F7", "tap F7")
        .sort(),
    );
    expect(field().getAttribute("aria-label")).toContain("press F8");
  });

  test("the form stays at an entry that is still there and says what doesn't run", async () => {
    await show(made(WAYS), true);
    const was = ways();
    await openBox("tap F8");
    const runs = () => screen.getByTestId("box-runs").textContent;
    expect(runs()).not.toContain("F8");
    // Held instead: nothing says what letting go of it does then.
    await pick(list("Event"), /^hold$/);
    expect(since(was)).toEqual({
      went: ["5 release f8 2"],
      came: ["5 time f8 2"],
    });
    expect(drawnNow()).toContain("press F8");
    expect(field().getAttribute("aria-label")).toContain("hold F8");
    expect(runs()).toContain("F8");
  });
});
