// DanyWhere: pointing at a box or a circle of the workflow's diagram, or
// having the keyboard on one, makes every way that leads to it and on from it
// stand out, over all steps up to rest (user, 2026-12-27), and lights the boxes
// and circles on them; pointing at a line makes that one stand out. The other
// lines are dimmed. The diagram itself stays the drawer's.
// Where things lie is read from the drawn picture; the frame has a size
// here, so the picture is shown smaller than it is drawn.
import { beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
} from "@testing-library/react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import many from "@/lib/workflowDiagram/testdata/manyKeys.json";
import { useSettingsStore } from "@/stores/settingsStore";
import { settingsWith } from "@/test/fixtures";
import { mockCommand, ok } from "@/test/bindings-mock";
import { withSizes } from "@/test/layout";
import { renderPage } from "@/test/render";
import { WorkflowSettings } from "./WorkflowSettings";
import stored from "./testdata/views.json";

setDefaultTimeout(60_000);

const VIEWS = stored as unknown as Record<string, WorkflowView>;
const FACTORY = {
  earlier_dictations: false,
  pieces: {
    text: { along: true, after: "disabled" },
    context: { along: true, after: "kept" },
  },
};

beforeEach(() => {
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: 1000,
      clientHeight: 500,
      width: 1000,
    },
  });
});

const show = async (editable = true, view = VIEWS["factory-macos"]) => {
  cleanup();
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
        circles: [0],
        circle_names: [],
        keys_at: [],
        exits: [],
        defaults: FACTORY,
        factory: FACTORY,
        parameters: [],
      }) as unknown as WorkflowEditing,
  );
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await screen.findByTestId("workflow-messages");
};

const frame = () => screen.getByTestId("workflow-picture");
const holder = () => screen.getByTestId("workflow-svg");
const picture = () => holder().querySelector("svg")!;
const scale = () =>
  parseFloat((frame().firstElementChild as HTMLElement).style.width) /
  Number(picture().getAttribute("viewBox")!.split(" ")[2]);
const n = (el: Element, name: string) => Number(el.getAttribute(name));

/** The lines that stand out, as "into 3" or "out of 3" by the box; null
 * while the picture is at rest. */
const strong = (): string[] | null => {
  const over = screen.queryByTestId("workflow-strong-lines");
  expect(holder().dataset.dimmed !== undefined).toBe(over !== null);
  return (
    over &&
    [...over.querySelectorAll("[data-line]")]
      .map((line) => line.getAttribute("data-line")!)
      .sort()
  );
};
/** The strong lines' ways, each of which the picture has too. */
const strongWays = () =>
  [
    ...screen
      .getByTestId("workflow-strong-lines")
      .querySelectorAll("[data-line][marker-end]"),
  ].map((line) => line.getAttribute("d")!);

/** The boxes and circles lit with them, as "box 3" or "circle 1". */
const litParts = () =>
  [
    ...document.querySelectorAll(
      "[data-testid=workflow-lit-parts] [data-on-way]",
    ),
  ]
    .map((part) => part.getAttribute("data-on-way")!)
    .sort();

/** The frame around the part the keyboard is at. */
const stands = () => [
  ...document.querySelectorAll("[data-testid=workflow-marks] [data-stands]"),
];

type Point = [number, number];
/** The room beside a picture drawn anew, whose boxes stay where they were. */
const roomAt = (side: "paddingLeft" | "paddingTop") =>
  parseFloat((frame().firstElementChild as HTMLElement).style[side]) || 0;
const moveTo = ([x, y]: Point, more = {}) =>
  act(async () => {
    fireEvent.pointerMove(frame(), {
      clientX: x * scale() + roomAt("paddingLeft") - frame().scrollLeft,
      clientY: y * scale() + roomAt("paddingTop") - frame().scrollTop,
      ...more,
    });
  });
const leave = () =>
  act(async () => {
    fireEvent.pointerOut(frame(), { relatedTarget: document.body });
    fireEvent.pointerLeave(frame());
  });
const boxes = () => [...picture().querySelectorAll("[data-box]")];
const circles = () => [...picture().querySelectorAll("[data-state]")];
const inBox = (box: Element): Point => {
  const rect = box.querySelector("rect")!;
  return [n(rect, "x") + 4, n(rect, "y") + 4];
};
const inCircle = (circle: Element): Point => {
  const round = circle.querySelector("circle")!;
  return [n(round, "cx"), n(round, "cy")];
};
/** The picture's lines in the order of the boxes: each box's way in and,
 * where it doesn't lead back to rest, its way out. */
const wayEnds = () =>
  [...picture().children]
    .filter((el) => el.tagName.toLowerCase() === "path")
    .map((path) => {
      const at = path
        .getAttribute("d")!
        .match(/[ML][^ ]+/g)!
        .map((p) => p.slice(1).split(",").map(Number) as Point);
      return { d: path.getAttribute("d")!, at };
    });
const touches = (circle: Element, [x, y]: Point) => {
  const [cx, cy] = inCircle(circle);
  const r = n(circle.querySelector("circle")!, "r");
  return Math.abs(Math.hypot(x - cx, y - cy) - r) < 0.7;
};

/** The ways to `start` and on from it, worked out from where the picture's
 * lines begin and end: over the lines again and again until none is new. */
const waysOn = (start: string) => {
  const nameOf = (at: Point) => {
    const circle = circles().find((one) => touches(one, at));
    if (circle) return `circle ${circle.getAttribute("data-state")}`;
    const box = boxes().find((one) => {
      const rect = one.querySelector("rect")!;
      const [x, y] = [n(rect, "x"), n(rect, "y")];
      return (
        [x, x + n(rect, "width")].some(
          (side) => Math.abs(side - at[0]) < 0.7,
        ) &&
        at[1] > y - 0.7 &&
        at[1] < y + n(rect, "height") + 0.7
      );
    })!;
    return `box ${box.getAttribute("data-box")}`;
  };
  // Rest is the leftmost circle.
  const [first] = circles().sort((a, b) => inCircle(a)[0] - inCircle(b)[0]);
  const rest = `circle ${first.getAttribute("data-state")}`;
  const joins = wayEnds().map(({ at }) => {
    const from = nameOf(at[0]);
    const to = nameOf(at[at.length - 1]);
    const line = to.startsWith("box ")
      ? to.replace("box", "into")
      : from.replace("box", "out of");
    return { from, to, line };
  });
  // A box without a line on leads back to rest, in a ball.
  for (const box of boxes()) {
    const from = `box ${box.getAttribute("data-box")}`;
    if (!joins.some((join) => join.from === from))
      joins.push({ from, to: rest, line: from.replace("box", "out of") });
  }
  const lines = new Set<string>();
  const parts = new Set([start]);
  for (const [near, far] of [
    ["from", "to"],
    ["to", "from"],
  ] as const) {
    const reached = new Set([start]);
    for (let before = -1; before !== reached.size; ) {
      before = reached.size;
      for (const join of joins) {
        const at = join[near];
        if (!reached.has(at) || (at === rest && start !== rest)) continue;
        lines.add(join.line);
        reached.add(join[far]);
      }
    }
    for (const part of reached) parts.add(part);
  }
  return { lines: [...lines].sort(), parts: [...parts].sort() };
};
const waysOnBox = (box: Element) =>
  waysOn(`box ${box.getAttribute("data-box")}`).lines;
const nowOut = () => ({ lines: strong(), parts: litParts() });

test("at rest nothing stands out, and pointing never touches the picture", async () => {
  await show();
  const before = holder().innerHTML;
  expect(strong()).toBe(null);
  for (const box of boxes()) await moveTo(inBox(box));
  expect(strong() === null).toBe(false);
  expect(holder().innerHTML === before).toBe(true);
  await leave();
  expect(strong()).toBe(null);
  expect(holder().innerHTML === before).toBe(true);
});

test("on a box or a circle every way to it and on from it stands out over all steps up to rest, with the boxes and circles on them, and nothing else", async () => {
  await show();
  const seen = new Set<number>();
  const on = [
    ...boxes().map((box) => ({
      part: `box ${box.getAttribute("data-box")}`,
      at: inBox(box),
    })),
    ...circles().map((circle) => ({
      part: `circle ${circle.getAttribute("data-state")}`,
      at: inCircle(circle),
    })),
  ];
  for (const { part, at } of on) {
    await moveTo(at);
    expect({ part, ...nowOut() }).toEqual({ part, ...waysOn(part) });
    seen.add(strong()!.length);
  }
  // Some parts have more ways than others, and most not all.
  expect(seen.size).toBeGreaterThan(3);
  expect(Math.min(...seen)).toBeLessThan(2 * boxes().length);
  // Nothing of what is lit can be met by a click, and it is lit once.
  expect(
    screen.getByTestId("workflow-lit-parts").getAttribute("class"),
  ).toContain("pointer-events-none");
  expect(frame().dataset.ways).toBe("");
  await leave();
  expect(nowOut()).toEqual({ lines: null, parts: [] });
  expect(frame().dataset.ways).toBe(undefined);
});

test("near a line it stands out alone, and a click there still opens nothing", async () => {
  await show();
  for (const { d, at } of wayEnds()) {
    // Just behind its beginning, a little beside it.
    await moveTo([at[0][0] + 5, at[0][1] + 1]);
    expect(strongWays()).toEqual([d]);
    expect(litParts()).toEqual([]);
  }
  await act(async () => {
    const on = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(picture().querySelector("path")!, on);
    fireEvent.pointerUp(picture().querySelector("path")!, on);
  });
  expect(screen.queryByTestId("workflow-field") === null).toBe(true);
  // Nothing of the strong lines can be met by a click.
  expect(
    screen.getByTestId("workflow-strong-lines").getAttribute("class"),
  ).toContain("pointer-events-none");
});

test("also where the workflow can't be changed", async () => {
  await show(false);
  const box = boxes()[1];
  await moveTo(inBox(box));
  expect(nowOut()).toEqual(waysOn(`box ${box.getAttribute("data-box")}`));
});

test("a finger points at nothing before it presses", async () => {
  await show();
  await moveTo(inBox(boxes()[0]), { pointerType: "touch" });
  expect(strong()).toBe(null);
});

test("the picture moves under a pointer that stays: what is under it now counts", async () => {
  await show();
  const [first, second] = boxes();
  await moveTo(inBox(first));
  const [ax, ay] = inBox(first);
  const [bx, by] = inBox(second);
  await act(async () => {
    frame().scrollLeft += (bx - ax) * scale();
    frame().scrollTop += (by - ay) * scale();
    fireEvent.scroll(frame());
  });
  expect(waysOnBox(second)).not.toEqual(waysOnBox(first));
  expect(strong()).toEqual(waysOnBox(second));
});

test("the page scrolls under a pointer that stays, and some browsers say so by what it is over only", async () => {
  let top = 0;
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: 1000,
      clientHeight: 500,
      width: 1000,
      top: () => top,
    },
  });
  await show();
  // Two boxes, one below the other.
  const [first, second] = boxes()
    .map((box) => boxes().filter((other) => inBox(other)[0] === inBox(box)[0]))
    .find((column) => column.length > 1)!;
  const [x, y] = inBox(first);
  const [, by] = inBox(second);
  await moveTo([x, y]);
  top = (y - by) * scale();
  await act(async () => {
    fireEvent.pointerOver(frame(), {
      clientX: x * scale(),
      clientY: y * scale(),
    });
  });
  expect(waysOnBox(second)).not.toEqual(waysOnBox(first));
  expect(strong()).toEqual(waysOnBox(second));
});

test("while the picture is dragged the same lines stay", async () => {
  await show();
  const [first] = boxes();
  const [x, y] = inBox(first).map((v) => v * scale());
  await moveTo(inBox(first));
  await act(async () => {
    const there = { clientX: x + 90, clientY: y + 90 };
    fireEvent.pointerDown(frame(), { button: 0, clientX: x, clientY: y });
    // The browser says first that the frame has the pointer now.
    fireEvent.pointerOver(frame(), there);
    fireEvent.pointerMove(frame(), there);
  });
  expect(strong()).toEqual(waysOnBox(first));
});

test("the keyboard on a box's or a circle's button does the same, a pointer that moves goes first, and leaving puts all back", async () => {
  await show();
  const list = screen.getByTestId("workflow-list");
  const button = (part: string) =>
    list.querySelector<HTMLElement>(`[data-opens="${part}"]`)!;
  for (const box of boxes()) {
    const k = box.getAttribute("data-box");
    await act(async () => button(`box ${k}`).focus());
    expect(nowOut()).toEqual(waysOn(`box ${k}`));
    // Among all that is lit one sees which box it is, by its frame.
    const [frameOf, ...more] = stands();
    expect(more.length).toBe(0);
    const inside = box.querySelector("rect")!;
    const middle = (el: Element) =>
      [n(el, "x") + n(el, "width") / 2, n(el, "y") + n(el, "height") / 2].map(
        Math.round,
      );
    expect(middle(frameOf)).toEqual(middle(inside));
    // It is filled once, with the others on its ways.
    expect(frameOf.getAttribute("fill")).toBe("none");
    expect(frameOf.getAttribute("class")).not.toContain("fill-");
  }
  const circle = circles()[1];
  await moveTo(inCircle(circle));
  expect(stands().length).toBe(0);
  const byPointer = strong();
  await leave();
  await act(async () =>
    button(`circle ${circle.getAttribute("data-state")}`).focus(),
  );
  expect(strong()).toEqual(byPointer);
  // One whose ways aren't the circle's.
  const box = boxes().find(
    (one) => waysOnBox(one).length < (byPointer?.length ?? 0),
  )!;
  await moveTo(inBox(box));
  expect(strong()).toEqual(waysOnBox(box));
  expect(strong()).not.toEqual(byPointer);
  await leave();
  expect(strong()).toEqual(byPointer);
  await act(async () => (document.activeElement as HTMLElement).blur());
  expect(strong()).toBe(null);
});

test("the keyboard comes to another part while the pointer rests on one: the keyboard's counts until the pointer moves", async () => {
  await show();
  const list = screen.getByTestId("workflow-list");
  const [first, second, third] = boxes().map((box) => ({
    at: inBox(box),
    lines: waysOnBox(box),
    button: list.querySelector<HTMLElement>(
      `[data-opens="box ${box.getAttribute("data-box")}"]`,
    )!,
  }));
  await moveTo(first.at);
  expect(strong()).toEqual(first.lines);
  for (const { button, lines } of [second, third]) {
    await act(async () => button.focus());
    expect(strong()).toEqual(lines);
  }
  // The picture moves for the keyboard, and the browser says again where
  // the pointer rests.
  await act(async () => {
    frame().scrollTop += 7;
    fireEvent.scroll(frame());
  });
  expect(strong()).toEqual(third.lines);
  await act(async () => {
    frame().scrollTop -= 7;
    fireEvent.scroll(frame());
  });
  await moveTo(first.at);
  expect(strong()).toEqual(third.lines);
  await moveTo([first.at[0] + 3, first.at[1]]);
  expect(strong()).toEqual(first.lines);
  // A press where it rests counts as well.
  await act(async () => second.button.focus());
  expect(strong()).toEqual(second.lines);
  await act(async () => {
    const [clientX, clientY] = first.at.map((v) => v * scale());
    fireEvent.pointerDown(frame(), { button: 0, clientX, clientY });
    second.button.blur();
    fireEvent.pointerUp(frame(), { button: 0, clientX, clientY });
  });
  expect(strong()).toEqual(first.lines);
});

test("a window that is closed or left with the pointer on a box shows the picture at rest", async () => {
  await show();
  const [first] = boxes();
  await moveTo(inBox(first));
  expect(strong()).toEqual(waysOnBox(first));
  // Closing only hides it, and no pointer leaves a hidden window.
  await act(async () => {
    window.dispatchEvent(new Event("blur"));
  });
  expect(strong()).toBe(null);
  await moveTo(inBox(first));
  expect(strong()).toEqual(waysOnBox(first));
});

test("a picture made small dims its thin lines less", async () => {
  await show();
  const dimmed = () => Number(holder().style.getPropertyValue("--dimmed"));
  const smaller = screen.getByRole("button", { name: "Smaller" });
  const seen: [number, number][] = [];
  for (let i = 0; i < 8; i += 1) {
    seen.push([scale(), dimmed()]);
    await act(async () => smaller.click());
  }
  expect(seen[7][0]).toBeLessThan(0.2);
  expect(seen[7][1]).toBeGreaterThan(seen[0][1]);
  expect(seen.every(([, kept]) => kept >= 0.4 && kept <= 0.7)).toBe(true);
});

test("what never happens stays grey and dashed as it stands out, in light and dark", async () => {
  try {
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      await show(true, VIEWS["windows-unregistered-f8"]);
      await waitFor(() => expect(wayEnds().length > 0).toBe(true));
      const seen = new Set<string>();
      for (const { d, at } of wayEnds()) {
        await moveTo([at[0][0] + 5, at[0][1]]);
        const own = [...picture().children].find(
          (el) => el.getAttribute("d") === d,
        )!;
        const over = screen
          .getByTestId("workflow-strong-lines")
          .querySelector("[data-line]")!;
        const dashed = own.hasAttribute("stroke-dasharray");
        expect(over.hasAttribute("stroke-dasharray")).toBe(dashed);
        expect(over.getAttribute("stroke") === own.getAttribute("stroke")).toBe(
          dashed,
        );
        expect(n(over, "stroke-width")).toBeGreaterThan(
          2 * n(own, "stroke-width"),
        );
        seen.add(String(dashed));
      }
      expect([...seen].sort()).toEqual(["false", "true"]);
    }
  } finally {
    delete document.documentElement.dataset.theme;
  }
});

test("nothing that stands out carries the mark of a setting the search found, which has an outline and goes dark again", async () => {
  const css = await Bun.file(`${import.meta.dir}/../../../App.css`).text();
  const marks = new Set(
    [...css.matchAll(/^\s*((?:\[data-[\w-]+\])+)\s*\{/gm)].map(([, of]) => of),
  );
  expect([...marks]).toContain("[data-lit]");
  await show();
  await moveTo(inBox(boxes()[0]));
  expect(litParts().length).toBeGreaterThan(1);
  const marked = [frame(), ...frame().querySelectorAll("*")].filter((el) =>
    [...marks].some((mark) => el.matches(mark)),
  );
  expect(
    marked.map((el) => el.getAttribute("data-testid") ?? el.tagName),
  ).toEqual([]);
});

test("another picture under a pointer that stays, and the one before back: only ways of the picture shown stand out", async () => {
  const first = VIEWS["factory-macos"];
  const second = (many as unknown as typeof VIEWS)["3"];
  await show(true, first);
  const box = boxes()[2];
  await moveTo(inBox(box));
  const before = { picture: holder().innerHTML, out: nowOut() };
  let delay = 100;
  const turnTo = async (view: WorkflowView) => {
    const was = holder().innerHTML;
    mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
    delay += 1;
    act(() =>
      useSettingsStore.setState((state) => ({
        settings: { ...state.settings!, paste_delay_ms: delay },
      })),
    );
    await waitFor(() => expect(holder().innerHTML === was).toBe(false), {
      timeout: 30_000,
    });
    // Before the pointer moves again.
    const ways = wayEnds().map(({ d }) => d);
    if (strong())
      expect(strongWays().filter((d) => !ways.includes(d))).toEqual([]);
  };
  await turnTo(second);
  for (const one of boxes().filter((_, i) => i % 5 === 0)) {
    await moveTo(inBox(one));
    expect(nowOut()).toEqual(waysOn(`box ${one.getAttribute("data-box")}`));
  }
  await turnTo(first);
  expect(holder().innerHTML === before.picture).toBe(true);
  await moveTo(inBox(boxes()[2]));
  expect(nowOut()).toEqual(before.out);
});
