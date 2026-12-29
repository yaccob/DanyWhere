import React, { useEffect, useRef } from "react";

/** What of a form takes the focus. */
const FOCUSABLE = "button:not([disabled]), input:not([disabled])";

/** What a person does in the field from which on it scrolls only by them. */
const GOES_ON = ["pointerdown", "keydown", "wheel"] as const;

/**
 * DanyWhere: the form of a new exit in the field at a circle. Opened to add
 * one (`now`: the "+" at the circle, N, the button at a box) its first
 * control has the focus and is in sight, past what stands above it; nothing
 * of the form before it is scrolled away. A field opened for its circle stays
 * at its top, where the keys are.
 */
export const ReadyToFill: React.FC<{
  now: boolean;
  children: React.ReactNode;
}> = ({ now, children }) => {
  const form = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const own = form.current;
    const first = own?.querySelector<HTMLElement>(FOCUSABLE);
    if (!own || !first || !now) return;
    first.focus({ preventScroll: true });
    const body = own.closest("[data-field-body]");
    if (!body || typeof ResizeObserver === "undefined") return;
    // The field has its height, and may scroll, only once it lies at its
    // circle. Only what is in it scrolls, not the page, and only until the
    // person goes on from there.
    const observer = new ResizeObserver(() => {
      if (document.activeElement !== first) return observer.disconnect();
      const seen = body.getBoundingClientRect();
      if (first.getBoundingClientRect().bottom > seen.bottom)
        body.scrollTop += own.getBoundingClientRect().top - seen.top;
    });
    observer.observe(body);
    observer.observe(own);
    const stop = () => observer.disconnect();
    for (const event of GOES_ON) body.addEventListener(event, stop);
    return () => {
      stop();
      for (const event of GOES_ON) body.removeEventListener(event, stop);
    };
  }, [now]);
  return <div ref={form}>{children}</div>;
};
