import React, { useEffect, useRef } from "react";

/** What of a form takes the focus. */
const FOCUSABLE = "button:not([disabled]), input:not([disabled])";

/**
 * DanyWhere: the form of a new exit in the field at a circle. Opened to add
 * one (`now`: the "+" at the circle, N, the button at a box) its first
 * control has the focus and it is in sight, past the circle's name above it.
 */
export const ReadyToFill: React.FC<{
  now: boolean;
  children: React.ReactNode;
}> = ({ now, children }) => {
  const form = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const first = form.current?.querySelector<HTMLElement>(FOCUSABLE);
    if (!now || !first) return;
    first.focus({ preventScroll: true });
    const body = first.closest("[data-field-body]");
    if (!body || typeof ResizeObserver === "undefined") return;
    // The field has its height, and may scroll, only once it lies at its
    // circle. Only what is in it scrolls, not the page, and only until the
    // person goes on from there.
    const observer = new ResizeObserver(() => {
      if (document.activeElement !== first) {
        observer.disconnect();
        return;
      }
      const seen = body.getBoundingClientRect();
      const at = first.getBoundingClientRect();
      if (at.bottom > seen.bottom)
        body.scrollTop += form.current!.getBoundingClientRect().top - seen.top;
    });
    observer.observe(body);
    return () => observer.disconnect();
  }, [now]);
  return <div ref={form}>{children}</div>;
};
