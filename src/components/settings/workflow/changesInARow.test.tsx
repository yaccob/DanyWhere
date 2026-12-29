// DanyWhere: changes at one key one right after the other, through the real
// page, and what they say and keep. The program's side is `pretendCore.ts`.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { ADD_ACTION, doesNow, inActions, ONLY_LEADS } from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  viewOf,
  type Pretended,
  staysAfter,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(cleanup);

type Way = [from: number, on: string, keys: string, to: number, does?: string];
const adding = ([from, on, keys, to, does = ""]: Way): WorkflowEdit => ({
  op: "add_exit",
  from: { circle: from },
  on,
  keys,
  to: { circle: to },
  steps: does
    .split(" ")
    .filter(Boolean)
    .map((action) =>
      action === "send_key" ? { do: action, key: "Enter" } : { do: action },
    ),
  like: null,
});
const made = (ways: Way[]): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(adding),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};

const ENDS = "stop_recording recognize post_process history insert send_key";
/** ⌥ Space into state 2; there the space bar tapped starts a recording and,
 * tapped again, ends it. */
const THERE_TOO = "Change There Too";
const PLAN = made([
  [0, "press", "alt+space", 1],
  [1, "release", "alt+space", 2],
  [2, "press", "alt+space", 3],
  [3, "release", "alt+space", 0],
  [2, "press", "space", 4, "start_recording"],
  [4, "release", "space", 5],
  [5, "press", "space", 6, ENDS],
  [6, "release", "space", 2],
]);

let stored = NOTHING_YET;
/** How long the program takes to say what a change would leave. */
let thinks = 0;
const show = async (workflow: Pretended) => {
  setOsType("macos");
  stored = workflow;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) => {
    if (thinks) await new Promise((done) => setTimeout(done, thinks));
    return foreseenBy(stored, edit as unknown as WorkflowEdit);
  });
  mockCommand("editWorkflow", async (_scope, edit) => {
    if (thinks) await new Promise((done) => setTimeout(done, thinks));
    const was = stored;
    const next =
      (edit as { back?: Pretended }).back ??
      editedBy(stored, edit as unknown as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" as const },
      undo: { back: was } as never,
      stays: staysAfter(was, edit as unknown as WorkflowEdit),
    });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const waysOf = ({ exits }: Pretended) =>
  exits
    .map(({ from, on, keys, to, steps }) =>
      [
        from,
        on,
        keys,
        to,
        ...(steps as { do: string }[]).map((one) => one.do),
      ].join(" "),
    )
    .sort();
const ways = () => waysOf(stored);
const picture = () => screen.getByTestId("workflow-picture");
const field = () => within(screen.getByTestId("workflow-field"));
const point = async (at: Element) => {
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const openBox = async (event: string, n = 0) => {
  const all = [...picture().querySelectorAll("svg [data-box]")].filter((one) =>
    [...one.querySelectorAll("text")]
      .map((line) => line.textContent)
      .join(" ")
      .replace(/\s+/g, " ")
      .trim()
      .startsWith(event),
  );
  await point(all[n].querySelector("rect")!);
};
const openState = (number: number) =>
  point(
    [...picture().querySelectorAll("svg [data-state]")]
      .find((one) => one.textContent?.trim() === String(number))!
      .querySelector("circle")!,
  );
const button = (name: string | RegExp) => field().getByRole("button", { name });
const list = (name: string | RegExp) => field().getByRole("combobox", { name });
const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;
const pick = async (from: HTMLElement, option: RegExp) => {
  await press(from);
  const all = screen.getAllByRole("option");
  await press(all.find((each) => option.test(labelOf(each)))!);
  await settle();
};
/** The form of a new box in the state `number`, which is empty. */
const newBox = async (number: number) => {
  await openState(number);
  await press(button("Add a Box"));
};
/** Has the box that is open do `action` too. */
const act1 = (action: RegExp, half?: "press" | "release") =>
  pick(inActions(half).getByRole("combobox", { name: ADD_ACTION }), action);
const chooseKey = async (key: string) => {
  await press(button("Choose Key"));
  await pressKeys(key);
};
/** Another key for the box that is open. */
const changeKeyTo = async (key: string) => {
  await press(
    field()
      .getAllByRole("button")
      .find((one) => one.textContent === "Change Key (Press and Release)")!,
  );
  await pressKeys(key);
  await settle();
};
const undo = async () => {
  await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  await settle();
};
const later = (ms: number) =>
  act(async () => {
    await new Promise((done) => setTimeout(done, ms));
  });
const endNow = () =>
  (
    stored.exits.find(({ from, on }) => from === 5 && on === "press")!
      .steps as { do: string }[]
  ).map((one) => one.do);

test("actions taken away one right after the other all stay away", async () => {
  thinks = 40;
  try {
    await show(PLAN);
    await openBox("press Space", 1);
    const all = ["post-process", "Enter"].map((name) =>
      button(`Remove “${name}”`),
    );
    await act(async () => {
      for (const one of all) {
        fireEvent.click(one);
        await new Promise((done) => setTimeout(done, 10));
      }
    });
    // The second goes once the page has read what the first left.
    for (let i = 0; i < 100 && endNow().length > 4; i++) await later(50);
    expect(endNow()).toEqual([
      "stop_recording",
      "recognize",
      "history",
      "insert",
    ]);
    await undo();
    await later(100);
    expect(endNow()).toContain("send_key");
    expect(endNow()).not.toContain("post_process");
    await undo();
    await later(100);
    expect(ways()).toEqual(waysOf(PLAN));
  } finally {
    thinks = 0;
  }
});

test("another target and back, an action less, and Undo step by step gives each state of before", async () => {
  await show(PLAN);
  const states = [ways()];
  await openBox("release Space", 1);
  for (const step of [
    () => pick(list("Leads to"), /^rest/),
    () => pick(list("Leads to"), /^state 2/),
    async () => {
      await openBox("press Space", 1);
      await press(button("Remove “Enter”"));
    },
    async () => {
      await openBox("release Space", 1);
      await pick(list("Leads to"), /^rest/);
    },
  ]) {
    await step();
    await later(50);
    states.push(ways());
  }
  expect(states[2]).toEqual(states[0]);
  expect(new Set(states.map((each) => each.join())).size).toBe(4);
  for (const was of states.slice(0, -1).reverse()) {
    await undo();
    expect(ways()).toEqual(was);
  }
});

test("what a new key is to do at its release is there again with the event it was chosen for, and doesn't go in with a press alone", async () => {
  await show(PLAN);
  await newBox(2);
  await chooseKey("F9");
  await pick(list("Event"), /^tap$/);
  await act1(/^start text recording$/, "press");
  await act1(/^discard text recording$/, "release");
  await pick(list("Event"), /^press down$/);
  expect(doesNow()).toBe("start text recording");
  await pick(list("Event"), /^tap$/);
  expect([doesNow("press"), doesNow("release")]).toEqual([
    "start text recording",
    "discard text recording",
  ]);
  await pick(list("Event"), /^press down$/);
  await pick(list("Leads to"), /^a new state$/);
  await press(button("Add"));
  await settle();
  expect(ways().filter((way) => way.includes("f9"))).toEqual([
    "2 press f9 7 start_recording",
  ]);
  // Nothing of it is proposed for the release either.
  await press(button("Add the Release"));
  expect(doesNow()).toBe(ONLY_LEADS);
});

test("another key goes to the box one clicked alone; the page says where the old one stays, and one press takes it there too", async () => {
  await show(PLAN);
  await openBox("press Space", 1);
  await press(button(/^Change Key/));
  await pressKeys("F8");
  await settle();
  const on = (way: string) => ways().filter((one) => one.includes(way)).length;
  const pressed = () => [on("press f8"), on("press space")];
  expect(pressed()).toEqual([1, 1]);
  expect([on("release f8"), on("release space")]).toEqual([1, 1]);
  const said = () => screen.getByTestId("workflow-message").textContent;
  expect(said()).toBe("Saved. Space stays on 1 other box.");
  expect(rawTextIn()).toEqual([]);
  await press(screen.getByRole("button", { name: THERE_TOO }));
  await settle();
  expect([...pressed(), on("release space")]).toEqual([2, 0, 0]);
  expect(said()).toBe("Saved.");
  expect(screen.queryByRole("button", { name: THERE_TOO }) === null).toBe(true);
  // Each of the two is one step for Undo.
  await undo();
  expect(pressed()).toEqual([1, 1]);
  await undo();
  expect(pressed()).toEqual([0, 2]);
});

test("a key that is nowhere else is said to stay nowhere", async () => {
  await show(
    made([
      [0, "press", "f9", 1],
      [1, "release", "f9", 2],
      [2, "press", "f8", 3],
      [3, "release", "f8", 0],
    ]),
  );
  await openBox("press F9");
  await press(button(/^Change Key/));
  await pressKeys("F7");
  await settle();
  expect(ways().filter((way) => way.includes("f7")).length).toBe(2);
  expect(screen.getByTestId("workflow-message").textContent).toBe("Saved.");
  expect(screen.queryByRole("button", { name: THERE_TOO }) === null).toBe(true);
});

test("a key led where no key leads out of any more: said before, done with a button alone, and Undo brings it back", async () => {
  // F6 leads on in the recording to the one state where a key ends it.
  const plan = made([
    [0, "press", "f5", 1, "start_recording"],
    [1, "release", "f5", 2],
    [2, "press", "f6", 3],
    [3, "release", "f6", 4],
    [4, "press", "f7", 5, ENDS],
    [5, "release", "f7", 0],
  ]);
  await show(plan);
  await openBox("release F6");
  await pick(list("Leads to"), /^state 2/);
  const asks = screen.getByTestId("box-asked-first");
  expect(ways()).toEqual(waysOf(plan));
  const lead = within(asks).getByRole("button");
  expect(lead.textContent).toContain("Lead to state 2; This Goes with It: ");
  expect(lead.textContent).toContain("state 4 (tap F7)");
  // The recording has no end in state 2 then, which is said before too.
  expect(
    within(asks).getByTestId("action-leaves-no-end").textContent,
  ).toContain("state 2");
  await press(lead);
  await settle();
  expect(ways()).toContain("3 release f6 2");
  await undo();
  expect(ways()).toEqual(waysOf(plan));
});

test("a key held to talk leads where one chose, back to where it was pressed or to rest, and nowhere by itself", async () => {
  const dead = made([
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
  ]);
  for (const [plan, state, name, stays] of [
    [PLAN, 2, "state 2", "7 release f9 2"],
    [PLAN, 0, "rest (0)", "7 release f9 0"],
    [dead, 2, "state 2", "3 release f9 2"],
  ] as const) {
    cleanup();
    await show(plan);
    await newBox(state);
    await chooseKey("F9");
    await pick(list("Event"), /^tap$/);
    await act1(/^start text recording$/, "press");
    await act1(/^finish text recording, insert$/, "release");
    expect(list("Leads to").textContent).toBe("Choose…");
    expect((button("Add") as HTMLButtonElement).disabled).toBe(true);
    await pick(
      list("Leads to"),
      new RegExp(`^${name.replace(/[()]/g, "\\$&")}`),
    );
    expect(list("Leads to").textContent).toBe(name);
    await press(button("Add"));
    await settle();
    const own = ways().filter((way) => way.includes("f9"));
    expect(own.length).toBe(2);
    expect(own[1]).toStartWith(stays);
  }
});

test("a text to append is open with the focus as it is chosen, and empty, on a letter's key too", async () => {
  const text = () =>
    field().getByRole("textbox", { name: "Text" }) as HTMLInputElement;
  // Not even the letter of the key itself is filled in.
  await show(PLAN);
  await newBox(5);
  await chooseKey("KeyT");
  await pick(list("Event"), /^tap$/);
  await act1(/^finish text recording, insert$/, "press");
  await act1(/^append a text/, "press");
  expect(text().value).toBe("");
  expect(field().getByTestId("workflow-action-lacks").textContent).toBe(
    "Not saved yet: the text is missing.",
  );
  expect(document.activeElement === text()).toBe(true);
  // On another key nothing is there before one types, and nothing stored.
  cleanup();
  await show(PLAN);
  await openBox("press Space", 1);
  const was = ways();
  await pick(
    inActions("press").getByRole("combobox", { name: ADD_ACTION }),
    /^append a text/,
  );
  expect(document.activeElement === text()).toBe(true);
  expect(text().value).toBe("");
  expect(ways()).toEqual(was);
  await act(async () => {
    fireEvent.change(text(), { target: { value: "!" } });
    text().blur();
  });
  await settle();
  expect(endNow().slice(-2)).toEqual(["send_key", "type_text"]);
  expect(JSON.stringify(stored.exits)).toContain('"text":"!"');
  // Begun and left without a text, it is gone with its ×.
  await pick(
    inActions("press").getByRole("combobox", { name: ADD_ACTION }),
    /^append a text/,
  );
  await press(button("Remove “append a text”"));
  expect(endNow().filter((step) => step === "type_text").length).toBe(1);
  // In a new box on a key that isn't a letter it waits for the text, and with
  // it "Add".
  cleanup();
  await show(PLAN);
  await newBox(5);
  await chooseKey("F9");
  await pick(list("Event"), /^tap$/);
  await act1(/^finish text recording, insert$/, "press");
  await pick(list("Leads to"), /^a new state$/);
  const add = () => button("Add") as HTMLButtonElement;
  expect(add().disabled).toBe(false);
  await act1(/^append a text/, "press");
  expect(text().value).toBe("");
  expect(add().disabled).toBe(true);
  expect(field().getByTestId("workflow-action-lacks").textContent).toBe(
    "Not saved yet: the text is missing.",
  );
  await act(async () => {
    fireEvent.change(text(), { target: { value: "?" } });
    text().blur();
  });
  await settle();
  expect(add().disabled).toBe(false);
  expect(ways()).toEqual(was);
});

test("led into a new state, that state is empty and the one it led to, empty too, goes without a question; the lists begin with rest and a new state", async () => {
  // As the user's: the release leads to a state without a key.
  const plan = made([
    [0, "press", "alt+space", 1],
    [1, "release", "alt+space", 2],
    [2, "press", "space", 3],
    [3, "release", "space", 4],
  ]);
  const firstTwo = async () => {
    await press(list("Leads to"));
    const first = screen.getAllByRole("option").slice(0, 2).map(labelOf);
    await press(list("Leads to"));
    return first;
  };
  await show(plan);
  await openBox("release Space");
  expect(await firstTwo()).toEqual(["rest (0)", "a new state"]);
  await pick(list("Leads to"), /^a new state/);
  await settle();
  expect(screen.queryByTestId("box-asked-first") === null).toBe(true);
  // One box changed, and none came along.
  expect(ways()).toEqual([
    ...waysOf(plan).filter((way) => !way.startsWith("3 ")),
    "3 release space 5",
  ]);
  await undo();
  expect(ways()).toEqual(waysOf(plan));
  // The same list in a new box.
  await newBox(2);
  expect(await firstTwo()).toEqual(["rest (0)", "a new state"]);
});

test("a box that leaves its key down can't lead to rest, neither from the list nor in the picture, and says why", async () => {
  const plan: Pretended = { ...PLAN, complete: true };
  await show(plan);
  // The second leads there already, by the state that waits for its key.
  for (const [n, leads] of ["state 1", "state 3"].entries()) {
    await openBox("press ⌥ Space", n);
    expect(list("Leads to").textContent).toContain(leads);
    await press(list("Leads to"));
    const [rest, anew] = screen.getAllByRole("option");
    expect([rest, anew].map(labelOf)).toEqual(["rest (0)", "a new state"]);
    expect(rest.getAttribute("aria-disabled")).toBe("true");
    expect(rest.textContent).toContain(
      "Rest begins only once ⌥ Space is let go of too.",
    );
    expect(anew.getAttribute("aria-disabled")).toBe(null);
    await press(rest);
    await settle();
    await press(list("Leads to"));
    expect(ways()).toEqual(waysOf(plan));
    await press(button("Choose in the Picture"));
    await openState(0);
    expect(ways()).toEqual(waysOf(plan));
    expect(list("Leads to").textContent).toContain(leads);
    expect(field().getByTestId("workflow-impossible").textContent).toContain(
      "Rest begins only once ⌥ Space is let go of too.",
    );
    expect(rawTextIn()).toEqual([]);
  }
  // What it offers instead: a new state, which is empty.
  await press(button("Lead to a New State"));
  await settle();
  const { to } = stored.exits.find(
    ({ from, on, keys }) => from === 2 && on === "press" && keys !== "space",
  )!;
  expect([0, 3].includes(to)).toBe(false);
  expect(stored.exits.some(({ from }) => from === to)).toBe(false);
  await undo();
  expect(ways()).toEqual(waysOf(plan));
  await openBox("press ⌥ Space", 1);
  // All else of it changes as before.
  await changeKeyTo("F9");
  expect(ways()).toEqual(
    waysOf(plan).map((way) =>
      way
        .replace("2 press alt+space", "2 press f9")
        .replace("3 release alt+space", "3 release f9"),
    ),
  );
  // With its key up again a box leads there as before.
  await openBox("release Space", 1);
  await pick(list("Leads to"), /^rest/);
  expect(ways()).toContain("6 release space 0");
});

/** F8 held records; in the state it leads to pressing F8 is stored too, which
 * can't happen while F8 is down there. */
const WITH_UNSEEN = ((): Pretended => {
  const plan = made([
    [0, "press", "f8", 1, "start_recording"],
    [1, "release", "f8", 2, "stop_recording recognize history insert"],
    [2, "press", "f7", 3],
    [3, "release", "f7", 0],
  ]);
  const unseen = {
    ...plan.exits[0],
    id: "unseen",
    from: 1,
    to: 0,
    steps: [{ do: "discard_recording" }],
  };
  return { ...plan, complete: true, exits: [...plan.exits, unseen] };
})();

test("a key that can't change for a press stored where it is down names that press and its state, and changes once it is removed there", async () => {
  await show(WITH_UNSEEN);
  for (const box of ["press F8", "release F8"]) {
    await openBox(box);
    await changeKeyTo("F9");
    expect(ways()).toEqual(waysOf(WITH_UNSEEN));
    expect(document.body.textContent).toContain(
      "Not changed: “press F8” is still saved in state 1. The diagram doesn't show it because it could never happen until now. With the new key it could, and it would lead to rest while a key is still down. Open state 1 and remove it there.",
    );
    expect(rawTextIn()).toEqual([]);
  }
  await openState(1);
  await press(button("Remove “press F8”"));
  await settle();
  await openBox("press F8");
  await changeKeyTo("F9");
  expect(ways()).toEqual(
    waysOf(WITH_UNSEEN)
      .filter((way) => !way.startsWith("1 press"))
      .map((way) => way.replace("f8", "f9")),
  );
});

test("without such a press the key that would be down at rest is named", async () => {
  await show({ ...PLAN, complete: true });
  mockCommand("editWorkflow", async () => err("rest-with-key-down:f9"));
  await openBox("press ⌥ Space");
  await changeKeyTo("F9");
  expect(document.body.textContent).toContain(
    "Not saved: rest begins only once F9 is let go of.",
  );
});

test("the last action of an end taken away leaves that box itself, with its own rule for the pieces", async () => {
  const plan = made([
    [0, "press", "space", 1, "start_recording"],
    [1, "release", "space", 2],
    [2, "press", "space", 3, "stop_recording recognize history insert"],
    [3, "release", "space", 0],
  ]);
  const pieces = { into_text: false } as never;
  const exits = plan.exits.map((exit) =>
    exit.end === null ? exit : { ...exit, pieces },
  );
  const end = exits.find((exit) => exit.end !== null)!;
  await show({ ...plan, complete: true, exits });
  await openBox("press Space", 1);
  await press(button("Remove “finish text recording”"));
  await settle();
  await press(button(/ and Lead to a New State/));
  await settle();
  const now = stored.exits.find(({ from, on }) => from === 2 && on === "press");
  expect([now?.id, now?.steps, now?.pieces]).toEqual([end.id, [], pieces]);
  expect(ways()).not.toContain("2 press space 3");
});
