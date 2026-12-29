// DanyWhere: a release several boxes lead to is never changed for all of them
// unsaid (user, 2026-12-29), through the real page. The program's side is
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
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { drawnOf, FACTORY } from "./testdata/factoryWorkflows";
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

type Way = [from: number, on: string, keys: string, to: number];
const made = (ways: Way[]): Pretended => {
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
/** From the states 2 and 3 Return leads to rest; 9 waits for it to go up. */
const SHARED = made([
  [0, "press", "f1", 1],
  [1, "release", "f1", 2],
  [2, "press", "f2", 4],
  [4, "release", "f2", 3],
  [2, "press", "f3", 5],
  [5, "release", "f3", 3],
  [2, "press", "enter", 9],
  [3, "press", "enter", 9],
  [9, "release", "enter", 0],
]);
const FOR_ALL = /^For All: 2 boxes$/;
const ONLY = /^Only after “.*” in state/;
const OWN = /^Own Release Only after/;

let stored = NOTHING_YET;
let sent: WorkflowEdit[] = [];
beforeEach(() => {
  setOsType("macos");
  sent = [];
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
    sent.push(edit as unknown as WorkflowEdit);
    stored = next;
    return ok({
      told: { kind: "changed" as const },
      undo: { back: was } as never,
    });
  });
});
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
    .map(({ from, on, keys, to }) => `${from} ${on} ${keys} ${to}`)
    .sort();
/** Clicks the `n`th box that says `event`. */
const openBox = async (event: string, n = 0) => {
  const boxes = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-box]"),
  ].filter((one) =>
    [...one.querySelectorAll("text")]
      .map((line) => line.textContent)
      .join(" ")
      .replace(/\s+/g, " ")
      .trim()
      .startsWith(event),
  );
  await openAt(boxes[n]);
};
const openAt = async (box: Element) => {
  const at = box.querySelector("rect")!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const field = () => within(screen.getByTestId("workflow-field"));
const buttons = (name: RegExp) => field().queryAllByRole("button", { name });
const title = () =>
  screen.getByTestId("workflow-field").getAttribute("aria-label");
const says = (id: string) => screen.queryByTestId(id)?.textContent ?? null;
const leadToNew = async () => {
  await press(field().getByRole("combobox", { name: "Leads to" }));
  await press(
    screen
      .getAllByRole("option")
      .find((one) => /new state/i.test(one.textContent ?? ""))!,
  );
  await settle();
};
/** Where the two boxes on Return lead. */
const intoOwn = () =>
  ways()
    .filter((one) => one.includes(" press enter "))
    .map((one) => one.split(" ")[3])
    .sort();

test("the field says that several boxes lead through, and gives one its own", async () => {
  await show(SHARED);
  await openBox("press ↩", 1);
  expect(says("shared-release")).toBeNull();
  const before = title();
  await openBox("release ↩");
  expect(says("shared-release")).toContain("2 boxes lead through this release");
  const own = buttons(OWN).map((one) => one.textContent);
  expect(own).toHaveLength(2);
  // The one whose field was open before is the first.
  expect(own[0]).toBe(`Own Release Only after ${before}`);
  await press(buttons(OWN)[0]);
  await settle();
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({ op: "own_state", edit: null });
  expect(ways()).toContain("10 release enter 0");
  expect(ways()).toContain("9 release enter 0");
  expect(intoOwn()).toEqual(["10", "9"]);
  // Its own release is open, and is that of one box now.
  expect(title()).toMatch(/release/i);
  expect(says("shared-release")).toBeNull();
  await leadToNew();
  expect(says("shared-release-asked")).toBeNull();
  expect(ways()).toContain("10 release enter 11");
  expect(ways()).toContain("9 release enter 0");
});

test("another target changes nothing until one said for which box", async () => {
  await show(SHARED);
  await openBox("press ↩");
  await openBox("release ↩");
  const before = ways();
  await leadToNew();
  expect(sent).toEqual([]);
  expect(ways()).toEqual(before);
  expect(says("shared-release-asked")).toContain("Not changed yet");
  expect(buttons(FOR_ALL)).toHaveLength(1);
  await press(buttons(ONLY)[0]);
  await settle();
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({
    op: "own_state",
    edit: { op: "set_target" },
  });
  expect(ways()).toContain("10 release enter 11");
  expect(ways()).toContain("9 release enter 0");
  expect(intoOwn()).toEqual(["10", "9"]);
  expect(title()).toMatch(/release/i);
  expect(says("shared-release")).toBeNull();
  // One step for "Undo".
  await press(field().getByRole("button", { name: "Undo" }));
  await settle();
  expect(ways()).toEqual(before);
});

test("another target for all of them is the change as it was", async () => {
  await show(SHARED);
  await openBox("release ↩");
  await leadToNew();
  // Nobody comes back to rest there, for any of them.
  expect(says("leaves-no-way-to-rest")).toContain("No key leads back to rest");
  await press(buttons(FOR_ALL)[0]);
  await settle();
  expect(sent.map(({ op }) => op)).toEqual(["set_target"]);
  expect(ways()).toContain("9 release enter 10");
});

test("a release of one box is changed without a question", async () => {
  await show(SHARED);
  await openBox("release F2");
  expect(says("shared-release")).toBeNull();
  await leadToNew();
  expect(says("shared-release-asked")).toBeNull();
  expect(sent.map(({ op }) => op)).toEqual(["set_target"]);
});

test("Delete Box asks for which box, and says what comes of all", async () => {
  await show(SHARED);
  await openBox("release ↩");
  const before = ways();
  await press(buttons(/^Delete Box$/)[0]);
  await settle();
  expect(sent).toEqual([]);
  expect(ways()).toEqual(before);
  expect(says("leaves-no-way-to-rest")).toMatch(
    /For All: 2 boxes.*No key leads back to rest.*no dictation starts/,
  );
  await act(async () => {
    fireEvent.keyDown(document.body, { key: "Escape" });
  });
  await settle();
  expect(says("shared-release-asked")).toBeNull();
  expect(ways()).toEqual(before);

  await openBox("release ↩");
  await press(buttons(/^Delete Box$/)[0]);
  await settle();
  await press(buttons(ONLY)[0]);
  await settle();
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({
    op: "own_state",
    edit: { op: "remove_exit" },
  });
  // The others end as before; one of the two leads to a state of its own.
  expect(ways()).toContain("9 release enter 0");
  expect(intoOwn()).toEqual(["10", "9"]);
});

for (const name of ["Backspace", "Delete"])
  test(`${name} in the picture asks there too`, async () => {
    await show(SHARED);
    // The mouse takes the mark there, Escape leaves the form.
    await openBox("release ↩");
    const key = async (name: string) => {
      await act(async () => {
        fireEvent.keyDown(document.activeElement ?? document.body, {
          key: name,
        });
      });
      await settle();
    };
    await key("Escape");
    await act(async () => screen.getByTestId("workflow-picture").focus());
    const before = ways();
    await key(name);
    expect(sent).toEqual([]);
    expect(ways()).toEqual(before);
    expect(title()).toMatch(/release ↩/);
    expect(says("shared-release")).toStartWith("2 boxes lead through");
    await press(buttons(/^Delete Box$/)[0]);
    await settle();
    expect(sent).toEqual([]);
    expect(buttons(FOR_ALL)).toHaveLength(1);
  });

test("of many boxes six have their button at once", async () => {
  const states = [2, 3, 4, 5, 6, 7, 8];
  await show(
    made([
      [0, "press", "f1", 1],
      [1, "release", "f1", 2],
      ...states.slice(1).flatMap((to): Way[] => [
        [to - 1, "press", `f${to}`, to + 20],
        [to + 20, "release", `f${to}`, to],
      ]),
      ...states.map((from): Way => [from, "press", "enter", 9]),
      [9, "release", "enter", 0],
    ]),
  );
  // The last of them stands first all the same.
  await openBox("press ↩", 6);
  const last = title();
  await openBox("release ↩");
  expect(says("shared-release")).toContain("7 boxes lead through this release");
  expect(buttons(OWN)).toHaveLength(6);
  expect(buttons(OWN)[0].textContent).toContain(last!);
  await press(buttons(/^Show All$/)[0]);
  expect(buttons(OWN)).toHaveLength(7);
  expect(buttons(/^Show All$/)).toHaveLength(0);
});

/** `workflow` with commands from outside, each from one state to another. */
const withCommands = (
  workflow: Pretended,
  commands: [from: number, keys: string, to: number][],
): Pretended => ({
  ...workflow,
  exits: [
    ...workflow.exits,
    ...commands.map(([from, keys, to], nr) => ({
      ...workflow.exits[0],
      id: `command-${nr}`,
      from,
      on: "command",
      keys,
      to,
      steps: [],
    })),
  ],
});
const LEAD = /^(.*) leads? through this release\. What you change here/;
/** What the field says leads through the release: how many boxes and commands. */
const counted = (text: string | null) => {
  const what = LEAD.exec(text ?? "")?.[1] ?? "";
  const nr = (of: RegExp) => Number(of.exec(what)?.[1] ?? 0);
  return { boxes: nr(/(\d+) box/), commands: nr(/(\d+) command/) };
};
const showAll = async () => {
  for (const one of buttons(/^Show All$/)) await press(one);
};

describe("everywhere stands the same number, that of the boxes one can choose", () => {
  // Return is pressed in three states; into state 10 lead the hold time that
  // two of them share, and the third press.
  const HELD = made([
    [0, "press", "f1", 1],
    [1, "release", "f1", 2],
    [2, "press", "f2", 4],
    [4, "release", "f2", 3],
    [3, "press", "f3", 5],
    [5, "release", "f3", 6],
    [2, "press", "enter", 9],
    [3, "press", "enter", 9],
    [9, "release", "enter", 0],
    [9, "time", "enter", 10],
    [6, "press", "enter", 10],
    [10, "release", "enter", 2],
  ]);
  const count = async (n: number) => {
    await openBox("release ↩", n);
    return {
      ...counted(says("shared-release")),
      buttons: buttons(OWN).length,
    };
  };

  test("not how often the key is pressed", async () => {
    await show(HELD);
    const both = [await count(0), await count(1)];
    expect(both).toEqual([
      { boxes: 2, commands: 0, buttons: 2 },
      { boxes: 2, commands: 0, buttons: 2 },
    ]);
  });

  test("commands from outside stand behind it, in the text, on the button and in the question", async () => {
    await show(
      withCommands(SHARED, [
        [2, "stop", 9],
        [3, "stop", 9],
        [3, "cancel", 9],
        [3, "toggle", 0],
      ]),
    );
    await openBox("release ↩");
    const all = "2 boxes and 3 commands from outside";
    expect(says("shared-release")).toStartWith(
      `${all} lead through this release. What you change here goes for all of them.`,
    );
    expect(buttons(OWN)).toHaveLength(2);
    await press(buttons(/^Delete Box$/)[0]);
    await settle();
    expect(buttons(ONLY)).toHaveLength(2);
    expect(buttons(/^For All/).map((one) => one.textContent)).toEqual([
      `For All: ${all}`,
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("one command is one", async () => {
    await show(withCommands(SHARED, [[2, "stop", 9]]));
    await openBox("release ↩");
    expect(says("shared-release")).toStartWith(
      "2 boxes and 1 command from outside lead through this release.",
    );
  });

  test("one box and commands are said, and nothing is asked", async () => {
    await show(
      withCommands(SHARED, [
        [2, "stop", 4],
        [3, "stop", 4],
      ]),
    );
    await openBox("release F2");
    expect(says("shared-release")).toBe(
      "1 box and 2 commands from outside lead through this release. What you change here goes for all of them.",
    );
    expect(buttons(OWN)).toHaveLength(0);
    await leadToNew();
    expect(says("shared-release-asked")).toBeNull();
    expect(sent.map(({ op }) => op)).toEqual(["set_target"]);
  });

  test("a key that is let go of there too has its own ways", async () => {
    // Into state 9 lead Return and F4, each with its own release.
    await show(
      made([
        [0, "press", "f1", 1],
        [1, "release", "f1", 2],
        [2, "press", "f2", 4],
        [4, "release", "f2", 3],
        [2, "press", "enter", 9],
        [3, "press", "enter", 9],
        [2, "press", "f4", 9],
        [9, "release", "enter", 0],
        [9, "release", "f4", 3],
      ]),
    );
    expect(await count(0)).toEqual({ boxes: 2, commands: 0, buttons: 2 });
    await openBox("release F4");
    expect(says("shared-release")).toBeNull();
  });

  test("the box before it says the same", async () => {
    await show(
      withCommands(SHARED, [
        [2, "stop", 9],
        [3, "stop", 9],
      ]),
    );
    // The program says where the new key is let go of beside others.
    mockCommand("foreseeWorkflowEdit", async (_scope, edit) => {
      const said = foreseenBy(stored, edit as unknown as WorkflowEdit);
      if (said.status === "error") return said;
      const state = { circle: 9, number: null };
      return ok({ ...said.data, shared: [{ state, others: 12 }] });
    });
    await openBox("press ↩");
    expect(says("key-shared-state")).toMatch(
      /^Other ways lead to state \d+ too, 2 boxes and 2 commands from outside in all\. There the new key gets a release of its own\.$/,
    );
    expect(rawTextIn()).toEqual([]);
  });

  for (const os of ["macos", "windows", "linux"] as const)
    test(`at every release of the factory's workflow for ${os}`, async () => {
      setOsType(os);
      await show(FACTORY[os]);
      const drawn = await drawnOf(stored, os);
      const seen = [];
      for (const { id, from, keys } of stored.exits.filter(
        ({ on }) => on === "release",
      )) {
        const box = drawn.boxes.find(({ exits }) => exits.includes(id));
        if (!box) continue;
        await openAt(
          screen
            .getByTestId("workflow-picture")
            .querySelector(`svg [data-box="${box.k}"]`)!,
        );
        await showAll();
        const said = counted(says("shared-release"));
        const own = buttons(OWN).length;
        const into = stored.exits.filter(
          (exit) => exit.to === from && exit.from !== from,
        );
        const commands = into.filter(({ on }) => on === "command").length;
        const at = `${keys} in ${from}`;
        // As many as have a button; one alone has none, and is said only where
        // commands lead there too.
        expect([at, said.boxes]).toEqual([
          at,
          own > 0 ? own : commands > 0 ? 1 : 0,
        ]);
        expect([at, own === 1]).toEqual([at, false]);
        expect([at, said.commands]).toEqual([
          at,
          said.boxes > 0 ? commands : 0,
        ]);
        // Never more than the file has.
        expect(said.boxes).toBeLessThanOrEqual(into.length - commands);
        if (own === 0) continue;
        await press(buttons(/^Delete Box$/)[0]);
        await settle();
        await showAll();
        const text = LEAD.exec(says("shared-release")!)![1];
        expect([at, buttons(ONLY).length]).toEqual([at, own]);
        expect(
          buttons(/^For All/).map((one) => one.textContent?.split(/ [–—] /)[0]),
        ).toEqual([`For All: ${text}`]);
        seen.push(at);
        await act(async () => {
          fireEvent.keyDown(document.body, { key: "Escape" });
        });
        await settle();
      }
      expect(seen.length).toBeGreaterThan(0);
    });
});
