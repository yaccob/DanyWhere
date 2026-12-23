import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";

/** What of a box that scrolls lies out of sight. */
export type MoreToScroll = { above: boolean; below: boolean };

/** The most pixels out of sight that count as nothing: rounding and the
 * margin a list leaves below its last row. */
const NOTHING = 4;

/** `box`'s content above and below what it shows. */
export const moreToScroll = (
  box: Pick<Element, "scrollTop" | "scrollHeight" | "clientHeight">,
): MoreToScroll => ({
  above: box.scrollTop > NOTHING,
  below: box.scrollHeight - box.clientHeight - box.scrollTop > NOTHING,
});

/** DanyWhere: whether a box that scrolls goes on above and below what it
 * shows, for a sign at that edge: macOS shows its scroll bar only while one
 * scrolls. Looked at again after each drawing of the component that holds
 * the box, at each scroll and at each change of the box's size or of what it
 * held as it was first drawn. */
export const useMoreToScroll = <T extends HTMLElement>(): [
  RefObject<T>,
  MoreToScroll,
] => {
  const box = useRef<T>(null);
  const [more, setMore] = useState<MoreToScroll>({
    above: false,
    below: false,
  });
  const look = useCallback(() => {
    if (!box.current) return;
    const now = moreToScroll(box.current);
    setMore((was) =>
      was.above === now.above && was.below === now.below ? was : now,
    );
  }, []);
  useLayoutEffect(look);
  useEffect(() => {
    const element = box.current;
    if (!element) return;
    element.addEventListener("scroll", look, { passive: true });
    const observer = new ResizeObserver(look);
    observer.observe(element);
    for (const held of element.children) observer.observe(held);
    return () => {
      element.removeEventListener("scroll", look);
      observer.disconnect();
    };
  }, [look]);
  return [box, more];
};
