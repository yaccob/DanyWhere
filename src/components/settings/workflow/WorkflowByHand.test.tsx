// DanyWhere: everything one does in the workflow's diagram, once with the
// keyboard alone and once with the mouse (user, 2026-12-23: "dass alles ohne
// Maus über Tasten zu bedienen ist"): a workflow is taken down box by box and
// comes back, one is built up and taken down again, and a large one changed.
// Both ways hand the program the same changes and leave the same stored.
//
// What the program answers is the program's own: `testdata/byHand.json` holds
// each change with what the core made of it, and the core's test
// `workflow/tests/by_hand.rs` holds that it still does. A changed sequence is
// recorded anew, one with a large workflow for minutes, with the core's test
// program, built by
// `cargo test -p danywhere-core --lib --no-run`:
// `DANYWHERE_CORE_TESTS=<that program> bun test WorkflowByHand`. What a state
// recorded before looks like is kept meanwhile; where the program shows it
// otherwise by now, the core's test writes the file anew, with
// `DANYWHERE_WRITE_WORKFLOW_VIEWS=1`.
import { expect, setDefaultTimeout, test } from "bun:test";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
} from "@testing-library/react";
import { ADD_ACTION } from "@/test/keyForm";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import i18n from "@/i18n";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import { err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { drawnAlone } from "@/test/workflowWays";
import { STATES_BY_KEYS } from "./workflowEdits";
import type { Chosen } from "./followPicture";
import {
  atRest,
  circlesInPlace,
  walk,
  type Stand,
  type Step,
} from "./pictureWalk";
import { WorkflowSettings } from "./WorkflowSettings";

// Recording plays each sequence anew with every change.
setDefaultTimeout(process.env.DANYWHERE_CORE_TESTS ? 7_200_000 : 600_000);

// ---- the program's side -----------------------------------------------------

type Change = { edit: unknown } | { undo_of: number };
interface Hands {
  hands: Record<
    string,
    {
      state?: string;
      steps: {
        change: Change;
        told?: unknown;
        refused?: string | null;
        state?: string;
      }[];
    }
  >;
  parameters?: WorkflowEditing["parameters"];
  states?: Record<string, { view: WorkflowView; editing: WorkflowEditing }>;
}

const FILE = fileURLToPath(new URL("./testdata/byHand.json", import.meta.url));
const read = (): Hands => JSON.parse(readFileSync(FILE, "utf8"));
let hands = read();
const recorder = process.env.DANYWHERE_CORE_TESTS;

/** The sequence being played, and how many of its changes are made. */
let playing = "";
let made = 0;
/** The state the page read last. */
let given = "";
const steps = () => hands.hands[playing].steps;
/** What is stored now, by its checksum. */
const stored = () =>
  (made ? steps()[made - 1].state : hands.hands[playing].state)!;

/** Has the core make what `change` leaves, as the sequence's next. */
const record = (change: Change) => {
  steps().splice(made, Infinity, { change });
  writeFileSync(FILE, JSON.stringify(hands));
  const run = Bun.spawnSync([recorder!, "workflow::tests::by_hand"], {
    cwd: fileURLToPath(
      new URL("../../../../src-tauri/crates/danywhere-core", import.meta.url),
    ),
    env: { ...process.env, DANYWHERE_WRITE_WORKFLOW_VIEWS: "added" },
  });
  if (!run.success) throw new Error(run.stdout.toString());
  hands = read();
};

const answer = (edit: unknown) => {
  const asked = edit as { undo_of?: number };
  const change: Change =
    asked.undo_of === undefined ? { edit } : { undo_of: asked.undo_of };
  if (recorder && !Bun.deepEquals(steps()[made]?.change, change))
    record(change);
  expect(change).toEqual(steps()[made]?.change);
  const { told, refused } = steps()[made];
  made += 1;
  return refused
    ? err(refused)
    : ok({ told: told as never, undo: { undo_of: made - 1 } as never });
};

const open = async (name: string) => {
  cleanup();
  setOsType("macos");
  playing = name;
  made = 0;
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: 1000,
      clientHeight: 600,
      width: 1000,
    },
  });
  mockCommand("getWorkflowView", async () =>
    ok(structuredClone(hands.states![stored()].view)),
  );
  mockCommand("getWorkflowEditing", async () => {
    given = stored();
    return {
      ...structuredClone(hands.states![given].editing),
      parameters: hands.parameters!,
    };
  });
  // What a change takes along the page says once it is made; here the program
  // foresees nothing beside it.
  mockCommand("foreseeWorkflowEdit", async () =>
    ok({
      told: { kind: "changed" as const },
      stays: [],
      stays_to: [],
      without_end: [],
      shared: [],
      handing_on: 0,
      pressed_at: 0,
    }),
  );
  mockCommand("editWorkflow", async (_scope, edit) => answer(edit));
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};

// ---- what the page shows ----------------------------------------------------

const frame = () => screen.getByTestId("workflow-picture");
const drawing = drawnAlone;
const field = () => screen.queryByTestId("workflow-field");
const mark = (at: Chosen) =>
  frame().querySelector(
    `[data-testid=workflow-marks] ${at.kind === "box" ? `[data-box="${at.k}"]` : `[data-state="${at.id}"]`}`,
  )!;

/** A box as the list below the diagram says it. */
interface Row {
  k: number;
  from: number;
  event: string;
  does: string;
  /** The circle its line goes to. */
  to: number;
  /** Where one is said to be then: that circle, or the one after it where it
   * holds only while the key is down. */
  lands: number;
}
const numberIn = (text: string) => Number(/\d+/.exec(text)?.[0] ?? 0);
const rows = (): Row[] =>
  [...screen.getByTestId("workflow-list").querySelectorAll("tbody tr")].map(
    (row) => {
      const cells = [...row.children];
      const text = (i: number) => cells[i].textContent!.trim();
      const opens = row.querySelector<HTMLElement>('[data-opens^="box"]')!;
      const [lands, whileDown] = text(3)
        .replace(/\)$/, "")
        .split(" (while the key is down: ");
      return {
        k: numberIn(opens.dataset.opens!),
        from: numberIn(text(0)),
        event: text(1).replace(/\s*\(doesn't work here\)$/, ""),
        does: text(2),
        to: numberIn(whileDown ?? lands),
        lands: numberIn(lands),
      };
    },
  );
const isRow = (row: Row, want: Partial<Row>) =>
  Object.entries(want).every(
    ([name, value]) => row[name as keyof Row] === value,
  );
const theRow = (want: Partial<Row>): Row => {
  const found = rows().find((row) => isRow(row, want));
  if (!found)
    throw new Error(
      `no box ${JSON.stringify(want)} in ${JSON.stringify(rows())}`,
    );
  return found;
};

/** The circles drawn: each one's id in the picture and its number. */
const circles = () =>
  [
    ...screen
      .getByTestId("workflow-svg")
      .querySelectorAll<SVGElement>("[data-state]"),
  ]
    .map((state) => ({
      id: Number(state.getAttribute("data-state")),
      number: numberIn(state.textContent!),
    }))
    .sort((a, b) => a.number - b.number);
const stateId = (number: number) =>
  circles().find((state) => state.number === number)!.id;

/** What the picture shows, read from its marks, as far as walking asks. */
const drawnNow = (): Drawn => {
  const n = (e: Element, name: string) => Number(e.getAttribute(name));
  const marks = frame().querySelector("[data-testid=workflow-marks]")!;
  return {
    boxes: rows().flatMap((row) => {
      const at = marks.querySelector(`[data-box="${row.k}"]`);
      // While a target is chosen no box can be.
      if (!at) return [];
      return {
        ...row,
        to: row.to || null,
        at: { x: n(at, "x"), y: n(at, "y"), width: 0, height: 0 },
      };
    }),
    states: circles().map((one) => {
      const at = marks.querySelector(`[data-state="${one.id}"]`)!;
      const r = n(at, "r");
      return {
        ...one,
        at: { x: n(at, "cx") - r, y: n(at, "cy") - r, width: 2 * r },
      };
    }),
  } as unknown as Drawn;
};

/** Whether the picture of one stored state is the other's: a key going up
 * is drawn whether it leads on to a circle that shows the same or is no exit
 * any more. */
const pictures = new Map<string, Promise<string>>();
const pictureOf = (state: string) => {
  if (!pictures.has(state))
    pictures.set(
      state,
      drawView(hands.states![state].view, "macos", i18n.t as never).then(
        ({ svg }) => svg,
      ),
    );
  return pictures.get(state)!;
};
const drawnAlike = async (one: string, other: string) =>
  (await pictureOf(one)) === (await pictureOf(other));

/** Waits until the page shows what the last change left, `was` stored and
 * `before` drawn before it. */
const drawnAgain = async (before: string, was: string) => {
  if (steps()[made - 1]?.refused) return;
  await waitFor(() => expect(given).toBe(stored()), { timeout: 60_000 });
  if (!(await drawnAlike(was, stored())))
    await waitFor(() => expect(drawing() === before).toBe(false), {
      timeout: 60_000,
    });
  await settle();
};

// ---- the two ways -----------------------------------------------------------

/** The keys that work on what has the focus, as the window on macOS has
 * them: Enter presses a button, and a Tab the page leaves to the browser
 * passes every button and check box over (`tabOrder.ts`). */
const key = async (name: string, init: KeyboardEventInit = {}) => {
  const on = (document.activeElement ?? document.body) as HTMLElement;
  await act(async () => {
    const goesOn = fireEvent.keyDown(on, { key: name, ...init });
    if (goesOn && name === "Enter" && on.matches("button")) fireEvent.click(on);
    if (goesOn && name === "ArrowRight" && on.matches("[type=radio]")) {
      const { name: group } = on as HTMLInputElement;
      const all = [...document.querySelectorAll("input")].filter(
        (one) => one.name === group,
      );
      const next = all[(all.indexOf(on as HTMLInputElement) + 1) % all.length];
      next.focus();
      fireEvent.click(next);
    }
    if (goesOn && name === "Tab") {
      const all = [
        ...document.querySelectorAll<HTMLElement>(
          'input:not([type="checkbox"], [type="radio"]):not([disabled]), summary, [tabindex="0"]',
        ),
      ].filter((one) => !one.closest("[hidden], .hidden, .invisible"));
      // From what is no stop itself on to the next one after it.
      const after = (one: Element) =>
        on.compareDocumentPosition(one) & Node.DOCUMENT_POSITION_FOLLOWING;
      const at = all.indexOf(on);
      const next = init.shiftKey
        ? all[at - 1]
        : at < 0
          ? all.find(after)
          : all[at + 1];
      next?.focus();
    }
    fireEvent.keyUp(document.activeElement ?? document.body, {
      key: name,
      ...init,
    });
  });
  await settle();
};
const labelOf = (input: HTMLInputElement) =>
  input.labels?.[0]?.textContent ?? "";
const focusName = () => {
  const on = document.activeElement;
  if (on instanceof HTMLInputElement) return labelOf(on);
  return on?.getAttribute("aria-label") ?? on?.textContent ?? "";
};
/** Tab on to the control called `name`, or back where it lies behind. */
const tabTo = async (name: string | RegExp) => {
  for (const shiftKey of [false, true])
    for (let i = 0; i < 40; i++) {
      if (isCalled(focusName(), name)) return;
      await key("Tab", { shiftKey });
      if (!field()?.contains(document.activeElement)) break;
    }
  throw new Error(`Tab doesn't reach ${name}; it is on ${focusName()}`);
};
const ARROW: Record<Step, string> = {
  right: "ArrowRight",
  left: "ArrowLeft",
  up: "ArrowUp",
  down: "ArrowDown",
  rest: "Home",
};
const sameAt = (a: Chosen, b: Chosen) =>
  JSON.stringify(a) === JSON.stringify(b);
/** The arrows that lead to `to`, the fewest. */
const wayTo = (drawn: Drawn, from: Stand, to: Chosen): Step[] => {
  const seen = new Set([JSON.stringify(from)]);
  let edge: [Stand, Step[]][] = [[from, []]];
  while (edge.length) {
    const next: typeof edge = [];
    for (const [stand, way] of edge) {
      if (sameAt(stand.at, to)) return way;
      for (const step of ["right", "down", "up", "left"] as const) {
        const there = walk(drawn, stand, step);
        const name = JSON.stringify(there.at);
        if (seen.has(name)) continue;
        seen.add(name);
        next.push([there, [...way, step]]);
      }
    }
    edge = next;
  }
  throw new Error("no way there");
};

const isCalled = (is: string | null | undefined, name: string | RegExp) =>
  typeof name === "string" ? is === name : name.test(is ?? "");

interface Way {
  name: string;
  /** The picture is reached. */
  begin(): Promise<void>;
  /** Opens the field at a box, or at a circle for a new one. */
  open(at: Chosen): Promise<void>;
  /** Takes the box away. */
  remove(k: number): Promise<void>;
  undo(): Promise<void>;
  /** Presses the button called so in the field. */
  button(name: string | RegExp): Promise<void>;
  /** Chooses `label` in the list called so. */
  choose(name: string, label: string | RegExp): Promise<void>;
  /** Says in the picture that it leads to the circle, once the field's button
   * asks for one. */
  target(number: number): Promise<void>;
  /** Types `text` into the hold time's field, for this box alone. */
  holdHere(text: string): Promise<void>;
  close(): Promise<void>;
}

/** The field is open at a release several boxes lead to: with the mouse and
 * with the keyboard alike the page asks which of them is meant. */
const isForSeveral = () =>
  [...(field()?.querySelectorAll("button") ?? [])].some((one) =>
    one.textContent?.startsWith("Own Release Only after "),
  );
const FOR_ALL = /^For All: /;

const byKeys: Way = {
  name: "the keyboard",
  async begin() {
    document.body.focus();
    for (let i = 0; document.activeElement !== frame(); i++) {
      if (i > 40) throw new Error("Tab doesn't reach the picture");
      await key("Tab");
    }
  },
  async open(at) {
    await goTo(at);
    await key(at.kind === "box" ? "Enter" : "n");
    expect(field()!.contains(document.activeElement)).toBe(true);
  },
  async remove(k) {
    await goTo({ kind: "box", k });
    await key("Backspace");
    if (!isForSeveral()) return;
    await this.button("Delete Box");
    await this.button(FOR_ALL);
    // The field is gone with its box: Tab leads on to the picture.
    await this.begin();
  },
  async undo() {
    await key("z", { code: "KeyZ", metaKey: true });
  },
  async button(name) {
    await tabTo(name);
    await key("Enter");
  },
  async choose(name, label) {
    await tabTo(name);
    await key("Enter");
    const picked = () =>
      document.getElementById(
        document.activeElement!.getAttribute("aria-activedescendant") ?? "",
      )?.textContent;
    await key("Home");
    for (let i = 0; !isCalled(picked(), label); i++) {
      if (i > 60)
        throw new Error(
          `${name} has no ${label}: ${[...document.querySelectorAll("[role=option]")].map((one) => one.textContent).join(" | ")}`,
        );
      await key("ArrowDown");
    }
    await key("Enter");
  },
  async target(number) {
    await this.button("Choose in the Picture");
    expect(document.activeElement === frame()).toBe(true);
    await key("Home");
    // ↓ goes from circle to circle as they lie.
    const at = circlesInPlace(drawnNow()).findIndex(
      (one) => one.number === number,
    );
    for (let i = 0; i < at; i++) await key("ArrowDown");
    await key("Enter");
  },
  async holdHere(text) {
    await tabTo("Hold time (ms)");
    await act(async () => {
      fireEvent.change(document.activeElement!, { target: { value: text } });
    });
    await key("Tab");
    expect(focusName()).toStartWith("for all");
    await key("ArrowRight");
  },
  async close() {
    await key("Escape");
    expect(document.activeElement === frame()).toBe(true);
  },
};
const goTo = async (to: Chosen) => {
  const drawn = drawnNow();
  await key("Home");
  for (const step of wayTo(drawn, atRest(drawn)!, to)) await key(ARROW[step]);
  // The frame the keyboard has is around that very part.
  const at = mark(to);
  const stands = frame().querySelector("[data-stands]")!;
  const middle = (shape: Element) => {
    const n = (name: string) => Number(shape.getAttribute(name));
    return shape.tagName === "circle"
      ? [n("cx"), n("cy")]
      : [n("x") + n("width") / 2, n("y") + n("height") / 2];
  };
  expect(middle(stands).map(Math.round)).toEqual(middle(at).map(Math.round));
};

const click = async (at: Element) => {
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(at, where);
    fireEvent.mouseDown(at, where);
    fireEvent.pointerUp(at, where);
  });
  await settle();
};
const named = (
  role: string,
  name: string | RegExp,
  within: Element = field()!,
) =>
  [
    ...within.querySelectorAll<HTMLElement>(
      role === "button" ? "button:not([role])" : `[role=${role}]`,
    ),
  ].find((one) => {
    return isCalled(one.getAttribute("aria-label") ?? one.textContent, name);
  })!;
const byMouse: Way = {
  name: "the mouse",
  async begin() {},
  async open(at) {
    await click(mark(at));
    if (at.kind === "circle") await this.button("Add a Box");
  },
  async remove(k) {
    await click(mark({ kind: "box", k }));
    if (isNoExit()) return;
    const asks = isForSeveral();
    await press(named("button", "Delete Box"));
    if (asks) await this.button(FOR_ALL);
  },
  async undo() {
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
  },
  async button(name) {
    await press(named("button", name));
  },
  async choose(name, label) {
    await press(named("combobox", name));
    const option = [
      ...document.querySelectorAll<HTMLElement>("[role=option]"),
    ].find((one) => isCalled(one.textContent, label));
    if (!option) throw new Error(`${name} has no ${label}`);
    await press(option);
  },
  async target(number) {
    await press(named("button", "Choose in the Picture"));
    await click(mark({ kind: "circle", id: stateId(number) }));
  },
  async holdHere(text) {
    const called = (name: string) =>
      [...field()!.querySelectorAll("input")].find(
        (one) => labelOf(one) === name,
      )!;
    await act(async () => {
      called("Hold time (ms)").focus();
      fireEvent.change(called("Hold time (ms)"), { target: { value: text } });
    });
    await press(called("only here"));
  },
  async close() {
    if (field()) await press(named("button", "Close"));
  },
};

/** Plays `name` both ways and holds what each leaves stored. */
const bothWays = (
  name: string,
  play: (way: Way) => Promise<void>,
  back = true,
) => {
  const left: Record<string, string[]> = {};
  for (const way of [byKeys, byMouse])
    test(`${name}, with ${way.name}`, async () => {
      await open(name.split(":")[0]);
      const before = stored();
      await way.begin();
      left[way.name] = [];
      await play(way);
      if (back) expect(stored()).toBe(before);
      expect(made).toBe(steps().length);
      left[way.name] = steps().map(({ state }) => state!);
      expect(rawTextIn()).toEqual([]);
      if (way === byMouse)
        expect(left[byMouse.name]).toEqual(left[byKeys.name]);
    });
};

/** Runs `change` and waits for its picture. */
const changing = async (change: () => Promise<void>) => {
  const before = drawing();
  const [was, left] = [made, stored()];
  await change();
  expect(made).toBe(was + 1);
  expect(steps()[was].refused ?? null).toBe(null);
  await drawnAgain(before, left);
};

/** The field says of a key going up where nothing waits for it that it is no
 * exit: there is nothing to take away. */
const isNoExit = () =>
  field()?.textContent?.includes("the key only goes up") ?? false;

/** The box whose removal the program answered next, if one was. */
const answered = async (): Promise<Row | undefined> => {
  const { change } = steps()[made] ?? {};
  const edit = (change as { edit?: { op: string } } | undefined)?.edit;
  const text = JSON.stringify(edit ?? null);
  if (!text.includes('"remove_exit"')) return undefined;
  const exits = [...text.matchAll(/"exit":"(\w+)"/g)].map(([, id]) => id);
  const drawn = await drawView(
    hands.states![stored()].view,
    "macos",
    i18n.t as never,
  );
  const box = drawn.boxes.find((one) => exits.includes(one.exits[0]));
  return rows().find((row) => row.k === box?.k);
};

/** The page says of the last change, made to the state `was`, every state that
 * left the picture beside the box taken away with its keys, of many how many
 * boxes each had, or that nothing did. What left it is read from the pictures,
 * not from what the program told. */
const saysWhatWent = async (was: string) => {
  const draw = (state: string) =>
    drawView(hands.states![state].view, "macos", i18n.t as never);
  const [before, after] = [await draw(was), await draw(stored())];
  const circles = new Set(after.states.flatMap((state) => state.circles));
  const said = screen.getByTestId("workflow-message").title;
  const gone = before.states.filter(
    (state) => state.number && !state.circles.some((one) => circles.has(one)),
  );
  const areMany = gone.length > STATES_BY_KEYS;
  for (const { number } of gone) {
    const n = before.boxes.filter((box) => box.from === number).length;
    // Its name may stand behind its number.
    const boxes = !n
      ? ""
      : areMany
        ? `[^,;]* \\(${n} ${n === 1 ? "box" : "boxes"}\\)`
        : "[^,;(]* \\((tap|press|release|hold) ";
    expect(said).toMatch(new RegExp(`\\bstate ${number}\\b${boxes}`));
  }
  if (gone.length) expect(said).toEndWith("Undo brings it back.");
  // A box that went is said with the state it stood in.
  expect(said.match(/(?<!\bin )\bstate \d+/g)?.length ?? 0).toBe(gone.length);
  return said;
};

/** Takes the boxes away one by one, in the order the program answered, each
 * that it lets go, until none is left but those; how many changes. */
const takeDown = async (way: Way) => {
  const kept = new Set<string>();
  let changes = 0;
  for (;;) {
    const next =
      (await answered()) ??
      rows()
        .reverse()
        .find((row) => !kept.has(`${row.from} ${row.event}`));
    if (!next) return changes;
    const before = drawing();
    const [was, left] = [made, stored()];
    await way.remove(next.k);
    if (isNoExit() || steps()[made - 1].refused) {
      expect(made).toBe(isNoExit() ? was : was + 1);
      kept.add(`${next.from} ${next.event}`);
      await way.close();
      continue;
    }
    expect(made).toBe(was + 1);
    await drawnAgain(before, left);
    await saysWhatWent(left);
    changes += 1;
    kept.clear();
  }
};

bothWays("factory: every box goes and comes back", async (way) => {
  const changes = await takeDown(way);
  expect(changes > 5).toBe(true);
  for (let i = 0; i < changes; i++) await changing(() => way.undo());
});

// Seen in the app (2026-12-28): the state went with its name and its end, and
// the page said only "Saved.". A command from outside starts there, so the
// workflow keeps it.
test("named: a state that leaves the picture with the box before it is told by its name and its keys", async () => {
  await open("named");
  const tap = theRow({ from: 1, event: "release ⌃ Space" });
  await click(mark({ kind: "circle", id: stateId(tap.to) }));
  const name = [...field()!.querySelectorAll("input")].find(
    (one) => labelOf(one) === "Name of this state",
  )!;
  await changing(async () => {
    name.focus();
    await act(async () => {
      fireEvent.change(name, { target: { value: "Hands-free" } });
      name.blur();
    });
    await settle();
  });
  const left = stored();
  await changing(() =>
    byMouse.remove(theRow({ from: 1, event: "release ⌃ Space" }).k),
  );
  const said = await saysWhatWent(left);
  expect(said).toStartWith("Saved. ");
  expect(said).toContain(
    `No longer in the diagram: state ${tap.to} · Hands-free (tap ⌃ Space, press ⇥)`,
  );
  await changing(() => byMouse.undo());
  expect(stored()).toBe(left);
  expect(rawTextIn()).toEqual([]);
});

const A_NEW_STATE = "a new state";
/** Adds a key's tap at the circle `from`, two boxes: its key, what it does as
 * it goes down, if anything, and where it leads. */
const addAt = async (
  way: Way,
  { from, codes }: { from: number; codes: string[] },
  to: string | RegExp,
  does?: string | RegExp,
) => {
  await way.open({ kind: "circle", id: stateId(from) });
  await way.button("Choose Key");
  await pressKeys(...codes);
  await way.choose("Event", /^tap/);
  if (does) await way.choose(ADD_ACTION, does);
  await way.choose("Leads to", to);
  await changing(() => way.button("Add"));
  await way.close();
};
/** Changes the box: its field is opened, `change` made in it, and closed. */
const changeAt = async (
  way: Way,
  want: Partial<Row>,
  change: () => Promise<void>,
) => {
  await way.open({ kind: "box", k: theRow(want).k });
  await changing(change);
  await way.close();
};
/** Takes the last `n` changes back. */
const undoAll = async (way: Way, n: number) => {
  for (let i = 0; i < n; i++) await changing(() => way.undo());
};

const STARTS = /^start text recording/;
const ENDS = /^finish text recording, post-process, insert/;
bothWays(
  "small: the user's tapped keys built up on the page, box by box, and taken down again",
  async (way) => {
    // With the release of the end's key before rest, where the program has it.
    const rest = rows().length;
    expect([3, 4]).toContain(rest);
    // ⌥ Space tapped leads to a state, which is empty: the way back to rest is
    // a tap of its own.
    const ALT_SPACE = ["AltLeft", "Space"];
    await addAt(way, { from: 0, codes: ALT_SPACE }, A_NEW_STATE);
    const state = () => {
      const pressed = theRow({ from: 0, event: "press ⌥ Space" });
      const { to } = theRow({ from: pressed.to, event: "release ⌥ Space" });
      expect(pressed.lands).toBe(to);
      return to;
    };
    expect(rows().length).toBe(rest + 2);
    expect(rows().filter(({ from }) => from === state())).toEqual([]);
    await addAt(way, { from: state(), codes: ALT_SPACE }, /^rest/);
    expect(rows().length).toBe(rest + 4);
    const back = theRow({ from: state(), event: "press ⌥ Space" });
    expect(back.lands).toBe(0);
    expect(theRow({ from: back.to, event: "release ⌥ Space" }).to).toBe(0);
    // The space bar dictates there alone, and comes back.
    await addAt(way, { from: state(), codes: ["Space"] }, A_NEW_STATE, STARTS);
    const starts = theRow({ from: state(), event: "press Space" });
    const records = theRow({ from: starts.to, event: "release Space" }).to;
    expect(rows().length).toBe(rest + 6);
    expect(rows().filter(({ from }) => from === records)).toEqual([]);
    await addAt(
      way,
      { from: records, codes: ["Space"] },
      new RegExp(`^state ${state()}\\b`),
      ENDS,
    );
    expect(rows().length).toBe(rest + 8);
    expect(theRow({ from: records, event: "press Space" }).lands).toBe(state());
    // Its key is changed at the box that starts, whose release goes along,
    // and then at the one that ends.
    for (const [from, on] of [
      [state(), 2],
      [records, 4],
    ]) {
      await changeAt(way, { from, event: "press Space" }, async () => {
        await way.button("Change Key (Press and Release): Space");
        await pressKeys("ControlLeft", "KeyM");
      });
      const there = rows().filter(({ event }) => event.includes("⌃M"));
      expect(there.length).toBe(on);
    }
    // Down again to the last box, and all of it back.
    await takeDown(way);
    const kept = steps().slice(0, made);
    await undoAll(way, kept.filter(({ refused }) => !refused).length);
  },
);

bothWays("large: its boxes changed, taken away and added", async (way) => {
  expect(rows().length > 150).toBe(true);
  await changeAt(way, { from: 3, event: "hold ⌃⇧↩" }, () =>
    way.holdHere("450"),
  );
  await changeAt(way, { from: 3, event: "hold ⌃⇧↩" }, () => way.target(15));
  await changing(() => way.remove(theRow({ from: 0, event: "press ⌃⇧↩" }).k));
  await changing(() =>
    way.remove(theRow({ from: 0, event: "press ⇧ Space" }).k),
  );
  const codes = ["ControlLeft", "KeyG"];
  await addAt(way, { from: 0, codes }, A_NEW_STATE, STARTS);
  const starts = theRow({ from: 0, event: "press ⌃G" });
  const records = theRow({ from: starts.to, event: "release ⌃G" }).to;
  await addAt(way, { from: records, codes }, /^rest/, ENDS);
  await undoAll(way, 6);
});
