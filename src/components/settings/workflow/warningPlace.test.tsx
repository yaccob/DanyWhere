// DanyWhere: the triangle of a circle in every corner and at every edge of
// the picture.
import { expect, test } from "bun:test";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { warningPlace } from "./withoutEnd";

test("in every corner and at every edge the triangle stays in the picture and off the number", () => {
  const [size, width, height] = [36, 300, 200];
  for (const x of [2, 130, width - size - 2])
    for (const y of [2, 80, height - size - 2]) {
      const circle = {
        id: 1,
        number: 12,
        circles: [1],
        held: [],
        name: null,
        at: { x, y, width: size, height: size },
      };
      const drawn = {
        width,
        height,
        states: [circle],
        boxes: [],
        lines: [],
      } as unknown as Drawn;
      const at = warningPlace(drawn, drawn.states[0]);
      expect(at.x).toBeGreaterThanOrEqual(0);
      expect(at.y).toBeGreaterThanOrEqual(0);
      expect(at.x + at.width).toBeLessThanOrEqual(width);
      expect(at.y + at.height).toBeLessThanOrEqual(height);
      const [middleX, middleY] = [x + size / 2, y + size / 2];
      const onNumber =
        at.x < middleX + 9 &&
        at.x + at.width > middleX - 9 &&
        at.y < middleY + 7 &&
        at.y + at.height > middleY - 7;
      expect(onNumber).toBe(false);
    }
});
