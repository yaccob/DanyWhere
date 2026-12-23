// DanyWhere: a text that is cut off with "…" shows itself whole when the
// mouse points at it. A screen reader reads the whole text either way, since
// only its box is too small, so a text that fits gets no title: it would be
// read twice.

type Box = Pick<
  Element,
  "scrollWidth" | "clientWidth" | "scrollHeight" | "clientHeight"
>;

/** Whether a box shows less than its text: cut at its end (`truncate`) or
 * below its last line (`line-clamp-*`). */
export const isCut = (box: Box): boolean =>
  box.scrollWidth > box.clientWidth || box.scrollHeight > box.clientHeight;

/** For `onMouseEnter` (`onPointerEnter` where the control can be disabled)
 * of a control whose text stands in a box marked
 * `data-may-cut`: gives the control its text as the title while it is cut,
 * and none while it fits. `hint`: what pointing at it says besides, whether
 * the text is cut or not. */
export const titleWhenCut = (
  event: { currentTarget: HTMLElement },
  hint?: string,
): void => {
  const control = event.currentTarget;
  const box = control.matches("[data-may-cut]")
    ? control
    : control.querySelector("[data-may-cut]");
  const text = box && isCut(box) ? box.textContent : null;
  const title = [text, hint].filter(Boolean).join("\n");
  if (title) control.title = title;
  else control.removeAttribute("title");
};
