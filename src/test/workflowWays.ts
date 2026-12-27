/**
 * What of the workflow's picture stays as it is while the rest recedes, read
 * from the picture itself: whatever isn't marked as set aside
 * (`components/settings/workflow/restAside.ts`).
 */
const drawing = () =>
  document.querySelector("[data-testid=workflow-svg] > svg");

const marked = (el: Element) => el.hasAttribute("data-aside");

/** The box's short line back to rest and its ball, where it has them. */
const ballOf = (box: Element): Element[] => {
  const ball = box.querySelector(":scope > line + circle");
  return ball ? [ball.previousElementSibling!, ball] : [];
};

export interface Standing {
  /** "into 3" or "out of 3", by the box. */
  lines: string[];
  /** "box 3" or "circle 1". */
  parts: string[];
}

/** What doesn't recede; null while nothing does. */
export const standing = (): Standing | null => {
  const svg = drawing();
  if (!svg?.querySelector("[data-aside]")) return null;
  // The lines come in the order of the boxes: each one's way in and, where
  // it doesn't lead back to rest, its way out.
  const paths = [...svg.querySelectorAll(":scope > path")];
  const lines: string[] = [];
  const parts: string[] = [];
  const boxes = [...svg.querySelectorAll(":scope > [data-box]")];
  for (const box of boxes.sort(
    (a, b) =>
      Number(a.getAttribute("data-box")) - Number(b.getAttribute("data-box")),
  )) {
    const k = box.getAttribute("data-box");
    if (!marked(box)) parts.push(`box ${k}`);
    if (!marked(paths.shift()!)) lines.push(`into ${k}`);
    const ball = ballOf(box);
    const out = ball.length ? ball : [paths.shift()!];
    if (!out.some(marked)) lines.push(`out of ${k}`);
  }
  for (const circle of svg.querySelectorAll(":scope > [data-state]"))
    if (!marked(circle))
      parts.push(`circle ${circle.getAttribute("data-state")}`);
  return { lines: lines.sort(), parts: parts.sort() };
};

/** The picture as the drawer wrote it, without what sets the rest aside. */
export const drawnAlone = (): string => {
  const svg = drawing()?.cloneNode(true) as Element | undefined;
  if (!svg) return "";
  for (const el of svg.querySelectorAll("[data-aside]")) {
    el.removeAttribute("data-aside");
    if (!el.hasAttribute("marker-end")) continue;
    const dead = el.hasAttribute("stroke-dasharray");
    el.setAttribute("marker-end", `url(#${dead ? "g" : "a"})`);
  }
  return svg.outerHTML;
};
