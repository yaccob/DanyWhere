// DanyWhere: changing the workflow right at the diagram (user, 2026-12-23:
// "dass man direkt ein Kästchen oder einen Kreis oder was anklickt und dort
// bearbeiten kann"): what one can click shows, the field opens at the box or
// circle and stays beside it, a change leaves the picture where it is, and
// the diagram itself stays the one the drawer drew. The frame has a size
// here (`withSizes`), and where things lie is read from the styles the page
// gives them. The program's side is a stand-in that stores what an edit
// names and shows it in the next view.
import { addSentKey, ADD_ACTION, actionsPart, inActions } from "@/test/keyForm";
import { openPanel } from "@/test/workflowPanels";
import {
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
  waitFor,
  within,
} from "@testing-library/react";
import type {
  EditableExit,
  WorkflowEditing,
  WorkflowStep,
  WorkflowView,
} from "@/bindings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { settingsWith } from "@/test/fixtures";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { withSizes } from "@/test/layout";
import { setOsType } from "@/test/tauri-mock";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { drawnAlone, standing } from "@/test/workflowWays";
import { fieldSaved } from "@/lib/fieldSaves";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { WorkflowSettings } from "./WorkflowSettings";
import stored from "./testdata/views.json";

setDefaultTimeout(60_000);

const WORK = "profile_1795300000001";
const settings = settingsWith({ profiles: [{ id: WORK, name: "Work" }] });
const VIEWS = stored as unknown as Record<string, WorkflowView>;

const FACTORY = {
  earlier_dictations: false,
  pieces: {
    text: { along: true, after: "disabled" },
    context: { along: true, after: "kept" },
  },
};

/** A step of the view as the file writes it. */
const inFile = (step: WorkflowStep) => ({
  do: step.action,
  ...(step.text === null ? {} : { text: step.text }),
  ...(step.key === null ? {} : { key: step.key }),
  ...(step.earlier_dictations === null
    ? {}
    : { earlier_dictations: step.earlier_dictations }),
});
const inView = (step: Record<string, unknown>): WorkflowStep => ({
  action: String(step.do),
  prompt_id: null,
  earlier_dictations: (step.earlier_dictations as boolean) ?? null,
  text: (step.text as string) ?? null,
  key: (step.key as string) ?? null,
  values: [],
});

const editingOf = (view: WorkflowView): WorkflowEditing => {
  const exits = new Map<string, EditableExit>();
  const circleOf = (state: number | null) =>
    state === null ? 0 : view.diagram.states[state].circle;
  for (const transition of view.diagram.transitions) {
    if (!transition.exit || exits.has(transition.exit)) continue;
    const ends = transition.steps.some((s) => s.action === "stop_recording");
    exits.set(transition.exit, {
      id: transition.exit,
      from: circleOf(transition.from),
      on: transition.on,
      keys: transition.keys,
      ms: null,
      to: circleOf(transition.to),
      steps: transition.steps.map(inFile) as unknown as EditableExit["steps"],
      pieces: null,
      end: ends ? `end-${transition.exit}` : null,
      phase: circleOf(transition.from) === 0 ? "idle" : "text",
      entry: null,
    });
  }
  const all = [...exits.values()];
  return {
    editable: true,
    runs: true,
    changed: false,
    hold_ms: view.hold_ms,
    own_entries: 0,
    circles: [...new Set([0, ...all.flatMap((e) => [e.from, e.to])])],
    circle_names: [],
    keys_at: [],
    exits: all,
    defaults: FACTORY,
    factory: FACTORY,
    parameters: [{ name: "paste_method", actions: ["insert", "clipboard"] }],
  };
};

/** The program's side: the view it shows now, changed by each edit. */
let view: WorkflowView;
let refuses: string | null;
/** Whether the workflow takes a command from outside too. */
let commandsToo = false;
/** A key of its own that ends as each press of ⌃Space does. */
let alsoEnds: string | null = null;
const COMMAND: EditableExit = {
  id: "c1",
  from: 0,
  on: "command",
  keys: "toggle",
  ms: null,
  to: 1,
  steps: [{ do: "start_recording" }],
  pieces: null,
  end: null,
  phase: "idle",
  entry: null,
};
const change = (edit: Record<string, unknown>) => {
  const all = view.diagram.transitions;
  switch (edit.op) {
    case "set_steps_of_end":
      for (const transition of all)
        if (transition.exit === edit.exit)
          transition.steps = (edit.steps as Record<string, unknown>[]).map(
            inView,
          );
      break;
    case "set_hold_ms":
      view.hold_ms = edit.ms as number;
      break;
    case "rename_key":
      view = JSON.parse(
        JSON.stringify(view).split(`"${edit.from}"`).join(`"${edit.to}"`),
      );
      break;
    case "change_key":
      for (const transition of all)
        if ((edit.exits as string[]).includes(transition.exit ?? ""))
          transition.keys = edit.keys as string;
      break;
    case "rename_instead":
      change(edit.undo as Record<string, unknown>);
      change({ ...edit, op: "rename_key" });
      break;
    case "remove_exit":
      view.diagram.transitions = all.filter((t) => t.exit !== edit.exit);
      break;
    case "replace":
      view = structuredClone(edit.workflow) as WorkflowView;
      break;
  }
};

/** Where the key of the box an edit put on another still is, as the program
 * says it: the presses alone, by what they were before. */
const staysAfter = (
  edit: Record<string, unknown>,
  before: WorkflowView,
  undo: unknown,
) => {
  if (edit.op !== "change_key") return undefined;
  const moved = edit.exits as string[];
  const all = before.diagram.transitions;
  const keys = all.find((t) => moved.includes(t.exit ?? ""))!.keys!;
  const left = all.filter(
    (t) => t.on === "press" && t.keys === keys && !moved.includes(t.exit ?? ""),
  );
  const exits = [...new Set(left.map((t) => t.exit!))];
  if (!exits.length) return undefined;
  const there_too = { op: "rename_instead", undo, from: keys, to: edit.keys };
  return { keys, exits, moved, there_too: there_too as never };
};

/** The frame's size, and the field's. */
const FRAME = { width: 1000, height: 500 };
const FIELD = { width: 300, height: 200 };

beforeEach(() => {
  view = structuredClone(VIEWS["factory-macos"]);
  refuses = null;
  commandsToo = false;
  alsoEnds = null;
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: FRAME.width,
      clientHeight: FRAME.height,
      width: FRAME.width,
    },
    ".absolute:has(> [data-testid='workflow-field'])": {
      offsetWidth: FIELD.width,
      offsetHeight: FIELD.height,
    },
  });
});

const show = async (
  scope: Scope = DEFAULTS_SCOPE,
  editing: Partial<WorkflowEditing> = {},
) => {
  cleanup();
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  mockCommand("getWorkflowEditing", async () => {
    const of = editingOf(view);
    return {
      ...of,
      exits: [
        ...of.exits,
        ...(commandsToo ? [COMMAND] : []),
        ...of.exits
          .filter((e) => alsoEnds && e.end && e.keys === "ctrl+space")
          .map((e) => ({ ...e, id: `also-${e.id}`, keys: alsoEnds })),
      ],
      ...editing,
    };
  });
  mockCommand("editWorkflow", async (_scope, edit) => {
    if (refuses) return err(refuses);
    const before = structuredClone(view);
    change(edit as Record<string, unknown>);
    const undo = { op: "replace", workflow: before, entries: [] };
    return ok({
      told: { kind: "changed" as const },
      undo: undo as never,
      stays: staysAfter(edit as Record<string, unknown>, before, undo),
    });
  });
  const page = await renderPage(
    <div data-scrolls-page="">
      <WorkflowSettings />
    </div>,
    { settings, scope },
  );
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  return page;
};

const frame = () => screen.getByTestId("workflow-picture");
const inner = () => frame().firstElementChild as HTMLElement;
/** The drawer's picture, whatever recedes in it. */
const drawing = drawnAlone;
/** The picture as the page holds it, with the marks of what recedes. */
const asItStands = () => inner().querySelector("svg")!.outerHTML;
const scale = () =>
  parseFloat(inner().style.width) /
  Number(inner().querySelector("svg")!.getAttribute("viewBox")!.split(" ")[2]);
const px = (text: string) => parseFloat(text) || 0;

interface Lies {
  x: number;
  y: number;
  width: number;
  height: number;
}
/** Where `shape` of the picture's box lies in the frame, by what the page
 * scrolled it to and the room it gave around it. */
const onScreen = (shape: Element): Lies => {
  const n = (name: string) => Number(shape.getAttribute(name));
  const s = scale();
  return {
    x: px(inner().style.paddingLeft) - frame().scrollLeft + n("x") * s,
    y: px(inner().style.paddingTop) - frame().scrollTop + n("y") * s,
    width: n("width") * s,
    height: n("height") * s,
  };
};
const boxes = () => [
  ...inner().querySelector("svg")!.querySelectorAll("[data-box]"),
];
const textsOf = (box: Element) =>
  [...box.querySelectorAll("text")].map((text) => text.textContent ?? "");
/** The box that reads `lines`, the event first. */
const boxOf = (...lines: string[]) =>
  boxes().find((box) => {
    const texts = textsOf(box).map((text) => text.replace("• ", ""));
    return texts.join("|") === lines.join("|");
  })!;
const TAPPED = [
  "press ⌃ Space",
  "finish text recording",
  "post-process",
  "with earlier dictations",
  "insert",
  "space",
];
const tapped = () => boxOf(...TAPPED);

const clickAt = async (target: Element, to = { x: 10, y: 10 }) => {
  await act(async () => {
    fireEvent.pointerDown(target, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerMove(target, { clientX: to.x, clientY: to.y });
    fireEvent.pointerUp(target, { button: 0, clientX: to.x, clientY: to.y });
  });
  await act(async () => {});
};
const click = (box: Element) => clickAt(box.querySelector("rect, circle")!);
/** The pointer comes over the middle of `shape`, or leaves the picture. */
const pointAt = (shape: Element | null) =>
  act(async () => {
    if (!shape) {
      fireEvent.pointerOut(frame(), { relatedTarget: document.body });
      fireEvent.pointerLeave(frame());
      return;
    }
    const n = (name: string) => Number(shape.getAttribute(name));
    const round = shape.hasAttribute("r");
    const x = round ? n("cx") : n("x") + n("width") / 2;
    const y = round ? n("cy") : n("y") + n("height") / 2;
    fireEvent.pointerMove(frame(), {
      clientX: px(inner().style.paddingLeft) - frame().scrollLeft + x * scale(),
      clientY: px(inner().style.paddingTop) - frame().scrollTop + y * scale(),
    });
  });

const field = () => screen.queryByTestId("workflow-field");
const inField = () => within(screen.getByTestId("workflow-field"));
const isClosed = () => field() === null;
/** Where the field lies in the frame (its own edge is one pixel). */
const fieldLies = (size = FIELD): Lies => {
  const at = field()!.parentElement!.style;
  return { x: px(at.left) - 1, y: px(at.top) - 1, ...size };
};
const meet = (a: Lies, b: Lies) =>
  a.x < b.x + b.width &&
  b.x < a.x + a.width &&
  a.y < b.y + b.height &&
  b.y < a.y + a.height;
const inFrame = (a: Lies) =>
  a.x >= 0 &&
  a.y >= 0 &&
  a.x + a.width <= FRAME.width &&
  a.y + a.height <= FRAME.height;
const edits = () =>
  callsOf("editWorkflow").map(([, edit]) => edit as { op: string });
const message = () => screen.getByTestId("workflow-message").textContent ?? "";
/** Waits until the picture shows what the last change left. */
const drawnAgain = async (before: string) => {
  await waitFor(() => expect(drawing() === before).toBe(false), {
    timeout: 20_000,
  });
  await act(async () => {});
};
const parts = (which: string) => [
  ...inner().querySelectorAll(`[data-testid="workflow-svg"] ${which}`),
];
const textOf = (part: Element) => part.textContent;
/** A press elsewhere in the window: what the last change changed is seen. */
const goOn = () =>
  act(async () => {
    fireEvent.pointerDown(document.body);
    fireEvent.pointerUp(document.body);
  });
/** The boxes that stay as drawn while others recede; none where none does. */
const staying = () =>
  parts("[data-aside]").length
    ? parts("[data-box]").filter((box) => !box.hasAttribute("data-aside"))
    : [];

describe("what one can click", () => {
  test("a box and a circle have the pointing hand and look no otherwise under the pointer, while the rest recedes; beside them the hand grabs", async () => {
    await show();
    const hits = [
      ...frame().querySelectorAll(
        "[data-testid=workflow-marks] [data-box], [data-testid=workflow-marks] [data-state]",
      ),
    ];
    expect(hits.length).toBe(
      boxes().length +
        inner().querySelector("svg")!.querySelectorAll("[data-state]").length,
    );
    const whole: string[] = [];
    for (const hit of hits) {
      expect(hit.getAttribute("class")).toContain("cursor-pointer");
      expect(hit.getAttribute("class")).not.toContain("hover:");
      await pointAt(hit);
      const box = hit.getAttribute("data-box");
      const name = box
        ? `box ${box}`
        : `circle ${hit.getAttribute("data-state")}`;
      const now = standing();
      if (now) expect(now.parts).toContain(name);
      else whole.push(name);
    }
    // Every way leads through rest, the one key that begins there and the
    // circle after it, so on these nothing is left to recede.
    expect(whole.sort()).toEqual(["box 0", "circle 0", "circle 1"]);
    await pointAt(null);
    expect(standing()).toBe(null);
    expect(frame().className).toContain("cursor-grab");
  });

  test("a short sentence above the diagram says so, and nothing below says it again", async () => {
    await show();
    const hint = screen.getByText("Click a box or a state to change it.");
    expect(
      (hint.compareDocumentPosition(frame()) &
        Node.DOCUMENT_POSITION_FOLLOWING) !==
        0,
    ).toBe(true);
    expect((visibleText().match(/click a box/gi) ?? []).length).toBe(1);
  });

  test("neither where the workflow can't be changed", async () => {
    await show(DEFAULTS_SCOPE, { editable: false, exits: [] });
    expect(
      frame().querySelectorAll("[data-testid=workflow-marks] [data-box]")
        .length,
    ).toBe(0);
    expect(visibleText()).not.toMatch(/click a box/i);
    await click(boxes()[0]);
    expect(isClosed()).toBe(true);
  });
});

describe("the field at the box", () => {
  test("a click opens it beside the box, in the frame and never over the box", async () => {
    await show();
    for (const box of boxes()) {
      await click(box);
      const lies = fieldLies();
      expect(inFrame(lies)).toBe(true);
      const at = onScreen(box.firstElementChild!);
      expect(inFrame(at)).toBe(true);
      expect(meet(lies, at)).toBe(false);
    }
    expect(rawTextIn()).toEqual([]);
  });

  test("it covers nothing of what leads on from the box, where there is room", async () => {
    await show();
    // The way from "press ⌃ Space" at rest: circle 2 and its three boxes.
    await click(boxOf("press ⌃ Space", "start text recording"));
    const lies = fieldLies();
    const onward = [
      boxOf("press ⇥", "finish text recording", "start instruction recording"),
      boxOf("hold ⌃ Space"),
      boxOf("release ⌃ Space"),
    ];
    for (const box of onward)
      expect(meet(lies, onScreen(box.firstElementChild!))).toBe(false);
    const circle = inner().querySelector("svg")!.querySelectorAll("circle")[1];
    const n = (name: string) => Number(circle.getAttribute(name)) * scale();
    expect(
      meet(lies, {
        x:
          px(inner().style.paddingLeft) - frame().scrollLeft + n("cx") - n("r"),
        y: px(inner().style.paddingTop) - frame().scrollTop + n("cy") - n("r"),
        width: 2 * n("r"),
        height: 2 * n("r"),
      }),
    ).toBe(false);
  });

  test("the box one clicks stays under the pointer: opening, changing to another and closing move nothing", async () => {
    // As the app opens and at its smallest: the page's area with the frame
    // in it, whose lower part lies out of sight in the small window.
    for (const [area, top, wide] of [
      [640, 260, 660],
      [560, 390, 446],
    ]) {
      cleanup();
      withSizes({
        "[data-scrolls-page]": { clientHeight: area },
        '[data-testid="workflow-picture"]': {
          clientWidth: wide,
          clientHeight: (frame) =>
            px((frame as HTMLElement).style.minHeight) ||
            px((frame as HTMLElement).style.maxHeight),
          width: wide,
        },
        ".absolute:has(> [data-testid='workflow-field'])": {
          offsetWidth: FIELD.width,
          offsetHeight: FIELD.height,
        },
      });
      await show();
      const page = document.querySelector<HTMLElement>("[data-scrolls-page]")!;
      const lies = () =>
        px(frame().style.minHeight) || px(frame().style.maxHeight);
      page.getBoundingClientRect = () => new DOMRect(0, 0, wide, area);
      frame().getBoundingClientRect = () =>
        new DOMRect(0, top - page.scrollTop, wide, lies());
      await act(async () => {
        window.dispatchEvent(new Event("resize"));
      });
      /** Where a box lies on the screen, not only in the frame. */
      const seen = (box: Element) => {
        const at = onScreen(box.firstElementChild!);
        return [at.x, at.y + top - page.scrollTop].map(Math.round);
      };
      const byHeight = boxes().sort(
        (a, b) =>
          Number(a.firstElementChild!.getAttribute("y")) -
          Number(b.firstElementChild!.getAttribute("y")),
      );
      const [first, middle, last] = [
        byHeight[0],
        byHeight[Math.floor(byHeight.length / 2)],
        byHeight[byHeight.length - 1],
      ];
      const all = () => [first, middle, last].map(seen);
      const before = all();
      for (const box of [first, middle, last, first]) {
        await click(box);
        expect(isClosed()).toBe(false);
        expect(all()).toEqual(before);
        expect(meet(fieldLies(), onScreen(box.firstElementChild!))).toBe(false);
      }
      await press(
        inField().getByRole("button", {
          name: /^(Name|recognize|Pieces at this key)/,
        }),
      );
      expect(all()).toEqual(before);
      await press(inField().getByRole("button", { name: "Close" }));
      expect(all()).toEqual(before);
      // A circle too.
      await click(
        inner().querySelector("svg")!.querySelectorAll("[data-state]")[3],
      );
      expect(all()).toEqual(before);
      await clickAt(frame());
      expect(isClosed()).toBe(true);
      expect(all()).toEqual(before);
    }
  });

  test("one can work with it at a box of any width, in the window as it opens and at its smallest", async () => {
    // A prompt with a long name makes its box wide, so the field has no room
    // beside it: 158 pixels were left below one.
    const id = "prompt_1795300000001";
    const name =
      "Mails to customers: friendly, short and with one clear next step";
    for (const [area, top, width] of [
      [640, 260, 660],
      [560, 390, 446],
    ])
      for (const zoom of [0, 3]) {
        cleanup();
        view = structuredClone(VIEWS["factory-macos"]);
        view.prompts = [{ id, name }];
        for (const { steps } of view.diagram.transitions)
          for (const step of steps)
            if (step.action === "post_process") step.prompt_id = id;
        const lies = () =>
          px(frame().style.minHeight) || px(frame().style.maxHeight);
        withSizes({
          "[data-scrolls-page]": { clientHeight: area },
          '[data-testid="workflow-picture"]': {
            clientWidth: width,
            clientHeight: lies,
            width,
          },
          ".absolute:has(> [data-testid='workflow-field'])": {
            offsetWidth: 360,
            offsetHeight: 467,
          },
        });
        await show();
        const page = document.querySelector<HTMLElement>(
          "[data-scrolls-page]",
        )!;
        page.getBoundingClientRect = () => new DOMRect(0, 0, width, area);
        frame().getBoundingClientRect = () =>
          new DOMRect(0, top - page.scrollTop, width, lies());
        await act(async () => {
          window.dispatchEvent(new Event("resize"));
        });
        for (let i = 0; i < zoom; i++)
          await press(screen.getByRole("button", { name: "Larger" }));
        const wide = boxes().find((box) =>
          textsOf(box).some((text) => text.includes(name)),
        )!;
        for (const box of [wide, boxes()[0], boxes()[8]]) {
          await click(box);
          const { maxHeight } = field()!.parentElement!.style;
          expect(px(maxHeight) >= 240).toBe(true);
        }
      }
  });

  test("where it goes on below or above what it shows, an arrow at that edge says so", async () => {
    const arrows = () =>
      ["above", "below"].filter(
        (edge) => field()!.querySelector(`[data-more="${edge}"]`) !== null,
      );
    await show();
    await click(tapped());
    expect(arrows()).toEqual([]);
    cleanup();
    withSizes({
      "[data-field-body]": { clientHeight: 200, scrollHeight: 427 },
    });
    await show();
    await click(tapped());
    expect(arrows()).toEqual(["below"]);
    const body = field()!.querySelector("[data-field-body]")!;
    const scrollTo = (top: number) =>
      act(async () => {
        body.scrollTop = top;
        fireEvent.scroll(body);
      });
    await scrollTo(100);
    expect(arrows()).toEqual(["above", "below"]);
    await scrollTo(227);
    expect(arrows()).toEqual(["above"]);
    // At its end the wheel doesn't go on to the page behind it.
    expect(body.className).toContain("overscroll-contain");
  });

  test("a small diagram begins at the top of its frame, which reaches down to the window's bottom", async () => {
    await show();
    const page = document.querySelector<HTMLElement>("[data-scrolls-page]")!;
    Object.defineProperty(page, "clientHeight", {
      configurable: true,
      value: 900,
    });
    page.getBoundingClientRect = () => new DOMRect(0, 0, 1000, 900);
    frame().getBoundingClientRect = () => new DOMRect(0, 200, 1000, 0);
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    const high = px(frame().style.minHeight);
    expect(high > 600).toBe(true);
    expect(high).toBe(px(frame().style.maxHeight));
    expect(px(inner().style.height) < high).toBe(true);
    expect(px(inner().style.paddingTop)).toBe(0);
    expect(px(inner().style.paddingLeft)).toBe(0);
    await press(screen.getByRole("button", { name: "Larger" }));
    await press(screen.getByRole("button", { name: "Fit Width" }));
    expect(px(inner().style.paddingTop)).toBe(0);
  });

  test("it goes along as the diagram moves, on the same side", async () => {
    await show();
    // So large that the field has room on either side of its box.
    for (let i = 0; i < 3; i++)
      await press(screen.getByRole("button", { name: "Larger" }));
    await click(tapped());
    const box = () => onScreen(tapped().firstElementChild!);
    const before = { box: box(), field: fieldLies() };
    // Towards the side the field has room on: past the edge it doesn't go.
    await act(async () => {
      frame().scrollLeft -= 20;
      fireEvent.scroll(frame());
    });
    const after = { box: box(), field: fieldLies() };
    expect(after.box.x === before.box.x).toBe(false);
    expect(Math.round(after.field.x - after.box.x)).toBe(
      Math.round(before.field.x - before.box.x),
    );
    // Larger and in a window of another size it is beside the box again.
    await press(screen.getByRole("button", { name: "Larger" }));
    expect(meet(fieldLies(), box())).toBe(false);
    await act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(meet(fieldLies(), box())).toBe(false);
  });

  test("by its title it goes where one puts it, and stays there beside its box until another is chosen", async () => {
    await show();
    await click(tapped());
    const before = fieldLies();
    const title = field()!.querySelector("[data-field-title]")!;
    await act(async () => {
      fireEvent.pointerDown(title, { button: 0, clientX: 400, clientY: 200 });
      fireEvent.pointerMove(title, { clientX: 460, clientY: 230 });
      fireEvent.pointerUp(title, { button: 0, clientX: 460, clientY: 230 });
    });
    const put = fieldLies();
    expect(Math.round(put.x - before.x)).toBe(60);
    // It goes along with its box from there, as after a change.
    const box = () => onScreen(tapped().firstElementChild!);
    const from = { x: put.x - box().x, y: put.y - box().y };
    await act(async () => {
      frame().scrollLeft += 15;
      fireEvent.scroll(frame());
    });
    expect(Math.round(fieldLies().x - box().x)).toBe(Math.round(from.x));
    await click(boxOf("hold ⌃ Space"));
    await click(tapped());
    expect(Math.abs(fieldLies().x - box().x - from.x) > 20).toBe(true);
  });

  test("a cross, Escape and a click beside the boxes close it", async () => {
    await show();
    for (const close of [
      () => press(inField().getByRole("button", { name: "Close" })),
      () =>
        act(async () => {
          fireEvent.keyDown(document.body, { key: "Escape" });
        }),
      () => clickAt(frame()),
    ]) {
      await click(tapped());
      expect(isClosed()).toBe(false);
      await close();
      expect(isClosed()).toBe(true);
      expect(inner().querySelector("[data-chosen]") === null).toBe(true);
    }
  });

  test("Escape saves what is typed in it, as its cross does", async () => {
    const escape = () =>
      act(async () => {
        fireEvent.keyDown(document.activeElement!, { key: "Escape" });
      });
    const cross = () =>
      act(async () => {
        // A press elsewhere takes the cursor out of the text.
        (document.activeElement as HTMLElement).blur();
        fireEvent.click(inField().getByRole("button", { name: "Close" }));
      });
    const type = (input: HTMLElement, value: string) =>
      act(async () => {
        input.focus();
        fireEvent.change(input, { target: { value } });
      });
    for (const close of [escape, cross]) {
      view = structuredClone(VIEWS["factory-macos"]);
      await show();
      const asked = edits().length;
      // The text a step types.
      await click(tapped());
      await press(inField().getByRole("button", { name: /space$/ }));
      const text = inField().getByRole("textbox", { name: "Text" });
      expect((text as HTMLInputElement).value).toBe(" ");
      await type(text, " – sent");
      const before = drawing();
      await close();
      expect(isClosed()).toBe(true);
      const steps = (edits()[asked] as { steps?: { text?: string }[] }).steps!;
      expect(steps[steps.length - 1].text).toBe(" – sent");
      await drawnAgain(before);
      // The hold time.
      await click(boxOf("hold ⌃ Space"));
      await type(inField().getByRole("spinbutton"), "700");
      await close();
      expect(isClosed()).toBe(true);
      expect(edits().slice(asked + 1)).toEqual([
        { op: "set_hold_ms", ms: 700 } as never,
      ]);
    }
  });

  test("while it records a key Escape ends only that", async () => {
    await show();
    await click(tapped());
    await press(inField().getByRole("button", { name: /^Change Key/ }));
    expect(visibleText(field()!)).toContain("Press the keys …");
    await act(async () => {
      fireEvent.keyDown(document.body, { key: "Escape", code: "Escape" });
    });
    await act(async () => {});
    expect(isClosed()).toBe(false);
    expect(visibleText(field()!)).not.toContain("Press the keys …");
    await act(async () => {
      fireEvent.keyDown(document.body, { key: "Escape", code: "Escape" });
    });
    expect(isClosed()).toBe(true);
    expect(edits()).toEqual([]);
  });

  test("dragging, over a box too, moves the diagram and chooses nothing", async () => {
    await show();
    await press(screen.getByRole("button", { name: "Larger" }));
    const at = frame().scrollLeft;
    await clickAt(tapped().querySelector("rect")!, { x: 4, y: 7 });
    expect(isClosed()).toBe(true);
    expect(frame().scrollLeft).toBe(at + 6);
    // Up to 4 pixels it is a click, and nothing moves.
    await clickAt(tapped().querySelector("rect")!, { x: 8, y: 12 });
    expect(isClosed()).toBe(false);
  });

  test("a press isn't handed on to the browser, which would scroll the diagram against the drag once the pointer leaves it; the frame takes the focus", async () => {
    await show();
    const target = tapped().querySelector("rect")!;
    let handedOn = true;
    await act(async () => {
      handedOn = fireEvent.mouseDown(target, { button: 0 });
    });
    expect(handedOn).toBe(false);
    expect(document.activeElement === frame()).toBe(true);
    // By a press it shows no ring, which is for the keys.
    expect(frame().dataset.pressed).toBe("");
    await act(async () => {
      fireEvent.keyDown(frame(), { key: "ArrowDown" });
    });
    expect(frame().dataset.pressed).toBe(undefined);
  });

  test("the scroll bars stay the browser's: a press on one is no drag of the diagram", async () => {
    withSizes({
      '[data-testid="workflow-picture"]': {
        clientWidth: FRAME.width,
        clientHeight: FRAME.height,
        offsetWidth: FRAME.width,
        // A bar below, which takes room of its own.
        offsetHeight: FRAME.height + 15,
        width: FRAME.width,
      },
    });
    await show();
    const at = frame().scrollLeft;
    const bar = { button: 0, clientX: 300, clientY: FRAME.height + 5 };
    await act(async () => {
      fireEvent.pointerDown(frame(), bar);
      expect(fireEvent.mouseDown(frame(), bar)).toBe(true);
      fireEvent.pointerMove(frame(), { ...bar, clientX: 200 });
      fireEvent.pointerUp(frame(), { ...bar, clientX: 200 });
    });
    expect(frame().scrollLeft).toBe(at);
  });
});

describe("what the last change changed", () => {
  test("stays as it is while the rest recedes, until the next press, and nothing else marks it", async () => {
    await show();
    await click(tapped());
    expect(inner().querySelectorAll("[data-chosen]").length).toBe(1);
    const before = drawing();
    await press(inField().getByRole("button", { name: /^Change Key/ }));
    await pressKeys("ControlLeft", "KeyE");
    await drawnAgain(before);
    // The box that got the key, and no other.
    const named = parts("[data-box]").filter((box) =>
      box.textContent!.includes("⌃E"),
    );
    expect(named.length).toBe(1);
    expect(staying().map(textOf)).toEqual(named.map(textOf));
    // One frame, the chosen box's, and no other over the picture.
    const frames = [
      ...inner().querySelectorAll("[stroke-dasharray],[data-chosen]"),
    ].filter((one) => !one.closest('[data-testid="workflow-svg"]'));
    expect(frames.length).toBe(1);
    // The next press goes on: the ways of the open box stay, as before.
    await goOn();
    expect(staying().length).not.toBe(named.length);
  });

  test("a template takes the place of the workflow: nothing of it stays as changed while the rest recedes", async () => {
    await show();
    await click(tapped());
    let before = drawing();
    await press(inField().getByRole("button", { name: /^Change Key/ }));
    await pressKeys("ControlLeft", "KeyE");
    await drawnAgain(before);
    expect(staying().length).toBe(1);
    mockCommand("applyWorkflowTemplate", async () => {
      view = structuredClone(VIEWS["factory-macos"]);
      return ok({});
    });
    before = drawing();
    await openPanel("template");
    await press(
      screen.getByRole("button", { name: /^One key to tap and another/ }),
    );
    await press(screen.getByRole("button", { name: "Use Template" }));
    await drawnAgain(before);
    expect(staying().length).toBe(0);
  });

  /** A press with the mouse, which takes the focus out of the picture. */
  const byMouse = (name: string) => {
    const button = inField().getByRole("button", { name });
    return act(async () => {
      fireEvent.pointerDown(button);
      button.focus();
      fireEvent.click(button);
    });
  };
  const cross = () => byMouse("Close");
  const escape = () =>
    act(async () => {
      fireEvent.keyDown(document.body, { key: "Escape" });
    });
  const beside = () => clickAt(frame());

  test("the drawing itself stays the drawer's: with a field open the rest recedes, and once it closes the picture is as it was", async () => {
    await show();
    const before = asItStands();
    for (const close of [cross, escape, beside]) {
      await click(tapped());
      const chosen = `box ${tapped().getAttribute("data-box")}`;
      expect(drawing() === before).toBe(true);
      expect(standing()?.parts).toContain(chosen);
      // Every circle may be the target.
      await byMouse("Choose in the Picture");
      expect(asItStands() === before).toBe(true);
      await byMouse("Cancel");
      expect(standing()?.parts).toContain(chosen);
      await close();
      expect(isClosed()).toBe(true);
      // Escape leaves the keyboard at the box, and so its ways as they are.
      if (close === escape) {
        expect(standing()?.parts).toContain(chosen);
        await act(async () => (document.activeElement as HTMLElement).blur());
      }
      expect([close.name, standing()]).toEqual([close.name, null]);
      expect(asItStands() === before).toBe(true);
    }
  });

  test("a picture drawn anew keeps nothing of what receded in the one before", async () => {
    await show();
    const first = asItStands();
    await click(tapped());
    for (const step of ["space", "insert"]) {
      const before = drawing();
      await press(inField().getByRole("button", { name: `Remove “${step}”` }));
      await drawnAgain(before);
      const chosen = inner().querySelector("[data-chosen]")!;
      expect(standing()?.parts).toContain(
        `box ${chosen.getAttribute("data-of")}`,
      );
    }
    // Closed on the changed picture, which is then the drawer's too.
    await cross();
    expect(asItStands() === drawing()).toBe(true);
    for (let left = 2; left > 0; left -= 1) {
      const before = drawing();
      await press(screen.getAllByRole("button", { name: "Undo" })[0]);
      await drawnAgain(before);
      expect(staying().length > 0).toBe(true);
    }
    await goOn();
    expect(asItStands() === first).toBe(true);
    // Undone with the field open, and closed only then.
    await click(tapped());
    const before = drawing();
    await press(inField().getByRole("button", { name: "Remove “space”" }));
    await drawnAgain(before);
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    await waitFor(() => expect(drawing() === first).toBe(true));
    expect(asItStands() === first).toBe(false);
    await cross();
    await goOn();
    expect(asItStands() === first).toBe(true);
  });
});

describe("what stands in the field", () => {
  test("first the key as a button, then the steps, where it leads and the removal", async () => {
    await show();
    await click(tapped());
    const names = inField()
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label") ?? button.textContent);
    const at = (name: string) => names.indexOf(name);
    expect(at("Change Key (Press and Release): ⌃ Space") >= 0).toBe(true);
    expect(
      at("Remove “post-process”") >
        at("Change Key (Press and Release): ⌃ Space"),
    ).toBe(true);
    expect(at("Remove “space”") > at("Remove “post-process”")).toBe(true);
    expect(at("Choose in the Picture") > at("Remove “space”")).toBe(true);
    expect(at("Delete Box") > at("Choose in the Picture")).toBe(true);
    // One line per step, in the box's words and order.
    const lines = within(actionsPart())
      .getAllByRole("listitem")
      .flatMap((item) => visibleText(item).split("•"))
      .map((line) => line.replace(/[↑↓×]/g, "").trim())
      .filter(Boolean);
    expect(lines).toEqual([
      "finish text recording  Always part of it: recognize, into History",
      "post-process with earlier dictations",
      "insert   “space” needs it. Remove that first.",
      "space",
    ]);
  });

  // Each click counted, the one on the picture too: no more than in the
  // pattern (key 2 and a press, a step away 2, an exit away 2, a target 3).
  test("two clicks change a key, take a step or the exit away; three change where it leads", async () => {
    let clicks = 0;
    const on = async (box: Element) => {
      clicks += 1;
      await click(box);
    };
    const button = async (name: string | RegExp) => {
      clicks += 1;
      await press(inField().getByRole("button", { name }));
    };
    const taken = async (run: () => Promise<void>) => {
      view = structuredClone(VIEWS["factory-macos"]);
      await show();
      clicks = 0;
      await run();
      return [clicks, edits()[edits().length - 1].op];
    };
    expect(
      await taken(async () => {
        await on(tapped());
        await button(/^Change Key/);
        await pressKeys("ControlLeft", "KeyE");
      }),
    ).toEqual([2, "change_key"]);
    expect(
      await taken(async () => {
        await on(tapped());
        await button("Remove “space”");
      }),
    ).toEqual([2, "set_steps_of_end"]);
    expect(
      await taken(async () => {
        await on(tapped());
        await button("Delete Box");
      }),
    ).toEqual([2, "remove_exit"]);
    expect(
      await taken(async () => {
        await on(tapped());
        await button("Choose in the Picture");
        await on(
          inner().querySelector("svg")!.querySelectorAll("[data-state]")[1],
        );
      }),
      // Where that box leads, and nothing else.
    ).toEqual([3, "set_target"]);
  });

  test("a change of an end is this box's alone, also where another key's does the same", async () => {
    const said = () => inField().getByTestId("workflow-message").textContent;
    const add = async (step: string) => {
      await press(inActions().getByRole("combobox", { name: ADD_ACTION }));
      await press(screen.getByRole("option", { name: step }));
    };
    alsoEnds = "f5";
    await show();
    await click(tapped());
    await press(
      inField().getByRole("button", { name: "Remove “post-process”" }),
    );
    expect(said()).toBe("Saved.");
    expect(document.body.textContent).not.toContain("F5");
    await add("post-process");
    expect(said()).toBe("Saved.");
    await addSentKey();
    expect(said()).toBe("Saved.");
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    expect(said()).toBe("Undone.");
    await press(inField().getByRole("button", { name: /^Change Key/ }));
    await pressKeys("ControlLeft", "KeyE");
    expect(said()).toMatch(/^Saved\. ⌃ Space stays on \d other boxes\.$/);
  });

  test("a change of an end reached one way alone says it is saved, no more", async () => {
    await show();
    await click(tapped());
    await addSentKey();
    expect(inField().getByTestId("workflow-message").textContent).toBe(
      "Saved.",
    );
  });

  test("what one needs less often is folded away by its name: the unseen steps, the pieces", async () => {
    await show();
    await click(tapped());
    // What happens to the key stands with it.
    expect(inField().getByRole("combobox", { name: "Event" })).toBeTruthy();
    await press(
      inField().getByRole("button", {
        name: /^(Name|recognize|Pieces at this key)/,
      }),
    );
    expect(
      within(screen.getByTestId("box-steps-unseen")).getAllByRole("listitem")
        .length,
    ).toBe(2);
    expect(screen.getByTestId("exit-pieces")).toBeTruthy();
  });

  test("a list opened in it lies over the window, not cut off by the field", async () => {
    await show();
    await click(tapped());
    await press(inActions().getByRole("combobox", { name: ADD_ACTION }));
    const list = screen.getByRole("listbox");
    expect(list.style.position).toBe("fixed");
    expect(within(list).getAllByRole("option").length > 3).toBe(true);
  });

  test("a refused change says why in the field, in one sentence, and changes nothing", async () => {
    await show();
    await click(tapped());
    const [before, stayed] = [drawing(), staying().map(textOf)];
    refuses = "breaks:no-way-to-rest";
    await press(inField().getByRole("button", { name: "Delete Box" }));
    expect(within(field()!).getByTestId("workflow-message").textContent).toBe(
      "Not saved: from one state no way would lead back to rest.",
    );
    expect(drawing() === before).toBe(true);
    expect(staying().map(textOf)).toEqual(stayed);
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
  });

  test("at a circle “Add a Box” adds one there, and then it opens at the new box", async () => {
    await show();
    const circle = inner()
      .querySelector("svg")!
      .querySelectorAll("[data-state]")[1];
    await click(circle);
    expect(inner().querySelector("circle[data-chosen]") === null).toBe(false);
    await press(inField().getByRole("button", { name: "Add a Box" }));
    await press(inField().getByRole("button", { name: "Choose Key" }));
    await pressKeys("ControlLeft", "KeyG");
    await press(inField().getByRole("combobox", { name: "Event" }));
    await press(screen.getByRole("option", { name: /^tap/ }));
    // The form stays; the picture says where it leads once one asks it.
    await press(
      inField().getByRole("button", { name: "Choose in the Picture" }),
    );
    expect(visibleText(field()!)).toContain(
      "Click the state it should lead to",
    );
    await click(circle);
    expect(
      inField().getByRole("combobox", { name: "Leads to" }).textContent,
    ).toContain("state");
    mockCommand("editWorkflow", async (_scope, edit) => {
      const from = view.diagram.transitions.find((t) => t.from === 1)!;
      view.diagram.transitions.push({
        ...structuredClone(from),
        on: "press",
        keys: (edit as { edits: { keys: string }[] }).edits[0].keys,
        main_key: "g",
        modifiers: ["ctrl"],
        exit: "w1",
        to: null,
        steps: [],
      });
      return ok({ told: { kind: "changed" as const }, undo: null });
    });
    await press(inField().getByRole("button", { name: "Add" }));
    await waitFor(() => screen.getByTestId("workflow-box"), {
      timeout: 20_000,
    });
    expect(
      inField().getByRole("button", {
        name: "Change Key (Press and Release): ⌃G",
      }),
    ).toBeTruthy();
  });
});

describe("choosing the target in the picture", () => {
  const pick = async () => {
    await show();
    await click(tapped());
    await press(
      inField().getByRole("button", { name: "Choose in the Picture" }),
    );
  };

  test("the field is one line then, with the way back; only the circles can be clicked", async () => {
    await show();
    await click(tapped());
    // What was refused before is no word on the target.
    refuses = "breaks:no-way-to-rest";
    await press(inField().getByRole("button", { name: "Delete Box" }));
    await press(
      inField().getByRole("button", { name: "Choose in the Picture" }),
    );
    expect(visibleText(field()!).replace(/\s+/g, " ").trim()).toBe(
      "Click the state it should lead to; state 0 is rest. Cancel",
    );
    const marks = screen.getByTestId("workflow-marks");
    expect(marks.querySelectorAll("rect[data-box]").length).toBe(0);
    expect(marks.querySelectorAll("circle[data-state]").length > 5).toBe(true);
    expect(marks.querySelectorAll("[data-pickable]").length).toBe(
      marks.querySelectorAll("circle[data-state]").length,
    );
    // A click beside the circles leaves it as it is.
    await clickAt(frame());
    expect(isClosed()).toBe(false);
  });

  test("cancelled, by its button or Escape, the field stands where and as it was", async () => {
    await show();
    await click(tapped());
    const before = fieldLies();
    const picture = onScreen(tapped().firstElementChild!);
    for (const back of [
      () => press(inField().getByRole("button", { name: "Cancel" })),
      () =>
        act(async () => {
          fireEvent.keyDown(document.body, { key: "Escape" });
        }),
    ]) {
      await press(
        inField().getByRole("button", { name: "Choose in the Picture" }),
      );
      expect(visibleText(field()!)).not.toContain("post-process");
      // Nor does the picture move for the line.
      expect(onScreen(tapped().firstElementChild!)).toEqual(picture);
      await back();
      expect(visibleText(field()!)).toContain("post-process");
      expect(fieldLies()).toEqual(before);
    }
    expect(edits()).toEqual([]);
  });

  test("a target refused says why there, and another circle may do", async () => {
    await pick();
    refuses = "breaks:phase-conflict";
    const circle = (n: number) =>
      inner().querySelector("svg")!.querySelectorAll("[data-state]")[n];
    await click(circle(2));
    expect(
      within(field()!).getByTestId("workflow-message").textContent,
    ).toMatch(/^Not saved: /);
    expect(visibleText(field()!)).toContain("Click the state");
    refuses = null;
    await click(circle(1));
    expect(edits().length).toBe(2);
    expect(visibleText(field()!)).not.toContain("Click the state");
  });
});

describe("a second change while the first is still being made", () => {
  const tooSoon =
    "The second change came too soon after the first and isn't saved. Make it again.";
  /** Holds the answer to each change back until the test gives it. */
  const slowly = () => {
    const answers: (() => void)[] = [];
    mockCommand("editWorkflow", async (_scope, edit) => {
      await new Promise<void>((resolve) => answers.push(resolve));
      const before = structuredClone(view);
      change(edit as Record<string, unknown>);
      return ok({
        told: { kind: "changed" as const },
        undo: { op: "replace", workflow: before, entries: [] } as never,
      });
    });
    return answers;
  };
  const remove = (step: string) =>
    act(async () => {
      fireEvent.click(
        inField().getByRole("button", { name: `Remove “${step}”` }),
      );
    });

  test("isn't made and says so, also once the first is saved; the page shows what is stored, and undo takes the first back", async () => {
    await show();
    const answers = slowly();
    const first = drawing();
    await click(tapped());
    await remove("space");
    // Another action taken away waits its turn (`changesInARow.test.tsx`).
    await act(async () => {
      fireEvent.click(
        inField().getByRole("button", { name: "Move “insert” down" }),
      );
    });
    expect(edits().length).toBe(1);
    expect(message()).toBe(tooSoon);
    expect(screen.getByTestId("workflow-message").className).toContain(
      "text-error",
    );
    await act(async () => answers[0]());
    expect(message()).toContain(`Saved. ${tooSoon}`);
    await drawnAgain(first);
    const after = [...TAPPED.slice(0, 5)];
    expect(boxOf(...after) === undefined).toBe(false);
    // One of them grey: the recording's end is always part of the box.
    expect(inField().getAllByRole("button", { name: /^Remove “/ }).length).toBe(
      3,
    );
    // The next one goes in, and nothing is said of it any more.
    await remove("insert");
    await act(async () => answers[1]());
    expect(message()).not.toContain(tooSoon);
    expect(edits().length).toBe(2);
    await waitFor(() =>
      expect(boxOf(...after.slice(0, 4)) === undefined).toBe(false),
    );
    // Undo takes one back at a time.
    for (const lines of [after, TAPPED]) {
      await press(screen.getAllByRole("button", { name: "Undo" })[0]);
      await act(async () => answers[answers.length - 1]());
      await waitFor(() => expect(boxOf(...lines) === undefined).toBe(false));
    }
    expect(drawing() === first).toBe(true);
  });

  /** The text that the box's last step types, its field opened. */
  const openText = async () => {
    await click(tapped());
    await press(inField().getByRole("button", { name: /space$/ }));
    return inField().getByRole("textbox", { name: "Text" }) as HTMLInputElement;
  };
  const holdTime = () =>
    inField().getByRole("spinbutton", {
      name: "Hold time (ms)",
    }) as HTMLInputElement;
  const openHold = () => click(boxOf("hold ⌃ Space"));
  const type = (input: HTMLInputElement, value: string) =>
    act(async () => {
      input.focus();
      fireEvent.change(input, { target: { value } });
    });
  const leave = (input: HTMLInputElement) => act(async () => input.blur());
  const undo = () => screen.getAllByRole("button", { name: "Undo" })[0];
  /** Lets every change that waits, and those behind it, go through. */
  const answerAll = async (answers: (() => void)[]) => {
    for (let given = 0; given < answers.length; given += 1)
      await act(async () => answers[given]());
  };
  /** Waits until the page shows what the last change left; it says so where
   * that takes longer than a moment. */
  const isDrawn = async () => {
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 450));
    });
    await waitFor(() => expect(message()).not.toContain("Drawing"), {
      timeout: 20_000,
    });
  };

  test("undo clicked with a text still typed takes that one back, and the field shows so", async () => {
    for (const where of ["step", "hold"] as const) {
      view = structuredClone(VIEWS["factory-macos"]);
      await show();
      await openHold();
      // One change before it, so that there is something to undo.
      await type(holdTime(), "450");
      await leave(holdTime());
      await isDrawn();
      expect(holdTime().value).toBe("450");
      const input = where === "step" ? await openText() : holdTime();
      const stood = input.value;
      const answers = slowly();
      await type(input, where === "step" ? " – sent" : "900");
      await leave(input);
      await press(undo());
      await answerAll(answers);
      expect(
        edits()
          .slice(-2)
          .map((edit) => edit.op),
      ).toEqual([
        where === "step" ? "set_steps_of_end" : "set_hold_ms",
        "replace",
      ]);
      expect(message()).toContain("Undone.");
      await isDrawn();
      expect(input.value).toBe(stood);
      expect(input.isConnected).toBe(true);
      // Left once more, it changes nothing.
      const made = edits().length;
      await act(async () => input.focus());
      await leave(input);
      expect(edits().length).toBe(made);
    }
  });

  test("a text left by the click on another box, and not made, is still said there", async () => {
    await show();
    const answers = slowly();
    const text = await openText();
    await remove("post-process");
    await type(text, " – sent");
    await leave(text);
    await click(boxOf("hold ⌃ Space"));
    expect(message()).toBe(tooSoon);
    await act(async () => answers[0]());
    expect(message()).toContain(`Saved. ${tooSoon}`);
    expect(edits().length).toBe(1);
  });

  test("nor does an undo that waits or comes with that click take the word away", async () => {
    await show();
    await openHold();
    await type(holdTime(), "450");
    await leave(holdTime());
    await isDrawn();
    // The undo waits for the change to 500, and 900 comes behind it.
    const answers = slowly();
    await type(holdTime(), "500");
    await leave(holdTime());
    await press(undo());
    await type(holdTime(), "900");
    await leave(holdTime());
    expect(message()).toBe(tooSoon);
    await answerAll(answers);
    expect(message()).toContain(`Undone. ${tooSoon}`);
    await waitFor(() => expect(holdTime().value).toBe("450"));
    expect(view.hold_ms).toBe(450);
  });

  test("Enter in a number and then a click elsewhere make one change", async () => {
    await show();
    await openHold();
    const answers = slowly();
    await type(holdTime(), "900");
    await act(async () => {
      fireEvent.keyDown(holdTime(), { key: "Enter" });
    });
    await leave(holdTime());
    await answerAll(answers);
    expect(edits()).toEqual([{ op: "set_hold_ms", ms: 900 } as never]);
    expect(message()).not.toContain(tooSoon);
    await waitFor(() => expect(holdTime().value).toBe("900"));
  });

  test("a Quit waits for a change from the moment its field is left, also while the page still asks whom it reaches", async () => {
    await show();
    await openHold();
    let answerAsked = () => {};
    mockCommand("getWorkflowsReplacedBy", async () => {
      await new Promise<void>((resolve) => {
        answerAsked = resolve;
      });
      return { layers: [], follows: [], undo: [] };
    });
    const answers = slowly();
    await type(holdTime(), "900");
    let saved = false;
    await act(async () => {
      void fieldSaved().then(() => {
        saved = true;
      });
    });
    expect(saved).toBe(false);
    await act(async () => answerAsked());
    expect(edits().length).toBe(1);
    expect(saved).toBe(false);
    await act(async () => answers[0]());
    await waitFor(() => expect(saved).toBe(true));
    expect(view.hold_ms).toBe(900);
  });

  test("a Quit goes on without an answer to the question whether other layers' workflows go, and the change isn't made", async () => {
    await show();
    await openHold();
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers: ["default"],
      follows: [],
      undo: [],
    }));
    await type(holdTime(), "900");
    let saved = false;
    await act(async () => {
      void fieldSaved().then(() => {
        saved = true;
      });
    });
    await waitFor(() => expect(saved).toBe(true), { timeout: 4000 });
    expect(edits()).toEqual([]);
    // Every test file shares the savings under way: none is left behind.
    await act(async () => useWorkflowGuard.getState().asked!.answer(false));
  });

  test("refused by the program, a field shows what is stored by then", async () => {
    await show();
    await openHold();
    let answer = () => {};
    mockCommand("editWorkflow", async () => {
      await new Promise<void>((resolve) => {
        answer = resolve;
      });
      return err("steps-post-process-never");
    });
    await type(holdTime(), "900");
    await leave(holdTime());
    // Another window changes it meanwhile.
    view.hold_ms = 650;
    await act(async () => {
      useSettingsStore.setState({
        settings: structuredClone(useSettingsStore.getState().settings),
      });
    });
    await waitFor(() => expect(holdTime().value).toBe("650"));
    await act(async () => answer());
    expect(holdTime().value).toBe("650");
  });
});

describe("the picture stays where it is", () => {
  /** Moves the diagram and makes it larger, as somebody at work would. */
  const atWork = async () => {
    await show();
    await press(screen.getByRole("button", { name: "Larger" }));
    await act(async () => {
      frame().scrollLeft = 40;
      frame().scrollTop = 10;
      fireEvent.scroll(frame());
    });
  };
  const rounded = ({ x, y }: Lies) => [Math.round(x), Math.round(y)];

  test("after a change and after undoing it: size, place on the screen, and the field at its box", async () => {
    await atWork();
    const size = scale();
    await click(tapped());
    const at = rounded(onScreen(tapped().firstElementChild!));
    let before = drawing();
    await press(
      inField().getByRole("button", { name: "Remove “post-process”" }),
    );
    await drawnAgain(before);
    const now = boxOf(
      "press ⌃ Space",
      "finish text recording",
      "insert",
      "space",
    );
    // Whole pixels of the scrolling apart.
    rounded(onScreen(now.firstElementChild!)).forEach((n, i) =>
      expect(Math.abs(n - at[i]) <= 1).toBe(true),
    );
    expect(scale().toFixed(5)).toBe(size.toFixed(5));
    expect(isClosed()).toBe(false);
    expect(meet(fieldLies(), onScreen(now.firstElementChild!))).toBe(false);
    expect(message()).toBe("Saved.");

    before = drawing();
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    await drawnAgain(before);
    const back = tapped();
    expect(rounded(onScreen(back.firstElementChild!))).toEqual(at);
    expect(scale().toFixed(5)).toBe(size.toFixed(5));
    expect(isClosed()).toBe(false);
    expect(message()).toBe("Undone.");
  });

  test("a box the drawer lays elsewhere stays where it is on the screen", async () => {
    await atWork();
    // The last end by ⌃ Space, at the lower right: with a line less it is
    // laid lower.
    const n = (box: Element, name: string) =>
      Number(box.firstElementChild!.getAttribute(name));
    const [end] = boxes()
      .filter((box) => /^press ⌃ Space\|.*space$/.test(textsOf(box).join("|")))
      .sort((a, b) => n(b, "x") - n(a, "x") || n(b, "y") - n(a, "y"));
    await click(end);
    const box = () =>
      boxes().find(
        (one) =>
          one.getAttribute("data-box") ===
          inner().querySelector("[data-chosen]")!.getAttribute("data-of"),
      )!.firstElementChild!;
    const at = rounded(onScreen(box()));
    const natural = box().getAttribute("y");
    const before = drawing();
    await press(inField().getByRole("button", { name: "Remove “space”" }));
    await drawnAgain(before);
    expect(box().getAttribute("y")).not.toBe(natural);
    rounded(onScreen(box())).forEach((n, i) =>
      expect(Math.abs(n - at[i]) <= 1).toBe(true),
    );
  });

  test("the answer to a change leaves the field where it is, so that what one presses in it stays under the pointer", async () => {
    // Too wide for a place beside its box and as high as it fits below it;
    // a line higher with the answer in it.
    let high = 0;
    const answered = (field: Element) =>
      field.querySelector('[data-testid="workflow-message"]') !== null;
    withSizes({
      '[data-testid="workflow-picture"]': {
        clientWidth: FRAME.width,
        clientHeight: FRAME.height,
        width: FRAME.width,
      },
      ".absolute:has(> [data-testid='workflow-field'])": {
        offsetWidth: 800,
        offsetHeight: (field) => (answered(field) ? high + 31 : high),
      },
    });
    await show();
    const box = onScreen(tapped().firstElementChild!);
    high = Math.floor(FRAME.height - box.y - box.height) - 20;
    await click(tapped());
    const before = fieldLies();
    expect(before.y > box.y + box.height).toBe(true);
    const drawn = drawing();
    await press(inField().getByRole("button", { name: "Move “insert” down" }));
    await drawnAgain(drawn);
    expect(message()).toBe("Saved.");
    expect(fieldLies()).toEqual(before);
    // It ends in the frame all the same, or at its box where it lies above.
    const { maxHeight } = field()!.parentElement!.style;
    expect(before.y + px(maxHeight) <= FRAME.height).toBe(true);
  });

  test("a renamed key's box is the same box, and the field stays at it", async () => {
    await atWork();
    await click(tapped());
    const at = rounded(onScreen(tapped().firstElementChild!));
    const before = drawing();
    await press(inField().getByRole("button", { name: /^Change Key/ }));
    await pressKeys("ControlLeft", "KeyE");
    await drawnAgain(before);
    const box = boxes().find(
      (one) =>
        one.getAttribute("data-box") ===
        inner().querySelector("[data-chosen]")!.getAttribute("data-of"),
    )!;
    expect(textsOf(box)[0]).toBe("press ⌃E");
    expect(rounded(onScreen(box.firstElementChild!))).toEqual(at);
    expect(
      inField().getByRole("button", {
        name: "Change Key (Press and Release): ⌃E",
      }),
    ).toBeTruthy();
  });

  /** Puts the box whose field is open on ⌃E. */
  const onCtrlE = async () => {
    const before = drawing();
    await press(inField().getByRole("button", { name: /^Change Key/ }));
    await pressKeys("ControlLeft", "KeyE");
    return before;
  };
  const thereToo = () =>
    screen.queryByRole("button", { name: "Change There Too" });
  /** How many boxes press `key`. */
  const pressing = (key: string) =>
    boxes().filter((box) => textsOf(box)[0] === `press ${key}`).length;

  test("a key goes to the box one clicked alone, the page says where the old one stays, and one button takes it there", async () => {
    await atWork();
    const had = pressing("⌃ Space");
    expect(had).toBeGreaterThan(2);
    await click(tapped());
    await drawnAgain(await onCtrlE());
    expect(edits()[0]).toEqual({
      op: "change_key",
      exits: [expect.any(String)],
      keys: "ctrl+e",
    } as never);
    expect([pressing("⌃E"), pressing("⌃ Space")]).toEqual([1, had - 1]);
    const said = `Saved. ⌃ Space stays on ${had - 1} other boxes.`;
    expect(message()).toBe(said);
    // What is read aloud is that sentence; the button stands beside it.
    const status = inField().getByTestId("workflow-message");
    expect([status.role, status.textContent]).toEqual(["status", said]);
    expect(rawTextIn()).toEqual([]);

    let before = drawing();
    await press(thereToo()!);
    await drawnAgain(before);
    expect(edits()[1].op).toBe("rename_instead");
    expect([pressing("⌃E"), pressing("⌃ Space")]).toEqual([had, 0]);
    expect(message()).toBe("Saved.");
    expect(thereToo() === null).toBe(true);

    // Each of the two is one step for Undo.
    for (const [now, then] of [
      [1, had - 1],
      [0, had],
    ]) {
      before = drawing();
      await press(screen.getAllByRole("button", { name: "Undo" })[0]);
      await drawnAgain(before);
      expect([pressing("⌃E"), pressing("⌃ Space")]).toEqual([now, then]);
      expect(message()).toBe("Undone.");
      expect(thereToo() === null).toBe(true);
    }
  });

  test("where only the start is left on the key, it says so", async () => {
    await atWork();
    const start = view.diagram.transitions.find(
      (t) => t.from === 0 && t.on === "press" && t.keys === "ctrl+space",
    )!.exit!;
    await click(tapped());
    mockCommand("editWorkflow", async (_scope, edit) => {
      const before = structuredClone(view);
      const change_ = edit as Record<string, unknown>;
      change(change_);
      const stays = staysAfter(change_, before, null)!;
      return ok({
        told: { kind: "changed" as const },
        undo: { op: "replace", workflow: before, entries: [] } as never,
        stays: { ...stays, exits: [start] },
      });
    });
    await drawnAgain(await onCtrlE());
    expect(message()).toBe("Saved. The start stays on ⌃ Space.");
    expect(thereToo() === null).toBe(false);
  });

  test("a key no other box is on is said to be nowhere", async () => {
    await atWork();
    mockCommand("editWorkflow", async (_scope, edit) => {
      change(edit as Record<string, unknown>);
      return ok({ told: { kind: "changed" as const }, undo: null });
    });
    await click(tapped());
    await drawnAgain(await onCtrlE());
    expect(message()).toBe("Saved.");
    expect(thereToo() === null).toBe(true);
  });

  test("a key another box of the state is on is refused with that box's name", async () => {
    await atWork();
    const end = tapped();
    const from = view.diagram.transitions.find(
      (t) => t.on === "press" && t.keys === "tab" && t.from !== 0,
    )!;
    refuses = `key-in-state:${from.exit}`;
    await click(end);
    await onCtrlE();
    expect(message()).toMatch(
      /^Not saved: in this state, “press ⇥[^“”]*” in state \d+ already has that key\.$/,
    );
    expect(thereToo() === null).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("on Linux, where an end is heard on a start's key alone, all boxes go together or none", async () => {
    await atWork();
    await click(tapped());
    refuses = "end-not-on-linux:ctrl+e";
    await onCtrlE();
    expect(message()).toContain("Not saved: on Linux");
    refuses = null;
    const before = drawing();
    await press(thereToo()!);
    await drawnAgain(before);
    expect(edits()[1]).toEqual({
      op: "rename_key",
      from: "ctrl+space",
      to: "ctrl+e",
    } as never);
    expect(pressing("⌃ Space")).toBe(0);
  });

  test("the button stands only where the program would put every box on the key, and is asked about as it would be made", async () => {
    await atWork();
    let answer: (code: string | null) => void = () => {};
    mockCommand(
      "checkWorkflowEdit",
      () =>
        new Promise<string | null>((resolve) => {
          answer = resolve;
        }),
    );
    await click(tapped());
    await drawnAgain(await onCtrlE());
    const said = message();
    expect(said).toMatch(/^Saved\. ⌃ Space stays on \d+ other boxes\.$/);
    expect(thereToo() === null).toBe(true);
    const [[, asked]] = callsOf("checkWorkflowEdit");
    expect((asked as { op: string }).op).toBe("rename_instead");
    await act(async () => answer("key-still-down:ctrl+e"));
    expect([message(), thereToo()?.textContent]).toEqual([said, undefined]);
    expect(rawTextIn()).toEqual([]);
  });

  test("on Linux too, the button stands only where the program would take the key everywhere", async () => {
    await atWork();
    await click(tapped());
    refuses = "end-not-on-linux:ctrl+e";
    mockCommand("checkWorkflowEdit", async () => "key-still-down:ctrl+e");
    await onCtrlE();
    await settle();
    expect(message()).toContain("Not saved: on Linux");
    expect(callsOf("checkWorkflowEdit").map(([, edit]) => edit)).toEqual([
      { op: "rename_key", from: "ctrl+space", to: "ctrl+e" },
    ]);
    expect(thereToo() === null).toBe(true);
  });

  test("a profile whose own workflow gets the key too is named before anything is stored, at the box and there too", async () => {
    await atWork();
    const had = pressing("⌃ Space");
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers: [],
      follows: [],
      keys: [WORK],
      undo: LAYERS,
    }));
    const LAYERS = [{ layer: "default" }, { layer: WORK }];
    const question = () => useWorkflowGuard.getState().asked;
    const answer = (yes: boolean) => act(async () => question()!.answer(yes));
    await click(tapped());
    await onCtrlE();
    expect(question()?.keys).toEqual([WORK]);
    await answer(false);
    expect([edits().length, pressing("⌃ Space")]).toEqual([0, had]);

    let before = await onCtrlE();
    await answer(true);
    await drawnAgain(before);
    expect(pressing("⌃E")).toBe(1);

    // A no leaves the button for another time.
    const said = message();
    await press(thereToo()!);
    expect(question()?.keys).toEqual([WORK]);
    await answer(false);
    expect([edits().length, message(), thereToo() === null]).toEqual([
      1,
      said,
      false,
    ]);
    before = drawing();
    await press(thereToo()!);
    await answer(true);
    await drawnAgain(before);
    expect([pressing("⌃E"), pressing("⌃ Space")]).toEqual([had, 0]);

    // Each step is taken back with the profile as it was before, whose own
    // boxes on the new key an undo of the workflow alone would take along.
    mockCommand("undoWorkflowTemplate", async () => ok(null));
    for (const steps of [1, 2]) {
      await press(screen.getAllByRole("button", { name: "Undo" })[0]);
      expect(callsOf("undoWorkflowTemplate")).toEqual(
        Array.from({ length: steps }, () => [LAYERS]),
      );
    }
    expect(edits().length).toBe(2);
  });

  test("a long answer takes the place of the sentence above the diagram, whole and in its height, so it moves nothing", async () => {
    await atWork();
    mockCommand("editWorkflow", async (_scope, edit) => {
      const before = structuredClone(view);
      change(edit as Record<string, unknown>);
      return ok({
        told: {
          kind: "removed_with" as const,
          circles: [4],
          exits: [],
          by_command: { circles: [], exits: [] },
        },
        undo: { op: "replace", workflow: before, entries: [] } as never,
      });
    });
    const hint = "Click a box or a state to change it.";
    expect(visibleText()).toContain(hint);
    await click(boxOf("release ⌃ Space"));
    const before = drawing();
    await press(inField().getByRole("button", { name: "Delete Box" }));
    await drawnAgain(before);
    // The field is at the state the box was in now, and doesn't say it.
    expect(screen.getByTestId("workflow-circle")).toBeTruthy();
    const said = screen.getByTestId("workflow-message");
    expect(field()!.contains(said)).toBe(false);
    expect(message()).toContain("Undo brings it back.");
    // How it comes back is never cut off.
    expect(message()).toContain("Gone with it: state 4 (");
    expect(said.lastElementChild!.textContent).toBe("Undo brings it back.");
    expect(said.lastElementChild!.className).not.toContain("truncate");
    expect(said.className).not.toContain("truncate");
    expect(said.title).toBe(message());
    expect(visibleText()).not.toContain(hint);
    // It keeps the sentence's height, which may be two lines.
    const place = said.closest(".grid")!;
    expect(place.textContent).toContain(hint);
    expect(place.className).toContain("grid");
  });

  /** The page as it scrolls in the window, with what a test puts above the
   * frame: `put(top)` says where the frame begins in the page. */
  const scrolling = (from: number) => {
    const page = document.querySelector<HTMLElement>("[data-scrolls-page]")!;
    let [top, at] = [from, 0];
    Object.defineProperty(page, "scrollTop", {
      configurable: true,
      get: () => at,
      set: (to: number) => {
        at = Math.min(500, Math.max(0, to));
      },
    });
    Object.defineProperty(page, "clientHeight", {
      configurable: true,
      value: 900,
    });
    page.getBoundingClientRect = () => new DOMRect(0, 0, 1000, 900);
    frame().getBoundingClientRect = () =>
      new DOMRect(0, top - at, 1000, FRAME.height);
    return {
      page,
      put: async (next: number) => {
        top = next;
        await act(async () => {
          window.dispatchEvent(new Event("resize"));
        });
      },
      /** Where the box lies in the window. */
      seen: () => {
        const { x, y } = onScreen(tapped().firstElementChild!);
        return [x, y + top - at].map(Math.round);
      },
    };
  };

  test("whatever comes or goes above the diagram, the box stays in the window where it was while its field is open", async () => {
    await show();
    // The page scrolled to its top or not, a line more or less above.
    for (const [scrolled, by] of [
      [0, 30],
      [0, -30],
      [20, -30],
      [200, 30],
      [200, -30],
    ]) {
      const { page, put, seen } = scrolling(260);
      await put(260);
      page.scrollTop = scrolled;
      await click(tapped());
      const before = seen();
      await put(260 + by);
      expect(seen()).toEqual(before);
      expect(page.style.getPropertyValue("overflow-anchor")).toBe("none");
      await put(260);
      expect(seen()).toEqual(before);
      await press(inField().getByRole("button", { name: "Close" }));
      expect(seen()).toEqual(before);
      expect(page.style.getPropertyValue("overflow-anchor")).toBe("");
      await press(screen.getByRole("button", { name: "Fit Width" }));
    }
  });

  test("the first own change in a profile puts a sentence as high in the place of the one above the diagram", async () => {
    const follows = "This profile follows the workflow of the defaults";
    const own = "This profile has a workflow of its own";
    view.follows_defaults = true;
    await show({ kind: "profile", id: WORK });
    mockCommand("editWorkflow", async (_scope, edit) => {
      change(edit as Record<string, unknown>);
      view.follows_defaults = false;
      return ok({ told: { kind: "changed" as const }, undo: null });
    });
    const place = () => screen.getByTestId("workflow-follows");
    const both = place().textContent;
    expect(visibleText(place())).toContain(follows);
    expect(visibleText(place())).not.toContain(own);
    await click(tapped());
    const before = drawing();
    await press(inField().getByRole("button", { name: "Remove “space”" }));
    await drawnAgain(before);
    expect(visibleText(place())).toContain(own);
    expect(visibleText(place())).not.toContain(follows);
    // Each keeps the place as high as the higher of the two.
    expect(place().textContent).toBe(both);
    expect(both).toContain(own);
    expect(both).toContain(follows);
  });

  /** The mouse lies still over the middle of `box`; the browser says again
   * that it came there whenever the page moves under it. */
  const restingOver = async (box: Element) => {
    const { x, y, width, height } = onScreen(box.querySelector("rect")!);
    const at = { clientX: x + width / 2, clientY: y + height / 2 };
    const tell = (what: "pointerMove" | "pointerOver", by = 0) =>
      act(async () => {
        fireEvent[what](frame(), { ...at, clientX: at.clientX + by });
      });
    await tell("pointerMove");
    return {
      cameAgain: () => tell("pointerOver"),
      moves: () => tell("pointerMove", 1),
    };
  };
  const recedes = (box: Element) => box.hasAttribute("data-aside");

  test("a box added: the field stays on the screen and shows it, the picture keeps its size, and only the new box stays as drawn until the mouse moves", async () => {
    await atWork();
    const size = scale();
    await click(
      inner().querySelector("svg")!.querySelectorAll("[data-state]")[1],
    );
    await press(inField().getByRole("button", { name: "Add a Box" }));
    await press(inField().getByRole("button", { name: "Choose Key" }));
    await pressKeys("ControlLeft", "KeyG");
    await press(inField().getByRole("combobox", { name: "Event" }));
    await press(screen.getByRole("option", { name: /^tap/ }));
    await press(inField().getByRole("combobox", { name: "Leads to" }));
    await press(screen.getAllByRole("option")[0]);
    mockCommand("editWorkflow", async () => {
      const from = view.diagram.transitions.find((t) => t.from === 1)!;
      view.diagram.transitions.push({
        ...structuredClone(from),
        on: "press",
        keys: "ctrl+g",
        main_key: "g",
        modifiers: ["ctrl"],
        exit: "w1",
        to: null,
        steps: [],
      });
      return ok({ told: { kind: "changed" as const }, undo: null });
    });
    const mouse = await restingOver(tapped());
    const lay = fieldLies();
    const before = drawing();
    await press(inField().getByRole("button", { name: "Add" }));
    await drawnAgain(before);
    await mouse.cameAgain();

    const added = boxOf("press G");
    expect(field()!.getAttribute("aria-label")).toContain("“press G”");
    expect(visibleText(screen.getByTestId("workflow-kept"))).toContain("Saved");
    expect(fieldLies()).toEqual(lay);
    expect(scale().toFixed(5)).toBe(size.toFixed(5));
    const lies = onScreen(added.querySelector("rect")!);
    expect(inFrame(lies)).toBe(true);
    expect(meet(lies, fieldLies())).toBe(false);
    expect(recedes(added)).toBe(false);
    expect(recedes(tapped())).toBe(true);
    await mouse.moves();
    expect(recedes(added)).toBe(true);
  });

  test("after any change the field stays on the screen, and the mouse that lies still over another box means none", async () => {
    await atWork();
    await click(tapped());
    const lay = fieldLies();
    const other = boxes().find((box) => box !== tapped())!;
    const mouse = await restingOver(other);
    const chosen = () =>
      boxes().find(
        (one) =>
          one.getAttribute("data-box") ===
          inner().querySelector("[data-chosen]")!.getAttribute("data-of"),
      )!;
    for (const change of ["Remove “post-process”", "Undo"]) {
      const before = drawing();
      await press(
        change === "Undo"
          ? screen.getAllByRole("button", { name: change })[0]
          : inField().getByRole("button", { name: change }),
      );
      await drawnAgain(before);
      await mouse.cameAgain();
      expect(fieldLies()).toEqual(lay);
      expect(recedes(chosen())).toBe(false);
      expect(staying().length < boxes().length).toBe(true);
    }
  });

  test("the box gone, the field is at the state it was in, whose circle stays in place", async () => {
    await atWork();
    /** The middle of the circle with this number, on the screen. */
    const circle = (number: string) => {
      const group = [
        ...inner().querySelector("svg")!.querySelectorAll("[data-state]"),
      ].find((state) => state.querySelector("text")!.textContent === number)!;
      const c = group.querySelector("circle")!;
      const { x, y } = onScreen(c);
      return [
        x + Number(c.getAttribute("cx")) * scale(),
        y + Number(c.getAttribute("cy")) * scale(),
      ].map(Math.round);
    };
    // The first of those that read so from the left: the one at circle 1.
    const [box] = boxes()
      .filter((one) => textsOf(one).join() === "release ⌃ Space")
      .sort(
        (a, b) =>
          onScreen(a.querySelector("rect")!).x -
          onScreen(b.querySelector("rect")!).x,
      );
    await click(box);
    const before = drawing();
    const size = scale();
    const at = circle("1");
    const lay = fieldLies();
    await press(inField().getByRole("button", { name: "Delete Box" }));
    await drawnAgain(before);
    expect(field()!.getAttribute("aria-label")).toBe("State 1");
    expect(screen.queryByTestId("workflow-box") === null).toBe(true);
    expect(scale().toFixed(5)).toBe(size.toFixed(5));
    expect(fieldLies()).toEqual(lay);
    // Whole pixels of the scrolling apart.
    circle("1").forEach((n, i) => expect(Math.abs(n - at[i]) <= 1).toBe(true));
  });

  test("only “0”, the button and another profile's workflow fit it", async () => {
    const { rerender } = await show();
    const fitted = scale();
    const larger = async () => {
      await press(screen.getByRole("button", { name: "Larger" }));
      expect(scale() > fitted).toBe(true);
    };
    await larger();
    await act(async () => {
      fireEvent.keyDown(frame(), { key: "0" });
    });
    expect(scale().toFixed(5)).toBe(fitted.toFixed(5));
    await larger();
    await press(screen.getByRole("button", { name: "Fit Width" }));
    expect(scale().toFixed(5)).toBe(fitted.toFixed(5));
    await larger();
    await act(async () =>
      rerender(
        <SettingsScopeProvider scope={{ kind: "profile", id: WORK }}>
          <div data-scrolls-page="">
            <WorkflowSettings />
          </div>
        </SettingsScopeProvider>,
      ),
    );
    await waitFor(() => expect(scale().toFixed(5)).toBe(fitted.toFixed(5)), {
      timeout: 20_000,
    });
  });
});

describe("undo at the diagram", () => {
  const changeOnce = async () => {
    await show();
    await click(tapped());
    const before = drawing();
    await press(inField().getByRole("button", { name: "Remove “space”" }));
    await drawnAgain(before);
  };
  const undone = () => edits().filter((edit) => edit.op === "replace").length;
  const undoKey = (target: Element, init: KeyboardEventInit) =>
    act(async () => {
      fireEvent.keyDown(target, { key: "z", code: "KeyZ", ...init });
    });

  test("its button stands above the diagram", async () => {
    await show();
    const undo = screen.getAllByRole("button", { name: "Undo" })[0];
    expect(
      (undo.compareDocumentPosition(frame()) &
        Node.DOCUMENT_POSITION_FOLLOWING) !==
        0,
    ).toBe(true);
    expect(undo.getAttribute("title")).toBe(
      "Undo (⌘Z)\nThere is nothing to undo.",
    );
  });

  test("⌘Z on macOS and Ctrl+Z on Windows and Linux do the same", async () => {
    for (const os of ["macos", "windows", "linux"] as const) {
      setOsType(os);
      view = structuredClone(VIEWS["factory-macos"]);
      cleanup();
      const mac = os === "macos";
      if (mac) await changeOnce();
      else {
        await show();
        await click(boxes()[0]);
        const before = drawing();
        await press(inField().getByRole("button", { name: /^Change Key/ }));
        await pressKeys("ControlLeft", "KeyE");
        await drawnAgain(before);
      }
      const count = undone();
      await undoKey(document.body, mac ? { ctrlKey: true } : { metaKey: true });
      expect(undone()).toBe(count);
      await undoKey(document.body, mac ? { metaKey: true } : { ctrlKey: true });
      expect(undone()).toBe(count + 1);
      await act(async () => {});
    }
  });

  test("clicked twice at once it takes two changes back, one after the other", async () => {
    await show();
    const first = drawing();
    await click(tapped());
    for (const step of ["space", "insert"]) {
      const before = drawing();
      await press(inField().getByRole("button", { name: `Remove “${step}”` }));
      await drawnAgain(before);
    }
    // Each answer takes a while.
    const answers: (() => void)[] = [];
    mockCommand("editWorkflow", async (_scope, edit) => {
      await new Promise<void>((resolve) => answers.push(resolve));
      change(edit as Record<string, unknown>);
      return ok({ told: { kind: "changed" as const }, undo: null });
    });
    const undo = screen.getAllByRole("button", { name: "Undo" })[0];
    await act(async () => {
      fireEvent.click(undo);
      fireEvent.click(undo);
    });
    expect(answers.length).toBe(1);
    const before = drawing();
    await act(async () => answers[0]());
    await waitFor(() => expect(answers.length).toBe(2));
    await act(async () => answers[1]());
    await drawnAgain(before);
    await waitFor(() => expect(drawing() === first).toBe(true));
    expect((undo as HTMLButtonElement).disabled).toBe(true);
  });

  test("in a text field it is the text's own", async () => {
    await changeOnce();
    await click(boxOf("hold ⌃ Space"));
    await undoKey(screen.getByRole("spinbutton"), { metaKey: true });
    expect(undone()).toBe(0);
    await undoKey(frame(), { metaKey: true });
    expect(undone()).toBe(1);
  });
});

describe("below the diagram, and without a mouse", () => {
  const list = () => within(screen.getByTestId("workflow-list"));

  test("exactly one row stands there, closed: the list", async () => {
    commandsToo = true;
    await show();
    const page = frame().closest("[data-scrolls-page]")!;
    const below = [
      ...page.querySelectorAll("button, input, select, summary, a, [tabindex]"),
    ].filter(
      (one) =>
        (frame().compareDocumentPosition(one) &
          Node.DOCUMENT_POSITION_FOLLOWING) !==
          0 && !frame().contains(one),
    );
    const shut = (one: Element) => {
      const row = one.closest("details");
      return row !== null && !row.open && one.tagName !== "SUMMARY";
    };
    expect(
      below.filter((one) => !shut(one)).map((one) => one.textContent),
    ).toEqual(["As a List"]);
  });

  test("the list's “Change” opens the same field, takes the focus into it and gets it back", async () => {
    await show();
    await press(screen.getByText("As a List"));
    const change = list().getByRole("button", {
      name: "Change “press ⌃ Space” in rest (0)",
    });
    act(() => change.focus());
    await press(change);
    expect(
      inField().getByRole("button", {
        name: "Change Key (Press and Release): ⌃ Space",
      }),
    ).toBeTruthy();
    expect(field()!.contains(document.activeElement)).toBe(true);
    await act(async () => {
      fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    });
    expect(isClosed()).toBe(true);
    expect(document.activeElement === change).toBe(true);
  });

  test("the form of a new box opens from the list too", async () => {
    await show();
    await press(screen.getByText("As a List"));
    await press(list().getByRole("button", { name: "New box in state 1" }));
    expect(screen.getByTestId("workflow-add")).toBeTruthy();
    expect(field()!.contains(document.activeElement)).toBe(true);
  });

  test("a step taken away by keyboard leaves the focus in the field", async () => {
    await show();
    await press(screen.getByText("As a List"));
    await press(
      list().getByRole("button", {
        name: "Change “press ⌃ Space” in state 3",
      }),
    );
    const remove = inField().getByRole("button", { name: "Remove “space”" });
    act(() => remove.focus());
    const before = drawing();
    await press(remove);
    await drawnAgain(before);
    expect(field()!.contains(document.activeElement)).toBe(true);
  });
});
