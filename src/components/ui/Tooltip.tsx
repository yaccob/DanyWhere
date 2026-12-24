import React, {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { prefersReducedMotion } from "@/lib/utils/motion";

interface TooltipProps {
  /** A name over the line, for an icon with no words of its own. */
  title?: React.ReactNode;
  text: React.ReactNode;
  /** One element; it's described by the tooltip while the tooltip shows
   * (with `explains`, all the time). */
  children: React.ReactElement<{
    "aria-describedby"?: string;
    "aria-expanded"?: boolean;
  }>;
  /** Where it goes when there's room; it flips when there isn't. */
  placement?: "above" | "below";
  /** Pressing shows it at once, for an element that only explains; otherwise a press hides it.
   * With `explains`, a press opens and closes it instead. */
  showOnPress?: boolean;
  /** The element only explains, as an info button does: every kind of
   * press opens the text and the next one closes it, the mouse's, Enter,
   * Space and assistive technology's (VoiceOver's press, AXPress, UI
   * Automation's Invoke, which arrive as a `click` with `detail` 0, without
   * pointer and focus). A press that finds the text shown by focus or hover
   * keeps it, so the first Enter after Tab doesn't hide it. Opened by a
   * press, the text stays until Escape, a press, or the person going on
   * elsewhere; the pointer passing over and leaving changes nothing. The
   * element is described by the text all the time, says whether it shows
   * (`aria-expanded`), and owns it while it shows, so a screen reader walks
   * to it next. */
  explains?: boolean;
  className?: string;
}

const DELAY = 380;
const EDGE = 8;
const GAP = 8;

// Once a tooltip has shown, the next one under the pointer shows at once, so
// running along a row of icons reads each without waiting again.
let lastHidden = 0;

// The one tooltip that shows: another one opening closes it.
let shown: { close: () => void } | null = null;

/** Shows after a delay on hover, immediately on keyboard focus; flips sides when there's no room. */
export const Tooltip: React.FC<TooltipProps> = ({
  title,
  text,
  children,
  placement = "above",
  showOnPress = false,
  explains = false,
  className = "",
}) => {
  const id = useId();
  const anchorRef = useRef<HTMLSpanElement>(null);
  const tipRef = useRef<HTMLDivElement>(null);
  const timer = useRef<number>(0);
  const [open, setOpen] = useState(false);
  // Opened by a press of `explains`: it doesn't go with the pointer.
  const [pressed, setPressed] = useState(false);
  const [place, setPlace] = useState<{
    top: number;
    left: number;
    /** Where its arrow stands; none where it points at nothing. */
    arrow: number | null;
    below: boolean;
  } | null>(null);

  const show = (now = false) => {
    window.clearTimeout(timer.current);
    if (now || Date.now() - lastHidden < 600) setOpen(true);
    else timer.current = window.setTimeout(() => setOpen(true), DELAY);
  };
  const hide = () => {
    setPressed(false);
    window.clearTimeout(timer.current);
    setOpen((was) => {
      if (was) lastHidden = Date.now();
      return false;
    });
    setPlace(null);
  };

  const self = useRef({ close: hide });
  self.current.close = hide;

  // A press of `explains`, whatever made it: the second one closes it. One
  // that finds the text shown by focus or hover keeps it open, now because
  // it was asked for.
  const toggle = () => {
    if (open && pressed) {
      hide();
      return;
    }
    show(true);
    setPressed(true);
  };

  // A pointer's press of `explains` counts on pointerdown, as it showed the
  // text there before; the click after it (`detail` 1 or more) is the same
  // press. A click with `detail` 0 has no pointer behind it.
  const handleClick = (event: React.MouseEvent<HTMLSpanElement>) => {
    if (explains && event.detail === 0) toggle();
  };

  const handlePointerDown = () => {
    if (explains) toggle();
    else if (showOnPress) show(true);
    else hide();
  };

  // A text opened by a press doesn't go with the pointer.
  const handlePointerLeave = () => {
    if (pressed) window.clearTimeout(timer.current);
    else hide();
  };

  const handleKeyDown = (event: React.KeyboardEvent<HTMLSpanElement>) => {
    if (
      explains &&
      (event.key === "Enter" || event.key === " ") &&
      !event.repeat &&
      !event.defaultPrevented &&
      !event.nativeEvent.isComposing
    ) {
      // Not the click the key would make as well, which would toggle twice.
      event.preventDefault();
      toggle();
      return;
    }
    if (
      event.key !== "Escape" ||
      !open ||
      event.defaultPrevented ||
      event.nativeEvent.isComposing ||
      event.nativeEvent.keyCode === 229
    )
      return;
    event.preventDefault();
    event.stopPropagation();
    hide();
  };

  useEffect(() => () => window.clearTimeout(timer.current), []);

  useEffect(() => {
    if (!open) return;
    const me = self.current;
    if (shown && shown !== me) shown.close();
    shown = me;
    return () => {
      if (shown === me) shown = null;
    };
  }, [open]);

  // Opened by a press, the text may show while the focus is elsewhere (a
  // screen reader's press doesn't move it): Escape closes it wherever the
  // focus is, as the newest layer in front (`cancelOnEscape`), so a dialog
  // around it stays; and so does the person going on, by focus or pointer,
  // to anything else.
  useEffect(() => {
    if (!open || !pressed) return;
    const inside = (target: EventTarget | null) =>
      target instanceof Node &&
      (anchorRef.current?.contains(target) ||
        tipRef.current?.contains(target) ||
        false);
    const onElsewhere = (event: Event) => {
      if (!inside(event.target)) hide();
    };
    const removeLayer = cancelOnEscape(window, hide);
    document.addEventListener("focusin", onElsewhere, true);
    document.addEventListener("pointerdown", onElsewhere, true);
    return () => {
      removeLayer();
      document.removeEventListener("focusin", onElsewhere, true);
      document.removeEventListener("pointerdown", onElsewhere, true);
    };
  }, [open, pressed]);

  // Anything scrolling moves the element out from under its tooltip.
  useEffect(() => {
    if (!open) return;
    const onScroll = (event: Event) => {
      if (event.target !== tipRef.current) hide();
    };
    window.addEventListener("scroll", onScroll, true);
    return () => window.removeEventListener("scroll", onScroll, true);
  }, [open]);

  useLayoutEffect(() => {
    const anchor = anchorRef.current;
    const tip = tipRef.current;
    if (!open || !anchor || !tip) return;
    const a = anchor.getBoundingClientRect();
    const w = tip.offsetWidth;
    const h = tip.offsetHeight;
    const roomAbove = a.top - GAP - h >= EDGE;
    const roomBelow = a.bottom + GAP + h <= window.innerHeight - EDGE;
    const below = placement === "below" ? roomBelow || !roomAbove : !roomAbove;
    const center = a.left + a.width / 2;
    const left = Math.min(
      Math.max(center - w / 2, EDGE),
      window.innerWidth - w - EDGE,
    );
    // In a window too low for it on either side (its text made larger) it
    // lies over the element, from the window's top.
    const fits = roomAbove || roomBelow;
    setPlace({
      top: !fits ? EDGE : below ? a.bottom + GAP : a.top - GAP - h,
      left,
      arrow: fits ? Math.min(Math.max(center - left, 12), w - 12) : null,
      below,
    });
    if (!prefersReducedMotion())
      tip.animate(
        [
          { opacity: 0, translate: `0 ${below ? -3 : 3}px` },
          { opacity: 1, translate: "0 0" },
        ],
        { duration: 160, easing: "cubic-bezier(0.22, 1, 0.36, 1)" },
      );
  }, [open, placement]);

  return (
    <span
      ref={anchorRef}
      className={`inline-grid ${className}`}
      onPointerEnter={(e) => e.pointerType === "mouse" && show()}
      onPointerLeave={handlePointerLeave}
      onPointerDown={handlePointerDown}
      onFocus={(e) => e.target.matches(":focus-visible") && show(true)}
      onBlur={hide}
      onKeyDown={handleKeyDown}
      onClick={handleClick}
      aria-owns={explains && open ? id : undefined}
    >
      {React.cloneElement(
        children,
        explains
          ? { "aria-describedby": id, "aria-expanded": open }
          : { "aria-describedby": open ? id : undefined },
      )}
      {(open || explains) &&
        createPortal(
          // With `explains` the text is there while hidden too, for the
          // element's description.
          <div
            ref={tipRef}
            id={id}
            role="tooltip"
            hidden={!open}
            style={{
              top: place?.top ?? -9999,
              left: place?.left ?? -9999,
              visibility: place ? "visible" : "hidden",
            }}
            // One with no room on either side is all the window has, and scrolls
            // where that isn't enough.
            className={`${place?.arrow === null ? "max-h-[calc(100vh-16px)] overflow-y-auto" : "pointer-events-none"} fixed z-[9999] w-max max-w-[248px] low:max-w-[calc(100vw-16px)] rounded-[9px] bg-plum px-[11px] py-[7px] text-start font-ui text-label leading-[17px] text-background shadow-(--shadow-tooltip)`}
          >
            {title && <b className="block font-semibold">{title}</b>}
            {/* Block, not inline: WebKit applies a grid's margin in an inline span only
                after the entrance animation, so the tooltip grows onto its element. */}
            <span className={`block ${title ? "opacity-75" : ""}`}>{text}</span>
            {place?.arrow !== null && (
              <span
                aria-hidden="true"
                style={{ left: place?.arrow ?? 0 }}
                className={`absolute size-[8px] -translate-x-1/2 rotate-45 rounded-[1.5px] bg-plum ${
                  place?.below ? "-top-[3.5px]" : "-bottom-[3.5px]"
                }`}
              />
            )}
          </div>,
          document.body,
        )}
    </span>
  );
};
