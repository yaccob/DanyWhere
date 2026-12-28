import {
  useLayoutEffect,
  useState,
  type CSSProperties,
  type RefObject,
} from "react";
import { MENU_MARGIN, menuOffset } from "@/lib/menuPlacement";

/** The gap between the field and its menu. */
const FLOAT_GAP = 4;

/** DanyWhere: where a menu lies that floats over the window instead of in
 * the element around it (`FloatingMenus`): at its field wherever the window
 * has more room, below or above, and going along as something scrolls.
 * `null` while it is closed or doesn't float. `height`: the most it takes,
 * less where the window has no more; `above`: it opens above the field
 * where there is room. `content`: what its size follows; it is laid again
 * when that changes. */
export const useFloatingMenu = (
  floats: boolean,
  field: RefObject<HTMLElement>,
  menu: RefObject<HTMLElement>,
  height: number,
  above: boolean,
  ...content: readonly unknown[]
): (CSSProperties & { maxHeight: number }) | null => {
  const [style, setStyle] = useState<
    (CSSProperties & { maxHeight: number }) | null
  >(null);
  useLayoutEffect(() => {
    if (!floats) {
      setStyle(null);
      return;
    }
    const lay = () => {
      const anchor = field.current?.getBoundingClientRect();
      const list = menu.current;
      if (!anchor || !list) return;
      const viewport = document.documentElement;
      const room = -FLOAT_GAP - MENU_MARGIN;
      const roomBelow = viewport.clientHeight - anchor.bottom + room;
      const roomAbove = anchor.top + room;
      const wanted = Math.min(list.scrollHeight + 2, height);
      const up = above
        ? roomAbove >= wanted || roomAbove > roomBelow
        : roomBelow < wanted && roomAbove > roomBelow;
      setStyle({
        position: "fixed",
        right: "auto",
        minWidth: anchor.width,
        left:
          anchor.left +
          menuOffset({
            anchorLeft: anchor.left,
            anchorRight: anchor.right,
            menuWidth: list.getBoundingClientRect().width,
            viewportWidth: viewport.clientWidth,
            rtl: getComputedStyle(list).direction === "rtl",
          }),
        maxHeight: Math.min(height, up ? roomAbove : roomBelow),
        margin: 0,
        ...(up
          ? {
              top: "auto",
              bottom: viewport.clientHeight - anchor.top + FLOAT_GAP,
            }
          : { top: anchor.bottom + FLOAT_GAP, bottom: "auto" }),
      });
    };
    lay();
    let asked = 0;
    const again = () => {
      cancelAnimationFrame(asked);
      asked = requestAnimationFrame(lay);
    };
    window.addEventListener("resize", again);
    window.addEventListener("scroll", again, true);
    return () => {
      cancelAnimationFrame(asked);
      window.removeEventListener("resize", again);
      window.removeEventListener("scroll", again, true);
    };
  }, [floats, field, menu, height, above, ...content]);
  return style;
};
