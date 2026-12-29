// DanyWhere: where three people who had never seen the page stumbled over the
// one form for a key (2026-12-29), through the real page. The program's side is
// `pretendCore.ts`.
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  setDefaultTimeout,
  test,
} from "bun:test";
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
import { ADD_ACTION, doesNow, inActions, LEADS } from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(cleanup);

type Way = [from: number, on: string, keys: string, to: number, does?: string];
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
const ENDS = "stop_recording recognize history insert";
/** ⌥ Space into state 2; there the space bar tapped starts a recording and,
 * tapped again, ends it. */
const WAYS: Way[] = [
  [0, "press", "alt+space", 1],
  [1, "release", "alt+space", 2],
  [2, "press", "alt+space", 3],
  [3, "release", "alt+space", 0],
  [2, "press", "space", 4, "start_recording"],
  [4, "release", "space", 5],
  [5, "press", "space", 6, ENDS],
  [6, "release", "space", 2],
];
const PLAN = made(WAYS);

let stored = NOTHING_YET;
const answer = () => {
  setOsType("macos");
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("checkWorkflowEdit", async (_scope, edit) => {
    const next = editedBy(stored, edit as unknown as WorkflowEdit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
  mockCommand("appendKeyOptions", async () => [
    "enter",
    "shift_enter",
    "cmd_enter",
    "ctrl_enter",
    "tab",
  ]);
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
};
beforeEach(answer);
const show = async (workflow: Pretended) => {
  stored = workflow;
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const ways = () =>
  stored.exits
    .map(({ from, on, keys, to, steps }) =>
      [
        from,
        on,
        keys,
        to,
        ...(steps as { do: string; key?: string }[]).map((one) =>
          one.key ? `${one.do}=${one.key}` : one.do,
        ),
      ].join(" "),
    )
    .sort();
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
const openBox = (event: string, n = 0) =>
  point(
    [...picture().querySelectorAll("svg [data-box]")]
      .filter((one) =>
        [...one.querySelectorAll("text")]
          .map((line) => line.textContent)
          .join(" ")
          .replace(/\s+/g, " ")
          .trim()
          .startsWith(event),
      )
      [n].querySelector("rect")!,
  );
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
const options = () => screen.getAllByRole("option");
const pick = async (from: HTMLElement, option: RegExp) => {
  await press(from);
  const one = options().find((each) => option.test(labelOf(each)));
  if (!one) throw new Error(`no ${option}: ${options().map(labelOf)}`);
  await press(one);
  await settle();
};
const says = (id: string) => screen.queryByTestId(id)?.textContent ?? null;
const title = () =>
  screen.getByTestId("workflow-field").getAttribute("aria-label");

describe("the field at a box", () => {
  test("is called what one clicked, in its own state, and says whose half it is", async () => {
    await show(PLAN);
    await openBox("release Space");
    expect([title(), says("workflow-part-of")]).toEqual([
      "“release Space” in state 4",
      "Belongs to “tap Space” in state 2.",
    ]);
    await openBox("press Space");
    expect([title(), says("workflow-part-of")]).toEqual([
      "“press Space” in state 2",
      "Belongs to “tap Space” in state 2.",
    ]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("names the removal that takes something along, beside its button", async () => {
    await show(PLAN);
    await openBox("press Space");
    const remove = button("Remove Key");
    expect(remove.parentElement!.textContent).toContain(
      "“Remove Key” also removes: ",
    );
  });

  test("leads on to what goes while its key is down, also where letting go of it does nothing", async () => {
    // F9 tapped at rest leads back to rest, and does nothing at all.
    await show(
      made([
        [0, "press", "f9", 1],
        [1, "release", "f9", 0],
      ]),
    );
    await openBox("press F9");
    await press(button("while the key is down"));
    await settle();
    expect(title()).toBe("Add a key in state 1");
  });

  test("is called the half its form shows, once one had it show the other", async () => {
    await show(PLAN);
    await openBox("press Space");
    await pick(list("Event"), /^let go$/);
    expect(title()).toBe("“release Space” in state 4");
    await pick(list("Event"), /^tap$/);
    expect(title()).toBe("“press Space” in state 2");
  });
});

describe("where a key leads", () => {
  test("rest and a new state stay in sight at the top of a list that opens further down", async () => {
    await show(PLAN);
    await openBox("release Space", 1);
    await press(list(LEADS));
    const pinned = document.querySelector("[data-pinned]")!;
    expect([...pinned.querySelectorAll("[role=option]")].map(labelOf)).toEqual([
      "rest (0)",
      "a new state",
    ]);
    expect(pinned.className).toContain("sticky");
    // Each of them once, in the order a screen reader counts.
    expect(options().map((one) => one.getAttribute("aria-posinset"))).toEqual(
      options().map((_, at) => String(at + 1)),
    );
  });

  test("“back” is said only of a state one comes from", async () => {
    await show(PLAN);
    // Let go of in state 4, reached from 2, the box goes on to 5: nobody was
    // there yet.
    await openBox("press ⌥ Space");
    await pick(list(LEADS), /^a new state$/);
    const goesOn = () =>
      field()
        .getAllByRole("combobox")
        .map((one) => one.getAttribute("aria-label"));
    expect(goesOn()).toContain("After that on to");
    expect(goesOn()).not.toContain("Back to");
    await pick(list("After that on to"), /^rest/);
    expect(goesOn()).toContain("Back to");
  });
});

describe("“press a key”", () => {
  const withKey = async () => {
    await show(PLAN);
    await openBox("press Space", 1);
    await pick(
      inActions("press").getByRole("combobox", { name: ADD_ACTION }),
      /^press a key$/,
    );
  };
  const which = () => list("press a key: Key");

  test("offers only keys the program can press, says that the one there is a proposal, and what writes a letter", async () => {
    await withKey();
    expect(says("sent-key-hint")).toBe(
      "Enter is only a suggestion. Only these keys can be pressed here. “append a text” writes a letter.",
    );
    expectSame(document.activeElement, which());
    expect(
      field().queryAllByRole("button", { name: /^Change Key$/ }),
    ).toHaveLength(0);
    await pick(which(), /⇧/);
    expect(ways()).toContain(`5 press space 6 ${ENDS} send_key=Shift+Enter`);
    // Chosen, it is no proposal any more.
    expect(says("sent-key-hint")).toBe(
      "Only these keys can be pressed here. “append a text” writes a letter.",
    );
  });

  test("so it does at a new key, which nothing can keep from being added", async () => {
    await show(PLAN);
    await openState(5);
    await press(button("Choose Key"));
    await pressKeys("F9");
    await pick(
      inActions("press").getByRole("combobox", { name: ADD_ACTION }),
      /^press a key$/,
    );
    expect(says("sent-key-hint")).toContain("Enter is only a suggestion.");
    await pick(which(), /⇥|Tab/i);
    expect((button("Add") as HTMLButtonElement).disabled).toBe(false);
    await press(button("Add"));
    await settle();
    expect(ways().some((way) => way.endsWith("send_key=Tab"))).toBe(true);
  });

  test("a key stored that this system doesn't offer stays, and shows", async () => {
    const odd = {
      ...PLAN,
      exits: PLAN.exits.map((exit) =>
        exit.from === 5 && exit.on === "press"
          ? {
              ...exit,
              steps: [
                ...(exit.steps as { do: string }[]),
                { do: "send_key", key: "f19" },
              ],
            }
          : exit,
      ),
    } as Pretended;
    await show(odd);
    await openBox("press Space", 1);
    const rows = inActions("press").getAllByRole("button", { expanded: false });
    await press(rows[rows.length - 1]);
    await press(which());
    expect(options()).toHaveLength(6);
    expect(
      options().filter((one) => one.getAttribute("aria-selected") === "true"),
    ).toHaveLength(1);
  });
});

describe("a new key", () => {
  test("that is down there already is said to be", async () => {
    await show(PLAN);
    await openState(4);
    await pick(list("Event"), /^tap$/);
    await press(button("Choose Key"));
    await pressKeys("Space");
    expect(says("key-already-down")).toBe(
      "Space is already down here, so the event is now “hold”.",
    );
  });

  test("stays the one chosen where another one is down: “hold” is its own, and what it can't be is grey", async () => {
    // F9 is down in state 7 and nothing is recorded.
    await show(made([...WAYS, [2, "press", "f9", 7]]));
    await openState(7);
    await press(list("Event"));
    // Until one is chosen it is that of the one that is down.
    expect(
      options()
        .filter((one) => one.getAttribute("aria-disabled") !== "true")
        .map(labelOf),
    ).toEqual(["hold", "let go"]);
    await press(list("Event"));
    await press(button(/^Change Key/));
    await pressKeys("F8");
    await press(list("Event"));
    const letGo = options().find((one) => labelOf(one) === "let go")!;
    expect(letGo.getAttribute("aria-disabled")).toBe("true");
    await press(options().find((one) => labelOf(one) === "hold")!);
    await settle();
    expect(field().getByText("Key: F8")).toBeTruthy();
    expect(doesNow("press")).toBe("start text recording");
    // F9 itself is reached by choosing it.
    await press(button(/^Change Key/));
    await pressKeys("F9");
    expect(field().getByText("Key: F9")).toBeTruthy();
    await pick(list("Event"), /^hold$/);
    expect(field().getByText("Key: F9")).toBeTruthy();
    expect(field().queryAllByTestId("box-steps")).toHaveLength(1);
  });

  test("can be held to talk in one choice, and is called held, not tapped", async () => {
    await show(PLAN);
    await openState(2);
    await press(button("Choose Key"));
    await pressKeys("F9");
    await pick(list("Event"), /^hold$/);
    expect([doesNow("press"), doesNow("release")]).toEqual([
      "start text recording",
      "finish text recording, insert",
    ]);
    expect(list(LEADS).textContent).toBe("state 2");
    await press(button("Add"));
    await settle();
    const own = ways().filter((way) => way.includes("f9"));
    expect(own).toHaveLength(2);
    expect(own[0]).toMatch(/^2 press f9 \d+ start_recording$/);
    expect(own[1]).toMatch(/^\d+ release f9 2 stop_recording recognize /);
    // The field that opened then, and the one it opens at again.
    await openBox("press F9");
    expect([list("Event").textContent, says("workflow-part-of")]).toEqual([
      "hold",
      "Belongs to “hold F9” in state 2.",
    ]);
  });

  test("stays held whichever key one chooses after that", async () => {
    await show(PLAN);
    await openState(2);
    await pick(list("Event"), /^hold$/);
    await press(button("Choose Key"));
    await pressKeys("F9");
    const held = () => [
      list("Event").textContent,
      doesNow("press"),
      doesNow("release"),
    ];
    const asked = [
      "hold",
      "start text recording",
      "finish text recording, insert",
    ];
    expect(held()).toEqual(asked);
    await press(button(/^Change Key/));
    await pressKeys("F10");
    expect(held()).toEqual(asked);
  });

  test("held, its actions can be changed as a tap's, and none comes back by itself", async () => {
    await show(PLAN);
    await openState(2);
    await press(button("Choose Key"));
    await pressKeys("F9");
    await pick(list("Event"), /^hold$/);
    await press(
      inActions("release").getByRole("button", {
        name: "Remove “finish text recording”",
      }),
    );
    expect(doesNow("release")).toBe("only switch to another state");
    await pick(list("Event"), /^tap$/);
    expect(doesNow("press")).toBe("only switch to another state");
  });

  test("can't be held to start a recording where one runs, and that is why", async () => {
    await show(PLAN);
    await openState(5);
    await press(button("Choose Key"));
    await pressKeys("F9");
    await press(list("Event"));
    const hold = options().find((one) => labelOf(one) === "hold")!;
    expect(hold.getAttribute("aria-disabled")).toBe("true");
    expect(hold.textContent).toContain(
      "A recording is already running here, so holding the key starts none.",
    );
  });

  test("pressed down, is named with what it does in the form for what comes next", async () => {
    await show(PLAN);
    await openState(2);
    await press(button("Choose Key"));
    await pressKeys("F9");
    await pick(list("Event"), /^press down$/);
    await pick(
      inActions().getByRole("combobox", { name: ADD_ACTION }),
      /^start text recording/,
    );
    await press(button("Add"));
    await settle();
    expect(says("workflow-saved-before")).toBe(
      "Saved: “press F9: start text recording” in state 2. Now say what comes after it.",
    );
    // Said once: opened again, it isn't about what was saved.
    await openState(2);
    expect(says("workflow-saved-before")).toBe(null);
  });
});

describe("what is said where it was misread", () => {
  test("a whole tap says that both its boxes are meant, one half alone doesn't", async () => {
    await show(PLAN);
    await openBox("release Space");
    expect(field().getByText("pressing and letting go together")).toBeTruthy();
    await pick(list("Event"), /^let go$/);
    expect(
      field().queryAllByText("pressing and letting go together"),
    ).toHaveLength(0);
  });

  test("a new state that leads on to another one promises no way back", async () => {
    await show(PLAN);
    await openBox("press ⌥ Space");
    await pick(list(LEADS), /^a new state$/);
    const group = () => field().getByRole("group", { name: "The new state" });
    expect(group().textContent).toContain("A key that leads on from there");
    expect(group().textContent).not.toContain("way back");
    await pick(list("After that on to"), /^rest/);
    expect(group().textContent).toContain("way back");
  });

  test("an end says that it holds in its state alone, where another one records too", async () => {
    // F6 leads on in the recording to state 8, which records as well.
    await show(
      made([
        ...WAYS,
        [5, "press", "f6", 7],
        [7, "release", "f6", 8],
        [8, "press", "f7", 9, ENDS],
        [9, "release", "f7", 0],
      ]),
    );
    await openState(5);
    await press(button("Choose Key"));
    await pressKeys("F9");
    expect(says("ends-only-here")).toBe(
      "F9 ends the recording in this state only, not in the others.",
    );
    cleanup();
    await show(PLAN);
    await openState(5);
    await press(button("Choose Key"));
    await pressKeys("F9");
    expect(says("ends-only-here")).toBe(null);
  });

  test("a change says that it takes DanyWhere back to rest, where it wasn't", async () => {
    const saved = async () => {
      await openBox("press ⌥ Space", 1);
      await press(button("Remove Key"));
      await settle();
      return screen.getAllByTestId("workflow-message")[0].textContent;
    };
    mockCommand(
      "getWorkflowCircleNow",
      async () =>
        ({
          layer: "default",
          circle: 2,
        }) as never,
    );
    await show(PLAN);
    expect(await saved()).toContain("DanyWhere is back at rest now.");
    cleanup();
    mockCommand(
      "getWorkflowCircleNow",
      async () =>
        ({
          layer: "default",
          circle: 0,
        }) as never,
    );
    await show(PLAN);
    expect(await saved()).not.toContain("at rest now");
  });
});

describe("the page", () => {
  test("names the states no key leads out of, a key's two as one", async () => {
    // F6 leads into 8, from where nothing goes on.
    const dead = made([
      ...WAYS,
      [2, "press", "f6", 7],
      [7, "release", "f6", 8],
    ]);
    await show(dead);
    expect(
      within(screen.getByTestId("workflow-dead-ends")).getByRole("button")
        .textContent,
    ).toBe("No key leads back to rest from state 8.");
    const why = [...picture().querySelectorAll("[data-warning] title")].map(
      (one) => one.textContent,
    );
    expect(why.length).toBeGreaterThan(0);
    expect(why.every((one) => one?.startsWith("No key leads back"))).toBe(true);
  });

  test("its first sentence is true of a new state too", async () => {
    await show(PLAN);
    expect(document.body.textContent).toContain(
      "Changes are saved at once, a new key and a new state only with “Add”.",
    );
  });
});
