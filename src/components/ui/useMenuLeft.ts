import { useLayoutEffect, useState, type RefObject } from "react";
import { menuOffset } from "@/lib/menuPlacement";

/** DanyWhere: where an open list's left edge goes from the left edge of the
 * field it belongs to, so that it stays inside the window (`menuOffset`),
 * measured before it is painted; `null` until then. `content`: what the
 * list's width follows; it is measured again when that changes. */
export const useMenuLeft = (
  open: boolean,
  field: RefObject<HTMLElement>,
  menu: RefObject<HTMLElement>,
  ...content: readonly unknown[]
): number | null => {
  const [left, setLeft] = useState<number | null>(null);
  useLayoutEffect(() => {
    if (!open || !field.current || !menu.current) return;
    const anchor = field.current.getBoundingClientRect();
    setLeft(
      menuOffset({
        anchorLeft: anchor.left,
        anchorRight: anchor.right,
        menuWidth: menu.current.getBoundingClientRect().width,
        viewportWidth: document.documentElement.clientWidth,
        rtl: getComputedStyle(field.current).direction === "rtl",
      }),
    );
  }, [open, field, menu, ...content]);
  return left;
};
