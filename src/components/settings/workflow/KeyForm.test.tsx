// DanyWhere: one form for every key of the page "Workflow", a new one and one
// that is there (user, 2026-12-28: "da würde ich gerne eine Aktion hinzufügen,
// und ich sehe nicht, wie ich das machen kann"), through the real page. What
// each action needs is `addAction.test.tsx`'s, what a new key proposes
// `possibleHere.test.tsx`'s. The program's side is `pretendCore.ts`.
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
import { withSizes } from "@/test/layout";
import {
  ADD_ACTION,
  actionsPart,
  doesNow,
  fieldWithoutRemoval,
  inActions,
  LEADS,
} from "@/test/keyForm";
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
} from "./testdata/pretendCore";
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
  mockCommand("foreseeWorkflowEdit", async (_scope, edit) =>
    foreseenBy(stored, edit as unknown as WorkflowEdit),
  );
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
  await press(screen.getByRole("button", { name: "Undo" }));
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
  await press(
    screen
      .getAllByRole("option")
      .find((one) =>
        typeof option === "string"
          ? labelOf(one) === option
          : option.test(labelOf(one)),
      )!,
  );
  await settle();
};
const event = () => list("Event").textContent;
/** The names of the parts of the form, in the order they stand in it. */
const parts = () => [
  ...new Set(
    [
      ...screen
        .getByTestId("workflow-field")
        .querySelectorAll(
          "[data-testid=box-steps] > p:first-child, [role=combobox]",
        ),
    ].map((one) => one.getAttribute("aria-label") ?? one.textContent),
  ),
];

describe("the same form", () => {
  const TAP = [
    "Event",
    "As the key is pressed",
    ADD_ACTION,
    "As the key is let go of",
    "Then it leads to",
  ];

  test("for a new key and for each half of one that is there, which is marked; no state in between is named", async () => {
    await show(PLAN);
    for (const [event, half] of [
      ["press ⌥ Space", "press"],
      ["release ⌥ Space", "release"],
    ] as const) {
      await openBox(event);
      expect(title()).toBe(
        half === "press"
          ? "“press ⌥ Space” in rest (0)"
          : "“release ⌥ Space” in state 1",
      );
      expect(list("Event").textContent).toBe("tap");
      expect(parts()).toEqual(TAP);
      expect(actionsPart().dataset.half).toBe(half);
      expect(
        screen
          .getAllByTestId("box-steps")
          .filter((part) => part.hasAttribute("aria-current")).length,
      ).toBe(1);
      expect(list(LEADS).textContent).toBe("state 2 · Off");
      // What goes with the key names it, since it leaves the picture then.
      expect(fieldWithoutRemoval()).not.toMatch(/state 1\b/);
    }
    await openState("Off");
    await press(button("Choose Key"));
    await pressKeys("F9");
    expect(parts().filter((part) => TAP.includes(part!))).toEqual(TAP);
    expect(rawTextIn()).toEqual([]);
  });

  test("the page's head says when what is stored, and a key says what other apps no longer get", async () => {
    await show(PLAN);
    expect(document.body.textContent).toContain(
      "Changes are saved at once, a new key and a new state only with “Add”.",
    );
    await openBox("press Space");
    expect(field().getByTestId("workflow-takes-letter").textContent).toBe(
      "While this state applies, “Space” doesn't reach other apps.",
    );
  });

  test("a new key is there only with “Add”, a change of one that is there at once", async () => {
    await show(PLAN);
    await openState("Off");
    await press(button("Choose Key"));
    await pressKeys("F9");
    await pick(
      inActions("release").getByRole("combobox", { name: ADD_ACTION }),
      "start text recording",
    );
    expect(edits()).toBe(0);
    await press(button("Add"));
    await settle();
    expect(edits()).toBe(1);
    // The recording begins as the key goes up.
    expect(
      ways()
        .filter((way) => way.includes(" f9 "))
        .slice(0, 2),
    ).toEqual(["2 press f9 7", "7 release f9 8 start_recording"]);
  });
});

describe("a half of a tap alone", () => {
  test("“press down” and “let go” show it with where it leads itself, and store nothing; “tap” goes back", async () => {
    await show(PLAN);
    await openBox("press ⌥ Space");
    await pick(list("Event"), "press down");
    expect(event()).toBe("press down");
    expect(screen.getAllByTestId("box-steps").length).toBe(1);
    expect(list(LEADS).getAttribute("aria-label")).toBe("Leads to");
    expect(list(LEADS).textContent).toBe("state 1");
    await pick(list("Event"), "let go");
    expect(list(LEADS).textContent).toBe("state 2 · Off");
    await pick(list("Event"), "tap");
    expect(screen.getAllByTestId("box-steps").length).toBe(2);
    expect(edits()).toBe(0);
  });

  test("the release alone is taken away as a box, the tap as a key", async () => {
    await show(PLAN);
    await openBox("release Space", 1);
    await pick(list("Event"), "let go");
    await press(button("Remove Box"));
    await settle();
    expect(ways().slice(-1)[0]).toBe(`5 press space 6 ${ENDS}`);
    await show(PLAN);
    await openBox("release Space", 1);
    await press(button("Remove Key"));
    await settle();
    expect(ways()).toEqual(PLAN_WAYS.slice(0, 6));
    await undo();
    expect(ways()).toEqual(PLAN_WAYS);
  });

  test("a press with something else after it is no tap, and says why", async () => {
    await show(
      made([
        [0, "press", "f9", 1],
        [1, "time", "f9", 2],
        [1, "release", "f9", 0],
        [2, "release", "f9", 0],
      ]),
    );
    await openBox("press F9");
    expect(event()).toBe("press down");
    await press(list("Event"));
    const [tap] = screen.getAllByRole("option");
    expect(tap.getAttribute("aria-disabled")).toBe("true");
    expect(tap.textContent).toBe(
      "tapTapping means pressing the key and letting go at once. Here something else can happen in between, or letting go has no box yet.",
    );
  });
});

const PLAN_WAYS = (() => {
  stored = PLAN;
  return ways();
})();

describe("several actions", () => {
  test("one line each with × and arrows; post-processing opened shows its prompt and earlier dictations", async () => {
    await show(PLAN);
    await openBox("press Space", 1);
    expect(doesNow()).toBe(
      "finish text recording, post-process, insert, Enter",
    );
    const rows = within(actionsPart()).getAllByRole("listitem");
    expect(
      rows.map((row) => within(row).queryAllByText(/^[↑↓×]$/).length),
    ).toEqual([1, 1, 2, 2]);
    await press(inActions().getByRole("button", { name: /^• post-process/ }));
    expect(
      inActions().getByRole("combobox", { name: "Prompt" }).textContent,
    ).toContain("Default");
    const earlier = inActions().getByRole("checkbox", {
      name: "with earlier dictations",
    }) as HTMLInputElement;
    expect(earlier.checked).toBe(false);
    await press(earlier);
    await settle();
    const end = stored.exits.find(({ from }) => from === 5)!;
    expect(end.steps).toContainEqual({
      do: "post_process",
      earlier_dictations: true,
    } as never);
  });

  test("all of them apply only as the key is let go of, in one press and one step of Undo, and back again", async () => {
    await show(PLAN);
    await openBox("press Space", 1);
    await press(button("All Actions Only as It Is Let Go Of"));
    await settle();
    expect(ways().slice(6)).toEqual([
      "5 press space 6",
      `6 release space 2 ${ENDS}`,
    ]);
    expect(edits()).toBe(1);
    // The half they stand at now is marked.
    expect(actionsPart().dataset.half).toBe("release");
    await press(button("All Actions Already as It Is Pressed"));
    await settle();
    expect(ways()).toEqual(PLAN_WAYS);
    await undo();
    await undo();
    expect(ways()).toEqual(PLAN_WAYS);
  });

  test("the other half does something already: the button is grey, and pressed says so", async () => {
    const both = editedBy(PLAN, {
      op: "set_steps_of_end",
      exit: PLAN.exits[7].id,
      steps: steps(STARTS),
    });
    // The recording begun goes on in a state of its own.
    expect(typeof both).toBe("string");
    await show(
      made([
        [0, "press", "f9", 1, STARTS],
        [1, "release", "f9", 0, "discard_recording"],
      ]),
    );
    await openBox("release F9");
    const all = button("All Actions Already as It Is Pressed");
    expect(all.getAttribute("aria-disabled")).toBe("true");
    await press(all);
    expect(actionsPart().textContent).toContain(
      "Something already happens there. Remove that first.",
    );
    expect(edits()).toBe(0);
  });

  test("an end another key shares stays that one's when all actions move", async () => {
    const plan = editedBy(PLAN, {
      op: "several",
      edits: [
        {
          op: "add_exit",
          from: { circle: 5 },
          on: "press",
          keys: "f8",
          to: { new: 0 },
          steps: steps(ENDS),
          like: PLAN.exits[6].id,
        },
        {
          op: "add_exit",
          from: { new: 0 },
          on: "release",
          keys: "f8",
          to: { circle: 2 },
          steps: [],
          like: null,
        },
      ],
    }) as Pretended;
    await show(plan);
    await openBox("press Space", 1);
    expect(screen.getByTestId("shared-end").textContent).toContain("F8");
    await press(button("All Actions Only as It Is Let Go Of"));
    await settle();
    expect(ways()).toContain(`5 press f8 7 ${ENDS}`);
    expect(ways()).toContain("5 press space 6");
    expect(ways()).toContain(`6 release space 2 ${ENDS}`);
  });

  test("a new key has the same lines and the same button before it is there", async () => {
    await show(PLAN);
    await openState("5");
    await press(button("Choose Key"));
    await pressKeys("F9");
    expect(doesNow("press")).toBe("finish text recording, insert");
    await pick(
      inActions("press").getByRole("combobox", { name: ADD_ACTION }),
      "press a key",
    );
    await press(button("Move “Enter” up"));
    expect(doesNow("press")).toBe("finish text recording, Enter, insert");
    await press(button("All Actions Only as It Is Let Go Of"));
    expect(actionsPart("press").textContent).toContain("No action.");
    expect(doesNow("release")).toBe("finish text recording, Enter, insert");
    expect(edits()).toBe(0);
    await press(button("Add"));
    await settle();
    expect(ways().filter((way) => way.includes(" f9 "))).toEqual([
      "5 press f9 7",
      "7 release f9 2 stop_recording recognize history send_key insert",
    ]);
  });
});

describe("the key that ends the recording, sent after the text, at a new key", () => {
  const SENDS = "send the pressed key after it";
  const adds = (option: string, half: "press" | "release" = "press") =>
    pick(inActions(half).getByRole("combobox", { name: ADD_ACTION }), option);
  const newKey = async (keys: string) => {
    await show(PLAN);
    await openState("5");
    await press(button("Choose Key"));
    await pressKeys(keys);
  };
  const sent = (keys: string) =>
    stored.exits
      .filter((exit) => exit.from === 5 && exit.keys === keys)
      .flatMap(({ steps }) => (steps as { key?: string }[]).slice(-1));
  const twice = () => screen.queryAllByTestId("sent-twice").length;

  test("is chosen as every other action, stays after the text, and is stored with “Add”", async () => {
    await newKey("F9");
    await adds(SENDS);
    expect(doesNow("press")).toBe(
      "finish text recording, insert, the pressed key",
    );
    expect(
      field().queryByRole("button", { name: "Move “the pressed key” up" }) ===
        null,
    ).toBe(true);
    // The text it follows can't go before it does.
    await press(button("Remove “insert”"));
    expect(actionsPart("press").textContent).toContain(
      "“the pressed key” needs it. Remove that first.",
    );
    expect(rawTextIn()).toEqual([]);
    expect(edits()).toBe(0);
    await press(button("Add"));
    await settle();
    expect(sent("f9")).toEqual([{ do: "send_key", key: "pressed" }] as never);
  });

  test("goes along to the release of its key", async () => {
    await newKey("F9");
    await adds(SENDS);
    await press(button("All Actions Only as It Is Let Go Of"));
    expect(doesNow("release")).toBe(
      "finish text recording, insert, the pressed key",
    );
    await press(button("Add"));
    await settle();
    expect(ways()).toContain(
      "7 release f9 2 stop_recording recognize history insert send_key",
    );
  });

  test("a key chosen after it that can't be sent says so in its place", async () => {
    const says = () => screen.queryByTestId("key-not-sent")?.textContent;
    await newKey("F9");
    await adds(SENDS);
    expect(says()).toBeUndefined();
    await press(button(/^Change Key/));
    await pressKeys("ControlLeft", "ShiftLeft");
    expect(says()).toBe(
      "Modifier keys such as ⌘ or Ctrl, mouse buttons and Fn can't be sent.",
    );
  });

  test("a key that arrives twice is named before it is there, and nothing is forbidden", async () => {
    await newKey("Enter");
    await adds("press a key");
    expect(twice()).toBe(0);
    await adds(SENDS);
    expect(screen.getByTestId("sent-twice").textContent).toMatch(
      /arrives twice, since two actions send it\.$/,
    );
    await press(button("All Actions Only as It Is Let Go Of"));
    expect(twice()).toBe(1);
    expect(button("Add").disabled).toBe(false);
    await newKey("F9");
    await adds("press a key");
    await adds(SENDS);
    expect(twice()).toBe(0);
  });
});

describe("an action taken away", () => {
  test("nothing is refused because a recording then has no end: that is said first, with its state, and Undo brings all back", async () => {
    await show(PLAN);
    await openBox("press Space", 1);
    const finish = button("Remove “finish text recording”");
    expect(finish.getAttribute("aria-disabled")).toBe("false");
    await press(finish);
    await settle();
    const asks = screen.getByTestId("action-leads");
    expect(asks.textContent).toContain(
      "Without this action the recording runs on.",
    );
    expect(screen.getByTestId("action-leaves-no-end").textContent).toContain(
      "No key ends the recording in state 5 then.",
    );
    expect(edits()).toBe(0);
    await press(within(asks).getByRole("button", { name: "Remove Action" }));
    await settle();
    expect(edits()).toBe(1);
    expect(ways().filter((way) => way.includes("stop_recording"))).toEqual([]);
    await undo();
    expect(ways()).toEqual(PLAN_WAYS);
  });

  test("at a new key the first action goes with all the others, and asks nothing", async () => {
    await show(PLAN);
    await openState("5");
    await press(button("Choose Key"));
    await pressKeys("F9");
    await press(button("Remove “finish text recording”"));
    expect(doesNow("press")).toBe("only switch to another state");
    expect(screen.queryByTestId("action-leads") === null).toBe(true);
    expect(edits()).toBe(0);
  });
});

describe("nothing goes unsaid, and what one chose stays", () => {
  const F9_ENDS_TOO = (() => {
    const plan = editedBy(PLAN, {
      op: "several",
      edits: [
        {
          op: "add_exit",
          from: { circle: 5 },
          on: "press",
          keys: "f9",
          to: { new: 0 },
          steps: steps(ENDS),
          like: null,
        },
        {
          op: "add_exit",
          from: { new: 0 },
          on: "release",
          keys: "f9",
          to: { circle: 2 },
          steps: [],
          like: null,
        },
      ],
    });
    if (typeof plan === "string") throw new Error(plan);
    return plan;
  })();

  test("the other actions that go with one are named: right after it where nothing is asked", async () => {
    await show(F9_ENDS_TOO);
    await openBox("press F9");
    await press(button("Remove “finish text recording”"));
    await settle();
    expect(edits()).toBe(1);
    expect(ways()).toContain("5 press f9 7");
    const said = screen.getByTestId("workflow-message").textContent!;
    for (const name of ["post-process", "insert", "Enter"])
      expect(said).toContain(`“${name}”`);
    expect(said).toContain("Undo brings it back.");
    expect(said).toContain("It leads to state 5 now.");
    await undo();
    expect(stored.exits).toEqual(F9_ENDS_TOO.exits);
  });

  test("and in the question, where one is asked", async () => {
    await show(PLAN);
    await openBox("press Space", 1);
    await press(button("Remove “finish text recording”"));
    await settle();
    expect(screen.getByTestId("action-goes-along").textContent).toContain(
      "“post-process”, “insert”, and “Enter”",
    );
  });

  test("an end other boxes share is taken from this one alone", async () => {
    const shared = editedBy(F9_ENDS_TOO, {
      op: "several",
      edits: [],
    }) as Pretended;
    shared.exits = shared.exits.map((exit) =>
      exit.end === null ? exit : { ...exit, end: "one" },
    );
    await show(shared);
    await openBox("press F9");
    await press(button("Remove “finish text recording”"));
    await settle();
    expect(ways()).toContain(`5 press space 6 ${ENDS}`);
    expect(ways().filter((way) => way.startsWith("5 press f9"))).toEqual([
      "5 press f9 7",
    ]);
  });

  /** The form of F9 in the state that records, with one action more. */
  const newF9 = async () => {
    await show(PLAN);
    await openState("5");
    await press(button("Choose Key"));
    await pressKeys("F9");
  };
  const addKey = () =>
    pick(
      inActions("press").getByRole("combobox", { name: ADD_ACTION }),
      "press a key",
    );
  const HAS = "finish text recording, insert, Enter";

  test("a target chosen for a new key stays while its actions change and move", async () => {
    await newF9();
    expect(list(LEADS).textContent).toBe("state 2 · Off");
    await pick(list(LEADS), "rest (0)");
    await addKey();
    expect(list(LEADS).textContent).toBe("rest (0)");
    await press(button("All Actions Only as It Is Let Go Of"));
    expect(list(LEADS).textContent).toBe("rest (0)");
  });

  test("actions moved to the release stay as the key is only pressed down, and as it is tapped again", async () => {
    await newF9();
    await addKey();
    await press(button("All Actions Only as It Is Let Go Of"));
    await pick(list("Event"), "press down");
    expect(doesNow()).toBe(HAS);
    await pick(list("Event"), "tap");
    expect(doesNow("press")).toBe(HAS);
  });

  test("a state chosen in the picture never replaces the actions one put together: it says why it doesn't fit", async () => {
    await newF9();
    await addKey();
    await press(button("Choose in the Picture"));
    await openState("5");
    expect(doesNow("press")).toBe(HAS);
    expect(list(LEADS).textContent).toBe("state 2 · Off");
    expect(screen.getByTestId("workflow-misfit").textContent).toBe(
      "A recording runs in state 5, but not after these actions. So the key doesn't lead there.",
    );
  });

  test("what nothing leads to any more once a key leads elsewhere is said before", async () => {
    await show(PLAN);
    await openBox("press ⌥ Space");
    await pick(list(LEADS), "rest (0)");
    expect(edits()).toBe(0);
    const asks = screen.getByTestId("action-leads");
    expect(asks.textContent).toContain(
      "state 2 · Off (tap ⌥ Space, tap Space)",
    );
    await press(within(asks).getByRole("button", { name: "Change" }));
    await settle();
    // Where it leads is all that changes.
    expect(edits()).toBe(1);
    expect(callsOf("editWorkflow").slice(-1)[0][1] as unknown).toEqual({
      op: "set_target",
      exit: PLAN.exits[1].id,
      to: { circle: 0 },
    });
    await undo();
    expect(ways()).toEqual(PLAN_WAYS);
  });

  test("a state the key can't lead to is never swapped for another: the program is asked, and says why", async () => {
    await show(PLAN);
    // A recording runs once the space bar is up, and none does at rest.
    await openBox("release Space");
    await press(button("Choose in the Picture"));
    await openState("0");
    expect(callsOf("editWorkflow").slice(-1)[0][1] as unknown).toEqual({
      op: "set_target",
      exit: PLAN.exits[5].id,
      to: { circle: 0 },
    });
    expect(screen.queryByTestId("action-leads") === null).toBe(true);
    expect(
      (await screen.findByTestId("workflow-message")).textContent,
    ).toStartWith("Not saved: ");
    expect(ways()).toEqual(PLAN_WAYS);
  });

  test("the pieces of a box go along with its actions", async () => {
    const pieces = { text: { along: false } };
    await show({
      ...PLAN,
      exits: PLAN.exits.map((exit, at) =>
        at === 6 ? { ...exit, pieces } : exit,
      ),
    } as Pretended);
    await openBox("press Space", 1);
    await press(button("All Actions Only as It Is Let Go Of"));
    await settle();
    const [edit] = callsOf("editWorkflow").slice(-1);
    expect(JSON.stringify(edit)).toContain(
      `"op":"set_pieces_of_end","exit":"${PLAN.exits[7].id}","pieces":${JSON.stringify(pieces)}`,
    );
  });
});

test("a key that is there can lead to a new state too, which asks what that needs", async () => {
  await show(PLAN);
  await openBox("press Space", 1);
  await pick(list(LEADS), "a new state");
  expect(edits()).toBe(0);
  const asks = within(screen.getByTestId("action-leads"));
  expect(asks.getByText("Leave with: tap Space")).toBeTruthy();
  await press(asks.getByRole("button", { name: "Add" }));
  await settle();
  // Its actions stay, and the new state leads on to where the key led.
  expect(ways().slice(6)).toEqual([
    `5 press space 6 ${ENDS}`,
    "6 release space 7",
    "7 press space 8",
    "8 release space 2",
  ]);
  await undo();
  expect(ways()).toEqual(PLAN_WAYS);
});

// Seen in the app (2026-12-29): a key led to rest and back took the end of every
// ordinary dictation along, whose release the picture drew as the same box.
describe("what one changes behind a tap is that tap's alone", () => {
  const INSERTS = "stop_recording recognize history insert";
  /** Two dictations ended with F8, one from rest and one from "Off", which is
   * state 5; `down`: the state in which F8 is down at the end of the second.
   * F6 is there in the second alone, so that they are drawn as two. */
  const two = (down: number, does = "", ends = INSERTS) =>
    made(
      [
        [0, "press", "f9", 1, STARTS],
        [1, "release", "f9", 2],
        [2, "press", "f8", 3, ends],
        [3, "release", "f8", 0, does],
        [0, "press", "f7", 4],
        [4, "release", "f7", 5],
        [5, "press", "f9", 6, STARTS],
        [6, "release", "f9", 7],
        [7, "press", "f8", down, ends],
        ...(down === 3 ? [] : [[down, "release", "f8", 5, does] as Way]),
        [5, "press", "f7", 9],
        [9, "release", "f7", 0],
        [7, "press", "f6", 10],
        [10, "release", "f6", 7],
      ],
      [[5, "Off"]],
    );
  /** All that isn't the end of the second dictation. */
  const others = (own: number) =>
    ways().filter((way) => !way.startsWith("7 ") && !way.startsWith(`${own} `));
  /** The end of the second dictation, clicked: the one box F8 has there. */
  const openSecond = () => openBox("press F8", 1);
  const SHARED = "applies there too";

  test("led to rest and back, the other dictation still ends at rest", async () => {
    await show(two(8));
    const was = others(8);
    await openSecond();
    await pick(list(LEADS), "rest (0)");
    expect(ways()).toContain("8 release f8 0");
    expect(others(8)).toEqual(was);
    // Both are drawn as one box now.
    await openSecond();
    await pick(list(LEADS), "state 5 · Off");
    expect(ways()).toContain("8 release f8 5");
    expect(others(8)).toEqual(was);
    expect(field().queryByText(new RegExp(SHARED)) === null).toBe(true);
  });

  test("a release stored once for both becomes two as one of them leads elsewhere", async () => {
    await show(two(3));
    const was = ways();
    await openSecond();
    await pick(list(LEADS), "state 5 · Off");
    expect(ways()).toEqual([
      ...was.map((way) => way.replace("7 press f8 3", "7 press f8 11")),
      "11 release f8 5",
    ]);
    await undo();
    expect(ways()).toEqual(was);
    await openSecond();
    expect(field().queryByText(new RegExp(SHARED)) === null).toBe(true);
  });

  test("an action as it is let go of too, and what the release did stays", async () => {
    await show(two(3, `${INSERTS} send_key`, ""));
    const was = ways();
    await openSecond();
    // Only what becomes of the pieces is that end's, which both are.
    expect(field().queryByText(new RegExp(SHARED)) === null).toBe(true);
    await press(button("More"));
    expect(field().queryByText(new RegExp(SHARED)) === null).toBe(false);
    await press(
      inActions("release")
        .getAllByRole("button", { name: /^Remove/ })
        .slice(-1)[0],
    );
    await settle();
    expect(ways()).toEqual([
      ...was.map((way) => way.replace("7 press f8 3", "7 press f8 11")),
      `11 release f8 0 ${INSERTS}`,
    ]);
    await show(two(3, `${INSERTS} send_key`, ""));
    await openSecond();
    await pick(list(LEADS), "state 5 · Off");
    expect(ways().slice(-1)).toEqual([`11 release f8 5 ${INSERTS} send_key`]);
    expect(ways()).toContain(`3 release f8 0 ${INSERTS} send_key`);
  });

  test("all actions moved to the release leave the other press its own", async () => {
    await show(two(3));
    await openSecond();
    await press(button("All Actions Only as It Is Let Go Of"));
    await settle();
    expect(ways()).toContain(`2 press f8 3 ${INSERTS}`);
    expect(ways()).toContain("3 release f8 0");
    expect(ways()).toContain("7 press f8 11");
    expect(ways().slice(-1)).toEqual([`11 release f8 0 ${INSERTS}`]);
    // The page goes on at the tap that was changed.
    expect(title()).toContain("“press F8” in state 7");
  });

  test("another key at its release alone leaves the other dictation its key", async () => {
    await show(two(3));
    const was = ways();
    await openSecond();
    await pick(list("Event"), "let go");
    await press(button(/^Change Key/));
    await pressKeys("F5");
    await settle();
    expect(ways()).toEqual([
      ...was.map((way) => way.replace("7 press f8 3", "7 press f5 11")),
      "11 release f5 0",
    ]);
  });

  test("a release nobody shares stays the box it is", async () => {
    await show(PLAN);
    await openBox("press Space", 1);
    await pick(list(LEADS), "rest (0)");
    expect(callsOf("editWorkflow").slice(-1)[0][1] as unknown).toEqual({
      op: "set_target",
      exit: PLAN.exits[7].id,
      to: { circle: 0 },
    });
    expect(ways().slice(-1)).toEqual(["6 release space 0"]);
  });

  test("clicked itself, the release is that of both", async () => {
    await show(two(3));
    await openBox("release F8");
    expect(event()).toBe("let go");
    expect(screen.getAllByTestId("box-steps").length).toBe(1);
    await pick(list(LEADS), "state 5 · Off");
    expect(ways()).toContain("3 release f8 5");
    expect(ways().length).toBe(13);
  });
});

// Seen in the app (2026-12-29): the new state was drawn as the empty one there
// already, so its form went to that one, where the key isn't down.
test("a new state beside one no key leads out of either is a state of its own, and its key is let go of there", async () => {
  await show(
    made([
      [0, "press", "space", 1],
      [1, "release", "space", 2],
    ]),
  );
  await openState("0");
  await press(button("Choose Key"));
  await pressKeys("F9");
  await pick(list("Event"), "press down");
  await pick(list(LEADS), "a new state");
  await press(button("Add"));
  await settle();
  expect(ways()).toEqual([
    "0 press space 1",
    "0 press f9 3",
    "1 release space 2",
  ]);
  // Its release is the next thing to add, at that state.
  expect(title()).toBe("Add a key in state 3");
  expect(event()).toBe("let go");
  await pick(list(LEADS), "rest (0)");
  await press(button("Add"));
  await settle();
  expect(ways().slice(-1)).toEqual(["3 release f9 0"]);
});

// Three people new to it led a key to a new state and took it for done: "Add"
// lay below what they saw of the form (2026-12-29).
describe("what adds is in sight wherever a form asks", () => {
  /** The foot that stays in sight, with its two buttons in it. */
  const footOf = (adds: string) => {
    const foot = button(adds).closest("[data-form-foot]");
    expect(foot !== null).toBe(true);
    expect(button("Cancel").closest("[data-form-foot]") === foot).toBe(true);
    return foot!;
  };
  const body = () => document.querySelector<HTMLElement>("[data-field-body]")!;
  const toNewState = async () => {
    await show(PLAN);
    await openBox("press Space", 1);
    await pick(list(LEADS), "a new state");
  };

  test("for a new key, a key that is there, its actions and a command alike", async () => {
    await show(PLAN);
    await openState("5");
    const foot = footOf("Add").className;
    const around = footOf("Add").parentElement!.className;
    await press(button("Cancel"));

    await openBox("press Space", 1);
    await pick(list(LEADS), "a new state");
    expect(footOf("Add").className).toBe(foot);
    expect(footOf("Add").parentElement!.className).toBe(around);
    // It ends the question, before all that comes after it.
    expect(screen.getByTestId("action-leads").contains(footOf("Add"))).toBe(
      true,
    );
    await press(button("Cancel"));

    await press(button("Remove “finish text recording”"));
    await settle();
    expect(footOf("Remove Action").className).toBe(foot);
    await press(button("Cancel"));

    await openState("Off");
    await press(button(/^Control from Another Program/));
    await press(button("Add a Command"));
    const command = within(screen.getByTestId("workflow-add-command"));
    const add = command.getByRole("button", { name: "Add" });
    expect(add.closest("[data-form-foot]")?.className).toBe(foot);
  });

  test("with what goes along with it", async () => {
    await show(PLAN);
    await openBox("press ⌥ Space");
    await pick(list(LEADS), "rest (0)");
    const around = footOf("Change").parentElement!;
    expect(around.contains(screen.getByTestId("action-goes-along"))).toBe(true);
  });

  // Two people new to it pressed "Add" without having seen where the key leads:
  // that lay under the foot (2026-12-29).
  test("where a new key leads stands in that foot, once, also as it leads to a new state", async () => {
    await show(PLAN);
    await openState("5");
    for (const asksMore of [false, true]) {
      if (asksMore) await pick(list(LEADS), "a new state");
      const foot = footOf("Add").parentElement!;
      const inForm = within(screen.getByTestId("workflow-add"));
      const leads = inForm.getAllByRole("combobox", { name: LEADS });
      expect(leads.length).toBe(1);
      expect(foot.className).toContain("sticky");
      expect(foot.contains(leads[0])).toBe(true);
      expect(foot.contains(button("Choose in the Picture"))).toBe(true);
      // By the keys one comes to it before the buttons.
      expect(
        leads[0].compareDocumentPosition(button("Add")) &
          Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeGreaterThan(0);
      // A low window has no room for it beside the form: there only the
      // buttons stay.
      expect(foot.className).toContain("low:contents");
      expect(footOf("Add").contains(leads[0])).toBe(false);
      // What the new state needs is longer than a foot may be.
      const asked = screen.queryByTestId("workflow-new-state");
      expect(asked !== null).toBe(asksMore);
      expect(foot.contains(asked)).toBe(false);
    }
  });

  test("what a new state needs comes into sight above that foot once one chooses it, not as the form opens", async () => {
    withSizes({
      "[data-field-body]": { top: 0, height: 300 },
      "[data-form-foot]": { offsetHeight: 120 },
      "[data-testid=workflow-new-state]": {
        top: () => 290 - body().scrollTop,
        height: 100,
      },
    });
    await show(PLAN);
    await openState("Off");
    await press(button("Choose Key"));
    await pressKeys("F9");
    // It is proposed.
    expect(screen.queryByTestId("workflow-new-state") !== null).toBe(true);
    expect(body().scrollTop).toBe(0);
    await pick(list(LEADS), "rest (0)");
    expect(body().scrollTop).toBe(0);
    await pick(list(LEADS), "a new state");
    expect(body().scrollTop).toBe(210);
  });

  test("the removal of a key that is there covers nothing of its form", async () => {
    await show(PLAN);
    await openBox("press Space", 1);
    for (
      let part: HTMLElement | null = button("Remove Key");
      part && !part.hasAttribute("data-field-body");
      part = part.parentElement
    )
      expect(part.className).not.toContain("sticky");
    // Where it leads comes before it.
    expect(
      list(LEADS).compareDocumentPosition(button("Remove Key")) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeGreaterThan(0);
  });

  test("the question comes into sight as it is asked, as far as it fits below the list it follows", async () => {
    for (const [height, scrolled] of [
      [100, 90],
      [200, 190],
      [600, 254],
    ]) {
      withSizes({
        "[data-field-body]": { top: 0, height: 300 },
        "[data-testid=action-leads]": {
          top: () => 290 - body().scrollTop,
          height,
        },
      });
      await toNewState();
      expect(body().scrollTop).toBe(scrolled);
    }
  });

  test("a field one types into comes to a stop above it, however high it is", async () => {
    withSizes({ "[data-form-foot]": { offsetHeight: 120 } });
    await show(PLAN);
    await openBox("press Space", 1);
    body().style.paddingBottom = "8px";
    await pick(list(LEADS), "a new state");
    expect(body().style.scrollPaddingBottom).toBe("132px");
    // Then nothing stands there any more.
    await press(button("Cancel"));
    expect(body().style.scrollPaddingBottom).toBe("");
    await press(button("Close"));
    expect(screen.queryByTestId("workflow-field") === null).toBe(true);
  });
});
