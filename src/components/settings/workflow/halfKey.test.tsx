// DanyWhere: a key added on the page "Workflow" as the two boxes it is, its
// press and then, with "Add the Release", what happens as it is let go of: each
// goes in with its own "Add" and is a step of "Undo" of its own (user,
// 2026-12-29). The press stays saved, however the form of the release is left
// without adding; the picture then warns of what is missing, and "Undo" takes
// the press back in one click.
// The program's side is `pretendCore.ts`, which here turns an undo down as the
// program does once the workflow is otherwise than the change left it.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { chooseDoes, doesNow } from "@/test/keyForm";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import i18n, { SUPPORTED_LANGUAGES, switchTestLanguage } from "@/test/i18n";
import { toldSentence, type WorkflowEdit } from "./workflowEdits";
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

/** The workflow of these presses and releases that only lead on. */
const made = (
  ways: [from: number, on: string, keys: string, to: number][],
): Pretended => {
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(
      ([from, on, keys, to]): WorkflowEdit => ({
        op: "add_exit",
        from: { circle: from },
        on,
        keys,
        to: { circle: to },
        steps: [],
        like: null,
      }),
    ),
  });
  if (typeof result === "string") throw new Error(result);
  return result;
};
/** F7 pressed and let go of, there from the start. */
const BEFORE = made([
  [0, "press", "f7", 1],
  [1, "release", "f7", 0],
]);

let stored = BEFORE;
let before = 0;
/** What the program answers an edit with that is no undo; else it makes it. */
let instead: (() => unknown) | null = null;
const show = async (workflow = BEFORE) => {
  cleanup();
  setOsType("linux");
  stored = workflow;
  instead = null;
  before = callsOf("editWorkflow").length;
  mockCommand("getWorkflowView", async () => ok(viewOf(stored)));
  mockCommand("getWorkflowEditing", async () => editingOf(stored));
  mockCommand("editWorkflow", (async (_scope: unknown, asked: unknown) => {
    const was = stored;
    const edit = asked as { op: string; to: Pretended; left: string };
    if (edit.op === "replace") {
      if (JSON.stringify(stored) !== edit.left) return err("changed-since");
      stored = edit.to;
      return ok({ told: { kind: "changed" }, undo: null });
    }
    if (instead) return instead();
    const next = editedBy(stored, asked as WorkflowEdit);
    if (typeof next === "string") return err(next);
    stored = next;
    return ok({
      told: { kind: "changed" },
      undo: { op: "replace", to: was, left: JSON.stringify(next) },
    });
  }) as never);
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const asked = () => callsOf("editWorkflow").length - before;

const until = async (ready: () => boolean) => {
  for (let i = 0; i < 400 && !ready(); i++)
    await act(async () => {
      await new Promise((done) => setTimeout(done, 25));
    });
  expect(ready()).toBe(true);
};
const settled = async () => {
  await act(async () => {
    await new Promise((done) => setTimeout(done, 300));
  });
  await settle();
};
const picture = () => screen.getByTestId("workflow-picture");
const click = async (part: Element) => {
  await act(async () => {
    const at = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(part, at);
    fireEvent.pointerUp(part, at);
  });
  await settle();
};
const openRest = () =>
  click(picture().querySelector('svg [data-state="0"] circle')!);
const boxOf = (text: string) =>
  [...picture().querySelectorAll("svg [data-box]")].find((one) =>
    one.textContent?.includes(text),
  );
const openBox = (text: string) => click(boxOf(text)!.querySelector("rect")!);
const title = () =>
  screen.queryByTestId("workflow-field")?.getAttribute("aria-label") ?? null;
const field = () => within(screen.getByTestId("workflow-field"));
const form = () => within(screen.getByTestId("workflow-add"));
const button = (name: string) => form().getByRole("button", { name });
const choose = async (list: string, option: string) => {
  await press(form().getByRole("combobox", { name: list }));
  await press(
    screen
      .getAllByRole("option")
      .find(
        (one) =>
          document.getElementById(`${one.id}-label`)!.textContent === option,
      )!,
  );
};
const EVENT = "Event";
const TARGET = "Leads to";
const undoButton = () =>
  screen.getAllByRole("button", { name: "Undo" })[0] as HTMLButtonElement;
const escape = () =>
  act(async () => {
    fireEvent.keyDown(document.body, { key: "Escape" });
  });

/** The form of a new box at rest, which is empty. */
const newBox = async () => {
  await openRest();
  await press(field().getByRole("button", { name: "Add a Box" }));
};
const KEY_UP = "rest (0)";
/** `key` tapped at rest, back to rest and nothing else: a press and a release
 * in one change. */
const tapAdded = async (key: string) => {
  await newBox();
  await press(button("Choose Key"));
  await pressKeys(key);
  await choose(EVENT, "tap");
  await choose(TARGET, KEY_UP);
  await press(button("Add"));
};
/** F9 pressed down at rest, which starts a recording: the first box. */
const pressAdded = async () => {
  await newBox();
  await press(button("Choose Key"));
  await pressKeys("F9");
  await choose(EVENT, "press down");
  await chooseDoes("start text recording");
  await choose(TARGET, "a new state");
  await press(button("Add"));
  await until(() => title() === "“press F9” in rest (0)");
};
/** The form of the second one, for its letting go, opened with the button that
 * says so. */
const releaseBegun = async () => {
  await settled();
  expect(screen.queryByTestId("workflow-add") === null).toBe(true);
  await press(field().getByRole("button", { name: "Add the Release" }));
  await until(() => title()?.startsWith("New box in state") ?? false);
  await settled();
};
/** What the release does and where it leads, chosen and not added yet. */
const releaseFilledIn = async () => {
  await chooseDoes("finish text recording, insert");
  await choose(TARGET, KEY_UP);
};

const WAYS: [string, () => Promise<unknown>][] = [
  ["Cancel", () => press(button("Cancel"))],
  ["Escape", escape],
  ["its cross", () => press(field().getByRole("button", { name: "Close" }))],
  ["a click beside everything", () => click(picture())],
];

/** The press alone is there, the picture warns at its state, and one "Undo"
 * brings back exactly what was before. */
const pressStays = async (then = BEFORE) => {
  await settled();
  expect(stored.exits.length).toBe(then.exits.length + 1);
  expect(
    screen.getByTestId("workflow-marks").querySelectorAll("[data-warned]")
      .length,
  ).toBeGreaterThan(0);
  expect(undoButton().disabled).toBe(false);
  await press(undoButton());
  await until(() => stored.exits.length === then.exits.length);
  await settled();
  expect(stored).toEqual(then);
};

describe("the form of the release left without adding", () => {
  for (const [name, leave] of WAYS)
    test(`by ${name}: what was saved stays, and one Undo gives exactly the beginning`, async () => {
      await show();
      const words = picture().textContent;
      expect(undoButton().disabled).toBe(true);
      await pressAdded();
      await releaseBegun();
      const added = stored;
      expect(added.exits.length).toBe(3);
      await leave();
      await settled();
      expect(title()).toBe(null);
      expect(stored).toEqual(added);
      expect(asked()).toBe(1);
      expect(boxOf("press F9") === undefined).toBe(false);
      await pressStays();
      expect(picture().textContent).toBe(words);
      expect(undoButton().disabled).toBe(true);
      expect(asked()).toBe(2);
    });

  test("by opening another part: that one is open, and the press stays", async () => {
    await show();
    await pressAdded();
    await releaseBegun();
    await openBox("press F7");
    await settled();
    expect(title()).toBe("“press F7” in rest (0)");
    await pressStays();
    expect(undoButton().disabled).toBe(true);
  });

  test("by leaving the page", async () => {
    await show();
    await pressAdded();
    await releaseBegun();
    const added = stored;
    cleanup();
    await settled();
    expect(stored).toEqual(added);
    expect(asked()).toBe(1);
  });

  test("what was begun in it waits at its state, and Cancel there takes it", async () => {
    await show();
    await pressAdded();
    await releaseBegun();
    await chooseDoes("discard text recording");
    const begun = form().getByTestId("box-steps").textContent;
    expect(begun).toContain("discard");
    await escape();
    await press(screen.getByTestId("workflow-begun"));
    expect(form().getByTestId("box-steps").textContent).toBe(begun);
    await press(button("Cancel"));
    expect(screen.queryByTestId("workflow-begun") === null).toBe(true);
    await pressStays();
  });

  test("a change before it stays, and each has its own Undo", async () => {
    await show();
    await tapAdded("F8");
    await until(() => boxOf("press F8") !== undefined);
    await settled();
    await escape();
    const then = stored;
    await pressAdded();
    await releaseBegun();
    await press(button("Cancel"));
    await pressStays(then);
    await press(undoButton());
    await settled();
    expect(stored).toEqual(BEFORE);
    expect(undoButton().disabled).toBe(true);
  });

  test("a change after it is a step of its own", async () => {
    await show();
    await pressAdded();
    await releaseBegun();
    await escape();
    await settled();
    const added = stored;
    await tapAdded("F8");
    await until(() => boxOf("press F8") !== undefined);
    await settled();
    await press(undoButton());
    await settled();
    expect(stored).toEqual(added);
    await pressStays();
  });

  test("a third box begun and left keeps the two before it, each its own step of Undo", async () => {
    await show();
    await pressAdded();
    const first = stored;
    await releaseBegun();
    // What happens once F9 was held, in the place of its letting go.
    await choose(EVENT, "hold");
    await choose(TARGET, "a new state");
    await press(button("Add"));
    await until(() => title()?.startsWith("“hold") ?? false);
    const second = stored;
    expect(second.exits.length).toBe(4);
    await releaseBegun();
    await press(button("Cancel"));
    await settled();
    expect(stored).toEqual(second);
    await press(undoButton());
    await settled();
    expect(stored).toEqual(first);
    await pressStays();
    expect(undoButton().disabled).toBe(true);
  });

  test("what the program turned down in it stays to be put right, and Cancel keeps the press", async () => {
    await show();
    await pressAdded();
    await releaseBegun();
    await releaseFilledIn();
    instead = () => err("key-not-taken");
    await press(button("Add"));
    await settled();
    expect(title()).toContain("New box in state");
    expect(doesNow()).toBe("finish text recording, insert");
    expect(stored.exits.length).toBe(3);
    await press(button("Cancel"));
    await pressStays();
    expect(undoButton().disabled).toBe(true);
  });
});

describe("the release added too", () => {
  const bothAdded = async () => {
    await pressAdded();
    const first = stored;
    await releaseBegun();
    await releaseFilledIn();
    await press(button("Add"));
    await until(() => title()?.includes("release F9") ?? false);
    await settled();
    expect(stored.exits.length).toBe(4);
    return first;
  };

  test("each box is a step of Undo of its own, and closing the field afterwards takes nothing", async () => {
    await show();
    const first = await bothAdded();
    const both = stored;
    await escape();
    await settled();
    expect(stored).toEqual(both);
    await press(undoButton());
    await until(() => stored.exits.length === 3);
    await settled();
    expect(stored).toEqual(first);
    await pressStays();
    expect(undoButton().disabled).toBe(true);
  });

  test("a change made after them is a step of its own", async () => {
    await show();
    await bothAdded();
    const both = stored;
    await tapAdded("F8");
    await until(() => boxOf("press F8") !== undefined);
    await settled();
    await press(undoButton());
    await settled();
    expect(stored).toEqual(both);
    expect(undoButton().disabled).toBe(false);
  });

  test("Undo pressed while its form is open takes back the press, once", async () => {
    await show();
    await pressAdded();
    await releaseBegun();
    await press(undoButton());
    await until(() => stored.exits.length === 2);
    await settled();
    await escape();
    await settled();
    expect(stored).toEqual(BEFORE);
    expect(asked()).toBe(2);
  });
});

describe("why “Add” can't be pressed", () => {
  /** What stands with the buttons, which stay in sight, below where the key
   * leads. */
  const foot = () =>
    (button("Add").closest(".sticky")!.textContent ?? "")
      .split("Choose in the Picture")
      .pop();
  const isGrey = () => (button("Add") as HTMLButtonElement).disabled;

  test("is said with the button: what is still to be chosen, a key that is taken, what the program turns down", async () => {
    await show();
    await newBox();
    expect([isGrey(), foot()]).toEqual([
      true,
      "Still to choose: “Key”, “Event”, and “Leads to”.AddCancel",
    ]);
    await press(button("Choose Key"));
    await pressKeys("F7");
    expect([isGrey(), foot()]).toEqual([
      true,
      "Still to choose: “Event” and “Leads to”.AddCancel",
    ]);
    await choose(EVENT, "press down");
    await choose(TARGET, "a new state");
    expect(isGrey()).toBe(true);
    expect(foot()).toContain("F7 already has a box for that in this state.");
    mockCommand("checkWorkflowEdit", async () => "key-not-taken");
    await press(form().getByRole("button", { name: /^Change Key: / }));
    await pressKeys("F8");
    await settle();
    expect(isGrey()).toBe(true);
    expect(foot()).toContain("can't register that key on this computer");
    mockCommand("checkWorkflowEdit", async () => null);
    await press(form().getByRole("button", { name: /^Change Key: / }));
    await pressKeys("F9");
    await settle();
    expect([isGrey(), foot()]).toEqual([false, "AddCancel"]);
  });

  test("and once in the form, not twice", async () => {
    await show();
    await newBox();
    await press(button("Choose Key"));
    await pressKeys("F7");
    await choose(EVENT, "press down");
    await choose(TARGET, "a new state");
    const says = form().getAllByText(/already has a box for that/);
    expect(says.length).toBe(1);
  });
});

test("what went along with a change is named and may be cut off; how it comes back stands whole beside it", async () => {
  await show();
  instead = () => {
    stored = made([[0, "press", "f7", 1]]);
    return ok({
      told: {
        kind: "removed_with",
        circles: [],
        exits: ["w2"],
        by_command: { circles: [], exits: [] },
      },
      undo: { op: "replace", to: BEFORE, left: "" },
    });
  };
  await tapAdded("F8");
  await settled();
  if (title() !== null) await escape();
  const said = screen.getByTestId("workflow-message");
  const all =
    "Saved. Gone with it, since it can't happen any more: “release F7” in state 1. Undo brings it back.";
  expect([said.textContent, said.title]).toEqual([all, all]);
  expect(said.classList.contains("truncate")).toBe(false);
  const [list, end] = [...said.children];
  expect(list.classList.contains("truncate")).toBe(true);
  expect(end.textContent).toBe("Undo brings it back.");
  expect(end.classList.contains("shrink-0")).toBe(true);
  expect(end.className).not.toMatch(/truncate|overflow|whitespace-nowrap/);
});

test("in every language that end is a sentence after the list, a whole branch is counted, and what a command still reaches stands apart", async () => {
  const languages = SUPPORTED_LANGUAGES.map(({ code }) => code);
  expect(languages.length > 20).toBe(true);
  const wrong: string[] = [];
  for (const language of languages) {
    await switchTestLanguage(language);
    const told = (exits: string[]) =>
      toldSentence(
        {
          kind: "removed_with",
          circles: [],
          exits,
          by_command: { circles: [], exits: [] },
        },
        i18n.t.bind(i18n),
        language,
        (_, exits) => ({ states: [], exits }),
      );
    const few = told(["F7", "F8"]);
    if (!few.end || !few.text.endsWith(few.end) || /F[78]/.test(few.end))
      wrong.push(`${language}: ${few.end} | ${few.text}`);
    if (!/^[\p{L}«»„“”‘’「"]/u.test(few.end ?? "")) wrong.push(few.end ?? "");
    // A whole branch by its number of boxes alone.
    const many = told(["F1", "F2", "F3", "F4", "F5"]);
    if (
      many.end !== few.end ||
      /F[1-5]/.test(many.text) ||
      !/5/.test(many.text)
    )
      wrong.push(`${language}: ${many.text}`);
    // The states a command still reaches stand apart from what is gone.
    const both = toldSentence(
      {
        kind: "removed_with",
        circles: [7],
        exits: [],
        by_command: { circles: [8], exits: [] },
      },
      i18n.t.bind(i18n),
      language,
      (circles) => ({
        states: circles.map((n) => ({
          name: `S${n}`,
          boxes: 0,
          keys: [],
          empty: false,
        })),
        exits: [],
      }),
    );
    if (
      !/S7.*[.。।].*S8/u.test(both.text) ||
      !both.text.endsWith(few.end ?? "-")
    )
      wrong.push(`${language}: ${both.text}`);
  }
  expect(wrong).toEqual([]);
});
