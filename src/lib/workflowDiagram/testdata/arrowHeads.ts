/**
 * The heads of the lines as a browser draws them: triangles, worked out from
 * each line's last piece and its marker, and which of them overlap.
 */
export type Triangle = [number, number][];

/** A line and its marker, as the SVG says them. */
export interface HeadOf {
  /** The line's way (`d`) and thickness. */
  way: string;
  thick: number;
  /** The marker's size, in the line's thicknesses or the picture's units. */
  size: number;
  units: "strokeWidth" | "userSpaceOnUse";
}

/** The marker's shape is "M0,0 L10,5 L0,10 z", its point at the line's end. */
export const triangleOf = ({ way, thick, size, units }: HeadOf): Triangle => {
  const at = [...way.matchAll(/(-?[\d.]+),(-?[\d.]+)(?= |$)/g)].map(
    ([, x, y]): [number, number] => [Number(x), Number(y)],
  );
  const [[fx, fy], [x, y]] = at.slice(-2);
  const long = Math.hypot(x - fx, y - fy);
  const [ux, uy] = [(x - fx) / long, (y - fy) / long];
  const wide = units === "strokeWidth" ? size * thick : size;
  const back = [x - ux * wide, y - uy * wide];
  return [
    [x, y],
    [back[0] - (uy * wide) / 2, back[1] + (ux * wide) / 2],
    [back[0] + (uy * wide) / 2, back[1] - (ux * wide) / 2],
  ];
};

/** Whether two triangles share more than an edge: no side of either has the
 * whole of the other beyond it. */
const overlap = (a: Triangle, b: Triangle): boolean =>
  ![a, b].some((one) =>
    one.some(([x, y], i) => {
      const [nx, ny] = one[(i + 1) % 3];
      const far = ([px, py]: [number, number]) =>
        (nx - x) * (py - y) - (ny - y) * (px - x);
      const own = far(one[(i + 2) % 3]);
      const other = one === a ? b : a;
      return other.every((p) => far(p) * Math.sign(own) <= 1e-6);
    }),
  );

export const overlapping = (heads: Triangle[]): [number, number][] => {
  const found: [number, number][] = [];
  for (let i = 0; i < heads.length; i++)
    for (let j = i + 1; j < heads.length; j++)
      if (
        Math.abs(heads[i][0][0] - heads[j][0][0]) < 60 &&
        Math.abs(heads[i][0][1] - heads[j][0][1]) < 60 &&
        overlap(heads[i], heads[j])
      )
        found.push([i, j]);
  return found;
};

/** Every head within `root`, the picture and whatever lies over it. */
export const headsIn = (root: Element): Triangle[] => {
  const markers = new Map(
    [...root.querySelectorAll("marker")].map((one) => [one.id, one]),
  );
  return [...root.querySelectorAll("path[marker-end]")].map((line) => {
    const marker = markers.get(
      line.getAttribute("marker-end")!.slice("url(#".length, -1),
    )!;
    return triangleOf({
      way: line.getAttribute("d")!,
      thick: Number(line.getAttribute("stroke-width")),
      size: Number(marker.getAttribute("markerWidth")),
      units:
        marker.getAttribute("markerUnits") === "userSpaceOnUse"
          ? "userSpaceOnUse"
          : "strokeWidth",
    });
  });
};
