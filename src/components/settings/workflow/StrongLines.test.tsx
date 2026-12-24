// DanyWhere: pointing at a box, a circle or a line of the workflow's
// diagram, or having the keyboard on one, makes its lines stand out and dims
// the others (user, 2026-12-23). The diagram itself stays the drawer's.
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

type Point = [number, number];
const moveTo = ([x, y]: Point, more = {}) =>
  act(async () => {
    fireEvent.pointerMove(frame(), {
      clientX: x * scale() - frame().scrollLeft,
      clientY: y * scale() - frame().scrollTop,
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

test("on a box its way in and its way out stand out, back to rest too", async () => {
  await show();
  for (const box of boxes()) {
    const k = box.getAttribute("data-box");
    await moveTo(inBox(box));
    expect(strong()).toEqual([`into ${k}`, `out of ${k}`]);
  }
});

test("on a circle every line that ends or begins there stands out, and no other", async () => {
  await show();
  for (const circle of circles()) {
    await moveTo(inCircle(circle));
    const its = wayEnds()
      .filter(({ at }) =>
        [at[0], at[at.length - 1]].some((p) => touches(circle, p)),
      )
      .map(({ d }) => d);
    expect(its.length).toBeGreaterThan(0);
    expect(strongWays().sort()).toEqual(its.sort());
  }
});

test("near a line it stands out alone, and a click there still opens nothing", async () => {
  await show();
  for (const { d, at } of wayEnds()) {
    // Just behind its beginning, a little beside it.
    await moveTo([at[0][0] + 5, at[0][1] + 1]);
    expect(strongWays()).toEqual([d]);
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
  const box = boxes()[0];
  await moveTo(inBox(box));
  expect(strong()?.length).toBe(2);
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
  const k = second.getAttribute("data-box");
  expect(strong()).toEqual([`into ${k}`, `out of ${k}`]);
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
  const k = second.getAttribute("data-box");
  expect(strong()).toEqual([`into ${k}`, `out of ${k}`]);
});

test("while the picture is dragged the same lines stay", async () => {
  await show();
  const [first] = boxes();
  const k = first.getAttribute("data-box");
  const [x, y] = inBox(first).map((v) => v * scale());
  await moveTo(inBox(first));
  await act(async () => {
    const there = { clientX: x + 90, clientY: y + 90 };
    fireEvent.pointerDown(frame(), { button: 0, clientX: x, clientY: y });
    // The browser says first that the frame has the pointer now.
    fireEvent.pointerOver(frame(), there);
    fireEvent.pointerMove(frame(), there);
  });
  expect(strong()).toEqual([`into ${k}`, `out of ${k}`]);
});

test("the keyboard on a box's or a circle's button does the same, a pointer that moves goes first, and leaving puts all back", async () => {
  await show();
  const list = screen.getByTestId("workflow-list");
  const button = (part: string) =>
    list.querySelector<HTMLElement>(`[data-opens="${part}"]`)!;
  for (const box of boxes()) {
    const k = box.getAttribute("data-box");
    await act(async () => button(`box ${k}`).focus());
    expect(strong()).toEqual([`into ${k}`, `out of ${k}`]);
  }
  const circle = circles()[1];
  await moveTo(inCircle(circle));
  const byPointer = strong();
  await leave();
  await act(async () =>
    button(`circle ${circle.getAttribute("data-state")}`).focus(),
  );
  expect(strong()).toEqual(byPointer);
  const box = boxes()[0];
  await moveTo(inBox(box));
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
    lines: ["into", "out of"].map(
      (way) => `${way} ${box.getAttribute("data-box")}`,
    ),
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
  expect(strong()?.length).toBe(2);
  // Closing only hides it, and no pointer leaves a hidden window.
  await act(async () => {
    window.dispatchEvent(new Event("blur"));
  });
  expect(strong()).toBe(null);
  await moveTo(inBox(first));
  expect(strong()?.length).toBe(2);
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
