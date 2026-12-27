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
// `DANYWHERE_CORE_TESTS=<that program> bun test WorkflowByHand`.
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
import type { Chosen } from "./followPicture";
import {
  atRest,
  circlesInPlace,
  walk,
  type Stand,
  type Step,
} from "./pictureWalk";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(600_000);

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
    env: { ...process.env, DANYWHERE_WRITE_WORKFLOW_VIEWS: "1" },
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
  to: number;
}
const numberIn = (text: string) => Number(/\d+/.exec(text)?.[0] ?? 0);
const rows = (): Row[] =>
  [...screen.getByTestId("workflow-list").querySelectorAll("tbody tr")].map(
    (row) => {
      const cells = [...row.children];
      const text = (i: number) => cells[i].textContent!.trim();
      const opens = row.querySelector<HTMLElement>('[data-opens^="box"]')!;
      return {
        k: numberIn(opens.dataset.opens!),
        from: numberIn(text(0)),
        event: text(1).replace(/\s*\(doesn't work here\)$/, ""),
        does: text(2),
        to: numberIn(text(3)),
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
  /** Says in the picture that it leads to the circle, once the field asks,
   * by itself or by its button. */
  target(number: number): Promise<void>;
  /** Types `text` into the hold time's field, for this box alone. */
  holdHere(text: string): Promise<void>;
  close(): Promise<void>;
}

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
const named = (role: string, name: string | RegExp) =>
  [
    ...field()!.querySelectorAll<HTMLElement>(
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
  },
  async remove(k) {
    await click(mark({ kind: "box", k }));
    if (!isNoExit()) await press(named("button", "Remove Exit"));
  },
  async undo() {
    await press(screen.getByRole("button", { name: "Undo" }));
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
    // After its key was chosen the field of a new box asks by itself.
    const asks = named("button", "Choose in the Picture");
    if (!asks.closest("[hidden]")) await press(asks);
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
const isNoExit = () => field()?.textContent?.includes("isn't an exit") ?? false;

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
    changes += 1;
    kept.clear();
  }
};

bothWays("factory: every box goes and comes back", async (way) => {
  const changes = await takeDown(way);
  expect(changes > 5).toBe(true);
  for (let i = 0; i < changes; i++) await changing(() => way.undo());
});

/** Adds a box at the circle `from` that leads to `to`: its key, and what
 * else the field is told. */
const addAt = async (
  way: Way,
  { from, codes, to }: { from: number; codes: string[]; to: number },
  tell: () => Promise<void> = async () => {},
) => {
  await way.open({ kind: "circle", id: stateId(from) });
  await way.button("Choose Key");
  await pressKeys(...codes);
  // At rest what the key does comes first: it says which circles there are
  // to lead to.
  if (from !== 0) await way.target(to);
  await tell();
  if (from === 0) await way.target(to);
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

const STARTING = /^(press .*: )?start text recording$/;
const ENDS =
  "finish text recording, post-process (with earlier dictations), insert, space";
/** The box may name of the key only what isn't down already. */
const ENDING = new RegExp(`^press .*: ${ENDS.replace(/[()]/g, "\\$&")}$`);

bothWays("small: built up from one key and taken down again", async (way) => {
  expect(rows().length).toBe(3);
  // A second key that starts.
  await addAt(way, { from: 0, codes: ["ControlLeft", "KeyG"], to: 1 }, () =>
    way.choose("Does", STARTING),
  );
  // Where the recording runs on with no key down: a second key that ends it,
  // and one that leads into a circle of its own, with a way back.
  const runsOn = () => theRow({ event: "press ⌃ Space", to: 0 }).from;
  await addAt(
    way,
    { from: runsOn(), codes: ["ControlLeft", "KeyJ"], to: 0 },
    () => way.choose("Does", ENDING),
  );
  await addAt(
    way,
    { from: runsOn(), codes: ["ControlLeft", "KeyK"], to: 0 },
    async () => {
      await way.choose("Where the new exit leads", "a new state");
      await way.button("Choose Key");
      await pressKeys("ControlLeft", "KeyL");
      await way.choose("On the way back it does", ENDING);
    },
  );
  expect(rows().length > 20).toBe(true);
  // Its key, its steps and where it leads are changed.
  await changeAt(way, { from: runsOn(), event: "press ⌃J" }, async () => {
    await way.button("Change Key: ⌃J");
    await pressKeys("ControlLeft", "KeyM");
  });
  await changeAt(way, { from: runsOn(), event: "press ⌃M" }, () =>
    way.button("Remove “space”"),
  );
  await changeAt(way, { from: runsOn(), event: "press ⌃K" }, () =>
    way.target(runsOn()),
  );
  // Down again to the last box, and all of it back.
  await takeDown(way);
  expect(rows().length < 3).toBe(true);
  const kept = steps().slice(0, made);
  await undoAll(way, kept.filter(({ refused }) => !refused).length);
});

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
  await addAt(way, { from: 0, codes: ["ControlLeft", "KeyG"], to: 13 }, () =>
    way.choose("Does", STARTING),
  );
  await undoAll(way, 5);
});
