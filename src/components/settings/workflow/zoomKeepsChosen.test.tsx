// DanyWhere: what is chosen in the diagram stays in sight as the diagram gets
// larger and smaller: in the middle by the buttons and the keys, and beside
// its open field; by the wheel and the trackpad what is under the pointer
// stays there, as long as the chosen one doesn't slip out for it.
import { describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { withSizes } from "@/test/layout";
import type { Chosen } from "./followPicture";
import { EDGE, GAP, LEAST, SHOWN } from "./placeField";
import { WorkflowPicture } from "./WorkflowPicture";

const WIDTH = 5000;
const HEIGHT = 2600;
const FIELD = 384;
const BOX = { width: 160, height: 60 };
const CIRCLE = { width: 44, height: 44 };

interface Size {
  width: number;
  height: number;
}
interface Rect extends Size {
  x: number;
  y: number;
}
/** At 850 the whole diagram is shown at 17 %. */
const FRAME = { width: 850, height: 440 };
const FRAMES: Size[] = [
  FRAME,
  { width: 600, height: 440 },
  // At 255 % the field just has room below the box.
  { width: 560, height: 417 },
  { width: 420, height: 260 },
  { width: 2400, height: 1300 },
];

/** Corners, edges and the middle of the diagram, for a part of that size. */
const PLACES = (part: Size): [string, Rect][] =>
  (
    [
      ["the corner above left", 0, 0],
      ["the corner above right", 1, 0],
      ["the corner below left", 0, 1],
      ["the corner below right", 1, 1],
      ["the left edge", 0, 0.5],
      ["the right edge", 1, 0.5],
      ["the upper edge", 0.5, 0],
      ["the lower edge", 0.5, 1],
      ["the middle", 0.5, 0.5],
      ["a place right of the middle", 0.7, 0.4],
      ["a place left of the middle", 0.2, 0.6],
    ] as const
  ).map(([where, x, y]) => [
    where,
    { x: x * (WIDTH - part.width), y: y * (HEIGHT - part.height), ...part },
  ]);

/** The diagram with one box and one circle, both at `at`. */
const drawnWith = (at: Rect): Drawn => ({
  svg: "<svg/>",
  width: WIDTH,
  height: HEIGHT,
  circles: [],
  boxes: [
    {
      k: 0,
      from: 0,
      to: null,
      event: "",
      text: "",
      steps: [],
      caps: [],
      muted: false,
      exits: [],
      key: "",
      at,
    } as unknown as DrawnBox,
  ],
  states: [
    {
      id: 0,
      number: 0,
      circles: [0],
      called: [0],
      held: [],
      phase: "idle",
      at,
    },
  ] as Drawn["states"],
  lines: [],
  missing: [],
  problems: [],
  heads: { line: "", dead: "" },
});

const frame = () => screen.getByTestId("workflow-picture");
const inner = () => frame().firstElementChild as HTMLElement;
const scale = () => parseFloat(inner().style.width) / WIDTH;
const corner = () => ({
  x: parseFloat(inner().style.paddingLeft || "0") - frame().scrollLeft,
  y: parseFloat(inner().style.paddingTop || "0") - frame().scrollTop,
});
/** Where a part of the diagram lies in the frame. */
const lies = (at: Rect): Rect => ({
  x: corner().x + at.x * scale(),
  y: corner().y + at.y * scale(),
  width: at.width * scale(),
  height: at.height * scale(),
});
/** Where the open field lies in the frame. */
const fieldLies = (height: number): Rect => {
  const { style } = screen.getByTestId("field").parentElement!;
  return {
    x: parseFloat(style.left) - 1,
    y: parseFloat(style.top) - 1,
    width: FIELD,
    height: Math.min(height, parseFloat(style.maxHeight)),
  };
};

/** Shows the diagram with one part, chosen or not; `field`: how high its
 * open field is, null for none. */
const show = (
  at: Rect,
  size: Size,
  {
    chosen = { kind: "box", k: 0 } as Chosen | null,
    stand = null as Chosen | null,
    field = null as number | null,
  } = {},
) => {
  const seen = { ...size };
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: () => seen.width,
      offsetWidth: () => seen.width,
      width: () => seen.width,
      clientHeight: size.height,
      offsetHeight: size.height,
      height: size.height,
    },
    "div.z-20.flex.flex-col": {
      offsetWidth: FIELD,
      offsetHeight: field ?? 0,
    },
  });
  render(
    <WorkflowPicture
      drawn={drawnWith(at)}
      of="a"
      label="A"
      takes="all"
      chosen={chosen}
      stand={stand}
      field={
        field !== null ? (
          <div data-testid="field" data-field-title="" />
        ) : undefined
      }
    />,
  );
  frame().getBoundingClientRect = () =>
    new DOMRect(0, 0, seen.width, size.height);
  return {
    resize: (width: number) =>
      act(async () => {
        seen.width = width;
        window.dispatchEvent(new Event("resize"));
      }),
  };
};

const press = (name: string) =>
  act(async () => void fireEvent.click(screen.getByRole("button", { name })));
const key = (pressed: string) =>
  act(async () => void fireEvent.keyDown(frame(), { key: pressed }));
const wheel = (x: number, y: number, deltaY: number) =>
  act(async () => {
    const event = new Event("wheel", { bubbles: true, cancelable: true });
    Object.assign(event, { clientX: x, clientY: y, deltaY, ctrlKey: true });
    frame().dispatchEvent(event);
  });
const gesture = (type: string, x: number, y: number, by: number) =>
  act(async () => {
    const event = new Event(type, { bubbles: true, cancelable: true });
    Object.assign(event, { clientX: x, clientY: y, scale: by });
    frame().dispatchEvent(event);
  });
/** Scrolls the frame so that `at` begins at `x`, `y` of it. */
const bringTo = (at: Rect, x: number, y: number) =>
  act(async () => {
    frame().scrollLeft += Math.round(lies(at).x - x);
    frame().scrollTop += Math.round(lies(at).y - y);
    fireEvent.scroll(frame());
  });

/** From the whole width up to 400 % and back again. */
const WAY = [...Array(15).fill("+"), ...Array(15).fill("-")] as string[];
const BUTTONS = { "+": "Larger", "-": "Smaller" } as Record<string, string>;

/** How far a stretch at `at` is out of a frame `room` long; of one longer
 * than it, how much of the frame is left free of it. */
const out = (at: number, long: number, room: number) =>
  long <= room - 2 * EDGE
    ? Math.max(0, -at, at + long - room)
    : Math.max(0, at - EDGE, room - EDGE - at - long);
const inSight = (part: Rect, size: Size) =>
  out(part.x, part.width, size.width) <= 1 &&
  out(part.y, part.height, size.height) <= 1;

/** Whether a stretch lies in the middle of the frame or as near to it as the
 * diagram's own edge lets it; one longer than the frame begins in it. */
const centred = (
  at: number,
  long: number,
  room: number,
  from: number,
  picture: number,
) => {
  if (long > room - 2 * EDGE) return Math.abs(at - EDGE) <= EDGE + 1;
  const off = at + long / 2 - room / 2;
  if (Math.abs(off) <= 1) return true;
  return off < 0 ? from >= -1 : from + picture <= Math.max(room, picture) + 1;
};
const inMiddle = (part: Rect, size: Size) =>
  centred(part.x, part.width, size.width, corner().x, WIDTH * scale()) &&
  centred(part.y, part.height, size.height, corner().y, HEIGHT * scale());

const overlap = (a: Rect, b: Rect) =>
  Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x) > 0.6 &&
  Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y) > 0.6;
/** Whether the frame has room for the part and its field beside each other,
 * as much of the field as one can work with. */
const roomForBoth = (part: Size, field: number, size: Size) =>
  part.width + GAP + FIELD + 2 * EDGE <= size.width ||
  part.height + GAP + Math.min(field, LEAST) + 1 + 2 * EDGE <= size.height;
/** Whether the part is hidden by its field but for less than `SHOWN`. */
const hidden = (part: Rect, by: Rect, size: Size) => {
  const left = Math.max(0, part.x);
  const top = Math.max(0, part.y);
  const right = Math.min(size.width, part.x + part.width);
  const bottom = Math.min(size.height, part.y + part.height);
  return (
    overlap(part, by) &&
    Math.max(
      by.x - left,
      right - by.x - by.width,
      by.y - top,
      bottom - by.y - by.height,
    ) <
      Math.min(SHOWN, part.width, part.height) - 1
  );
};

const SIZES = FRAMES.map((size) => [
  `${size.width} × ${size.height}`,
  size,
]) as [string, Size][];

describe("made larger to 400 % and smaller again, the chosen one is in the middle", () => {
  for (const [name, size] of SIZES)
    for (const by of ["its buttons", "the keys"])
      for (const [what, part, chosen] of [
        ["box", BOX, { kind: "box", k: 0 }],
        ["circle", CIRCLE, { kind: "circle", id: 0 }],
      ] as [string, Size, Chosen][])
        test(`a ${what} in a frame of ${name}, by ${by}`, async () => {
          const wrong: string[] = [];
          for (const [where, at] of PLACES(part)) {
            show(at, size, { chosen });
            for (const step of WAY) {
              await (by === "the keys" ? key(step) : press(BUTTONS[step]));
              if (!inSight(lies(at), size) || !inMiddle(lies(at), size))
                wrong.push(`${where} at ${Math.round(scale() * 100)} %`);
            }
            cleanup();
          }
          expect(wrong).toEqual([]);
        });
});

describe("the chosen one stays to be seen beside its open field", () => {
  const sides = new Set<string>();
  for (const [name, size] of SIZES)
    for (const high of [120, 400])
      test(`in a frame of ${name}, a field ${high} high`, async () => {
        const wrong: string[] = [];
        for (const [where, at] of PLACES(BOX)) {
          show(at, size, { field: high });
          const from = lies(at);
          const { x, y, height } = fieldLies(high);
          if (x >= from.x + from.width) sides.add("right");
          else if (x + FIELD <= from.x) sides.add("left");
          else if (y >= from.y + from.height) sides.add("below");
          else if (y + height <= from.y) sides.add("above");
          for (const step of WAY) {
            await press(BUTTONS[step]);
            const part = lies(at);
            const field = fieldLies(high);
            const told = `${where} at ${Math.round(scale() * 100)} %`;
            if (!inSight(part, size)) wrong.push(`${told}: out of sight`);
            else if (hidden(part, field, size)) wrong.push(`${told}: hidden`);
            else if (roomForBoth(part, high, size) && overlap(part, field))
              wrong.push(`${told}: under the field`);
            else if (size.width === 2400 && !inMiddle(part, size))
              wrong.push(`${told}: not in the middle`);
          }
          cleanup();
        }
        expect(wrong).toEqual([]);
      });

  test("whichever side the field was on", () => {
    expect([...sides].sort()).toEqual(["above", "below", "left", "right"]);
  });

  test("also one that was put somewhere by hand", async () => {
    const size = { width: 600, height: 440 };
    const wrong: string[] = [];
    for (const [where, at] of PLACES(CIRCLE))
      for (const [x, y] of [
        [500, 0],
        [-500, 0],
        [0, 400],
        [0, -400],
      ]) {
        show(at, size, { chosen: { kind: "circle", id: 0 }, field: 300 });
        const title = screen.getByTestId("field");
        const { x: left, y: top } = fieldLies(300);
        await act(async () => {
          fireEvent.pointerDown(title, {
            button: 0,
            clientX: left + 5,
            clientY: top + 5,
          });
          fireEvent.pointerMove(title, {
            clientX: left + 5 + x,
            clientY: top + 5 + y,
          });
          fireEvent.pointerUp(title);
        });
        for (const step of WAY) {
          await press(BUTTONS[step]);
          const part = lies(at);
          if (!inSight(part, size) || hidden(part, fieldLies(300), size))
            wrong.push(
              `${where}, moved ${x} ${y}, ${Math.round(scale() * 100)} %`,
            );
        }
        cleanup();
      }
    expect(wrong).toEqual([]);
  });
});

describe("fitted again, the chosen one is in sight", () => {
  for (const [name, again] of [
    ["the button", () => press("Fit Width")],
    ["0", () => key("0")],
  ] as const)
    for (const field of [null, 400])
      test(`by ${name}, ${field ? "its field open" : "no field open"}`, async () => {
        // Fitted the diagram is 1248 high.
        const size = { width: 2400, height: 440 };
        const wrong: string[] = [];
        for (const [where, at] of PLACES(BOX)) {
          const { resize } = show(at, size, { field });
          for (let i = 0; i < 4; i++) await press("Larger");
          await again();
          const width = scale() * WIDTH;
          if (Math.abs(width - 2400) > 1) wrong.push(`${where}: ${width} wide`);
          if (!inSight(lies(at), size)) wrong.push(where);
          if (field && overlap(lies(at), fieldLies(field)))
            wrong.push(`${where}: under the field`);
          // It follows the window's width as before, and so does what is
          // chosen.
          await resize(2000);
          if (Math.abs(scale() * WIDTH - 2000) > 1)
            wrong.push(`${where}: doesn't follow`);
          if (!inSight(lies(at), { ...size, width: 2000 }))
            wrong.push(`${where}, another width`);
          cleanup();
        }
        expect(wrong).toEqual([]);
      });
});

describe("the wheel and the trackpad", () => {
  const at = { x: 2400, y: 1200, ...BOX };
  /** The point of the diagram at that place of the frame. */
  const under = (x: number, y: number) => ({
    x: (x - corner().x) / scale(),
    y: (y - corner().y) / scale(),
  });
  const off = (a: { x: number; y: number }, b: { x: number; y: number }) =>
    Math.max(Math.abs(a.x - b.x), Math.abs(a.y - b.y)) * scale();

  test("keep what is under the pointer there while the chosen one is in sight", async () => {
    show(at, FRAME);
    const box = lies(at);
    const pointer = [box.x + box.width / 2, box.y + box.height / 2] as const;
    const point = under(...pointer);
    for (let i = 0; i < 12; i++) {
      await wheel(...pointer, -40);
      expect(off(under(...pointer), point)).toBeLessThan(i + 2);
      expect(inSight(lies(at), FRAME)).toBe(true);
    }
  });

  for (const [x, y] of [
    [10, 10],
    [840, 430],
    [840, 10],
    [10, 430],
  ])
    test(`hold the chosen one where it would slip out, the pointer at ${x}, ${y}`, async () => {
      show(at, FRAME);
      for (const deltaY of [...Array(16).fill(-40), ...Array(16).fill(40)]) {
        await wheel(x, y, deltaY);
        expect(inSight(lies(at), FRAME)).toBe(true);
      }
      await gesture("gesturestart", x, y, 1);
      for (const by of [1.5, 3, 6, 12, 20, 6, 2, 1, 0.6]) {
        await gesture("gesturechange", x, y, by);
        expect(inSight(lies(at), FRAME)).toBe(true);
      }
      await gesture("gestureend", x, y, 0.6);
      expect(inSight(lies(at), FRAME)).toBe(true);
    });

  test("let one alone that was out of sight before", async () => {
    show(at, FRAME);
    for (let i = 0; i < 4; i++) await press("Larger");
    await bringTo(at, -200, 100);
    const point = under(300, 200);
    for (let i = 0; i < 6; i++) await wheel(300, 200, -40);
    expect(off(under(300, 200), point)).toBeLessThan(7);
    expect(inSight(lies(at), FRAME)).toBe(false);
  });

  test("lose no more of one that sticks out already, and don't pull it in", async () => {
    show(at, FRAME);
    for (let i = 0; i < 8; i++) await press("Larger");
    const { width } = lies(at);
    await bringTo(at, 40 - width, 100);
    const seen = () => lies(at).x + lies(at).width;
    const before = seen();
    for (let i = 0; i < 5; i++) {
      await wheel(800, 200, -20);
      expect(Math.abs(seen() - before)).toBeLessThan(2);
    }
  });

  test("on a part of a box larger than the frame stay on it", async () => {
    const large = { x: 2000, y: 900, width: 400, height: 500 };
    show(large, FRAME);
    for (let i = 0; i < 9; i++) await press("Larger");
    await bringTo(large, -100, -300);
    const point = under(200, 300);
    for (let i = 0; i < 4; i++) await wheel(200, 300, -20);
    expect(off(under(200, 300), point)).toBeLessThan(5);
  });
});

describe("with nothing chosen nothing changes", () => {
  const at = { x: 2400, y: 1200, ...BOX };

  test("the buttons keep the middle, and the diagram fitted again begins at its top", async () => {
    show(at, FRAME, { chosen: null });
    for (let i = 0; i < 5; i++) await press("Larger");
    await bringTo(at, 700, 400);
    const middle = () => ({
      x: (425 - corner().x) / scale(),
      y: (220 - corner().y) / scale(),
    });
    const before = middle();
    for (let i = 0; i < 4; i++) await press("Larger");
    expect(Math.abs(middle().x - before.x) * scale()).toBeLessThan(5);
    expect(Math.abs(middle().y - before.y) * scale()).toBeLessThan(5);
    await press("Fit Width");
    expect(corner()).toEqual({ x: 0, y: 0 });
  });

  test("the part the keyboard stands on stays in its place", async () => {
    show(at, FRAME, { chosen: null, stand: { kind: "box", k: 0 } });
    await key("+");
    await key("+");
    await bringTo(at, 600, 80);
    const middle = () => {
      const { x, y, width, height } = lies(at);
      return { x: x + width / 2, y: y + height / 2 };
    };
    const before = middle();
    for (let i = 0; i < 5; i++) {
      await key("+");
      expect(Math.abs(middle().x - before.x)).toBeLessThan(i + 2);
      expect(Math.abs(middle().y - before.y)).toBeLessThan(i + 2);
      expect(inSight(lies(at), FRAME)).toBe(true);
    }
  });
});
