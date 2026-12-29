// DanyWhere: the form of a new exit on the page "Workflow" offers what can
// happen to a key in the state it is opened at, and adds what belongs
// together at once: a tap is stored as a press, a state in which the key is
// down, and its release; a new state comes with its way out. First the
// user's own example (2026-12-27), click by click through the real page, from
// a workflow with nothing in it. The program's side is `pretendCore.ts`.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { allDoes, chooseDoes, doesNow, LEADS } from "@/test/keyForm";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";
import { effectsOfCommand } from "./boxActions";
import { eventsHere, keysDownAt } from "./possibleHere";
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
const show = async (workflow: Pretended) => {
  cleanup();
  setOsType("linux");
  stored = workflow;
  clicks = 0;
  before = callsOf("editWorkflow").length;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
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

test("the user's example: ⌥ Space tapped, and only then the space bar dictates, from nothing to the stored workflow", async () => {
  await show(NOTHING_YET);
  await openAt(0);
  await key("AltLeft", "Space");
  await act(async () => {
    fireEvent.change(form().getByLabelText("Name of the new state"), {
      target: { value: "Dictate" },
    });
  });
  await add();
  await until(() => stateNamed("Dictate") !== undefined);
  const first = clicks;
  await openAt("Dictate");
  await key("Space");
  await choose(DOES, "start text recording");
  // It ends as it began, with the ordinary end, and comes back here.
  expect(form().getByText("End with: tap Space")).toBeTruthy();
  expect(chosen("Then")).toBe("insert");
  expect(chosen("Back to")).toContain("Dictate");
  expect(rawTextIn()).toEqual([]);
  await add();
  const [pressed, dictate, up, starts, recording, ends] = [
    ...new Set(stored.exits.flatMap(({ from, to }) => [from, to])),
  ].filter((state) => state !== 0);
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
  expect(stored.names).toEqual([{ circle: dictate, name: "Dictate" }]);
  // The circle, the key, "Add"; then the circle, the key, what it does, "Add".
  expect([first, clicks - first]).toEqual([3, 5]);
});

test("the same with the keyboard alone in the form", async () => {
  await show(made(TAPPED, DICTATE));
  await openAt("Dictate");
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
  test("where none is down it is tapped or pressed; where one is, it is held or let go of too, and named", async () => {
    await show(made([...TAPPED, [2, "press", "f9", 4]], DICTATE));
    await openAt("Dictate");
    // Nothing is recorded there, so it can be held to talk too.
    expect(await optionsOf(EVENT)).toEqual(["tap", "press down", "hold"]);
    expect(chosen(EVENT)).toBe("tap");
    await openAt(0);
    expect(await optionsOf(EVENT)).toEqual(["tap", "press down", "hold"]);
    await show(made([[0, "press", "f9", 1]], [[1, "Down"]]));
    await openAt("Down");
    // The key it is about is down, and so isn't pressed.
    expect(await optionsOf(EVENT)).toEqual(["hold", "let go"]);
    // It still needs its release, so that is what the form begins with.
    expect(chosen(EVENT)).toBe("let go");
    expect(form().getByText("Key: F9")).toBeTruthy();
    expect(
      form().queryAllByRole("button", { name: /^Choose .*Key/ }).length,
    ).toBe(1);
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
      await openAt(0);
      await key("F9");
      // Tapped it is up again there, and into a new state its release comes
      // next.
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
      expect(asked.length > 3).toBe(true);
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
    await openAt(0);
    await key("F9");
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
    const form = { ...NOTHING_CHOSEN, keys: "alt_left" };
    expect(filled(editingOf(stored), [1], form)).toMatchObject({
      on: "release",
      keys: "alt_right",
    });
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
    await openAt("Both");
    expect(await optionsOf("Key")).toEqual(["F9", "F8"]);
    await choose("Key", "F8");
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
    await openAt("Held");
    expect(await optionsOf(EVENT)).toEqual(["let go"]);
  });

  test("a key that is down can only be held or let go of: “tap” and “press down” are grey, with why", async () => {
    await show(made(PRESSED, [[1, "Down"]]));
    await openAt("Down");
    for (const event of ["tap", "press down"]) {
      // Another key can be pressed there.
      await key("F9");
      await choose(EVENT, event);
      await key("AltLeft", "Space");
      expect(chosen(EVENT)).toBe("let go");
      expect(says()).toEqual([]);
      expect(addButton().disabled).toBe(false);
      await press(list(EVENT));
      const all = screen
        .getAllByRole("option")
        .map((one) => [
          document.getElementById(`${one.id}-label`)!.textContent,
          one.getAttribute("aria-disabled") === "true",
          document.getElementById(`${one.id}-description`)!.textContent,
        ]);
      const down = "Alt+Space is already down here.";
      expect(all).toEqual([
        ["tap", true, down],
        ["press down", true, down],
        [
          "hold",
          false,
          "The key has been down long enough to count as held (the hold time); then what you choose here happens.",
        ],
        ["let go", false, "The key goes up again."],
      ]);
      await press(list(EVENT));
    }
    await key("F9");
    expect(chosen(EVENT)).toBe("tap");
  });

  test("where its release has a box, the hold time is what is left; that taken too, the sentence says so and leads to the box", async () => {
    await show(made([...TAPPED], [...DICTATE, [1, "Down"]]));
    await openAt("Down");
    await key("AltLeft", "Space");
    expect(chosen(EVENT)).toBe("hold");
    expect(says()).toEqual([]);
    await choose(EVENT, "let go");
    expect(says()).toEqual([
      "Alt+Space already has a box for that in this state. Take another key or change that box.",
    ]);
    await click(form().getByRole("button", { name: "Open That Box" }));
    expect(screen.queryByTestId("workflow-add") === null).toBe(true);
    expect(
      screen.getByTestId("workflow-field").getAttribute("aria-label"),
    ).toBe("“release Alt+Space” in state 1 · Down");
    expect(edits()).toEqual([]);
  });

  test("a key that has its box there already is said so before one adds it", async () => {
    await show(made(TAPPED, DICTATE));
    await openAt("Dictate");
    await key("AltLeft", "Space");
    expect(says()).toEqual([
      "Alt+Space already has a box for that in this state. Take another key or change that box.",
    ]);
    expect(addButton().disabled).toBe(true);
    await click(form().getByRole("button", { name: "Open That Box" }));
    expect(
      screen.getByTestId("workflow-field").getAttribute("aria-label"),
    ).toBe("“press Alt+Space” in state 2 · Dictate");
  });

  test("rest has one name in every field: its name and its number", async () => {
    await show(made(TAPPED, DICTATE));
    const title = () =>
      screen.getByTestId("workflow-field").getAttribute("aria-label");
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
    await openAt("Dictate");
    await key("F9");
    expect(await optionsOf(TARGET)).toContain("rest (0)");
  });
});

// ---- pressed down, held, let go of -------------------------------------------------

describe("pressed down", () => {
  test("only the press is added, and its release is suggested next, at the state it leads to", async () => {
    await show(NOTHING_YET);
    await openAt(0);
    await choose(EVENT, "press down");
    await key("F9");
    expect(
      form().getByText(
        "It applies while F9 is down. You set what happens when it is let go of right after this.",
      ),
    ).toBeTruthy();
    await add();
    expect(ways()).toEqual([[0, "press", "f9", 1, ""]]);
    await until(
      () =>
        screen.queryByTestId("workflow-field")?.getAttribute("aria-label") ===
        "Add a key in state 1",
    );
    expect(chosen(EVENT)).toBe("let go");
    // That the press is saved is no word on this form (`messagePlace.test.tsx`).
    const saved = screen.getByTestId("workflow-message");
    expect(saved.getAttribute("role")).toBe("status");
    expect(screen.getByTestId("workflow-field").contains(saved)).toBe(false);
  });

  test("a hold key: the press starts the recording, letting go ends it", async () => {
    await show(NOTHING_YET);
    await openAt(0);
    await choose(EVENT, "press down");
    await key("F9");
    await choose(DOES, "start text recording");
    await add();
    await until(
      () =>
        screen
          .queryByTestId("workflow-field")
          ?.textContent?.includes("let go") ?? false,
    );
    expect([chosen(EVENT), chosen(DOES), chosen(TARGET)]).toEqual([
      "let go",
      "finish text recording, insert",
      "rest (0)",
    ]);
    await add();
    expect(ways()).toEqual([
      [0, "press", "f9", 1, STARTS],
      [1, "release", "f9", 0, ENDS],
    ]);
  });

  test("rest can't be reached by a press: a tap can, and stands a click away", async () => {
    await show(made(TAPPED, DICTATE));
    await openAt("Dictate");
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
    await openAt("Down");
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
  await openAt("Down");
  const idle = [
    "start text recording",
    "start instruction recording",
    "only switch to another state",
  ];
  for (const event of await optionsOf(EVENT)) {
    await choose(EVENT, event!);
    expect(await optionsOf(DOES)).toEqual(idle);
  }
  // The recording begins as the key goes up.
  await choose(EVENT, "let go");
  await choose(DOES, "start text recording");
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
  await openAt("Recording");
  for (const event of await optionsOf(EVENT)) {
    await choose(EVENT, event!);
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

// ---- the way back and the end --------------------------------------------------------

test("a new state's way out is a tap too, by another key where one is chosen", async () => {
  await show(NOTHING_YET);
  await openAt(0);
  await key("F9");
  const part = within(form().getByRole("group", { name: "The new state" }));
  const back = part.getByRole("group", {
    name: "Leave with: tap F9",
  });
  await click(within(back).getByRole("button", { name: "Choose Another Key" }));
  await pressKeys("F8");
  await add();
  expect(ways()).toEqual([
    [0, "press", "f9", 1, ""],
    [1, "release", "f9", 2, ""],
    [2, "press", "f8", 3, ""],
    [3, "release", "f8", 0, ""],
  ]);
});

describe("the end of a recording begun in the form", () => {
  const starts = async (workflow: Pretended) => {
    await show(workflow);
    await openAt("Dictate");
    await key("Space");
    await choose(DOES, "start text recording");
  };

  test("needs none in the workflow; the ordinary one is proposed, also where there is only another", async () => {
    await starts(made(TAPPED, DICTATE));
    expect(await optionsOf("Then")).toEqual(["insert", "post-process, insert"]);
    expect(chosen("Then")).toBe("insert");
    await starts(
      made(
        [
          ...TAPPED,
          [0, "press", "f9", 4, [STARTS]],
          [4, "release", "f9", 0, REWORKS],
        ],
        DICTATE,
      ),
    );
    expect(chosen("Then")).toBe("insert");
    expect(await optionsOf("Then")).toEqual(["insert", "post-process, insert"]);
  });

  test("there is one post-processing; earlier dictations are a tick at it, and no choice of their own", async () => {
    await starts(made(TAPPED, DICTATE));
    expect(form().queryAllByRole("checkbox").length).toBe(0);
    await choose("Then", "post-process, insert");
    const tick = form().getByLabelText(
      "with earlier dictations",
    ) as HTMLInputElement;
    expect(tick.checked).toBe(false);
    await click(tick);
    expect(tick.checked).toBe(true);
    expect((await optionsOf("Then")).length).toBe(2);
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
    await starts(
      made(
        [
          ...TAPPED,
          [0, "press", "f9", 4, [STARTS]],
          [4, "release", "f9", 0, INSERTS],
        ],
        DICTATE,
      ),
    );
    await add();
    const ends = stored.exits.filter(({ end }) => end !== null);
    expect(ends.length).toBe(2);
    expect(new Set(ends.map(({ end }) => end)).size).toBe(2);
  });

  test("a spoken instruction is post-processed as well, without being asked about", async () => {
    await show(made(TAPPED, DICTATE));
    await openAt("Dictate");
    await key("Space");
    await choose(DOES, "start instruction recording");
    expect(await optionsOf("Then")).toEqual(["post-process, insert"]);
    await add();
    expect(
      ways().some(([, , , , does]) =>
        String(does).includes("post_process_with_instruction"),
      ),
    ).toBe(true);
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
  await openAt("Recording");
  const does = await optionsOf(DOES);
  expect(does).toEqual([...new Set(does)]);
  expect(does.join()).not.toContain("--");
});

// ---- what is proposed can be saved -------------------------------------------------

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
  test(`what the form proposes is always taken by the program: ${name}`, async () => {
    const states = viewOf(workflow).diagram.states.length;
    let tried = 0;
    for (let state = 0; state < states; state++) {
      await show(workflow);
      await openAt(state);
      const events = await optionsOf(EVENT);
      for (const event of events) {
        await show(workflow);
        await openAt(state);
        await choose(EVENT, event!);
        if (form().queryByRole("button", { name: "Choose Key" }))
          await key("KeyX", "ControlLeft");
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

test("one rule says where an exit leads: into a new state, and to rest where it ends a recording", async () => {
  await show(WORKFLOWS.held);
  await openAt(3);
  expect([chosen(DOES), chosen(TARGET)]).toEqual([
    "finish text recording, insert",
    "rest (0)",
  ]);
  await choose(DOES, "only switch to another state");
  expect(chosen(TARGET)).toBe("a new state");
  await show(made(TAPPED, DICTATE));
  for (const state of [0, "Dictate"]) {
    await openAt(state);
    for (const does of await optionsOf(DOES)) {
      await choose(DOES, does!);
      expect(chosen(TARGET)).toBe("a new state");
    }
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
  };

  test("a key held there that is let go of leads on into a new state; where none is down, a tap leads to rest", async () => {
    await openDead(HELD, 4);
    expect([chosen(EVENT), chosen(TARGET)]).toEqual(["let go", "a new state"]);
    expect(chosen("Back to")).toContain("Dictate");
    for (const event of ["hold", "let go"]) {
      await choose(EVENT, event);
      expect([event, chosen(TARGET)]).toEqual([event, "a new state"]);
    }
    await add();
    const [letGo, , back] = ways().slice(-3);
    expect(letGo.slice(0, 3)).toEqual([4, "release", "space"]);
    expect(letGo[3]).not.toBe(0);
    expect(back.slice(1)).toEqual(["release", "space", 2, ""]);
    // Where no key is down, it is rest.
    await openDead(DEAD, "Dictate");
    expect([chosen(EVENT), chosen(TARGET)]).toEqual(["tap", "rest (0)"]);
    await choose(EVENT, "press down");
    expect(chosen(TARGET)).toBe("a new state");
    await choose(EVENT, "tap");
    expect(chosen(TARGET)).toBe("rest (0)");
  });

  test("the same with the keyboard, and once the key pressed again is let go of instead", async () => {
    await openDead(HELD, 4);
    await key("F9");
    expect(chosen(EVENT)).toBe("tap");
    await key("Space");
    expect([chosen(EVENT), chosen(TARGET)]).toEqual(["let go", "a new state"]);
    await openDead(HELD, 4);
    const pressed = async (...names: string[]) => {
      for (const name of names)
        await act(async () => {
          fireEvent.keyDown(document.activeElement!, { key: name });
        });
    };
    list(EVENT).focus();
    // Over what is grey to the first one that can be.
    await pressed("ArrowDown", "Home", "Enter");
    expect(chosen(EVENT)).toBe("hold");
    list(EVENT).focus();
    await pressed("ArrowDown", "End", "Enter");
    expect([chosen(EVENT), chosen(TARGET)]).toEqual(["let go", "a new state"]);
  });

  test("so it is with two keys down, and where a way back is there already", async () => {
    const two: Way[] = [
      [0, "press", "f9", 1],
      [1, "press", "f8", 2],
    ];
    await openDead(made(two), 2);
    for (const event of ["hold", "let go"]) {
      await choose(EVENT, event);
      expect([event, chosen(TARGET)]).toEqual([event, "a new state"]);
    }
    await show(
      made([
        ...two,
        [2, "press", "f7", 3],
        [3, "release", "f7", 2],
        [2, "release", "f8", 4],
        [4, "release", "f9", 0],
      ]),
    );
    await openAt(2);
    expect(field().queryAllByText(HERE).length).toBe(0);
    await choose(EVENT, "let go");
    expect(chosen(TARGET)).toBe("a new state");
    const back: Way[] = [
      ...TAPPED,
      [2, "press", "space", 4],
      [4, "press", "f9", 5],
      [5, "release", "space", 6],
      [6, "release", "f9", 0],
    ];
    await show(made(back, DICTATE));
    await openAt(4);
    expect(field().queryAllByText(HERE).length).toBe(0);
    expect([chosen(EVENT), chosen(TARGET)]).toEqual(["let go", "a new state"]);
  });

  test("a recording that runs there ends, let go of, where its key was pressed", async () => {
    // Another key ends it too, into a state nothing leads out of.
    const running: Way[] = [
      ...TAPPED.slice(0, 2),
      [2, "press", "space", 3, [STARTS]],
      [3, "press", "f9", 4, INSERTS],
    ];
    await openDead(made(running, DICTATE), 3);
    expect([chosen(EVENT), chosen("Does")]).toEqual([
      "let go",
      "finish text recording, insert",
    ]);
    expect(chosen(TARGET)).toContain("Dictate");
    await choose("Does", "only switch to another state");
    expect(chosen(TARGET)).toBe("a new state");
    expect(chosen("Back to")).toContain("Dictate");
  });

  test("a recording begun there ends where its key was pressed, as one begun in a box there is", async () => {
    // Let go of, or tapped where no key is down.
    await openDead(HELD, 4);
    await choose("Does", "start text recording");
    expect([chosen(EVENT), chosen(TARGET)]).toEqual(["let go", "a new state"]);
    expect(chosen("Back to")).toContain("Dictate");
    await add();
    const [{ to: recording }, { to: ends }] = stored.exits.slice(-3);
    expect(ways().slice(-3)).toEqual([
      [4, "release", "space", recording, STARTS],
      [recording, "press", "space", ends, ENDS],
      [ends, "release", "space", 2, ""],
    ]);
    await openDead(DEAD, "Dictate");
    await key("Space");
    await choose("Does", "start text recording");
    expect(chosen("Back to")).toContain("Dictate");
  });

  test("where it leads, once chosen, stays as another event is", async () => {
    await openDead(DEAD, "Dictate");
    await choose(TARGET, "a new state");
    for (const event of ["press down", "tap"]) {
      await choose(EVENT, event);
      expect([event, chosen(TARGET)]).toEqual([event, "a new state"]);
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
  await openAt(3);
  await key("Enter");
  expect(form().getByText("Key: Enter")).toBeTruthy();
  expect(
    screen.queryAllByText(/^Click the circle it should lead to/).length,
  ).toBe(0);
});

// ---- the field around it ---------------------------------------------------------------

test("a click on a circle opens the state with its name; its “+” opens the form alone", async () => {
  await show(made(TAPPED, DICTATE));
  await openAt("Dictate");
  expect(field().getByLabelText("Name of this state")).toBeTruthy();
  expect(screen.getByTestId("workflow-field").getAttribute("aria-label")).toBe(
    "State 2 · Dictate",
  );
  // Two names in one field, each with its own label.
  expect(field().getByLabelText("Name of the new state")).toBeTruthy();
  await click(
    picture().parentElement!.querySelector<HTMLElement>(
      '[aria-label="Add a key in state 2 · Dictate"]',
    )!,
  );
  expect(field().queryAllByLabelText("Name of this state").length).toBe(0);
  expect(screen.getByTestId("workflow-field").getAttribute("aria-label")).toBe(
    "Add a key in state 2 · Dictate",
  );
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
  await openAt(0);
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
  // The two are a tap; each half can be seen alone.
  expect(await openBox("press F9")).toEqual([
    ["tap", true],
    ["press down", true],
    ["hold", false],
    ["let go", true],
  ]);
  await show(
    made([
      [0, "press", "f9", 1],
      [1, "release", "f9", 0],
    ]),
  );
  // Let go of, the key was down, so it could be held.
  expect(await openBox("release F9")).toEqual([
    ["tap", true],
    ["press down", true],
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
  await openAt("Dictate");
  await key("F9");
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
  await press(screen.getByRole("button", { name: "Undo" }));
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
    await openAt("Dictate");
    await key("F9");
    await click(addButton());
    expect(screen.getByTestId("workflow-message").textContent).toBe(sentence);
  }
});

test("in German, with the user's keys", async () => {
  await switchTestLanguage("de");
  await show(made(TAPPED, [[2, "Diktieren"]]));
  await openAt("Diktieren");
  await press(list("Ereignis"));
  expect(screen.getAllByRole("option").map((one) => one.textContent)).toEqual([
    "antippenDrücken und gleich wieder loslassen.",
    "niederdrückenNur das Drücken, wenn beim Festhalten und beim Loslassen Verschiedenes geschehen soll.",
    "festhaltenDrücken startet die Aufnahme, Loslassen beendet sie.",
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
  await openAt("Dictate");
  await key("Space");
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

test("a key that is down on some ways only, as in an older workflow, is neither proposed nor in the way", () => {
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
  const form = { ...NOTHING_CHOSEN, keys: "f8" };
  const now = filled(editing, [2], form);
  expect([now.on, now.down, now.to]).toEqual(["tap", [], "0"]);
  expect(impossible(editing, [2], form)).toBe(null);
  // At rest every key is up.
  expect(eventsHere(keysDownAt(editing, [0]), "", "idle")).toEqual([
    "tap",
    "press",
    "hold",
  ]);
});
