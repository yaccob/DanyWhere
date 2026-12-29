// Where the field of a box lies (`placeField.ts`): high enough to work with,
// over its box only where no side has room for that and never over all of it,
// where it covers nothing of what leads on, calm as the diagram moves and as
// what it holds gets higher; and the room around a picture put anywhere in
// its frame.
// Run with: bun src/components/settings/workflow/placeField.test.ts
import assert from "node:assert/strict";
import {
  EDGE,
  GAP,
  LEAST,
  OVER_BOX,
  SHOWN,
  placeField,
  placePinned,
  roomFor,
  stayPut,
  type Part,
  type Placed,
  type Rect,
} from "./placeField";

let total = 0;
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    console.error(`${name}: ${(error as Error).message}`);
    process.exitCode = 1;
  }
};

const FRAME = { width: 700, height: 440 };
const FIELD = { width: 340, height: 220 };
const at = (x: number, y: number, width = 90, height = 60): Rect => ({
  x,
  y,
  width,
  height,
});
const part = (rect: Rect, onward = false): Part => ({ ...rect, onward });
/** The field and its box as they lie then. */
const lies = (placed: Placed, box: Rect, field = FIELD) => ({
  field: {
    x: placed.left,
    y: placed.top,
    width: field.width,
    height: Math.min(field.height, placed.maxHeight),
  },
  box: { ...box, x: box.x + placed.dx, y: box.y + placed.dy },
});
const meet = (a: Rect, b: Rect) =>
  a.x < b.x + b.width &&
  b.x < a.x + a.width &&
  a.y < b.y + b.height &&
  b.y < a.y + a.height;
const within = (a: Rect, frame = FRAME) =>
  a.x >= 0 &&
  a.y >= 0 &&
  a.x + a.width <= frame.width &&
  a.y + a.height <= frame.height;

check("alone in the frame it lies right below its box", () => {
  const placed = placeField({
    box: at(100, 40),
    field: FIELD,
    frame: FRAME,
    stays: "whole",
  });
  assert.deepEqual(placed.spot, { side: "below", gap: GAP, along: 0 });
  assert.equal(placed.top, 40 + 60 + GAP);
  assert.equal(placed.left, 100);
});

const FRAMES = [FRAME, { width: 446, height: 340 }];

/** Whether a side of the box has room for a field one can work with. */
const hasRoom = (box: Rect, field: typeof FIELD, frame: typeof FRAME) => {
  const least = Math.min(field.height, LEAST);
  const beside = field.width + GAP + EDGE;
  return (
    frame.height - box.y - box.height >= least + GAP + EDGE ||
    box.y >= least + GAP + EDGE ||
    frame.width - box.x - box.width >= beside ||
    box.x >= beside
  );
};

check(
  "one can work with it wherever its box lies, nothing moves for it, and it lies over the box only where no side has room",
  () => {
    let over = 0;
    for (const frame of FRAMES)
      for (const high of [FIELD, { width: 360, height: 467 }])
        for (const [width, height] of [
          [90, 60],
          // A prompt with a long name, as the window opens and made larger.
          [325, 49],
          [440, 97],
        ]) {
          // Over a small box in the middle it is lower, so as not to hide it.
          const least = Math.min(
            high.height,
            LEAST,
            width < 325 ? frame.height / 2 : LEAST,
          );
          for (let x = 0; x <= frame.width - width; x += 37)
            for (let y = 0; y <= frame.height - height; y += 23)
              for (const stays of ["whole", "least", "some"] as const) {
                const box = at(x, y, width, height);
                const placed = placeField({ box, field: high, frame, stays });
                const { field } = lies(placed, box, high);
                const where = `${stays} ${x} ${y} ${width} in ${frame.width}`;
                assert.deepEqual([placed.dx, placed.dy], [0, 0], where);
                assert.ok(within(field, frame), `out of the frame: ${where}`);
                assert.ok(
                  field.height >=
                    (hasRoom(box, high, frame)
                      ? Math.min(high.height, LEAST)
                      : least),
                  `${field.height} high: ${where}`,
                );
                if (hasRoom(box, high, frame))
                  assert.ok(!meet(field, box), `over the box: ${where}`);
                else over += 1;
              }
        }
    assert.ok(over > 0);
  },
);

/** How much of a box, as far as one sees it, sticks out from behind the
 * field, at the edge where most does; all of it where the two don't meet. */
const sticksOut = (field: Rect, box: Rect, frame: typeof FRAME) => {
  const [left, top] = [Math.max(box.x, 0), Math.max(box.y, 0)];
  const right = Math.min(box.x + box.width, frame.width);
  const bottom = Math.min(box.y + box.height, frame.height);
  if (left >= right || top >= bottom || !meet(field, box)) return Infinity;
  return Math.max(
    field.x - left,
    right - field.x - field.width,
    field.y - top,
    bottom - field.y - field.height,
  );
};

check(
  "an edge of the box it lies over stays in sight, wherever the box is and as somebody moves the diagram",
  () => {
    let over = 0;
    for (const frame of [
      { width: 446, height: 352 },
      { width: 446, height: 440 },
      { width: 660, height: 361 },
    ])
      for (const high of [199, 285, 467])
        for (const [width, height] of [
          // A circle, a box in a large diagram that is fitted, one made larger.
          [20, 20],
          [73, 13],
          [110, 60],
          [250, 130],
        ])
          for (let x = 0; x <= frame.width - width; x += 31)
            for (let y = 0; y <= frame.height - height; y += 19) {
              const field = { width: 360, height: high };
              const box = at(x, y, width, height);
              const parts = () => [part(box, true)];
              const first = placeField({
                box,
                field,
                frame,
                stays: "whole",
                parts,
              });
              const where = `${x} ${y} ${width} x ${height}, ${high} in ${frame.width}`;
              assert.ok(
                sticksOut(lies(first, box, field).field, box, frame) >=
                  SHOWN - 0.01,
                `the box is hidden: ${where}`,
              );
              if (first.spot.side !== "over") continue;
              over += 1;
              for (const [dx, dy] of [
                [0, 60],
                [0, -60],
                [90, 0],
                [-90, 0],
              ]) {
                const moved = { ...box, x: x + dx, y: y + dy };
                const then = placeField({
                  box: moved,
                  field,
                  frame,
                  stays: "some",
                  spot: first.spot,
                  parts: () => [part(moved, true)],
                });
                assert.ok(
                  sticksOut(lies(then, moved, field).field, moved, frame) >=
                    SHOWN - 0.01,
                  `hidden, moved by ${dx} ${dy}: ${where}`,
                );
              }
            }
    assert.ok(over > 0);
  },
);

check(
  "it doesn't go to and fro as what it holds gets a line higher and lower",
  () => {
    for (const frame of [
      { width: 446, height: 440 },
      { width: 660, height: 361 },
    ])
      for (const high of [150, 170, 190, 220, 300])
        for (let x = 0; x <= frame.width - 90; x += 31)
          for (let y = 0; y <= frame.height - 60; y += 11) {
            const box = at(x, y);
            const parts = () => [part(box, true)];
            const asked = { box, frame, parts };
            let { spot, left, top } = placeField({
              ...asked,
              field: { width: 360, height: high },
              stays: "whole",
            });
            let jumps = 0;
            for (const more of [22, 0, 22, 0]) {
              const next = placeField({
                ...asked,
                field: { width: 360, height: high + more },
                stays: "least",
                spot,
              });
              if (Math.abs(next.left - left) + Math.abs(next.top - top) > 40)
                jumps += 1;
              ({ spot, left, top } = next);
            }
            assert.ok(
              jumps <= 1,
              `${jumps} jumps: ${x} ${y}, ${high} in ${frame.width}`,
            );
          }
  },
);

check(
  "over its box it is higher, covers as little of it as it can, and goes beside it again",
  () => {
    const frame = { width: 671, height: 361 };
    const field = { width: 360, height: 467 };
    const box = at(313, 160, 340, 60);
    const parts = () => [part(box, true)];
    const placed = placeField({ box, field, frame, stays: "whole", parts });
    const there = lies(placed, box, field).field;
    assert.equal(there.height, OVER_BOX);
    assert.equal(placed.spot.side, "over");
    // At the frame's left edge most of the box stays in sight.
    assert.equal(there.x, EDGE);
    // It goes along as somebody moves the diagram …
    const up = { ...box, y: box.y - 40 };
    const asked = { box: up, field, frame, parts, spot: placed.spot };
    assert.equal(placeField({ ...asked, stays: "some" }).spot.side, "over");
    // … and once a side has room it lies there.
    const top = { ...box, y: 20 };
    for (const stays of ["whole", "least", "some"] as const)
      assert.equal(
        placeField({ ...asked, box: top, stays }).spot.side,
        "below",
        stays,
      );
  },
);

check("beside a small box it stays where it gets hardly higher over it", () => {
  const frame = { width: 446, height: 352 };
  const field = { width: 360, height: 326 };
  const box = at(130, 81, 110, 19);
  const placed = placeField({ box, field, frame, stays: "whole" });
  assert.equal(placed.spot.side, "below");
  assert.equal(placed.maxHeight, 352 - EDGE - (81 + 19 + GAP));
});

check("a box out of sight comes in only where it wasn't clicked", () => {
  for (const frame of FRAMES)
    for (let x = -200; x < 900; x += 111)
      for (let y = -200; y < 640; y += 83) {
        const box = at(x, y);
        const asked = { box, field: FIELD, frame, stays: "whole" as const };
        const brought = placeField({ ...asked, bring: true });
        const { field, box: there } = lies(brought, box);
        const where = `${x} ${y} in ${frame.width}`;
        assert.ok(within(there, frame), `box out of sight: ${where}`);
        assert.ok(within(field, frame), `field out of sight: ${where}`);
        if (hasRoom(there, FIELD, frame))
          assert.ok(!meet(field, there), `over the box: ${where}`);
        const still = placeField(asked);
        assert.deepEqual([still.dx, still.dy], [0, 0]);
        assert.ok(within(lies(still, box).field, frame), where);
      }
  // One that is in sight stays where it is.
  const { dx, dy } = placeField({
    box: at(300, 200),
    field: FIELD,
    frame: FRAME,
    stays: "whole",
    bring: true,
  });
  assert.deepEqual([dx, dy], [0, 0]);
});

check(
  "what was just added comes in sight beside the field, as much of it as has room",
  () => {
    const branch = (long: number, x: number, y: number) =>
      [long, long / 2, 90].map((width) => at(x, y, width));
    for (const long of [200, 330, 600, 1500])
      for (let x = -300; x < 1000; x += 130)
        for (let y = -200; y < 640; y += 90) {
          const rooms = branch(long, x, y);
          const box = rooms[2];
          const placed = placeField({
            box,
            field: FIELD,
            frame: FRAME,
            stays: "whole",
            belongs: rooms.slice(0, 2).reverse(),
          });
          const { field } = lies(placed, box);
          const where = `${long} long at ${x} ${y}`;
          assert.ok(within(field), where);
          // 600 has room above or below the field, 1500 only its half's half.
          const shown = rooms.filter((room) => {
            const there = { ...room, x: x + placed.dx, y: y + placed.dy };
            return within(there) && !meet(field, there);
          });
          assert.equal(shown.length, long === 1500 ? 1 : 3, where);
        }
    // In sight beside the field already, nothing moves.
    const { dx, dy } = placeField({
      box: at(20, 20),
      field: FIELD,
      frame: FRAME,
      stays: "whole",
      belongs: branch(300, 20, 20).slice(0, 2).reverse(),
    });
    assert.deepEqual([dx, dy], [0, 0]);
  },
);

check("what leads out of a box one clicked is in sight and not covered", () => {
  const frame = { width: 890, height: 660 };
  const field = { width: 384, height: 520 };
  // A state at the right edge, its three boxes out of the frame.
  const box = at(780, 400);
  const out = [
    at(930, 410, 160, 40),
    at(930, 330, 160, 60),
    at(930, 500, 160, 40),
  ];
  const placed = placeField({
    box,
    field,
    frame,
    stays: "whole",
    belongs: out,
  });
  const { field: there } = lies(placed, box, field);
  assert.ok(within(there, frame));
  assert.equal(there.height, 520);
  for (const one of [box, ...out]) {
    const now = { ...one, x: one.x + placed.dx, y: one.y + placed.dy };
    assert.ok(within(now, frame), JSON.stringify(now));
    assert.ok(!meet(there, now), JSON.stringify([there, now]));
  }
  // All of it in sight with room for the field: nothing moves.
  const still = placeField({
    box: at(20, 100),
    field,
    frame,
    stays: "whole",
    belongs: [at(170, 110, 160, 40), at(170, 30, 160, 60)],
  });
  assert.deepEqual([still.dx, still.dy], [0, 0]);
});

check("without room for all the box goes first, then the nearest", () => {
  const field = { width: 384, height: 520 };
  // A field one can work with beside as many of them, by the frame's size.
  for (const [width, height, seen] of [
    [890, 660, 3],
    [660, 440, 2],
    [446, 340, 1],
  ]) {
    const frame = { width, height };
    const box = at(400, 200, 60, 60);
    const out = [
      at(520, 210, 150, 40),
      at(520, 300, 150, 40),
      at(520, 420, 150, 40),
    ];
    const placed = placeField({
      box,
      field,
      frame,
      stays: "whole",
      belongs: out,
    });
    const { field: there } = lies(placed, box, field);
    assert.ok(within(there, frame));
    assert.ok(
      there.height >= Math.min(LEAST, frame.height - 60 - GAP - 2 * EDGE),
    );
    const shown = [box, ...out].map((one) => {
      const now = { ...one, x: one.x + placed.dx, y: one.y + placed.dy };
      return within(now, frame) && !meet(there, now);
    });
    assert.deepEqual(shown, [true, seen > 0, seen > 1, seen > 2], `${width}`);
  }
});

check("a field made lower for what belongs to its box stays so low", () => {
  const frame = { width: 660, height: 440 };
  const field = { width: 384, height: 520 };
  const box = at(400, 20, 60, 60);
  const out = [at(520, 30, 130, 40)];
  const placed = placeField({
    box,
    field,
    frame,
    stays: "whole",
    belongs: out,
  });
  const now = { ...box, x: box.x + placed.dx, y: box.y + placed.dy };
  const again = placeField({
    box: now,
    field,
    frame,
    stays: "least",
    spot: placed.spot,
  });
  assert.deepEqual(
    [again.left, again.top, again.maxHeight],
    [placed.left, placed.top, placed.maxHeight],
  );
});

check("free room goes before a place over what leads on", () => {
  const box = at(200, 60);
  // What comes next lies right of the box and below it.
  const next = [
    part(at(300, 60), true),
    part(at(420, 60), true),
    part(at(300, 140), true),
  ];
  const placed = placeField({
    box,
    field: FIELD,
    frame: FRAME,
    stays: "whole",
    parts: () => [part(box, true), ...next],
  });
  assert.equal(placed.covers, false);
  const { field } = lies(placed, box);
  for (const p of next) assert.ok(!meet(field, p), "covers what leads on");
  assert.ok(!meet(field, box));
});

check("what has to be covered is what doesn't lead on", () => {
  const frame = { width: 700, height: 300 };
  const small = { width: 240, height: 220 };
  const box = at(10, 120);
  // The way on fills the right half, other boxes the left one.
  const onward = part(at(380, 6, 310, 280), true);
  const others = [part(at(130, 6, 200, 60)), part(at(130, 200, 200, 60))];
  const placed = placeField({
    box,
    field: small,
    frame,
    stays: "whole",
    parts: () => [part(box, true), onward, ...others],
  });
  assert.equal(placed.covers, false);
  assert.ok(!meet(lies(placed, box, small).field, onward));
});

check("below a drawing at the top of its frame there is room", () => {
  const drawing = [0, 1, 2, 3, 4, 5].flatMap((i) => [
    part(at(i * 115, 10, 90, 50)),
    part(at(i * 115, 80, 90, 50)),
    part(at(i * 115, 150, 90, 50)),
  ]);
  for (const box of drawing) {
    const { field } = lies(
      placeField({
        box,
        field: FIELD,
        frame: FRAME,
        stays: "whole",
        parts: () => drawing,
      }),
      box,
    );
    assert.deepEqual(
      drawing.filter((p) => meet(field, p)),
      [],
    );
  }
});

check("it keeps its place beside the box as the diagram moves", () => {
  const first = placeField({
    box: at(200, 60),
    field: FIELD,
    frame: FRAME,
    stays: "whole",
  });
  for (const [dx, dy] of [
    [30, 0],
    [-60, 20],
    [80, 40],
  ]) {
    const moved = placeField({
      box: at(200 + dx, 60 + dy),
      field: FIELD,
      frame: FRAME,
      stays: "some",
      spot: first.spot,
      // Now it covers something: it stays all the same.
      parts: () => [part(at(200, 100, 300, 300), true)],
    });
    assert.deepEqual(moved.spot, first.spot);
    assert.equal(moved.left - first.left, dx);
    assert.equal(moved.top - first.top, dy);
  }
});

check("where it no longer fits there it takes another side", () => {
  const moved = placeField({
    box: at(200, 360),
    field: FIELD,
    frame: FRAME,
    stays: "some",
    spot: { side: "below", gap: GAP, along: 0 },
  });
  assert.notEqual(moved.spot.side, "below");
  assert.ok(!meet(lies(moved, at(200, 360)).field, at(200, 360)));
});

check("a field higher than its place scrolls in itself", () => {
  const high = { width: 340, height: 900 };
  for (const box of [at(20, 20), at(20, 200), at(300, 360)]) {
    const placed = placeField({
      box,
      field: high,
      frame: FRAME,
      stays: "whole",
    });
    assert.ok(placed.maxHeight < 900);
    const { field } = lies(placed, box, high);
    assert.ok(within(field));
    assert.ok(!meet(field, box));
    assert.ok(field.height >= LEAST);
  }
});

check("a box larger than the frame leaves the field in sight", () => {
  const box = at(-100, -50, 900, 600);
  for (const bring of [false, true]) {
    const placed = placeField({
      box,
      field: FIELD,
      frame: FRAME,
      stays: "whole",
      bring,
    });
    assert.ok(within(lies(placed, box).field));
  }
});

check(
  "put somewhere by hand it stays there beside its box, in the frame",
  () => {
    const from = { x: 40, y: -30 };
    const a = placePinned(at(100, 100), from, FIELD, FRAME);
    assert.deepEqual([a.left, a.top], [140, 70]);
    const b = placePinned(at(600, 400), from, FIELD, FRAME);
    assert.equal(b.left, FRAME.width - EDGE - FIELD.width);
    assert.equal(b.top, FRAME.height - EDGE - FIELD.height);
  },
);

check("a picture lies anywhere in its frame", () => {
  const frame = { width: 700, height: 440 };
  const picture = { width: 1000, height: 200 };
  for (const [x, y] of [
    [0, 0],
    [-300, 0],
    [-900, -150],
    [120, 200],
  ]) {
    const room = roomFor({ x, y }, picture, frame);
    // Where the browser puts it, by the room and the scrolling.
    assert.equal(room.left - room.scrollLeft, x);
    assert.equal(room.top - room.scrollTop, y);
    const long = room.left + picture.width + room.right;
    const high = room.top + picture.height + room.bottom;
    assert.ok(room.scrollLeft <= Math.max(0, long - frame.width));
    assert.ok(room.scrollTop <= Math.max(0, high - frame.height));
  }
  // One that lies there by itself gets no room.
  const plain = roomFor({ x: -300, y: 0 }, picture, frame);
  assert.deepEqual(
    [plain.left, plain.top, plain.right, plain.bottom],
    [0, 0, 0, 0],
  );
});

check("one that stayed above its box keeps its corner", () => {
  const frame = { width: 1600, height: 900 };
  const box = { x: 400, y: 700, width: 120, height: 30 };
  const field = { width: 360, height: 400 };
  const lies = { x: 500, y: 200, height: 460 };
  const stood = stayPut({ box, field, frame, lies, clears: true })!;
  assert.deepEqual([stood.left, stood.top, stood.dy], [500, 200, 0]);
  const topWith = (height: number, y = box.y) =>
    placeField({
      box: { ...box, y },
      field: { ...field, height },
      frame,
      stays: "least",
      spot: stood.spot,
    }).top;
  // Lower, and higher down to its box; higher still it goes up.
  assert.deepEqual(
    [330, 400, 490, 540].map((high) => topWith(high)),
    [200, 200, 200, 150],
  );
  // It goes along with its box.
  assert.equal(topWith(400, 650), 150);
});

console.log(`placing the field: ${total} checks`);
