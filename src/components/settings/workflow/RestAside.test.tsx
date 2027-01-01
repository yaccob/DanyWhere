// DanyWhere: pointing at a box or a circle of the workflow's diagram, or
// having the keyboard on one, sets aside whatever isn't on a way that leads to
// it or on from it, over all steps up to rest (user, 2026-12-27): lines, their
// heads, boxes, circles and their words. What is on the ways stays exactly as
// it is without a pointer. Of a line, itself and its two ends stay.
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
import { drawnAlone, standing } from "@/test/workflowWays";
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

/** The lines that stay as they are, as "into 3" or "out of 3" by the box;
 * null while the whole picture does. */
const strong = () => standing()?.lines ?? null;
/** The boxes and circles that stay, as "box 3" or "circle 1". */
const staying = () => standing()?.parts ?? [];
/** The ways of the lines that stay, of those with a head. */
const strongWays = () =>
  [...picture().children]
    .filter(
      (el) =>
        el.tagName.toLowerCase() === "path" && !el.hasAttribute("data-aside"),
    )
    .map((path) => path.getAttribute("d")!);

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
const places = () => [...picture().querySelectorAll("[data-place]")];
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

/** Every line with the parts it joins, by where it begins and ends, and which
 * part is rest. */
const joinsNow = () => {
  const nameOf = (at: Point) => {
    const circle = circles().find((one) => touches(one, at));
    if (circle) return `circle ${circle.getAttribute("data-state")}`;
    const box = [...boxes(), ...places()].find((one) => {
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
    const place = box.getAttribute("data-place");
    return place ? `place ${place}` : `box ${box.getAttribute("data-box")}`;
  };
  // Rest is the leftmost circle.
  const [first] = circles().sort((a, b) => inCircle(a)[0] - inCircle(b)[0]);
  const rest = `circle ${first.getAttribute("data-state")}`;
  const joins = wayEnds().map(({ at }) => {
    const from = nameOf(at[0]);
    const to = nameOf(at[at.length - 1]);
    const line = to.startsWith("circle ")
      ? from.replace("box", "out of")
      : to.replace(/^(box|place)/, "into");
    return { from, to, line };
  });
  // A box without a line on leads back to rest, in a ball.
  for (const box of boxes()) {
    const from = `box ${box.getAttribute("data-box")}`;
    if (!joins.some((join) => join.from === from))
      joins.push({ from, to: rest, line: from.replace("box", "out of") });
  }
  return { joins, rest };
};
/** The two parts a line joins, as the picture has them. */
const endsOf = (line: string) => {
  const join = joinsNow().joins.find((one) => one.line === line)!;
  return [join.from, join.to].sort();
};

/** The ways to `start` and on from it, worked out from where the picture's
 * lines begin and end: over the lines again and again until none is new. */
const waysOn = (start: string) => {
  const { joins, rest } = joinsNow();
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
  // Where every way leads there or on from there, nothing recedes.
  if (lines.size === joins.length) return { lines: null, parts: [] };
  return { lines: [...lines].sort(), parts: [...parts].sort() };
};
const waysOnBox = (box: Element) =>
  waysOn(`box ${box.getAttribute("data-box")}`).lines;
const nowOut = () => ({ lines: strong(), parts: staying() });

test("at rest nothing recedes, and what recedes changes nothing the drawer wrote", async () => {
  await show();
  const before = holder().innerHTML;
  expect(strong()).toBe(null);
  for (const box of boxes()) await moveTo(inBox(box));
  expect(strong() === null).toBe(false);
  expect(drawnAlone() === before.trim()).toBe(true);
  await leave();
  expect(strong()).toBe(null);
  expect(holder().innerHTML === before).toBe(true);
});

test("on a box or a circle every way to it and on from it stays over all steps up to rest, with the boxes and circles on them, and all else recedes", async () => {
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
    seen.add(strong()?.length ?? 0);
  }
  // Some parts have more ways than others, and most not all.
  expect(seen.size).toBeGreaterThan(3);
  await leave();
  expect(nowOut()).toEqual({ lines: null, parts: [] });
});

test("near a line it stays with its two ends, and a click there still opens nothing", async () => {
  await show();
  for (const { d, at } of wayEnds()) {
    // Just behind its beginning, a little beside it.
    const ahead = Math.sign(at[1][0] - at[0][0]);
    await moveTo([at[0][0] + 5 * ahead, at[0][1] + 1]);
    expect(strongWays()).toEqual([d]);
    expect(strong()!.length).toBe(1);
    expect(staying()).toEqual(endsOf(strong()![0]));
  }
  await act(async () => {
    const on = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(picture().querySelector("path")!, on);
    fireEvent.pointerUp(picture().querySelector("path")!, on);
  });
  expect(screen.queryByTestId("workflow-field") === null).toBe(true);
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
    // Among all that stays one sees which box it is, by its frame.
    const [frameOf, ...more] = stands();
    expect(more.length).toBe(0);
    const inside = box.querySelector("rect")!;
    const middle = (el: Element) =>
      [n(el, "x") + n(el, "width") / 2, n(el, "y") + n(el, "height") / 2].map(
        Math.round,
      );
    const [there, is] = [middle(frameOf), middle(inside)];
    expect(there.every((at, i) => Math.abs(at - is[i]) <= 1)).toBe(true);
    // The box itself keeps its colours.
    expect(frameOf.getAttribute("fill")).toBe("none");
    expect(frameOf.getAttribute("class")).not.toContain("fill-");
  }
  // One that not every way of the picture leads through.
  const circle = circles().find(
    (one) => waysOn(`circle ${one.getAttribute("data-state")}`).lines,
  )!;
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
    (one) => `${waysOnBox(one) ?? byPointer}` !== `${byPointer}`,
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

/** The "+" at the circle under the pointer: a button beside the circle
 * (`AddExitMark`), no part of the picture. */
const pluses = () => frame().querySelectorAll("[data-add-exit]").length;

/** What of the frame can be seen, with its every attribute but the marks of
 * what recedes, by its place in the picture or over it; without the "+". */
const looks = () => {
  const over = [...frame().querySelectorAll("svg *")].filter(
    (el) =>
      !holder().contains(el) &&
      !el.closest("defs") &&
      !el.closest("[data-add-exit]"),
  );
  return {
    drawn: [...picture().querySelectorAll("*")],
    over: over.map((el) => el.outerHTML),
  };
};

test("what stays looks exactly as without a pointer, the part under it too: nothing changes and nothing is laid over it", async () => {
  await show();
  const plain = looks();
  const were = plain.drawn.map((el) => (el.cloneNode() as Element).outerHTML);
  let receded = 0;
  for (const [at, added] of [
    ...boxes().map((box) => [inBox(box), 0] as const),
    ...circles().map((circle) => [inCircle(circle), 1] as const),
  ]) {
    await moveTo(at);
    expect(pluses()).toBe(added);
    const now = looks();
    expect(now.over).toEqual(plain.over);
    expect(now.drawn.length).toBe(plain.drawn.length);
    now.drawn.forEach((el, i) => {
      if (el.closest("[data-aside]")) receded += 1;
      else expect((el.cloneNode() as Element).outerHTML === were[i]).toBe(true);
    });
  }
  expect(receded).toBeGreaterThan(0);
  // Nor does the style sheet change the one under the pointer.
  const under = [...frame().querySelectorAll("[data-box],[data-state]")];
  for (const el of under)
    expect(el.getAttribute("class") ?? "").not.toContain("hover:");
});

test("a line that recedes takes its head along, and what never happens stays dashed, in light and dark", async () => {
  try {
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      await show(true, VIEWS["windows-unregistered-f8"]);
      await waitFor(() => expect(wayEnds().length > 0).toBe(true));
      const lines = () => [...picture().querySelectorAll(":scope > path")];
      const headOf = (line: Element) =>
        document.getElementById(
          line.getAttribute("marker-end")!.slice("url(#".length, -1),
        )!;
      const before = lines().map((line) => ({
        dashes: line.getAttribute("stroke-dasharray"),
        head: headOf(line),
      }));
      const seen = new Set<string>();
      for (const box of boxes()) {
        await moveTo(inBox(box));
        lines().forEach((line, i) => {
          const { dashes, head } = before[i];
          const aside = line.hasAttribute("data-aside");
          expect(line.getAttribute("stroke-dasharray")).toBe(dashes);
          const now = headOf(line);
          expect(now === head).toBe(!aside);
          // The same head, only paler.
          for (const name of [
            "viewBox",
            "refX",
            "refY",
            "markerWidth",
            "markerHeight",
            "markerUnits",
            "orient",
          ])
            expect(now.getAttribute(name)).toBe(head.getAttribute(name));
          const [is, was] = [now, head].map(
            (one) => one.querySelector("path")!,
          );
          expect(is.getAttribute("d")).toBe(was.getAttribute("d"));
          expect(is.getAttribute("fill")).toBe(was.getAttribute("fill"));
          expect(is.hasAttribute("data-aside")).toBe(aside);
          seen.add(`${aside} ${dashes !== null}`);
        });
      }
      expect([...seen].sort()).toEqual([
        "false false",
        "false true",
        "true false",
        "true true",
      ]);
    }
  } finally {
    delete document.documentElement.dataset.theme;
  }
});

test("the box whose field is open keeps its ways while the pointer is elsewhere, and all of the picture is back once it closes", async () => {
  await show();
  const [first, second] = boxes();
  const k = first.getAttribute("data-box");
  await act(async () => {
    screen
      .getByTestId("workflow-list")
      .querySelector<HTMLElement>(`[data-opens="box ${k}"]`)!
      .click();
  });
  await screen.findByTestId("workflow-field");
  expect(nowOut()).toEqual(waysOn(`box ${k}`));
  await moveTo(inBox(second));
  expect(strong()).toEqual(waysOnBox(second));
  await leave();
  expect(strong()).toEqual(waysOnBox(first));
  await act(async () => {
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  });
  await waitFor(() =>
    expect(screen.queryByTestId("workflow-field") === null).toBe(true),
  );
  await act(async () => (document.activeElement as HTMLElement).blur());
  expect(strong()).toBe(null);
});

test("nothing in the picture carries the mark of a setting the search found, which has an outline and goes dark again", async () => {
  const css = await Bun.file(`${import.meta.dir}/../../../App.css`).text();
  const marks = new Set(
    [...css.matchAll(/^\s*((?:\[data-[\w-]+\])+)\s*\{/gm)].map(([, of]) => of),
  );
  expect([...marks]).toContain("[data-lit]");
  await show();
  await moveTo(inBox(boxes()[1]));
  expect(staying().length).toBeGreaterThan(1);
  const marked = [frame(), ...frame().querySelectorAll("*")].filter((el) =>
    [...marks].some((mark) => el.matches(mark)),
  );
  expect(
    marked.map((el) => el.getAttribute("data-testid") ?? el.tagName),
  ).toEqual([]);
});

test("another picture under a pointer that stays, and the one before back: only ways of the picture shown stay", async () => {
  const first = VIEWS["factory-macos"];
  const second = (many as unknown as typeof VIEWS)["3"];
  await show(true, first);
  const box = boxes()[2];
  await moveTo(inBox(box));
  const before = { picture: drawnAlone(), out: nowOut() };
  let delay = 100;
  const turnTo = async (view: WorkflowView) => {
    const was = drawnAlone();
    mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
    delay += 1;
    act(() =>
      useSettingsStore.setState((state) => ({
        settings: { ...state.settings!, paste_delay_ms: delay },
      })),
    );
    await waitFor(() => expect(drawnAlone() === was).toBe(false), {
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
  expect(drawnAlone() === before.picture).toBe(true);
  await moveTo(inBox(boxes()[2]));
  expect(nowOut()).toEqual(before.out);
});
