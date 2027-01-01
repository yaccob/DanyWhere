// DanyWhere: one form for every key of the page "Workflow", a new one and one
// that is there (user, 2026-12-28: "da würde ich gerne eine Aktion hinzufügen,
// und ich sehe nicht, wie ich das machen kann"), through the real page. What
// each action needs is `addAction.test.tsx`'s. A box is one entry of the file,
// and a change of it changes that entry (user, 2026-12-29). The program's side
// is `pretendCore.ts`.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { drawnTexts, saidText } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import {
  actionsPart,
  ADD_ACTION,
  doesNow,
  inActions,
  ONLY_LEADS,
  TYPED,
} from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { placesOf } from "./entryPlaces";
import { drawnOf, FACTORY, TWO_STARTS } from "./testdata/factoryWorkflows";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import { hasBegun } from "./newExitDrafts";
import { NOTHING_CHOSEN, type StateExit } from "./stateExit";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(cleanup);

type Way = [from: number, on: string, keys: string, to: number, does?: string];
const steps = (does: string) =>
  does
    .split(" ")
    .filter(Boolean)
    .map((action) =>
      action === "send_key" ? { do: action, key: "Enter" } : { do: action },
    );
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
const ENDS = "stop_recording recognize post_process history insert send_key";
const STARTS = "start_recording";

/** ⌥ Space into "Off"; there the space bar tapped starts a recording and,
 * tapped again, ends it, back to "Off". */
const PLAN = made(
  [
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
    [2, "press", "alt+space", 3],
    [3, "release", "alt+space", 0],
    [2, "press", "space", 4, STARTS],
    [4, "release", "space", 5],
    [5, "press", "space", 6, ENDS],
    [6, "release", "space", 2],
  ],
  [[2, "Off"]],
);

let stored = NOTHING_YET;
let before = 0;
const show = async (workflow: Pretended) => {
  cleanup();
  setOsType("macos");
  stored = workflow;
  before = callsOf("editWorkflow").length;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("appendKeyOptions", async () => ["Enter", "Tab", "Escape"]);
  mockCommand("editWorkflow", async (_scope, edit) => {
    const was = stored;
    const { back } = edit as { back?: Pretended };
    const change = edit as unknown as WorkflowEdit;
    const next = back ?? editedBy(stored, change);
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
const edits = () => callsOf("editWorkflow").length - before;
/** The ways stored, by the states they leave; a box that leaves its end is a
 * new one in its place. */
const ways = () =>
  stored.exits
    .map(({ from, on, keys, to, steps }) =>
      [
        from,
        on,
        keys,
        to,
        ...(steps as { do: string }[]).map((s) => s.do),
      ].join(" "),
    )
    .sort((a, b) => parseInt(a) - parseInt(b));
const undo = async () => {
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  await settle();
};

const picture = () => screen.getByTestId("workflow-picture");
const field = () => within(screen.getByTestId("workflow-field"));
const title = () =>
  screen.getByTestId("workflow-field").getAttribute("aria-label");
const point = async (at: Element) => {
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const textOf = (part: Element) =>
  drawnTexts(part)
    .map((text) => text.textContent)
    .join(" ")
    .replace(/\s+/g, " ")
    .trim();
/** The box that says `event`, the `n`th of them, clicked. */
const openBox = async (event: string, n = 0) => {
  const all = [...picture().querySelectorAll("svg [data-box]")].filter((one) =>
    textOf(one).startsWith(event),
  );
  await point(all[n].querySelector("rect")!);
};
const openState = (name: string) =>
  point(
    [...picture().querySelectorAll("svg [data-state]")]
      .find((one) => one.textContent?.includes(name))!
      .querySelector("circle")!,
  );
const button = (name: string | RegExp) =>
  field().getByRole("button", { name }) as HTMLButtonElement;
const list = (name: string | RegExp) => field().getByRole("combobox", { name });
const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;
const pick = async (from: HTMLElement, option: string | RegExp) => {
  await press(from);
  const options = screen.getAllByRole("option");
  const found = options.find((one) =>
    typeof option === "string"
      ? labelOf(one) === option
      : option.test(labelOf(one)),
  );
  if (!found)
    throw new Error(`no ${option} among ${options.map(labelOf).join(", ")}`);
  if (found.getAttribute("aria-disabled") === "true")
    throw new Error(`${option} is grey: ${found.textContent}`);
  await press(found);
  await settle();
};
const event = () => list("Event").textContent;
const kept = () => field().getByTestId("workflow-kept").textContent;
const leadsTo = () => list("Leads to").textContent;
/** Whether the field's edge is dashed, as that of a box not added yet. */
const isDashed = () =>
  screen.getByTestId("workflow-field").className.includes("border-dashed");
/** The names on the list "+ Add an action", those that can be chosen. */
const add = async (action: string | RegExp) =>
  pick(inActions().getByRole("combobox", { name: ADD_ACTION }), action);
/** The × of the action that is called `name`. */
const removes = async (name: string) => {
  await press(
    [...actionsPart().querySelectorAll("li")]
      .find((row) => saidText(row).includes(name))!
      .querySelector("[data-removes]")!,
  );
  await settle();
};
/** The text the action asks for, typed and left. */
const saysText = async (text: string) => {
  const input = field().getByRole("textbox", { name: /text/i });
  await act(async () => {
    fireEvent.change(input, { target: { value: text } });
    fireEvent.blur(input);
  });
  await settle();
};
/** The key the action asks for, chosen from its list. */
const sends = async (key: string) => {
  const row = field().getByTestId("action-lacks").closest("li")!;
  await press(within(row as HTMLElement).getByRole("combobox"));
  await press(
    screen.getAllByRole("option").find((one) => saidText(one).includes(key))!,
  );
  await settle();
};
const optionNamed = async (from: HTMLElement, name: string) => {
  await press(from);
  const option = screen
    .getAllByRole("option")
    .find((one) => labelOf(one) === name)!;
  const says = {
    grey: option.getAttribute("aria-disabled") === "true",
    text: option.textContent ?? "",
  };
  await act(async () => {
    fireEvent.keyDown(from, { key: "Escape" });
  });
  return says;
};

/** ⌥ Space into "ON" and out of it, nothing else. */
const EMPTY = made(
  [
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
    [2, "press", "alt+space", 3],
    [3, "release", "alt+space", 0],
  ],
  [[2, "ON"]],
);

/** The same with a recording the space bar begins, which nothing ends yet. */
const HALF = made(
  [
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
    [2, "press", "alt+space", 3],
    [3, "release", "alt+space", 0],
    [2, "press", "space", 4, STARTS],
  ],
  [[2, "ON"]],
);

describe("a box is one entry", () => {
  test("hold to talk, box by box: each step stores what it says and nothing else", async () => {
    await show(EMPTY);
    const before = ways();
    /** What is stored beside what was there from the start. */
    const mine = () => ways().filter((way) => !before.includes(way));
    const START = "2 press space 4 start_recording";
    const others = () => before.every((way) => ways().includes(way));

    await openState("ON");
    await press(button("Add a Transition"));
    expect(title()).toBe("New transition from state 2 · ON");
    expect([kept(), isDashed()]).toEqual(["Not saved yet", true]);
    expect([event(), leadsTo()]).toEqual(["Choose…", "Choose…"]);
    await press(button("Choose Key"));
    await pressKeys("Space");
    await pick(list("Event"), "press down");
    await add("start text recording");
    expect(leadsTo()).toBe("Choose…");
    await pick(list("Leads to"), "a new state");
    expect(edits()).toBe(0);

    await press(button("Add"));
    await settle();
    expect([edits(), mine(), others()]).toEqual([1, [START], true]);
    expect(title()).toBe("“press Space” in state 2 · ON");
    expect([kept(), isDashed()]).toEqual([
      "Saved. Changes apply at once.",
      false,
    ]);

    await press(button("Add the Release"));
    expect(title()).toBe("New transition from state 4");
    expect([kept(), event(), leadsTo()]).toEqual([
      "Not saved yet",
      "let go",
      "Choose…",
    ]);
    expect(field().getByRole("group", { name: "Key: Space" })).toBeTruthy();
    expect(doesNow()).toBe(ONLY_LEADS);
    expect(edits()).toBe(1);

    await add(`finish text recording, post-process, insert, ${TYPED}`);
    await pick(list("Leads to"), /ON/);
    await press(button("Add"));
    await settle();
    expect(edits()).toBe(2);
    const end =
      "4 release space 2 stop_recording recognize post_process history insert append_typed";
    expect([mine(), others()]).toEqual([[START, end], true]);
    expect(title()).toBe("“release Space” in state 4");

    await press(button("Delete Transition"));
    await settle();
    expect([mine(), others()]).toEqual([[START], true]);
    // The state it was in says what is missing now, with the way to it.
    expect(title()).toBe("State 4");
    expect(button("Add the Release")).toBeTruthy();
    await press(button("Add the Release"));
    expect(doesNow()).toBe(ONLY_LEADS);
    expect(leadsTo()).toBe("Choose…");
  });

  test("the end built action by action, changed, taken away and built again: each click changes its box alone", async () => {
    await show(HALF);
    const before = ways();
    const mine = () => ways().filter((way) => !before.includes(way));
    const others = () => before.every((way) => ways().includes(way));
    const END = "4 release space 2 stop_recording recognize";
    await openBox("press Space");
    await press(button("Add the Release"));
    await add(/^finish text recording, .*History/);
    await add("post-process");
    await add("insert");
    await add("append a text");
    await saysText(" ");
    await pick(list("Leads to"), /ON/);
    expect(edits()).toBe(0);
    await press(button("Add"));
    await settle();
    expect([edits(), mine(), others()]).toEqual([
      1,
      [`${END} post_process history insert type_text append_typed`],
      true,
    ]);

    await removes("post-process");
    expect([edits(), mine(), others()]).toEqual([
      2,
      [`${END} history insert type_text append_typed`],
      true,
    ]);

    await add("press a key");
    expect(field().getByTestId("action-lacks").textContent).toBe(
      "Not saved yet: the key is missing.",
    );
    expect(edits()).toBe(2);
    await sends("⇥");
    expect([edits(), mine(), others()]).toEqual([
      3,
      [`${END} history insert type_text send_key append_typed`],
      true,
    ]);

    await press(button("Delete Transition"));
    await settle();
    expect([edits(), mine(), others()]).toEqual([4, [], true]);
    // The field that opens then leaves standing what the page says of it.
    expect(screen.getByTestId("workflow-message").textContent).toBe("Saved.");
    await press(button("Add the Release"));
    expect(doesNow()).toBe(ONLY_LEADS);
    await add(`finish text recording, insert, ${TYPED}`);
    await pick(list("Leads to"), /ON/);
    await press(button("Add"));
    await settle();
    expect([edits(), mine(), others()]).toEqual([
      5,
      [`${END} history insert append_typed`],
      true,
    ]);

    await openBox("press Space");
    await press(button(/^Change Key/));
    await pressKeys("F8");
    await settle();
    expect(edits()).toBe(6);
    const on = (key: string) => ways().filter((way) => way.includes(key));
    expect(on(" f8 ")).toEqual(["2 press f8 4 start_recording"]);
    expect(on(" space ")).toEqual([`${END} history insert append_typed`]);

    // The old release stands in the picture still, with all it does.
    await openBox("release Space");
    expect(field().getByTestId("box-runs").textContent).toContain(
      "F8 is down here, not Space.",
    );
    await press(button(/^Change Key/));
    await pressKeys("F8");
    await settle();
    expect(edits()).toBe(7);
    expect(on(" space ")).toEqual([]);
    expect(on(" f8 ")).toEqual([
      "2 press f8 4 start_recording",
      "4 release f8 2 stop_recording recognize history insert append_typed",
    ]);
  });

  test("the field shows the box that was clicked, not the other half of its tap", async () => {
    await show(PLAN);
    for (const [clicked, name, on, to, why] of [
      [
        "press ⌥ Space",
        "“press ⌥ Space” in rest (0)",
        "press down",
        "state 1",
        "there is already one for letting go of the key",
      ],
      [
        "release ⌥ Space",
        "“release ⌥ Space” in state 1",
        "let go",
        "state 2 · Off",
        "⌥ Space is already down here.",
      ],
    ]) {
      await openBox(clicked);
      expect([title(), event(), leadsTo()]).toEqual([name, on, to]);
      expect(screen.getAllByTestId("box-steps").length).toBe(1);
      const tap = await optionNamed(list("Event"), "tap");
      expect(tap.grey).toBe(true);
      expect(tap.text).toContain(why);
    }
    expect(edits()).toBe(0);
    expect(rawTextIn()).toEqual([]);
  });

  test("a box that is there leads to a new state at once: an empty one, and nothing else goes with it", async () => {
    await show(PLAN);
    const before = ways();
    await openBox("release ⌥ Space", 1);
    expect(leadsTo()).toMatch(/^rest/);
    await pick(list("Leads to"), "a new state");
    expect(edits()).toBe(1);
    const now = ways();
    expect(now.filter((way) => !before.includes(way)).length).toBe(1);
    expect(field().queryByRole("button", { name: "Add" }) === null).toBe(true);
    await press(button("Undo"));
    await settle();
    expect(ways()).toEqual(before);
  });

  /** PLAN with F9 where the recording runs, which ends it too, into a state
   * that is empty yet: whatever runs after the box fits there. */
  const withF9 = (does: unknown[]): Pretended => {
    const open = editedBy(PLAN, {
      op: "add_exit",
      from: { circle: 5 },
      on: "press",
      keys: "f9",
      to: { new: 0 },
      steps: does,
      like: null,
    });
    if (typeof open === "string") throw new Error(open);
    return open;
  };
  const said = () => screen.getByTestId("workflow-message").textContent;
  /** What is said below the form of a change. */
  const below = () =>
    field().queryByTestId("workflow-message")?.textContent || null;

  test("× takes the one action away, also where others need it, and added again the box is as before", async () => {
    await show(withF9(steps(ENDS)));
    const before = ways();
    const now = () => ways().filter((way) => !before.includes(way));
    await openBox("press F9");
    await removes("insert");
    expect(now()).toEqual([
      "5 press f9 7 stop_recording recognize post_process history send_key",
    ]);
    expect(said()).toBe("Saved.");
    await undo();
    expect(ways()).toEqual(before);
    // What no box shows is part of the end it belongs to.
    await removes("finish text recording");
    expect(now()).toEqual(["5 press f9 7 post_process insert send_key"]);
    expect(said()).toBe("Saved.");
    await add(/^finish text recording/);
    expect(ways()).toEqual(before);
    expect(edits()).toBe(4);
  });

  test("nothing below the form says “Saved.” while something in it lacks its key", async () => {
    await show(withF9(steps(ENDS)));
    await openBox("press F9");
    await removes("post-process");
    expect(below()).toBe("Saved.");
    await removes("↩↑");
    expect(edits()).toBe(2);
    expect(below()).toBe("Saved.");
    const kept = () => field().getByTestId("workflow-kept").textContent?.trim();
    expect(kept()).toBe("Saved. Changes apply at once.");
    await add("press a key");
    expect(kept()).toBe("");
    expect(field().getByTestId("action-lacks").textContent).toBe(
      "Not saved yet: the key is missing.",
    );
    expect(below()).toBe(null);
    // Another change is saved meanwhile; the action still isn't.
    await removes("insert");
    expect(field().getByTestId("action-lacks")).toBeTruthy();
    expect(below()).toBe(null);
  });

  test("the list of keys an action can press asks to choose in the page's own words", async () => {
    await show(withF9(steps("stop_recording recognize history insert")));
    await openBox("press F9");
    await add("press a key");
    const row = within(field().getByTestId("action-lacks").closest("li")!);
    expect(row.getByRole("combobox").textContent).toBe("Choose…");
  });

  test("Escape, which ends the recording of a key, can be chosen from the list of keys an action presses", async () => {
    await show(withF9(steps("stop_recording recognize history insert")));
    await openBox("press F9");
    await add("press a key");
    await sends("esc");
    const f9 = stored.exits.find(({ keys }) => keys === "f9")!;
    const sent = (f9.steps as { do: string; key?: string }[]).filter(
      (step) => step.do === "send_key",
    );
    expect(sent.map(({ key }) => key)).toEqual(["Escape"]);
  });

  test("the list has the keys the program can press on this computer, and one stored before stays in it", async () => {
    for (const [key, label, has] of [
      ["Tab", "⇥", false],
      ["Escape", "esc", true],
    ] as const) {
      const does = steps("stop_recording recognize history insert");
      await show(withF9([...does, { do: "send_key", key }]));
      // As under Wayland, which sends no Escape.
      mockCommand("appendKeyOptions", async () => ["Enter", "Tab"]);
      await openBox("press F9");
      await press(button(`• press a key: ${label}`));
      await press(list("press a key: Key"));
      const listed = screen.getAllByRole("option").map(labelOf);
      expect(listed.includes("⇥")).toBe(true);
      expect(listed.includes("esc")).toBe(has);
    }
  });

  test("once a box is deleted, the form of its state has Undo", async () => {
    await show(PLAN);
    const before = ways();
    await openBox("release ⌥ Space", 1);
    await press(button("Delete Transition"));
    await settle();
    expect(field().getByTestId("workflow-circle")).toBeTruthy();
    expect(ways().length).toBe(before.length - 1);
    await press(button("Undo"));
    await settle();
    expect(ways()).toEqual(before);
  });

  test("the page's head says when what is stored, and a key says what other apps no longer get", async () => {
    await show(PLAN);
    expect(document.body.textContent).toContain(
      "Changes are saved at once, a new transition only with “Add”.",
    );
    await openBox("press Space");
    expect(field().getByTestId("workflow-takes-letter").textContent).toBe(
      "While this state applies, “Space” doesn't reach other apps.",
    );
    // Its release takes nothing, nor does a key that types nothing.
    for (const event of ["release Space", "press ⌥ Space"]) {
      await openBox(event);
      expect(field().queryAllByTestId("workflow-takes-letter").length).toBe(0);
    }
  });

  test("another key goes for the press alone, and its title says so", async () => {
    await show(PLAN);
    await openBox("press Space");
    await press(button(/^Change Key/));
    await pressKeys("F8");
    await settle();
    expect(ways().filter((way) => way.includes(" f8 ")).length).toBe(1);
    expect(title()).toBe("“press F8” in state 2 · Off");
  });
});

test("an entry that stands at several places in the picture says so in its field", async () => {
  const drawn = await drawnOf(TWO_STARTS, "macos");
  const several = drawn.boxes.find(
    ({ k, on }) => on === "press" && placesOf(drawn, k).length > 1,
  )!;
  const once = drawn.boxes.find(
    ({ k, exits }) => exits.length > 0 && placesOf(drawn, k).length === 1,
  )!;
  const n = placesOf(drawn, several.k).length;
  await show(TWO_STARTS);
  const open = (k: number) =>
    point(picture().querySelector(`svg [data-box="${k}"] rect`)!);
  await open(once.k);
  expect(field().queryByTestId("box-same-entry") === null).toBe(true);
  await open(several.k);
  expect(field().getByTestId("box-same-entry").textContent).toBe(
    `The same transition stands in ${n} places in the diagram.`,
  );
});

test("“Add a Transition” in the list opens the new box itself, as at the state", async () => {
  await show(PLAN);
  await press(screen.getByText("As a List"));
  await press(
    within(screen.getByTestId("workflow-list")).getByRole("button", {
      name: "New transition from state 2 · Off",
    }),
  );
  expect(title()).toBe("New transition from state 2 · Off");
  expect([kept(), event(), leadsTo()]).toEqual([
    "Not saved yet",
    "Choose…",
    "Choose…",
  ]);
});

test("a command from outside into a new state adds that one entry, and the state is empty", async () => {
  await show(PLAN);
  const before = ways();
  await openState("Off");
  await press(button(/^Commands from/));
  await press(button("Add a Command"));
  await pick(list("Command"), "--toggle-transcription");
  await pick(list("Does"), /^only switch/);
  await pick(list("Where the new transition leads"), "a new state");
  await press(button("Add"));
  await settle();
  expect(edits()).toBe(1);
  expect(ways().filter((way) => !before.includes(way))).toEqual([
    "2 command toggle 7",
  ]);
});

test("actions added to a new box and taken away again leave nothing begun", () => {
  const begun = (part: Partial<StateExit>) =>
    hasBegun({ ...NOTHING_CHOSEN, ...part }, NOTHING_CHOSEN);
  expect([begun({}), begun({ own: [] })]).toEqual([false, false]);
  expect([begun({ own: [{ do: "insert" }] }), begun({ to: "0" })]).toEqual([
    true,
    true,
  ]);
});

describe("a new box", () => {
  const openNew = async () => {
    await show(PLAN);
    await openState("Off");
    await press(button("Add a Transition"));
  };

  test("a tap adds the press and the release, two boxes, and says so at the event", async () => {
    await openNew();
    await press(button("Choose Key"));
    await pressKeys("F9");
    const tap = await optionNamed(list("Event"), "tap");
    expect(tap.grey).toBe(false);
    expect(tap.text).toContain(
      "Without “Compact View” these are two transitions: press down and let go.",
    );
    await pick(list("Event"), "tap");
    await pick(list("Leads to"), /^rest/);
    await press(button("Add"));
    await settle();
    expect(ways().filter((way) => way.includes(" f9 "))).toEqual([
      "2 press f9 7",
      "7 release f9 0",
    ]);
    expect([title(), event()]).toEqual([
      "“press F9” in state 2 · Off",
      "press down",
    ]);
  });

  test("its actions move with the arrows before it is there, and it is added in that order", async () => {
    await show(PLAN);
    await openState("5");
    await press(button("Add a Transition"));
    await press(button("Choose Key"));
    await pressKeys("F9");
    await pick(list("Event"), "press down");
    await add("finish text recording, insert");
    await add("press a key");
    await sends("↩");
    const key = "press a key: ↩";
    const now = (...all: string[]) =>
      expect(doesNow()).toBe(["finish text recording", ...all].join(", "));
    now("insert", key);
    await press(button(`Move “${key}” up`));
    now(key, "insert");
    await press(button(`Move “${key}” down`));
    now("insert", key);
    await press(button("Move “insert” down"));
    now(key, "insert");
    await pick(list("Leads to"), "a new state");
    expect(edits()).toBe(0);
    await press(button("Add"));
    await settle();
    expect(edits()).toBe(1);
    expect(ways().filter((way) => way.includes(" f9 "))).toEqual([
      "5 press f9 7 stop_recording recognize history send_key insert",
    ]);
  });

  test("a key that is up can't be held there yet: grey, with why", async () => {
    await openNew();
    const hold = await optionNamed(list("Event"), "hold");
    expect(hold.grey).toBe(true);
    await press(button("Choose Key"));
    await pressKeys("F9");
    const held = await optionNamed(list("Event"), "hold");
    expect([held.grey, held.text.includes("isn't pressed here")]).toEqual([
      true,
      true,
    ]);
  });

  test("where a recording runs already, holding a key isn't said to record", async () => {
    await show(PLAN);
    await openState("5");
    await press(button("Add a Transition"));
    await press(button("Choose Key"));
    await pressKeys("F9");
    const hold = await optionNamed(list("Event"), "hold");
    expect(hold.grey).toBe(true);
    expect(hold.text).toContain(
      "The key isn't pressed here. It has to be pressed first.",
    );
    expect(hold.text).not.toContain("To record");
  });

  test("no text is proposed, also at a key that types a letter", async () => {
    await show(
      made([
        [0, "press", "f1", 1, STARTS],
        [1, "release", "f1", 2],
        [2, "press", "t", 3, "stop_recording recognize history insert"],
        [3, "release", "t", 0],
      ]),
    );
    await openBox("press T");
    await add("append a text");
    expect(field().getByTestId("action-lacks").textContent).toMatch(
      /^Not saved yet: the text is missing/,
    );
    expect(edits()).toBe(0);
  });

  test("an action without its key isn't left out: “Add” waits, and says what is missing", async () => {
    await show(HALF);
    await openBox("press Space");
    await press(button("Add the Release"));
    await add(`finish text recording, insert, ${TYPED}`);
    await pick(list("Leads to"), /ON/);
    expect(button("Add").disabled).toBe(false);
    await add("press a key");
    expect(button("Add").disabled).toBe(true);
    expect(field().getByTestId("workflow-action-lacks").textContent).toBe(
      "Not saved yet: the key is missing.",
    );
    expect(edits()).toBe(0);
  });

  test("key and event stay as chosen where they don't go together, and why is said", async () => {
    await show(HALF);
    await openBox("press Space");
    await press(button("Add the Release"));
    expect((await optionNamed(list("Event"), "press down")).grey).toBe(true);
    await pick(list("Leads to"), "a new state");
    expect(field().queryByTestId("event-cannot") === null).toBe(true);
    await press(button(/^Change Key/));
    await pressKeys("F9");
    expect([event(), leadsTo()]).toEqual(["let go", "a new state"]);
    expect(list("Key").textContent).toBe("F9");
    expect(field().getByTestId("event-cannot").textContent).toContain(
      "isn't pressed here",
    );
    expect(button("Add").disabled).toBe(true);
    expect(edits()).toBe(0);
  });
});
