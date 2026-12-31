/**
 * What a part of the workflow's picture says, line by line: of a box or of the
 * place of a missing release first its event in words, which its caps are drawn
 * for (`aria-label` of the part), then its actions, the caps in a line by what
 * stands on them.
 */
export const drawnTexts = (part: Element): { textContent: string }[] => {
  const event = part.getAttribute("aria-label");
  const texts = [...part.querySelectorAll("text")];
  if (event === null)
    return texts.map(({ textContent }) => ({ textContent: textContent ?? "" }));
  const lines = [{ textContent: event }];
  // The rule under the event; without one there are no actions.
  const rule = part.querySelector(":scope > line");
  let wasCap = false;
  for (const text of texts) {
    if (!rule || !(rule.compareDocumentPosition(text) & 4)) continue;
    const last = lines[lines.length - 1];
    const said = text.textContent ?? "";
    const isCap = !!text.previousElementSibling?.hasAttribute("data-cap");
    // A row of caps stands apart from the words before it.
    if (isCap) last.textContent += (wasCap ? "" : " ") + said;
    else lines.push({ textContent: said });
    wasCap = isCap;
  }
  return lines;
};

/** What a part of a page says: its text, with the names of the keys it draws as
 * caps (`Keycaps`) in their place, each put into `around`. */
export const saidText = (
  part: Element | null | undefined,
  around = (name: string) => name,
): string => {
  const copy = part?.cloneNode(true) as Element | undefined;
  for (const caps of copy?.querySelectorAll("[role=img][aria-label]") ?? [])
    caps.replaceWith(around(caps.getAttribute("aria-label")!));
  return copy?.textContent ?? "";
};
