// DanyWhere: the diagram as the whole window gets larger and smaller (⌘+, ⌘−
// and ⌘0): fitted at 100 %, it grows with the rest of the page above that.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { sidebarIn, WINDOW_SIZES } from "@/lib/windowSize";
import { useWorkflowPage } from "@/stores/workflowPageStore";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { withSizes } from "@/test/layout";
import type { Chosen } from "./followPicture";
import { WorkflowPicture } from "./WorkflowPicture";

const WIDTH = 1600;
const BOX = { width: 120, height: 60 };

/** A diagram with a box at each of these places. */
const drawn = (height: number, ...places: [number, number][]): Drawn => ({
  svg: "<svg/>",
  width: WIDTH,
  height,
  circles: [],
  boxes: places.map(
    ([x, y], k) =>
      ({
        k,
        from: 0,
        to: null,
        event: "",
        text: "",
        steps: [],
        caps: [],
        muted: false,
        exits: [],
        key: "",
        at: { x, y, ...BOX },
      }) as unknown as DrawnBox,
  ),
  states: [],
  lines: [],
  missing: [],
  problems: [],
  heads: { line: "", dead: "", missing: "" },
});

const real = {
  innerWidth: Object.getOwnPropertyDescriptor(window, "innerWidth"),
  innerHeight: Object.getOwnPropertyDescriptor(window, "innerHeight"),
  devicePixelRatio: Object.getOwnPropertyDescriptor(window, "devicePixelRatio"),
};
afterEach(() => {
  for (const [name, was] of Object.entries(real)) {
    if (was) Object.defineProperty(window, name, was);
    else Reflect.deleteProperty(window, name);
  }
});

const frame = () => screen.getByTestId("workflow-picture");
const inner = () => frame().firstElementChild as HTMLElement;
const scale = () => parseFloat(inner().style.width) / WIDTH;
/** Where the diagram's corner lies in the frame. */
const corner = () => ({
  x: parseFloat(inner().style.paddingLeft || "0") - frame().scrollLeft,
  y: parseFloat(inner().style.paddingTop || "0") - frame().scrollTop,
});
/** The point of the diagram in the middle of the frame. */
const middle = () => ({
  x: (frame().clientWidth / 2 - corner().x) / scale(),
  y: (frame().clientHeight / 2 - corner().y) / scale(),
});

/** How wide the frame is on a page `wide` pixels wide: beside the sidebar,
 * which a narrow one doesn't have, and the page's margins. */
const frameIn = (wide: number) =>
  wide - (wide < 720 ? 0 : wide < 900 ? 208 : 240) - 34;

/** Shows a diagram in a window of `size` of the screen's pixels at `stage`. */
const open = (
  size: { width: number; height: number },
  shown: Drawn,
  first = 1,
  chosen: Chosen | null = null,
) => {
  // Another window, which knows of no place in it.
  useWorkflowPage.setState({ places: {} });
  const at = { ...size, stage: first, told: first };
  const wide = () => Math.round(at.width / at.stage);
  Object.defineProperties(window, {
    innerWidth: { configurable: true, get: wide },
    innerHeight: {
      configurable: true,
      get: () => Math.round(at.height / at.stage),
    },
    devicePixelRatio: { configurable: true, get: () => 2 * at.stage },
  });
  const high = (el: Element) =>
    parseFloat((el as HTMLElement).style.maxHeight) || 440;
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: () => frameIn(wide()),
      offsetWidth: () => frameIn(wide()),
      width: () => frameIn(wide()),
      clientHeight: high,
      offsetHeight: high,
      height: high,
      top: 100,
    },
  });
  const page = (of = "a", picture = shown) => (
    <WorkflowPicture
      drawn={picture}
      of={of}
      label="A"
      takes="all"
      stage={at.told}
      chosen={chosen}
      field={chosen ? <p /> : undefined}
    />
  );
  const { rerender, unmount } = render(page());
  const layout = (stage: number) =>
    act(async () => {
      at.stage = stage;
      window.dispatchEvent(new Event("resize"));
    });
  const tell = (stage: number) =>
    act(async () => {
      at.told = stage;
      rerender(page());
    });
  return {
    page,
    unmount,
    layout,
    tell,
    /** The window's size changes: the page is laid out anew and the settings
     * say so, whichever comes first. */
    to: async (stage: number, first: "layout" | "told" = "layout") => {
      if (first === "told") await tell(stage);
      await layout(stage);
      if (first === "layout") await tell(stage);
    },
    resize: (width: number) =>
      act(async () => {
        at.width = width;
        window.dispatchEvent(new Event("resize"));
      }),
    other: () => act(async () => rerender(page("b"))),
  };
};

/** Scrolls the frame, as far as a browser would. */
const scroll = (left: number, top: number) =>
  act(async () => {
    const el = frame();
    const { style } = inner();
    const far = (...sides: string[]) =>
      sides.reduce((sum, side) => sum + parseFloat(side || "0"), 0);
    const within = (to: number, most: number) =>
      Math.max(0, Math.min(to, Math.floor(most)));
    el.scrollLeft = within(
      el.scrollLeft + left,
      far(style.width, style.paddingLeft, style.paddingRight) - el.clientWidth,
    );
    el.scrollTop = within(
      el.scrollTop + top,
      far(style.height, style.paddingTop, style.paddingBottom) -
        el.clientHeight,
    );
    fireEvent.scroll(frame());
  });
const press = (name: string) =>
  act(async () => void fireEvent.click(screen.getByText(name)));
const key = (pressed: string) =>
  act(async () => void fireEvent.keyDown(frame(), { key: pressed }));

/** The frame's width less the pixel a rounded one may cost. */
const expectFitted = () => {
  const width = scale() * WIDTH;
  expect(width).toBeLessThan(frame().clientWidth + 0.001);
  expect(width).toBeGreaterThan(Math.min(WIDTH, frame().clientWidth) - 2);
  expect(corner().x).toBeCloseTo(0, 3);
};

const WINDOWS = [
  { width: 720, height: 600 },
  { width: 1001, height: 731 },
  { width: 1437, height: 900 },
  { width: 2560, height: 1440 },
];

describe("a fitted diagram and the window's size", () => {
  for (const window of WINDOWS) {
    for (const first of ["layout", "told"] as const) {
      test(`grows with the page, ${window.width} wide, the ${first} first`, async () => {
        const { to } = open(window, drawn(700));
        expectFitted();
        const before = scale();
        for (const size of WINDOW_SIZES.filter((size) => size > 100)) {
          await to(size / 100, first);
          expect(scale()).toBeCloseTo(before, 6);
        }
        await to(1, first);
        expectFitted();
        await to(0.85, first);
        expectFitted();
      });
    }
  }

  test("shows in its middle what was there before", async () => {
    const { to } = open({ width: 1437, height: 900 }, drawn(2400));
    await scroll(0, 300);
    const before = middle();
    for (const size of [1.15, 1.25, 1.5, 1.75, 2]) {
      await to(size);
      expect(Math.abs(middle().x - before.x)).toBeLessThan(3);
      expect(Math.abs(middle().y - before.y)).toBeLessThan(3);
    }
  });

  test("goes back the way it came, scrolled at 100 % too", async () => {
    const { to } = open({ width: 1437, height: 900 }, drawn(2400));
    await scroll(0, 13);
    const way: unknown[] = [];
    const seen = () => ({ scale: scale(), ...corner() });
    for (const size of [1, 1.15, 1.25, 1.5, 1.75, 2]) {
      await to(size);
      way.push(seen());
    }
    for (const size of [1.75, 1.5, 1.25, 1.15, 1]) {
      way.pop();
      await to(size);
      expect(seen()).toEqual(way[way.length - 1] as ReturnType<typeof seen>);
    }
  });

  test("fits again with its button and with 0 at 150 %, and then follows the next change", async () => {
    for (const again of [() => press("Fit Width"), () => key("0")]) {
      const { to, unmount } = open({ width: 1437, height: 900 }, drawn(700));
      await to(1.5);
      expect(scale() * WIDTH).toBeGreaterThan(frame().clientWidth * 1.4);
      await again();
      expectFitted();
      const at150 = scale();
      await to(1.75);
      expect(scale()).toBeCloseTo(at150, 6);
      await to(1.5);
      expectFitted();
      await to(1.25);
      expectFitted();
      await to(1);
      expectFitted();
      const at100 = scale();
      await to(1.5);
      expect(scale()).toBeCloseTo(at100, 6);
      unmount();
    }
  });

  test("opened at 150 % it is as large as one that grew there, and follows the window", async () => {
    for (const window of WINDOWS) {
      const grown = open(window, drawn(700));
      await grown.to(1.5);
      const size = scale();
      grown.unmount();
      const opened = open(window, drawn(700), 1.5);
      expect(Math.abs(scale() - size) * WIDTH).toBeLessThan(2);
      await opened.other();
      expect(Math.abs(scale() - size) * WIDTH).toBeLessThan(2);
      await opened.resize(window.width - 60);
      const least = Math.min(1, frameIn(window.width - 60) / WIDTH);
      expect(Math.abs(scale() - least) * WIDTH).toBeLessThan(2);
      await opened.to(1);
      expectFitted();
      opened.unmount();
    }
  });

  test("keeps the box of an open field in sight", async () => {
    const places: [number, number][] = [
      [10, 20],
      [1470, 20],
      [10, 610],
      [1470, 610],
    ];
    for (const window of WINDOWS) {
      for (const [k, [x, y]] of places.entries()) {
        const { to, unmount } = open(window, drawn(700, ...places), 1, {
          kind: "box",
          k,
        });
        for (const size of [1.15, 1.5, 2, 1.25, 1]) {
          await to(size);
          const left = corner().x + x * scale();
          const top = corner().y + y * scale();
          expect(left).toBeGreaterThanOrEqual(-1);
          expect(top).toBeGreaterThanOrEqual(-1);
          expect(left + BOX.width * scale()).toBeLessThanOrEqual(
            frame().clientWidth + 1,
          );
          expect(top + BOX.height * scale()).toBeLessThanOrEqual(
            frame().clientHeight + 1,
          );
        }
        unmount();
      }
    }
  });

  test("a page laid out anew that nobody explains is a window of another width", async () => {
    const { layout } = open({ width: 1437, height: 900 }, drawn(700));
    await layout(1.5);
    await act(() => new Promise((done) => setTimeout(done, 400)));
    expectFitted();
  });
});

describe("a diagram made larger by hand", () => {
  test("grows as the page does, once, and shows the same place", async () => {
    const { to } = open({ width: 1437, height: 900 }, drawn(2400));
    await key("+");
    await key("+");
    await scroll(150, 200);
    const by = scale();
    const before = middle();
    for (const size of [1.15, 1.5, 2, 1.25, 1, 0.85]) {
      await to(size);
      expect(scale()).toBeCloseTo(by, 6);
    }
    await to(1);
    expect(Math.abs(middle().x - before.x)).toBeLessThan(3);
    expect(Math.abs(middle().y - before.y)).toBeLessThan(3);
  });

  test("at 150 % it stays by hand, and what the fingers are on stays under them", async () => {
    const { to } = open({ width: 1437, height: 900 }, drawn(2400));
    await to(1.5);
    const at = { x: 400, y: 200 };
    const under = () => ({
      x: (at.x - corner().x) / scale(),
      y: (at.y - corner().y) / scale(),
    });
    const before = under();
    const lies = frame().getBoundingClientRect();
    const event = new Event("wheel", { bubbles: true, cancelable: true });
    Object.assign(event, {
      clientX: lies.left + at.x,
      clientY: lies.top + at.y,
      deltaY: -100,
      ctrlKey: true,
    });
    const was = scale();
    await act(async () => void frame().dispatchEvent(event));
    expect(scale()).toBeGreaterThan(was * 1.5);
    expect(Math.abs(under().x - before.x)).toBeLessThan(2 / scale());
    expect(Math.abs(under().y - before.y)).toBeLessThan(2 / scale());
    const by = scale();
    await to(1);
    expect(scale()).toBeCloseTo(by, 6);
  });
});

// Whatever the order: the size by a description of its own. By hand, or above
// the size it was fitted at, nothing but the page grows; else it fits.
// Each round is a test of its own: the time a test may take holds for its
// 25 steps, however busy the computer is with others.
const ROUNDS = Array.from({ length: 60 }, (_, round) => round);
test.each(ROUNDS)(
  "any order of sizes, keys, scrolling and other windows, round %d",
  async (round) => {
    let seed = 635 + round * 7919;
    const random = (below: number) => {
      seed = (seed * 48271) % 2147483647;
      return seed % below;
    };
    const sizes = WINDOW_SIZES.map((size) => size / 100);
    const size = { ...WINDOWS[random(WINDOWS.length)] };
    let stage = 1;
    let fittedAt: number | null = 1;
    const page = open(size, drawn(random(2) ? 700 : 2400));
    for (let step = 0; step < 25; step++) {
      const before = { scale: scale(), ...corner() };
      const what = random(9);
      if (what < 5) {
        const at = sizes.indexOf(stage);
        const to =
          what === 0
            ? 1
            : sizes[
                Math.max(
                  0,
                  Math.min(sizes.length - 1, at + (what < 3 ? 1 : -1)),
                )
              ];
        const first = random(2) ? "layout" : "told";
        const was = stage;
        await page.to(to, first);
        stage = to;
        if (fittedAt !== null && to <= fittedAt) {
          fittedAt = Math.max(1, to);
          expectFitted();
        } else if (fittedAt === null || was >= fittedAt) {
          expect(scale()).toBeCloseTo(before.scale, 6);
        }
        if (to > was && random(2)) {
          await page.to(was, first);
          stage = was;
          expect({ scale: scale(), ...corner() }).toEqual(before);
        }
      } else if (what === 5) {
        await key(random(2) ? "+" : "-");
        fittedAt = null;
      } else if (what === 6) {
        await key("0");
        fittedAt = Math.max(1, stage);
        expectFitted();
      } else if (what === 7) {
        await scroll(random(200) - 100, random(200) - 100);
        expect(scale()).toBe(before.scale);
      } else {
        size.width = 720 + random(1800);
        await page.resize(size.width);
        if (fittedAt === null) expect(scale()).toBe(before.scale);
        else if (stage <= fittedAt) expectFitted();
      }
    }
    page.unmount();
  },
);

test("the sidebar's widths are those of Sidebar.tsx", async () => {
  expect([719, 720, 899, 900].map(sidebarIn)).toEqual([0, 208, 208, 240]);
  const source = await Bun.file(
    new URL("../../Sidebar.tsx", import.meta.url),
  ).text();
  expect(source).toContain("shrink-0 w-52 min-[900px]:w-60");
  expect(source).toContain('open ? "" : "narrow:hidden"');
});

describe("the page left for another one", () => {
  test("the diagram is again where it was, at the size it had", async () => {
    const { page, unmount } = open({ width: 1437, height: 900 }, drawn(2400));
    await key("+");
    await key("+");
    await scroll(40, 300);
    const seen = { scale: scale(), ...corner() };
    unmount();
    const back = render(page());
    const again = { scale: scale(), ...corner() };
    for (const part of ["scale", "x", "y"] as const)
      expect(Math.abs(again[part] - seen[part])).toBeLessThan(2);
    back.unmount();
    // Another layer's begins as it always did.
    render(page("b"));
    expect(corner().y).toBe(0);
  });

  test("once back, a change of the workflow leaves the diagram where one is by then", async () => {
    const { page, unmount } = open({ width: 1437, height: 900 }, drawn(2400));
    await scroll(0, 300);
    unmount();
    const { rerender } = render(page());
    await scroll(0, 700);
    const seen = { scale: scale(), ...corner() };
    await act(async () => rerender(page("a", drawn(2600))));
    expect({ scale: scale(), ...corner() }).toEqual(seen);
  });
});
