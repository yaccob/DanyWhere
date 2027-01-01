// DanyWhere: the diagram of the page "Workflow" by keyboard (user,
// 2026-12-23: "dass alles ohne Maus über Tasten zu bedienen ist"): one stop
// of the Tab key, a sentence that says where one stands, what each key does
// there, where one stands after a change, and that the part one stands on is
// in sight and stands out as under the pointer. Whole workflows built and
// taken down by keys are in `WorkflowByHand.test.tsx`, the ways of the
// arrows in `pictureWalk.test.ts`. The program's side is a stand-in that
// stores what an edit names and shows it in the next view.
import { beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type {
  EditableExit,
  WorkflowEditing,
  WorkflowStep,
  WorkflowView,
} from "@/bindings";
import i18n from "@/i18n";
import { useSettingsStore } from "@/stores/settingsStore";
import { beginKeyCapture } from "@/lib/keyCapture";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { circleBelow } from "@/test/circleBelow";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { drawView } from "@/lib/workflowDiagram/drawView";
import { rawTextIn } from "@/test/visible";
import { inPanel, openPanel, pressEscape } from "@/test/workflowPanels";
import { drawnAlone, standing } from "@/test/workflowWays";
import { EntryName } from "./EntryName";
import { WorkflowField } from "./WorkflowField";
import { WorkflowSettings } from "./WorkflowSettings";
import { asDrawn, type Step } from "./stepsOfExit";
import { leftBy } from "./testdata/pretendCore";
import stored from "./testdata/views.json";
import type { WorkflowEdit } from "./workflowEdits";

setDefaultTimeout(60_000);

const VIEWS = stored as unknown as Record<string, WorkflowView>;
const FACTORY = {
  earlier_dictations: false,
  pieces: {
    text: { along: true, after: "disabled" },
    context: { along: true, after: "kept" },
  },
};

let view: WorkflowView;
let refuses: string | null;

const editingOf = (view: WorkflowView): Partial<WorkflowEditing> => {
  const circleOf = (state: number | null) =>
    state === null ? 0 : view.diagram.states[state].circle;
  const exits = new Map<string, EditableExit>();
  for (const one of view.diagram.transitions)
    if (one.exit && !exits.has(one.exit))
      exits.set(one.exit, {
        id: one.exit,
        from: circleOf(one.from),
        on: one.on,
        keys: one.keys,
        ms: null,
        to: circleOf(one.to),
        steps: one.steps.map((step: WorkflowStep) => ({ do: step.action })),
        pieces: null,
        // As the program says it of a box that ends a recording.
        end: one.steps.some((step) => step.action === "stop_recording")
          ? `Ends(${one.exit})`
          : null,
        entry: null,
      } as unknown as EditableExit);
  const all = [...exits.values()];
  return {
    exits: all,
    circles: [...new Set([0, ...all.flatMap((e) => [e.from, e.to])])],
    circle_names: [],
    keys_at: [],
  };
};

const change = (edit: Record<string, unknown>) => {
  const all = view.diagram.transitions;
  if (edit.op === "several")
    for (const one of edit.edits as Record<string, unknown>[]) change(one);
  else if (edit.op === "remove_exit")
    view.diagram.transitions = all.filter((one) => one.exit !== edit.exit);
  else if (edit.op === "set_target") {
    const { circle } = edit.to as { circle: number };
    const to = view.diagram.states.findIndex((s) => s.circle === circle);
    for (const one of all)
      if (one.exit === edit.exit) one.to = circle === 0 ? null : to;
  } else if (edit.op === "set_steps_of_end") {
    for (const one of all)
      if (one.exit === edit.exit)
        one.steps = (edit.steps as Step[]).map(asDrawn);
  } else if (edit.op === "add_exit")
    all.push({
      ...structuredClone(all.find((one) => one.from === 1)!),
      on: "press",
      keys: edit.keys as string,
      main_key: "g",
      modifiers: ["ctrl"],
      exit: "added",
      to: null,
      steps: [],
    });
  else if (edit.op === "set_hold_ms") view.hold_ms = edit.ms as number;
  else view = structuredClone(edit.workflow) as WorkflowView;
};

const FRAME = { clientWidth: 1000, clientHeight: 500, width: 1000 };
beforeEach(() => {
  view = structuredClone(VIEWS["factory-macos"]);
  refuses = null;
  withSizes({ '[data-testid="workflow-picture"]': FRAME });
});

const show = async (editable = true, os: "macos" | "windows" = "macos") => {
  cleanup();
  setOsType(os);
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  mockCommand(
    "getWorkflowEditing",
    async () =>
      ({
        editable,
        runs: true,
        changed: false,
        hold_ms: view.hold_ms,
        own_entries: 0,
        defaults: FACTORY,
        factory: FACTORY,
        parameters: [],
        ...editingOf(view),
      }) as unknown as WorkflowEditing,
  );
  mockCommand("editWorkflow", async (_scope, edit) => {
    if (refuses) return err(refuses);
    const before = structuredClone(view);
    change(edit as Record<string, unknown>);
    const { exits } = editingOf(view);
    const left = leftBy(
      edit as unknown as WorkflowEdit,
      editingOf(before).exits!,
      exits!,
    );
    view.diagram.transitions = view.diagram.transitions.filter(
      ({ exit }) => !exit || left.some(({ id }) => id === exit),
    );
    return ok({
      told: { kind: "changed" as const },
      undo: { op: "replace", workflow: before } as never,
    });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await settle();
};

const frame = () => screen.getByTestId("workflow-picture");
const inPicture = () => document.activeElement === frame();
const picture = drawnAlone;
const field = () => screen.queryByTestId("workflow-field");
const inField = () => field()?.contains(document.activeElement) ?? false;
const sentence = () => screen.getByTestId("workflow-stand").textContent;
const keysShown = () => screen.getByTestId("workflow-keys").textContent;
const stands = () => frame().querySelectorAll("[data-stands]");
const strong = () => {
  const now = standing();
  return now ? [now] : [];
};
const edits = () => callsOf("editWorkflow").map(([, edit]) => edit);

/** A key pressed on what has the focus; whether the page left it to the
 * browser. */
const key = async (name: string, init: KeyboardEventInit = {}) => {
  let left = true;
  await act(async () => {
    const on = document.activeElement ?? document.body;
    left = fireEvent.keyDown(on, { key: name, ...init });
    fireEvent.keyUp(document.activeElement ?? document.body, {
      key: name,
      ...init,
    });
  });
  await settle();
  return left;
};
const keys = async (...names: string[]) => {
  for (const name of names) await key(name);
};
const enter = async () => {
  await act(async () => frame().focus());
};
const drawnAgain = async (before: string) => {
  await waitFor(() => expect(picture() === before).toBe(false), {
    timeout: 20_000,
  });
  await settle();
};

/** Where the box leads at which the first circle's key is let go of again. */
const ways = VIEWS["factory-macos"].diagram;
const TAPPED =
  ways.states[
    ways.transitions.find((one) => one.from === 1 && one.on === "release")!.to!
  ].circle;
const REST = "Rest (0), 1 transition.";
const CIRCLE =
  "State 1: text recording runs, held: Control+Space, 3 transitions.";
/** From rest to the box a tap goes over, whichever of the three it is; what
 * the sentence says there. */
const toTap = async () => {
  await enter();
  await keys("Home", "ArrowRight", "ArrowRight", "ArrowRight");
  let n = 1;
  for (; n < 3 && !sentence()!.startsWith("Release "); n++)
    await key("ArrowDown");
  const tap = `Release Control+Space: nothing. Leads to state ${TAPPED}. Transition ${n} of 3 from state 1.`;
  expect(sentence()).toBe(tap);
  return tap;
};
/** The number of the circle that lies below the one called `number`. */
const below = (number: number) =>
  circleBelow(
    [
      ...screen.getByTestId("workflow-svg").querySelectorAll("[data-state]"),
    ].map((one) => {
      const round = one.querySelector("circle")!;
      return {
        number: Number(one.querySelector("text")!.textContent),
        x: Number(round.getAttribute("cx")),
        y: Number(round.getAttribute("cy")),
      };
    }),
    number,
  );

test("the picture is one stop of the Tab key, and a sentence above it says where one stands, for the eye and a screen reader", async () => {
  await show();
  const stops = [
    ...frame().querySelectorAll<HTMLElement>("a, button, input, [tabindex]"),
  ];
  expect(stops.length).toBe(0);
  expect(frame().tabIndex).toBe(0);
  expect(frame().getAttribute("role")).toBe("application");
  // It stands there before the keyboard comes, and above the picture.
  const says = screen.getByTestId("workflow-stand");
  expect(says.textContent).toBe(REST);
  expect(says.getAttribute("aria-live")).toBe("polite");
  const after = says.compareDocumentPosition(frame());
  expect(after & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  const described = frame()
    .getAttribute("aria-describedby")!
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent);
  expect(described).toEqual([REST, keysShown()]);
  expect(stands().length).toBe(0);
  await enter();
  expect(stands().length).toBe(1);
  expect(rawTextIn()).toEqual([]);
});

test("the arrows follow the lines and go to the neighbours, Home to rest; Space, a letter and a combination stay whose they are", async () => {
  await show();
  await enter();
  await keys("ArrowRight", "ArrowRight");
  expect(sentence()).toBe(CIRCLE);
  await key("ArrowRight");
  const first = sentence();
  expect(first).toContain("Transition 1 of 3 from state 1.");
  await key("ArrowDown");
  expect(sentence()).toContain("Transition 2 of 3 from state 1.");
  await key("ArrowUp");
  expect(sentence()).toBe(first);
  await key("ArrowLeft");
  expect(sentence()).toBe(CIRCLE);
  await key("ArrowDown");
  expect(sentence()).toStartWith(`State ${below(1)}:`);
  await key("Home");
  expect(sentence()).toBe(REST);
  for (const [name, init] of [
    [" ", {}],
    ["x", {}],
    ["Escape", {}],
    ["ArrowRight", { metaKey: true }],
    ["ArrowRight", { ctrlKey: true }],
    ["ArrowRight", { altKey: true }],
    ["n", { metaKey: true }],
    ["n", { ctrlKey: true }],
    ["Backspace", { metaKey: true }],
  ] as [string, KeyboardEventInit][]) {
    expect([name, await key(name, init)]).toEqual([name, true]);
    expect(sentence()).toBe(REST);
  }
  expect(field() === null).toBe(true);
  expect(edits()).toEqual([]);
});

test("Enter opens the field with the keyboard in it, Escape leads back to the box; at a circle Enter opens the state and N the form of a new box, N at a box too", async () => {
  await show();
  const tap = await toTap();
  // Held down it opens it once and presses nothing in it.
  await act(async () => {
    fireEvent.keyDown(frame(), { key: "Enter" });
  });
  await settle();
  expect(inField()).toBe(true);
  const button = document.activeElement!;
  expect(button.getAttribute("aria-label")).toBe("Change Key: ⌃ Space");
  expect(await key("Enter", { repeat: true })).toBe(false);
  expect(document.activeElement === button).toBe(true);
  await key("Escape");
  expect(field() === null).toBe(true);
  expect(inPicture()).toBe(true);
  expect(sentence()).toBe(tap);

  await key("n");
  expect(screen.queryByTestId("workflow-add") !== null).toBe(true);
  expect(inField()).toBe(true);
  await key("Escape");
  expect(sentence()).toBe(tap);
  await key("ArrowLeft");
  expect(sentence()).toBe(CIRCLE);
  for (const [name, init, isNew] of [
    ["Enter", {}, false],
    ["N", {}, true],
    // A keyboard of another script has it where N lies.
    ["т", { code: "KeyN" }, true],
  ] as [string, KeyboardEventInit, boolean][]) {
    await key(name, init);
    expect(inField()).toBe(true);
    expect(field()!.getAttribute("aria-label")).toBe(
      isNew ? "New transition from state 1" : "State 1",
    );
    expect(screen.queryByTestId("workflow-add") !== null).toBe(isNew);
    await key("Escape");
    expect(inPicture()).toBe(true);
  }
  expect(edits()).toEqual([]);
});

for (const [name, os, undo] of [
  ["Backspace", "macos", { metaKey: true }],
  ["Delete", "windows", { ctrlKey: true }],
] as const)
  test(`${name} takes the box away without asking, one stands on its circle; ${os === "macos" ? "⌘Z" : "Ctrl+Z"} brings it back and one stands on it`, async () => {
    if (os === "windows") view = structuredClone(VIEWS["factory-windows"]);
    await show(true, os);
    await enter();
    await keys("ArrowRight", "ArrowRight", "ArrowRight");
    const box = sentence()!;
    const circle = Number(/state (\d+)\.$/.exec(box)![1]);
    const there = picture();
    await key(name);
    await drawnAgain(there);
    expect(sentence()).toStartWith(`State ${circle}: `);
    expect(inPicture()).toBe(true);
    expect(stands().length).toBe(1);
    // Wherever one went in between.
    await key("Home");
    const gone = picture();
    await key("z", { code: "KeyZ", ...undo });
    await drawnAgain(gone);
    expect(picture()).toBe(there);
    expect(sentence()).toBe(box);
    expect(inPicture()).toBe(true);
    expect(edits().length).toBe(2);
  });

test("a box that can't go says why and stays; a circle has nothing to take away", async () => {
  await show();
  const tap = await toTap();
  refuses = "breaks:key-twice";
  await key("Backspace");
  expect(screen.getByTestId("workflow-message").textContent).toMatch(
    /^Not saved: /,
  );
  expect(sentence()).toBe(tap);
  expect(inPicture()).toBe(true);
  // Held down it asks once.
  await key("Backspace", { repeat: true });
  expect(edits().length).toBe(1);
  await key("ArrowLeft");
  await key("Backspace");
  expect(edits().length).toBe(1);
});

test("a box added opens its field, from which Escape leads to it", async () => {
  await show();
  await enter();
  await keys("ArrowRight", "ArrowRight", "n");
  const before = picture();
  await press(screen.getByRole("button", { name: "Choose Key" }));
  await act(async () => {
    fireEvent.keyDown(window, { code: "ControlLeft", key: "Control" });
    fireEvent.keyDown(window, { code: "KeyG", key: "g" });
    fireEvent.keyUp(window, { code: "KeyG", key: "g" });
    fireEvent.keyUp(window, { code: "ControlLeft", key: "Control" });
  });
  await settle();
  for (const [name, option] of [
    ["Event", "press down"],
    ["Leads to", "a new state"],
  ]) {
    await press(within(field()!).getByRole("combobox", { name }));
    await press(screen.getByRole("option", { name: option }));
  }
  await press(screen.getByRole("button", { name: "Add" }));
  await drawnAgain(before);
  await waitFor(() => screen.getByTestId("workflow-box"));
  expect(inField()).toBe(true);
  expect(sentence()).toStartWith("Press Control+G: ");
  await key("Escape");
  expect(inPicture()).toBe(true);
  expect(sentence()).toStartWith("Press Control+G: ");
});

test("taken back while its field is open, a box takes the field along: the keyboard is in the picture again", async () => {
  await show();
  await toTap();
  await key("Enter");
  const before = picture();
  const [{ exit }] = view.diagram.transitions.filter(
    (one) => one.from === 1 && one.on === "release",
  );
  change({ op: "remove_exit", exit });
  await act(async () => {
    const { settings } = useSettingsStore.getState();
    useSettingsStore.setState({ settings: structuredClone(settings) });
  });
  await drawnAgain(before);
  expect(field() === null).toBe(true);
  expect(inPicture()).toBe(true);
  expect(sentence()).toStartWith("State 1: ");
});

test("after a template one stands on rest in the picture, whatever button opened it", async () => {
  await show();
  await toTap();
  mockCommand("applyWorkflowTemplate", async () => {
    view = structuredClone(VIEWS["one-start-key"]);
    return ok({ op: "replace" } as never);
  });
  const before = picture();
  await openPanel("template");
  const all = inPanel().getAllByRole("button");
  await press(all.find((one) => /^One key/.test(one.textContent!))!);
  await press(inPanel().getByRole("button", { name: "Use Template" }));
  await drawnAgain(before);
  expect(document.querySelector('[aria-modal="true"]') === null).toBe(true);
  expect(inPicture()).toBe(true);
  expect(sentence()).toStartWith("Rest (0), ");
});

test("drawn anew for another reason, one stays on the same box", async () => {
  await show();
  await enter();
  await keys("ArrowRight", "ArrowRight", "ArrowRight");
  const first = sentence()!;
  expect(first).toContain(" Transition 1 of 3 from state 1.");
  await keys("ArrowDown", "ArrowDown");
  const last = sentence()!;
  expect(last).toContain(" Transition 3 of 3 from state 1.");
  const before = picture();
  // The box at the top goes, by another window.
  const events = { Press: "press", Release: "release", Hold: "time" } as const;
  const on = events[first.split(" ")[0] as keyof typeof events];
  const gone = view.diagram.transitions.find(
    (one) => one.from === 1 && one.on === on,
  )!;
  change({ op: "remove_exit", exit: gone.exit });
  await act(async () => {
    const { settings } = useSettingsStore.getState();
    useSettingsStore.setState({ settings: structuredClone(settings) });
  });
  await drawnAgain(before);
  expect(sentence()).toBe(
    last.replace("Transition 3 of 3", "Transition 2 of 2"),
  );
  expect(inPicture()).toBe(true);
});

test("a box's target is chosen from circle to circle: Enter takes one, Escape leaves it as it was", async () => {
  await show();
  const tap = await toTap();
  await key("Enter");
  const pick = () =>
    screen.getByRole("button", { name: "Choose in the Picture" });
  await act(async () => pick().focus());
  await press(pick());
  expect(inPicture()).toBe(true);
  // It begins at the circle the box leads to now.
  expect(sentence()).toStartWith(`State ${TAPPED}: `);
  for (const name of [
    "ArrowUp",
    "ArrowLeft",
    "ArrowRight",
    "ArrowDown",
    "Home",
    "ArrowDown",
  ]) {
    await key(name);
    expect(sentence()).toMatch(/^(State \d+: |Rest )/);
  }
  // Nothing else is done there.
  for (const name of ["n", "Backspace", "Delete"]) await key(name);
  expect(edits()).toEqual([]);
  await key("Escape");
  expect(document.activeElement === pick()).toBe(true);
  expect(sentence()).toBe(tap);
  expect(edits()).toEqual([]);

  await press(pick());
  await key("Home");
  const before = picture();
  await key("Enter");
  await drawnAgain(before);
  expect(edits()).toEqual([
    { op: "set_target", exit: expect.any(String), to: { circle: 0 } },
  ]);
  expect(inField()).toBe(true);
  expect(sentence()).toContain("Leads back to rest. Transition ");
});

test("the part one stands on stands out as under the pointer, one of the two at a time, and the picture stays the drawer's", async () => {
  await show();
  const drawer = picture();
  await toTap();
  const byKeys = strong();
  expect(byKeys.length).toBe(1);
  const [marked] = stands();
  const n = (name: string) => Number(marked.getAttribute(name));
  const inner = frame().firstElementChild as HTMLElement;
  const wide = frame().querySelector("svg")!.getAttribute("viewBox")!;
  const scale = parseFloat(inner.style.width) / Number(wide.split(" ")[2]);
  const at = (x: number, y: number) => ({
    clientX: x * scale - frame().scrollLeft,
    clientY: y * scale - frame().scrollTop,
  });
  const move = (where: object) =>
    act(async () => {
      fireEvent.pointerMove(frame(), where);
    });
  // The pointer on the same box: the same lines, and no second frame.
  const onBox = at(n("x") + n("width") / 2, n("y") + n("height") / 2);
  await move(onBox);
  expect(strong()).toEqual(byKeys);
  expect(stands().length).toBe(0);
  // On rest, where every way begins: nothing recedes.
  const rest = frame().querySelector('[data-testid="workflow-marks"] circle')!;
  const c = (name: string) => Number(rest.getAttribute(name));
  await move(at(c("cx"), c("cy")));
  expect(strong()).toEqual([]);
  // The next key has it back, though the pointer lies there still.
  await keys("ArrowUp", "ArrowDown");
  expect(strong()).toEqual(byKeys);
  expect(stands().length).toBe(1);
  await move(at(c("cx"), c("cy")));
  expect(strong()).toEqual(byKeys);
  expect(picture()).toBe(drawer);
  // Elsewhere on the page nothing stands out.
  await act(async () => frame().blur());
  expect(strong()).toEqual([]);
  expect(stands().length).toBe(0);
});

test("a mouse that lies beside the picture means nothing as the page scrolls the picture under it, until it moves", async () => {
  await show();
  const at = { clientX: 20, clientY: 20 };
  await act(async () => {
    fireEvent.pointerMove(document.body, at);
  });
  await toTap();
  const lines = strong();
  expect(lines.length).toBe(1);
  await act(async () => {
    // As a browser tells of a picture that came under the pointer.
    fireEvent.pointerOver(frame(), at);
    fireEvent.pointerMove(frame(), at);
  });
  expect(stands().length).toBe(1);
  expect(strong()).toEqual(lines);
});

test("the part one stands on is wholly in sight at every step of a large workflow, however large it is shown", async () => {
  view = structuredClone(VIEWS["users-keys"]);
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: 420,
      clientHeight: 300,
      width: 420,
    },
  });
  await show();
  await enter();
  const inSight = () => {
    const inner = frame().firstElementChild as HTMLElement;
    const wide = frame().querySelector("svg")!.getAttribute("viewBox")!;
    const px = (text: string) => parseFloat(text) || 0;
    const scale = px(inner.style.width) / Number(wide.split(" ")[2]);
    const [shape] = stands();
    const n = (name: string) => Number(shape.getAttribute(name));
    const [x, y, w, h] =
      shape.tagName.toLowerCase() === "circle"
        ? [n("cx") - n("r"), n("cy") - n("r"), 2 * n("r"), 2 * n("r")]
        : [n("x"), n("y"), n("width"), n("height")];
    const left = px(inner.style.paddingLeft) - frame().scrollLeft + x * scale;
    const top = px(inner.style.paddingTop) - frame().scrollTop + y * scale;
    // One larger than the frame begins in it.
    const fits = (at: number, long: number, room: number) =>
      at >= 0 && (at + long <= room || long + 20 > room);
    return fits(left, w * scale, 420) && fits(top, h * scale, 300);
  };
  const way = [
    ..."rrdrrdrrdrrdrrdlluurrdrr".split("").map(
      (step) =>
        ({
          r: "ArrowRight",
          l: "ArrowLeft",
          u: "ArrowUp",
          d: "ArrowDown",
        })[step]!,
    ),
    "Home",
  ];
  for (let larger = 0; larger < 3; larger++) {
    for (const step of way) {
      await key(step);
      expect([sentence(), inSight()]).toEqual([sentence(), true]);
    }
    for (let i = 0; i < 6; i++) await key("+");
    expect(inSight()).toBe(true);
  }
  await key("0");
  expect(inSight()).toBe(true);
});

test("Shift and the arrows move the picture, + − and 0 change its size: one stays on the same part", async () => {
  await show();
  const tap = await toTap();
  for (let i = 0; i < 6; i++) await key("+");
  const { scrollLeft } = frame();
  await key("ArrowRight", { shiftKey: true });
  expect(frame().scrollLeft).toBe(scrollLeft + 48);
  await key("ArrowLeft", { shiftKey: true });
  expect(frame().scrollLeft).toBe(scrollLeft);
  await keys("-", "0");
  expect(sentence()).toBe(tap);
});

test("after a click the keyboard goes on from the box clicked; an arrow closes its field", async () => {
  await show();
  await toTap();
  await key("Home");
  const box = [
    ...frame().querySelectorAll("[data-testid=workflow-marks] [data-box]"),
  ];
  const where = { button: 0, clientX: 10, clientY: 10 };
  await act(async () => {
    fireEvent.pointerDown(box[0], where);
    fireEvent.mouseDown(box[0], where);
    fireEvent.pointerUp(box[0], where);
  });
  await settle();
  expect(field() !== null).toBe(true);
  const clicked = sentence();
  expect(clicked).toContain(" Transition 1 of ");
  await key("ArrowRight");
  expect(field() === null).toBe(true);
  expect(sentence()).toStartWith("State ");
  await key("ArrowLeft");
  expect(sentence()).toBe(clicked);
});

test("where the workflow can't be changed one walks and reads, and no key changes or opens anything", async () => {
  await show(false);
  const tap = await toTap();
  expect(keysShown()).not.toContain("delete");
  for (const name of ["Enter", "n", "Backspace", "Delete"]) await key(name);
  expect(field() === null).toBe(true);
  expect(edits()).toEqual([]);
  expect(sentence()).toBe(tap);
});

test("while a field records a key, the picture has none", async () => {
  await show();
  const tap = await toTap();
  const end = beginKeyCapture();
  for (const name of ["Home", "ArrowLeft", "Enter", "n", "Backspace"])
    await key(name);
  end();
  expect(sentence()).toBe(tap);
  expect(field() === null).toBe(true);
  expect(edits()).toEqual([]);
  await key("Home");
  expect(sentence()).toBe(REST);
});

test("what is typed in the field and left by Escape is stored", async () => {
  await show();
  await enter();
  await keys("ArrowRight", "ArrowRight", "ArrowRight");
  for (let i = 0; i < 3 && !sentence()!.startsWith("Hold "); i++)
    await key("ArrowDown");
  await key("Enter");
  const number = within(field()!).getByRole<HTMLInputElement>("spinbutton");
  await act(async () => {
    number.focus();
    fireEvent.change(number, { target: { value: "420" } });
  });
  await pressEscape();
  await settle();
  expect(edits()).toEqual([{ op: "set_hold_ms", ms: 420 }]);
  expect(inPicture()).toBe(true);
});

/** What has the focus, by its name or its label. */
const onNow = () => {
  const on = document.activeElement as HTMLElement;
  const label = on instanceof HTMLInputElement ? on.labels?.[0] : null;
  return (label ?? on).getAttribute("aria-label") ?? (label ?? on).textContent;
};
/** Presses Tab until the page leaves one to the browser, or `most` times. */
const tabs = async (most: number, init: KeyboardEventInit = {}) => {
  const seen: (string | null)[] = [];
  for (let i = 0; i < most; i++) {
    if (await key("Tab", init)) return [...seen, "the browser's"];
    seen.push(onNow());
  }
  return seen;
};

test("on macOS, whose windows skip buttons for Tab, the page goes to each control of a field, of its bars and of a window over it by itself", async () => {
  await show();
  await toTap();
  await key("Home");
  await keys("ArrowRight", "ArrowRight", "ArrowRight");
  for (let i = 0; i < 3 && !sentence()!.startsWith("Hold "); i++)
    await key("ArrowDown");
  await key("Enter");
  expect(onNow()).toBe("Change Key: ⌃ Space");
  // Of the two choices the one that holds is the stop, as in any window;
  // what is typed in the number replaces it.
  expect(await tabs(4)).toEqual([
    "+ Key",
    "Event",
    "Hold time (ms)",
    "for all",
  ]);
  expect((await tabs(20)).slice(-6)).toEqual([
    "Add an action",
    "Leads to",
    "Choose in the Picture",
    "Delete Transition",
    // The closed list below the picture is one stop; after it the page ends.
    "As a List",
    "the browser's",
  ]);
  expect(await tabs(1, { shiftKey: true })).toEqual(["Delete Transition"]);
  await key("Escape");
  expect(inPicture()).toBe(true);
  expect(await tabs(5, { shiftKey: true })).toEqual([
    "Fit Width",
    "Larger",
    "Smaller",
    "Compact View",
    "Find",
  ]);
  // A window over the page keeps the step in itself.
  await press(screen.getByRole("button", { name: "Template …" }));
  const dialog = document.querySelector('[aria-modal="true"]')!;
  await act(async () => dialog.querySelector("button")!.focus());
  const first = document.activeElement!;
  const names = await tabs(3);
  expect(new Set(names).size).toBe(3);
  expect(dialog.contains(document.activeElement)).toBe(true);
  expect(document.activeElement === first).toBe(false);
  expect(edits()).toEqual([]);
});

test("Windows and Linux go to every control by themselves; a combination with Tab and a field that records keep it on macOS too", async () => {
  await show(true, "windows");
  await enter();
  await keys("ArrowRight", "Enter");
  expect(await key("Tab")).toBe(true);
  expect(inField()).toBe(true);
  await show();
  await enter();
  await keys("ArrowRight", "Enter");
  const on = document.activeElement;
  for (const init of [{ altKey: true }, { ctrlKey: true }, { metaKey: true }])
    expect(await key("Tab", init)).toBe(true);
  const end = beginKeyCapture();
  expect(await key("Tab")).toBe(true);
  end();
  expect(document.activeElement === on).toBe(true);
  expect(await key("Tab")).toBe(false);
});

test("on macOS Tab goes over every control of a window over the page, there and back, its last one too", async () => {
  await show();
  await openPanel("template");
  const dialog = document.querySelector('[aria-modal="true"]')!;
  const all = [
    ...dialog.querySelectorAll<HTMLElement>("button, input, [tabindex='0']"),
  ].filter((one) => !one.matches(":disabled"));
  expect(all.length).toBeGreaterThan(2);
  await act(async () => all[0].focus());
  const at = () => all.indexOf(document.activeElement as HTMLElement);
  const round = all.map((_, i) => i);
  const there = [at()];
  for (let i = 1; i < all.length; i++) {
    await key("Tab");
    there.push(at());
  }
  expect(there).toEqual(round);
  await key("Tab");
  expect(at()).toBe(0);
  const back: number[] = [];
  for (let i = 0; i < all.length; i++) {
    await key("Tab", { shiftKey: true });
    back.push(at());
  }
  expect(back).toEqual([...round].reverse());
});

/** A press of the mouse, with the focus as each system's window gives it: a
 * button takes it in Chromium, in WebKit on macOS what holds the button. */
const click = async (at: Element, os: "macos" | "windows" = "macos") => {
  const where = { button: 0, clientX: 10, clientY: 10 };
  await act(async () => {
    fireEvent.pointerDown(at, where);
    if (fireEvent.mouseDown(at, where)) {
      const takes = at.closest<HTMLElement>(
        `${os === "macos" ? "" : "button, "}input, [tabindex]`,
      );
      if (takes) takes.focus();
      else (document.activeElement as HTMLElement).blur();
    }
    fireEvent.pointerUp(at, where);
    fireEvent.click(at, where);
  });
  await settle();
};
const boxes = () => [
  ...frame().querySelectorAll("[data-testid=workflow-marks] [data-box]"),
];
const inFieldNamed = (name: string) =>
  within(field()!).getByRole("button", { name });

for (const [name, leave] of [
  ["Escape", async () => void (await key("Escape"))],
  ["its cross", () => press(inFieldNamed("Close"))],
] as const)
  test(`a field opened by a click and left by keyboard with ${name} leads back to its box`, async () => {
    await show();
    await click(boxes()[0]);
    const clicked = sentence();
    await key("Tab");
    expect(inField()).toBe(true);
    await leave();
    expect(field() === null).toBe(true);
    expect(inPicture()).toBe(true);
    expect(sentence()).toBe(clicked);
    expect(stands().length).toBe(1);
  });

test("a box taken away by keyboard in the field a click opened leaves one in the field of its circle, and Escape at that circle", async () => {
  await show();
  await click(boxes()[1]);
  await key("Tab");
  await act(async () => inFieldNamed("Delete Transition").focus());
  const before = picture();
  await press(inFieldNamed("Delete Transition"));
  await drawnAgain(before);
  expect(edits().length).toBe(1);
  expect(inField()).toBe(true);
  expect(field()!.getAttribute("aria-label")).toBe("State 1");
  await key("Escape");
  expect(inPicture()).toBe(true);
  expect(sentence()).toStartWith("State 1: ");
});

test("a field opened and closed with the mouse marks nothing, and the arrows go on from its box", async () => {
  for (const os of ["macos", "windows"] as const) {
    await show(true, os);
    await click(boxes()[0], os);
    const clicked = sentence();
    await click(inFieldNamed("Close"), os);
    expect(field() === null).toBe(true);
    expect(inPicture()).toBe(true);
    expect(stands().length).toBe(0);
    await key("ArrowRight");
    expect(stands().length).toBe(1);
    expect(sentence()).toStartWith("State ");
    await key("ArrowLeft");
    expect(sentence()).toBe(clicked);
  }
});

test("Undo pressed by keyboard keeps the keyboard until nothing is left to take back, which leads to the picture", async () => {
  await show();
  for (let i = 0; i < 2; i++) {
    await toTap().catch(() => {});
    await keys("Home", "ArrowRight", "ArrowRight", "ArrowRight");
    const before = picture();
    await key("Backspace");
    await drawnAgain(before);
  }
  expect(edits().length).toBe(2);
  const undo = () => screen.getAllByRole("button", { name: "Undo" })[0];
  for (const left of [1, 0]) {
    const before = picture();
    await act(async () => undo().focus());
    await press(undo());
    await drawnAgain(before);
    expect(document.activeElement === undo()).toBe(left > 0);
    expect(inPicture()).toBe(left === 0);
  }
  expect(stands().length).toBe(1);
});

test("Enter in the name of a shortcut stores it and keeps the keyboard in the name", async () => {
  cleanup();
  setOsType("macos");
  await renderPage(
    <WorkflowField
      title="Box"
      draft={false}
      onClose={() => {}}
      capturing={false}
      takesFocus
      message={null}
    >
      <EntryName
        entry={{ list: "end_keys", id: "plain" }}
        scope={DEFAULTS_SCOPE}
        values={{
          end_keys: [{ id: "plain", name: "", shortcut: "ctrl+space" }],
        }}
        os="macos"
      />
    </WorkflowField>,
    { settings: settingsWith({}), scope: DEFAULTS_SCOPE },
  );
  const name = screen.getByRole<HTMLInputElement>("textbox", { name: "Name" });
  await act(async () => name.focus());
  await key("Enter");
  expect(document.activeElement === name).toBe(true);
  await act(async () => {
    fireEvent.change(name, { target: { value: "Send" } });
  });
  await key("Enter");
  expect(document.activeElement === name).toBe(true);
  expect(callsOf("setProfileEntry").length).toBe(1);
  expect(name.value).toBe("Send");
});

test("a key takes away no box that has no mark, after a press beside it or while the pointer lights another: it marks it first", async () => {
  await show();
  await click(boxes()[0]);
  const clicked = sentence();
  await click(frame());
  expect(field() === null).toBe(true);
  expect(stands().length).toBe(0);
  await key("Delete");
  expect(edits()).toEqual([]);
  expect(stands().length).toBe(1);
  expect(sentence()).toBe(clicked);
  // The pointer lights the box beside, which hides the mark.
  const lies = boxes()[1].getAttribute("x");
  const middle = {
    clientX:
      Number(lies) * scaleNow() + Number(boxes()[1].getAttribute("width")) / 4,
    clientY:
      Number(boxes()[1].getAttribute("y")) * scaleNow() +
      Number(boxes()[1].getAttribute("height")) / 4,
  };
  await act(async () => {
    fireEvent.pointerMove(boxes()[1], middle);
  });
  expect(stands().length).toBe(0);
  await key("Backspace");
  expect(edits()).toEqual([]);
  expect(stands().length).toBe(1);
  const before = picture();
  await key("Backspace");
  await drawnAgain(before);
  expect(edits().length).toBe(1);
});
const scaleNow = () => {
  const drawn = screen.getByTestId("workflow-svg").parentElement!;
  const marks = screen.getByTestId("workflow-marks");
  return (
    parseFloat(drawn.style.width) /
    Number(marks.getAttribute("viewBox")!.split(" ")[2])
  );
};

/** Numbers in a fixed order that follows no pattern of the page. */
const numbers = (seed: number) => () => {
  seed = (Math.imul(seed ^ (seed >>> 15), 0x2c1b3c6d) + 0x9e3779b9) >>> 0;
  return (seed ^ (seed >>> 13)) >>> 0;
};

/** The circles one may stand at once a box of `circle` went: where the keys
 * that led there from rest lead now, by every way the workflow still has. */
const circlesAfter = async (
  before: WorkflowView,
  after: WorkflowView,
  circle: number,
  os: "macos" | "windows",
): Promise<number[]> => {
  const [was, is] = await Promise.all(
    [before, after].map((one) =>
      drawView(one, os, i18n.t as never, undefined, true),
    ),
  );
  const pairs: [number, number][] = [[0, 0]];
  for (const [there, now] of pairs)
    for (const box of was.boxes.filter((one) => one.from === there)) {
      const same = is.boxes.find(
        (one) =>
          one.from === now &&
          one.on === box.on &&
          one.key === box.key &&
          one.other === box.other,
      );
      const to = same && ([box.to ?? 0, same.to ?? 0] as [number, number]);
      if (to && !pairs.some(([a, b]) => a === to[0] && b === to[1]))
        pairs.push(to);
    }
  return pairs.filter(([there]) => there === circle).map(([, now]) => now);
};

/** The circles `exits` lead to from rest. */
const fromRest = (exits: EditableExit[]) => {
  const circles = new Set([0]);
  for (const at of circles)
    for (const { from, to } of exits) if (from === at) circles.add(to);
  return circles;
};

/** Four orders each time; `DANYWHERE_KEY_ORDERS=200:400` goes through the
 * orders from 200 up to 400 on each system instead. */
const [firstOrder, lastOrder] = (process.env.DANYWHERE_KEY_ORDERS ?? "")
  .split(":")
  .map(Number);
const ORDERS: [os: "macos" | "windows", seed: number][] = lastOrder
  ? Array.from(
      { length: lastOrder - firstOrder },
      (_, i) => firstOrder + i,
    ).flatMap((seed) => [
      ["macos", seed],
      ["windows", seed],
    ])
  : [
      ["macos", 7],
      ["macos", 641],
      ["windows", 23],
      ["windows", 1224],
    ];
for (const [os, seed] of ORDERS)
  test(`whatever keys and clicks come in whatever order (${os}, ${seed}), the keyboard has a place, a key takes away the box one stands on, undo brings back exactly that, and a number typed is stored`, async () => {
    await show(true, os);
    const next = numbers(seed);
    const any = <V,>(of: readonly V[]): V => of[next() % of.length];
    const now = () => JSON.stringify(view);
    const past: string[] = [];
    let typedTimes = 0;
    /** A number typed too soon after a change: it waits in its field. */
    let waits: number | null = null;
    await enter();
    for (let i = 0; i < 90; i++) {
      const before = now();
      const drawn = picture();
      const made = edits().length;
      const at = sentence();
      const on =
        inPicture() &&
        (stands().length === 1 ||
          frame().querySelector("[data-chosen]") !== null);
      const numberNow = () =>
        field()?.querySelector<HTMLInputElement>("input[type=number]") ?? null;
      let number = numberNow();
      let did = any([
        ...["ArrowRight", "ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp"],
        ...["ArrowRight", "ArrowDown", "Home", "Enter", "Enter", "n", "Escape"],
        ...["Tab", "Backspace", "Delete", "undo", "undo button", "box"],
        ...["circle", "nothing", "close", "type", "type"],
      ]);
      let typed: number | null = null;
      // There the key takes back what is typed.
      const inNumber = document.activeElement === number;
      const onControl = inField() && !inNumber;
      if (did === "undo" && inNumber) did = "ArrowRight";
      // The box that waits for the hold time has it.
      if (did === "type")
        for (const one of boxes()) {
          if ((number = numberNow())) break;
          await click(one, os);
        }
      if (did === "type" && !number) did = "Enter";
      if (did === "close" && !field()) did = "ArrowRight";
      if (did === "undo button" && past.length === 0) did = "Home";
      // Every box may be gone by now.
      if (did === "box" && !boxes().length) did = "nothing";
      // A press of Enter on a button is a click of it, which happy-dom
      // leaves out; what each button does is not this test's.
      if (did === "type") {
        typed = 100 + (next() % 280) * 10;
        await act(async () => {
          number!.focus();
          fireEvent.change(number!, { target: { value: String(typed) } });
        });
        const leaves = any([
          ...["Escape", "Enter", "circle", "nothing"],
          ...(boxes().length ? ["box"] : []),
        ]);
        if (leaves === "circle" || leaves === "nothing")
          await click(leaves === "circle" ? mark("state") : frame(), os);
        else if (leaves === "box") await click(any(boxes()), os);
        else await key(leaves);
      } else if (did === "undo")
        await key("z", os === "macos" ? { metaKey: true } : { ctrlKey: true });
      else if (did === "undo button")
        await click(screen.getAllByRole("button", { name: "Undo" })[0], os);
      else if (did === "box") await click(any(boxes()), os);
      else if (did === "circle") await click(mark("state"), os);
      else if (did === "nothing") await click(frame(), os);
      else if (did === "close") await click(inFieldNamed("Close"), os);
      else await key(did);
      const step = `${i} ${did}`;
      const boxesIn = (stored: string) =>
        JSON.stringify((JSON.parse(stored) as WorkflowView).diagram);
      if (boxesIn(now()) !== boxesIn(before)) await drawnAgain(drawn);
      // The picture doesn't say how long the hold time is: nothing tells when
      // it was drawn anew, and a change before that is turned down with a word.
      else if (edits().length > made)
        await act(() => new Promise((resolve) => setTimeout(resolve, 150)));

      const has = document.activeElement as HTMLElement;
      expect([step, has === document.body, has.matches(":disabled")]).toEqual([
        step,
        false,
        false,
      ]);
      expect([step, sentence() !== ""]).toEqual([step, true]);
      const tooSoon = i18n.t("settings.workflow.edit.tooSoon");
      if (typed !== null && !document.body.textContent!.includes(tooSoon)) {
        expect([step, view.hold_ms]).toEqual([step, typed]);
        typedTimes += 1;
        waits = null;
      } else if (typed !== null) waits = typed;
      const removes = did === "Backspace" || did === "Delete";
      const stood = / from (?:state (\d+)|Rest \(0\))\.$/.exec(at!);
      if (removes && on && stood) {
        // A box that is no exit, a key going up unheard, opens its field.
        if (now() === before) {
          expect([step, field() !== null]).toEqual([step, true]);
          continue;
        }
        const was = JSON.parse(before) as WorkflowView;
        const kept = JSON.stringify(view.diagram.transitions);
        const gone = was.diagram.transitions.filter(
          (one) => !kept.includes(JSON.stringify(one)),
        );
        expect(gone.length).toBeGreaterThan(0);
        // One box went, and all of the others one gets to from rest is left.
        const [all, left] = [was, view].map((one) => editingOf(one).exits!);
        const own = all.filter(
          ({ from, id }) =>
            fromRest(left).has(from) && !left.some((one) => one.id === id),
        );
        expect([
          step,
          new Set(own.map((one) => `${one.from} ${one.on} ${one.keys}`)).size,
        ]).toEqual([step, 1]);
        const others = all.filter((one) => !own.includes(one));
        expect([step, left]).toEqual([
          step,
          others.filter(({ from }) => fromRest(others).has(from)),
        ]);
        // One stands on the circle it left, by the number it has now.
        const may = await circlesAfter(was, view, Number(stood[1] ?? 0), os);
        const [, stands] =
          /^(?:State (\d+): |Rest \(0\), )/.exec(sentence()!) ?? [];
        const is = sentence()!.startsWith("Rest") ? 0 : Number(stands);
        expect([step, at, sentence(), may, may.includes(is)]).toEqual([
          step,
          at,
          sentence(),
          may,
          true,
        ]);
      } else if (did.startsWith("undo")) {
        if (past.length) expect([step, now()]).toEqual([step, past.pop()!]);
        continue;
      } else if (
        did === "Enter" &&
        onControl &&
        ["set_target", "set_steps_of_end"].includes(
          (edits()[made] as { op?: string } | undefined)?.op ?? "",
        )
      ) {
        // A list in the field, of circles or of actions, had the keys.
      } else if (typed === null && now() !== before) {
        // Nothing but that number, stored now that its field is left.
        const stored = { ...(JSON.parse(before) as WorkflowView) };
        stored.hold_ms = waits ?? NaN;
        expect([step, now()]).toEqual([step, JSON.stringify(stored)]);
        waits = null;
      }
      if (now() !== before) past.push(before);
    }
    // The four orders do all of it; another may take away every box early on.
    if (lastOrder) return;
    expect(typedTimes).toBeGreaterThan(0);
    expect(edits().length).toBeGreaterThan(5);

    /** One of the picture's circles. */
    function mark(kind: "state") {
      return any([
        ...frame().querySelectorAll(
          `[data-testid=workflow-marks] [data-${kind}]`,
        ),
      ]);
    }
  });

test("a part found while an undo is still on its way is where one stays once it is drawn", async () => {
  await show();
  await enter();
  await keys("ArrowRight", "ArrowRight", "ArrowRight");
  const there = picture();
  await key("Backspace");
  await drawnAgain(there);
  const gone = picture();
  // The program takes its time to say what is there again.
  let says = () => {};
  mockCommand("getWorkflowView", async () => {
    await new Promise<void>((resolve) => (says = resolve));
    return ok(structuredClone(view));
  });
  await key("z", { code: "KeyZ", metaKey: true });
  await openPanel("find");
  const field = screen.getByRole("combobox");
  await act(async () => {
    field.focus();
    fireEvent.change(field, { target: { value: "rest" } });
  });
  await key("Enter");
  expect(sentence()).toStartWith("Rest (0)");
  await act(async () => says());
  await drawnAgain(gone);
  expect(picture()).toBe(there);
  expect(sentence()).toStartWith("Rest (0)");
  expect([inPicture(), stands().length]).toEqual([true, 1]);
});
