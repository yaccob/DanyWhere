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
  LEADS,
} from "@/test/keyForm";
import type { EditableExit } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";
import { effectsOf, offersAt, stands, SWITCH } from "./boxActions";
import { several, type WorkflowEdit } from "./workflowEdits";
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
afterEach(async () => {
  cleanup();
  await switchTestLanguage("en");
});

const steps = (does: string) =>
  does
    .split(" ")
    .filter(Boolean)
    .map((action) => ({ do: action }));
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
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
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
    [...one.querySelectorAll("text")]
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
  // The whole tap, the half one clicked marked.
  expect(actionsPart().textContent).toContain("As the key is let go of");
  expect(actionsPart().textContent).toContain("No action.");
  await act1("start text recording");
  // The state it leads to is empty, so nothing is asked.
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  expect(edits().length).toBe(1);
  expect(screen.queryByTestId("action-not-changed") === null).toBe(true);
  const others = (of: Pretended) =>
    of.exits.filter(({ from, on }) => !(from === 4 && on === "release"));
  expect(others(stored).map(({ phase: _, ...exit }) => exit)).toEqual(
    others(HIS).map(({ phase: _, ...exit }) => exit),
  );
  // The box, the list, the action.
  expect(clicks).toBe(3);
  // The field stays at the box, and no other form opens by itself.
  expect(screen.queryByTestId("workflow-add") === null).toBe(true);
  expect(field().getByTestId("workflow-box")).toBeTruthy();
});

describe("an action that doesn't fit where the box leads", () => {
  const said = () => within(screen.getByTestId("action-not-changed"));

  test("changes nothing and says why; the button adds it with a new, empty state, in one step for Undo", async () => {
    await show(HIS);
    await openBox("release ⌥ Space");
    await act1("start text recording");
    expect(edits().length).toBe(0);
    expect(stored.exits).toEqual(HIS.exits);
    expect(
      said().getByText(
        "Not changed: The box leads to state 2 · Off, and no recording runs there. Choose another target first.",
      ),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
    await press(
      said().getByRole("button", {
        name: /^Add and Lead to a New State; This Goes with It: state 2/,
      }),
    );
    await settle();
    expect(edits().length).toBe(1);
    const [to, steps] = does(1, "release", "alt+space");
    expect(steps).toBe("start_recording");
    expect(HIS.exits.some((exit) => exit.from === to || exit.to === to)).toBe(
      false,
    );
    expect(stored.exits.some(({ from }) => from === to)).toBe(false);
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    await settle();
    expect(stored.exits).toEqual(HIS.exits);
  });

  test("Escape takes what is said away alone, and gives the keyboard back to the list", async () => {
    await show(HIS);
    await openBox("release ⌥ Space");
    await act1("start text recording");
    expect(screen.queryAllByTestId("action-not-changed").length).toBe(1);
    await act(async () => {
      fireEvent.keyDown(document.activeElement ?? window, { key: "Escape" });
    });
    await settle();
    expect(screen.queryAllByTestId("action-not-changed").length).toBe(0);
    expect(screen.queryAllByTestId("workflow-field").length).toBe(1);
    expect(document.activeElement === adding()).toBe(true);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await show(HIS);
    await openBox("⌥ Leertaste loslassen");
    await pick(
      inActions().getByRole("combobox", { name: "Aktion hinzufügen" }),
      "Textaufnahme starten",
    );
    expect(
      said().getByText(
        "Nicht geändert: Der Kasten führt zu Zustand 2 · Off, und dort läuft keine Aufnahme. Wähle zuerst ein anderes Ziel.",
      ),
    ).toBeTruthy();
    expect(
      said().getByRole("button", {
        name: /^Hinzufügen und zu einem neuen Zustand führen; dabei verschwindet: Zustand 2/,
      }),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });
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
  expect(can).toEqual(["start text recording", "start instruction recording"]);
  const none = "Nothing is being recorded here, so there is no text either.";
  expect(cannot).toEqual({
    "start text recording ahead":
      "That only works at rest, with a key you hold.",
    "show text recording": none,
    "finish text recording": none,
    "discard the recording": none,
    "let the key through":
      "That only works where a recording started ahead is discarded, and only on the Mac.",
    "post-process": none,
    "check names": none,
    insert: none,
    "to the clipboard": none,
    "append a text": none,
    "press a key": "Only works after the end of a recording.",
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
  ]);
  expect(cannot).toMatchObject({
    "start text recording": "A recording is already running here.",
    "start instruction recording":
      "Needs an instruction shortcut, and none applies here.",
    "show text recording": "The recording already shows here.",
    "press a key": "Needs “finish text recording” first.",
  });
});

test("a second action at the same box: beside an end the text goes on, beside a start nothing does yet", async () => {
  await show(RECORDS);
  await openBox("press F9");
  const { can, cannot } = await offered();
  expect(can).toEqual([]);
  expect(cannot.insert).toBe(
    "This box only starts the recording. What becomes of it is up to the boxes after it.",
  );
  await point(boxes("press F9")[1].querySelector("rect")!);
  const end = await offered();
  expect(end.can).toEqual([
    "check names",
    "post-process",
    "append a text",
    "press a key",
  ]);
  expect(end.cannot).toMatchObject({
    insert: "Already in this box.",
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
  expect((await offered()).can).toEqual(["let the key through"]);
  await openBox("hold F9");
  expect((await offered()).can).toEqual([
    "discard text recording",
    "show text recording",
    "show text recording, finish text recording, insert",
    "show text recording, finish text recording, post-process, insert",
  ]);
  await act1("show text recording");
  expect(does(1, "time", "f9")).toEqual([2, "reveal_recording"]);
});

// ---- where it leads ---------------------------------------------------------------

// ---- one rule ----------------------------------------------------------------------

test("a box there is can do all a new one could at its place, and nothing is left out without a word", () => {
  for (const workflow of [HIS, RECORDS]) {
    const editing = editingOf(workflow);
    for (const exit of editing.exits) {
      const adds = effectsOf(editing, [exit.from])
        .filter(({ id }) => id !== SWITCH)
        .map(({ id }) => id);
      const offers = offersAt(editing, [exit.from], []);
      const has = offers.flatMap(({ effect }) => (effect ? [effect.id] : []));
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
      ])
        expect([action, all.has(action)]).toEqual([action, true]);
    }
  }
});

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
  expect(can("stop_recording recognize history send_key", "text")).toBe(false);
  expect(can("discard_recording pass_key", "secret")).toBe(true);
  expect(can("pass_key", "secret")).toBe(false);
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

// ---- where a box leads once its key is up ------------------------------------------

/** What the field and the list say of where the open box leads. */
const lands = () => {
  const list = field().getByRole("combobox", { name: LEADS });
  return `${list.getAttribute("aria-label")}: ${list.textContent}`;
};
const listed = (event: string) =>
  [...screen.getByTestId("workflow-list").querySelectorAll("tbody tr")]
    .map((row) => [...row.querySelectorAll("td")].map((td) => td.textContent))
    .filter(([key]) => key === event)
    .map((cells) => cells[2]);

test("a box added as a tap names the state one lands in, in its field alone, in the list and the sentence above the diagram", async () => {
  await show(HIS);
  await openBox("press ⌥ Space");
  expect(lands()).toBe("Then it leads to: state 2 · Off");
  // The state in between is no word of its field, but for what goes with it.
  expect(fieldWithoutRemoval()).not.toContain("state 1");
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

test("so does one whose key does something as it goes up; a key let go of leads where it leads", async () => {
  await show(
    made([
      [0, "press", "f9", 1, "start_recording"],
      [1, "release", "f9", 0, INSERTS],
    ]),
  );
  await openBox("press F9");
  expect(lands()).toBe("Then it leads to: rest (0)");
  expect(listed("press F9")).toEqual([
    "back to rest (while the key is down: state 1)",
  ]);
  // From its other half it is the same.
  await openBox("release F9");
  expect(lands()).toBe("Then it leads to: rest (0)");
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

// ---- an action that goes, or applies at another moment ----------------------------

const START = "start text recording";
const remove = (step: string) =>
  field().getByRole("button", { name: `Remove “${step}”` });
const applies = () =>
  field().getByRole("combobox", { name: `When “${START}” applies` });
const titleOf = () =>
  screen.getByTestId("workflow-field").getAttribute("aria-label");

/** The user's case: in "Off" the space bar starts a recording as it goes down,
 * tapped again it ends it, back to "Off". */
const PLAN = made(
  [
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
    [2, "press", "space", 4, "start_recording"],
    [4, "release", "space", 5],
    [5, "press", "space", 6, INSERTS],
    [6, "release", "space", 2],
  ],
  [[2, "Off"]],
);

test("from the press to letting go and back: two clicks each way, nothing goes, and the box it stands at opens", async () => {
  await show(PLAN);
  await openBox("press Space");
  expect(applies().textContent).toBe("as the key is pressed");
  await pick(applies(), "as the key is let go of");
  expect(does(2, "press", "space")).toEqual([4, ""]);
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  // The box, the list, the moment.
  expect(clicks).toBe(3);
  expect(stored.exits.length).toBe(PLAN.exits.length);
  expect(titleOf()).toBe("“release Space” in state 4");
  expect(actionsPart().dataset.half).toBe("release");
  expect(applies().textContent).toBe("as the key is let go of");
  await pick(applies(), "as the key is pressed");
  expect(stored.exits).toEqual(PLAN.exits);
  expect(stored.names).toEqual(PLAN.names);
  expect(titleOf()).toBe("“press Space” in state 2 · Off");
  expect(actionsPart().dataset.half).toBe("press");
  expect(rawTextIn()).toEqual([]);
  // Each is one step of its own for Undo.
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  await settle();
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  expect(edits().length).toBe(3);
});

const waysOf = ({ exits }: Pretended) =>
  exits.map((exit) =>
    [
      exit.from,
      exit.on,
      exit.keys,
      exit.to,
      ...(exit.steps as { do: string }[]).map((step) => step.do),
    ].join(" "),
  );

test("what a box can't lose or can't do at another moment stands there grey, and says why", async () => {
  await show(
    made([
      [0, "press", "f9", 1, "start_recording"],
      [1, "time", "f9", 2],
      [1, "release", "f9", 3],
      [2, "release", "f9", 0, `${INSERTS} send_key`],
      [3, "press", "f8", 4, INSERTS],
      [4, "release", "f8", 0],
    ]),
  );
  await openBox("press F9");
  await press(applies());
  const greys = screen
    .getAllByRole("option")
    .filter((one) => one.getAttribute("aria-disabled") === "true")
    .map((one) => [labelOf(one), saysOf(one)]);
  expect(greys).toEqual([
    [
      "once the key was held",
      "“release F9” lies in between and wouldn't fit any more. Remove that first.",
    ],
    [
      "as the key is let go of",
      expect.stringMatching(
        /^That box does something already: “release F9: finish text recording, insert/,
      ),
    ],
  ]);
  await press(applies());

  await point(boxes("release F9")[0].querySelector("rect")!);
  if (!field().queryByRole("button", { name: "Remove “insert”" }))
    await point(boxes("release F9")[1].querySelector("rect")!);
  for (const [step, why] of [
    ["insert", "“press a key” needs it. Remove that first."],
  ]) {
    expect(remove(step).getAttribute("aria-disabled")).toBe("true");
    await press(remove(step));
    expect(field().getByText(why)).toBeTruthy();
  }
  expect(edits().length).toBe(0);
});

test("where the key leads out of two states into one, the choice changes its own box alone; at the release of both it names them first", async () => {
  const TWO = () =>
    made(
      [
        ...PLAN.exits.map(
          ({ from, on, keys, to, steps: does }): Way => [
            from,
            on,
            keys!,
            to,
            (does as { do: string }[]).map((step) => step.do).join(" "),
          ],
        ),
        [0, "press", "space", 4, "start_recording"],
      ],
      [[2, "Off"]],
    );
  await show(TWO());
  const choices = async () => {
    await press(applies());
    const all = screen
      .getAllByRole("option")
      .map((one) => [labelOf(one), saysOf(one)]);
    await press(applies());
    return all;
  };
  await openBox("press Space");
  const [here, other] = titleOf()!.includes("Off") ? [2, 0] : [0, 2];
  expect(await choices()).toEqual([
    ["as the key is pressed", null],
    ["as the key is let go of", null],
  ]);
  await pick(applies(), "as the key is let go of");
  const [own, now] = does(here, "press", "space");
  expect(now).toBe("");
  expect(own).not.toBe(4);
  expect(does(Number(own), "release", "space")).toEqual([5, "start_recording"]);
  expect(does(other, "press", "space")).toEqual([4, "start_recording"]);
  expect(does(4, "release", "space")).toEqual([5, ""]);
  // The release itself, clicked, is that of both.
  const both = TWO();
  await show({
    ...both,
    exits: both.exits.map((exit) =>
      exit.to === 4
        ? { ...exit, steps: [] }
        : exit.from === 4
          ? { ...exit, steps: [{ do: "start_recording" }] }
          : exit,
    ),
  });
  await openBox("release Space");
  const [[, back]] = await choices();
  expect(back).toMatch(/^Changes along with it: /);
  expect(back).toContain("“press Space” in rest (0)");
  expect(back).toContain("“press Space” in state 2 · Off");
  // One box each way needs no word.
  await show(PLAN);
  await openBox("press Space");
  expect((await choices()).map(([, says]) => says)).toEqual([null, null]);
});

test("a key nothing waits for goes up all the same: what it leads to when pressed again goes along", () => {
  // The first workflow's start key alone, on every system: pressed it begins,
  // pressed again it ends, and only then a box waits for it to go up.
  const box = (id: string, from: number, on: string, to: number) =>
    ({ ...HIS.exits[0], id, from, on, keys: "f9", to }) as EditableExit;
  const exits = [
    box("starts", 0, "press", 1),
    box("ends", 1, "press", 2),
    box("up", 2, "release", 0),
  ];
  const said = foreseenBy(
    { exits, names: [] },
    several([
      { op: "set_target", exit: "starts", to: { new: 1 } },
      {
        op: "add_exit",
        from: { new: 1 },
        on: "release",
        keys: "f9",
        to: { circle: 0 },
        steps: [],
        like: null,
      },
    ]),
  );
  // The state it ends in only waits for its own key, which goes up as part of
  // the box that ended.
  expect(said.status === "ok" && said.data.told).toEqual({
    kind: "removed_with",
    circles: [1, 2],
    exits: ["ends", "up"],
    by_command: { circles: [], exits: [] },
  });
});
