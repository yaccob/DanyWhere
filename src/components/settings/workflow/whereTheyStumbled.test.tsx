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
import { ADD_ACTION, doesNow, inActions, ONLY_LEADS } from "@/test/keyForm";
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
/** The form of a new box in the state `number`, which is empty. */
const newBox = async (number: number) => {
  await openState(number);
  await press(button("Add a Box"));
};
const chooseKey = async (...keys: string[]) => {
  await press(button("Choose Key"));
  await pressKeys(...keys);
};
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
  test("is called what one clicked, in its own state, and shows that box alone", async () => {
    await show(PLAN);
    for (const [clicked, name, event, to, does] of [
      [
        "release Space",
        "“release Space” in state 4",
        "let go",
        "state 5",
        ONLY_LEADS,
      ],
      [
        "press Space",
        "“press Space” in state 2",
        "press down",
        "state 4",
        "start text recording",
      ],
    ]) {
      await openBox(clicked);
      expect([
        title(),
        list("Event").textContent,
        list("Leads to").textContent,
        doesNow(),
      ]).toEqual([name, event, to, does]);
      expect(screen.getAllByTestId("box-steps")).toHaveLength(1);
      expect(says("workflow-part-of")).toBe(null);
    }
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("names the removal that takes something along, beside its button", async () => {
    await show(PLAN);
    await openBox("press Space");
    const remove = button("Delete Box");
    // In the form's foot with the button, in sight wherever one scrolled.
    const foot = remove.parentElement!.parentElement!;
    expect(foot.className).toContain("sticky");
    expect(foot.textContent).toContain("“Delete Box” also removes: ");
  });

  test("offers no box for while its key is down: that is added at the state it leads to, also where letting go does nothing", async () => {
    // F9 tapped at rest leads back to rest, and does nothing at all.
    await show(
      made([
        [0, "press", "f9", 1],
        [1, "release", "f9", 0],
      ]),
    );
    await openBox("press F9");
    expect(
      field().queryAllByRole("button", { name: /while the key is down|Add/ }),
    ).toHaveLength(0);
    await newBox(1);
    expect(title()).toBe("New box in state 1");
  });
});

describe("where a key leads", () => {
  test("rest and a new state stay in sight at the top of a list that opens further down", async () => {
    await show(PLAN);
    await openBox("release Space", 1);
    await press(list("Leads to"));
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
  /** The action called `name`, which opens what one can set for it. */
  const actionButton = (name: RegExp) =>
    inActions("press")
      .getAllByRole("button", { expanded: false })
      .find((one) => name.test(one.textContent ?? ""))!;

  test("begins without a key and says so; it offers only keys the program can press, and says what writes a letter", async () => {
    await withKey();
    expect(says("action-lacks")).toBe("Not saved yet: the key is missing.");
    expect(ways()).toContain(`5 press space 6 ${ENDS}`);
    expectSame(document.activeElement, which());
    expect(
      field().queryAllByRole("button", { name: /^Change Key$/ }),
    ).toHaveLength(0);
    await pick(which(), /⇧/);
    expect(ways()).toContain(`5 press space 6 ${ENDS} send_key=Shift+Enter`);
    expect(screen.queryAllByTestId("action-lacks")).toHaveLength(0);
    await press(actionButton(/⇧/));
    expect(says("sent-key-hint")).toBe(
      "Only these keys can be pressed here. “append a text” writes a letter.",
    );
  });

  test("so it does in a new box, which waits for the key and then goes in with it", async () => {
    await show(PLAN);
    await newBox(5);
    await chooseKey("F9");
    await pick(list("Event"), /^tap$/);
    await pick(list("Leads to"), /^a new state$/);
    for (const action of [/^finish text recording, insert$/, /^press a key$/])
      await pick(
        inActions("press").getByRole("combobox", { name: ADD_ACTION }),
        action,
      );
    expect(says("action-lacks")).toBe("Not saved yet: the key is missing.");
    const add = () => button("Add") as HTMLButtonElement;
    expect([add().disabled, says("workflow-action-lacks")]).toEqual([
      true,
      "Not saved yet: the key is missing.",
    ]);
    await pick(which(), /⇥|Tab/i);
    expect([add().disabled, says("workflow-action-lacks")]).toEqual([
      false,
      null,
    ]);
    const before = ways();
    await press(add());
    await settle();
    const own = ways().filter((way) => !before.includes(way));
    expect(own).toHaveLength(2);
    expect(own[0]).toMatch(/^5 press f9 \d+ stop_recording .*send_key=Tab$/);
    expect(own[1]).toMatch(/^\d+ release f9 \d+$/);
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
                { do: "send_key", key: "win+enter" },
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

describe("a new box", () => {
  test("whose key is down there already says so, and leaves the event as chosen", async () => {
    await show(PLAN);
    await newBox(4);
    await pick(list("Event"), /^let go$/);
    await chooseKey("F9");
    expect(list("Event").textContent).toBe("let go");
    expect(says("event-cannot")).toBe(
      "The key isn't pressed here. It has to be pressed first.",
    );
    await press(button(/^Change Key/));
    await pressKeys("Space");
    expect(says("event-cannot")).toBe(null);
    await press(list("Event"));
    const down = options().find((one) => labelOf(one) === "press down")!;
    expect(down.getAttribute("aria-disabled")).toBe("true");
    expect(down.textContent).toContain("Space is already down here.");
    expect(list("Event").textContent).toBe("let go");
  });

  test("is held to talk with the start under the press and the end under the release, each chosen by hand", async () => {
    await show(PLAN);
    await newBox(2);
    await chooseKey("F9");
    // Holding it is no choice of its own: that is grey, and says how.
    await press(list("Event"));
    const hold = options().find((one) => labelOf(one) === "hold")!;
    expect(hold.getAttribute("aria-disabled")).toBe("true");
    expect(hold.textContent).toContain(
      "To record while you hold it, choose “tap”, start the recording under “As the key is pressed” and finish it under “As the key is let go of”.",
    );
    await press(list("Event"));
    await pick(list("Event"), /^tap$/);
    // The event brings no action and no target along.
    expect([
      doesNow("press"),
      doesNow("release"),
      list("Leads to").textContent,
    ]).toEqual([ONLY_LEADS, ONLY_LEADS, "Choose…"]);
    for (const [half, action] of [
      ["press", /^start text recording$/],
      ["release", /^finish text recording, insert$/],
    ] as const)
      await pick(
        inActions(half).getByRole("combobox", { name: ADD_ACTION }),
        action,
      );
    await pick(list("Leads to"), /^state 2$/);
    await press(button("Add"));
    await settle();
    const own = ways().filter((way) => way.includes("f9"));
    expect(own).toHaveLength(2);
    expect(own[0]).toMatch(/^2 press f9 \d+ start_recording$/);
    expect(own[1]).toMatch(/^\d+ release f9 2 stop_recording recognize /);
    // Two boxes from then on, each named by what happens to its key.
    await openBox("press F9");
    expect([title(), list("Event").textContent, doesNow()]).toEqual([
      "“press F9” in state 2",
      "press down",
      "start text recording",
    ]);
  });

  test("keeps event, actions and target whichever key one chooses after that", async () => {
    await show(PLAN);
    await newBox(2);
    await pick(list("Event"), /^tap$/);
    await chooseKey("F9");
    await pick(
      inActions("press").getByRole("combobox", { name: ADD_ACTION }),
      /^start text recording$/,
    );
    await pick(list("Leads to"), /^a new state$/);
    const held = () => [
      list("Event").textContent,
      doesNow("press"),
      doesNow("release"),
      list("Leads to").textContent,
    ];
    const asked = ["tap", "start text recording", ONLY_LEADS, "a new state"];
    expect(held()).toEqual(asked);
    await press(button(/^Change Key/));
    await pressKeys("F10");
    expect(field().getByText("Key: F10")).toBeTruthy();
    expect(held()).toEqual(asked);
  });

  test("gets no action back by itself that was taken away, whichever event one chooses then", async () => {
    await show(PLAN);
    await newBox(5);
    await chooseKey("F9");
    await pick(list("Event"), /^press down$/);
    await pick(
      inActions().getByRole("combobox", { name: ADD_ACTION }),
      /^finish text recording, insert$/,
    );
    await press(
      inActions().getByRole("button", {
        name: "Remove “finish text recording”",
      }),
    );
    expect(doesNow()).toBe(ONLY_LEADS);
    await pick(list("Event"), /^tap$/);
    expect([doesNow("press"), doesNow("release")]).toEqual([
      ONLY_LEADS,
      ONLY_LEADS,
    ]);
  });

  test("can't be held to start a recording where one runs, and that is why", async () => {
    await show(PLAN);
    await newBox(5);
    await chooseKey("F9");
    await press(list("Event"));
    const hold = options().find((one) => labelOf(one) === "hold")!;
    expect(hold.getAttribute("aria-disabled")).toBe("true");
    expect(hold.textContent).toContain(
      "A recording is already running here, so holding the key starts none.",
    );
    // Nothing to be started is advised where a recording runs already.
    expect(hold.textContent).not.toContain("start the recording");
  });

  test("pressed down, is open once it is added, and no form for what comes next", async () => {
    await show(PLAN);
    await newBox(2);
    await chooseKey("F9");
    await pick(list("Event"), /^press down$/);
    await pick(
      inActions().getByRole("combobox", { name: ADD_ACTION }),
      /^start text recording/,
    );
    await pick(list("Leads to"), /^a new state$/);
    await press(button("Add"));
    await settle();
    expect([title(), says("workflow-kept")]).toEqual([
      "“press F9” in state 2",
      "Saved. Changes apply at once.",
    ]);
    expect(screen.queryAllByTestId("workflow-add")).toHaveLength(0);
    expect(says("box-no-end")).toContain("An end is missing in state");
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
      "Changes are saved at once, a new box only with “Add”.",
    );
  });
});
