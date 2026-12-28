// Which circle of a workflow's picture lies below another one, read from where
// they lie and not from their numbers, which a changed workflow gives anew.

/** A circle of the picture: its number, and its middle. */
export interface CircleInPlace {
  number: number;
  x: number;
  y: number;
}

/** Circles further apart than this across stand in two columns. */
const COLUMN = 60;

/** The number of the circle below the one called `number`; at the foot of its
 * column that of the top one in the next column to the right. */
export const circleBelow = (all: CircleInPlace[], number: number): number => {
  const from = all.find((one) => one.number === number)!;
  const under = all.filter(
    ({ x, y }) => Math.abs(x - from.x) <= COLUMN && y > from.y,
  );
  const right = all.filter(({ x }) => x > from.x + COLUMN);
  const next = Math.min(...right.map(({ x }) => x));
  const column = right.filter(({ x }) => x <= next + COLUMN);
  const [top] = (under.length ? under : column).sort((a, b) => a.y - b.y);
  return top.number;
};
