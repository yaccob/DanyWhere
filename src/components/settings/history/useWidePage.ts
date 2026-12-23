// DanyWhere: whether History's page is wide enough for the list and the
// chosen entry side by side (`historySelection.ts`). The page's own width
// decides, not the window's, since the sidebar takes its part. It is told
// only when the page crosses the boundary, so a window being dragged draws
// a long list anew once, not at every step.
import { useLayoutEffect, useRef, useState } from "react";
import { isWide } from "./historySelection";

/** The page's ref, and whether it is wide. `onNarrow` (the same function
 * every time) runs when it becomes narrow, in the same step, so that the
 * page is drawn once with what both change. */
export const useWidePage = <T extends HTMLElement>(
  onNarrow: () => void,
): [React.RefObject<T>, boolean] => {
  const page = useRef<T>(null);
  const [wide, setWide] = useState(false);
  useLayoutEffect(() => {
    const element = page.current;
    if (!element) return;
    let was = false;
    const measure = () => {
      const is = isWide(element.clientWidth);
      if (is === was) return;
      was = is;
      setWide(is);
      if (!is) onNarrow();
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [onNarrow]);
  return [page, wide];
};
