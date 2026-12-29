// DanyWhere: the states no key leads back to rest from (`workflow::dead_ends`): each is
// marked in the picture as a recording no key ends is; one line above the
// diagram leads to them, one after the other; the state's field, the list and,
// for a screen reader, the sentence of where the keyboard stands say it and
// what to do. How one gets out is said only while DanyWhere is in one.
import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { LEADS } from "@/test/keyForm";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { Drawn, DrawnAt } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import i18n from "i18next";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { STATES, tapped, without } from "./testdata/stateWorkflows";
import views from "./testdata/views.json";
import { WorkflowSettings } from "./WorkflowSettings";
import { AROUND_PLUS, plusPlace } from "./addPlace";
import { warningPlace } from "./withoutEnd";

setDefaultTimeout(60_000);
afterEach(cleanup);

const HERE = "No key leads back to rest from here.";
const FIX = "Add a key that leads there.";
const INSIDE = "in the tray menu takes you out.";

/** The circles of `view` the core finds, with the keys down there. */
const dead = (view: WorkflowView) =>
  view.no_way_to_rest.map(({ state }) => {
    const { circle, held } = view.diagram.states[state];
    return [circle, ...held].join(" ");
  });

test("a workflow whose states all lead back has none", () => {
  for (const { view } of STATES) expect(dead(view)).toEqual([]);
  // One start key, and no key that ends its recording: the state there is one,
  // with that key down and up.
  const { "one-start-key": noEnd, ...others } = views as unknown as Record<
    string,
    WorkflowView | null
  >;
  for (const view of Object.values(others))
    if (view?.diagram) expect(dead(view)).toEqual([]);
  expect(dead(noEnd!)).toEqual(["1"]);
});

interface Shown {
  view: WorkflowView;
  editing: WorkflowEditing;
}
/** The number of the state with a name of its own. */
const own = ({ editing }: Shown) => editing.circle_names[0].circle;
/** The number of the circle the box of `exit` leads to. */
const target = ({ view }: Shown, exit: string) => {
  const { states, transitions } = view.diagram;
  return states[transitions.find((one) => one.exit === exit)!.to!].circle;
};

test("the state whose last box is gone is one", () => {
  const shown = without(1, "w2");
  expect(dead(shown.view)).toEqual([`${own(shown)}`]);
});

test("and so is each that only leads on to one, a recording too", () => {
  const shown = without(5, "w2");
  const letter = target(shown, "w3");
  expect(dead(shown.view)).toEqual([
    `${own(shown)}`,
    `${letter} t`,
    `${letter}`,
  ]);
});

const show = async ({ view, editing }: Shown, editable = true) => {
  setOsType("linux");
  mockCommand("getWorkflowView", async () => ok(view));
  mockCommand("getWorkflowEditing", async () => ({ ...editing, editable }));
  await renderPage(<WorkflowSettings />, { settings: settingsWith({}) });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await settle();
};
const marks = () =>
  screen.getByTestId("workflow-marks").querySelectorAll("[data-warned]").length;
const stands = () => screen.getByTestId("workflow-stand").textContent!;
const line = () =>
  within(screen.getByTestId("workflow-dead-ends")).getByRole("button", {
    hidden: true,
  });
const seen = (element: HTMLElement) => element.closest(".invisible") === null;
/** Whether it says how one gets out: what only keeps the line's room is
 * neither seen nor read. */
const saysInside = () =>
  [...document.querySelectorAll<HTMLElement>("[role=status] p")].some(
    (one) =>
      one.textContent!.includes(INSIDE) &&
      seen(one) &&
      !one.closest("[aria-hidden]"),
  );
const field = () =>
  screen.getByTestId("workflow-without-end").textContent!.trim();
const key = async (name: string) => {
  await act(async () => {
    fireEvent.keyDown(document.activeElement!, { key: name });
  });
  await settle();
};
const click = async (part: Element) => {
  await act(async () => {
    fireEvent.pointerDown(part, { button: 0, clientX: 9, clientY: 9 });
    fireEvent.pointerUp(part, { button: 0, clientX: 9, clientY: 9 });
  });
  await settle();
};
/** Goes over the picture by keyboard until the sentence holds `text`. */
const goTo = async (text: string) => {
  await act(async () => screen.getByTestId("workflow-picture").focus());
  // From rest over its boxes, one after the other, and along its line on.
  for (let down = 0; down < 6 && !stands().includes(text); down++) {
    await key("Home");
    await key("ArrowRight");
    for (let i = 0; i < down; i++) await key("ArrowDown");
    await key("ArrowRight");
  }
  expect(stands()).toContain(text);
};

test("without one the page has no mark and no word of it", async () => {
  await show(STATES[1]);
  expect(marks()).toBe(0);
  expect(document.body.textContent).not.toContain("back to rest from");
  expect(screen.queryByTestId("workflow-dead-ends") === null).toBe(true);
});

test("one is marked, and one line above the diagram names it, leads to it and opens its field", async () => {
  const shown = without(1, "w2");
  await show(shown);
  expect(marks()).toBe(1);
  expect(line().textContent).toBe(
    `No key leads back to rest from state ${own(shown)} · English.`,
  );
  expect(seen(line())).toBe(true);
  await press(line());
  expect(field()).toBe(`${HERE} ${FIX}`);
  // Its room is kept, so that the diagram stays where it is.
  expect(seen(line())).toBe(false);
  await key("Escape");
  expect(screen.queryByTestId("workflow-without-end") === null).toBe(true);
  expect(seen(line())).toBe(true);
  expect(saysInside()).toBe(false);
  expect(rawTextIn()).toEqual([]);
});

/** Clicks the state with a name of its own. */
const openOwn = async (shown: Shown) => {
  const there = [
    ...screen.getByTestId("workflow-svg").querySelectorAll("[data-state]"),
  ].find((one) =>
    one.textContent!.includes(shown.editing.circle_names[0].name),
  )!;
  await click(
    screen
      .getByTestId("workflow-marks")
      .querySelector(`[data-state="${there.getAttribute("data-state")}"]`)!,
  );
};
/** The form of a new box in the open field. */
const addBox = () => press(screen.getByRole("button", { name: "Add a Box" }));
/** Where the form of a new box leads, as far as that is chosen. */
const chosenTarget = () =>
  within(screen.getByTestId("workflow-add")).getByRole("combobox", {
    name: LEADS,
  }).textContent;

test("the state the page leads to begins no box by itself: a release that is missing is a button there, and a new box proposes no target", async () => {
  // In the first a key is down that no box lets go of.
  for (const [shown, release] of [
    [without(1, "w2"), true],
    [tapped(), false],
  ] as const) {
    await show(shown);
    await press(line());
    expect(field()).toBe(`${HERE} ${FIX}`);
    expect(screen.queryByTestId("workflow-add") === null).toBe(true);
    const add = screen.queryByRole("button", { name: "Add the Release" });
    expect(add !== null).toBe(release);
    const form = () => within(screen.getByTestId("workflow-add"));
    const event = () => form().getByRole("combobox", { name: "Event" });
    if (add) {
      await press(add);
      expect(event().textContent).toBe("let go");
      expect(chosenTarget()).toBe("Choose…");
      await press(form().getByRole("button", { name: "Cancel" }));
      await press(line());
    }
    await addBox();
    expect([event().textContent, chosenTarget()]).toEqual([
      "Choose…",
      "Choose…",
    ]);
    // Nor does the event chosen choose one.
    for (const name of ["press down", "tap"]) {
      await press(event());
      await press(screen.getByRole("option", { name }));
      expect([event().textContent, chosenTarget()]).toEqual([name, "Choose…"]);
    }
    cleanup();
  }
});

test("a state that has a way back says nothing of one, and a new box there proposes no target either", async () => {
  await show(STATES[1]);
  await openOwn(STATES[1]);
  expect(screen.queryByTestId("workflow-without-end") === null).toBe(true);
  await addBox();
  expect(chosenTarget()).toBe("Choose…");
});

test("of several each press goes on to the next, and round again", async () => {
  await show(without(5, "w2"));
  expect(marks()).toBe(3);
  // One of the three is there only while a key is down, and leads to another.
  expect(line().textContent).toMatch(
    /^No key leads back to rest from state \d+ · Letters and state \d+\.$/,
  );
  const went: string[] = [];
  for (let i = 0; i < 3; i++) {
    await press(line());
    expect(field()).toBe(`${HERE} ${FIX}`);
    went.push(/^State \d+/.exec(stands())![0]);
    await key("Escape");
  }
  expect(new Set(went).size).toBe(2);
  expect(went[2]).toBe(went[0]);
});

test("the sentence of where one stands says it to a screen reader alone, once, and so does the list", async () => {
  await show(without(1, "w2"));
  await press(screen.getByText("As a List"));
  // Beside what shows as the pointer is on a triangle, which nobody reads out.
  const read = document.body.cloneNode(true) as HTMLElement;
  for (const one of read.querySelectorAll("svg title")) one.remove();
  expect(read.textContent!.split(`${HERE} ${FIX}`)).toHaveLength(2);
  await goTo(HERE);
  expect(stands().split(HERE)).toHaveLength(2);
  const said = screen.getByTestId("workflow-stand").querySelector(".sr-only")!;
  expect(said.textContent).toContain(`${HERE} ${FIX}`);
});

test("a recording no key ends keeps its own sentence, said in no note beside the line", async () => {
  const shown = without(5, "w4");
  const letter = target(shown, "w3");
  expect(dead(shown.view)).toEqual([`${letter} t`]);
  shown.view.without_end = shown.view.no_way_to_rest.map(({ state }) => ({
    state,
    commands: [],
  }));
  await show(shown);
  expect(marks()).toBe(1);
  expect(screen.queryByTestId("workflow-notes") === null).toBe(true);
  await press(line());
  expect(field()).toEndWith("inserts the text without a language model.");
});

test("where nothing can be changed it is marked and named, the line leads there, and no word says to change it", async () => {
  const shown = without(1, "w2");
  await show(shown, false);
  expect(marks()).toBe(1);
  await press(line());
  expect(stands()).toStartWith(`State ${own(shown)} · English`);
  expect(stands()).toContain(HERE);
  expect(
    document.activeElement === screen.getByTestId("workflow-picture"),
  ).toBe(true);
  expect(document.body.textContent).not.toContain(FIX);
});

test("how one gets out is said only while DanyWhere is in such a state of the workflow shown", async () => {
  const at = (circle: number, layer = "default") => ({
    layer,
    circle,
    name: null,
  });
  const shown = without(1, "w2");
  const there = own(shown);
  mockCommand("getWorkflowCircleNow", async () => at(there));
  await show(shown);
  expect(saysInside()).toBe(true);
  expect(screen.getByTestId("workflow-dead-ends").textContent).toContain(
    `right now: state ${there} · English`,
  );
  for (const [now, expected] of [
    [at(0), false],
    [at(there), true],
    [at(there, "profile_1795300000001"), false],
  ] as const) {
    await act(async () =>
      emitEvent("workflowCircleChanged", { now, why: "switched" }),
    );
    expect(saysInside()).toBe(expected);
  }
});

test("nor does it name the state before while a recording runs, which is in another", async () => {
  const shown = without(1, "w2");
  mockCommand("getWorkflowCircleNow", async () => ({
    layer: "default",
    circle: own(shown),
    name: "English",
  }));
  mockCommand("isRecording", async () => false);
  await show(shown);
  expect(saysInside()).toBe(true);
  for (const [phase, says] of [
    ["started", false],
    ["locked", false],
    ["stopped", true],
  ] as const) {
    await act(async () => emitEvent("recordingStateEvent", { phase }));
    expect([phase, saysInside()]).toEqual([phase, says]);
  }
  // The page opened while one runs.
  cleanup();
  mockCommand("isRecording", async () => true);
  await show(shown);
  expect(saysInside()).toBe(false);
});

test("the diagram stays where it is as DanyWhere comes to such a state, or leaves it", async () => {
  const shown = without(1, "w2");
  const there = own(shown);
  // Each block above the diagram is a line high, as in a browser.
  const LINE = 20;
  withSizes({
    '[data-testid="workflow-picture"]': {
      top: () =>
        100 + LINE * screen.getByTestId("workflow-dead-ends").children.length,
      width: 800,
      height: 440,
      clientWidth: 800,
      clientHeight: 440,
    },
  });
  mockCommand("getWorkflowCircleNow", async () => ({
    layer: "default",
    circle: 0,
    name: null,
  }));
  await show(shown);
  const frame = screen.getByTestId("workflow-picture");
  /** Where the first box lies in the window. */
  const boxAt = () => {
    const inner = frame.firstElementChild as HTMLElement;
    const svg = inner.querySelector("svg")!;
    const rect = svg.querySelector("[data-box] rect")!;
    const scale =
      parseFloat(inner.style.width) /
      Number(svg.getAttribute("viewBox")!.split(" ")[2]);
    return (
      frame.getBoundingClientRect().top +
      parseFloat(inner.style.paddingTop || "0") -
      frame.scrollTop +
      Number(rect.getAttribute("y")) * scale
    );
  };
  const before = boxAt();
  for (const circle of [there, 0, there]) {
    await act(async () =>
      emitEvent("workflowCircleChanged", {
        now: { layer: "default", circle, name: null },
        why: "switched",
      }),
    );
    await settle();
    expect([circle, boxAt()]).toEqual([circle, before]);
  }
});

test("while the workflow is in such a state its field has the tray's way back to rest, grey during a recording", async () => {
  const { view } = tapped();
  const [down, up] = view.no_way_to_rest.map(
    ({ state }) => view.diagram.states[state].circle,
  );
  const at = (circle: number, layer = "default") => ({
    layer,
    circle,
    name: null,
  });
  const goes = async (now: ReturnType<typeof at>) => {
    await act(async () =>
      emitEvent("workflowCircleChanged", { now, why: "switched" }),
    );
    await settle();
  };
  const way = () =>
    screen.queryByRole<HTMLButtonElement>("button", { name: "Back to Rest" });
  mockCommand("getWorkflowCircleNow", async () => at(0));
  mockCommand("isRecording", async () => false);
  mockCommand("bringWorkflowToRest", async () => true);
  await show(tapped());
  // The line leads to the state where the key is up.
  await press(line());
  expect(way() === null).toBe(true);
  await goes(at(down));
  expect(way() === null).toBe(true);
  await goes(at(up, "profile_1795300000001"));
  expect(way() === null).toBe(true);
  await goes(at(up));
  expect(way()!.disabled).toBe(false);
  for (const [phase, grey] of [
    ["started", true],
    ["locked", true],
    ["stopped", false],
  ] as const) {
    await act(async () => emitEvent("recordingStateEvent", { phase }));
    expect(way()!.disabled).toBe(grey);
  }
  way()!.focus();
  await press(way()!);
  expect(callsOf("bringWorkflowToRest")).toHaveLength(1);
  await goes(at(0));
  expect(way() === null).toBe(true);
  // The keys go on in the field.
  expect(document.activeElement === screen.getByTestId("workflow-field")).toBe(
    true,
  );
});

test("a state with a way back has no such button, also while the workflow is in it", async () => {
  const circle = own(STATES[1]);
  mockCommand("getWorkflowCircleNow", async () => ({
    layer: "default",
    circle,
    name: null,
  }));
  await show(STATES[1]);
  const there = [
    ...screen.getByTestId("workflow-svg").querySelectorAll("[data-state]"),
  ].find((one) => one.textContent!.includes("English"))!;
  await click(
    screen
      .getByTestId("workflow-marks")
      .querySelector(`[data-state="${there.getAttribute("data-state")}"]`)!,
  );
  expect(stands()).toStartWith(`State ${circle} · English`);
  expect(screen.queryByTestId("workflow-circle") === null).toBe(false);
  expect(screen.queryByRole("button", { name: "Back to Rest" }) === null).toBe(
    true,
  );
});

test("the check's own word for it isn't said beside it", async () => {
  const shown = without(1, "w2");
  const hint = { error: true, exit: null, keys: null, command: null };
  shown.view.hints = [{ ...hint, code: "no-way-to-rest" }];
  await show(shown);
  expect(screen.queryByTestId("workflow-notes") === null).toBe(true);
  cleanup();
  await show({
    ...STATES[1],
    view: { ...STATES[1].view, hints: shown.view.hints },
  });
  expect(
    within(screen.getByTestId("workflow-messages")).getByTestId(
      "workflow-notes",
    ).textContent,
  ).toContain("no way leads back to rest");
});

test("a click anywhere on the triangle is one on its circle", async () => {
  await show(tapped());
  const svg = screen.getByTestId("workflow-marks");
  const ids = [...svg.querySelectorAll("[data-warned]")].map(
    (mark) => mark.getAttribute("data-warned")!,
  );
  expect(ids).toHaveLength(2);
  for (const id of ids) {
    const mark = svg.querySelector(`[data-warned="${id}"]`)!;
    const hit = svg.querySelector(`[data-warning][data-state="${id}"]`)!;
    // Just the triangle that is seen, and over every other place to click.
    expect(hit.getAttribute("transform")).toBe(mark.getAttribute("transform"));
    expect(hit.getAttribute("d")).toBe(
      mark.querySelector("path")!.getAttribute("d"),
    );
    const places = [...svg.querySelectorAll("[data-box],[data-state]")];
    expect(places.slice(-ids.length).includes(hit)).toBe(true);
    expect(hit.getAttribute("class")).toContain("pointer-events-auto");
    await click(hit);
    expect(field()).toStartWith(HERE);
    expect(svg.querySelector("[data-chosen]")!.getAttribute("data-of")).toBe(
      id,
    );
    await key("Escape");
  }
});

test("where no exit to rest can be added, it says from which state one is missing", async () => {
  await show(tapped());
  const [down, up] = tapped().view.no_way_to_rest;
  expect([down.mend, up.mend]).toEqual([up.state, up.state]);
  const svg = screen.getByTestId("workflow-marks");
  const said: string[] = [];
  for (const mark of svg.querySelectorAll("[data-warning]")) {
    await click(mark);
    said.push(field());
    await key("Escape");
  }
  expect(said).toHaveLength(2);
  expect(said).toContain(`${HERE} ${FIX}`);
  expect(said.find((one) => !one.endsWith(FIX))).toMatch(
    /^No key leads back to rest from here\. A key that leads out of state \d+ · Dictate is missing\.$/,
  );
});

test("the line above the diagram leads to the state where an exit can be added", async () => {
  await show(tapped());
  expect(line().textContent).toMatch(
    /^No key leads back to rest from state \d+ · Dictate\.$/,
  );
  for (let i = 0; i < 2; i++) {
    await press(line());
    expect(field()).toBe(`${HERE} ${FIX}`);
    expect(stands()).toMatch(/^State \d+ · Dictate/);
    await key("Escape");
  }
});

/** Whether the frames share any area. */
const meet = (a: DrawnAt, b: DrawnAt) =>
  Math.min(a.x + a.width, b.x + b.width) > Math.max(a.x, b.x) &&
  Math.min(a.y + a.height, b.y + b.height) > Math.max(a.y, b.y);
const covered = (drawn: Drawn, at: DrawnAt, own: number): string[] => [
  ...drawn.boxes.filter((box) => meet(at, box.at)).map(({ k }) => `box ${k}`),
  ...drawn.states
    .filter(({ id, at: circle }) => id !== own && meet(at, circle))
    .map(({ number }) => `circle ${number}`),
  // Each line, every 2 pixels.
  ...drawn.lines
    .filter(({ points }) =>
      points.slice(1).some(([x, y], i) => {
        const [a, b] = points[i];
        const steps = Math.ceil(Math.hypot(x - a, y - b) / 2);
        return Array.from({ length: steps + 1 }, (_, n) => n / steps).some(
          (part) =>
            meet(at, {
              x: a + (x - a) * part - 0.5,
              y: b + (y - b) * part - 0.5,
              width: 1,
              height: 1,
            }),
        );
      }),
    )
    .map(({ k }) => `line ${k}`),
];

test("the triangle lies in the picture, at its circle, on no number, name, line, box or other circle, in every workflow at hand", async () => {
  const t = i18n.getFixedT("de") as unknown as T;
  let places = 0;
  for (const { view, editing } of [
    ...STATES,
    without(1, "w2"),
    without(5, "w2"),
  ]) {
    const names = editing.circle_names;
    const drawn = await drawView(
      view,
      "linux",
      t,
      undefined,
      true,
      undefined,
      names,
    );
    for (const circle of drawn.states) {
      const at = warningPlace(drawn, circle);
      const middle = {
        x: circle.at.x + circle.at.width / 2,
        y: circle.at.y + circle.at.height / 2,
      };
      const says = covered(drawn, at, circle.id);
      if (meet(at, { x: middle.x - 6, y: middle.y - 6, width: 12, height: 12 }))
        says.push("number");
      if (
        circle.name &&
        meet(at, {
          x: middle.x - circle.name.length * 4,
          y: circle.at.y + circle.at.height + 5,
          width: circle.name.length * 8,
          height: 14,
        })
      )
        says.push("name");
      if (!meet(at, circle.at)) says.push("away");
      if (
        at.x < 0 ||
        at.y < 0 ||
        at.x + at.width > drawn.width ||
        at.y + at.height > drawn.height
      )
        says.push("outside");
      expect([circle.number, says]).toEqual([circle.number, []]);
      places++;
    }
  }
  expect(places).toBeGreaterThan(80);
});

test("the plus and the triangle of a circle share no place, at any size", async () => {
  const t = i18n.getFixedT("de") as unknown as T;
  let places = 0;
  const over: number[][] = [];
  for (const { view, editing } of [
    ...STATES,
    without(1, "w2"),
    without(5, "w2"),
    tapped(),
  ]) {
    const drawn = await drawView(
      view,
      "linux",
      t,
      undefined,
      true,
      undefined,
      editing.circle_names,
    );
    for (const circle of drawn.states)
      for (const scale of [0.5, 0.75, 1, 1.5, 2.5]) {
        const mark = warningPlace(drawn, circle);
        const { x, y, r } = plusPlace(drawn, circle, scale, [mark]);
        // From the middle of the disc one presses to the triangle's square.
        const far = Math.hypot(
          Math.max(mark.x * scale - x, 0, x - (mark.x + mark.width) * scale),
          Math.max(mark.y * scale - y, 0, y - (mark.y + mark.height) * scale),
        );
        // Pressed is a little more than seen; made very small, that may touch.
        const apart = scale < 0.75 ? r : r + AROUND_PLUS;
        if (far < apart - 0.01) over.push([circle.number, scale, far, r]);
        places++;
      }
  }
  expect(over).toEqual([]);
  expect(places).toBeGreaterThan(400);
});
