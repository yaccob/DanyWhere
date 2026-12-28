import React, { useEffect, useRef } from "react";

/** What of a form takes the focus. */
const FOCUSABLE = "button:not([disabled]), input:not([disabled])";

/** What a person does in the field from which on it scrolls only by them. */
const GOES_ON = ["pointerdown", "keydown", "wheel"] as const;

/**
 * DanyWhere: the form of a new exit in the field at a circle. Opened to add
 * one (`now`: the "+" at the circle, N, the button at a box) its first
 * control has the focus and it is in sight, past the circle's name above it.
 * Then, and where the page asks for an exit there (`asked`), where it leads
 * is in sight too, above the buttons that stay at the field's foot.
 */
export const ReadyToFill: React.FC<{
  now: boolean;
  asked: boolean;
  children: React.ReactNode;
}> = ({ now, asked, children }) => {
  const form = useRef<HTMLDivElement>(null);
  // Added, the exit is no longer asked for, and the field closes or goes on.
  const opened = useRef(now || asked);
  useEffect(() => {
    const own = form.current;
    const first = own?.querySelector<HTMLElement>(FOCUSABLE);
    if (!own || !first || !(now || opened.current)) return;
    if (now) first.focus({ preventScroll: true });
    const body = own.closest("[data-field-body]");
    if (!body || typeof ResizeObserver === "undefined") return;
    // The field has its height, and may scroll, only once it lies at its
    // circle. Only what is in it scrolls, not the page, and only until the
    // person goes on from there.
    const observer = new ResizeObserver(() => {
      if (now && document.activeElement !== first) return observer.disconnect();
      const seen = body.getBoundingClientRect();
      if (now && first.getBoundingClientRect().bottom > seen.bottom)
        body.scrollTop += own.getBoundingClientRect().top - seen.top;
      body.scrollTop += hidden(own, seen);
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

/** How far the row that says where the exit leads lies below what one sees of
 * the form: the field's lower edge, or the foot that stays above it. */
const hidden = (form: HTMLElement, seen: DOMRect): number => {
  const row = form.querySelector("[data-leads-to]");
  if (!row) return 0;
  const edges = [...form.querySelectorAll("[data-form-foot]")]
    .map((foot) => foot.getBoundingClientRect())
    // In a low window only the buttons are a box of their own.
    .filter(({ height }) => height > 0)
    .map(({ top }) => top);
  const { bottom } = row.getBoundingClientRect();
  return Math.max(0, bottom - Math.min(seen.bottom, ...edges));
};
