import i18n from "i18next";
import { type } from "@tauri-apps/plugin-os";
import { either } from "@/lib/keyedText";

/** A combination by what stands on its caps, as `formatKeyCombination` writes
 * it. */
const combination = (labels: string[]): string => {
  if (type() !== "macos") return labels.join("+");
  const isWord = (label: string) => /\p{L}{2,}/u.test(label);
  return labels.reduce((all, label, at) =>
    isWord(label) || isWord(labels[at - 1])
      ? `${all} ${label}`
      : `${all}${label}`,
  );
};

/** What stands beside the caps of an event, with the text that says it all. */
const EVENTS = [
  ["edit.events.press", "press"],
  ["edit.events.release", "release"],
  ["possible.events.time", "hold"],
  ["possible.events.tap", "tap"],
];

/** An event in words: the combinations of its caps, and what happens. */
const eventIn = (texts: Element[], isCap: (text: Element) => boolean) => {
  const t = (key: string, key2?: string) =>
    i18n.t(`settings.workflow.${key}`, { key: key2 });
  const rows = new Map<string, string[]>();
  for (const text of texts.filter(isCap)) {
    const y = text.getAttribute("y")!;
    rows.set(y, [...(rows.get(y) ?? []), text.textContent!]);
  }
  const keys = either([...rows.values()].map(combination));
  if (keys === i18n.t("keyNames.other")) return t("drawing.otherKey");
  const word = texts.find((text) => !isCap(text))?.textContent;
  const [, event] = EVENTS.find(([name]) => t(name) === word)!;
  return t(`drawing.${event}`, keys);
};

/**
 * What a part of the workflow's picture says, line by line: of a box or of the
 * place of a missing release first its event in words, which its caps are drawn
 * for, then its actions, the caps in a line by what stands on them.
 */
export const drawnTexts = (part: Element): { textContent: string }[] => {
  const texts = [...part.querySelectorAll("text")];
  if (texts.length === 0) return [];
  if (!part.matches("[data-box], [data-place]"))
    return texts.map(({ textContent }) => ({ textContent: textContent ?? "" }));
  const isCap = (text: Element) =>
    !!text.previousElementSibling?.hasAttribute("data-cap");
  // The rule under the event; without one there are no actions.
  const rule = part.querySelector(":scope > line");
  const isAction = (text: Element) =>
    !!rule && !!(rule.compareDocumentPosition(text) & 4);
  const lines = [
    {
      textContent: eventIn(
        texts.filter((text) => !isAction(text)),
        isCap,
      ),
    },
  ];
  let wasCap = false;
  for (const text of texts.filter(isAction)) {
    const last = lines[lines.length - 1];
    const said = text.textContent ?? "";
    // A row of caps stands apart from the words before it.
    if (isCap(text)) last.textContent += (wasCap ? "" : " ") + said;
    else lines.push({ textContent: said });
    wasCap = isCap(text);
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
