// DanyWhere: the marks behind the words a search found in a text field, which
// can't mark a part of its own text itself: the same text once more behind
// the field, laid out as the field lays it out, unseen but for its marks. The
// one the search is at has a frame, also while the cursor is in the bar and
// the field shows no selection.
import React, {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  type RefObject,
} from "react";

/** How many marks are drawn at most, those around the one the search is at:
 * a letter in a long text stands there tens of thousands of times. */
const MOST_MARKS = 1000;

/** The space beside a field's text, with its border. */
const SIDE = 9;

export interface Found {
  from: number;
  to: number;
}

/** The marks of `found` that are drawn: from which to which. */
export const drawnMarks = (count: number, at: number): [number, number] => {
  const first = Math.max(0, Math.min(at - MOST_MARKS / 2, count - MOST_MARKS));
  return [first, Math.min(count, first + MOST_MARKS)];
};

export const FoundMarks = memo(function FoundMarks({
  field,
  text,
  found,
  at,
  shows,
  className,
}: {
  field: RefObject<HTMLInputElement | HTMLTextAreaElement>;
  text: string;
  found: Found[];
  /** The one the search is at, or -1. */
  at: number;
  /** With each change that one comes in sight. */
  shows: number;
  /** What gives the field's text its size, its place and its breaks. */
  className: string;
}) {
  const copy = useRef<HTMLDivElement>(null);
  const current = useRef<HTMLElement>(null);

  /** The copy lies where the field's text does, however it is scrolled and
   * whichever side its scroll bar is on. */
  const follow = useCallback(() => {
    if (!field.current || !copy.current) return;
    const { clientLeft, clientTop, clientWidth, scrollLeft, scrollTop } =
      field.current;
    Object.assign(copy.current.style, {
      left: `${clientLeft - scrollLeft}px`,
      top: `${clientTop - scrollTop}px`,
      width: `${clientWidth}px`,
    });
  }, [field]);

  useLayoutEffect(follow);
  useEffect(() => {
    const at = field.current;
    if (!at) return;
    const size = new ResizeObserver(follow);
    size.observe(at);
    at.addEventListener("scroll", follow);
    return () => {
      size.disconnect();
      at.removeEventListener("scroll", follow);
    };
  }, [field, follow]);

  useLayoutEffect(() => {
    if (!field.current || !current.current) return;
    const seen = field.current.getBoundingClientRect();
    // A field of one line shows nothing in the space at its sides.
    const [first, last] = [seen.left + SIDE, seen.right - SIDE];
    const mark = current.current.getBoundingClientRect();
    /** How far to scroll so that `from` to `to` is in sight. */
    const off = (from: number, to: number, first: number, last: number) =>
      from >= first && to <= last
        ? 0
        : from - first - Math.max(0, (last - first - (to - from)) / 2);
    field.current.scrollTop += off(
      mark.top,
      mark.bottom,
      seen.top,
      seen.bottom,
    );
    field.current.scrollLeft += off(mark.left, mark.right, first, last);
    follow();
    field.current.scrollIntoView?.({ block: "nearest" });
  }, [field, follow, shows]);

  const [first, last] = drawnMarks(found.length, at);
  const parts: React.ReactNode[] = [];
  let done = 0;
  for (let n = first; n < last; n++) {
    const { from, to } = found[n];
    parts.push(
      text.slice(done, from),
      <mark
        key={n}
        ref={n === at ? current : undefined}
        data-current={n === at || undefined}
        className="rounded-xs bg-search-match text-transparent data-current:outline-2 data-current:outline-plum"
      >
        {text.slice(from, to)}
      </mark>,
    );
    done = to;
  }
  return (
    <div
      aria-hidden="true"
      className="absolute inset-0 overflow-hidden"
      style={{ clipPath: `inset(0 ${SIDE}px)` }}
    >
      <div
        ref={copy}
        dir="auto"
        data-found-marks
        // As a field's own text: each line by its first letter's direction.
        style={{ unicodeBidi: "plaintext", textRendering: "auto" }}
        className={`absolute text-start text-transparent ${className}`}
      >
        {parts}
        {text.slice(done)}
        {/* An empty last line has its height. */}
        {"\n "}
      </div>
    </div>
  );
});
