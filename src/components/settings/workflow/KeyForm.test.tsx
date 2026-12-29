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
import { settingsWith } from "@/test/fixtures";
import {
  actionsPart,
  ADD_ACTION,
  doesNow,
  inActions,
  ONLY_LEADS,
} from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { placesOf } from "./entryPlaces";
import { drawnOf, FACTORY, TWO_STARTS } from "./testdata/factoryWorkflows";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  toldOf,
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
  mockCommand("appendKeyOptions", async () => ["enter", "tab"]);
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
  mockCommand("editWorkflow", async (_scope, edit) => {
    const was = stored;
    const { back } = edit as { back?: Pretended };
    const change = edit as unknown as WorkflowEdit;
    const next = back ?? editedBy(stored, change);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: back ? { kind: "changed" as const } : toldOf(was, next, change),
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
  [...part.querySelectorAll("text")]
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
      .find((row) => row.textContent?.includes(name))!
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
    screen
      .getAllByRole("option")
      .find((one) => one.textContent?.includes(key))!,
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
    await press(button("Add a Box"));
    expect(title()).toBe("New box in state 2 · ON");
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
    expect(field().getByTestId("box-no-end").textContent).toContain(
      "An end is missing in state 4.",
    );

    await press(button("Add the Release"));
    expect(title()).toBe("New box in state 4");
    expect([kept(), event(), leadsTo()]).toEqual([
      "Not saved yet",
      "let go",
      "Choose…",
    ]);
    expect(field().getByText("Key: Space")).toBeTruthy();
    expect(doesNow()).toBe(ONLY_LEADS);
    expect(edits()).toBe(1);

    await add("finish text recording, post-process, insert");
    await pick(list("Leads to"), /ON/);
    await press(button("Add"));
    await settle();
    expect(edits()).toBe(2);
    const end =
      "4 release space 2 stop_recording recognize post_process history insert";
    expect([mine(), others()]).toEqual([[START, end], true]);
    expect(title()).toBe("“release Space” in state 4");
    expect(field().queryByTestId("box-no-end") === null).toBe(true);

    await press(button("Delete Box"));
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
      [`${END} post_process history insert type_text`],
      true,
    ]);

    await removes("post-process");
    expect([edits(), mine(), others()]).toEqual([
      2,
      [`${END} history insert type_text`],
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
      [`${END} history insert type_text send_key`],
      true,
    ]);

    await press(button("Delete Box"));
    await settle();
    expect([edits(), mine(), others()]).toEqual([4, [], true]);
    // The field that opens then leaves standing what the page says of it.
    expect(screen.getByTestId("workflow-message").textContent).toBe("Saved.");
    await press(button("Add the Release"));
    expect(doesNow()).toBe(ONLY_LEADS);
    await add("finish text recording, insert");
    await pick(list("Leads to"), /ON/);
    await press(button("Add"));
    await settle();
    expect([edits(), mine(), others()]).toEqual([
      5,
      [`${END} history insert`],
      true,
    ]);

    await openBox("press Space");
    await press(button(/^Change Key \(Press and Release\)/));
    await pressKeys("F8");
    await settle();
    expect(edits()).toBe(6);
    expect(ways().filter((way) => way.includes(" f8 "))).toEqual([
      "2 press f8 4 start_recording",
      "4 release f8 2 stop_recording recognize history insert",
    ]);
    expect(ways().filter((way) => way.includes(" space "))).toEqual([]);
  });

  test("the field shows the box that was clicked, not the other half of its tap", async () => {
    await show(PLAN);
    for (const [clicked, name, on, to] of [
      ["press ⌥ Space", "“press ⌥ Space” in rest (0)", "press down", "state 1"],
      [
        "release ⌥ Space",
        "“release ⌥ Space” in state 1",
        "let go",
        "state 2 · Off",
      ],
    ]) {
      await openBox(clicked);
      expect([title(), event(), leadsTo()]).toEqual([name, on, to]);
      expect(screen.getAllByTestId("box-steps").length).toBe(1);
      const tap = await optionNamed(list("Event"), "tap");
      expect(tap.grey).toBe(true);
      expect(tap.text).toContain("These are two boxes");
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
  const notChanged = () => within(field().getByTestId("action-not-changed"));

  test("an action others can't run without stays until the button that says so is pressed, and Undo brings all back", async () => {
    await show(withF9(steps(ENDS)));
    const before = ways();
    await openBox("press F9");
    await removes("finish text recording");
    expect(edits()).toBe(0);
    expect(notChanged().getByRole("status").textContent).toBe(
      "Not changed: Without “finish text recording”, these actions can't run: “post-process”, “insert”, and “Enter”.",
    );
    await press(notChanged().getByRole("button", { name: "Remove All 4" }));
    await settle();
    expect(edits()).toBe(1);
    expect(ways().filter((way) => !before.includes(way))).toEqual([
      "5 press f9 7",
    ]);
    expect(said()).toBe(
      "Saved. Gone with it: “post-process”, “insert”, and “Enter”. Undo brings it back.",
    );
    await undo();
    expect(ways()).toEqual(before);
    // One that goes alone goes at once.
    await removes("post-process");
    expect(edits()).toBe(3);
    expect(said()).toBe("Saved.");
  });

  test("nothing below the form says “Saved.” while something in it isn't changed or lacks its key", async () => {
    await show(withF9(steps(ENDS)));
    await openBox("press F9");
    await removes("post-process");
    expect(below()).toBe("Saved.");
    await removes("finish text recording");
    expect(notChanged()).toBeTruthy();
    expect(below()).toBe(null);
    await act(async () => {
      fireEvent.keyDown(window, { key: "Escape" });
    });
    await settle();
    expect(field().queryByTestId("action-not-changed") === null).toBe(true);
    // Nothing was saved by leaving it.
    expect(below()).toBe(null);
    await removes("Enter↑");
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

  test("a text to append stands in single marks where its action stands in quotation marks", async () => {
    await show(
      withF9([
        ...steps("stop_recording recognize history insert"),
        { do: "type_text", text: "Regards" },
      ]),
    );
    await openBox("press F9");
    await removes("finish text recording");
    const why = notChanged().getByRole("status").textContent!;
    expect(why).toContain("‘Regards’");
    expect(why).not.toMatch(/“[^”]*“/);
  });

  test("an empty state goes without a question once its box leads elsewhere, and is named; one with a name is asked for", async () => {
    await show(PLAN);
    const before = ways();
    await openBox("release ⌥ Space", 1);
    await pick(list("Leads to"), "a new state");
    await pick(list("Leads to"), /^rest/);
    expect(field().queryByTestId("box-asked-first") === null).toBe(true);
    expect(edits()).toBe(2);
    expect(ways()).toEqual(before);
    expect(below()).toMatch(
      /^Saved\. Gone with it: state \d+ \(empty\)\. Undo brings it back\.$/,
    );
    cleanup();

    const { id } = PLAN.exits.filter(
      ({ on, keys }) => on === "release" && keys === "alt+space",
    )[1];
    const named = editedBy(PLAN, {
      op: "several",
      edits: [
        { op: "set_target", exit: id, to: { new: 0 } },
        { op: "set_circle_name", circle: { new: 0 }, name: "Mine" },
      ],
    });
    if (typeof named === "string") throw new Error(named);
    await show(named);
    await openBox("release ⌥ Space", 1);
    await pick(list("Leads to"), /^rest/);
    expect(field().getByTestId("box-asked-first")).toBeTruthy();
    expect(edits()).toBe(0);
  });

  test("once a box is deleted, the form of its state has Undo", async () => {
    await show(PLAN);
    const before = ways();
    await openBox("release ⌥ Space", 1);
    await press(button("Delete Box"));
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
      "Changes are saved at once, a new box only with “Add”.",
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

  test("a target with which a part of the workflow would go changes nothing before one says so", async () => {
    await show(PLAN);
    const before = ways();
    await openBox("press Space");
    await pick(list("Leads to"), "a new state");
    expect([edits(), leadsTo()]).toEqual([0, "state 4"]);
    const asked = () => within(field().getByTestId("box-asked-first"));
    expect(
      asked().getByText(
        "Not changed yet: No key leads to a part of the workflow afterwards.",
      ),
    ).toBeTruthy();
    const lead = asked().getByRole("button") as HTMLButtonElement;
    expect(lead.textContent).toMatch(
      /^Lead to a New State; This Goes with It: state 4 .*state 5 .*state 6/,
    );
    await press(lead);
    await settle();
    expect(edits()).toBe(1);
    expect(ways().filter((way) => way.startsWith("2 press space"))).toEqual([
      "2 press space 7 start_recording",
    ]);
    expect(ways().length).toBe(before.length - 3);
    expect(field().queryByTestId("box-asked-first") === null).toBe(true);
    await undo();
    expect(ways()).toEqual(before);
  });

  test("an event with which another box could never happen changes nothing before one says so", async () => {
    await show(
      made([
        [0, "press", "space", 1],
        [1, "time", "space", 2, STARTS],
        [2, "release", "space", 0, ENDS],
      ]),
    );
    const before = ways();
    await openBox("hold");
    await pick(list("Event"), "let go");
    expect([edits(), ways()]).toEqual([0, before]);
    // Nothing would end the recording then: said before too.
    expect(field().getByTestId("action-leaves-no-end").textContent).toContain(
      "After “Event: let go” no key ends the recording in state 2.",
    );
    const change = within(field().getByTestId("box-asked-first")).getByRole(
      "button",
    );
    expect(change.textContent).toMatch(
      /^Event: let go; This Goes with It: .*release Space/,
    );
    await press(change);
    await settle();
    expect([edits(), ways()]).toEqual([
      1,
      ["0 press space 1", "1 release space 2 start_recording"],
    ]);
    await undo();
    expect(ways()).toEqual(before);
  });

  test("a target in which the recording runs on: one button takes the end's actions away and leads there", async () => {
    await show(PLAN);
    const before = ways();
    await openBox("press Space", 1);
    expect(leadsTo()).toMatch(/^state 6/);
    await pick(list("Leads to"), /^state 4/);
    expect(edits()).toBe(0);
    const asked = within(field().getByTestId("box-asked-first"));
    expect(asked.getByTestId("workflow-misfit").textContent).toContain(
      "A recording runs in state 4, but not after these actions.",
    );
    const lead = asked.getByRole("button") as HTMLButtonElement;
    expect(lead.textContent).toMatch(
      /^Remove “finish text recording”, “post-process”, “insert”,? and “Enter” and Lead to state 4; This Goes with It: state 6/,
    );
    await press(lead);
    await settle();
    expect(edits()).toBe(1);
    expect(ways()).toContain("5 press space 4");
    expect(rawTextIn()).toEqual([]);
    await undo();
    expect(ways()).toEqual(before);
  });

  test("the end of a recording can't go alone where the box leads out of it: one button names all that goes", async () => {
    await show(PLAN);
    const before = ways();
    await openBox("press Space", 1);
    await removes("finish text recording");
    expect([edits(), ways()]).toEqual([0, before]);
    const said = within(field().getByTestId("action-not-changed"));
    expect(
      said.getByText(
        "Not changed: The box leads to state 6, and no recording runs there. Choose another target first.",
      ),
    ).toBeTruthy();
    const remove = said.getByRole("button") as HTMLButtonElement;
    expect(remove.textContent).toMatch(
      /^Remove with “post-process”, “insert”,? and “Enter” and Lead to a New State; This Goes with It: state 6/,
    );
    await press(remove);
    await settle();
    expect(edits()).toBe(1);
    expect(ways()).toContain("5 press space 7");
    await undo();
    expect(ways()).toEqual(before);
  });

  test("another key goes for the press and the release, and the button says so", async () => {
    await show(PLAN);
    await openBox("press Space");
    await press(button(/^Change Key \(Press and Release\)/));
    await pressKeys("F8");
    await settle();
    expect(ways().filter((way) => way.includes(" f8 ")).length).toBe(2);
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
    `The same entry stands in ${n} places in the picture.`,
  );
});

test("“Add a Box” in the list opens the new box itself, as at the state", async () => {
  await show(PLAN);
  await press(screen.getByText("As a List"));
  await press(
    within(screen.getByTestId("workflow-list")).getByRole("button", {
      name: "New box in state 2 · Off",
    }),
  );
  expect(title()).toBe("New box in state 2 · Off");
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
  await pick(list("Where the new exit leads"), "a new state");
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
  expect([begun({}), begun({ own: [], late: [] })]).toEqual([false, false]);
  expect([begun({ own: [{ do: "insert" }] }), begun({ to: "0" })]).toEqual([
    true,
    true,
  ]);
});

describe("a new box", () => {
  const openNew = async () => {
    await show(PLAN);
    await openState("Off");
    await press(button("Add a Box"));
  };

  test("a tap adds the press and the release, two boxes, and says so at the event", async () => {
    await openNew();
    await press(button("Choose Key"));
    await pressKeys("F9");
    const tap = await optionNamed(list("Event"), "tap");
    expect(tap.grey).toBe(false);
    expect(tap.text).toContain("These are two boxes: press down and let go.");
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
    await press(button("Add a Box"));
    await press(button("Choose Key"));
    await pressKeys("F9");
    await pick(list("Event"), "press down");
    await add("finish text recording, insert");
    await add("press a key");
    await sends("↩");
    const key = doesNow().split(", ").pop()!;
    expect(doesNow()).toBe(`finish text recording, insert, ${key}`);
    await press(button(`Move “${key}” up`));
    expect(doesNow()).toBe(`finish text recording, ${key}, insert`);
    await press(button(`Move “${key}” down`));
    expect(doesNow()).toBe(`finish text recording, insert, ${key}`);
    await press(button("Move “insert” down"));
    expect(doesNow()).toBe(`finish text recording, ${key}, insert`);
    await pick(list("Leads to"), "a new state");
    expect(edits()).toBe(0);
    await press(button("Add"));
    await settle();
    expect(edits()).toBe(1);
    expect(ways().filter((way) => way.includes(" f9 "))).toEqual([
      "5 press f9 7 stop_recording recognize history send_key insert",
    ]);
  });

  test("a key that is up can't be held there yet: grey, with the two boxes that do it", async () => {
    await openNew();
    const hold = await optionNamed(list("Event"), "hold");
    expect(hold.grey).toBe(true);
    await press(button("Choose Key"));
    await pressKeys("F9");
    const held = await optionNamed(list("Event"), "hold");
    expect([held.grey, held.text.includes("isn't pressed here yet")]).toEqual([
      true,
      true,
    ]);
  });

  test("where a recording runs already, holding a key isn't said to start one", async () => {
    await show(PLAN);
    await openState("5");
    await press(button("Add a Box"));
    await press(button("Choose Key"));
    await pressKeys("F9");
    const hold = await optionNamed(list("Event"), "hold");
    expect(hold.grey).toBe(true);
    expect(hold.text).toContain(
      "A recording is already running here, so holding the key starts none.",
    );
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
    await add("finish text recording, insert");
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

  test("a state chosen in the picture never replaces the actions: it says why it doesn't fit", async () => {
    await openNew();
    await press(button("Choose Key"));
    await pressKeys("F9");
    await pick(list("Event"), "tap");
    await press(button("Choose in the Picture"));
    await point(
      [...picture().querySelectorAll("svg [data-state]")]
        .find((one) => textOf(one).startsWith("5"))!
        .querySelector("circle")!,
    );
    expect(leadsTo()).toMatch(/^state 5/);
    expect(field().getByTestId("workflow-misfit")).toBeTruthy();
    expect(button("Add").disabled).toBe(true);
    await pick(
      inActions("press").getByRole("combobox", { name: ADD_ACTION }),
      "start text recording",
    );
    expect(field().queryByTestId("workflow-misfit") === null).toBe(true);
    expect(button("Add").disabled).toBe(false);
    expect(edits()).toBe(0);
  });
});
