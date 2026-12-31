// DanyWhere: at every box of the page "Workflow" stands "+ Add an action", also
// at one that only leads on (user, 2026-12-28): the user's own plan, click by
// click through the real page, then what is offered where and why the rest
// isn't, and where a box leads whose state doesn't fit its new action. The
// program's side is `pretendCore.ts`.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import {
  addSentKey,
  ADD_ACTION,
  actionsPart,
  fieldWithoutRemoval,
  inActions,
  PRESSED_TOO,
  TYPED,
} from "@/test/keyForm";
import type { EditableExit } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts, saidText } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";
import {
  BESIDE,
  effectsOf,
  endingsOf,
  offersAt,
  stands,
  SWITCH,
} from "./boxActions";
import { several, type WorkflowEdit } from "./workflowEdits";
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

/** The steps `does` names, each with its key where it says one:
 * `pass_key:space`. */
const steps = (does: string) =>
  does
    .split(" ")
    .filter(Boolean)
    .map((step) => {
      const [action, key] = step.split(":");
      return key ? { do: action, key } : { do: action };
    });
type Way = [from: number, on: string, keys: string, to: number, does?: string];
const made = (ways: Way[], names: [number, string][] = []): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: [
      ...ways.map(
        ([from, on, keys, to, does = ""]): WorkflowEdit => ({
          op: "add_exit",
          from: { circle: from },
          on,
          keys,
          to: { circle: to },
          steps: steps(does),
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
const INSERTS = "stop_recording recognize history insert";

/** The user's workflow: ⌥ Space into "Off" and back, and there the space bar
 * down into a state and, let go of, into another one with no way out. */
const HIS = made(
  [
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
    [2, "press", "alt+space", 3],
    [3, "release", "alt+space", 0],
    [2, "press", "space", 4],
    [4, "release", "space", 5],
  ],
  [[2, "Off"]],
);

let stored = NOTHING_YET;
let clicks = 0;
let before = 0;
const show = async (workflow: Pretended) => {
  cleanup();
  setOsType("macos");
  stored = workflow;
  clicks = 0;
  before = callsOf("editWorkflow").length;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("editWorkflow", async (_scope, edit) => {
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
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const edits = () => callsOf("editWorkflow").slice(before);

const until = async (ready: () => boolean) => {
  for (let i = 0; i < 600 && !ready(); i++)
    await act(async () => {
      await new Promise((done) => setTimeout(done, 25));
    });
  expect(ready()).toBe(true);
};
const click = async (element: Element) => {
  clicks += 1;
  await press(element);
};
const picture = () => screen.getByTestId("workflow-picture");
const field = () => within(screen.getByTestId("workflow-field"));
const point = async (at: Element) => {
  clicks += 1;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const boxes = (event: string) =>
  [...picture().querySelectorAll("svg [data-box]")].filter((one) =>
    drawnTexts(one)
      .map((text) => text.textContent)
      .join(" ")
      .replace(/\s+/g, " ")
      .trim()
      .startsWith(event),
  );
/** The box that says `event`, clicked. */
const openBox = async (event: string) => {
  await until(() => boxes(event).length > 0);
  await point(boxes(event)[0].querySelector("rect")!);
  expect(field().getByTestId("workflow-box")).toBeTruthy();
};
const openState = (name: string) =>
  point(
    [...picture().querySelectorAll("svg [data-state]")]
      .find((one) => one.textContent?.includes(name))!
      .querySelector("circle")!,
  );
const ADD = ADD_ACTION;
const adding = () => inActions().getByRole("combobox", { name: ADD });
const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;
const saysOf = (option: Element) => {
  const by = option.getAttribute("aria-describedby");
  return by ? document.getElementById(by)!.textContent : null;
};
/** What the list offers, and what it shows grey, each with what stands below
 * it. */
const offered = async () => {
  await press(adding());
  const all = screen.getAllByRole("option");
  const grey = (one: Element) => one.getAttribute("aria-disabled") === "true";
  const can = all.filter((one) => !grey(one)).map(labelOf);
  const cannot = Object.fromEntries(
    all.filter(grey).map((one) => [labelOf(one), saysOf(one)]),
  );
  await press(adding());
  return { can, cannot };
};
const pick = async (box: Element, option: string) => {
  await click(box);
  await click(
    screen.getAllByRole("option").find((one) => labelOf(one) === option)!,
  );
  await settle();
};
const act1 = (option: string) => pick(adding(), option);
const titleOf = () =>
  screen.getByTestId("workflow-field").getAttribute("aria-label");
const does = (from: number, on: string, keys: string) => {
  const exit = stored.exits.find(
    (one) => one.from === from && one.on === on && one.keys === keys,
  )!;
  return [
    exit.to,
    (exit.steps as { do: string }[]).map((step) => step.do).join(" "),
  ];
};

// ---- the user's plan ------------------------------------------------------------

test("the user's plan: letting go of the space bar in “Off” starts a recording, and nothing else happens", async () => {
  await show(HIS);
  await openBox("release Space");
  expect(titleOf()).toBe("“release Space” in state 4");
  expect(actionsPart().textContent).toContain(
    "This key does nothing here yet; it only leads on.",
  );
  await act1("start text recording");
  // The state it leads to is empty, so nothing is asked.
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  expect(edits().length).toBe(1);
  expect(screen.queryByTestId("action-not-changed") === null).toBe(true);
  const others = (of: Pretended) =>
    of.exits.filter(({ from, on }) => !(from === 4 && on === "release"));
  expect(others(stored)).toEqual(others(HIS));
  // The box, the list, the action.
  expect(clicks).toBe(3);
  // The field stays at the box, and no other form opens by itself.
  expect(screen.queryByTestId("workflow-add") === null).toBe(true);
  expect(field().getByTestId("workflow-box")).toBeTruthy();
});

test("Undo takes the action back in one step", async () => {
  await show(HIS);
  await openBox("release Space");
  await act1("start text recording");
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  await settle();
  expect(stored.exits).toEqual(HIS.exits);
});

// ---- at every box ----------------------------------------------------------------

const RECORDS = made(
  [
    [0, "press", "f9", 1, "start_recording"],
    [1, "time", "f9", 2],
    [1, "release", "f9", 3],
    [2, "release", "f9", 3],
    [3, "press", "f8", 4],
    [4, "release", "f8", 3],
    [3, "press", "f9", 5, INSERTS],
    [5, "release", "f9", 0],
  ],
  [[3, "Recording"]],
);

test("it stands at every box, pressed, held or let go of, with a recording or none", async () => {
  await show(HIS);
  for (const event of ["press ⌥ Space", "release ⌥ Space", "press Space"]) {
    await openBox(event);
    expect(adding().textContent).toContain(`+ ${ADD}`);
  }
  await show(RECORDS);
  for (const event of [
    "press F9",
    "hold F9",
    "release F9",
    "press F8",
    "release F8",
  ]) {
    await openBox(event);
    expect(adding().textContent).toContain(`+ ${ADD}`);
  }
});

test("where nothing is recorded: what a new box there can do, and all else grey with why", async () => {
  await show(HIS);
  await openBox("release Space");
  const { can, cannot } = await offered();
  expect(can).toEqual([
    "start text recording",
    "start instruction recording",
    "press a key",
    PRESSED_TOO,
  ]);
  const none = "Nothing is being recorded here, so there is no text either.";
  expect(cannot).toEqual({
    "start text recording ahead":
      "That only works at rest, with a key you hold.",
    "show text recording": none,
    "finish text recording": none,
    "discard the recording": none,
    "let the key through":
      "That only works where a text recording started ahead is discarded, and only on the Mac.",
    "post-process": none,
    "check names": none,
    insert: none,
    "to the clipboard": none,
    "append a text": none,
    [TYPED]: none,
  });
});

test("in a recording that runs, a box that only led on can end it; the ordinary way first", async () => {
  await show(RECORDS);
  await openBox("press F8");
  const { can, cannot } = await offered();
  expect(can).toEqual([
    "finish text recording, insert",
    "finish text recording, post-process, insert",
    "finish text recording, to the clipboard",
    "finish text recording, only into History",
    "discard text recording",
    "press a key",
    PRESSED_TOO,
    TYPED,
  ]);
  expect(cannot).toMatchObject({
    "start text recording": "A recording is already running here.",
    "start instruction recording":
      "Needs an instruction shortcut, and none applies here.",
    "show text recording": "The recording already shows here.",
    "append a text": "Needs “finish text recording” first.",
  });
});

test("a second action at the same box: beside an end the text goes on, beside a start only a key goes out", async () => {
  await show(RECORDS);
  await openBox("press F9");
  const { can, cannot } = await offered();
  expect(can).toEqual(["press a key", PRESSED_TOO]);
  expect(cannot.insert).toBe(
    "The recording only starts here. What becomes of it is up to the transitions after it.",
  );
  await point(boxes("press F9")[1].querySelector("rect")!);
  const end = await offered();
  expect(end.can).toEqual([
    "check names",
    "post-process",
    "append a text",
    "press a key",
    PRESSED_TOO,
    TYPED,
  ]);
  expect(end.cannot).toMatchObject({
    insert: "Already here.",
    "to the clipboard": "Doesn't go with “insert”. Remove that first.",
    "start text recording":
      "The recording ends here. What comes after it you set up in the state this key leads to.",
  });
  // Until its key is chosen nothing of it is stored, and the line says so.
  await act1("press a key");
  expect(edits().length).toBe(0);
  expect(screen.getByTestId("action-lacks").textContent).toBe(
    "Not saved yet: the key is missing.",
  );
  await press(
    field().getAllByRole("button", { name: "Remove “press a key”" })[0],
  );
  expect(screen.queryByTestId("action-lacks") === null).toBe(true);
  await addSentKey();
  expect(edits().length).toBe(1);
  expect(does(3, "press", "f9")).toEqual([5, `${INSERTS} send_key`]);
});

test("a box that presses a key can start a recording as well", async () => {
  await show(HIS);
  await openBox("release Space");
  await addSentKey();
  const { can } = await offered();
  await act1(can.find((one) => one.endsWith("start text recording"))!);
  expect(does(4, "release", "space")).toEqual([5, "send_key start_recording"]);
});

test("at “hold” too, and in a recording started ahead", async () => {
  await show(
    made([
      [0, "press", "f9", 1],
      [1, "time", "f9", 2],
      [1, "release", "f9", 0],
      [2, "release", "f9", 3],
    ]),
  );
  await openBox("hold F9");
  await act1("start text recording");
  expect(does(1, "time", "f9")).toEqual([2, "start_recording"]);

  await show(
    made([
      [0, "press", "f9", 1, "start_secret"],
      [1, "release", "f9", 0, "discard_recording"],
      [1, "time", "f9", 2],
    ]),
  );
  await openBox("release F9");
  expect((await offered()).can).toEqual([
    "let the key through",
    "press a key",
    PRESSED_TOO,
  ]);
  await openBox("hold F9");
  expect((await offered()).can).toEqual([
    "discard text recording",
    "show text recording",
    `show text recording, finish text recording, insert, ${TYPED}`,
    `show text recording, finish text recording, post-process, insert, ${TYPED}`,
    "press a key",
    PRESSED_TOO,
  ]);
  await act1("show text recording");
  expect(does(1, "time", "f9")).toEqual([2, "reveal_recording"]);
});

// ---- where it leads ---------------------------------------------------------------

// ---- one rule ----------------------------------------------------------------------

/** The state `circle` as the picture draws it first. */
const hereIn = (workflow: Pretended, circle: number) => ({
  circles: [circle],
  phase: viewOf(workflow).diagram.states.find((one) => one.circle === circle)!
    .phase,
});

test("a box there is can do all a new one could at its place, and nothing is left out without a word", () => {
  for (const workflow of [HIS, RECORDS]) {
    const editing = editingOf(workflow);
    for (const exit of editing.exits) {
      const here = hereIn(workflow, exit.from);
      const adds = effectsOf(editing, here)
        .filter(({ id }) => id !== SWITCH)
        .map(({ id }) => id);
      const offers = offersAt(editing, here, []);
      // A key pressed goes beside whatever a box does.
      const has = offers.flatMap(({ action, effect }) =>
        effect && !BESIDE.includes(action) ? [effect.id] : [],
      );
      expect(has).toEqual(adds);
      const all = new Set([
        ...offers.map(({ action }) => action),
        ...offers.flatMap(({ effect }) =>
          (effect?.steps ?? []).map((step) =>
            step.do.replace("_with_instruction", ""),
          ),
        ),
      ]);
      for (const action of [
        "start_recording",
        "start_instruction",
        "start_secret",
        "reveal_recording",
        "stop_recording",
        "discard_recording",
        "pass_key",
        "post_process",
        "check_names",
        "insert",
        "clipboard",
        "type_text",
        "send_key",
        "append_typed",
      ])
        expect([action, all.has(action)]).toEqual([action, true]);
    }
  }
});

test("a key it presses takes a box nothing it could do without it", () => {
  for (const workflow of [HIS, RECORDS]) {
    const editing = editingOf(workflow);
    for (const { from } of editing.exits) {
      const can = (own: Parameters<typeof offersAt>[2]) =>
        new Set(
          offersAt(editing, hereIn(workflow, from), own)
            .filter(({ cannot }) => cannot === null)
            .map(({ action }) => action),
        );
      expect([from, can([{ do: "send_key", key: "tab" }])]).toEqual([
        from,
        can([]),
      ]);
    }
  }
});

// ---- what one types meanwhile, and the key itself ----------------------------------

/** Leaves and comes back to a recording without ending it: F8. */
const BY_THE_WAY = made([
  [0, "press", "f9", 1, "start_recording"],
  [1, "release", "f9", 2],
  [2, "press", "f8", 3],
  [3, "release", "f8", 2],
  [2, "press", "f9", 4, `${INSERTS} append_typed`],
  [4, "release", "f9", 0],
]);

test("everything pressed so far can be appended wherever a recording runs, once, and not at rest", () => {
  const editing = editingOf(BY_THE_WAY);
  const says = (phase: Parameters<typeof stands>[1], own = "") => {
    const here = { circles: [phase === "idle" ? 0 : 2], phase };
    const offer = offersAt(editing, here, steps(own)).find(
      ({ action }) => action === "append_typed",
    );
    return offer?.cannot?.because ?? offer?.effect?.steps.slice(-1)[0]?.do;
  };
  expect(says("text")).toBe("append_typed");
  expect(says("instruction")).toBe("append_typed");
  expect(says("text", INSERTS)).toBe("append_typed");
  expect(says("text", `${INSERTS} append_typed`)).toBe("standsAlready");
  expect(says("text", "discard_recording")).toBe("dropped");
  expect(says("idle")).toBe("noRecording");
  expect(says("idle", "start_recording")).toBe("startsHere");
});

test("a box that appends it can still end the recording, and gets its end back", () => {
  const ends = (own: string) =>
    offersAt(editingOf(BY_THE_WAY), { circles: [2], phase: "text" }, steps(own))
      .filter(({ action, cannot }) => !cannot && action === "stop_recording")
      .map(({ effect }) => effect!.steps.map((step) => step.do).join(" "));
  expect(ends("append_typed")[0]).toBe(`${INSERTS} append_typed`);
  expect(ends("insert append_typed")).toContain(`${INSERTS} append_typed`);
  expect(ends("insert")).toContain(INSERTS);
});

test("an end made here takes along what was typed as the last thing, as the others do, or where there is none", () => {
  const last = (workflow: Pretended) => (phase: Parameters<typeof stands>[1]) =>
    effectsOf(editingOf(workflow), { circles: [9], phase })
      .map((one) => one.steps.map((step) => step.do))
      .filter((all) => all.includes("stop_recording"))
      .map((all) => all.slice(-1)[0] === "append_typed");
  for (const phase of ["text", "instruction", "secret"] as const) {
    expect(new Set(last(HIS)(phase))).toEqual(new Set([true]));
    expect(last(RECORDS)(phase)).not.toContain(true);
  }
  expect(new Set(last(BY_THE_WAY)("text"))).toEqual(new Set([true]));
});

test("what is added to an end comes before what was typed, as long as that is the last thing there", () => {
  const then = (own: string) => (action: string) =>
    offersAt(
      editingOf(BY_THE_WAY),
      { circles: [2], phase: "text" },
      steps(own),
      { keys: "f9" },
    )
      .find((one) => one.action === action && !one.cannot)
      ?.effect?.steps.map((step) => step.do)
      .join(" ");
  const end = then(`${INSERTS} append_typed`);
  expect(end("send_key")).toBe(`${INSERTS} send_key append_typed`);
  expect(end("send_pressed_key")).toBe(`${INSERTS} send_key append_typed`);
  expect(end("type_text")).toBe(`${INSERTS} type_text append_typed`);
  const saves = "stop_recording recognize history";
  expect(then(`${saves} append_typed`)("insert")).toBe(
    `${INSERTS} append_typed`,
  );
  // Moved by hand it stays where it is, and a recording that goes on has the
  // key after what was typed before it.
  expect(then(`${INSERTS} append_typed send_key`)("type_text")).toBe(
    `${INSERTS} append_typed send_key type_text`,
  );
  expect(then("append_typed")("send_pressed_key")).toBe(
    "append_typed send_key",
  );
});

test("in a transition that goes on to the instruction a key comes after what was typed before it: the recording goes on", () => {
  const goesOn = "stop_recording recognize start_instruction append_typed";
  const offers = offersAt(
    editingOf(BY_THE_WAY),
    { circles: [2], phase: "text" },
    steps(goesOn),
    { keys: "f9" },
  );
  for (const action of ["send_key", "send_pressed_key"])
    expect([
      action,
      offers
        .find((one) => one.action === action)
        ?.effect?.steps.map((step) => step.do)
        .join(" "),
    ]).toEqual([action, `${goesOn} send_key`]);
});

test("a first end appends what was typed where the workflow only goes on to an instruction, as the program has it", () => {
  const goesOn = (does: string) =>
    made([
      [0, "press", "f9", 1, "start_recording"],
      [1, "release", "f9", 2],
      [
        2,
        "press",
        "f8",
        3,
        `stop_recording recognize start_instruction${does}`,
      ],
      [3, "release", "f8", 4],
    ]);
  for (const workflow of [goesOn(""), goesOn(" append_typed")])
    for (const phase of ["text", "instruction"] as const)
      for (const { steps: does } of endingsOf(editingOf(workflow), phase))
        if (!does.some((step) => step.do === "start_instruction"))
          expect(does[does.length - 1].do).toBe("append_typed");
});

test("the text goes in before every text and key that follows it, taken out and chosen again too", () => {
  const then = (own: string, action: string) =>
    offersAt(
      editingOf(BY_THE_WAY),
      { circles: [2], phase: "text" },
      steps(own),
      { keys: "f9" },
    )
      .find((one) => one.action === action && !one.cannot)
      ?.effect?.steps.map((step) => step.do)
      .join(" ");
  const saves = "stop_recording recognize history";
  for (const action of ["insert", "clipboard"])
    for (const after of [
      "send_key",
      "send_key append_typed",
      "append_typed send_key",
      "send_key send_key append_typed",
      "append_typed",
      "",
    ])
      expect(then(`${saves} ${after}`, action)).toBe(
        `${saves} ${action} ${after}`.trim(),
      );
  expect(then(`${saves} type_text append_typed`, "insert")).toBe(
    `${INSERTS} type_text append_typed`,
  );
  // A key pressed before the recording ends stays there.
  expect(then(`send_key ${saves} send_key`, "insert")).toBe(
    `send_key ${INSERTS} send_key`,
  );
  // Without the instruction it went on to, the text is saved first too.
  expect(then("stop_recording recognize send_key append_typed", "insert")).toBe(
    `${INSERTS} send_key append_typed`,
  );
});

test("both are chosen by name, stored at once and change places", async () => {
  await show(BY_THE_WAY);
  await openBox("press F8");
  await act1(PRESSED_TOO);
  await act1(TYPED);
  const at = () => stored.exits.find((one) => one.keys === "f8")!.steps;
  expect(at()).toEqual([
    { do: "send_key", key: "pressed" },
    { do: "append_typed" },
  ]);
  await click(field().getByRole("button", { name: `Move “${TYPED}” up` }));
  await settle();
  expect(at()).toEqual([
    { do: "append_typed" },
    { do: "send_key", key: "pressed" },
  ]);
  expect((await offered()).cannot[TYPED]).toBe("Already here.");
  expect(rawTextIn()).toEqual([]);
});

test("the pressed key is offered where its box has one, at rest too, and not at a command", () => {
  const editing = editingOf(BY_THE_WAY);
  const can = (keys: string | null, phase: Parameters<typeof stands>[1]) =>
    offersAt(editing, { circles: [phase === "idle" ? 0 : 2], phase }, [], {
      keys,
    }).some(({ action }) => action === "send_pressed_key");
  expect(can("f8", "text")).toBe(true);
  expect(can("f8", "idle")).toBe(true);
  expect(can(null, "text")).toBe(false);
});

test.each([
  ["available", null],
  ["needs_accessibility", "Only with Accessibility"],
  ["needs_keyboard_library", "Only with “Read the keyboard directly”."],
  ["not_yet_on_this_system", "Not available on this system yet."],
  ["needs_input_devices", "add yourself to the group “input”"],
  ["needs_focus_reading", "can't tell a password field"],
] as const)(
  "where what one types can't be held back, the action says so and why: %s",
  async (availability, why) => {
    mockCommand("getTypedKeysAvailability", async () => availability);
    await show(BY_THE_WAY);
    await openBox("press F9");
    await point(boxes("press F9")[1].querySelector("rect")!);
    const hint = screen.queryByTestId("typed-keys-hint")?.textContent ?? null;
    if (why === null) expect(hint).toBe(null);
    else {
      expect(hint).toContain("Has no effect on this computer");
      expect(hint).toContain(why);
    }
    expect(rawTextIn()).toEqual([]);
  },
);

test("what a box can do follows the rules file", () => {
  const can = (does: string, phase: Parameters<typeof stands>[1]) =>
    stands(steps(does), phase);
  expect(can("start_recording", "idle")).toBe(true);
  expect(can("start_recording", "text")).toBe(false);
  expect(can(INSERTS, "text")).toBe(true);
  expect(can(INSERTS, "secret")).toBe(false);
  expect(can(`reveal_recording ${INSERTS}`, "secret")).toBe(true);
  expect(can(`${INSERTS} clipboard`, "text")).toBe(false);
  expect(can(`${INSERTS} send_key`, "text")).toBe(true);
  expect(can("stop_recording recognize insert", "text")).toBe(false);
  expect(can("stop_recording recognize history send_key", "text")).toBe(true);
  expect(can("stop_recording recognize history type_text", "text")).toBe(false);
  expect(can("send_key", "idle")).toBe(true);
  expect(can("discard_recording pass_key", "secret")).toBe(true);
  expect(can("pass_key", "secret")).toBe(false);
});

test("a key is let through only out of a recording started ahead, whatever other transitions do", () => {
  const editing = editingOf(
    made([
      [0, "press", "f8", 1, "start_secret"],
      [1, "release", "f8", 0, "discard_recording pass_key"],
      [1, "press", "f9", 0, "discard_recording pass_key pass_key"],
      [0, "press", "f7", 2, "start_recording"],
      [2, "release", "f7", 0, INSERTS],
    ]),
  );
  const passing = (circle: number, phase: Parameters<typeof stands>[1]) =>
    offersAt(editing, { circles: [circle], phase }, []).flatMap(({ effect }) =>
      (effect?.steps ?? []).some((step) => step.do === "pass_key")
        ? [effect!.steps.map((step) => step.do).join(" ")]
        : [],
    );
  expect(passing(1, "secret")).toEqual([
    "discard_recording pass_key",
    "discard_recording pass_key pass_key",
  ]);
  expect(passing(2, "text")).toEqual([]);
  expect(passing(2, "instruction")).toEqual([]);
});

// ---- the key it lets through ----------------------------------------------------------------

/** Two keys that each start a recording ahead; let go of early, ↩ goes to the
 * app, and so do both where another one is pressed meanwhile. What the space
 * bar does then is still to be said. */
const AHEAD = made(
  [
    [0, "press", "return", 1, "start_secret"],
    [1, "release", "return", 0, "discard_recording pass_key:return"],
    [1, "press", "f8", 0, "discard_recording pass_key:return pass_key:f8"],
    [0, "press", "space", 2, "start_secret"],
  ],
  [
    [1, "Return Ahead"],
    [2, "Space Ahead"],
  ],
);
const ITS_KEY = "discard text recording, let the key through";
const BOTH_KEYS = "discard text recording, let both keys through";
const form = () => within(screen.getByTestId("workflow-add"));
const newAt = async (state: string) => {
  await openState(state);
  await press(field().getByRole("button", { name: "Add a Transition" }));
};
const captured = async (code: string) => {
  await press(form().getByRole("button", { name: /^(Choose|Change) Key/ }));
  await pressKeys(code);
};
/** Adds what the form says, `event` of its key back to rest. */
const addedOn = async (event: string) => {
  await pick(form().getByRole("combobox", { name: "Event" }), event);
  await pick(form().getByRole("combobox", { name: "Leads to" }), "rest (0)");
  await press(form().getByRole("button", { name: "Add" }));
  await settle();
};
/** The keys the transition on `keys` lets through as it is stored. */
const letThrough = (from: number, on: string, keys: string) =>
  (
    stored.exits.find(
      (one) => one.from === from && one.on === on && one.keys === keys,
    )!.steps as { do: string; key?: string }[]
  ).flatMap((step) => (step.do === "pass_key" ? [step.key] : []));

test("a new transition lets its own key through, not that of the one it does the same as", async () => {
  await show(AHEAD);
  await newAt("Space Ahead");
  await captured("Space");
  await act1(ITS_KEY);
  await addedOn("let go");
  expect(letThrough(2, "release", "space")).toEqual(["space"]);
  // The other one stays what it is.
  expect(letThrough(1, "release", "return")).toEqual(["return"]);
});

test("of two keys the one held down stays, and only its own is another one", async () => {
  await show(AHEAD);
  await newAt("Return Ahead");
  await captured("F9");
  await act1(BOTH_KEYS);
  await addedOn("press down");
  expect(letThrough(1, "press", "f9")).toEqual(["return", "f9"]);
  expect(letThrough(1, "press", "f8")).toEqual(["return", "f8"]);
});

test.each([
  [ITS_KEY, ["f9"]],
  [BOTH_KEYS, ["return", "f9"]],
])(
  "the key chosen after the actions, and another one after that, is the one let through: %s",
  async (does, keys) => {
    await show(AHEAD);
    await newAt("Return Ahead");
    await act1(does);
    await captured("F7");
    await captured("F9");
    await addedOn("press down");
    expect(letThrough(1, "press", "f9")).toEqual(keys);
  },
);

test("the action added by its name lets the key through that is chosen in the end", async () => {
  await show(AHEAD);
  await newAt("Return Ahead");
  await captured("F7");
  await act1("discard text recording");
  await act1("let the key through");
  await captured("F9");
  await addedOn("press down");
  expect(letThrough(1, "press", "f9")).toEqual(["f9"]);
});

test("a transition there is that did nothing yet lets its own key through too", async () => {
  await show(
    made(
      [
        [0, "press", "return", 1, "start_secret"],
        [1, "release", "return", 0, "discard_recording pass_key:return"],
        [0, "press", "f9", 2, "start_secret"],
        [2, "release", "f9", 0],
      ],
      [],
    ),
  );
  await openBox("release F9");
  await act1(ITS_KEY);
  expect(letThrough(2, "release", "f9")).toEqual(["f9"]);
});

test("two that only let another key through each are one offer", async () => {
  const workflow = made(
    [
      [0, "press", "return", 1, "start_secret"],
      [1, "release", "return", 0, "discard_recording pass_key:return"],
      [0, "press", "f8", 2, "start_secret"],
      [2, "release", "f8", 0, "discard_recording pass_key:f8"],
      [0, "press", "space", 3, "start_secret"],
    ],
    [[3, "Space Ahead"]],
  );
  await show(workflow);
  await newAt("Space Ahead");
  const lets = async () =>
    (await offered()).can.filter((one) => one === ITS_KEY).length;
  expect(await lets()).toBe(1);
  await captured("Space");
  expect(await lets()).toBe(1);
});

test("in German, with no raw text", async () => {
  await switchTestLanguage("de");
  await show(HIS);
  await openBox("Leertaste loslassen");
  await press(inActions().getByRole("combobox", { name: "Aktion hinzufügen" }));
  expect(rawTextIn()).toEqual([]);
  expect(
    screen
      .getAllByRole("option")
      .map(saysOf)
      .filter((says) => says?.includes("Hier wird nichts aufgenommen")).length >
      5,
  ).toBe(true);
});

// ---- where a box leads, and its key once it is up ------------------------------------------

/** What the field and the list say of where the open box leads. */
const lands = () => {
  const list = field().getByRole("combobox", { name: "Leads to" });
  return `${list.getAttribute("aria-label")}: ${list.textContent}`;
};
const listed = (event: string) =>
  [...screen.getByTestId("workflow-list").querySelectorAll("tbody tr")]
    .map((row) => [...row.querySelectorAll("td")].map((td) => saidText(td)))
    .filter(([key]) => key === event)
    .map((cells) => cells[2]);

test("the press of a tap names in its field where it leads itself; the list and the sentence above the diagram also where one lands", async () => {
  await show(HIS);
  await openBox("press ⌥ Space");
  expect(lands()).toBe("Leads to: state 1");
  // Where the release leads is no word of its field, but for what goes with it.
  expect(fieldWithoutRemoval()).not.toContain("state 2");
  expect(listed("press ⌥ Space")[0]).toBe(
    "state 2 · Off (while the key is down: state 1)",
  );
  expect(listed("press ⌥ Space")[1]).toBe(
    "back to rest (while the key is down: state 3)",
  );
  expect(screen.getByTestId("workflow-stand").textContent).toContain(
    "Leads to state 2 · Off (while the key is down: state 1).",
  );
  expect(rawTextIn()).toEqual([]);
});

test("so it is where the key does something as it goes up, whose box has its own target", async () => {
  await show(
    made([
      [0, "press", "f9", 1, "start_recording"],
      [1, "release", "f9", 0, INSERTS],
    ]),
  );
  await openBox("press F9");
  expect(lands()).toBe("Leads to: state 1");
  expect(listed("press F9")).toEqual([
    "back to rest (while the key is down: state 1)",
  ]);
  await openBox("release F9");
  expect(lands()).toBe("Leads to: rest (0)");
  expect(listed("release F9")).toEqual(["back to rest"]);
});

test("where the hold time leads out of the state too, the box leads to that state, and the key held to what its release does", async () => {
  // Tapped it does nothing; held it leads on.
  await show(
    made([
      [0, "press", "f9", 1],
      [1, "release", "f9", 0],
      [1, "time", "f9", 2],
      [2, "release", "f9", 3],
      [3, "press", "f8", 4],
      [4, "release", "f8", 0],
    ]),
  );
  await openBox("press F9");
  expect(lands()).toBe("Leads to: state 1");
  expect(listed("press F9")).toEqual(["state 1"]);
  await openBox("hold F9");
  expect(lands()).toBe("Leads to: state 2");
  expect(listed("hold F9")).toEqual([
    "state 3 (while the key is down: state 2)",
  ]);
});

const TEXT = "start text recording";
const waysOf = ({ exits }: Pretended) =>
  exits
    .map((exit) =>
      [
        exit.from,
        exit.on,
        exit.keys,
        exit.to,
        ...(exit.steps as { do: string }[]).map((step) => step.do),
      ].join(" "),
    )
    .sort();
const remove = (action: string) =>
  field().getByRole("button", { name: `Remove “${action}”` });
/** What is said where a change of the actions wasn't made, with its button. */
const notChanged = () => within(screen.getByTestId("action-not-changed"));
const undo = async () => {
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  await settle();
};

describe.each([
  [TEXT, "start_recording", INSERTS],
  [
    "start instruction recording",
    "start_instruction",
    "stop_recording recognize post_process_with_instruction history insert",
  ],
])("× at “%s”", (action, starts, ends) => {
  /** In "Off" the space bar starts a recording as it goes down; tapped again
   * it ends it, back to "Off". */
  const plan = () =>
    made(
      [
        [0, "press", "alt+space", 1],
        [1, "release", "alt+space", 2],
        [2, "press", "alt+space", 3],
        [3, "release", "alt+space", 0],
        [2, "press", "space", 4, starts],
        [4, "release", "space", 5],
        [5, "press", "space", 6, ends],
        [6, "release", "space", 2],
      ],
      [[2, "Off"]],
    );

  test("where nothing follows the recording, it alone goes at once: let go of, pressed and held", async () => {
    const HELD = made([
      [0, "press", "f9", 1],
      [1, "release", "f9", 0],
      [1, "time", "f9", 2],
    ]);
    for (const [workflow, event, box] of [
      [HIS, "release Space", "4 release space 5"],
      [HELD, "hold F9", "1 time f9 2"],
    ] as const) {
      await show(workflow);
      await openBox(event);
      await act1(action);
      expect(waysOf(stored)).toContain(`${box} ${starts}`);
      await click(remove(action));
      await settle();
      expect(screen.queryByTestId("action-not-changed") === null).toBe(true);
      expect(edits().length).toBe(2);
      expect(waysOf(stored)).toEqual(waysOf(workflow));
      expect(stored.names).toEqual(workflow.names);
    }
  });
});
