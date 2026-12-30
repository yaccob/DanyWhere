// DanyWhere: the size of the diagram in its frame: whatever is under the
// fingers of a pinch, or under the pointer with Ctrl and the wheel, stays
// there, and a fitted diagram stays fitted as the window's own size changes.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { withSizes } from "@/test/layout";
import { WorkflowPicture } from "./WorkflowPicture";

const WIDTH = 1600;

/** A diagram of that height, without a box in it. */
const drawn = (height: number): Drawn => ({
  svg: "<svg/>",
  width: WIDTH,
  height,
  circles: [],
  boxes: [],
  states: [],
  lines: [],
  missing: [],
  problems: [],
  heads: { line: "", dead: "" },
});

const frame = () => screen.getByTestId("workflow-picture");

/** Shows a diagram in a frame of `width` × 440 whose corner lies at 200, 100
 * of the window; `exact`: its width before the browser rounds it. */
const show = (height: number, width = 800, exact?: number) => {
  const seen = { width };
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: () => seen.width,
      offsetWidth: () => seen.width,
      width: () => seen.width,
      clientHeight: 440,
      offsetHeight: 440,
      height: 440,
    },
  });
  const shown = drawn(height);
  render(<WorkflowPicture drawn={shown} of="a" label="A" takes="none" />);
  frame().getBoundingClientRect = () =>
    new DOMRect(200, 100, exact ?? seen.width, 440);
  return {
    resize: (to: number) =>
      act(async () => {
        seen.width = to;
        window.dispatchEvent(new Event("resize"));
      }),
  };
};

const scale = (): number => {
  const inner = frame().firstElementChild as HTMLElement;
  return parseFloat(inner.style.width) / WIDTH;
};

/** The point of the diagram that lies at `x`, `y` of the window. */
const under = (x: number, y: number) => {
  const el = frame();
  const { paddingLeft, paddingTop } = (el.firstElementChild as HTMLElement)
    .style;
  return {
    x: (x - 200 + el.scrollLeft - parseFloat(paddingLeft || "0")) / scale(),
    y: (y - 100 + el.scrollTop - parseFloat(paddingTop || "0")) / scale(),
  };
};

/** Turns the wheel, or scrolls with two fingers; whether the diagram took it
 * from the page. */
const wheel = async (deltaY: number, held: { ctrlKey?: boolean } = {}) => {
  const event = new Event("wheel", { bubbles: true, cancelable: true });
  Object.assign(event, { clientX: 600, clientY: 320, deltaY, ...held });
  await act(async () => void frame().dispatchEvent(event));
  return event.defaultPrevented;
};

/** What WebKit sends of a pinch: `scale` counts from the pinch's start. */
const gesture = (type: string, x: number, y: number, by: number) =>
  act(async () => {
    const event = new Event(type, { bubbles: true, cancelable: true });
    Object.assign(event, { clientX: x, clientY: y, scale: by });
    frame().dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  });

const pinch = async (x: number, y: number, ...scales: number[]) => {
  await gesture("gesturestart", x, y, 1);
  for (const by of scales) await gesture("gesturechange", x, y, by);
};

/** `a` and `b` lie at most `pixels` of the frame apart, whose scrolling goes
 * by whole ones; each turn of the wheel rounds anew. */
const near = (
  a: { x: number; y: number },
  b: { x: number; y: number },
  pixels = 1,
) => {
  const off = pixels / scale();
  expect(Math.abs(a.x - b.x)).toBeLessThanOrEqual(off);
  expect(Math.abs(a.y - b.y)).toBeLessThanOrEqual(off);
};

describe("a pinch in the diagram", () => {
  for (const [what, height] of [
    ["taller than the frame", 1400],
    ["lower than the frame", 500],
  ] as const) {
    for (const [x, y] of [
      [260, 130],
      [930, 310],
      [600, 320],
    ]) {
      test(`keeps what is under the fingers there, at ${x}, ${y}, a diagram ${what}`, async () => {
        show(height);
        expect(scale()).toBe(0.5);
        const point = under(x, y);
        await pinch(x, y, 1.1, 1.4, 2, 3.1);
        expect(scale()).toBeCloseTo(1.55, 5);
        near(under(x, y), point);
        // Also once they leave it.
        await gesture("gestureend", x, y, 3.1);
        near(under(x, y), point);
        // The next pinch goes on from there, at other fingers' place.
        const next = under(700, 250);
        await pinch(700, 250, 0.9, 0.8);
        expect(scale()).toBeCloseTo(1.24, 5);
        near(under(700, 250), next);
      });
    }
  }

  test("made smaller it stays under the fingers and comes to rest at its edges", async () => {
    show(1400);
    const point = under(930, 500);
    await pinch(930, 500, 0.9, 0.5);
    near(under(930, 500), point);
    await gesture("gestureend", 930, 500, 0.5);
    expect(scale()).toBe(0.25);
    near(under(200, 100), { x: 0, y: 0 });
  });

  test("a little larger, still lower than its frame, it stays there too", async () => {
    show(500);
    const point = under(600, 220);
    await pinch(600, 220, 1.1);
    await gesture("gestureend", 600, 220, 1.1);
    near(under(600, 220), point);
  });

  test("of many small steps goes nowhere", async () => {
    show(1400);
    const point = under(777, 333);
    await pinch(777, 333, ...Array.from({ length: 60 }, (_, i) => 1 + i / 23));
    near(under(777, 333), point);
  });
});

describe("Ctrl and the wheel, which is a pinch in Chromium", () => {
  test("keep what is under the pointer there", async () => {
    show(500);
    const point = under(600, 320);
    for (let i = 0; i < 4; i++)
      expect(await wheel(-40, { ctrlKey: true })).toBe(true);
    expect(scale()).toBeGreaterThan(1);
    near(under(600, 320), point, 2);
  });

  test("the wheel alone, two fingers that scroll, never changes the size", async () => {
    show(1400);
    for (const deltaY of [3, -120, 40]) expect(await wheel(deltaY)).toBe(false);
    expect(scale()).toBe(0.5);
  });
});

describe("the whole window's size", () => {
  // At 200 % the same window is 400 of the page's pixels wide where it was
  // 800, each twice as large on the screen.
  test("a fitted diagram fills the width as before, not twice as large", async () => {
    const { resize } = show(500);
    expect(scale() * WIDTH).toBe(800);
    await resize(400);
    expect(scale() * WIDTH).toBe(400);
    await resize(800);
    expect(scale() * WIDTH).toBe(800);
  });

  test("a fitted diagram leaves nothing to scroll where a pixel of the page is none of the screen", async () => {
    const real = window.devicePixelRatio;
    window.devicePixelRatio = 1.15;
    try {
      show(500, 577);
      expect(scale() * WIDTH).toBeCloseTo(576, 5);
    } finally {
      window.devicePixelRatio = real;
    }
  });

  // WebKit at 200 %, in a window of an odd width: 436.5 of the page's pixels,
  // each two of the screen's, and `clientWidth` says 437.
  test("nor where the browser rounds the frame's width up", async () => {
    const real = window.devicePixelRatio;
    window.devicePixelRatio = 2;
    try {
      const { resize } = show(500, 437, 436.5);
      await resize(437);
      expect(scale() * WIDTH).toBeLessThanOrEqual(436.5);
      expect(scale() * WIDTH).toBeGreaterThan(435);
    } finally {
      window.devicePixelRatio = real;
    }
  });

  test("its keys aren't the diagram's: + and 0 alone are", async () => {
    show(500);
    for (const key of ["+", "=", "-", "0"]) {
      for (const held of [{ metaKey: true }, { ctrlKey: true }]) {
        await act(async () => {
          expect(fireEvent.keyDown(frame(), { key, ...held })).toBe(true);
        });
      }
    }
    expect(scale()).toBe(0.5);
    await act(async () => {
      fireEvent.keyDown(frame(), { key: "+" });
    });
    expect(scale()).toBeCloseTo(0.625, 5);
  });
});

test("a box added comes in sight, though its picture comes before the form that added it is closed", async () => {
  show(400);
  const state = {
    id: 0,
    number: 0,
    circles: [0],
    called: [0],
    held: [],
    phase: "idle" as const,
    at: { x: 20, y: 100, width: 44, height: 44 },
  };
  const box = {
    k: 0,
    from: 0,
    to: null,
    at: { x: 1300, y: 100, width: 160, height: 46 },
  } as unknown as DrawnBox;
  const before: Drawn = { ...drawn(400), states: [state] };
  const after: Drawn = { ...before, svg: "<svg id='b'/>", boxes: [box] };
  const page = {
    of: "a",
    label: "A",
    takes: "all",
    field: <p />,
  } as const;
  const { rerender } = render(
    <WorkflowPicture
      {...page}
      drawn={before}
      chosen={{ kind: "circle", id: 0 }}
    />,
  );
  const [el] = screen.getAllByTestId("workflow-picture").slice(-1);
  const larger = screen.getAllByRole("button", { name: "Larger" }).slice(-1)[0];
  for (let i = 0; i < 5; i++) await act(async () => larger.click());
  const lies = () => {
    const { style } = el.firstElementChild as HTMLElement;
    const by = parseFloat(style.width) / WIDTH;
    const from = parseFloat(style.paddingLeft || "0") - el.scrollLeft;
    return [from + box.at.x * by, from + (box.at.x + box.at.width) * by];
  };
  expect(lies()[1] > 800).toBe(true);
  await act(async () =>
    rerender(
      <WorkflowPicture
        {...page}
        drawn={after}
        chosen={{ kind: "box", k: 0 }}
        bring
        added={{ drawn: after, parts: [{ at: box.at, round: false }] }}
      />,
    ),
  );
  expect(lies()[0] >= 0 && lies()[1] <= 800).toBe(true);
});

test("what leads out of a state clicked at the edge comes in sight, uncovered, and stays so as the diagram is made larger", async () => {
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: 800,
      offsetWidth: 800,
      width: 800,
      clientHeight: 440,
      offsetHeight: 440,
      height: 440,
    },
    ".absolute:has(> [data-testid='the-field'])": {
      offsetWidth: 300,
      offsetHeight: 260,
    },
  });
  const circle = (id: number, x: number, y: number) => ({
    id,
    number: id,
    circles: [id],
    called: [id],
    held: [],
    phase: "idle" as const,
    at: { x, y, width: 44, height: 44 },
  });
  const box = (k: number, x: number, y: number) =>
    ({
      k,
      from: 1,
      to: null,
      on: "press",
      key: `f${k + 1}`,
      actions: [],
      exits: [`e${k}`],
      at: { x, y, width: 100, height: 24 },
    }) as unknown as DrawnBox;
  const page: Drawn = {
    ...drawn(400),
    states: [circle(0, 20, 100), circle(1, 700, 100)],
    boxes: [box(0, 850, 90), box(1, 850, 130)],
  };
  render(
    <WorkflowPicture
      of="a"
      label="A"
      takes="all"
      field={<p data-testid="the-field" />}
      drawn={page}
      chosen={{ kind: "circle", id: 1 }}
    />,
  );
  const el = frame();
  const hidden = () => {
    const { style } = el.firstElementChild as HTMLElement;
    const by = parseFloat(style.width) / WIDTH;
    const corner = [
      parseFloat(style.paddingLeft || "0") - el.scrollLeft,
      parseFloat(style.paddingTop || "0") - el.scrollTop,
    ];
    const card = screen.getByTestId("the-field").parentElement!.style;
    const [left, top] = [parseFloat(card.left) - 1, parseFloat(card.top) - 1];
    const high = Math.min(260, parseFloat(card.maxHeight));
    return [page.states[1], ...page.boxes].filter(({ at }) => {
      const x = corner[0] + at.x * by;
      const y = corner[1] + at.y * by;
      const [width, height] = [at.width * by, at.height * by];
      const isIn =
        x >= 0 &&
        y >= 0 &&
        x + width <= el.clientWidth &&
        y + height <= el.clientHeight;
      const isUnder =
        x < left + 300 &&
        left < x + width &&
        y < top + high &&
        top < y + height;
      return !isIn || isUnder;
    }).length;
  };
  expect(hidden()).toBe(0);
  const larger = screen.getByRole("button", { name: "Larger" });
  for (let i = 0; i < 4; i++) {
    await act(async () => larger.click());
    expect([i, hidden()]).toEqual([i, 0]);
  }
});

test("where what leads straight out of a state has no room beside its field, the diagram gets smaller, and no more than that", async () => {
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: 900,
      offsetWidth: 900,
      width: 900,
      clientHeight: 440,
      offsetHeight: 440,
      height: 440,
    },
    ".absolute:has(> [data-testid='the-field'])": {
      offsetWidth: 360,
      offsetHeight: 500,
    },
  });
  const circle = (id: number, x: number) => ({
    id,
    number: id,
    circles: [id],
    called: [id],
    held: [],
    phase: "idle" as const,
    at: { x, y: 300, width: 90, height: 90 },
  });
  const page = (long: number): Drawn => ({
    ...drawn(700),
    states: [circle(0, 20), circle(1, 200), circle(2, 200 + long)],
    boxes: [
      {
        k: 0,
        from: 1,
        to: 2,
        on: "press",
        key: "space",
        actions: [],
        exits: ["e"],
        at: { x: 400, y: 330, width: 160, height: 30 },
      } as unknown as DrawnBox,
    ],
  });
  /** The size of the diagram with state 1 open, at 100 % before. */
  const sizeWith = async (long: number) => {
    const shown = page(long);
    const at = (chosen: number | null) => (
      <WorkflowPicture
        of="a"
        label="A"
        takes="all"
        field={chosen === null ? undefined : <p data-testid="the-field" />}
        drawn={shown}
        chosen={chosen === null ? null : { kind: "circle", id: chosen }}
      />
    );
    const { rerender, unmount } = render(at(null));
    for (let i = 0; i < 10 && scale() < 1; i++)
      await act(async () =>
        screen.getByRole("button", { name: "Larger" }).click(),
      );
    const before = scale();
    await act(async () => rerender(at(1)));
    const { style } = frame().firstElementChild as HTMLElement;
    const x = parseFloat(style.paddingLeft || "0") - frame().scrollLeft;
    const card = screen.getByTestId("the-field").parentElement!.style;
    const result = {
      before,
      after: scale(),
      right: x + (200 + long + 90) * scale(),
      top: parseFloat(style.paddingTop || "0") - frame().scrollTop,
      card: [parseFloat(card.left), parseFloat(card.top)],
    };
    unmount();
    return result;
  };
  const near = await sizeWith(420);
  expect(near.after).toBe(near.before);
  const far = await sizeWith(900);
  expect(far.after).toBeLessThan(far.before);
  expect(far.after).toBeGreaterThanOrEqual(0.5);
  expect(far.right).toBeLessThanOrEqual(900);
  // Never so small that it can't be read any more.
  expect((await sizeWith(1300)).after).toBeGreaterThanOrEqual(0.5);
});
