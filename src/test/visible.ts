// DanyWhere: what a user sees of a rendered page, and what must never be
// among it (qa 2026-11-22_0107, errors 1 to 3): a placeholder the code
// didn't fill ("Items: {{number}}"), a translation key instead of its text,
// an internal id instead of a name ("end_1795307930035"), lines under a
// setting that isn't there. happy-dom applies no stylesheet, so hidden
// means what the app's markup says: Tailwind's `hidden`, the `hidden`
// attribute, `aria-hidden`.
import en from "@/i18n/locales/en/translation.json";

const isHidden = (element: Element): boolean =>
  element.classList.contains("hidden") ||
  element.hasAttribute("hidden") ||
  element.getAttribute("aria-hidden") === "true";

const ATTRIBUTES = ["title", "aria-label", "placeholder"] as const;

const collect = (
  node: Node,
  texts: string[],
  withAttributes: boolean,
): void => {
  if (node.nodeType === Node.TEXT_NODE) {
    const text = node.textContent?.trim();
    if (text) texts.push(text);
    return;
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return;
  const element = node as Element;
  if (isHidden(element)) return;
  if (element.tagName === "SCRIPT" || element.tagName === "STYLE") return;
  // An SVG's <title> is its tooltip, which shows only when pointed at.
  if (
    element.namespaceURI === "http://www.w3.org/2000/svg" &&
    element.localName === "title" &&
    !withAttributes
  ) {
    return;
  }
  if (withAttributes) {
    for (const name of ATTRIBUTES) {
      const value = element.getAttribute(name)?.trim();
      if (value) texts.push(value);
    }
    if (element instanceof HTMLInputElement && element.type !== "checkbox") {
      const value = element.value.trim();
      if (value) texts.push(value);
    }
  }
  for (const child of Array.from(element.childNodes)) {
    collect(child, texts, withAttributes);
  }
};

/** Whether `element` and every element around it show. testing-library's
 * queries can't tell, since happy-dom applies no stylesheet: filter what
 * they find with this. */
export const isVisible = (element: Element): boolean => {
  for (let node: Element | null = element; node; node = node.parentElement) {
    if (isHidden(node)) return false;
  }
  return true;
};

/** The visible text of `root`, piece by piece, without tooltips. */
export const visibleTexts = (root: Node = document.body): string[] => {
  const texts: string[] = [];
  collect(root, texts, false);
  return texts;
};

/** The visible text of `root` as one line, pieces joined by spaces. */
export const visibleText = (root: Node = document.body): string =>
  visibleTexts(root).join(" ").replace(/\s+/g, " ");

/** Everything a user can read of `root`: its visible text, the tooltips
 * (`title`), the screen reader's labels and the fields' contents. */
export const readableTexts = (root: Node = document.body): string[] => {
  const texts: string[] = [];
  collect(root, texts, true);
  return texts;
};

/** The English locale, whose roots and keys a raw translation key is told
 * by: i18next shows a key it can't find as the key itself. A dotted name
 * under any other root counts as no key. */
const LOCALE = en as Record<string, unknown>;

/** Whether `key` names a text or a group of texts in the English locale. */
const inLocale = (key: string): boolean => {
  let node: unknown = LOCALE;
  for (const part of key.split(".")) {
    if (typeof node !== "object" || node === null || !(part in node)) {
      return false;
    }
    node = (node as Record<string, unknown>)[part];
  }
  return true;
};

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** A dotted name under a root of the locale, every root of it, so that a new
 * one counts by itself. It doesn't start inside a word, a path, an address
 * or a mail address (`/manual.pdf`, `www.settings.example`, `a@common.org`),
 * and it is the whole name: not followed by a word, a slash or a dot with
 * more after it, while a sentence's full stop may follow. */
const DOTTED_NAME = new RegExp(
  `(?<![\\w./@:-])(?:${Object.keys(LOCALE).map(escape).join("|")})(?:\\.[\\w-]+)+(?!\\.?[\\w/@-])`,
  "g",
);

/** The last part of a file name: a few small letters or digits (`css`,
 * `json`, `mp3`). */
const EXTENSION = /^[a-z0-9]{1,4}$/;

/** Whether `text` shows a translation key. A dotted name of three or more
 * parts under a root of the locale is one wherever it stands. One of two
 * parts (`theme.dark`) is one where the locale has it, or where it is the
 * whole text and its last part is no file's extension; so "Open theme.css"
 * and "settings.json" stay quiet. A missing key of two parts inside a
 * sentence, or alone with a last part like an extension, goes unseen. */
const holdsTranslationKey = (text: string): boolean => {
  const whole = text.trim().replace(/^\(|\)?[:.…]?$/g, "");
  for (const [name] of text.matchAll(DOTTED_NAME)) {
    const parts = name.split(".");
    if (parts.length > 2 || inLocale(name)) return true;
    if (name === whole && !EXTENSION.test(parts[1])) return true;
  }
  return false;
};

/** The binding ids of the shortcuts, and the ids of the start, hold and
 * instruction shortcuts out of the box, which a page names, never shows. */
const BINDING_IDS = [
  "transcribe_with_post_process",
  "paste_last_transcript",
  "copy_last_transcript",
  "add_collected_context",
  "add_collected_text",
  "remove_newest_collected_context",
  "clear_collected_text",
  "clear_collected_context",
  "remove_all_collected_context",
  "cycle_profile",
  "toggle_profile_auto",
  "hold_direct",
  "hold_post",
  "instruction_tab",
];

const PROBLEMS: { what: string; pattern: { test(text: string): boolean } }[] = [
  { what: "unfilled placeholder", pattern: /\{\{[^}]*\}\}/ },
  { what: "translation key", pattern: { test: holdsTranslationKey } },
  { what: "profile id", pattern: /\bprofile_\d+/ },
  { what: "end shortcut id", pattern: /\bend_\d{6,}/ },
  {
    what: "start, hold or instruction shortcut id",
    pattern: /\b(?:start|hold|instruction)_\d{6,}/,
  },
  {
    what: "shortcut reference",
    pattern: /\b(?:start|hold|instruction|end)_key(?::|\b)/,
  },
  {
    what: "list field",
    pattern: /\b(?:start|hold|instruction|end)_keys\b/,
  },
  { what: "word list id", pattern: /\bword_list_\d+/ },
  {
    what: "post-processing mode",
    pattern: /\b(?:post_process_mode|with_instruction_key)\b/,
  },
  {
    what: "binding id",
    pattern: new RegExp(`\\b(?:${BINDING_IDS.join("|")})\\b`),
  },
  // The codes of `SignInFailure` that are no word; the others ("denied",
  // "refused" …) can be part of a sentence.
  {
    what: "sign-in failure code",
    pattern: /\b(?:timed_out|not_eligible|no_free_model)\b/,
  },
];

/** Each readable text of `root` that holds something a user must never
 * read, as "<what>: <text>"; empty when the page is clean. */
export const rawTextIn = (root: Node = document.body): string[] => {
  const found: string[] = [];
  for (const text of readableTexts(root)) {
    for (const { what, pattern } of PROBLEMS) {
      if (pattern.test(text)) found.push(`${what}: ${text}`);
    }
  }
  return found;
};

/** Whether `element` is an info button (`InfoTooltip`): a button described
 * by its tooltip all the time, which a query for a row's own button with
 * `aria-expanded` leaves out. */
export const isInfoButton = (element: Element): boolean => {
  const described = element.getAttribute("aria-describedby");
  if (!described || described.includes(" ")) return false;
  return document.getElementById(described)?.getAttribute("role") === "tooltip";
};

/** The buttons of the list rows under `root` that open and close a row,
 * without the info buttons beside them. */
export const rowToggles = (root: ParentNode = document): HTMLElement[] =>
  Array.from(
    root.querySelectorAll<HTMLElement>("li button[aria-expanded]"),
  ).filter((button) => !isInfoButton(button));
