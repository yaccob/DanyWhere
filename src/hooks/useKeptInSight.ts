import { useCallback, useEffect, useLayoutEffect, useRef } from "react";
import type { RefObject } from "react";

/** The pixels at an edge of the box that a sign may cover (`MoreRows` in
 * `components/ui/MoreRows.tsx`: 2.25 rem of 15 px, with some to spare). */
export const EDGE = 36;

type Box = Pick<Element, "scrollTop" | "scrollHeight" | "clientHeight">;
type Row = Pick<HTMLElement, "offsetTop" | "offsetHeight">;

/** Where `box` stands, without WebKit's bounce past its ends. */
const standsAt = (box: Box): number =>
  Math.max(0, Math.min(box.scrollHeight - box.clientHeight, box.scrollTop));

/** Where `box` has to stand so that `row` is in sight, `EDGE` away from both
 * edges, but for the box's ends, where nothing covers it: the nearest such
 * place, so where it stands if it is there already. In a box too low for
 * that the row comes to its middle. */
export const inSightAt = (box: Box, row: Row): number => {
  const edge = Math.min(EDGE, (box.clientHeight - row.offsetHeight) / 2);
  const most = row.offsetTop - edge;
  const least = row.offsetTop + row.offsetHeight + edge - box.clientHeight;
  const place = Math.max(least, Math.min(most, standsAt(box)));
  return Math.max(0, Math.min(box.scrollHeight - box.clientHeight, place));
};

/** A pixel of rounding is no scrolling. */
const isInSight = (box: Box, row: Row): boolean =>
  Math.abs(inSightAt(box, row) - standsAt(box)) <= 1;

/** DanyWhere: keeps the row that `selector` finds in `box`, which scrolls,
 * in sight: after the first drawing, whenever `shown`, what the row stands
 * for, changes, and as the box or its content gets another size. Whoever
 * scrolls the row away themselves is left alone until `shown` changes or
 * they scroll back to it. `box` has to be the rows' offset parent. */
export const useKeptInSight = (
  box: RefObject<HTMLElement>,
  selector: string,
  shown: string,
): void => {
  /** Whether the row is to be kept in sight. */
  const keeps = useRef(true);
  const keepsFor = useRef(shown);
  /** The box as it was last seen. */
  const seen = useRef({ top: 0, height: 0, content: 0 });

  const look = useCallback(() => {
    const element = box.current;
    const row = element?.querySelector<HTMLElement>(selector);
    if (!element || !row) return;
    const { top, height, content } = seen.current;
    // Somebody scrolled where the box stands elsewhere with its sizes as
    // they were; with new sizes the browser may have moved it.
    if (
      element.scrollTop !== top &&
      element.clientHeight === height &&
      element.scrollHeight === content
    )
      keeps.current = isInSight(element, row);
    if (keepsFor.current !== shown) {
      keepsFor.current = shown;
      keeps.current = true;
    }
    if (keeps.current && !isInSight(element, row))
      element.scrollTop = inSightAt(element, row);
    seen.current = {
      top: element.scrollTop,
      height: element.clientHeight,
      content: element.scrollHeight,
    };
  }, [box, selector, shown]);

  // Before each drawing is painted: rows may have come or gone above it.
  useLayoutEffect(look);
  useEffect(() => {
    const element = box.current;
    if (!element) return;
    element.addEventListener("scroll", look, { passive: true });
    const observer = new ResizeObserver(look);
    observer.observe(element);
    return () => {
      element.removeEventListener("scroll", look);
      observer.disconnect();
    };
  }, [box, look]);
};
