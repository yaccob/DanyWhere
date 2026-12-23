import React, { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

/** How far the picture can be made smaller and larger, and one step. */
const SMALLEST = 0.1;
const LARGEST = 4;
const STEP = 1.25;
/** How far an arrow key moves the picture, in pixels. */
const MOVE = 48;
/** The least height of the frame, so a short window still shows a part of
 * the picture to move about in, and the room kept under it, in pixels. */
const LEAST_HEIGHT = 240;
const BELOW = 16;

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

/** How high the frame may be: from its top down to the bottom of the area
 * that scrolls the page, as that area lies scrolled to its top, less a
 * margin; never less than `LEAST_HEIGHT`, never more than the area. */
const heightToBottom = (frame: HTMLElement): number | null => {
  const area = scrollingArea(frame);
  const areaHeight = area?.clientHeight ?? window.innerHeight;
  if (!(areaHeight > 0)) return null;
  const areaTop = area?.getBoundingClientRect().top ?? 0;
  const top =
    frame.getBoundingClientRect().top - areaTop + (area?.scrollTop ?? 0);
  const below = areaHeight - top - BELOW;
  return Math.round(
    Math.max(Math.min(LEAST_HEIGHT, areaHeight - BELOW), below),
  );
};

interface Props {
  /** The picture, as the drawer wrote it. */
  svg: string;
  width: number;
  height: number;
  /** What the picture shows, for a screen reader. */
  label: string;
  /** A click (not a drag) on a box or a circle, by the marks a picture
   * drawn with `ids` carries (`data-box`, `data-state`). */
  onPick?: (picked: { box?: number; state?: number }) => void;
}

const clamp = (scale: number) => Math.min(LARGEST, Math.max(SMALLEST, scale));

/**
 * DanyWhere: a large picture in a small window. It fills the width it is
 * given and reaches down to the window's bottom, and grows with the window.
 * It fits the width at first, and again as the frame's width changes until
 * the person zooms;
 * it is made larger and smaller with its buttons, with Ctrl (⌘ on macOS)
 * and the wheel, a pinch on the trackpad or + and −, and moved by dragging,
 * the wheel, the trackpad or the arrow keys; 0 fits it again. It stays an
 * SVG, so it stays sharp at every size.
 */
export const WorkflowPicture: React.FC<Props> = ({
  svg,
  width,
  height,
  label,
  onPick,
}) => {
  const { t } = useTranslation();
  const frame = useRef<HTMLDivElement>(null);
  const [scale, setScale] = useState<number | null>(null);
  const [maxHeight, setMaxHeight] = useState<number | null>(null);
  /** Whether the picture still fits the width as at first, so that it
   * follows the frame's width; zooming ends that, fitting again starts it. */
  const fitted = useRef(true);
  const drag = useRef<{
    x: number;
    y: number;
    left: number;
    top: number;
    target: EventTarget | null;
  } | null>(null);
  const gestureStart = useRef(1);

  const fitScale = useCallback(() => {
    const available = frame.current?.clientWidth ?? 0;
    return available > 0 ? clamp(Math.min(1, available / width)) : 1;
  }, [width]);

  const fit = useCallback(() => {
    fitted.current = true;
    setScale(fitScale());
  }, [fitScale]);

  useEffect(() => {
    fit();
  }, [fit, svg]);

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
    const follow = () => {
      const height = heightToBottom(el);
      if (height !== null) setMaxHeight(height);
      const outer = el.getBoundingClientRect().width;
      if (fitted.current && outer !== outerWidth) setScale(fitScale());
      outerWidth = outer;
    };
    follow();
    window.addEventListener("resize", follow);
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(follow);
    const area = scrollingArea(el);
    observer?.observe(el);
    if (area) observer?.observe(area);
    return () => {
      window.removeEventListener("resize", follow);
      observer?.disconnect();
    };
  }, [fitScale]);

  /** Scales to `next`, keeping the point at `x`, `y` of the frame in place. */
  const zoomTo = useCallback((next: number, x?: number, y?: number) => {
    fitted.current = false;
    const el = frame.current;
    setScale((before) => {
      const from = before ?? 1;
      const to = clamp(next);
      if (el) {
        const px = x ?? el.clientWidth / 2;
        const py = y ?? el.clientHeight / 2;
        const left = ((el.scrollLeft + px) / from) * to - px;
        const top = ((el.scrollTop + py) / from) * to - py;
        requestAnimationFrame(() => {
          el.scrollLeft = left;
          el.scrollTop = top;
        });
      }
      return to;
    });
  }, []);

  // Ctrl or ⌘ with the wheel, and a pinch (Chromium and Firefox send it
  // as a wheel with Ctrl, WebKit as a gesture), make it larger or smaller.
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      fitted.current = false;
      const box = el.getBoundingClientRect();
      setScale((before) => {
        const from = before ?? 1;
        const to = clamp(from * Math.exp(-event.deltaY / 200));
        const px = event.clientX - box.left;
        const py = event.clientY - box.top;
        const left = ((el.scrollLeft + px) / from) * to - px;
        const top = ((el.scrollTop + py) / from) * to - py;
        requestAnimationFrame(() => {
          el.scrollLeft = left;
          el.scrollTop = top;
        });
        return to;
      });
    };
    const start = (event: Event) => {
      event.preventDefault();
      setScale((before) => {
        gestureStart.current = before ?? 1;
        return before;
      });
    };
    const change = (event: Event) => {
      event.preventDefault();
      fitted.current = false;
      const factor = (event as Event & { scale?: number }).scale ?? 1;
      setScale(clamp(gestureStart.current * factor));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    el.addEventListener("gesturestart", start);
    el.addEventListener("gesturechange", change);
    return () => {
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("gesturestart", start);
      el.removeEventListener("gesturechange", change);
    };
  }, []);

  const onKeyDown = (event: React.KeyboardEvent) => {
    const el = frame.current;
    if (!el) return;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [-MOVE, 0],
      ArrowRight: [MOVE, 0],
      ArrowUp: [0, -MOVE],
      ArrowDown: [0, MOVE],
    };
    if (event.key in moves) {
      const [dx, dy] = moves[event.key];
      el.scrollLeft += dx;
      el.scrollTop += dy;
    } else if (event.key === "+" || event.key === "=") {
      zoomTo((scale ?? 1) * STEP);
    } else if (event.key === "-" || event.key === "_") {
      zoomTo((scale ?? 1) / STEP);
    } else if (event.key === "0") {
      fit();
    } else {
      return;
    }
    event.preventDefault();
  };

  /** The box or circle `target` lies in, handed to `onPick`. */
  const pickAt = (target: EventTarget | null) => {
    if (!onPick || !(target instanceof Element)) return;
    const marked = target.closest("[data-box],[data-state]");
    if (!marked) return;
    const box = marked.getAttribute("data-box");
    const state = marked.getAttribute("data-state");
    if (box !== null) onPick({ box: Number(box) });
    else if (state !== null) onPick({ state: Number(state) });
  };

  const shown = scale ?? 1;
  const percent = Math.round(shown * 100);
  return (
    <div className="space-y-2">
      <div
        data-picture-bar=""
        className="flex flex-wrap items-center gap-x-2 gap-y-1 px-1"
      >
        <button
          type="button"
          className="px-2 py-0.5 rounded border border-line text-sm hover:bg-wash"
          onClick={() => zoomTo(shown / STEP)}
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
          className="px-2 py-0.5 rounded border border-line text-sm hover:bg-wash"
          onClick={() => zoomTo(shown * STEP)}
          aria-label={t("settings.workflow.picture.larger")}
          title={t("settings.workflow.picture.larger")}
        >
          +
        </button>
        <button
          type="button"
          className="shrink-0 whitespace-nowrap px-2 py-0.5 rounded border border-line text-sm hover:bg-wash"
          onClick={fit}
        >
          {t("settings.workflow.picture.fit")}
        </button>
        <span
          data-help=""
          className="min-w-0 flex-1 basis-40 text-xs text-ink-3"
        >
          {t("settings.workflow.picture.help")}
        </span>
      </div>
      <div
        ref={frame}
        tabIndex={0}
        role="img"
        aria-label={label}
        data-testid="workflow-picture"
        style={maxHeight === null ? undefined : { maxHeight }}
        className="overflow-auto [scrollbar-gutter:stable] border border-line rounded cursor-grab active:cursor-grabbing focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
        onKeyDown={onKeyDown}
        onPointerDown={(event) => {
          const el = frame.current;
          if (!el || event.button !== 0) return;
          drag.current = {
            x: event.clientX,
            y: event.clientY,
            left: el.scrollLeft,
            top: el.scrollTop,
            target: event.target,
          };
          el.setPointerCapture?.(event.pointerId);
        }}
        onPointerMove={(event) => {
          const el = frame.current;
          const from = drag.current;
          if (!el || !from) return;
          el.scrollLeft = from.left - (event.clientX - from.x);
          el.scrollTop = from.top - (event.clientY - from.y);
        }}
        onPointerUp={(event) => {
          const from = drag.current;
          drag.current = null;
          if (!from) return;
          const moved =
            Math.abs(event.clientX - from.x) +
              Math.abs(event.clientY - from.y) >
            4;
          if (!moved) pickAt(from.target);
        }}
        onPointerCancel={() => {
          drag.current = null;
        }}
      >
        <div
          aria-hidden="true"
          style={{ width: width * shown, height: height * shown }}
          className="[&>svg]:w-full [&>svg]:h-full [&>svg]:block select-none"
          // The drawer escapes every text it writes (`draw.ts`, `esc`).
          dangerouslySetInnerHTML={{ __html: svg }}
        />
      </div>
    </div>
  );
};
