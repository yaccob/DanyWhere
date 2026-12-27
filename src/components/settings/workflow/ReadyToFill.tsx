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
    if (!now) return;
    form.current
      ?.querySelector<HTMLElement>(FOCUSABLE)
      ?.focus({ preventScroll: true });
    // The field has its height, and may scroll, only once it lies at its
    // circle. Only what is in it scrolls, not the page.
    const placed = requestAnimationFrame(() => {
      const body = form.current?.closest("[data-field-body]");
      if (!form.current || !body) return;
      const past =
        form.current.getBoundingClientRect().bottom -
        body.getBoundingClientRect().bottom;
      if (past > 0)
        body.scrollTop +=
          form.current.getBoundingClientRect().top -
          body.getBoundingClientRect().top;
    });
    return () => cancelAnimationFrame(placed);
  }, [now]);
  return <div ref={form}>{children}</div>;
};
