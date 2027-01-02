// DanyWhere: what a box lacks to run is said in the names its form shows, with
// the box it is missing at, and the form of a state says which boxes elsewhere
// don't run for want of something there, as after "Delete Transition".
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type {
  Lacks,
  Recorded,
  WorkflowEditing,
  WorkflowView,
} from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts, saidText } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";

setDefaultTimeout(120_000);
afterEach(async () => {
  cleanup();
  await switchTestLanguage("en");
});

type Way = [from: number, on: string, keys: string, to: number, does?: string];

/** `ways` one after the other, each to the state with that number; their boxes
 * are `w1`, `w2` and so on. */
const made = (ways: Way[]): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(
      ([from, on, keys, to, does = ""]): WorkflowEdit => ({
        op: "add_exit",
        from: { circle: from },
        on,
        keys,
        to: { circle: to },
        steps: does
          .split(" ")
          .filter(Boolean)
          .map((action) => ({ do: action })),
        like: null,
      }),
    ),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};

const END = "stop_recording recognize history insert";
const PROCESSED = "stop_recording recognize post_process history insert";
/** Held to talk. */
const TALK: Way[] = [
  [0, "press", "space", 1, "start_recording"],
  [1, "release", "space", 0, PROCESSED],
];

let stored = NOTHING_YET;
/** What the program says of boxes the pretended one doesn't know of. */
type Says = (stored: Pretended, view: WorkflowView) => Partial<WorkflowView>;
const show = async (
  workflow: Pretended,
  says: Says = () => ({}),
  keysAt?: WorkflowEditing["keys_at"],
) => {
  setOsType("linux");
  stored = workflow;
  mockCommand("getWorkflowView", async () => {
    const view = viewOf(stored);
    return ok({ ...view, ...says(stored, view) });
  });
  mockCommand("getWorkflowEditing", async () => {
    const editing = editingOf(stored);
    return { ...editing, keys_at: keysAt ?? editing.keys_at };
  });
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("editWorkflow", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({ told: { kind: "changed" as const }, undo: null });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
};
/** Each of `ids` doesn't run for want of `lacks`, wherever it is drawn. */
const lacking =
  (lacks: Lacks, ids: string[]): Says =>
  ({ exits }, view) => ({
    not_running: exits
      .filter(({ id }) => ids.includes(id))
      .flatMap(({ id, from }) =>
        view.diagram.states
          .filter(({ circle }) => circle === from)
          .map(({ held, phase }) => ({
            id,
            state: from,
            down: held,
            phase,
            lacks: [lacks],
          })),
      ),
  });

const field = () => within(screen.getByTestId("workflow-field"));
/** Opens the part of the picture whose text begins with `text`, of several the
 * `nth`. */
const open = async (part: "box" | "state", text: string, nth = 0) => {
  const drawn = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll(`svg [data-${part}]`),
  ].filter((one) => drawnTexts(one)[0]?.textContent?.startsWith(text));
  const id = drawn[nth].getAttribute(`data-${part}`);
  const at = screen
    .getByTestId("workflow-marks")
    .querySelector(`[data-${part}="${id}"]`)!;
  const where = { button: 0, clientX: 10, clientY: 10 };
  await act(async () => {
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const said = () =>
  within(field().getByTestId("box-runs"))
    .getByRole("status")
    .textContent!.trim();
/** What a state's form says of boxes elsewhere, one line each. */
const elsewhere = () =>
  field()
    .queryAllByTestId("stopped-elsewhere")
    .map((row) => saidText(row).replace(/\s+/g, " ").trim());

// ---- a name the form shows -----------------------------------------------------

/** As the program sends it, whose type calls the actions otherwise: of the box
 * `w2`, where a recording shows, unless it says otherwise. */
type Sent =
  | {
      kind: "step";
      action: string;
      need: string;
      recorded?: Recorded;
      exit?: string;
    }
  | { kind: "end-of-recording"; state: number; keys: string[] }
  | { kind: "not-carried-out" };
const sent = (lacks: Sent) =>
  ({ exit: "w2", recorded: "shown", ...lacks }) as unknown as Lacks;

const WANTS_END: Sent = {
  kind: "step",
  action: "post_process",
  need: "recognize",
};

test("without “finish text recording” the sentence calls it by that name", async () => {
  await show(made(TALK), (now, view) =>
    JSON.stringify(now.exits[1].steps).includes("stop_recording")
      ? {}
      : lacking(sent(WANTS_END), ["w1", "w2"])(now, view),
  );
  await open("box", "release Space");
  expect(said()).toBe("Runs.");
  await press(
    field().getByRole("button", { name: "Remove “finish text recording”" }),
  );
  await settle();
  expect(said()).toBe(
    "Doesn’t run yet: “post-process” needs “finish text recording”.",
  );
  // At the start, which waits for it, it says at which box.
  await open("box", "press Space");
  expect(said()).toBe(
    "Doesn’t run yet: “release Space” in state 1 doesn’t run. “post-process” needs “finish text recording”.",
  );
  expect(rawTextIn()).toEqual([]);
});

const ENDS = {
  kind: "step",
  action: "stop_recording",
  need: "shown_recording",
} as const;

/** Of the boxes `w1`, a start, and `w2`, which does `does` in state 1. */
const NAMES: [
  does: string,
  lacks: Sent,
  says: string,
  start?: string,
  on?: string,
][] = [
  // An action in the place of the one that is missing.
  [
    "insert",
    { kind: "step", action: "insert", need: "recognize" },
    "“insert” needs “finish instruction recording”.",
    "start_instruction",
  ],
  [
    "stop_recording insert",
    { kind: "step", action: "insert", need: "recognize" },
    "“finish text recording” no longer fits like this. Remove it and add it again.",
  ],
  [
    "stop_recording recognize insert",
    { kind: "step", action: "insert", need: "history" },
    "“finish text recording” no longer fits like this. Remove it and add it again.",
  ],
  [
    "pass_key",
    { kind: "step", action: "pass_key", need: "discard_recording" },
    "“let the key through” needs “discard text recording”.",
  ],
  // The kind of recording isn't the one the action was for.
  [
    "stop_recording recognize post_process history insert",
    { kind: "step", action: "post_process", need: "text_recording" },
    "“post-process” no longer fits like this. Remove it and add it again.",
    "start_instruction",
  ],
  [
    "stop_recording recognize start_instruction",
    { kind: "step", action: "start_instruction", need: "text_recording" },
    "“start instruction recording” isn’t possible after “finish instruction recording”.",
    "start_instruction",
  ],
  // What no form makes.
  [
    "stop_recording recognize history insert insert",
    { kind: "step", action: "insert", need: "insert_or_clipboard" },
    "“insert” isn’t possible in this place.",
  ],
  [
    "stop_recording recognize history send_key",
    { kind: "step", action: "send_key", need: "insert" },
    "“press a key” needs “insert”.",
  ],
  [
    "stop_recording recognize history insert send_key",
    { kind: "step", action: "send_key", need: "key" },
    "“press a key” has no key yet.",
  ],
  [
    "stop_recording recognize post_process check_names history insert",
    { kind: "step", action: "check_names", need: "recognize" },
    "“check names” no longer fits like this. Remove it and add it again.",
  ],
  // A recording it doesn't find.
  [
    "stop_recording recognize history insert",
    { ...ENDS, recorded: "no" },
    "“finish text recording” isn’t possible, since no recording runs in state 1.",
    "",
  ],
  [
    "stop_recording recognize history insert",
    { ...ENDS, recorded: "on_other_ways" },
    "“finish text recording” isn’t possible: depending on the way there, no recording runs in state 1.",
  ],
  [
    "stop_recording recognize history insert",
    { ...ENDS, recorded: "secret" },
    "“finish text recording” needs “show text recording”.",
    "start_secret",
  ],
  [
    "reveal_recording",
    { kind: "step", action: "reveal_recording", need: "secret_recording" },
    "“show text recording” isn’t possible, since the recording already shows.",
  ],
  // A recording that goes on, and one there already.
  [
    "",
    { kind: "end-of-recording", state: 1, keys: [] },
    "The recording would go on. “finish text recording” or “discard text recording” is missing.",
  ],
  [
    "",
    { kind: "end-of-recording", state: 1, keys: [] },
    "The recording would go on. “finish instruction recording” or “discard the recording” is missing.",
    "start_instruction",
  ],
  [
    // The recording before it is over, the one it starts isn't.
    "stop_recording recognize start_instruction",
    { kind: "end-of-recording", state: 1, keys: [] },
    "The recording would go on. “finish instruction recording” or “discard the recording” is missing.",
  ],
  [
    "start_recording",
    { kind: "step", action: "start_recording", need: "no_recording" },
    "“start text recording” isn’t possible, since a recording already runs in state 1.",
  ],
  [
    "insert",
    { kind: "not-carried-out" },
    "DanyWhere can’t carry out this transition’s actions in state 1.",
  ],
];
for (const [does, lacks, says, start = "start_recording"] of NAMES)
  test(`${start}, ${does}, ${JSON.stringify(lacks)}: ${says}`, async () => {
    await show(
      made([
        [0, "press", "f5", 1, start],
        [1, "press", "f6", 0, does],
      ]),
      lacking(sent(lacks), ["w1", "w2"]),
    );
    await open("box", "press F6");
    expect(said()).toBe(`Doesn’t run yet: ${says}`);
    expect(rawTextIn()).toEqual([]);
    // At the box before it: that it is missing at the other one.
    await open("box", "press F5");
    expect(said()).toBe(
      `Doesn’t run yet: “press F6” in state 1 doesn’t run. ${says}`,
    );
  });

test("a box that waits for one that runs on another way names it so", async () => {
  await show(
    // The first in the file, whose way there is without a recording.
    made([
      [0, "press", "f7", 1],
      [1, "press", "f6", 0, END],
      [0, "press", "f5", 1, "start_recording"],
    ]),
    // The end runs after F5, so the program says it of the way with F7 alone.
    lacking(sent({ ...ENDS, recorded: "on_other_ways" }), ["w1"]),
  );
  await open("box", "press F7");
  expect(said()).toBe(
    "Doesn’t run yet: On this way “press F6” in state 1 doesn’t run. “finish text recording” isn’t possible, since no recording runs in state 1.",
  );
});

test("where a state is drawn with a recording and without one, the hint names the one it speaks of", async () => {
  // The end has lost its action, so the recording runs on into the state that
  // starts it: 1 without a recording, 3 with it.
  await show(
    made([
      [0, "press", "f5", 1],
      [1, "press", "f6", 2, "start_recording"],
      [2, "release", "f6", 1],
    ]),
    lacking(
      sent({ kind: "step", action: "start_recording", need: "no_recording" }),
      ["w2", "w3"],
    ),
  );
  const why =
    "“start text recording” isn’t possible, since a recording already runs in state 3.";
  for (const [box, nth, says] of [
    ["press F6", 0, `“press F6” in state 3 doesn’t run. ${why}`],
    ["press F6", 1, why],
    ["release F6", 0, `“press F6” in state 3 doesn’t run. ${why}`],
  ] as const) {
    await open("box", box, nth);
    expect([box, nth, said()]).toEqual([box, nth, `Doesn’t run yet: ${says}`]);
  }
});

/** A start that records nothing, and three ends behind it that want a
 * recording. */
const WITHOUT_START: Way[] = [
  [0, "press", "f5", 1],
  [1, "press", "f6", 0, END],
  [1, "press", "f7", 0, END],
  [1, "release", "f5", 0, END],
];
const threeLackIt: Says = ({ exits }) => {
  const lacks = ["w2", "w3", "w4"].map((exit) =>
    sent({ ...ENDS, recorded: "no", exit }),
  );
  return {
    not_running: exits.map(({ id, from }, at) => ({
      id,
      state: from,
      down: from === 0 ? [] : ["f5"],
      phase: "idle",
      lacks: at === 0 ? lacks : [lacks[at - 1]],
    })),
  };
};

test("boxes further on that lack the same are named together, after one reason", async () => {
  await show(made(WITHOUT_START), threeLackIt);
  await open("box", "press F5");
  expect(said()).toBe(
    "Doesn’t run yet: “finish text recording” isn’t possible, since no recording runs in state 1. This applies to “press F6” in state 1, “press F7” in state 1, and “release F5” in state 1.",
  );
  await open("box", "press F6");
  expect(said()).toBe(
    "Doesn’t run yet: “finish text recording” isn’t possible, since no recording runs in state 1.",
  );
  expect(rawTextIn()).toEqual([]);
  cleanup();
  await switchTestLanguage("de");
  await show(made(WITHOUT_START), threeLackIt);
  await open("box", "F5");
  expect(said()).toBe(
    "Läuft noch nicht: „Textaufnahme abschließen“ geht nicht, weil in Zustand 1 keine Aufnahme läuft. Das betrifft „F6 drücken“ in Zustand 1, „F7 drücken“ in Zustand 1 und „F5 loslassen“ in Zustand 1.",
  );
});

test("a box that lacks the same as others further on stands among them", async () => {
  await show(made(WITHOUT_START), (now, view) => {
    const [first, ...more] = threeLackIt(now, view).not_running!;
    const press = more.find(({ id }) => id === "w2")!;
    return {
      not_running: [
        first,
        { ...press, lacks: first.lacks },
        ...more.filter((one) => one !== press),
      ],
    };
  });
  await open("box", "press F6");
  expect(said()).toBe(
    "Doesn’t run yet: “finish text recording” isn’t possible, since no recording runs in state 1. This applies to “press F6” in state 1, “press F7” in state 1, and “release F5” in state 1.",
  );
});

test("a command from outside is named with its own state, and only where no box lacks it too", async () => {
  const why =
    "“finish text recording” isn’t possible: depending on the way there, no recording runs in state 1.";
  const shown = async (ways: Way[], exits: string[]) => {
    await show(
      made([[0, "press", "f7", 1], [1, "command", "toggle", 0, END], ...ways]),
      () => ({
        not_running: [
          {
            id: "w1",
            state: 0,
            down: [],
            phase: "idle" as const,
            lacks: exits.map((exit) =>
              sent({ ...ENDS, recorded: "on_other_ways", exit }),
            ),
          },
        ],
      }),
    );
    await open("box", "press F7");
  };
  await shown([], ["w2"]);
  expect(said()).toBe(
    `Doesn’t run yet: On this way --toggle-transcription in state 1 doesn’t run. ${why}`,
  );
  cleanup();
  await shown([[1, "release", "f7", 0, END]], ["w2", "w3"]);
  expect(said()).toBe(
    `Doesn’t run yet: On this way “release F7” in state 1 doesn’t run. ${why}`,
  );
  expect(rawTextIn()).toEqual([]);
});

test("a command from outside is named with the one drawing of its state where it holds", async () => {
  // State 1 without a recording, and 3 in the picture with one.
  await show(
    made([
      [0, "press", "f7", 1],
      [1, "command", "toggle", 0, END],
      [0, "press", "f5", 2],
      [2, "release", "f5", 1, "start_recording"],
    ]),
    lacking(sent({ ...ENDS, recorded: "on_other_ways" }), ["w1"]),
  );
  await open("box", "press F7");
  expect(said()).toBe(
    "Doesn’t run yet: On this way --toggle-transcription in state 1 doesn’t run. “finish text recording” isn’t possible, since no recording runs in state 1.",
  );
});

test("a missing release is said, offered and drawn only at the drawing of the state where the key is down", async () => {
  // State 1 without a recording and with no key down, and 2 in the picture with
  // F5 down and the recording it begins.
  await show(
    made([
      [0, "press", "f7", 1],
      [0, "press", "f5", 1, "start_recording"],
      [1, "press", "f6", 0],
    ]),
    lacking({ kind: "release", keys: ["f5"], state: 1 }, ["w2"]),
  );
  await open("box", "press F5");
  expect(said()).toBe(
    "Doesn’t run yet: “release F5” is missing in state 2: what happens when the key is let go of there.",
  );
  const buttons = () =>
    field().queryAllByRole("button", { name: /^Add the Release/ });
  expect(buttons()).toHaveLength(1);
  await open("state", "1");
  expect([elsewhere(), buttons().length]).toEqual([[], 0]);
  await open("state", "2");
  expect(elsewhere()).toEqual([
    "“press F5” in rest (0) Doesn’t run yet: “release F5” is missing in state 2: what happens when the key is let go of there.",
  ]);
  expect(buttons()).toHaveLength(1);
});

test("a state where the releases of two keys are missing is named once", async () => {
  await show(
    made([
      [0, "press", "f5", 1, "start_recording"],
      [1, "press", "f6", 2],
    ]),
    lacking({ kind: "end-of-recording", keys: ["f5", "f6"], state: 2 }, ["w2"]),
  );
  await open("box", "press F6");
  expect(
    field().getAllByRole("button", { name: /^Add the Release/ }),
  ).toHaveLength(2);
  expect(said()).toBe("Doesn’t run yet: No key ends the recording in state 2.");
});

/** What `ids` lack, for each of `lacks`. */
const each =
  (...lacks: [lack: Lacks, ids: string[]][]): Says =>
  (now, view) => ({
    not_running: lacks.flatMap(
      ([lack, ids]) => lacking(lack, ids)(now, view).not_running!,
    ),
  });

test("a state drawn with a recording and without is named only where the sentence holds", async () => {
  await show(
    // Nothing leads on from state 2: 2 in the picture without the recording,
    // and 4 with it.
    made([
      [0, "press", "f7", 1],
      [1, "release", "f7", 2],
      [0, "press", "f5", 3],
      [3, "release", "f5", 2, "start_recording"],
    ]),
    each(
      [{ kind: "way-to-rest", state: 2 }, ["w1", "w2"]],
      [{ kind: "end-of-recording", state: 2, keys: [] }, ["w3", "w4"]],
    ),
  );
  const [noWay, noEnd] = [
    "Doesn’t run yet: No way leads from state 2 back to rest.",
    "Doesn’t run yet: No key ends the recording in state 4.",
  ];
  await open("box", "release F7");
  expect(said()).toBe(noWay);
  await open("box", "release F5");
  expect(said()).toBe(noEnd);
  // Each of the two says only what is missing in it.
  await open("state", "2");
  expect(elsewhere()).toEqual([
    `“press F7” in rest (0), “release F7” in state 1 ${noWay}`,
  ]);
  await open("state", "4");
  expect(elsewhere()).toEqual([
    `“press F5” in rest (0), “release F5” in state 3 ${noEnd}`,
  ]);
});

test("a state is not named where the release of the key down there ends the recording", async () => {
  await show(
    // State 1 with F8 down, and 3 in the picture without it.
    made([
      [0, "press", "f8", 1, "start_recording"],
      [1, "release", "f8", 0, END],
      [0, "press", "f5", 2],
      [2, "release", "f5", 1, "start_recording"],
    ]),
    lacking({ kind: "end-of-recording", state: 1, keys: [] }, ["w3", "w4"]),
  );
  const noEnd = "Doesn’t run yet: No key ends the recording in state 3.";
  await open("box", "release F5");
  expect(said()).toBe(noEnd);
  await open("state", "1");
  expect(elsewhere()).toEqual([]);
  await open("state", "3");
  expect(elsewhere()).toEqual([
    `“press F5” in rest (0), “release F5” in state 2 ${noEnd}`,
  ]);
});

test("a release that drops what its key recorded runs, with a hint that it does", async () => {
  const hint = {
    code: "release-drops",
    error: false,
    exit: "w2",
    keys: "f5",
    command: null,
  };
  await show(
    made([
      [0, "press", "f5", 1, "start_recording"],
      [1, "release", "f5", 0, "discard_recording"],
      [1, "press", "f6", 2, END],
      [2, "release", "f6", 0],
    ]),
    () => ({ hints: [hint] }),
  );
  for (const box of ["press F5", "release F5"]) {
    await open("box", box);
    expect(said()).toBe("Runs.");
    const words = screen.getByTestId("workflow-box").textContent ?? "";
    const hinted =
      "“release F5” discards the recording, even after a long hold.";
    expect([box, words.includes(hinted)]).toEqual([box, box === "release F5"]);
  }
  expect(rawTextIn()).toEqual([]);
});

test("a key left down at rest is said with the box that leads there", async () => {
  await show(
    made([
      [0, "press", "f5", 1, "start_recording"],
      [1, "press", "f6", 0, END],
    ]),
    lacking({ kind: "down-at-rest", keys: ["f6"], exit: "w2" }, ["w1", "w2"]),
  );
  await open("box", "press F5");
  expect(said()).toBe(
    "Doesn’t run yet: “press F6” in state 1 doesn’t run. At rest F6 would still be down. Have the transition lead to a new state; from there “release F6” leads to rest.",
  );
  await open("box", "press F6");
  expect(said()).toBe(
    "Doesn’t run yet: At rest F6 would still be down. Have the transition lead to a new state; from there “release F6” leads to rest.",
  );
});

test("an end into rest lacks the state in between, also with its key's release drawn at rest", async () => {
  await show(
    made([
      [0, "press", "f5", 1, "start_recording"],
      [1, "press", "f9", 0, END],
      [0, "release", "f9", 0],
    ]),
    lacking({ kind: "down-at-rest", keys: ["f9"], exit: "w2" }, ["w1", "w2"]),
  );
  await open("box", "press F9");
  expect(said()).toBe(
    "Doesn’t run yet: At rest F9 would still be down. Have the transition lead to a new state; from there “release F9” leads to rest.",
  );
  cleanup();
  await switchTestLanguage("de");
  await show(
    made([
      [0, "press", "f5", 1, "start_recording"],
      [1, "press", "f9", 0, END],
    ]),
    lacking({ kind: "down-at-rest", keys: ["f9"], exit: "w2" }, ["w1", "w2"]),
  );
  await open("box", "F9");
  expect(said()).toBe(
    "Läuft noch nicht: In der Ruhe wäre F9 noch gedrückt. Lass den Übergang zu einem neuen Zustand führen; von dort führt „F9 loslassen“ in die Ruhe.",
  );
});

test("a release drawn at rest beside a press that stays there says that its key isn't down", async () => {
  await show(
    made([
      [0, "press", "f9", 0, "send_key"],
      [0, "release", "f9", 0, "send_key"],
    ]),
    lacking({ kind: "never-happens" }, ["w2"]),
  );
  await open("box", "press F9");
  expect(said()).toBe("Runs.");
  await open("box", "release F9");
  expect(said()).toBe(
    "Doesn’t run yet: No key is down here, so F9 isn’t either.",
  );
  expect(rawTextIn()).toEqual([]);
});

// ---- after "Delete Transition" --------------------------------------------------------

test("after “Delete Transition” the state says which other box doesn't run, in that box's words", async () => {
  await show(made(TALK));
  await open("box", "release Space");
  await press(field().getByRole("button", { name: "Delete Transition" }));
  await settle();
  const [row, ...more] = elsewhere();
  expect(row).toBe(
    "“press Space” in rest (0) Doesn’t run yet: No key ends the recording in state 1.",
  );
  expect(more).toEqual([]);
  expect(rawTextIn()).toEqual([]);
  // One press leads to it, and there the same words stand.
  await press(
    field().getByRole("button", { name: "“press Space” in rest (0)" }),
  );
  await settle();
  expect(row).toEndWith(said());
  // Opened again, the state still says it.
  await open("state", "1");
  expect(elsewhere()).toEqual([row]);
});

/** A dictation begun and ended by a key each, and F7 between two states. */
const BRANCH: Way[] = [
  [0, "press", "f5", 1, "start_recording"],
  [1, "release", "f5", 1],
  [1, "press", "f6", 2, END],
  [2, "release", "f6", 0],
  [1, "press", "f7", 3],
  [3, "release", "f7", 1],
];

test("a box that stops elsewhere is named where the way it needs was deleted, until the state is opened anew", async () => {
  // Without F6 in state 1 one comes to state 2 from rest alone, where F5 is up.
  await show(
    made([
      [0, "press", "f5", 1],
      [1, "release", "f5", 0],
      [0, "press", "f6", 2],
      [1, "press", "f6", 2],
      [2, "release", "f5", 2],
      [2, "release", "f6", 1],
    ]),
  );
  await open("state", "1");
  expect(elsewhere()).toEqual([]);
  await open("box", "press F6", 1);
  await press(field().getByRole("button", { name: "Delete Transition" }));
  await settle();
  expect(elsewhere()).toEqual([
    "“release F5” in state 2 Doesn’t run yet: F6 is down here, not F5.",
  ]);
  expect(rawTextIn()).toEqual([]);
  await open("state", "2");
  await open("state", "1");
  expect(elsewhere()).toEqual([]);
});

test("a branch left loose by another target stays, and says that nobody comes there", async () => {
  await show(made(BRANCH));
  await open("box", "press F7");
  await press(field().getByRole("combobox", { name: "Leads to" }));
  await press(screen.getByRole("option", { name: /^rest/ }));
  await settle();
  await open("box", "release F7");
  expect(said()).toBe(
    "Doesn’t run yet: No transition that runs and that this one can follow leads to state 3.",
  );
  expect(rawTextIn()).toEqual([]);
});

test("a state doesn't name a box that lacked something elsewhere before", async () => {
  await show(made([...BRANCH, [0, "press", "f8", 4], [4, "press", "f9", 0]]));
  await open("box", "press F7");
  await press(field().getByRole("button", { name: "Delete Transition" }));
  await settle();
  expect(elsewhere()).toEqual([]);
  // Where it is missing, the state says so without a change made.
  await open("state", "4");
  expect(elsewhere()).toEqual([
    "“press F8” in rest (0) Doesn’t run yet: “release F8” is missing in state 4: what happens when the key is let go of there.",
  ]);
});

test("boxes that lack the same stand together before one sentence", async () => {
  await show(
    made([
      [0, "press", "f5", 1],
      [0, "press", "f6", 3],
      [3, "release", "f6", 2],
      [2, "press", "f5", 1],
      [1, "release", "f5", 0],
    ]),
  );
  await open("box", "release F5");
  await press(field().getByRole("button", { name: "Delete Transition" }));
  await settle();
  expect(elsewhere()).toEqual([
    "“press F5” in rest (0), “press F5” in state 2 Doesn’t run yet: “release F5” is missing in state 1: what happens when the key is let go of there.",
  ]);
});

test("a state doesn't name what is dead before it", async () => {
  await show(
    made([
      ...BRANCH.slice(0, 4),
      [3, "release", "f7", 4],
      [4, "press", "f8", 0],
    ]),
  );
  await open("state", "4");
  expect(elsewhere()).toEqual([]);
});

// ---- which keys are down -------------------------------------------------------

/** The form of the box `w2`, once its key is `keys`. */
const keyChanged = async (
  ways: Way[],
  keys: string,
  keysAt?: WorkflowEditing["keys_at"],
) => {
  const next = editedBy(made(ways), {
    op: "set_keys",
    exit: "w2",
    keys: [keys],
  }) as Pretended;
  await show(next, undefined, keysAt);
};

test("behind a box that doesn't run nothing is said of keys", async () => {
  await show(
    made([
      [0, "press", "f5", 1, "start_recording"],
      [1, "press", "f6", 2, "start_instruction"],
      [2, "release", "f6", 3],
      [3, "press", "f7", 0],
    ]),
    // As the program says it, which goes no further than the second and has no
    // key down behind it, though the diagram shows one.
    () => ({
      not_running: ["w3", "w4"].map((id, at) => ({
        id,
        state: at + 2,
        down: [],
        phase: "idle" as const,
        lacks: [{ kind: "nobody-comes" as const }],
      })),
    }),
  );
  await open("box", "release F6");
  expect(said()).toBe(
    "Doesn’t run yet: No transition that runs and that this one can follow leads to state 2.",
  );
  await open("box", "press F7");
  expect(said()).toBe(
    "Doesn’t run yet: No transition that runs and that this one can follow leads to state 3.",
  );
});

test("another key at a release: which one is down here instead", async () => {
  await keyChanged(
    [
      [0, "press", "ctrl+space", 1, "start_recording"],
      [1, "release", "ctrl+space", 0, END],
    ],
    "f9",
  );
  await open("box", "release F9");
  expect(said()).toBe("Doesn’t run yet: Ctrl+Space is down here, not F9.");
  expect(rawTextIn()).toEqual([]);
  cleanup();
  await switchTestLanguage("de");
  await keyChanged(
    [
      [0, "press", "ctrl+space", 1, "start_recording"],
      [1, "release", "ctrl+space", 0, END],
    ],
    "f9",
  );
  await open("box", "F9");
  expect(said()).toBe(
    "Läuft noch nicht: Hier ist Strg+Leertaste gedrückt, nicht F9.",
  );
});

test("another key at a hold time says the same", async () => {
  await keyChanged(
    [
      [0, "press", "f5", 1, "start_recording"],
      [1, "time", "f5", 2],
      [1, "release", "f5", 0, END],
      [2, "release", "f5", 0, END],
    ],
    "f9",
  );
  await open("box", "hold F9");
  expect(said()).toBe("Doesn’t run yet: F5 is down here, not F9.");
});

test("every key that is down is named, and apart what only some ways have down", async () => {
  // Two keys on every way.
  await keyChanged(
    [
      [0, "press", "f5", 1],
      [2, "release", "f6", 3],
      [1, "press", "f6", 2],
      [3, "release", "f5", 0],
    ],
    "f9",
  );
  await open("box", "release F9");
  expect(said()).toBe("Doesn’t run yet: F5 and F6 are down here, not F9.");
  cleanup();
  // One key or the other.
  await keyChanged(
    [
      [0, "press", "f5", 1],
      [1, "release", "f5", 0],
      [0, "press", "f6", 1],
    ],
    "f9",
  );
  await open("box", "release F9");
  expect(said()).toBe(
    "Doesn’t run yet: Depending on the way here, F5 or F6 is down, not F9.",
  );
  cleanup();
  // One key as two combinations.
  await keyChanged(
    [
      [0, "press", "ctrl+space", 1],
      [1, "release", "ctrl+space", 0],
      [0, "press", "alt+space", 1],
    ],
    "f9",
    // As the program has them, each down on one of the two ways.
    [
      {
        circle: 1,
        down: ["ctrl+space", "alt+space"].map((keys) => ({
          keys,
          main_key: "space",
          always: false,
          held: false,
          pressable: true,
        })),
      },
    ],
  );
  await open("box", "release F9");
  expect(said()).toBe(
    "Doesn’t run yet: Depending on the way here, Ctrl+Space or Alt+Space is down, not F9.",
  );
  cleanup();
  // One on every way, another on one of them.
  await keyChanged(
    [
      [0, "press", "f5", 1],
      [2, "release", "f5", 0],
      [1, "press", "f6", 2],
      [1, "command", "toggle", 2],
    ],
    "f9",
  );
  await open("box", "release F9");
  expect(said()).toBe(
    "Doesn’t run yet: F5 is down here, not F9. Depending on the way here, F6 is down too.",
  );
});

test("a key only a command from outside comes there without is down, and the sentence says so", async () => {
  const ways: Way[] = [
    [0, "press", "f5", 1, "start_recording"],
    [1, "release", "f5", 0, END],
    [1, "release", "f9", 0, END],
  ];
  const drawn = viewOf(made(ways));
  const down = { keys: "f5", main_key: "f5", held: false, pressable: true };
  const byWay = async (always: boolean) => {
    await show(
      made([...ways, [0, "command", "toggle", 1, "start_recording"]]),
      // The picture follows the keys alone.
      () => drawn,
      [
        { circle: 0, down: [] },
        { circle: 1, down: [{ ...down, always }] },
      ],
    );
    await open("box", "release F9");
  };
  await byWay(false);
  expect(said()).toBe(
    "Doesn’t run yet: F5 is down here, not F9; only after a command from outside is F5 up.",
  );
  cleanup();
  await byWay(true);
  expect(said()).toBe("Doesn’t run yet: F5 is down here, not F9.");
});

test("where the diagram draws a state once for each key, only the one down at that place is named", async () => {
  await show(
    made([
      [0, "press", "f5", 1],
      [0, "press", "f6", 1],
      [1, "release", "f5", 0],
      [1, "release", "f6", 0],
      [1, "release", "f9", 0],
    ]),
    (now, view) => ({
      diagram: {
        ...view.diagram,
        // Each with a number of its own, as the program gives them.
        states: view.diagram.states.map((one, number) => ({ ...one, number })),
        // The box at each place, as the program draws it.
        transitions: [
          ...view.diagram.transitions.filter(({ exit }) => exit !== "w5"),
          ...view.diagram.states.flatMap(({ circle }, from) =>
            circle === 1
              ? [
                  {
                    ...view.diagram.transitions.find(
                      ({ exit }) => exit === "w5",
                    )!,
                    from,
                  },
                ]
              : [],
          ),
        ],
      },
      not_running: view.diagram.states.flatMap(({ circle, held, phase }) =>
        circle === 1
          ? [
              {
                id: "w5",
                state: 1,
                down: held,
                phase,
                lacks: [{ kind: "never-happens" as const }],
              },
            ]
          : [],
      ),
    }),
  );
  const all = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-box]"),
  ].filter((one) => drawnTexts(one)[0]?.textContent === "release F9");
  expect(all).toHaveLength(2);
  const found: string[] = [];
  for (const one of all) {
    const at = screen
      .getByTestId("workflow-marks")
      .querySelector(`[data-box="${one.getAttribute("data-box")}"]`)!;
    const where = { button: 0, clientX: 10, clientY: 10 };
    await act(async () => {
      fireEvent.pointerDown(at, where);
      fireEvent.pointerUp(at, where);
    });
    await settle();
    found.push(said());
  }
  expect(found.sort()).toEqual([
    "Doesn’t run yet: F5 is down here, not F9.",
    "Doesn’t run yet: F6 is down here, not F9.",
  ]);
});

test("where no key is down, or it is over or down already, the sentence says that", async () => {
  await keyChanged(
    [
      [0, "press", "f5", 1],
      [2, "release", "f6", 0],
      [1, "release", "f5", 2],
    ],
    "f9",
  );
  await open("box", "release F9");
  expect(said()).toBe(
    "Doesn’t run yet: No key is down here, so F9 isn’t either.",
  );
  cleanup();
  // The hold time once more, and the key once more, where it is held.
  await show(
    made([
      [0, "press", "f5", 1],
      [1, "time", "f5", 2],
      [2, "release", "f5", 0],
      [1, "release", "f5", 0],
      [2, "time", "f5", 0],
      [2, "press", "f5", 0],
    ]),
    lacking({ kind: "never-happens" }, ["w5", "w6"]),
  );
  await open("state", "2");
  const rows = field().getAllByTestId("key-not-running");
  expect(rows.map((row) => row.textContent!.trim()).sort()).toEqual([
    "Doesn’t run yet: F5 is already down here.",
    "Doesn’t run yet: The hold time of F5 is already over here.",
  ]);
});
