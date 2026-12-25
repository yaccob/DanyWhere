// DanyWhere: keeps the entries where they are when one is deleted at the end
// of History's list. The list gets shorter, so the browser would scroll it
// back and an entry from above would come under the mouse, there for the next
// click on a trash can. The list keeps its room below the last entry instead
// and gives it up as somebody scrolls away from it, and at once where that
// room would be all there is to see.
// Chromium (WebView2) also keeps one entry of its choice where it is as the
// list changes above it (scroll anchoring), and where the first one in sight
// is deleted that may be one further down: it is told not to until then.
import { useCallback, useEffect, useLayoutEffect, useRef } from "react";

/** The part of the last entry that has to show, in pixels: half a row. */
const PART_IN_SIGHT = 19;

/** What may scroll the entries: the list, and in a small window with large
 * text the page as a whole. */
const scrollersOf = (list: HTMLElement): HTMLElement[] =>
  [list, list.closest<HTMLElement>("[data-scrolls-page]")].filter(
    (element) => element !== null,
  );

/** Whether some of the last entry shows: below what stays at the top as the
 * entries scroll, which is what a scroller's `scroll-padding` leaves free. */
const lastInSight = (list: HTMLElement): boolean => {
  const last = [...list.querySelectorAll('[id^="history-entry-"]')].pop();
  if (!last) return false;
  const { bottom } = last.getBoundingClientRect();
  return scrollersOf(list).every((scroller) => {
    const covered =
      Number.parseFloat(getComputedStyle(scroller).scrollPaddingTop) || 0;
    const top = scroller.getBoundingClientRect().top + covered;
    return bottom >= top + PART_IN_SIGHT;
  });
};

export const useStillList = (
  /** Which list shows: another one begins without that room. */
  which: unknown,
  /** The form its entries have: in another one they are as high as they
   * are, and that room says nothing. */
  form: string,
) => {
  const list = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const held = useRef<number | null>(null);

  const setHeld = (room: number | null) => {
    held.current = room;
    if (content.current) {
      content.current.style.minHeight = room === null ? "" : `${room}px`;
    }
    if (!list.current) return;
    for (const scroller of scrollersOf(list.current)) {
      scroller.style.overflowAnchor = room === null ? "" : "none";
    }
  };
  /** How high the entries have to be for it all to stay scrolled as it is;
   * null: it isn't scrolled. */
  const needed = (): number | null => {
    if (!list.current || !content.current) return null;
    const height = content.current.offsetHeight;
    const rooms = scrollersOf(list.current)
      .filter(({ scrollTop }) => scrollTop > 0)
      .map(
        ({ scrollHeight, scrollTop, clientHeight }) =>
          height - Math.max(0, scrollHeight - scrollTop - clientHeight - 1),
      );
    return rooms.length === 0 ? null : Math.max(...rooms);
  };

  /** How high the entries are without that room. */
  const entriesHeight = (): number => {
    const last = content.current?.lastElementChild;
    if (!content.current || !last) return 0;
    return (
      last.getBoundingClientRect().bottom -
      content.current.getBoundingClientRect().top
    );
  };

  /** With no entry left in sight there is nothing to keep in its place. */
  const giveUpUnseen = () => {
    if (held.current === null || !list.current) return;
    if (!lastInSight(list.current)) setHeld(null);
  };

  /** Before an entry leaves the list, or a part of one. */
  const hold = useCallback(() => setHeld(needed()), []);

  useEffect(() => {
    const onScroll = () => {
      if (held.current === null) return;
      const room = needed();
      if (room === null || room <= entriesHeight()) setHeld(null);
      else if (room < held.current) setHeld(room);
      giveUpUnseen();
    };
    // The page's scrolling too, which doesn't bubble.
    document.addEventListener("scroll", onScroll, true);
    return () => document.removeEventListener("scroll", onScroll, true);
  }, []);

  useLayoutEffect(() => () => setHeld(null), [which, form]);

  // After each drawing: an entry closed is lower too.
  useLayoutEffect(giveUpUnseen);

  return { list, content, hold };
};
