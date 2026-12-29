import type { Drawn } from "@/lib/workflowDiagram/draw";
import { allLines, type Ways } from "./belongingLines";

/** The ids of the paler heads, for a line that happens, one that never does
 * and the one up to a missing end (`AsideHeads`). */
export type HeadIds = Record<keyof Drawn["heads"], string>;

/** Which of them a line's own head is, by the drawer's name for it. */
const KINDS: Record<string, keyof HeadIds> = {
  "url(#a)": "line",
  "url(#g)": "dead",
  "url(#m)": "missing",
};

/** Marks a part of the picture that recedes; `App.css` draws it paler. */
const ASIDE = "data-aside";

/** A line's head as the drawer wrote it. */
const heads = new WeakMap<Element, string>();

const mark = (el: Element, aside: boolean, ids: HeadIds) => {
  if (el.hasAttribute(ASIDE) === aside) return;
  el.toggleAttribute(ASIDE, aside);
  const own = heads.get(el) ?? el.getAttribute("marker-end");
  if (own === null) return;
  heads.set(el, own);
  // A head takes nothing over from its line, so one that recedes has another.
  el.setAttribute("marker-end", aside ? `url(#${ids[KINDS[own]]})` : own);
};

/**
 * DanyWhere: whatever isn't on `ways` recedes in the drawn picture `svg`: the
 * lines with their heads, the boxes, the circles and the balls that stand for
 * rest. What is on them isn't touched, and with no ways at all nothing is, so
 * it looks exactly as the drawer drew it (user, 2026-12-27).
 */
export const setRestAside = (
  svg: Element,
  drawn: Drawn,
  ways: Ways,
  ids: HeadIds,
): void => {
  const any = ways.lines.length > 0;
  const lines = new Set(ways.lines);
  const boxes = new Set(ways.boxes.map(({ k }) => k));
  // The place of a missing end stays with the line that leads to it.
  for (const { k } of drawn.missing)
    if (ways.lines.some((line) => line.k === k)) boxes.add(k);
  const circles = new Set(ways.circles.map(({ id }) => id));
  const balls = new Set<number>();
  for (const line of allLines(drawn))
    if (line.ball && lines.has(line)) balls.add(line.k);
  // The drawer writes the lines in the order it names them.
  let i = 0;
  for (const el of svg.children) {
    const box = el.getAttribute("data-box") ?? el.getAttribute("data-place");
    const circle = el.getAttribute("data-state");
    if (box !== null) {
      const k = Number(box);
      mark(el, any && !boxes.has(k), ids);
      const ball = el.querySelector(":scope > line + circle");
      if (!ball) continue;
      const aside = any && !balls.has(k);
      mark(ball, aside, ids);
      mark(ball.previousElementSibling!, aside, ids);
    } else if (circle !== null) {
      mark(el, any && !circles.has(Number(circle)), ids);
    } else if (el.hasAttribute("marker-end")) {
      const line = drawn.lines[i++];
      mark(el, any && !lines.has(line), ids);
    }
  }
};
