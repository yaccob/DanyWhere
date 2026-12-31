import React, {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import { useOsType } from "@/hooks/useOsType";
import { keepPlace, useWorkflowPage } from "@/stores/workflowPageStore";
import { formatWindowKeys } from "@/lib/utils/keyboard";
import { sidebarIn } from "@/lib/windowSize";
import type { Drawn, DrawnAt, DrawnMissing } from "@/lib/workflowDiagram/draw";
import { circleWithName, plusPlace } from "./addPlace";
import { atOf, circleOf, type Chosen } from "./followPicture";
import { AddExitMark } from "./AddExitMark";
import { OneOf } from "./OneOf";
import { AsideHeads } from "./AsideHeads";
import type { AddedBranch } from "./addedBranch";
import { PictureMarks } from "./PictureMarks";
import { leadsOutOf, partsOf } from "./leadsOn";
import {
  asideAt,
  meantNow,
  partAt,
  samePart,
  waysAt,
  waysOf,
  type Meant,
} from "./belongingLines";
import { setRestAside } from "./restAside";
import { usePointedPart } from "./usePointedPart";
import {
  EDGE,
  hides,
  keepInSight,
  LEAST,
  placeField,
  placePinned,
  isClear,
  roomFor,
  restingAt,
  stayPut,
  type Asked,
  type Pin,
  type Placed,
  type Rect,
  type Spot,
  type Stays,
} from "./placeField";
import { signsOf } from "./notRunning";

/** How far the picture can be made smaller and larger, and one step. */
const SMALLEST = 0.1;
const LARGEST = 4;
const STEP = 1.25;
/** How small the picture gets by itself, so that what leads out of the part
 * one opens has room beside its field: its texts can still be read. */
const LEAST_READ = 0.5;
/** How far an arrow key moves the picture, in pixels. */
const MOVE = 48;
/** The least height of the frame, in pixels: where the window has less left
 * below the page's texts, the page scrolls to the rest of it. And the room
 * kept under it. */
const LEAST_HEIGHT = 440;
const BELOW = 16;
/** Where a picture lower than its frame lies in it: at the top, so that the
 * field at a box finds free room below the drawing. The one place that says
 * so; in the middle it would be `(frame - picture) / 2`. */
const startsAt = (_picture: number, _frame: number): number => 0;
/** How much of the frame has to be in sight for the field to find its place
 * there; with less the page scrolls. */
const LEAST_SEEN = LEAST + 2 * EDGE;
/** How much higher the answer to a change makes the field at most: four
 * lines. */
const ANSWER = 100;
/** The room kept around the part the keyboard stands on, for its frame. */
const AROUND = 10;
/** From how many pixels on a press that moves is a drag, not a click. */
const DRAG = 4;
/** How long the two halves of a change of the window's size (⌘+) wait for
 * each other, in ms: the page laid out anew and the size the settings say. */
const TOGETHER = 250;

/** The area that scrolls the page around `element`: the nearest ancestor
 * marked `data-scrolls-page` (the settings window's content area, App.tsx),
 * else the nearest one that scrolls by its style. */
const scrollingArea = (element: HTMLElement): HTMLElement | null => {
  for (let at = element.parentElement; at; at = at.parentElement) {
    if (at.dataset.scrollsPage !== undefined) return at;
    const overflow = getComputedStyle(at).overflowY;
    if (overflow === "auto" || overflow === "scroll") return at;
  }
  return null;
};

/** Whether a press at `x`, `y` of the window is on a scroll bar of `el` that
 * takes room of its own. */
const onScrollBar = (
  el: HTMLElement,
  { clientX: x, clientY: y }: { clientX: number; clientY: number },
): boolean => {
  const lies = el.getBoundingClientRect();
  return (
    (el.offsetWidth > el.clientWidth + 2 * el.clientLeft &&
      x - lies.left - el.clientLeft >= el.clientWidth) ||
    (el.offsetHeight > el.clientHeight + 2 * el.clientTop &&
      y - lies.top - el.clientTop >= el.clientHeight)
  );
};

/** How high the frame is: from its top down to the bottom of the area that
 * scrolls the page, as that area lies scrolled to its top, less a margin;
 * `LEAST_HEIGHT` at least, but never more than the area. */
const heightToBottom = (frame: HTMLElement): number | null => {
  const area = scrollingArea(frame);
  const areaHeight = area?.clientHeight ?? window.innerHeight;
  if (!(areaHeight > 0)) return null;
  const areaTop = area?.getBoundingClientRect().top ?? 0;
  const top =
    frame.getBoundingClientRect().top - areaTop + (area?.scrollTop ?? 0);
  const below = areaHeight - top - BELOW;
  return Math.round(
    Math.max(below, Math.min(LEAST_HEIGHT, areaHeight - BELOW)),
  );
};

/** How much room, in the frame's pixels, a state has around its middle as it
 * is brought in sight. */
const BESIDE_STATE = 80;

/** Where a box or a circle lay in the picture before and lies in the new
 * one. */
export interface Moved {
  from: DrawnAt;
  to: DrawnAt;
  /** What was worked at is gone, and this is the state before it. */
  gone?: true;
  /** It was gone and is back: it lies in the frame where it did then, `from` of
   * the picture as it was laid. */
  laid?: View;
}

interface Props {
  /** The picture, as the drawer wrote it, with where its boxes and circles
   * lie. */
  drawn: Drawn;
  /** Whose workflow it is: another one's picture is fitted, the same one's
   * drawn again stays where it is. */
  of: string;
  /** How large the window shows its page (⌘+), 1 for 100 %. */
  stage?: number;
  /** What the picture shows, for a screen reader. */
  label: string;
  /** What a click takes: a box or a circle, only a circle (a target is
   * chosen), or nothing, where nothing can be changed. */
  takes: "all" | "circles" | "none";
  /** A click (not a drag) on a box or a circle, by their numbers in the
   * picture, or on neither. */
  onPick?: (picked: Chosen | null) => void;
  /** The place of a missing end was clicked. */
  onMissing?: (place: DrawnMissing) => void;
  /** The "+" at a circle was pressed; without it there is none. */
  onAdd?: (circle: Chosen) => void;
  /** The box or circle the field is open at. */
  chosen?: Chosen | null;
  changed?: ReadonlySet<number>;
  /** What the boxes that don't run lack, by their index (`PictureMarks`). */
  stopped?: ReadonlyMap<number, string>;
  /** The part of the picture the keyboard is at in the list below: its ways
   * stay while the rest recedes, unless the pointer is on another. */
  focused?: Meant | null;
  /** Where the keyboard stands in the picture. While the frame has the
   * focus it is marked, the rest recedes as under the pointer, and it is
   * wholly in sight. */
  stand?: Chosen | null;
  /** Counts how often "Find" led to the part the keyboard stands on: its
   * frame stays while the pointer, which lay on the list, moves on. */
  found?: number;
  /** What the page does with a key pressed in the picture, before the
   * picture moves or changes its size with it; true where it took it.
   * `marked`: one sees where the keyboard stands. */
  onKey?: (event: React.KeyboardEvent, marked: boolean) => boolean;
  /** Says where the keyboard stands, above the picture to read and for a
   * screen reader. */
  sentence?: string;
  /** What the boxes there do, after the sentence, for a screen reader alone:
   * the diagram shows them beside the circle. */
  doing?: string;
  /** The keys that do something there, shown in the place of the pointer's
   * help while the keyboard is in the picture. */
  keys?: string;
  /** The frame, for a page that puts the focus there. */
  frameRef?: React.RefObject<HTMLDivElement>;
  /** Says how the picture is laid now, to a change that goes out from it. */
  laidRef?: { current?: () => View };
  /** What of the picture before is where in this one: `first` stays at its
   * place on the screen, else, without it, the pair nearest the middle of
   * what one sees. */
  moved?: { first: Moved | null; all: Moved[] };
  /** The field at the chosen box or circle. */
  field?: React.ReactNode;
  /** Changes as a part of the field is opened, which is then to be seen. */
  opened?: string;
  /** The field is a line only, while a target is chosen in the picture. */
  narrow?: boolean;
  /** The box or circle wasn't clicked (it was opened from the list, or was
   * just added), so it may lie out of sight and is then brought in. */
  bring?: boolean;
  /** What was just added, which comes in sight. */
  added?: AddedBranch | null;
  /** How often the field went on to another part by what was pressed in it:
   * then it stays where it is on the screen. */
  goesOn?: number;
  /** What was added in the field isn't drawn yet: nothing moves till then. */
  waits?: boolean;
}

interface Point {
  x: number;
  y: number;
}

type Pointed = { clientX: number; clientY: number };

/** WebKit's event of a pinch on a trackpad, which the DOM's types don't know:
 * `scale` counts from its start, and the pointer stays where it is. */
type Gesture = Event & Pointed & { scale: number };

const NONE: ReadonlySet<number> = new Set();

const clamp = (scale: number) => Math.min(LARGEST, Math.max(SMALLEST, scale));

/** The picture's size and where its corner lies in the frame, with the room
 * added around it for that (`roomFor`). */
export interface View {
  scale: number;
  x: number;
  y: number;
  room: { left: number; top: number; right: number; bottom: number };
  /** Where the frame is to be scrolled, once drawn. */
  scroll?: { left: number; top: number };
}

const AT_REST = { left: 0, top: 0, right: 0, bottom: 0 };

/** The window and the frame as the picture was last laid into them: the
 * window's size (`stage`), the page's width and height and its pixels' on the
 * screen, which that size changes too, the frame. */
interface Settled {
  stage: number;
  page: number;
  tall: number;
  pixels: number;
  frame: { width: number; height: number };
}

/** What a smaller size of the window goes back to. */
interface Left {
  view: View;
  fitted: boolean;
  fittedAt: number | null;
  frame: Settled["frame"];
}

/**
 * DanyWhere: a large picture in a small window. It fills the width it is
 * given and reaches down to the window's bottom, and grows with the window.
 * It fits the width at first, and again as the frame's width changes until
 * the person zooms or changes the workflow; it is made larger and smaller
 * with its buttons, with Ctrl (⌘ on macOS) and the wheel, a pinch on the
 * trackpad or + and −, and moved by dragging, the wheel, the trackpad or
 * Shift and the arrow keys; 0 fits it again. Whatever its size, the chosen
 * box or circle stays in sight (`keep`, `hold`). Where the whole window is made larger (⌘+),
 * the picture grows with the page, past its frame, from the size at which it
 * was fitted, and shows in its middle what it showed there before; made
 * smaller it goes back the same way. It stays an SVG, so it stays sharp at every
 * size, and it is never drawn otherwise: what one can click and what is
 * chosen lie over it (`PictureMarks`), and so does the "+" at a circle
 * (`AddExitMark`); what isn't on the ways of the part one is on, or wasn't
 * changed just now, recedes by a mark (`restAside.ts`).
 *
 * The field of the chosen box or circle lies over the picture beside it
 * (`placeField.ts`) and goes along as the picture moves. The same workflow
 * drawn again keeps its size and its place: the changed box stays where it
 * is on the screen, and one deleted and brought back lies where it lay,
 * or beside the field that stays there.
 *
 * It is one stop of the Tab key. In it the keyboard stands on one box or
 * circle at a time (`stand`), which the page moves (`onKey`); it is no
 * element of its own, so no picture drawn anew can take the focus away, and
 * a screen reader hears of it by the sentence above, which speaks up as it
 * changes.
 */
export const WorkflowPicture: React.FC<Props> = ({
  drawn,
  of,
  stage = 1,
  label,
  takes,
  onPick,
  onMissing,
  onAdd,
  chosen = null,
  changed = NONE,
  stopped,
  focused = null,
  stand = null,
  found = 0,
  onKey,
  sentence = "",
  doing = "",
  keys = "",
  frameRef,
  laidRef,
  moved,
  field,
  opened = "",
  narrow = false,
  bring = false,
  added = null,
  goesOn = 0,
  waits = false,
}) => {
  const { t } = useTranslation();
  const os = useOsType();
  const { svg, width, height } = drawn;
  const ownFrame = useRef<HTMLDivElement>(null);
  const frame = frameRef ?? ownFrame;
  const saysId = useId();
  /** The keyboard is in the picture: it has the focus, and no press of the
   * mouse gave it. */
  const [keyed, setKeyed] = useState(false);
  /** The sentence above, which stays in sight while the page scrolls under
   * it as long as the keyboard is in the picture. */
  const says = useRef<HTMLParagraphElement>(null);
  const box = useRef<HTMLDivElement>(null);
  /** What holds the drawer's picture. */
  const drawing = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<View>({
    scale: 1,
    x: 0,
    y: 0,
    room: AT_REST,
  });
  // The view as it is now: several turns of the wheel come before the next
  // drawing of the page.
  const now = useRef(view);
  if (laidRef) laidRef.current = () => now.current;
  const [maxHeight, setMaxHeight] = useState<number | null>(null);
  const [placed, setPlaced] = useState<Pick<
    Placed,
    "left" | "top" | "maxHeight"
  > | null>(null);
  /** Where the field lies beside its box, and the line in its place, and
   * where somebody put the field by its title. */
  const spots = useRef<{ field?: Spot; line?: Spot }>({});
  /** The field's height as it found its place. */
  const high = useRef(0);
  const pinned = useRef<Pin | null>(null);
  /** Where the field lies now, whether its part is in sight beside it, and
   * where that begins. */
  const lies = useRef<
    | (Pick<Placed, "left" | "top"> & {
        height: number;
        clear: boolean;
        boxTop: number;
      })
    | null
  >(null);
  const move = useRef<{ x: number; y: number } | null>(null);
  /** Whether the picture still fits the width as at first, so that it
   * follows the frame's width; zooming ends that, fitting again starts it. */
  const fitted = useRef(true);
  /** The window's size at which the picture fits the width: above it, it is
   * larger than its frame. Null once the person chose its size. */
  const fittedAt = useRef<number | null>(1);
  const stageNow = useRef(stage);
  /** It began where the person was before another page, and nothing was
   * changed since. */
  const cameBack = useRef(false);
  const settled = useRef<Settled | null>(null);
  /** The views the larger sizes of the window left, by its size then, until
   * the person changes something. */
  const way = useRef(new Map<number, Left>());
  const waiting = useRef<ReturnType<typeof setTimeout> | null>(null);
  const following = useRef<() => void>(() => {});
  const drag = useRef<{
    x: number;
    y: number;
    left: number;
    top: number;
    target: EventTarget | null;
    moved: boolean;
  } | null>(null);
  /** The part "Find" led to is still the one to see. */
  const [seeks, setSeeks] = useState(false);
  /** How often 0 fitted the picture, which then begins at its top. */
  const [fits, setFits] = useState(0);
  /** The pinch under way: the size it began at and the point of the picture
   * between the fingers. */
  const pinched = useRef<{ scale: number; point: Point } | null>(null);
  const open = field != null && chosen !== null;
  /** What puts the field in its place, as of the last drawing. */
  const placing = useRef<{
    place: (
      stays: Stays,
      how?: {
        bring?: boolean;
        makeRoom?: boolean;
        anew?: boolean;
        smaller?: boolean;
        rests?: boolean;
      },
    ) => void;
    stay: (as: "again" | "other" | "added" | "back") => boolean;
    bringIn: () => void;
  }>({ place: () => {}, stay: () => false, bringIn: () => {} });
  /** Keeps the box one works at in its place as what stands above the frame
   * changes, as of the last drawing. */
  const staying = useRef<() => void>(() => {});
  const reaching = useRef<(el: HTMLElement) => boolean>(() => false);

  const show = useCallback((next: View) => {
    now.current = next;
    setView(next);
  }, []);

  /** Puts the picture's corner at `x`, `y` of the frame, at `scale`; with
   * `bound` no further than its own edges go. */
  const lay = useCallback(
    (x: number, y: number, scale: number, bound = false) => {
      const el = frame.current;
      const size = { width: width * scale, height: height * scale };
      const seen = {
        width: el?.clientWidth ?? 0,
        height: el?.clientHeight ?? 0,
      };
      const within = (at: number, long: number, room: number) =>
        Math.min(0, Math.max(at, Math.min(0, room - long)));
      const corner = bound
        ? {
            x: within(x, size.width, seen.width),
            y: within(y, size.height, seen.height),
          }
        : { x: Math.round(x), y: Math.round(y) };
      const { scrollLeft, scrollTop, ...room } = roomFor(corner, size, seen);
      // Chromium scrolls the room kept for a scroll bar less far.
      if (el && room.right > 0)
        room.right += Math.max(0, el.offsetWidth - el.clientWidth);
      if (el && room.bottom > 0)
        room.bottom += Math.max(0, el.offsetHeight - el.clientHeight);
      show({
        scale,
        ...corner,
        room,
        scroll: { left: scrollLeft, top: scrollTop },
      });
    },
    [width, height, show],
  );

  // The frame is scrolled once it holds the picture at its new size.
  useLayoutEffect(() => {
    const el = frame.current;
    if (!el || !view.scroll) return;
    el.scrollLeft = view.scroll.left;
    el.scrollTop = view.scroll.top;
    // Where the browser went less far, the field follows what one sees.
    const { room } = now.current;
    const x = room.left - el.scrollLeft;
    const y = room.top - el.scrollTop;
    if (Math.abs(x - now.current.x) > 1 || Math.abs(y - now.current.y) > 1) {
      now.current = { ...now.current, x, y, scroll: undefined };
      placing.current.place("some");
    }
  }, [view]);

  /** The scale at which the picture fits the frame's width; `larger`: the
   * frame as it is with the window's size that many times smaller. */
  const fitScale = useCallback(
    (larger = 1) => {
      const el = frame.current;
      const page = window.innerWidth;
      const more =
        larger === 1
          ? 0
          : page * (larger - 1) - sidebarIn(page * larger) + sidebarIn(page);
      const inside = el?.clientWidth ?? 0;
      // Where the window's size (⌘+) puts the frame's edge inside a pixel of
      // the page, which `clientWidth` rounds, or of the screen, a picture of
      // its whole width would scroll by one.
      const whole =
        Number.isInteger(el?.getBoundingClientRect().width) &&
        Number.isInteger(inside * window.devicePixelRatio);
      const available = (whole ? inside : inside - 1) + more;
      return available > 0 ? clamp(Math.min(1, available / width)) : 1;
    },
    [width],
  );

  const fit = useCallback(() => {
    fitted.current = true;
    fittedAt.current = Math.max(1, stageNow.current);
    way.current.clear();
    const scale = fitScale();
    const y = Math.max(
      0,
      Math.round(startsAt(height * scale, frame.current?.clientHeight ?? 0)),
    );
    show({
      scale,
      x: 0,
      y,
      room: { ...AT_REST, top: y },
      scroll: { left: 0, top: 0 },
    });
  }, [fitScale, height, show]);

  /** The point of the picture in the middle of what `seen` shows of it. */
  const middleOf = (seen: Settled["frame"]): Point => {
    const { scale, x, y } = now.current;
    const at = (from: number, long: number, room: number) =>
      ((Math.max(0, from) + Math.min(room, from + long)) / 2 - from) / scale;
    return {
      x: at(x, width * scale, seen.width),
      y: at(y, height * scale, seen.height),
    };
  };
  /** Shows the picture at `scale` with `point` in the middle, as far as its
   * edges and the box one works at allow, which stays in sight. */
  const around = (point: Point, scale: number) => {
    const el = frame.current;
    if (!el) return;
    const marked =
      atOf(drawn, chosen) ??
      (focused && focused.kind !== "line" ? atOf(drawn, focused) : undefined);
    const along = (
      middle: number,
      room: number,
      box: { at: number; long: number } | null,
    ) => {
      const from = room / 2 - middle * scale;
      if (!box) return from;
      const first = EDGE - box.at * scale;
      const last = room - EDGE - (box.at + box.long) * scale;
      return Math.max(Math.min(from, last), first);
    };
    lay(
      along(
        point.x,
        el.clientWidth,
        marked ? { at: marked.x, long: marked.width } : null,
      ),
      along(
        point.y,
        el.clientHeight,
        marked ? { at: marked.y, long: marked.height } : null,
      ),
      scale,
      true,
    );
  };
  /** Shows the picture at `scale` with the chosen box or circle in the
   * middle, as far as its edges and the open field allow, which needs room
   * beside it and what leads out of it; false where nothing is chosen. */
  const keep = (scale: number): boolean => {
    const at = atOf(drawn, chosen);
    if (!at) return false;
    around({ x: at.x + at.width / 2, y: at.y + at.height / 2 }, scale);
    placing.current.place("least", { makeRoom: true, anew: true });
    return true;
  };
  /** The corner for the picture at `scale`, moved from `x`, `y` as little as
   * keeps the chosen box or circle in sight, where it is now; with no field
   * open the one a person was at last, but for rest, where all begin. */
  const hold = ({ x, y }: Point, scale: number): Point => {
    const el = frame.current;
    const last = circleOf(drawn, stand)?.number === 0 ? null : stand;
    const at = atOf(drawn, chosen ?? last);
    if (!el || !at) return { x, y };
    const { dx, dy } = keepInSight(
      inFrame(at),
      {
        x: x + at.x * scale,
        y: y + at.y * scale,
        width: at.width * scale,
        height: at.height * scale,
      },
      { width: el.clientWidth, height: el.clientHeight },
    );
    return { x: x + dx, y: y + dy };
  };
  /** Fits the picture again: what is chosen in it is in sight, else its top. */
  const fitAgain = () => {
    fit();
    // Also where the field moved it: it follows the frame's width.
    if (keep(now.current.scale)) fitted.current = true;
  };
  /** A workflow's picture as it is first shown: fitted, in a larger window
   * as large as one that was fitted before the window grew; where the person
   * was at it before another page took its place, there again. */
  const start = () => {
    fit();
    fittedAt.current = 1;
    const larger = stageNow.current;
    const seen = useWorkflowPage.getState().places[of];
    cameBack.current = seen?.stage === larger;
    if (seen && cameBack.current) {
      if (!seen.fitted) {
        fitted.current = false;
        fittedAt.current = null;
      }
      around(seen.middle, seen.fitted ? now.current.scale : seen.scale);
      return;
    }
    if (larger <= 1) return;
    const scale = fitScale(larger);
    const high = (frame.current?.clientHeight ?? 0) * larger;
    around({ x: width / 2, y: Math.min(height, high / scale) / 2 }, scale);
  };
  /** The window has another width: a fitted picture follows. */
  const refit = () => {
    const larger = stageNow.current / (fittedAt.current ?? 1);
    if (larger <= 1 || !settled.current) fitAgain();
    else around(middleOf(settled.current.frame), fitScale(larger));
  };
  /** The window has another size (⌘+, ⌘−, ⌘0). The browser enlarges the
   * picture with the page, so its scale stays, but where it fits. */
  const restage = (was: Settled) => {
    const el = frame.current;
    const to = stageNow.current;
    if (!el) return;
    const back = way.current.get(to);
    if (to > was.stage)
      way.current.set(was.stage, {
        view: now.current,
        fitted: fitted.current,
        fittedAt: fittedAt.current,
        frame: was.frame,
      });
    for (const at of [...way.current.keys()])
      if (at >= to) way.current.delete(at);
    if (
      to < was.stage &&
      back &&
      Math.abs(back.frame.width - el.clientWidth) <= 1 &&
      Math.abs(back.frame.height - el.clientHeight) <= 1
    ) {
      const { x, y, room } = back.view;
      fitted.current = back.fitted;
      fittedAt.current = back.fittedAt;
      show({
        ...back.view,
        scroll: { left: room.left - x, top: room.top - y },
      });
      return;
    }
    const point = middleOf(was.frame);
    const from = fittedAt.current;
    let { scale } = now.current;
    if (from !== null && to <= from) {
      fitted.current = true;
      fittedAt.current = Math.max(1, to);
      scale = fitScale();
    } else if (from !== null && was.stage < from) {
      scale = fitScale(to / from);
    }
    around(point, scale);
  };
  const leaving = useRef(() => {});
  leaving.current = () => {
    const lay = settled.current;
    if (lay)
      keepPlace(of, {
        middle: middleOf(lay.frame),
        scale: now.current.scale,
        fitted: fitted.current,
        stage: lay.stage,
      });
  };
  // As of the drawing before the one that shows another layer's.
  useLayoutEffect(() => {
    const leave = leaving.current;
    return () => leave();
  }, [of]);
  const sizing = useRef({ start, refit, restage, keep, hold });
  sizing.current = { start, refit, restage, keep, hold };

  /** What lies there, of the picture as it is shown now. */
  const partThere = (on: { clientX: number; clientY: number }) => {
    const el = frame.current;
    if (!el || onScrollBar(el, on)) return null;
    const lies = el.getBoundingClientRect();
    const { scale, x, y } = now.current;
    return partAt(
      drawn,
      (on.clientX - lies.left - el.clientLeft - x) / scale,
      (on.clientY - lies.top - el.clientTop - y) / scale,
      scale,
    );
  };
  const {
    pointed,
    point,
    pointAt,
    pointerPresses,
    pointerLeaves,
    keysTakeOver,
  } = usePointedPart({
    partThere,
    dragging: () => drag.current !== null,
    focused,
    drawn,
    view,
  });
  // The pointer lay on the list, and is over the picture as that closes.
  useLayoutEffect(() => {
    if (!found) return;
    keysTakeOver();
    setSeeks(true);
  }, [found]);
  // What the pointer was on in the picture before may be numbered otherwise
  // in this one, for the one render until it is found again.
  const meant = meantNow({
    pointed,
    stand: keyed ? stand : null,
    listed: focused,
    chosen: open ? chosen : null,
  });
  // While a target is chosen nothing recedes: every circle may be the one.
  const stays = takes === "circles" ? null : meant;
  const justChanged = takes !== "circles" && !pointed && changed.size > 0;
  const ways = useMemo(
    () => (justChanged ? waysAt(drawn, changed) : waysOf(drawn, stays)),
    [drawn, stays, justChanged, changed],
  );
  const headId = useId();
  const headIds = useMemo(
    () => ({
      line: `${headId}line`,
      dead: `${headId}dead`,
      missing: `${headId}missing`,
    }),
    [headId],
  );
  useLayoutEffect(() => {
    const svg = drawing.current?.firstElementChild;
    if (svg) setRestAside(svg, drawn, ways, headIds);
  }, [drawn, ways, headIds]);
  /** The part the keyboard is at, in the picture or in the list: a frame
   * tells it from all the others that stay with it. */
  const inList = pointed || focused?.kind === "line" ? null : focused;
  const inPicture = seeks || !pointed ? stand : null;
  const framed = keyed ? inPicture : inList;

  /** Where `at` of the picture lies in the frame now. */
  const inFrame = (at: DrawnAt): Rect => {
    const { scale, x, y } = now.current;
    return {
      x: x + at.x * scale,
      y: y + at.y * scale,
      width: at.width * scale,
      height: at.height * scale,
    };
  };

  /** Where the area that scrolls the page has room for the picture from: its
   * top, or the end of the sentence that stays there. */
  const roomFrom = (area: DOMRect): number =>
    keyed && says.current
      ? area.top + says.current.getBoundingClientRect().height
      : area.top;

  /** The part of the frame in sight, by the frame's own pixels: the page may
   * have scrolled some of it away. */
  const inSight = (el: HTMLElement): { top: number; height: number } => {
    const area = scrollingArea(el)?.getBoundingClientRect();
    const lies = el.getBoundingClientRect();
    const top = Math.max(
      0,
      area ? roomFrom(area) - lies.top - el.clientTop : 0,
    );
    const bottom = Math.min(
      el.clientHeight,
      area && area.height > 0
        ? area.bottom - lies.top - el.clientTop
        : el.clientHeight,
    );
    return { top, height: bottom - top };
  };

  /** Brings the part the keyboard stands on wholly in sight, moving no more
   * than it takes: the page, where the frame lies partly out of it, and the
   * picture in the frame. Of one larger than the frame its beginning. */
  const standInSight = () => {
    const el = frame.current;
    const stands = atOf(drawn, stand);
    if (!el || !stands || el.clientHeight === 0) return;
    const needs = () => {
      const lies = inFrame(stands);
      const part = inSight(el);
      const by = (from: number, long: number, low: number, seen: number) => {
        const before = from - AROUND - low;
        const after = from + long + AROUND - low - seen;
        return before < 0 || long + 2 * AROUND > seen
          ? before
          : Math.max(0, after);
      };
      return {
        x: by(lies.x, lies.width, 0, el.clientWidth),
        y: by(lies.y, lies.height, part.top, part.height),
        hidden: part.height < el.clientHeight,
      };
    };
    const area = scrollingArea(el);
    if (area && needs().y && needs().hidden) {
      const seen = area.getBoundingClientRect();
      const was = el.getBoundingClientRect();
      const from = was.top - roomFrom(seen);
      area.scrollTop +=
        from < 0 ? from : Math.min(from, was.bottom - seen.bottom);
    }
    const { x, y } = needs();
    if (!x && !y) return;
    el.scrollLeft += x;
    el.scrollTop += y;
    // The field open at that very part stays on the screen; else it goes along
    // with its box.
    const was = open && standsAt === at ? lies.current : null;
    onScroll();
    if (!was) return;
    lies.current = was;
    placing.current.stay("again");
  };

  /** Moves the picture as little as has the box `at` in sight, or the state with
   * that middle, with room for its circle and the boxes beside it to begin. */
  const partInSight = (at: DrawnAt) => {
    const el = frame.current;
    if (!el || el.clientWidth === 0 || el.clientHeight === 0) return;
    const { x, y, width, height } = inFrame(at);
    const part = inSight(el);
    const by = (is: number, half: number, low: number, seen: number) => {
      const room = Math.min(half || BESIDE_STATE, seen / 2);
      return Math.max(low + room, Math.min(is, low + seen - room)) - is;
    };
    const [dx, dy] = [
      by(x + width / 2, width / 2, 0, el.clientWidth),
      by(y + height / 2, height / 2, part.top, Math.max(part.height, 0)),
    ];
    if (dx || dy)
      lay(now.current.x + dx, now.current.y + dy, now.current.scale);
  };

  /** The "+" at the chosen circle, in the frame: the field doesn't cover it. */
  const marksOfChosen = (): Rect[] => {
    const circle = circleOf(drawn, chosen);
    if (!circle || takes !== "all" || !onAdd) return [];
    const { scale, x, y } = now.current;
    const signs = signsOf(drawn).map(([, sign]) => sign);
    const plus = plusPlace(drawn, circle, scale, signs);
    const size = 2 * plus.r;
    return [
      {
        x: x + plus.x - plus.r,
        y: y + plus.y - plus.r,
        width: size,
        height: size,
      },
    ];
  };

  /** The field's box, and the field's and the frame's size: that of its part
   * in sight, unless that's too low for a field. */
  const sizes = () => {
    const el = frame.current;
    const card = box.current;
    const state = circleOf(drawn, chosen);
    const at = state ? circleWithName(state) : atOf(drawn, chosen);
    if (!el || !card || !at) return null;
    // The scroll bar's room isn't the field's.
    if (el.clientWidth > 2 * EDGE)
      card.style.maxWidth = `${el.clientWidth - 2 * EDGE}px`;
    // What scrolls in the field counts with all it holds.
    const inner = card.querySelector<HTMLElement>("[data-field-body]");
    const part = inSight(el);
    const seen =
      part.height >= Math.min(LEAST_SEEN, el.clientHeight)
        ? part
        : { top: 0, height: el.clientHeight };
    const lies = inFrame(at);
    return {
      top: seen.top,
      box: { ...lies, y: lies.y - seen.top },
      field: {
        width: card.offsetWidth,
        height:
          card.offsetHeight +
          (inner ? inner.scrollHeight - inner.clientHeight : 0),
      },
      frame: { width: el.clientWidth, height: seen.height },
    };
  };

  /** What is seen with the chosen part, in the frame, the nearest first: what
   * leads straight out of it, or was just added with it (`must`), then what
   * stands around it. */
  const belonging = (): { must: Rect[]; all: Rect[] } => {
    const { direct, after } = leadsOutOf(drawn, chosen);
    const isNew = added?.drawn === drawn;
    const must = [
      ...marksOfChosen(),
      ...(isNew ? added.parts.slice(1).map(({ at }) => at) : direct).map(
        inFrame,
      ),
    ];
    return {
      must,
      all: [...must, ...(isNew ? [...direct, ...after] : after).map(inFrame)],
    };
  };

  /** Makes the picture as much smaller as shows all that leads straight out
   * of the chosen part, or was added with it, beside its field, around that
   * part. */
  const makeSmaller = () => {
    const at = atOf(drawn, chosen);
    const was = now.current;
    if (!at || !frame.current?.clientWidth || was.scale <= LEAST_READ) return;
    const [x, y] = [at.x + at.width / 2, at.y + at.height / 2];
    /** The picture at `scale`, the middle of the part where it is. */
    const viewAt = (scale: number): View => ({
      ...was,
      scale,
      x: was.x + x * (was.scale - scale),
      y: was.y + y * (was.scale - scale),
    });
    const showsAll = (scale: number): boolean => {
      now.current = viewAt(scale);
      const asked = sizes();
      const belongs = belonging().must.map((r) => ({
        ...r,
        y: r.y - (asked?.top ?? 0),
      }));
      now.current = was;
      return (
        !asked ||
        placeField({ ...asked, stays: "whole", belongs }).shows >=
          belongs.length
      );
    };
    let { scale } = was;
    while (scale > LEAST_READ && !showsAll(scale))
      scale = Math.max(LEAST_READ, scale / 1.05);
    if (scale === was.scale) return;
    fitted.current = false;
    fittedAt.current = null;
    const next = viewAt(scale);
    lay(next.x, next.y, scale);
  };

  /** The field lies there now, in the part of the frame in sight that begins
   * at `from`, once the picture moved by `dx`, `dy`. */
  const putField = (
    next: Pick<Placed, "left" | "top" | "maxHeight">,
    { box, field, frame }: Pick<Asked, "box" | "field" | "frame">,
    from: number,
    { dx, dy }: { dx: number; dy: number },
  ) => {
    const { left, maxHeight } = next;
    const top = next.top + from;
    if (!narrow) {
      const height = Math.min(field.height, maxHeight);
      const rect = { x: left, y: next.top, width: field.width, height };
      const there = { ...box, x: box.x + dx, y: box.y + dy };
      const clear = isClear(rect, there, frame);
      lies.current = { left, top, height, clear, boxTop: there.y + from };
    }
    setPlaced((was) =>
      was && was.left === left && was.top === top && was.maxHeight === maxHeight
        ? was
        : { left, top, maxHeight },
    );
  };

  /** Leaves the field where it lies on the screen, once its part was drawn
   * `again`, is an`other` one by what was pressed in the field, or was just
   * `added` in it; the picture moves no more than has that part in sight
   * beside it, or else the box that came `back`. False where the frame has no
   * room for that. */
  const stay = (as: "again" | "other" | "added" | "back"): boolean => {
    const asked = sizes();
    const was = lies.current;
    if (!asked || !was || narrow) return false;
    const { top: from, ...sized } = asked;
    const along = as === "added" ? (added?.parts.slice(1) ?? []) : [];
    const back = as === "back" && moved?.first ? inFrame(moved.first.to) : null;
    const next = stayPut({
      ...sized,
      ...(back && { box: { ...back, y: back.y - from } }),
      lies: { x: was.left, y: was.top - from, height: was.height },
      belongs:
        as === "again" || back
          ? []
          : [...marksOfChosen(), ...along.map(({ at }) => inFrame(at))].map(
              (one) => ({ ...one, y: one.y - from }),
            ),
      clears: as !== "again" || was.clear,
    });
    if (!next) return as === "back" && stay("again");
    const { box, field } = sized;
    high.current = field.height;
    // Beside a box that isn't its own it stays as where somebody put it.
    spots.current.field = back ? undefined : next.spot;
    if (pinned.current || back)
      pinned.current = {
        x: next.left - box.x - next.dx,
        y: next.top - box.y - next.dy,
        ...(next.maxHeight < field.height && { high: next.maxHeight }),
      };
    putField(next, sized, from, next);
    if (next.dx || next.dy) {
      fitted.current = false;
      const { x, y, scale } = now.current;
      lay(x + next.dx, y + next.dy, scale);
    }
    return true;
  };

  /** Puts the field at its box, where it has room; `bring`: a box out of
   * sight comes in, `makeRoom`: one without room for the field gets some;
   * `anew`: what leads out of the box, or was added with it, is in sight with
   * it, as far as there is room beside the field; `smaller`: the picture gets
   * smaller for that, down to `LEAST_READ`; `rests`: its corner stays where it
   * comes to lie, also once the field gets lower. Else nothing moves for it. */
  const place = (
    stays: Stays,
    {
      bring = false,
      makeRoom = false,
      anew = false,
      smaller = false,
      rests = false,
    } = {},
  ) => {
    // Its own box isn't drawn yet, which it stays where it is for.
    if (waits && !narrow && stays !== "some") return;
    if (smaller && !narrow) makeSmaller();
    const asked = sizes();
    if (!asked) return;
    const { top: from, ...sized } = asked;
    // What comes into the field once it lies there, the answer to a change
    // above all, takes its room from the rest of it: grown, it would move up
    // under the pointer that is just pressing something in it.
    const by = sized.field.height - high.current;
    const higher = !narrow && stays !== "whole" && by > 0 && by <= ANSWER;
    // By a single pixel only the browser's rounding: held to its height for
    // that, it would get higher and lower at every drawing.
    const grown = higher && by > 1;
    if (higher) sized.field = { ...sized.field, height: high.current };
    else if (!narrow && (stays === "whole" || by > 0))
      high.current = sized.field.height;
    const within = <P extends Pick<Placed, "top" | "maxHeight">>(
      next: P,
      side?: Spot["side"],
    ): P =>
      grown
        ? {
            ...next,
            maxHeight: Math.min(
              next.maxHeight,
              side === "above"
                ? high.current
                : sized.frame.height - EDGE - next.top,
            ),
          }
        : next;
    const put = (
      next: Pick<Placed, "left" | "top" | "maxHeight">,
      { dx, dy } = { dx: 0, dy: 0 },
    ) => putField(next, sized, from, { dx, dy });
    if (pinned.current && !narrow) {
      const { box, field, frame } = sized;
      const next = placePinned(box, pinned.current, field, frame);
      const height = Math.min(field.height, next.maxHeight);
      const rect = { x: next.left, y: next.top, width: field.width, height };
      if (!makeRoom || !hides(rect, box, frame)) {
        put(within(next));
        return;
      }
      pinned.current = null;
    }
    const next = placeField({
      ...sized,
      stays,
      bring,
      makeRoom,
      belongs:
        anew && !narrow
          ? belonging().all.map((r) => ({ ...r, y: r.y - from }))
          : undefined,
      spot: narrow ? spots.current.line : spots.current.field,
      parts: () =>
        partsOf(drawn, chosen, narrow).map((part) => {
          const lies = inFrame(part);
          return { ...part, ...lies, y: lies.y - from };
        }),
    });
    if (narrow) spots.current.line = next.spot;
    else
      // Not while the browser has the picture elsewhere for a moment, as in a
      // frame that just got another height.
      spots.current.field =
        rests && Math.abs((lies.current?.boxTop ?? 0) - sized.box.y - from) < 1
          ? restingAt(next.spot, sized.box, next.top)
          : next.spot;
    put(within(next, next.spot.side), next);
    if (next.dx || next.dy) {
      fitted.current = false;
      const { x, y, scale } = now.current;
      lay(x + next.dx, y + next.dy, scale);
    }
  };
  /** Brings the frame in sight where too little of it is for the field: the
   * page scrolls, and the picture stays where the person sees it. */
  const bringIn = () => {
    const el = frame.current;
    const area = el && scrollingArea(el);
    if (!el || !area) return;
    if (inSight(el).height >= Math.min(LEAST_SEEN, el.clientHeight)) return;
    const seen = area.getBoundingClientRect();
    const was = el.getBoundingClientRect();
    if (was.top < seen.top || was.height >= seen.height)
      area.scrollTop += was.top - seen.top;
    else area.scrollTop += was.bottom - seen.bottom;
    const by = was.top - el.getBoundingClientRect().top;
    if (!by) return;
    fitted.current = false;
    const { x, y, scale } = now.current;
    lay(x, y + by, scale);
  };
  placing.current = { place, stay, bringIn };

  // What stands above the frame changes its height or comes and goes (the
  // app's own notices do; the page's sentences keep theirs, `OneOf`): the
  // page scrolls by that, and what it can't scroll the picture and the field
  // move in their frame, so both stay where they are on the screen. Without
  // a field open such a notice pushes the diagram down, so that it is seen.
  // In a window of another width every text is another one's height.
  const above = useRef<{
    top: number;
    scrolled: number;
    wide: number;
    high: number;
  } | null>(null);
  staying.current = () => {
    const el = frame.current;
    const area = el && scrollingArea(el);
    if (!el || !area) return;
    const { scrollTop: scrolled, clientWidth: wide } = area;
    const was = above.current;
    const top = el.getBoundingClientRect().top + scrolled;
    // Not its inner height, which a scroll bar that comes or goes changes.
    const high = el.offsetHeight;
    above.current = { top, scrolled, wide, high };
    if (!open || !was || was.wide !== wide) return;
    // A page that got lower the browser may have scrolled back already.
    const isAtEnd = scrolled + area.clientHeight >= area.scrollHeight - 1;
    const back = isAtEnd ? Math.max(0, was.scrolled - scrolled) : 0;
    const by = top - was.top + back;
    if (!by && was.high === high) return;
    area.scrollTop += by;
    above.current.scrolled = area.scrollTop;
    const left = by - (area.scrollTop - scrolled);
    const { x, y, scale } = now.current;
    if (Math.abs(left) < 1) {
      // In a frame of another height it needs other room around it: with the
      // old one the browser scrolls it less far.
      if (was.high !== high) lay(x, y, scale);
      return;
    }
    fitted.current = false;
    lay(x, y - left, scale);
    if (lies.current)
      lies.current = {
        ...lies.current,
        top: lies.current.top - left,
        boxTop: lies.current.boxTop - left,
      };
    setPlaced((was) => was && { ...was, top: was.top - left });
  };
  /** Has the frame reach down to the window's bottom, now, not with the next
   * drawing: what follows measures it. Whether it got another height. */
  const reach = (el: HTMLElement): boolean => {
    const height = heightToBottom(el);
    if (height === null || el.style.maxHeight === `${height}px`) return false;
    setMaxHeight(height);
    el.style.maxHeight = el.style.minHeight = `${height}px`;
    return true;
  };
  reaching.current = reach;
  // First of all: what follows measures where the frame is, and how high.
  useLayoutEffect(() => {
    staying.current();
    const el = frame.current;
    const lay = settled.current;
    // A change of the window's size `adapt` sees to, with all it brings.
    const isSameWindow =
      lay?.stage === stage &&
      lay.page === window.innerWidth &&
      lay.tall === window.innerHeight;
    if (!el || !open || !isSameWindow) return;
    // With a lower frame the page may scroll less far.
    if (reach(el)) staying.current();
  });

  // A new picture: another workflow's is fitted, the same one's stays where
  // it is, the box one changed at its place on the screen.
  const shown = useRef<{ drawn: Drawn; of: string } | null>(null);
  useLayoutEffect(() => {
    const was = shown.current;
    shown.current = { drawn, of };
    if (was?.drawn === drawn && was.of === of) return;
    way.current.clear();
    if (!was || was.of !== of) {
      sizing.current.start();
      return;
    }
    fitted.current = false;
    cameBack.current = false;
    const el = frame.current;
    const middle = {
      x: (el?.clientWidth ?? 0) / 2,
      y: (el?.clientHeight ?? 0) / 2,
    };
    const far = ({ from }: Moved) => {
      const at = inFrame(from);
      return Math.hypot(
        at.x + at.width / 2 - middle.x,
        at.y + at.height / 2 - middle.y,
      );
    };
    const pair =
      moved?.first ??
      moved?.all.reduce<Moved | null>(
        (best, one) => (!best || far(one) < far(best) ? one : best),
        null,
      );
    const { scale } = now.current;
    const then = pair?.laid ?? now.current;
    lay(
      then.x + (pair ? pair.from.x * then.scale - pair.to.x * scale : 0),
      then.y + (pair ? pair.from.y * then.scale - pair.to.y * scale : 0),
      scale,
    );
    if (pair?.laid || (pair?.gone && !open)) partInSight(pair.to);
    // The field stays on the screen, and the picture doesn't go to its part.
    if (pair?.laid && lies.current) lies.current.clear = false;
    // Only a new picture moves it.
  }, [drawn, of]);

  // The frame's height down to the window's bottom, and the fit to its
  // width, follow the window: its size, and the page's content above the
  // frame, which may change its height.
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    // A scroll bar that comes or goes changes the frame's inner width but
    // not its outer one: only the latter refits, so the two never chase
    // each other.
    let outerWidth: number | null = null;
    /** `late`: the other half of a change of the window's size didn't come. */
    const adapt = (late: boolean) => {
      const was = settled.current;
      const told = was !== null && was.stage !== stageNow.current;
      const laidOut =
        was !== null &&
        was.page !== window.innerWidth &&
        was.pixels !== window.devicePixelRatio;
      if (!late && (told ? was.page === window.innerWidth : laidOut)) {
        waiting.current ??= setTimeout(() => adapt(true), TOGETHER);
        return;
      }
      if (waiting.current !== null) clearTimeout(waiting.current);
      waiting.current = null;
      staying.current();
      if (reaching.current(el) && !told) staying.current();
      const outer = el.getBoundingClientRect().width;
      if (told) sizing.current.restage(was);
      else if (outer !== outerWidth) {
        way.current.clear();
        if (outerWidth === null && (fitted.current || cameBack.current))
          sizing.current.start();
        else if (fitted.current) sizing.current.refit();
      }
      outerWidth = outer;
      settled.current = {
        stage: stageNow.current,
        page: window.innerWidth,
        tall: window.innerHeight,
        pixels: window.devicePixelRatio,
        frame: { width: el.clientWidth, height: el.clientHeight },
      };
      if (told) placing.current.place("least", { makeRoom: true, anew: true });
      else if (
        // What stands above the frame made it higher or lower.
        was === null ||
        was.page !== window.innerWidth ||
        was.tall !== window.innerHeight ||
        was.frame.height === el.clientHeight ||
        !placing.current.stay("again")
      )
        placing.current.place("least");
    };
    const follow = () => adapt(false);
    // Drawn before one sees the frame at its new place.
    const followNow = () => flushSync(follow);
    following.current = follow;
    follow();
    window.addEventListener("resize", follow);
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(followNow);
    const area = scrollingArea(el);
    observer?.observe(el);
    if (area) observer?.observe(area);
    // What the page holds, which grows with a notice above the frame.
    if (area?.firstElementChild) observer?.observe(area.firstElementChild);
    return () => {
      window.removeEventListener("resize", follow);
      observer?.disconnect();
      if (waiting.current !== null) clearTimeout(waiting.current);
      waiting.current = null;
    };
  }, [fit]);
  useLayoutEffect(() => {
    if (stageNow.current === stage) return;
    stageNow.current = stage;
    following.current();
  }, [stage]);

  // The field opens, at another box, or a part of it does: it looks for its
  // place, and the box one clicked stays under the pointer. One opened from
  // the list may lie out of sight and comes in.
  const at = chosen
    ? `${chosen.kind} ${chosen.kind === "box" ? chosen.k : chosen.id}`
    : "";
  const lastAt = useRef<{
    at: string;
    drawn: Drawn;
    narrow: boolean;
    goesOn: number;
    added: AddedBranch | null;
  } | null>(null);
  useLayoutEffect(() => {
    way.current.clear();
    if (!open) {
      lastAt.current = null;
      spots.current = {};
      pinned.current = null;
      lies.current = null;
      setPlaced(null);
      return;
    }
    const was = lastAt.current;
    lastAt.current = { at, drawn, narrow, goesOn, added };
    if (waits && !narrow) return;
    // One place decides it for every change and every button of the field: it
    // stays on the screen, and so does the picture where its part is in sight.
    const isDrawn = was !== null && was.drawn !== drawn;
    const goes = was !== null && was.goesOn !== goesOn;
    const isAdded = was !== null && added !== null && was.added !== added;
    const isOther = goes || isAdded;
    const isBack = isDrawn && moved?.first?.laid;
    const changed = isAdded ? "added" : goes ? "other" : "again";
    if (
      (isDrawn || isOther) &&
      !was.narrow &&
      placing.current.stay(isBack ? "back" : changed)
    )
      return;
    // Back where it was once a target is chosen.
    if (was && !isOther && (isDrawn || (was.narrow && !narrow))) {
      placing.current.place("least");
      return;
    }
    const anew = isOther || was?.at !== at;
    if (anew) {
      spots.current = {};
      pinned.current = null;
    }
    if (narrow) spots.current.line = undefined;
    placing.current.bringIn();
    placing.current.place("whole", {
      bring: bring && anew,
      anew,
      // The size the person has it at stays with what they do in the field.
      smaller: anew && !isOther,
    });
  }, [open, at, drawn, opened, narrow, bring, goesOn, waits, added]);

  // The part the keyboard stands on is in sight as it moves on, as the
  // picture is drawn anew, and in a frame or a picture of another size; the
  // person may still move the picture elsewhere.
  const standsAt = stand
    ? `${stand.kind} ${stand.kind === "box" ? stand.k : stand.id}`
    : "";
  useLayoutEffect(() => {
    if (keyed) standInSight();
  }, [keyed, standsAt, drawn, view.scale, maxHeight, fits]);

  // Browsers but Safari's older ones do the same by themselves, by any
  // element they choose: the two would add up.
  useLayoutEffect(() => {
    const area = open && frame.current && scrollingArea(frame.current);
    if (!area) return;
    area.style.setProperty("overflow-anchor", "none");
    const noteScroll = () => {
      if (above.current) above.current.scrolled = area.scrollTop;
    };
    area.addEventListener("scroll", noteScroll, { passive: true });
    return () => {
      area.removeEventListener("scroll", noteScroll);
      area.style.removeProperty("overflow-anchor");
    };
  }, [open]);

  // The field's own size changes: an answer comes, a row of it opens.
  useEffect(() => {
    const card = box.current;
    if (!open || !card || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() =>
      flushSync(() => placing.current.place("least", { rests: true })),
    );
    observer.observe(card);
    for (const part of card.querySelectorAll("[data-field-content]"))
      observer.observe(part);
    return () => observer.disconnect();
  }, [open, at]);

  /** Scales to `next`, keeping `point` of the picture at `at` in the frame,
   * or as near to it as what is chosen stays in sight: without one what lies
   * there now, without a place what is chosen, else the middle's. Made
   * smaller the picture stops at its own edges, but not while fingers are on
   * it (`fingers`); made larger it never leaves more free beside them than
   * there was. */
  const zoomTo = useCallback(
    (next: number, at?: Point, point?: Point, fingers = false) => {
      fitted.current = false;
      fittedAt.current = null;
      way.current.clear();
      const el = frame.current;
      const { scale: from, x: left, y: top } = now.current;
      const to = clamp(next);
      if (!at && sizing.current.keep(to)) return;
      const { x, y } = at ?? {
        x: (el?.clientWidth ?? 0) / 2,
        y: (el?.clientHeight ?? 0) / 2,
      };
      const kept = point ?? { x: (x - left) / from, y: (y - top) / from };
      const corner = { x: x - kept.x * to, y: y - kept.y * to };
      const held = sizing.current.hold(corner, to);
      lay(held.x, held.y, to, !open && !fingers && to < from);
      placing.current.place("some");
    },
    [lay, open],
  );
  /** Made smaller, the picture comes to rest at its own edges once the
   * fingers leave it; made larger it stays where they left it. */
  const settle = useCallback(() => {
    if (open || fitted.current) return;
    const { x, y, scale } = now.current;
    lay(x, y, scale, true);
  }, [lay, open]);

  // Ctrl or ⌘ with the wheel, and a pinch (Chromium and Firefox send it
  // as a wheel with Ctrl, WebKit as a gesture), make it larger or smaller.
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    /** Where the pointer is in the frame. */
    const inside = (event: Pointed): Point => {
      const seen = el.getBoundingClientRect();
      return {
        x: event.clientX - seen.left - el.clientLeft,
        y: event.clientY - seen.top - el.clientTop,
      };
    };
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      zoomTo(now.current.scale * Math.exp(-event.deltaY / 200), inside(event));
    };
    const start = (event: Event) => {
      event.preventDefault();
      const at = inside(event as Gesture);
      const { scale, x, y } = now.current;
      pinched.current = {
        scale,
        point: { x: (at.x - x) / scale, y: (at.y - y) / scale },
      };
    };
    const change = (event: Event) => {
      event.preventDefault();
      const from = pinched.current;
      if (!from) return;
      const gesture = event as Gesture;
      zoomTo(from.scale * gesture.scale, inside(gesture), from.point, true);
    };
    const end = (event: Event) => {
      event.preventDefault();
      const smaller = now.current.scale < (pinched.current?.scale ?? 0);
      pinched.current = null;
      if (smaller) settle();
    };
    el.addEventListener("wheel", wheel, { passive: false });
    el.addEventListener("gesturestart", start);
    el.addEventListener("gesturechange", change);
    el.addEventListener("gestureend", end);
    return () => {
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("gesturestart", start);
      el.removeEventListener("gesturechange", change);
      el.removeEventListener("gestureend", end);
    };
  }, [zoomTo, settle]);

  /** Scales by `factor` around the part the keyboard stands on where none is
   * chosen. */
  const zoomBy = (factor: number) => {
    const el = frame.current;
    const at = keyed && !chosen && atOf(drawn, stand);
    if (!el || !at) return zoomTo(now.current.scale * factor);
    const lies = inFrame(at);
    const within = (x: number, long: number) => Math.max(0, Math.min(x, long));
    zoomTo(now.current.scale * factor, {
      x: within(lies.x + lies.width / 2, el.clientWidth),
      y: within(lies.y + lies.height / 2, el.clientHeight),
    });
  };

  /** A key was pressed for the picture: from now on it is the keyboard's,
   * and the pointer lying over it means nothing until it moves. */
  const takenByKeys = () => {
    delete frame.current?.dataset.pressed;
    setKeyed(true);
    setSeeks(false);
    keysTakeOver();
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    const el = frame.current;
    if (!el || event.metaKey || event.ctrlKey || event.altKey) return;
    // After a press beside every part, and while the pointer is on another
    // one, the part one stands on has no mark.
    const marked =
      (keyed && !pointed) ||
      samePart(pointed, stand) ||
      samePart(chosen, stand);
    if (onKey?.(event, marked)) {
      takenByKeys();
      event.preventDefault();
      return;
    }
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [-MOVE, 0],
      ArrowRight: [MOVE, 0],
      ArrowUp: [0, -MOVE],
      ArrowDown: [0, MOVE],
    };
    if (event.key in moves && (event.shiftKey || !onKey)) {
      const [dx, dy] = moves[event.key];
      el.scrollLeft += dx;
      el.scrollTop += dy;
    } else if (event.key === "+" || event.key === "=") {
      zoomBy(STEP);
    } else if (event.key === "-" || event.key === "_") {
      zoomBy(1 / STEP);
    } else if (event.key === "0") {
      fitAgain();
      setFits((n) => n + 1);
      placing.current.place("least");
    } else {
      return;
    }
    takenByKeys();
    event.preventDefault();
  };

  /** The frame was scrolled, by hand or by the page: the picture's corner
   * is where that left it, and the field goes along. */
  const onScroll = () => {
    const el = frame.current;
    if (!el) return;
    const { room } = now.current;
    const x = room.left - el.scrollLeft;
    const y = room.top - el.scrollTop;
    if (x === now.current.x && y === now.current.y) return;
    // A page laid out anew scrolls the frame by itself: `adapt` follows.
    if (settled.current && settled.current.page !== window.innerWidth) return;
    if (Math.abs(x - now.current.x) > 1 || Math.abs(y - now.current.y) > 1)
      way.current.clear();
    now.current = { ...now.current, x, y, scroll: undefined };
    placing.current.place("some");
    point();
  };

  /** What a press on the frame itself is on. A scroll bar macOS lays over the
   * picture, for a while after it scrolled, has the browser give every press
   * there to the frame: it is on the "+", the box or the circle one sees. */
  const underBar = (el: HTMLElement, press: React.PointerEvent): Element => {
    const { clientX: x, clientY: y } = press;
    for (const plus of el.querySelectorAll("[data-add-exit]")) {
      const lies = plus.getBoundingClientRect();
      if (x >= lies.left && x < lies.right && y >= lies.top && y < lies.bottom)
        return plus;
    }
    const part = partThere(press);
    const mark =
      part?.kind === "box"
        ? `[data-box="${part.k}"]`
        : part?.kind === "circle" && `[data-state="${part.id}"]`;
    return (mark && el.querySelector(mark)) || el;
  };

  /** What `target` is a place of: a box, a circle or neither. */
  const pickAt = (target: EventTarget | null) => {
    if (target instanceof HTMLElement && target.dataset.addExit !== undefined)
      return target.click();
    if (!onPick || !(target instanceof Element)) return;
    const place = target
      .closest("[data-missing]")
      ?.getAttribute("data-missing");
    const missing = drawn?.missing.find(({ k }) => String(k) === place);
    if (missing) return onMissing?.(missing);
    const marked = target.closest("[data-box],[data-state]");
    const k = marked?.getAttribute("data-box");
    const id = marked?.getAttribute("data-state");
    if (k != null) onPick({ kind: "box", k: Number(k) });
    else if (id != null) onPick({ kind: "circle", id: Number(id) });
    else onPick(null);
  };

  const { scale, room } = view;
  const percent = Math.round(scale * 100);
  const button =
    "shrink-0 whitespace-nowrap px-2 py-0.5 rounded border border-line text-sm hover:bg-wash";
  return (
    <div className="space-y-2">
      <div
        data-picture-bar=""
        className="flex flex-wrap items-center gap-x-2 gap-y-1 px-1"
      >
        <button
          type="button"
          className={button}
          onClick={() => zoomTo(scale / STEP)}
          aria-label={t("settings.workflow.picture.smaller")}
          title={t("settings.workflow.picture.smaller")}
        >
          −
        </button>
        <span className="w-12 shrink-0 whitespace-nowrap text-center text-xs text-ink-3 tabular-nums">
          {t("settings.workflow.picture.percent", { percent })}
        </span>
        <button
          type="button"
          className={button}
          onClick={() => zoomTo(scale * STEP)}
          aria-label={t("settings.workflow.picture.larger")}
          title={t("settings.workflow.picture.larger")}
        >
          +
        </button>
        <button
          type="button"
          className={button}
          onClick={() => {
            fitAgain();
            placing.current.place("least");
          }}
        >
          {t("settings.workflow.picture.fit")}
        </button>
        <div
          data-help=""
          className="min-w-0 flex-1 basis-64 text-xs text-ink-3"
        >
          {/* One place for both, so that the picture stays where it is. */}
          <OneOf shown={keyed && keys ? 1 : 0}>
            <span>
              {t("settings.workflow.picture.help", {
                ctrl: formatWindowKeys("ctrl", os, t),
              })}
            </span>
            <span id={`${saysId}keys`} data-testid="workflow-keys">
              {keys}
            </span>
          </OneOf>
        </div>
      </div>
      {sentence && (
        // Two lines at least, which nearly every sentence fits into, so that
        // the picture stays where it is as one goes on.
        <p
          ref={says}
          id={`${saysId}stand`}
          aria-live="polite"
          aria-atomic="true"
          data-testid="workflow-stand"
          className={`min-h-[2lh] px-1 text-sm break-words text-ink ${keyed ? "sticky top-0 z-30 bg-background" : "relative"}`}
        >
          {sentence}
          {doing && <span className="sr-only"> {doing}</span>}
        </p>
      )}
      <div className="relative">
        <div
          ref={frame}
          tabIndex={0}
          // Its own keys work in it, the arrows above all: a screen reader
          // that would read on with them hands them over.
          role="application"
          aria-describedby={
            sentence ? `${saysId}stand ${saysId}keys` : undefined
          }
          // The diagram reads from left to right in every language.
          dir="ltr"
          aria-label={label}
          data-testid="workflow-picture"
          style={
            {
              // Beside the picture lie the heads of what recedes.
              "--aside": asideAt(scale),
              ...(maxHeight !== null && { maxHeight, minHeight: maxHeight }),
            } as React.CSSProperties
          }
          className="group overflow-auto [scrollbar-gutter:stable] border border-line rounded cursor-grab active:cursor-grabbing focus:outline-none not-data-pressed:focus-visible:ring-2 focus-visible:ring-logo-primary"
          onKeyDown={onKeyDown}
          onFocus={(event) =>
            setKeyed(event.currentTarget.dataset.pressed === undefined)
          }
          onBlur={(event) => {
            delete event.currentTarget.dataset.pressed;
            setKeyed(false);
            setSeeks(false);
          }}
          onScroll={onScroll}
          // A press the browser handles itself has WebKit scroll the frame
          // towards the pointer once that leaves it, against the drag. So the
          // frame takes the focus here, without the ring that a focus given by
          // a script shows; its scroll bars stay the browser's.
          onMouseDown={(event) => {
            const el = frame.current;
            if (!el || event.button !== 0 || onScrollBar(el, event)) return;
            event.preventDefault();
            el.focus({ preventScroll: true });
            el.dataset.pressed = "";
            setKeyed(false);
            setSeeks(false);
          }}
          onPointerDown={(event) => {
            const el = frame.current;
            if (!el || event.button !== 0 || onScrollBar(el, event)) return;
            drag.current = {
              x: event.clientX,
              y: event.clientY,
              left: el.scrollLeft,
              top: el.scrollTop,
              target: event.target === el ? underBar(el, event) : event.target,
              moved: false,
            };
            pointerPresses();
            el.setPointerCapture?.(event.pointerId);
          }}
          onPointerMove={(event) => {
            const el = frame.current;
            const from = drag.current;
            if (el && from) {
              const dx = event.clientX - from.x;
              const dy = event.clientY - from.y;
              if (Math.abs(dx) + Math.abs(dy) > DRAG) from.moved = true;
              if (from.moved) {
                el.scrollLeft = from.left - dx;
                el.scrollTop = from.top - dy;
              }
            }
            pointAt(event);
          }}
          onPointerOver={pointAt}
          onPointerLeave={pointerLeaves}
          onPointerUp={(event) => {
            const from = drag.current;
            drag.current = null;
            point();
            if (!from || from.moved) return;
            const far =
              Math.abs(event.clientX - from.x) +
              Math.abs(event.clientY - from.y);
            if (far <= DRAG) pickAt(from.target);
          }}
          onPointerCancel={() => {
            drag.current = null;
          }}
        >
          <div
            aria-hidden="true"
            className="relative select-none"
            style={{
              boxSizing: "content-box",
              width: width * scale,
              height: height * scale,
              paddingLeft: room.left,
              paddingTop: room.top,
              paddingRight: room.right,
              paddingBottom: room.bottom,
            }}
          >
            <div
              data-testid="workflow-svg"
              ref={drawing}
              className="w-full h-full [&>svg]:w-full [&>svg]:h-full [&>svg]:block"
              // The drawer escapes every text it writes (`draw.ts`, `esc`).
              dangerouslySetInnerHTML={{ __html: svg }}
            />
            <div
              className="absolute"
              style={{ left: room.left, top: room.top }}
            >
              <AsideHeads drawn={drawn} ids={headIds} />
              <PictureMarks
                drawn={drawn}
                scale={scale}
                takes={takes}
                chosen={chosen}
                stopped={stopped}
                stand={framed}
              />
            </div>
          </div>
          <AddExitMark
            drawn={drawn}
            scale={scale}
            from={{ left: room.left, up: height * scale + room.bottom }}
            takes={takes}
            at={[pointed, chosen, framed]}
            onAdd={onAdd}
          />
        </div>
        {open && (
          <div
            ref={box}
            className={`absolute z-20 flex flex-col ${narrow ? "w-max" : "w-[24rem]"}`}
            style={{
              left: (placed?.left ?? EDGE) + 1,
              top: (placed?.top ?? EDGE) + 1,
              maxHeight: placed?.maxHeight,
              // Not hidden: it may take the focus before it has its place.
              opacity: placed ? undefined : 0,
            }}
            // By its title the person puts it where they want it; there it
            // stays beside its box.
            onPointerDown={(event) => {
              const on = event.target as Element;
              if (event.button !== 0 || !placed || narrow) return;
              if (!on.closest("[data-field-title]") || on.closest("button"))
                return;
              move.current = {
                x: event.clientX - placed.left,
                y: event.clientY - placed.top,
              };
              event.currentTarget.setPointerCapture?.(event.pointerId);
              event.preventDefault();
            }}
            onPointerMove={(event) => {
              const from = move.current;
              const asked = from && sizes();
              if (!from || !asked) return;
              const { left, top } = placePinned(
                { x: 0, y: 0, width: 0, height: 0 },
                { x: event.clientX - from.x, y: event.clientY - from.y },
                asked.field,
                asked.frame,
              );
              pinned.current = {
                x: left - asked.box.x,
                y: top - asked.box.y,
              };
              place("some");
            }}
            onPointerUp={() => {
              move.current = null;
            }}
            onPointerCancel={() => {
              move.current = null;
            }}
          >
            {field}
          </div>
        )}
      </div>
    </div>
  );
};
