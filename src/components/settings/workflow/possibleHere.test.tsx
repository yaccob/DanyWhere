// DanyWhere: the form of a new box on the page "Workflow" offers what can
// happen to a key in the state it is opened at, and adds what is chosen in it
// and nothing else (user, 2026-12-29); a tap is stored as a press, a state in
// which the key is down, and its release. First the user's own example
// (2026-12-27), click by click through the real page, from a workflow with
// nothing in it. The program's side is `pretendCore.ts`.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import {
  allDoes,
  chooseDoes,
  doesNow,
  LEADS,
  ONLY_LEADS,
} from "@/test/keyForm";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";
import { effectsOfCommand } from "./boxActions";
import { eventsForNew, keysDownAt } from "./possibleHere";
import { filled, impossible, NOTHING_CHOSEN } from "./stateExit";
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

// ---- a workflow made of keys --------------------------------------------------

const INSERTS = ["stop_recording", "recognize", "history", "insert"];
const REWORKS = [
  "stop_recording",
  "recognize",
  "post_process",
  "history",
  "insert",
];
const steps = (...actions: string[]) =>
  actions.map((action) => ({ do: action }));
type Way = [
  from: number,
  on: string,
  keys: string,
  to: number,
  does?: readonly string[],
];
/** The workflow of these ways, as the program would have made it. */
const made = (ways: Way[], names: [number, string][] = []): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: [
      ...ways.map(
        ([from, on, keys, to, does = []]): WorkflowEdit => ({
          op: "add_exit",
          from: { circle: from },
          on,
          keys,
          to: { circle: to },
          steps: steps(...does),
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

/** ⌥ Space held down, with nothing to follow yet. */
const PRESSED: Way[] = [[0, "press", "alt+space", 1]];
/** ⌥ Space tapped, into the state "Dictate" and out of it again. */
const TAPPED: Way[] = [
  ...PRESSED,
  [1, "release", "alt+space", 2],
  [2, "press", "alt+space", 3],
  [3, "release", "alt+space", 0],
];
const DICTATE: [number, string][] = [[2, "Dictate"]];

// ---- the page -----------------------------------------------------------------

let stored = NOTHING_YET;
let clicks = 0;
let before = 0;
const show = async (workflow: Pretended, seen = viewOf) => {
  cleanup();
  setOsType("linux");
  stored = workflow;
  clicks = 0;
  before = callsOf("editWorkflow").length;
  mockCommand("getWorkflowView", async () => ok(seen(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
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
const stateNamed = (name: string) =>
  [...picture().querySelectorAll("svg [data-state]")].find((one) =>
    [...one.querySelectorAll("text")].some((text) =>
      text.textContent?.includes(name),
    ),
  );
/** A click on the circle, which opens its field. */
const openAt = async (name: string | number) => {
  const state =
    typeof name === "number"
      ? picture().querySelector(`svg [data-state="${name}"]`)!
      : stateNamed(name)!;
  clicks += 1;
  await act(async () => {
    const at = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(state.querySelector("circle")!, at);
    fireEvent.pointerUp(state.querySelector("circle")!, at);
  });
  await settle();
};
const form = () => within(screen.getByTestId("workflow-add"));
const field = () => within(screen.getByTestId("workflow-field"));
const title = () =>
  screen.getByTestId("workflow-field").getAttribute("aria-label");
/** The form of a new box at the circle: the circle, then its button. */
const openNew = async (name: string | number) => {
  await openAt(name);
  await click(field().getByRole("button", { name: "Add a Box" }));
};
const list = (name: string | RegExp) => form().getByRole("combobox", { name });
const optionsOf = async (name: string | RegExp) => {
  if (name === DOES) return allDoes();
  await press(list(name));
  const options = screen
    .getAllByRole("option")
    .filter((one) => one.getAttribute("aria-disabled") !== "true")
    .map((one) => document.getElementById(`${one.id}-label`)!.textContent);
  await press(list(name));
  return options;
};
const choose = async (name: string | RegExp, option: string) => {
  if (name === DOES) return chooseDoes(option, click);
  await click(list(name));
  await click(
    screen
      .getAllByRole("option")
      .find(
        (one) =>
          document.getElementById(`${one.id}-label`)!.textContent === option,
      )!,
  );
};
const EVENT = "Event";
const TARGET = LEADS;
/** What the key does: its actions together (`keyForm.ts`). */
const DOES = "Does";
/** What a list says in which nothing is chosen. */
const NONE = "Choose…";
const NEW_STATE = "a new state";
const chosen = (name: string | RegExp) =>
  name === DOES ? doesNow() : list(name).textContent;
const key = async (...codes: string[]) => {
  await click(
    form().queryByRole("button", { name: "Choose Key" }) ??
      form().getByRole("button", { name: /^Change Key: / }),
  );
  await pressKeys(...codes);
};
const addButton = () =>
  form().getByRole("button", { name: "Add" }) as HTMLButtonElement;
const add = async () => {
  const was = stored;
  await click(addButton());
  expect(stored === was).toBe(false);
  await settle();
};
const says = () =>
  form()
    .queryAllByTestId("workflow-impossible")
    .map((one) => one.querySelector("p")!.textContent);

/** The ways stored, each state by its number. */
const ways = () =>
  stored.exits.map(({ from, on, keys, to, steps }) => [
    from,
    on,
    keys,
    to,
    (steps as { do: string }[]).map((step) => step.do).join(" "),
  ]);
const STARTS = "start_recording";
const ENDS = INSERTS.join(" ");

// ---- the example ----------------------------------------------------------------

test("the user's example: ⌥ Space tapped, and only then the space bar dictates, from nothing to the stored workflow, box by box", async () => {
  await show(NOTHING_YET);
  /** A tap in `at`, with what it does, and where it leads; the clicks for it. */
  const tapped = async (
    at: string | number,
    codes: string[],
    does: string,
    to: string,
  ): Promise<number> => {
    const already = clicks;
    await openNew(at);
    await key(...codes);
    await choose(EVENT, "tap");
    await choose(DOES, does);
    await choose(TARGET, to);
    if (at === 0)
      await act(async () => {
        fireEvent.change(form().getByLabelText("Name (optional)"), {
          target: { value: "Dictate" },
        });
      });
    expect(rawTextIn()).toEqual([]);
    await add();
    return clicks - already;
  };
  const enter = await tapped(0, ["AltLeft", "Space"], ONLY_LEADS, NEW_STATE);
  await until(() => stateNamed("Dictate") !== undefined);
  const [pressed, dictate] = stored.exits.map(({ to }) => to);
  expect(ways()).toEqual([
    [0, "press", "alt+space", pressed, ""],
    [pressed, "release", "alt+space", dictate, ""],
  ]);
  expect(stored.names).toEqual([{ circle: dictate, name: "Dictate" }]);
  await tapped("Dictate", ["AltLeft", "Space"], ONLY_LEADS, "rest (0)");
  const start = await tapped(
    "Dictate",
    ["Space"],
    "start text recording",
    NEW_STATE,
  );
  const [up, starts, recording] = [2, 4, 5].map((at) => stored.exits[at].to);
  // No end of it is there but the one the person adds.
  expect(ways().length).toBe(6);
  await tapped(
    recording,
    ["Space"],
    "finish text recording, insert",
    `state ${dictate} · Dictate`,
  );
  const ends = stored.exits[6].to;
  expect(ways()).toEqual([
    [0, "press", "alt+space", pressed, ""],
    [pressed, "release", "alt+space", dictate, ""],
    [dictate, "press", "alt+space", up, ""],
    [up, "release", "alt+space", 0, ""],
    [dictate, "press", "space", starts, STARTS],
    [starts, "release", "space", recording, ""],
    [recording, "press", "space", ends, ENDS],
    [ends, "release", "space", dictate, ""],
  ]);
  // The circle, its button, the key, "Add", and two for each list one chooses
  // from: the event, where it leads, and what it does.
  expect([enter, start]).toEqual([8, 10]);
});

test("the same with the keyboard alone in the form", async () => {
  await show(made(TAPPED, DICTATE));
  await openNew("Dictate");
  const event = list(EVENT);
  event.focus();
  for (const pressed of ["ArrowDown", "ArrowDown", "Enter"])
    await act(async () => {
      fireEvent.keyDown(event, { key: pressed });
    });
  expect(chosen(EVENT)).toBe("press down");
  // Everything in it is reached by Tab and has a name.
  const controls = [
    ...screen
      .getByTestId("workflow-add")
      .querySelectorAll<HTMLElement>("button, input"),
  ];
  expect(controls.length > 5).toBe(true);
  for (const control of controls) {
    expect(control.tabIndex).toBe(0);
    const name =
      control.getAttribute("aria-label") ??
      (control as HTMLInputElement).labels?.[0]?.textContent ??
      control.textContent;
    expect((name ?? "").length > 0).toBe(true);
  }
});

// ---- only what can happen --------------------------------------------------------

describe("what can happen to a key", () => {
  test("where none is down it is tapped or pressed, and why it isn't held or let go of is said; where one is, it is held or let go of too, and named", async () => {
    await show(made([...TAPPED, [2, "press", "f9", 4]], DICTATE));
    await openNew("Dictate");
    expect(await optionsOf(EVENT)).toEqual(["tap", "press down"]);
    expect(chosen(EVENT)).toBe(NONE);
    await openNew(0);
    expect(await optionsOf(EVENT)).toEqual(["tap", "press down"]);
    // To hold a key is its hold time alone, which one that is up has none of.
    await press(list(EVENT));
    expect(
      screen
        .getAllByRole("option", { hidden: true })
        .filter((one) => one.getAttribute("aria-disabled") === "true")
        .map((one) => one.textContent),
    ).toEqual([
      "holdThe key isn't pressed here yet. To record while you hold it, choose “tap”, start the recording under “As the key is pressed” and finish it under “As the key is let go of”.",
      "let goThe key isn't pressed here. It has to be pressed first.",
    ]);
    await press(list(EVENT));
    await show(made([[0, "press", "f9", 1]], [[1, "Down"]]));
    await openNew("Down");
    // Any other key can be tapped and pressed there too.
    expect(await optionsOf(EVENT)).toEqual([
      "tap",
      "press down",
      "hold",
      "let go",
    ]);
    expect(chosen(EVENT)).toBe(NONE);
    await choose(EVENT, "let go");
    expect(chosen("Key")).toBe(NONE);
    expect(await optionsOf("Key")).toEqual(["F9"]);
    await choose("Key", "F9");
    // The key it is about is down, and so isn't pressed.
    expect(await optionsOf(EVENT)).toEqual(["hold", "let go"]);
    expect(form().getByText("Key: F9")).toBeTruthy();
    expect(
      form()
        .queryAllByRole("button", { name: /^(Choose|Change) .*Key/ })
        .map((one) => one.getAttribute("aria-label")),
    ).toEqual(["Change Key: F9"]);
  });

  test("the release it still needs is a button at the state, which fills in the key and “let go” and nothing else", async () => {
    await show(made([[0, "press", "f9", 1]], [[1, "Down"]]));
    await openAt("Down");
    expect(screen.queryByTestId("workflow-add") === null).toBe(true);
    await click(field().getByRole("button", { name: "Add the Release" }));
    expect(form().getByText("Key: F9")).toBeTruthy();
    expect([chosen(EVENT), chosen(DOES), chosen(TARGET)]).toEqual([
      "let go",
      ONLY_LEADS,
      NONE,
    ]);
    expect(addButton().disabled).toBe(true);
    expect(edits()).toEqual([]);
  });

  test("led with a key down to a state that doesn't let go of it, it is the program that says no, before one adds it", async () => {
    const asked: string[] = [];
    for (const answer of ["rest-with-key-down:f9", "breaks:no-way-to-rest"]) {
      await show(made(TAPPED, DICTATE));
      mockCommand("checkWorkflowEdit", async (_scope, edit) => {
        const text = JSON.stringify(edit);
        asked.push(text);
        return text.includes('"circle":2') && !text.includes('"release"')
          ? answer
          : null;
      });
      await openNew(0);
      await key("F9");
      // Tapped it is up again there.
      await choose(EVENT, "tap");
      await choose(TARGET, "state 2 · Dictate");
      await settle();
      expect(says()).toEqual([]);
      expect(addButton().disabled).toBe(false);
      // Held down it isn't: the state chosen stays, and why it can't be is said.
      await choose(EVENT, "press down");
      expect(chosen(TARGET)).toBe("state 2 · Dictate");
      await settle();
      expect(says()).toEqual([
        "Rest begins only once F9 is let go of too. Lead to a new state first and add the letting go there.",
      ]);
      expect(addButton().disabled).toBe(true);
      await click(form().getByRole("button", { name: "Lead to a New State" }));
      expect(says()).toEqual([]);
      expect(addButton().disabled).toBe(false);
      // Each form that was complete, and none that wasn't.
      expect(
        asked.map((text) => [
          text.includes('"release"'),
          text.includes('"circle":2'),
        ]),
      ).toEqual([
        [true, true],
        [false, true],
        [false, false],
      ]);
      asked.length = 0;
    }
  });

  test("whatever else the program would turn down stands in the form with its reason, and can't be added", async () => {
    await show(made(TAPPED, DICTATE));
    mockCommand("checkWorkflowEdit", async (_scope, edit) =>
      JSON.stringify(edit).includes("start_instruction")
        ? "post-process-never"
        : null,
    );
    await openNew(0);
    await key("F9");
    await choose(EVENT, "tap");
    await choose(TARGET, NEW_STATE);
    await choose(DOES, "start instruction recording");
    await settle();
    expect(form().getByTestId("workflow-refused").textContent).toContain(
      "Post-processing is off in the defaults.",
    );
    expect(addButton().disabled).toBe(true);
    await choose(DOES, "start text recording");
    await settle();
    expect(form().queryByTestId("workflow-refused") === null).toBe(true);
    expect(addButton().disabled).toBe(false);
  });

  test("a modifier that is down can't be pressed on its other side either, which is one key", async () => {
    await show(made([[0, "press", "alt_right", 1]], [[1, "Down"]]));
    const editing = editingOf(stored);
    const form = { ...NOTHING_CHOSEN, keys: "alt_left" };
    // The form still says what was chosen, and the list why it can't be.
    expect(filled(editing, [1], form)).toMatchObject({
      on: "",
      keys: "alt_left",
    });
    expect(
      eventsForNew(keysDownAt(editing, [1]), form.keys).map(
        ({ on, cannot }) => [on, cannot],
      ),
    ).toEqual([
      ["tap", "alreadyDown"],
      ["press", "alreadyDown"],
      ["time", null],
      ["release", null],
    ]);
  });

  test("of several keys that are down exactly those are offered", async () => {
    await show(
      made(
        [
          [0, "press", "f9", 1],
          [1, "press", "f8", 2],
        ],
        [[2, "Both"]],
      ),
    );
    await openNew("Both");
    await choose(EVENT, "let go");
    expect(await optionsOf("Key")).toEqual(["F9", "F8"]);
    await choose("Key", "F8");
    await choose(TARGET, NEW_STATE);
    await add();
    expect(ways()[2].slice(0, 3)).toEqual([2, "release", "f8"]);
  });

  test("a key held past its hold time can only be let go of", async () => {
    await show(
      made(
        [
          [0, "press", "f9", 1],
          [1, "release", "f9", 0],
          [1, "time", "f9", 2],
        ],
        [[2, "Held"]],
      ),
    );
    await openNew("Held");
    await key("F9");
    expect(await optionsOf(EVENT)).toEqual(["let go"]);
  });

  test("a key that is down can only be held or let go of: “tap” and “press down” are grey, with why, and stay as chosen", async () => {
    await show(made(PRESSED, [[1, "Down"]]));
    await openNew("Down");
    await choose(TARGET, NEW_STATE);
    const down = "Alt+Space is already down here.";
    for (const event of ["tap", "press down"]) {
      // Another key can be pressed there.
      await key("F9");
      await choose(EVENT, event);
      expect(form().queryByTestId("event-cannot") === null).toBe(true);
      expect(addButton().disabled).toBe(false);
      await key("AltLeft", "Space");
      expect(chosen(EVENT)).toBe(event);
      expect(form().getByTestId("event-cannot").textContent).toBe(down);
      expect(addButton().disabled).toBe(true);
      await press(list(EVENT));
      const all = screen
        .getAllByRole("option")
        .map((one) => [
          document.getElementById(`${one.id}-label`)!.textContent,
          one.getAttribute("aria-disabled") === "true",
          document.getElementById(`${one.id}-description`)!.textContent,
        ]);
      expect(all).toEqual([
        ["tap", true, down],
        ["press down", true, down],
        [
          "hold",
          false,
          "The key stays down until the hold time is over; then what you choose here happens.",
        ],
        ["let go", false, "The key goes up again."],
      ]);
      await press(list(EVENT));
      await choose(EVENT, "let go");
      expect(form().getByText("Key: Alt+Space")).toBeTruthy();
      expect(says()).toEqual([]);
      expect(form().queryByTestId("event-cannot") === null).toBe(true);
      expect(addButton().disabled).toBe(false);
    }
    await key("F9");
    expect(chosen(EVENT)).toBe("let go");
    expect(addButton().disabled).toBe(true);
  });

  test("where its release has a box, the hold time is what is left; that taken too, the sentence says so and leads to the box", async () => {
    await show(made([...TAPPED], [...DICTATE, [1, "Down"]]));
    await openNew("Down");
    await key("AltLeft", "Space");
    await choose(TARGET, NEW_STATE);
    await choose(EVENT, "hold");
    expect(says()).toEqual([]);
    expect(addButton().disabled).toBe(false);
    await choose(EVENT, "let go");
    expect(says()).toEqual([
      "Alt+Space already has a box for that in this state. Take another key or change that box.",
    ]);
    await click(form().getByRole("button", { name: "Open That Box" }));
    expect(screen.queryByTestId("workflow-add") === null).toBe(true);
    expect(title()).toBe("“release Alt+Space” in state 1 · Down");
    expect(edits()).toEqual([]);
  });

  test("a key that has its box there already is said so before one adds it", async () => {
    await show(made(TAPPED, DICTATE));
    await openNew("Dictate");
    await key("AltLeft", "Space");
    await choose(EVENT, "tap");
    await choose(TARGET, NEW_STATE);
    expect(says()).toEqual([
      "Alt+Space already has a box for that in this state. Take another key or change that box.",
    ]);
    expect(addButton().disabled).toBe(true);
    await click(form().getByRole("button", { name: "Open That Box" }));
    expect(title()).toBe("“press Alt+Space” in state 2 · Dictate");
  });

  test("rest has one name in every field: its name and its number", async () => {
    await show(made(TAPPED, DICTATE));
    await openNew(0);
    expect(title()).toBe("New box in rest (0)");
    await openAt(0);
    expect(title()).toBe("Rest (0)");
    const first = [...picture().querySelectorAll("svg [data-box]")].find(
      (one) => one.textContent?.includes("press"),
    )!;
    await act(async () => {
      const at = { button: 0, clientX: 10, clientY: 10 };
      fireEvent.pointerDown(first, at);
      fireEvent.pointerUp(first, at);
    });
    await settle();
    expect(title()).toMatch(/in rest \(0\)$/);
    await act(async () => {
      fireEvent.keyDown(picture(), { key: "Escape" });
    });
    await openNew("Dictate");
    await key("F9");
    expect(await optionsOf(TARGET)).toContain("rest (0)");
  });
});

// ---- pressed down, held, let go of -------------------------------------------------

describe("pressed down", () => {
  test("only the press is added, and its release is a button away, at the state it leads to", async () => {
    await show(NOTHING_YET);
    await openNew(0);
    await choose(EVENT, "press down");
    await key("F9");
    await choose(TARGET, NEW_STATE);
    await add();
    expect(ways()).toEqual([[0, "press", "f9", 1, ""]]);
    expect(title()).toBe("“press F9” in rest (0)");
    const saved = screen.getByTestId("workflow-message");
    expect(saved.getAttribute("role")).toBe("status");
    await click(field().getByRole("button", { name: "Add the Release" }));
    expect(title()).toBe("New box in state 1");
    expect(chosen(EVENT)).toBe("let go");
    expect(form().getByText("Key: F9")).toBeTruthy();
    // That the press is saved is no word on this form (`messagePlace.test.tsx`).
    expect(
      screen
        .getByTestId("workflow-field")
        .contains(screen.queryByTestId("workflow-message")),
    ).toBe(false);
    expect(edits().length).toBe(1);
  });

  test("a hold key: the press starts the recording, and letting go ends it once one says so", async () => {
    await show(NOTHING_YET);
    await openNew(0);
    await choose(EVENT, "press down");
    await key("F9");
    await choose(DOES, "start text recording");
    await choose(TARGET, NEW_STATE);
    await add();
    expect(ways()).toEqual([[0, "press", "f9", 1, STARTS]]);
    await click(field().getByRole("button", { name: "Add the Release" }));
    expect([chosen(EVENT), chosen(DOES), chosen(TARGET)]).toEqual([
      "let go",
      ONLY_LEADS,
      NONE,
    ]);
    await choose(DOES, "finish text recording, insert");
    await choose(TARGET, "rest (0)");
    await add();
    expect(ways()).toEqual([
      [0, "press", "f9", 1, STARTS],
      [1, "release", "f9", 0, ENDS],
    ]);
  });

  test("rest can't be reached by a press: a tap can, and stands a click away", async () => {
    await show(made(TAPPED, DICTATE));
    await openNew("Dictate");
    await choose(EVENT, "press down");
    await key("F9");
    await choose(TARGET, "rest (0)");
    expect(says()).toEqual([
      "Rest begins only once F9 is up again. With “tap”, letting go is part of it.",
    ]);
    expect(addButton().disabled).toBe(true);
    await click(form().getByRole("button", { name: "Take “tap”" }));
    expect([chosen(TARGET), says()]).toEqual(["rest (0)", []]);
    await add();
    expect(ways().slice(4)).toEqual([
      [2, "press", "f9", 4, ""],
      [4, "release", "f9", 0, ""],
    ]);
  });

  test("nor by a tap while another key is down, which is named", async () => {
    await show(made(PRESSED, [[1, "Down"]]));
    await openNew("Down");
    await choose(EVENT, "tap");
    await key("F9");
    await choose(TARGET, "rest (0)");
    expect(says()).toEqual([
      "Rest begins only once Alt+Space is let go of too. Lead to a new state first and add the letting go there.",
    ]);
    expect(addButton().disabled).toBe(true);
    await click(form().getByRole("button", { name: "Lead to a New State" }));
    await add();
    expect(ways().slice(1)).toEqual([
      [1, "press", "f9", 2, ""],
      [2, "release", "f9", 3, ""],
    ]);
  });
});

test("every action what is recorded allows can stand at every event", async () => {
  await show(made([[0, "press", "f9", 1]], [[1, "Down"]]));
  await openNew("Down");
  const idle = [
    "start text recording",
    "start instruction recording",
    "only switch to another state",
  ];
  const events = ["tap", "press down", "hold", "let go"];
  expect(await optionsOf(EVENT)).toEqual(events);
  for (const event of events) {
    await choose(EVENT, event);
    expect(await optionsOf(DOES)).toEqual(idle);
  }
  // The recording begins as the key goes up.
  await choose(EVENT, "let go");
  await choose("Key", "F9");
  await choose(DOES, "start text recording");
  await choose(TARGET, NEW_STATE);
  await add();
  expect(ways()[1]).toEqual([1, "release", "f9", 2, STARTS]);

  await show(
    made(
      [
        [0, "press", "f9", 1, [STARTS]],
        [1, "release", "f9", 0, INSERTS],
      ],
      [[1, "Recording"]],
    ),
  );
  await openNew("Recording");
  expect(await optionsOf(EVENT)).toEqual(events);
  for (const event of events) {
    await choose(EVENT, event);
    expect(await optionsOf(DOES)).toEqual([
      "finish text recording, insert",
      "finish text recording, post-process, insert",
      "finish text recording, to the clipboard",
      "finish text recording, only into History",
      "discard text recording",
      "only switch to another state",
    ]);
  }
});

// ---- the end --------------------------------------------------------------------------

describe("the end of a recording", () => {
  /** The space bar held in "Dictate" records, and nothing ends it yet. */
  const RUNS: Way[] = [...TAPPED, [2, "press", "space", 4, [STARTS]]];
  const ending = async (workflow: Pretended) => {
    await show(workflow);
    await openAt(4);
    await click(field().getByRole("button", { name: "Add the Release" }));
  };
  const FINISHES = "finish text recording, insert";
  const REWORKING = "finish text recording, post-process, insert";
  const ends = async () =>
    (await optionsOf(DOES)).filter((does) => does!.endsWith(", insert"));

  test("none is proposed; the ordinary ones are offered, also where the workflow has none or only another", async () => {
    await ending(made(RUNS, DICTATE));
    expect(chosen(DOES)).toBe(ONLY_LEADS);
    expect(await ends()).toEqual([FINISHES, REWORKING]);
    await ending(
      made(
        [
          ...RUNS,
          [0, "press", "f9", 5, [STARTS]],
          [5, "release", "f9", 0, REWORKS],
        ],
        DICTATE,
      ),
    );
    expect(chosen(DOES)).toBe(ONLY_LEADS);
    expect(await ends()).toEqual([FINISHES, REWORKING]);
  });

  test("there is one post-processing; earlier dictations are a tick at it, and no choice of their own", async () => {
    await ending(made(RUNS, DICTATE));
    expect(form().queryAllByRole("checkbox").length).toBe(0);
    await choose(DOES, REWORKING);
    const tick = form().getByLabelText(
      "with earlier dictations",
    ) as HTMLInputElement;
    expect(tick.checked).toBe(false);
    await click(tick);
    expect(tick.checked).toBe(true);
    await choose(TARGET, "state 2 · Dictate");
    await add();
    const end = stored.exits.find(({ end }) => end !== null)!;
    expect(end.steps).toEqual(
      REWORKS.map((action) =>
        action === "post_process"
          ? { do: action, earlier_dictations: true }
          : { do: action },
      ),
    );
  });

  test("it is an end of its own, also where another one does the same: a change there changes nothing here", async () => {
    await ending(
      made(
        [
          ...RUNS,
          [0, "press", "f9", 5, [STARTS]],
          [5, "release", "f9", 0, INSERTS],
        ],
        DICTATE,
      ),
    );
    await choose(DOES, FINISHES);
    await choose(TARGET, "state 2 · Dictate");
    await add();
    const all = stored.exits.filter(({ end }) => end !== null);
    expect(all.length).toBe(2);
    expect(new Set(all.map(({ end }) => end)).size).toBe(2);
  });

  test("a spoken instruction is post-processed as well, without being asked about", async () => {
    await show(made(TAPPED, DICTATE));
    await openNew("Dictate");
    await key("Space");
    await choose(EVENT, "press down");
    await choose(DOES, "start instruction recording");
    await choose(TARGET, NEW_STATE);
    await add();
    await click(field().getByRole("button", { name: "Add the Release" }));
    const [only, ...others] = await ends();
    expect(others).toEqual([]);
    await choose(DOES, only!);
    await choose(TARGET, "state 2 · Dictate");
    await add();
    expect(ways().slice(-1).join()).toContain("post_process_with_instruction");
  });
});

test("what a key does stands there once and in words, never as a command", async () => {
  const workflow = made(
    [
      ...TAPPED,
      [2, "press", "space", 4, [STARTS]],
      [4, "release", "space", 5],
      [5, "press", "space", 6, INSERTS],
      [6, "release", "space", 0],
      [5, "press", "f7", 7, INSERTS],
      [7, "release", "f7", 0],
    ],
    [...DICTATE, [5, "Recording"]],
  );
  const command = editedBy(workflow, {
    op: "add_exit",
    from: { circle: 5 },
    on: "command",
    keys: "toggle",
    to: { circle: 0 },
    steps: steps(...INSERTS),
    like: null,
  }) as Pretended;
  // A command ends it only as an end there is does.
  const own = effectsOfCommand(editingOf(command), [5]).filter(({ steps }) =>
    steps.some((step) => step.do === "stop_recording"),
  );
  expect(own.length).toBe(1);
  expect(own[0].like === null).toBe(false);
  await show(command);
  await openNew("Recording");
  const does = await optionsOf(DOES);
  expect(does).toEqual([...new Set(does)]);
  expect(does.join()).not.toContain("--");
});

// ---- what is offered can be saved ---------------------------------------------------

const WORKFLOWS: Record<string, Pretended> = {
  nothing: NOTHING_YET,
  pressed: made(PRESSED),
  tapped: made(TAPPED),
  "two down": made([
    [0, "press", "f9", 1],
    [1, "press", "f8", 2],
  ]),
  held: made([
    [0, "press", "f9", 1, [STARTS]],
    [1, "time", "f9", 2],
    [1, "release", "f9", 3],
    [2, "release", "f9", 0, REWORKS],
    [3, "press", "f9", 4, REWORKS],
    [4, "release", "f9", 0],
  ]),
};
for (const [name, workflow] of Object.entries(WORKFLOWS))
  test(`what the form offers is always taken by the program: ${name}`, async () => {
    const states = viewOf(workflow).diagram.states.length;
    let tried = 0;
    for (let state = 0; state < states; state++) {
      await show(workflow);
      await openNew(state);
      const events = await optionsOf(EVENT);
      for (const event of events) {
        await show(workflow);
        await openNew(state);
        await choose(EVENT, event!);
        const among = form().queryByRole("combobox", { name: "Key" });
        if (among) await choose("Key", (await optionsOf("Key"))[0]!);
        else await key("KeyX", "ControlLeft");
        await choose(TARGET, NEW_STATE);
        // One that is there already is said so instead.
        if (says().length) {
          expect(addButton().disabled).toBe(true);
          continue;
        }
        await add();
        expect(edits().length).toBe(1);
        tried += 1;
      }
    }
    expect(tried >= 2 * states).toBe(true);
  });

test("no action moves where the box leads: nothing is proposed, and what is chosen stays, with why it doesn't fit", async () => {
  await show(WORKFLOWS.held);
  await openNew(3);
  await key("F8");
  await choose(EVENT, "tap");
  expect([chosen(DOES), chosen(TARGET)]).toEqual([ONLY_LEADS, NONE]);
  const all = await optionsOf(DOES);
  expect(all.length > 3).toBe(true);
  for (const does of all) {
    await choose(DOES, does!);
    expect([does, chosen(TARGET)]).toEqual([does, NONE]);
  }
  // Only what ends the recording can lead there.
  expect(await optionsOf(TARGET)).not.toContain("rest (0)");
  await choose(DOES, all[0]!);
  await choose(TARGET, "rest (0)");
  for (const does of all) {
    await choose(DOES, does!);
    expect([does, chosen(TARGET)]).toEqual([does, "rest (0)"]);
    const unfit = does === ONLY_LEADS;
    expect(form().queryAllByTestId("workflow-misfit").length).toBe(
      unfit ? 1 : 0,
    );
    expect(addButton().disabled).toBe(unfit);
  }
});

describe("where no key leads back to rest", () => {
  /** "Dictate", out of which a key pressed leads on to where it is down. */
  const HELD = made([...TAPPED, [2, "press", "space", 4]], DICTATE);
  /** "Dictate", which nothing leads out of. */
  const DEAD = made(TAPPED.slice(0, 2), DICTATE);
  const HERE = /^No key leads back to rest from here\./;
  const openDead = async (workflow: Pretended, state: string | number) => {
    await show(workflow);
    await openAt(state);
    expect(field().getByText(HERE)).toBeTruthy();
    await click(field().getByRole("button", { name: "Add a Box" }));
  };
  const TWO: Way[] = [
    [0, "press", "f9", 1],
    [1, "press", "f8", 2],
  ];
  /** A recording another key ends, into a state nothing leads out of. */
  const RUNNING = made(
    [
      ...TAPPED.slice(0, 2),
      [2, "press", "space", 3, [STARTS]],
      [3, "press", "f9", 4, INSERTS],
    ],
    DICTATE,
  );

  test("the state says so, and a new box there proposes no way back, whatever its event", async () => {
    for (const [workflow, state] of [
      [HELD, 4],
      [DEAD, "Dictate"],
      [made(TWO), 2],
      [RUNNING, 3],
    ] as [Pretended, string | number][]) {
      await openDead(workflow, state);
      expect([chosen(EVENT), chosen(DOES), chosen(TARGET)]).toEqual([
        NONE,
        ONLY_LEADS,
        NONE,
      ]);
      for (const event of await optionsOf(EVENT)) {
        await choose(EVENT, event!);
        expect([event, chosen(DOES), chosen(TARGET)]).toEqual([
          event,
          ONLY_LEADS,
          NONE,
        ]);
      }
    }
  });

  test("a recording begun there is one box: no way back and no end goes with it", async () => {
    await openDead(HELD, 4);
    await choose(EVENT, "let go");
    await choose("Key", "Space");
    await choose(DOES, "start text recording");
    await choose(TARGET, NEW_STATE);
    await add();
    const before = HELD.exits.length;
    expect(ways().slice(before)).toEqual([
      [4, "release", "space", stored.exits[before].to, STARTS],
    ]);
  });

  test("with the keyboard one comes to what can be, over what is grey", async () => {
    await openDead(HELD, 4);
    await key("Space");
    const pressed = async (...names: string[]) => {
      for (const name of names)
        await act(async () => {
          fireEvent.keyDown(document.activeElement!, { key: name });
        });
    };
    list(EVENT).focus();
    await pressed("ArrowDown", "Home", "Enter");
    expect(chosen(EVENT)).toBe("hold");
    list(EVENT).focus();
    await pressed("ArrowDown", "End", "Enter");
    expect(chosen(EVENT)).toBe("let go");
  });

  test("where a way back is there already, nothing is said of it", async () => {
    const back: Way[] = [
      ...TAPPED,
      [2, "press", "space", 4],
      [4, "press", "f9", 5],
      [5, "release", "space", 6],
      [6, "release", "f9", 0],
    ];
    for (const [workflow, state] of [
      [
        made([
          ...TWO,
          [2, "press", "f7", 3],
          [3, "release", "f7", 2],
          [2, "release", "f8", 4],
          [4, "release", "f9", 0],
        ]),
        2,
      ],
      [made(back, DICTATE), 4],
    ] as [Pretended, number][]) {
      await show(workflow);
      await openAt(state);
      expect(field().queryAllByText(HERE).length).toBe(0);
    }
  });

  test("where it leads, once chosen, stays as another event is", async () => {
    await openDead(DEAD, "Dictate");
    await choose(TARGET, NEW_STATE);
    for (const event of ["press down", "tap"]) {
      await choose(EVENT, event);
      expect([event, chosen(TARGET)]).toEqual([event, NEW_STATE]);
    }
    await openDead(HELD, 4);
    await choose(TARGET, "rest (0)");
    for (const event of ["hold", "let go"]) {
      await choose(EVENT, event);
      expect([event, chosen(TARGET)]).toEqual([event, "rest (0)"]);
    }
  });
});

test("the key chosen, the form stays: the picture is asked only where one asks it", async () => {
  await show(WORKFLOWS.held);
  await openNew(3);
  await key("Enter");
  expect(form().getByText("Key: Enter")).toBeTruthy();
  expect(
    screen.queryAllByText(/^Click the state it should lead to/).length,
  ).toBe(0);
});

// ---- the field around it ---------------------------------------------------------------

test("a click on a circle opens the state with its name; its “+” opens the form alone, as its button does", async () => {
  await show(made(TAPPED, DICTATE));
  await openAt("Dictate");
  expect(field().getByLabelText("Name of this state")).toBeTruthy();
  expect(title()).toBe("State 2 · Dictate");
  expect(screen.queryByTestId("workflow-add") === null).toBe(true);
  const alone = () => {
    expect(title()).toBe("New box in state 2 · Dictate");
    expect(screen.queryAllByTestId("workflow-add").length).toBe(1);
    expect(field().queryAllByLabelText("Name of this state").length).toBe(0);
  };
  await click(field().getByRole("button", { name: "Add a Box" }));
  alone();
  // The “+” is at the circle one is at.
  await openAt(0);
  await openAt("Dictate");
  expect(screen.queryByTestId("workflow-add") === null).toBe(true);
  await click(
    picture().parentElement!.querySelector<HTMLElement>(
      '[aria-label="New box in state 2 · Dictate"]',
    )!,
  );
  alone();
});

test("a name says while it isn't saved and once it is", async () => {
  await show(made(TAPPED, DICTATE));
  await openAt("Dictate");
  const name = field().getByLabelText("Name of this state") as HTMLInputElement;
  expect(field().queryAllByText(/^(Not saved yet|Name saved)/).length).toBe(0);
  await act(async () => {
    name.focus();
    fireEvent.change(name, { target: { value: "Write" } });
  });
  expect(
    field().getByText("Not saved yet: leave the field or press Enter."),
  ).toBeTruthy();
  await act(async () => name.blur());
  await until(() => field().queryAllByText("Name saved.").length === 1);
  expect(stored.names).toEqual([{ circle: 2, name: "Write" }]);
});

test("a state the picture draws once per set of keys says why it has several numbers", async () => {
  await show(
    made([
      [0, "press", "f9", 1],
      [1, "press", "f8", 2],
      [1, "release", "f9", 3],
      [3, "press", "f8", 2],
      [2, "release", "f9", 3],
    ]),
  );
  await openNew(0);
  await press(list(TARGET));
  const several = screen
    .getAllByRole("option")
    .filter((one) =>
      one.textContent?.includes("shows this state several times"),
    );
  expect(several.length > 0).toBe(true);
  for (const one of several) expect(one.textContent).toMatch(/^state \d+, \d+/);
  // One drawn once says nothing of it.
  expect(several.length < screen.getAllByRole("option").length).toBe(true);
});

/** The view of `workflow` with a number of its own for each state its circle is
 * drawn again as, as the program gives them. */
const numbered = (workflow: Pretended) => {
  const view = viewOf(workflow);
  const known = new Set<number>();
  const states = view.diagram.states.map((state, at) => {
    const again = known.has(state.circle);
    known.add(state.circle);
    return again ? { ...state, number: 20 + at } : state;
  });
  return { ...view, diagram: { ...view.diagram, states } };
};

test("a box says the one number of the state behind it, also where the picture draws that one again for other keys", async () => {
  await show(
    made([
      [0, "press", "f9", 1],
      [1, "press", "f8", 2],
      [1, "release", "f9", 3],
      [3, "press", "f8", 2],
      [2, "release", "f9", 3],
    ]),
    numbered,
  );
  const boxes = () =>
    [...picture().querySelectorAll("svg [data-box]")].filter((one) =>
      [...one.querySelectorAll("text")]
        .map((part) => part.textContent)
        .join("")
        .startsWith("press F8"),
    );
  expect(boxes().length).toBe(2);
  const numbers: string[] = [];
  for (const at of [0, 1]) {
    const box = boxes()[at].querySelector("rect")!;
    await act(async () => {
      fireEvent.pointerDown(box, { button: 0, clientX: 10, clientY: 10 });
      fireEvent.pointerUp(box, { button: 0, clientX: 10, clientY: 10 });
    });
    await settle();
    const leads = field().getByRole("combobox", { name: TARGET });
    const to = leads.textContent!;
    expect(to).toMatch(/^state \d+$/);
    // As the sentence above the picture has it.
    const stand = screen.getByTestId("workflow-stand").textContent;
    expect(stand).toContain(`Leads to ${to}.`);
    numbers.push(to);
  }
  // Two states of the picture, one of the file.
  expect(new Set(numbers).size).toBe(2);
});

test("changing a box: only the events its key can have there are offered", async () => {
  await show(
    made([
      [0, "press", "f9", 1],
      [1, "release", "f9", 0],
    ]),
  );
  const openBox = async (text: string) => {
    const box = [...picture().querySelectorAll("svg [data-box]")].find((one) =>
      [...one.querySelectorAll("text")]
        .map((part) => part.textContent)
        .join("")
        .startsWith(text),
    )!;
    const at = { button: 0, clientX: 10, clientY: 10 };
    await act(async () => {
      fireEvent.pointerDown(box.querySelector("rect")!, at);
      fireEvent.pointerUp(box.querySelector("rect")!, at);
    });
    await press(field().getByRole("combobox", { name: "Event" }));
    return screen
      .getAllByRole("option")
      .map((one) => [
        document.getElementById(`${one.id}-label`)!.textContent,
        one.getAttribute("aria-disabled") !== "true",
      ]);
  };
  // Each half of a tap is a box of its own, and the other one no event of it.
  expect(await openBox("press F9")).toEqual([
    ["tap", false],
    ["press down", true],
    ["hold", false],
    ["let go", false],
  ]);
  await show(
    made([
      [0, "press", "f9", 1],
      [1, "release", "f9", 0],
    ]),
  );
  // Let go of, the key was down, so it could be held.
  expect(await openBox("release F9")).toEqual([
    ["tap", false],
    ["press down", false],
    ["hold", true],
    ["let go", true],
  ]);
});

test("exits a change makes impossible are named with it, and Undo brings them back", async () => {
  await show(made(TAPPED, DICTATE));
  const all = stored;
  mockCommand("editWorkflow", async (_scope, edit) => {
    const back = (edit as { op: string }).op === "replace";
    stored = back ? all : made(PRESSED);
    return ok({
      told: back
        ? { kind: "changed" as const }
        : {
            kind: "removed_with" as const,
            circles: [2, 3],
            exits: ["w2", "w4"],
            by_command: { circles: [], exits: [] },
          },
      undo: back ? null : ({ op: "replace" } as never),
    });
  });
  await openNew("Dictate");
  await key("F9");
  await choose(EVENT, "tap");
  await choose(TARGET, NEW_STATE);
  await click(addButton());
  await settle();
  const said = () =>
    screen
      .getAllByRole("status")
      .map((one) => one.textContent)
      .join(" ");
  expect(said()).toContain(
    "Gone with it: state 2 · Dictate (tap Alt+Space), state 3 (release Alt+Space), and “release Alt+Space” in state 1. Undo brings it back.",
  );
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  expect(stored === all).toBe(true);
});

test("what the program refuses of a key that is down is said in words", async () => {
  const says: Record<string, string> = {
    "key-still-down:alt+space":
      "Not saved: Alt+Space is already down in that state and can't be pressed again there. It has to be let go of first.",
    "key-already-held:f9":
      "Not saved: the hold time of F9 is already over in that state. It can only be let go of there.",
    "rest-with-key-down:f9":
      "Not saved: rest begins only once F9 is let go of. Lead to a state first in which it is let go of.",
  };
  for (const [code, sentence] of Object.entries(says)) {
    await show(made(TAPPED, DICTATE));
    mockCommand("editWorkflow", async () => err(code));
    await openNew("Dictate");
    await key("F9");
    await choose(EVENT, "tap");
    await choose(TARGET, NEW_STATE);
    await click(addButton());
    expect(screen.getByTestId("workflow-message").textContent).toBe(sentence);
  }
});

test("in German, with the user's keys", async () => {
  await switchTestLanguage("de");
  await show(made(TAPPED, [[2, "Diktieren"]]));
  await openAt("Diktieren");
  await click(field().getByRole("button", { name: "Kasten hinzufügen" }));
  await press(list("Ereignis"));
  expect(screen.getAllByRole("option").map((one) => one.textContent)).toEqual([
    "antippenDrücken und gleich wieder loslassen. Das sind zwei Kästen: drücken und loslassen.",
    "niederdrückenNur das Drücken, wenn beim Festhalten und beim Loslassen Verschiedenes geschehen soll.",
    "festhaltenDie Taste ist hier noch nicht gedrückt. Um beim Halten aufzunehmen, wähl „antippen“, starte die Aufnahme unter „Beim Drücken“ und schließ sie unter „Beim Loslassen“ ab.",
    "loslassenDie Taste ist hier nicht gedrückt. Sie muss zuerst gedrückt werden.",
  ]);
  expect(rawTextIn()).toEqual([]);
});

test("a state that takes a key for held is named, with the one that doesn't a press away", async () => {
  await show(
    made(
      [
        ...TAPPED,
        [0, "press", "f9", 4, [STARTS]],
        [4, "release", "f9", 5],
        [5, "press", "f9", 6, INSERTS],
        [6, "release", "f9", 0],
      ],
      DICTATE,
    ),
  );
  await openNew("Dictate");
  await key("Space");
  await choose(EVENT, "tap");
  await choose(DOES, "start text recording");
  const held = await optionsOf(TARGET);
  await choose(TARGET, held.find((one) => one!.startsWith("state "))!);
  const says = within(form().getByTestId("workflow-needs-held"));
  expect(says.getByText(/expects F9 to be held down/)).toBeTruthy();
  expect(addButton().disabled).toBe(true);
  await click(says.getByRole("button", { name: /^Lead to state \d+$/ }));
  expect(form().queryAllByTestId("workflow-needs-held").length).toBe(0);
  await add();
  expect(ways()[9].slice(1, 4)).toEqual(["release", "space", 5]);
});

test("a key that is down on some ways only, as in an older workflow, isn't in the way", () => {
  const editing = editingOf(
    made([
      [0, "press", "f9", 1, [STARTS]],
      [1, "release", "f9", 2],
      [2, "press", "f9", 3, INSERTS],
      [3, "release", "f9", 0],
    ]),
  );
  const sometimes = {
    keys: "f9",
    main_key: "f9",
    always: false,
    held: false,
    pressable: true,
  };
  editing.keys_at = editing.keys_at.map((one) => ({
    ...one,
    down: one.circle === 0 || one.circle === 2 ? [sometimes] : one.down,
  }));
  const form = { ...NOTHING_CHOSEN, keys: "f8", on: "tap" as const, to: "0" };
  expect(filled(editing, [2], form).down).toEqual([]);
  expect(impossible(editing, [2], form)).toBe(null);
  // At rest every key is up.
  expect(
    eventsForNew(keysDownAt(editing, [0]), "").flatMap((one) =>
      one.cannot === null ? [one.on] : [],
    ),
  ).toEqual(["tap", "press"]);
});
