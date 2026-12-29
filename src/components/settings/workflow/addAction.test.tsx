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
  ADD_ACTION,
  actionsPart,
  doesNow,
  fieldWithoutRemoval,
  inActions,
  LEADS,
} from "@/test/keyForm";
import type { EditableExit } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";
import { effectsOf, offersAt, stands, SWITCH } from "./boxActions";
import { sentTwice } from "./sharedEnd";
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
const leads = () => within(screen.getByTestId("action-leads"));

// ---- the user's plan ------------------------------------------------------------

test("the user's plan: letting go of the space bar in “Off” starts a recording, the space bar then ends it, and nothing is taken away for it", async () => {
  await show(HIS);
  await openBox("release Space");
  // The whole tap, the half one clicked marked.
  expect(actionsPart().textContent).toContain("As the key is let go of");
  expect(actionsPart().textContent).toContain("No action.");
  await act1("start text recording");
  // The state it leads to fits, so it stays, and so does every other box.
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  expect(edits().length).toBe(1);
  expect(screen.queryAllByTestId("action-leads").length).toBe(0);
  const others = (of: Pretended) =>
    of.exits
      .filter(({ from, on }) => !(from === 4 && on === "release"))
      .map(({ from, on, keys, to, steps }) => ({ from, on, keys, to, steps }));
  expect(others(stored)).toEqual(others(HIS));
  // The box, the list, the action.
  expect(clicks).toBe(3);

  // The recording has no key yet that ends it, so the page asks for one, with
  // all of it proposed: the same key, the ordinary end, back to "Off", where
  // that key was pressed.
  await screen.findByTestId("workflow-add");
  const form = () => within(screen.getByTestId("workflow-add"));
  expect(form().getByText("Key: Space")).toBeTruthy();
  const chosen = (name: string | RegExp) =>
    form().getByRole("combobox", { name }).textContent;
  expect(chosen("Event")).toBe("tap");
  expect(doesNow()).toBe("finish text recording, insert");
  expect(chosen(LEADS)).toBe("state 2 · Off");
  expect(rawTextIn()).toEqual([]);
  // Nothing of it is there before "Add".
  expect(edits().length).toBe(1);
  await click(form().getByRole("button", { name: "Add" }));
  await settle();
  expect(does(5, "press", "space")).toEqual([6, INSERTS]);
  expect(does(6, "release", "space")).toEqual([2, ""]);
  // The box, the list, the action, "Add".
  expect(clicks).toBe(4);
  // Each of the two is a step of its own for Undo.
  await press(screen.getByRole("button", { name: "Undo" }));
  await settle();
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  expect(stored.exits.some(({ from }) => from === 5)).toBe(false);
});

test("left without a key that ends it, the recording stays as it was added", async () => {
  await show(HIS);
  await openBox("release Space");
  await act1("start text recording");
  await screen.findByTestId("workflow-add");
  await press(
    within(screen.getByTestId("workflow-add")).getByRole("button", {
      name: "Cancel",
    }),
  );
  await settle();
  expect(edits().length).toBe(1);
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
});

test("Undo takes the action back in one step", async () => {
  await show(HIS);
  await openBox("release Space");
  await act1("start text recording");
  await press(screen.getByRole("button", { name: "Undo" }));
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
      "That is only for a key DanyWhere holds back until it is clear whether you hold it, and only on the Mac.",
    "post-process": none,
    "check names": none,
    insert: none,
    "to the clipboard": none,
    "append a text": none,
    "press a key": "Only works after the end of a recording.",
    [PRESSED]: none,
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
    "send the pressed key after it",
  ]);
  expect(end.cannot).toMatchObject({
    insert: "Already in this box.",
    "to the clipboard": "Doesn't go with “insert”. Remove that first.",
    "start text recording":
      "The recording ends here. What comes after it you set up in the state this key leads to.",
  });
  await act1("press a key");
  expect(does(3, "press", "f9")).toEqual([5, `${INSERTS} send_key`]);
});

const PRESSED = "send the pressed key after it";
const pressedAt = (workflow: Pretended, from: number, keys: string) =>
  workflow.exits.find((exit) => exit.from === from && exit.keys === keys)
    ?.steps;

test("the key that ends the recording follows the text, once, and stays after it", async () => {
  await show(RECORDS);
  await openBox("press F8");
  expect((await offered()).cannot[PRESSED]).toBe(
    "Needs “finish text recording” first.",
  );
  await point(boxes("press F9")[1].querySelector("rect")!);
  await act1(PRESSED);
  expect(pressedAt(stored, 3, "f9")).toEqual([
    ...steps(INSERTS),
    { do: "send_key", key: "pressed" },
  ] as never);
  const { can, cannot } = await offered();
  expect(cannot[PRESSED]).toBe("Already in this box.");
  expect(can).toContain("press a key");
  // The picture and the list call it by what it is, and it can't be moved
  // before the text.
  expect(boxes("press F9")[1].textContent).toContain("the pressed key");
  expect(field().getByText(/the pressed key/)).toBeTruthy();
  expect(
    field().queryByRole("button", { name: "Move “the pressed key” up" }) ===
      null,
  ).toBe(true);
  expect(rawTextIn()).toEqual([]);
  // The text it follows can't go before it does.
  await press(remove("insert"));
  expect(
    field().getByText("“the pressed key” needs it. Remove that first."),
  ).toBeTruthy();
  await press(remove("the pressed key"));
  expect(pressedAt(stored, 3, "f9")).toEqual(steps(INSERTS) as never);
});

test("why the key that ended it can't follow, where it can't", () => {
  const editing = editingOf(RECORDS);
  const why = (keys: string, byCommand = false) =>
    offersAt(editing, [3], steps(INSERTS), { keys, byCommand }).find(
      ({ action }) => action === "pressed_key",
    )?.cannot?.because ?? null;
  for (const keys of [
    "m",
    "left",
    "ctrl+shift+return",
    "other",
    "f9",
    "fn+left",
    "fn+f5",
  ])
    expect([keys, why(keys)]).toEqual([keys, null]);
  for (const keys of ["ctrl+shift", "option_right", "mousex1", "fn+m"])
    expect([keys, why(keys)]).toEqual([keys, "keyCannotBeSent"]);
  expect(why("toggle", true)).toBe("commandHasNoKey");
});

const RETURN = formatKeyCombination("return", "macos");
const TWICE = (key: string) =>
  `If ${key} ends the recording, this key arrives twice, since two actions send it.`;
/** What the box in the picture says of a key that arrives twice. */
const twice = () =>
  field()
    .queryAllByTestId("sent-twice")
    .map((one) => one.textContent);
/** A recording two keys end, out of the state F8 leads to, with these steps. */
const endedBy = (ends: string[], ...sent: string[]) => {
  const ways: Way[] = [
    [0, "press", "f8", 1],
    [1, "release", "f8", 2],
    [2, "press", "f8", 3, "start_recording"],
    [3, "release", "f8", 4],
    ...ends.flatMap((keys, i): Way[] => [
      [4, "press", keys, 5 + i, INSERTS],
      [5 + i, "release", keys, 2],
    ]),
  ];
  const workflow = made(ways);
  const own = workflow.exits.find((exit) => exit.keys === ends[0])!;
  const next = editedBy(workflow, {
    op: "set_steps_of_end",
    exit: own.id,
    steps: [
      ...steps(INSERTS),
      ...sent.map((key) => ({ do: "send_key", key })),
    ] as never,
  });
  if (typeof next === "string") throw new Error(next);
  return next;
};

test("a key that two actions send says so at its box, and nothing is forbidden", async () => {
  await show(endedBy(["return", "f9"], "Enter"));
  await openBox(`press ${RETURN}`);
  expect(twice()).toEqual([]);
  await act1(PRESSED);
  expect(pressedAt(stored, 4, "return")).toEqual([
    ...steps(INSERTS),
    { do: "send_key", key: "Enter" },
    { do: "send_key", key: "pressed" },
  ] as never);
  expect(twice()).toEqual([TWICE(RETURN)]);
  expect(rawTextIn()).toEqual([]);
  await press(remove("the pressed key"));
  expect(twice()).toEqual([]);
});

test("which keys arrive twice: the one of the box or of another way to its end, by the press and not by how it is written", () => {
  const of = (workflow: Pretended, keys: string) => {
    const editing = editingOf(workflow);
    return sentTwice(
      editing.exits.filter((exit) => exit.keys === keys && exit.on === "press"),
      editing,
    );
  };
  const both = (ends: string[], ...sent: string[]) =>
    of(endedBy(ends, ...sent, "pressed"), ends[0]);
  expect(both(["return"], "Enter")).toEqual(["Enter"]);
  expect(both(["ctrl_right+return"], "Ctrl+Enter")).toEqual(["Ctrl+Enter"]);
  expect(both(["super+return"], "Win+Enter")).toEqual(["Win+Enter"]);
  expect(both(["return"], "Enter", "Enter")).toEqual(["Enter"]);
  expect(both(["return"], "Tab")).toEqual([]);
  expect(both(["shift+return"], "Enter")).toEqual([]);
  expect(of(endedBy(["return"], "Enter"), "return")).toEqual([]);
  // Any other key may be each of them, but not one with a box of its own.
  expect(both(["other"], "Enter", "Tab")).toEqual(["Enter", "Tab"]);
  expect(both(["other", "return"], "Enter", "Tab")).toEqual(["Tab"]);
  // The other way to the same end does the same steps.
  const shared = endedBy(["f9", "return"], "Enter", "pressed");
  expect(of(shared, "f9")).toEqual([]);
  const one = {
    ...shared,
    exits: shared.exits.map((exit) =>
      exit.end === null ? exit : { ...exit, end: "one" },
    ),
  };
  expect(of(one, "f9")).toEqual(["Enter"]);
  // A command from outside is no key.
  const outside = one.exits.map((exit) =>
    exit.keys === "return" && exit.on === "press"
      ? { ...exit, on: "command", keys: "toggle" }
      : exit,
  );
  expect(
    sentTwice(
      [outside.find(({ keys, on }) => keys === "f9" && on === "press")!],
      {
        ...editingOf(one),
        exits: outside,
      },
    ),
  ).toEqual([]);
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

describe("an action whose next state doesn't fit", () => {
  /** Let go of in "Off", the key leads back there, where nothing records. */
  const BACK = made(
    [
      [0, "press", "f9", 1],
      [1, "release", "f9", 2],
      [2, "press", "f9", 3],
      [3, "release", "f9", 0],
      [2, "press", "f8", 4],
      [4, "release", "f8", 2],
    ],
    [[2, "Off"]],
  );

  test("says why in a sentence, proposes a new state with its end, and changes nothing before", async () => {
    await show(BACK);
    await openBox("release F8");
    await act1("start text recording");
    expect(edits().length).toBe(0);
    expect(stored === BACK).toBe(true);
    expect(leads().getAllByRole("status")[0].textContent).toBe(
      "Nothing is recorded in state 2 · Off, where this key leads now.",
    );
    expect(leads().getByText("End with: tap F8")).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
    await until(
      () =>
        !(leads().getByRole("button", { name: "Add" }) as HTMLButtonElement)
          .disabled,
    );
    await click(leads().getByRole("button", { name: "Add" }));
    await settle();
    expect(edits().length).toBe(1);
    expect(does(4, "release", "f8")).toEqual([5, "start_recording"]);
    expect(does(5, "press", "f8")).toEqual([6, INSERTS]);
    expect(does(6, "release", "f8")).toEqual([2, ""]);
    // The other boxes are as they were.
    expect(does(2, "press", "f8")).toEqual([4, ""]);
    await press(screen.getByRole("button", { name: "Undo" }));
    expect(stored.exits).toEqual(BACK.exits);
  });

  /** Let go of, the key leads into a state with a way out of its own. */
  const ON = made(
    [
      ...BACK.exits
        .filter(({ from }) => from !== 4)
        .map(({ from, on, keys, to }): Way => [from, on, keys!, to]),
      [4, "release", "f8", 5],
      [5, "press", "f8", 6],
      [6, "release", "f8", 2],
    ],
    [[2, "Off"]],
  );
  const goes = () =>
    screen.queryByTestId("action-goes-along")?.textContent ?? null;
  const able = () =>
    until(
      () =>
        !(leads().getByRole("button", { name: "Add" }) as HTMLButtonElement)
          .disabled,
    );

  test("the new recording's end leads where the box led before, so that nothing goes", async () => {
    await show(ON);
    await openBox("release F8");
    await act1("start text recording");
    expect(
      leads().getByRole("combobox", { name: /^(Back to|After that on to)$/ })
        .textContent,
    ).toContain("state 5");
    expect(goes()).toBeNull();
    await able();
    await click(leads().getByRole("button", { name: "Add" }));
    await settle();
    expect(does(4, "release", "f8")).toEqual([7, "start_recording"]);
    expect(does(8, "release", "f8")).toEqual([5, ""]);
    // All that was there is still there.
    expect(does(5, "press", "f8")).toEqual([6, ""]);
    expect(does(6, "release", "f8")).toEqual([2, ""]);
  });

  test("where something goes, it is said before one adds it, by its name and with its boxes", async () => {
    await show(ON);
    await openBox("release F8");
    await act1("start text recording");
    await pick(
      leads().getByRole("combobox", { name: /^(Back to|After that on to)$/ }),
      "rest (0)",
    );
    expect(goes()).toMatch(
      /^This will go with it: state 5 \(tap F8\) and state 6 \(release F8\)\.$/,
    );
    expect(stored === ON).toBe(true);

    await show(RECORDS);
    await openBox("press F8");
    await act1("finish text recording, insert");
    // Its release goes on from there, to rest.
    expect(goes()).toBeNull();
  });

  test("what a box led to stays the proposal where nothing leads on to rest yet", async () => {
    const DEAD = made(
      [
        [0, "press", "alt+space", 1],
        [1, "release", "alt+space", 2],
        [2, "press", "space", 4],
        [4, "release", "space", 5],
        [5, "press", "f9", 6],
        [6, "release", "f9", 2],
      ],
      [[2, "Off"]],
    );
    await show(DEAD);
    await openBox("release Space");
    await act1("start text recording");
    expect(
      leads().getByRole("combobox", { name: /^(Back to|After that on to)$/ })
        .textContent,
    ).toContain("state 5");
    expect(goes()).toBeNull();
    await able();
    await click(leads().getByRole("button", { name: "Add" }));
    await settle();
    const now = stored.exits.map(({ id }) => id);
    expect(DEAD.exits.every(({ id }) => now.includes(id))).toBe(true);
    expect(does(5, "press", "f9")).toEqual([6, ""]);
  });

  test("a press gets its recording before what came once its key was up", async () => {
    await show(HIS);
    await openBox("press ⌥ Space");
    await act1("start text recording");
    expect(
      leads().getByRole("combobox", { name: /^(Back to|After that on to)$/ })
        .textContent,
    ).toContain("Off");
    // The state its key is down in stays, with its release.
    expect(goes()).toBeNull();
    await able();
    await click(leads().getByRole("button", { name: "Add" }));
    await settle();
    expect(does(2, "press", "space")).toEqual([4, ""]);
    expect(does(4, "release", "space")).toEqual([5, ""]);
  });

  test("a box of a state that stays is named too, where its key is never down there any more", async () => {
    await show(
      made(
        [
          ...BACK.exits
            .filter(({ from, keys }) => from !== 4 && keys !== "f8")
            .map(({ from, on, keys, to }): Way => [from, on, keys!, to]),
          [2, "press", "f7", 4],
          [2, "press", "f8", 4],
          [4, "release", "f7", 2],
          [4, "release", "f8", 2],
        ],
        [[2, "Off"]],
      ),
    );
    await openBox("press F8");
    await act1("start text recording");
    expect(goes()).toBe("This will go with it: “release F8” in state 4.");
  });

  test("Escape closes the question alone, and it gives the keyboard back to the list", async () => {
    await show(BACK);
    await openBox("release F8");
    for (const leave of [
      () => press(leads().getByRole("button", { name: "Cancel" })),
      () =>
        act(async () => {
          fireEvent.keyDown(document.activeElement ?? window, {
            key: "Escape",
          });
        }),
    ]) {
      await act1("start text recording");
      expect(screen.queryAllByTestId("action-leads").length).toBe(1);
      await leave();
      await settle();
      expect(screen.queryAllByTestId("action-leads").length).toBe(0);
      expect(screen.queryAllByTestId("workflow-field").length).toBe(1);
      expect(document.activeElement === adding()).toBe(true);
    }
  });

  test("a state that fits can be chosen, and Cancel leaves all as it is", async () => {
    await show(
      made(
        [
          ...BACK.exits.map(
            ({ from, on, keys, to }): Way => [from, on, keys!, to],
          ),
          [2, "press", "f7", 5, "start_recording"],
          [5, "release", "f7", 6],
          [6, "press", "f7", 7, INSERTS],
          [7, "release", "f7", 2],
        ],
        [[2, "Off"]],
      ),
    );
    const was = stored;
    await openBox("release F8");
    await act1("start text recording");
    await click(leads().getByRole("button", { name: "Cancel" }));
    expect(screen.queryAllByTestId("action-leads").length).toBe(0);
    expect(stored === was).toBe(true);
    await act1("start text recording");
    await pick(leads().getByRole("combobox", { name: LEADS }), "state 6");
    await until(
      () =>
        !(leads().getByRole("button", { name: "Add" }) as HTMLButtonElement)
          .disabled,
    );
    await click(leads().getByRole("button", { name: "Add" }));
    await settle();
    expect(does(4, "release", "f8")).toEqual([6, "start_recording"]);
  });

  test("an end that led on in the recording goes to rest where that is quiet, else to a new state", async () => {
    await show(RECORDS);
    await openBox("release F8");
    await act1("finish text recording, insert");
    expect(leads().getAllByRole("status")[0].textContent).toContain(
      "A recording runs in state 3 · Recording, where this key leads now.",
    );
    await until(
      () =>
        !(leads().getByRole("button", { name: "Add" }) as HTMLButtonElement)
          .disabled,
    );
    await click(leads().getByRole("button", { name: "Add" }));
    await settle();
    expect(does(4, "release", "f8")).toEqual([0, INSERTS]);
  });
});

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
        "pressed_key",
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
const said = () => screen.queryByTestId("action-goes-along")?.textContent;
const confirmed = async (name: string) => {
  const button = () =>
    leads().getByRole("button", { name }) as HTMLButtonElement;
  await until(() => !button().disabled);
  await click(button());
  await settle();
};
const applies = () =>
  field().getByRole("combobox", { name: `When “${START}” applies` });
const titleOf = () =>
  screen.getByTestId("workflow-field").getAttribute("aria-label");

test("added and taken away again, all is as it was in the beginning: let go of, pressed and held", async () => {
  const HELD = made(
    [
      [0, "press", "f9", 1],
      [1, "time", "f9", 2],
      [1, "release", "f9", 0],
      [2, "release", "f9", 3],
      [3, "press", "f8", 4],
      [4, "release", "f8", 0],
    ],
    [[3, "Off"]],
  );
  const cases: [Pretended, string][] = [
    [HIS, "release Space"],
    [HIS, "press ⌥ Space"],
    [HIS, "press Space"],
    [HELD, "hold F9"],
  ];
  for (const action of [START, "start instruction recording"])
    for (const [workflow, event] of cases) {
      await show(workflow);
      await openBox(event);
      await act1(action);
      if (screen.queryByTestId("action-leads") !== null) await confirmed("Add");
      expect(stored.exits).not.toEqual(workflow.exits);
      await openBox(event);
      await click(remove(action));
      await settle();
      if (screen.queryByTestId("action-leads") !== null)
        await confirmed("Remove Action");
      expect([event, stored.exits]).toEqual([event, workflow.exits]);
      expect(stored.names).toEqual(workflow.names);
    }
});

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
  await press(screen.getByRole("button", { name: "Undo" }));
  await settle();
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  expect(edits().length).toBe(3);
});

test("moved while nothing ends the recording yet, the form for its end opens as it does after the action was added, both ways", async () => {
  await show(HIS);
  await openBox("press Space");
  await act1(START);
  const asked = async () => {
    await screen.findByTestId("workflow-add");
    const form = within(screen.getByTestId("workflow-add"));
    expect(titleOf()).toBe("Add a key in state 5");
    expect(form.getByText("Key: Space")).toBeTruthy();
    expect(doesNow()).toBe("finish text recording, insert");
    return form;
  };
  await asked();
  await openBox("press Space");
  await pick(applies(), "as the key is let go of");
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  const form = await asked();
  // Left without one, the action stays where it was put.
  await press(form.getByRole("button", { name: "Cancel" }));
  await settle();
  expect(does(4, "release", "space")).toEqual([5, "start_recording"]);
  await openBox("release Space");
  await pick(applies(), "as the key is pressed");
  expect(does(2, "press", "space")).toEqual([4, "start_recording"]);
  await asked();
});

test("what only a command from outside leads to then is said first too", async () => {
  await show(
    made([
      [0, "press", "f9", 1, "start_recording"],
      [1, "release", "f9", 2],
      [0, "command", "toggle", 2, "start_recording"],
      [2, "press", "f9", 3, INSERTS],
      [3, "release", "f9", 0],
    ]),
  );
  await openBox("press F9");
  await click(remove(START));
  await settle();
  expect(said()).toBeUndefined();
  expect(screen.getByTestId("action-leaves-picture").textContent).toMatch(
    /^No longer in the diagram: state 2 \(tap F9\) and state 3 \(release F9\); only a command from outside still leads there\.$/,
  );
});

test("where the recording has its boxes, it is said first which of them go; the box then leads where its end led, and Undo takes one step", async () => {
  await show(PLAN);
  await openBox("press Space");
  await click(remove(START));
  await settle();
  expect(edits().length).toBe(0);
  expect(leads().getAllByRole("status")[0].textContent).toBe(
    "Without this action nothing is recorded after it.",
  );
  expect(leads().getByRole("combobox", { name: LEADS }).textContent).toContain(
    "Off",
  );
  expect(said()).toMatch(
    /^This will go with it: state 5 \(tap Space\) and state 6 \(release Space\)\.$/,
  );
  expect(rawTextIn()).toEqual([]);
  // Cancel leaves it, and gives the keyboard back.
  await click(leads().getByRole("button", { name: "Cancel" }));
  expect(screen.queryAllByTestId("action-leads").length).toBe(0);
  expect(document.activeElement === remove(START)).toBe(true);
  expect(stored === PLAN).toBe(true);

  await click(remove(START));
  await settle();
  await confirmed("Remove Action");
  expect(edits().length).toBe(1);
  expect(waysOf(stored)).toEqual([
    "0 press alt+space 1",
    "1 release alt+space 2",
    "2 press space 4",
    "4 release space 2",
  ]);
  expect(actionsPart().textContent).toContain("No action.");
  await press(screen.getByRole("button", { name: "Undo" }));
  await settle();
  expect(stored.exits).toEqual(PLAN.exits);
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

test("in a recording, an instruction's beginning goes with the text's end that stands there, and what then has no end is said", async () => {
  const CUT = "stop_recording recognize start_instruction";
  await show(
    made([
      [0, "press", "f9", 1, "start_recording"],
      [1, "press", "tab", 3, CUT],
      [1, "release", "f9", 2],
      [2, "press", "f9", 5, INSERTS],
      [3, "release", "tab", 4],
      [4, "release", "f9", 6],
      [
        6,
        "press",
        "f9",
        5,
        "stop_recording recognize post_process_with_instruction history insert",
      ],
      [5, "release", "f9", 0],
    ]),
  );
  const was = stored;
  await openBox("press ⇥");
  const away = remove("start instruction recording");
  // Nothing is refused for what comes of it (user, 2026-12-27).
  expect(away.getAttribute("aria-disabled")).toBe("false");
  await click(away);
  await settle();
  expect(said()).toContain("“finish text recording”");
  expect(edits().length).toBe(0);
  await confirmed("Remove Action");
  expect(does(1, "press", "tab")[1]).toBe("");
  await press(screen.getByRole("button", { name: "Undo" }));
  await settle();
  expect(stored.exits).toEqual(was.exits);
});

test("the question and its words in German", async () => {
  await switchTestLanguage("de");
  await show(PLAN);
  await openBox("Leertaste drücken");
  await click(
    field().getByRole("button", { name: "„Textaufnahme starten“ entfernen" }),
  );
  await settle();
  expect(said()).toBe(
    "Damit fällt weg: Zustand 5 (Leertaste antippen) und Zustand 6 (Leertaste loslassen).",
  );
  expect(
    leads().getByRole("button", { name: "Aktion entfernen" }),
  ).toBeTruthy();
  expect(rawTextIn()).toEqual([]);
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
