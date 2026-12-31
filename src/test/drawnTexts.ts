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
  const lines = [{ textContent: event, y: "" }];
  // The rule under the event; without one there are no actions.
  const rule = part.querySelector(":scope > line");
  for (const text of texts) {
    if (!rule || !(rule.compareDocumentPosition(text) & 4)) continue;
    const last = lines[lines.length - 1];
    const y = text.getAttribute("y")!;
    const isCap = !!text.previousElementSibling?.hasAttribute("data-cap");
    if (isCap || last.y === y) last.textContent += text.textContent ?? "";
    else lines.push({ textContent: text.textContent ?? "", y });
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
