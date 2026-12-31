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
import { drawnTexts } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { ADD_ACTION, doesNow, inActions, ONLY_LEADS } from "@/test/keyForm";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
  triedBy,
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
  mockCommand("checkWorkflowEdit", async (_scope, edit) =>
    triedBy(stored, edit as unknown as WorkflowEdit),
  );
  mockCommand("appendKeyOptions", async () => [
    "Enter",
    "Shift+Enter",
    "Cmd+Enter",
    "Ctrl+Enter",
    "Tab",
    "Escape",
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
        drawnTexts(one)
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
  await press(button("Add a Transition"));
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
    expect(title()).toBe("New transition from state 1");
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
      inActions().getByRole("combobox", { name: ADD_ACTION }),
      /^press a key$/,
    );
  };
  const which = () => list("press a key: Key");
  /** The action called `name`, which opens what one can set for it. */
  const actionButton = (name: RegExp) =>
    inActions()
      .getAllByRole("button", { expanded: false })
      .find((one) => name.test(one.textContent ?? ""))!;

  test("begins without a key and says so, and stores the one picked", async () => {
    await withKey();
    expect(says("action-lacks")).toBe("Not saved yet: the key is missing.");
    expect(ways()).toContain(`5 press space 6 ${ENDS}`);
    expectSame(document.activeElement, which());
    await pick(which(), /⇧/);
    expect(ways()).toContain(`5 press space 6 ${ENDS} send_key=Shift+Enter`);
    expect(screen.queryAllByTestId("action-lacks")).toHaveLength(0);
  });

  /** Has the box press its own key, and opens that action. */
  const withOwnKey = async () => {
    await withKey();
    await pick(which(), /^the pressed key/);
    await press(actionButton(/^• append the pressed key/));
  };
  const OWN = `${ENDS} send_key=pressed`;
  /** What the open list, the line of the action and the picture call it. */
  const called = () => [
    which().textContent,
    doesNow().split(", ").pop(),
    [...picture().querySelectorAll("svg [data-box]")]
      .flatMap((box) => drawnTexts(box).map((line) => line.textContent))
      .find((line) => line.startsWith("• append the pressed key"))
      ?.slice(2),
  ];

  const callsIt = (key: string) => [
    // The list has the keys, the other two what the action does.
    `the pressed key ${key}`,
    `append the pressed key: ${key}`,
    `append the pressed key: ${key}`,
  ];

  test("first offers the key of the box itself, by its name, and the picture says the same", async () => {
    await withKey();
    await press(which());
    expect(labelOf(options()[0])).toBe("the pressed key Space");
    await press(options()[0]);
    await settle();
    await press(actionButton(/^• append the pressed key/));
    expect(ways()).toContain(`5 press space 6 ${OWN}`);
    expect(called()).toEqual(callsIt("Space"));
  });

  test("the pressed key follows the key of the box, and the action stays as it is", async () => {
    await withOwnKey();
    await press(button("Change Key: Space"));
    await pressKeys("F9");
    expect(ways()).toContain(`5 press f9 6 ${OWN}`);
    expect(called()).toEqual(callsIt("F9"));
  });

  test("it follows, too, where the new key goes to the boxes still on the old one", async () => {
    await withOwnKey();
    const { id } = stored.exits.find(
      ({ from, on }) => from === 5 && on === "press",
    )!;
    await openBox("press Space", 0);
    mockCommand("getWorkflowView", async () => {
      const all = stored.exits.filter(({ keys }) => keys === "space");
      const next = all.map((exit) => exit.id);
      const said = { id: "", before: false, next, all: next, keys: ["space"] };
      return ok({
        ...viewOf(stored),
        other_keys: stored.exits
          .filter(({ keys }) => next.length > 0 && keys === "f9")
          .map((exit) => ({ ...said, id: exit.id })),
      });
    });
    await press(button("Change Key: Space"));
    await pressKeys("F9");
    await press(button(/^Use F9 Also at the 3 Transitions Still on Space/));
    await settle();
    expect(stored.exits.find((exit) => exit.id === id)!.keys).toBe("f9");
    expect(ways()).toContain(`5 press f9 6 ${OWN}`);
    expect(picture().textContent).toMatch(/append the pressed key:\s+F9/);
  });

  test("any key can be pressed for it, also one no shortcut could be on; one of the list goes in by its name there", async () => {
    mockCommand("checkKeyChoice", async () => "taken_elsewhere" as const);
    await withKey();
    const record = async (...keys: string[]) => {
      await press(button("press a key: Choose Key"));
      await pressKeys(...keys);
    };
    await record("Space");
    await press(actionButton(/^• press a key: Space/));
    expect(which().textContent).toBe("Space");
    expect(ways()).toContain(`5 press space 6 ${ENDS} send_key=space`);
    await record("MetaLeft", "Enter");
    expect(which().textContent).toBe("⌘↩");
    expect(ways()).toContain(`5 press space 6 ${ENDS} send_key=Cmd+Enter`);
    await press(which());
    expect(
      options()
        .map(labelOf)
        .filter((one) => one === "⌘↩"),
    ).toHaveLength(1);
  });

  test("a hold time has the key that is held; at any other key it is whichever it was, named by none", async () => {
    await show(
      made([
        ...WAYS.filter(([from]) => from < 5),
        [4, "time", "space", 0, ENDS],
        [5, "press", "other", 0, ENDS],
      ]),
    );
    const first = async (box: string) => {
      await openBox(box);
      await pick(
        inActions().getByRole("combobox", { name: ADD_ACTION }),
        /^press a key$/,
      );
      await press(which());
      return labelOf(options()[0]);
    };
    expect(await first("hold Space")).toBe("the pressed key Space");
    expect((await first("press another key")).trim()).toBe("the pressed key");
    await press(options()[0]);
    await settle();
    expect(ways()).toContain(`5 press other 0 ${OWN}`);
    await press(actionButton(/^• append the pressed key$/));
    expect(which().textContent!.trim()).toBe("the pressed key");
    expect(picture().textContent).toContain("append the pressed key");
    expect(picture().textContent).not.toContain("append the pressed key:");
    expect(rawTextIn()).toEqual([]);
  });

  test("so it does in a new box, which waits for the key and then goes in with it", async () => {
    await show(PLAN);
    await newBox(5);
    await chooseKey("F9");
    await pick(list("Event"), /^tap$/);
    await pick(list("Leads to"), /^a new state$/);
    for (const action of [/^finish text recording, insert$/, /^press a key$/])
      await pick(
        inActions().getByRole("combobox", { name: ADD_ACTION }),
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
    expect(own[0]).toMatch(/^5 press f9 \d+$/);
    expect(own[1]).toMatch(
      /^\d+ release f9 \d+ stop_recording .*send_key=Tab$/,
    );
  });

  test("a box without a text presses one as well", async () => {
    await show(PLAN);
    for (const [box, way] of [
      ["release Space", "4 release space 5"],
      ["press Space", "2 press space 4 start_recording"],
    ]) {
      await openBox(box);
      await pick(
        inActions().getByRole("combobox", { name: ADD_ACTION }),
        /^press a key$/,
      );
      await pick(which(), /^the pressed key Space$/);
      expect(ways()).toContain(`${way} send_key=pressed`);
    }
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
                { do: "send_key", key: "Alt+Enter" },
              ],
            }
          : exit,
      ),
    } as Pretended;
    await show(odd);
    await openBox("press Space", 1);
    const rows = inActions().getAllByRole("button", { expanded: false });
    await press(rows[rows.length - 1]);
    await press(which());
    expect(
      options()
        .filter((one) => one.getAttribute("aria-selected") === "true")
        .map(labelOf),
    ).toEqual(["⌥↩"]);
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

  test("is held to talk with the start at its press and the end at its release, each a box chosen by hand", async () => {
    await show(PLAN);
    await newBox(2);
    await chooseKey("F9");
    // Holding it is no choice before it is down: that is grey, and says so.
    await press(list("Event"));
    const hold = options().find((one) => labelOf(one) === "hold")!;
    expect(hold.getAttribute("aria-disabled")).toBe("true");
    expect(hold.textContent).toContain(
      "The key isn't pressed here. To record while it is held, choose “press down”, leading to a state of its own, not to rest, and then “Add the Release”.",
    );
    await press(list("Event"));
    await pick(list("Event"), /^press down$/);
    // The event brings no action and no target along.
    expect([doesNow(), list("Leads to").textContent]).toEqual([
      ONLY_LEADS,
      "Choose…",
    ]);
    for (const [action, to] of [
      [/^start text recording$/, /^a new state$/],
      [/^finish text recording, insert$/, /^state 2$/],
    ]) {
      await pick(
        inActions().getByRole("combobox", { name: ADD_ACTION }),
        action,
      );
      await pick(list("Leads to"), to);
      await press(button("Add"));
      await settle();
      const release = field().queryByRole("button", {
        name: "Add the Release",
      });
      if (release) await press(release);
    }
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

  test("held to talk from nothing on, it runs once one did what each hint says", async () => {
    await show(NOTHING_YET);
    await newBox(0);
    await chooseKey("F9");
    await pick(list("Event"), /^press down$/);
    const action = () =>
      inActions().getByRole("combobox", { name: ADD_ACTION });
    await pick(action(), /^start text recording$/);
    await pick(list("Leads to"), /^a new state$/);
    await press(button("Add"));
    await settle();
    const hint = () => within(field().getByTestId("box-runs"));
    const said = () => hint().getByRole("status").textContent!.trim();
    expect(said()).toBe(
      "Doesn’t run yet: No key ends the recording in state 1.",
    );
    // The picture has the place for it at that state too.
    expect(picture().querySelectorAll("svg [data-place]")).toHaveLength(1);
    await press(hint().getByRole("button", { name: "Add the Release" }));
    await pick(list("Leads to"), /^rest/);
    await press(button("Add"));
    await settle();
    expect(said()).toBe(
      "Doesn’t run yet: The recording would go on. “finish text recording” or “discard text recording” is missing.",
    );
    await pick(
      action(),
      /^finish text recording, insert, append everything pressed so far$/,
    );
    expect(said()).toBe("Runs.");
    await openBox("press F9");
    expect(said()).toBe("Runs.");
    expect(ways()).toEqual([
      "0 press f9 1 start_recording",
      "1 release f9 0 stop_recording recognize history insert append_typed",
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("keeps event, actions and target whichever key one chooses after that", async () => {
    await show(PLAN);
    await newBox(2);
    await pick(list("Event"), /^tap$/);
    await chooseKey("F9");
    await pick(
      inActions().getByRole("combobox", { name: ADD_ACTION }),
      /^start text recording$/,
    );
    await pick(list("Leads to"), /^a new state$/);
    const held = () => [
      list("Event").textContent,
      doesNow(),
      list("Leads to").textContent,
    ];
    const asked = ["tap", "start text recording", "a new state"];
    expect(held()).toEqual(asked);
    await press(button(/^Change Key/));
    await pressKeys("F10");
    expect(field().getByRole("group", { name: "Key: F10" })).toBeTruthy();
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
    const remove = (name: string) =>
      press(inActions().getByRole("button", { name: `Remove “${name}”` }));
    await remove("finish text recording");
    expect(doesNow()).toBe("insert");
    await remove("insert");
    expect(doesNow()).toBe(ONLY_LEADS);
    await pick(list("Event"), /^tap$/);
    expect(doesNow()).toBe(ONLY_LEADS);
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
  });
});

describe("the page", () => {
  test("its first sentence is true of a new state too", async () => {
    await show(PLAN);
    expect(document.body.textContent).toContain(
      "Changes are saved at once, a new transition only with “Add”.",
    );
  });
});
