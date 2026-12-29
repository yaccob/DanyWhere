/** How far an arrow at the edge of the field's rows reaches into them
 * (`MoreRows`; `scroll-py-9` in `WorkflowField`). */
const ARROW = 36;
/** The ring of what has the focus. */
const RING = 4;

const bodyOf = (part: Element | null) =>
  part?.closest<HTMLElement>("[data-field-body]") ?? null;

/** Scrolls the field so far that `part` stands above `edge`, from its first
 * line on, with `room` over it, where it is higher than that. Only what is in
 * the field scrolls, not the page. */
const bringAbove = (part: Element, edge: number, room = 0) => {
  const body = bodyOf(part);
  if (!body) return;
  const at = part.getBoundingClientRect();
  const low = at.bottom - edge;
  const high = at.top - body.getBoundingClientRect().top;
  if (low > 0 || high < 0)
    body.scrollTop += Math.min(Math.max(low, 0), high - room);
};

/** Brings `reasons` above the buttons that follow them. */
export const bringAboveButtons = (reasons: Element | null) => {
  const buttons = reasons?.nextElementSibling;
  if (reasons && buttons)
    bringAbove(reasons, buttons.getBoundingClientRect().top);
};

/** Brings what is asked from now on into sight; where the field is too low for
 * all of it, up to the row above it, by which one was asked. */
export const bringIntoSight = (part: Element | null) => {
  const body = bodyOf(part);
  if (part && body)
    bringAbove(part, body.getBoundingClientRect().bottom, ARROW);
};

/** What one goes to by the keys or types into comes to a stop above the feet
 * that stay in sight (`FormFoot`), as high as they are; gives what ends that. */
export const stopAboveFeet = (foot: Element | null) => {
  const body = bodyOf(foot);
  if (!foot || !body) return;
  const measure = () => {
    const feet = body.querySelectorAll<HTMLElement>("[data-form-foot]");
    const high = Math.max(0, ...[...feet].map((one) => one.offsetHeight));
    // They stand on the room the field leaves below its rows.
    const below = parseFloat(getComputedStyle(body).paddingBottom) || 0;
    body.style.scrollPaddingBottom = high > 0 ? `${high + below + RING}px` : "";
  };
  measure();
  const observer =
    typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
  observer?.observe(foot);
  for (const part of foot.children) observer?.observe(part);
  return () => {
    observer?.disconnect();
    measure();
  };
};
