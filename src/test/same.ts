// DanyWhere: comparing elements in component tests (AGENTS.md, "Component
// tests"). `expect(a).toBe(b)`, `toEqual` or `toBeNull()` on an element
// prints the element with everything it hangs in when it fails: the whole
// window, over a gigabyte of log for one failure. These compare by identity
// and say each side in one line: its role, its name and its tag, or nothing.
// The lint rule `danywhere/element-comparisons`
// (`scripts/eslint/element-comparisons.js`) sends every comparison of
// elements here.

/** What a comparison may get: a node, or nothing where a query found none. */
export type Maybe = Node | null | undefined;

/** Fails unless `actual` is the very node `expected` is (or both are the
 * same nothing). Two elements that look alike are still two. */
export function expectSame(actual: Maybe, expected: Maybe): void {
  if (actual === expected) return;
  fail(
    expectSame,
    "not the same element",
    [
      `expected: ${describeNode(expected)}`,
      `received: ${describeNode(actual)}`,
    ],
    alike(actual, expected),
  );
}

/** Fails if `actual` is the very node `other` is. */
export function expectNotSame(actual: Maybe, other: Maybe): void {
  if (actual !== other) return;
  fail(expectNotSame, "the same element", [`both: ${describeNode(actual)}`]);
}

/** Fails unless `actual` holds exactly the nodes `expected` holds, in its
 * order, each the very node. */
export function expectSameList(
  actual: ArrayLike<Maybe>,
  expected: ArrayLike<Maybe>,
): void {
  const got = Array.from(actual);
  const want = Array.from(expected);
  if (got.length === want.length && got.every((n, i) => n === want[i])) {
    return;
  }
  const alikeLists =
    got.length === want.length &&
    got.every((n, i) => describeNode(n) === describeNode(want[i]));
  fail(
    expectSameList,
    "not the same elements",
    [
      `expected ${want.length}:`,
      ...listed(want),
      `received ${got.length}:`,
      ...listed(got),
    ],
    alikeLists,
  );
}

/** At most this many nodes of a list are named in a failure. */
const LISTED = 10;

function listed(nodes: Maybe[]): string[] {
  const lines = nodes.slice(0, LISTED).map((n) => `  ${describeNode(n)}`);
  if (nodes.length > LISTED) {
    lines.push(`  … and ${nodes.length - LISTED} more`);
  }
  return lines;
}

function alike(a: Maybe, b: Maybe): boolean {
  return a != null && b != null && describeNode(a) === describeNode(b);
}

function fail(
  helper: (...args: never[]) => void,
  what: string,
  lines: string[],
  lookAlike = false,
): never {
  const error = new Error(
    [
      `${helper.name}: ${what}`,
      ...lines.map((l) => `  ${l}`),
      ...(lookAlike ? ["  (two different elements that look alike)"] : []),
    ].join("\n"),
  );
  error.name = "AssertionError";
  // The failure points at the test's line, not at this file.
  Error.captureStackTrace?.(error, helper);
  throw error;
}

/** Longest name said; the rest is cut. */
const NAME_MAX = 60;

/** One line for a node: `button "Cancel" <button#id>`, or nothing. */
export function describeNode(node: Maybe): string {
  if (node === null) return "nothing (null)";
  if (node === undefined) return "nothing (undefined)";
  const detached = node.isConnected ? "" : ", not in the document";
  if (node.nodeType === 9) return `the document${detached}`;
  if (node.nodeType === 3) {
    return `text ${quoted(node.textContent ?? "")}${detached}`;
  }
  if (!(node.nodeType === 1)) {
    return `${node.nodeName.toLowerCase()} node${detached}`;
  }
  const element = node as Element;
  const tag = element.tagName.toLowerCase();
  const where = `<${tag}${element.id ? `#${element.id}` : ""}>${detached}`;
  if (tag === "body") return `the body ${where}`;
  const role = roleOf(element);
  const name = labelOf(element);
  if (name) return `${role ?? "no role"} ${quoted(name)} ${where}`;
  const text = textOf(element);
  if (role && !NAME_FROM_TEXT.has(role))
    return `${role} without a name ${where}`;
  if (!text) return `${role ?? "no role"} without a name ${where}`;
  return role
    ? `${role} ${quoted(text)} ${where}`
    : `no role, text ${quoted(text)} ${where}`;
}

function quoted(text: string): string {
  const flat = text.replace(/\s+/g, " ").trim();
  const cut = flat.length > NAME_MAX ? `${flat.slice(0, NAME_MAX - 1)}…` : flat;
  return `"${cut}"`;
}

/** The element's role: the one it is given, else the one its tag has. */
function roleOf(element: Element): string | undefined {
  const given = element.getAttribute("role")?.trim().split(/\s+/)[0];
  if (given) return given;
  const tag = element.tagName.toLowerCase();
  if (tag === "input") {
    const type = (element.getAttribute("type") ?? "text").toLowerCase();
    return INPUT_ROLES[type] ?? "textbox";
  }
  if (tag === "a" || tag === "area") {
    return element.hasAttribute("href") ? "link" : undefined;
  }
  if (tag === "select") {
    const size = Number(element.getAttribute("size") ?? "0");
    return element.hasAttribute("multiple") || size > 1
      ? "listbox"
      : "combobox";
  }
  if (tag === "section") {
    return labelOf(element) ? "region" : undefined;
  }
  if (tag === "img") {
    return element.getAttribute("alt") === "" ? "presentation" : "img";
  }
  return TAG_ROLES[tag];
}

const INPUT_ROLES: Record<string, string> = {
  button: "button",
  submit: "button",
  reset: "button",
  image: "button",
  checkbox: "checkbox",
  radio: "radio",
  range: "slider",
  number: "spinbutton",
  search: "searchbox",
  hidden: "hidden input",
};

const TAG_ROLES: Record<string, string> = {
  button: "button",
  textarea: "textbox",
  option: "option",
  dialog: "dialog",
  h1: "heading",
  h2: "heading",
  h3: "heading",
  h4: "heading",
  h5: "heading",
  h6: "heading",
  ul: "list",
  ol: "list",
  li: "listitem",
  nav: "navigation",
  aside: "complementary",
  article: "article",
  main: "main",
  header: "banner",
  footer: "contentinfo",
  form: "form",
  table: "table",
  tr: "row",
  td: "cell",
  th: "columnheader",
  progress: "progressbar",
  details: "group",
  summary: "summary",
  fieldset: "group",
  iframe: "frame",
  svg: "graphics",
};

/** Roles whose name is their text, as for the queries' `name`. */
const NAME_FROM_TEXT = new Set([
  "button",
  "cell",
  "checkbox",
  "columnheader",
  "heading",
  "link",
  "listitem",
  "menuitem",
  "menuitemcheckbox",
  "menuitemradio",
  "option",
  "radio",
  "row",
  "summary",
  "switch",
  "tab",
  "tooltip",
  "treeitem",
]);

/** The name the element is given: its label, its alternative text or its
 * title; empty when it has none. */
function labelOf(element: Element): string {
  const label = element.getAttribute("aria-label")?.trim();
  if (label) return label;
  const labelledBy = element.getAttribute("aria-labelledby");
  if (labelledBy) {
    const text = labelledBy
      .split(/\s+/)
      .map((id) => {
        const by = element.ownerDocument.getElementById(id);
        return by ? textOf(by) : "";
      })
      .join(" ")
      .trim();
    if (text) return text;
  }
  const labels = (element as HTMLInputElement).labels;
  if (labels && labels.length > 0) {
    const text = Array.from(labels)
      .map((l) => textOf(l))
      .join(" ")
      .trim();
    if (text) return text;
  }
  const alt = element.getAttribute("alt")?.trim();
  if (alt) return alt;
  return element.getAttribute("title")?.trim() ?? "";
}

/** The element's text, its text nodes apart by a space. */
function textOf(element: Element): string {
  const parts: string[] = [];
  const walker = element.ownerDocument.createTreeWalker(element, 4);
  let length = 0;
  for (let at = walker.nextNode(); at && length <= NAME_MAX; ) {
    const text = at.textContent?.trim();
    if (text) {
      parts.push(text);
      length += text.length + 1;
    }
    at = walker.nextNode();
  }
  return parts.join(" ");
}
