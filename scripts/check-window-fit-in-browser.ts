// DanyWhere: measures the two built windows (`bun run build`, then
// `bun scripts/check-window-fit-in-browser.ts [webkit|chromium]
// [--measures]`, WebKit where nothing is said) in a headless browser of
// Playwright, in every language of the app, at the size it opens with and at
// its smallest (`WINDOW_OPENING_SIZE`, `WINDOW_MIN_SIZE`).
//
// It fails (exit code 1) where
//
// - the size it opens with hides a row of the sidebar of a new
//   installation, on any system;
// - rows are hidden and nothing at that edge says that the sidebar goes on;
// - a button in History's head, in either of its forms, breaks its text into
//   two lines or reaches out of the page, or a search field's placeholder
//   is cut off;
// - with five apps and windows chosen in History's search a mark is cut off
//   or reaches out of the page, or the open list of a field reaches out of
//   the window;
// - a part of the footer reaches out of the window or takes two lines, the
//   line that says where speech and text go or the model's name is cut to
//   less than 104 px, or any other text of the footer to less than 40;
// - a text of the sidebar, of History's head or of the footer is cut off
//   and neither pointing at it nor a screen reader gives it whole;
// - larger text on Windows, which makes the smallest window narrower still,
//   leaves a part of the footer outside the window;
// - the page Workflow, Post Process, Models, Profile Settings or a profile's
//   own lets the whole window scroll, breaks a button of the diagram's bars
//   or of the bar over the models into two lines, or cuts off a field's
//   placeholder or a text that pointing at it doesn't give whole;
// - what a button above the diagram of the page Workflow opens reaches out
//   of the window, or something in it out of that;
// - with the keyboard in the diagram the sentence above it, or the part one
//   stands on, isn't wholly in sight at every step;
// - the sidebar's row of the page shown is out of sight or under an arrow
//   after a change of the page, a start or a change of the window's size, or
//   the tree doesn't stay where somebody scrolled it.
//
// `--measures` prints the numbers of every case, not only the failures;
// `--languages=de,bg` looks at these languages only, `--cases=models` at the
// cases whose name holds that text; `--pictures=<folder>` writes a picture of
// each case there.
//
// What it doesn't prove: Playwright's WebKit on a Mac draws with the Mac's
// fonts and stands near the app's; on Windows and Linux the fonts differ by
// a few percent in width. The cases on Windows, which stand for Linux too,
// show what the window has there (a scroll bar with room of its own), not
// its fonts.
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium, webkit, type Page } from "playwright";
import type { TranscriptionJobStatus, WorkflowView } from "../src/bindings";
import { modelInfo, type ProfileSpec } from "../src/test/fixtures";
import { editingOfView } from "../src/test/workflowEditing";
import {
  answersWith,
  installBackend,
  serveBuild,
  type System,
} from "./built-window";

const args = process.argv.slice(2);
const measures = args.includes("--measures");
const engine = args.find((arg) => !arg.startsWith("--")) ?? "webkit";
if (engine !== "chromium" && engine !== "webkit") {
  console.error(`No browser ${engine}; chromium or webkit`);
  process.exit(2);
}
const only = args
  .find((arg) => arg.startsWith("--languages="))
  ?.slice("--languages=".length)
  .split(",");

const casesWith =
  args.find((arg) => arg.startsWith("--cases="))?.slice("--cases=".length) ??
  "";

const LANGUAGES = readdirSync(
  fileURLToPath(new URL("../src/i18n/locales", import.meta.url)),
)
  .filter((name) => /^[a-z]{2}(-[A-Z]{2})?$/.test(name))
  .filter((name) => !only || only.includes(name))
  .sort();

/** The sizes of `src-tauri/src/app_ports/main_window.rs`; as it opens,
 * History shows its list beside the chosen entry (`WIDE_FROM`), at its
 * smallest the list alone. */
const OPENING = { width: 960, height: 680 };
const SMALLEST = { width: 720, height: 600 };
/** A window made wider by hand. */
const WIDE = { width: 1160, height: 680 };
/** The smallest size with Windows' text at 150 %, which its web view zooms. */
const SMALLEST_LARGE_TEXT = { width: 480, height: 400 };

const PROFILES: ProfileSpec[] = [
  { id: "profile_1795300000001", name: "Terminal" },
  { id: "profile_1795300000002", name: "Chat", apps: ["com.example.chat"] },
];

const WHISPER = "Whisper Large v3 Turbo";
/** The longest name among the models on offer. */
const LONG_NAME = "Nemotron 3.5 ASR Streaming 0.6B";

/** The least width of a text of the footer that is cut off, in pixels: the
 * line that says where speech and text go and the model's name say
 * something at 7 rem (of 15 px), the others beside their sign at less. */
const LEAST_LINE = 104;
const LEAST_TEXT = 40;

type Case = {
  name: string;
  /** The main window where nothing is said. */
  window?: "settings";
  size: { width: number; height: number };
  system: System;
  profiles: ProfileSpec[];
  /** The name of the model that is there, chosen and loaded. */
  model?: string;
  /** Whether an error and a warning stand in the footer. */
  notices?: boolean;
  /** What History's job under way does. */
  job?: TranscriptionJobStatus;
  /** Whether an update waits for the Quit, the update's longest text. */
  updateAtQuit?: boolean;
  /** Whether an update comes in, whose bar gives no room. */
  updateLoading?: boolean;
  /** Every row of the sidebar has to be in sight. */
  allRows?: boolean;
  /** Narrower than a window can be made by hand: a text may be cut to
   * nothing, but no part of the footer may lie outside the window. */
  largeText?: boolean;
};

const CASES: Case[] = [
  {
    name: "settings, opening, macOS, no profile",
    window: "settings",
    size: OPENING,
    system: "macos",
    profiles: [],
    allRows: true,
  },
  {
    name: "settings, opening, Windows, no profile",
    window: "settings",
    size: OPENING,
    system: "windows",
    profiles: [],
    allRows: true,
  },
  {
    name: "settings, opening, macOS, two profiles",
    window: "settings",
    size: OPENING,
    system: "macos",
    profiles: PROFILES,
  },
  {
    name: "settings, smallest, macOS, no profile",
    window: "settings",
    size: SMALLEST,
    system: "macos",
    profiles: [],
  },
  {
    name: "settings, smallest, Windows, two profiles",
    window: "settings",
    size: SMALLEST,
    system: "windows",
    profiles: PROFILES,
  },
  {
    name: "opening, macOS, no profile",
    size: OPENING,
    system: "macos",
    profiles: [],
  },
  {
    name: "opening, Windows, two profiles, notices",
    size: OPENING,
    system: "windows",
    profiles: PROFILES,
    model: WHISPER,
    notices: true,
  },
  {
    name: "smallest, macOS, no profile",
    size: SMALLEST,
    system: "macos",
    profiles: [],
  },
  {
    name: "smallest, macOS, two profiles",
    size: SMALLEST,
    system: "macos",
    profiles: PROFILES,
    model: WHISPER,
    notices: true,
  },
  {
    name: "smallest, macOS, notices, an update at the Quit",
    size: SMALLEST,
    system: "macos",
    profiles: PROFILES,
    model: WHISPER,
    notices: true,
    updateAtQuit: true,
  },
  {
    name: "smallest, macOS, notices, a long model's name",
    size: SMALLEST,
    system: "macos",
    profiles: PROFILES,
    model: LONG_NAME,
    notices: true,
  },
  {
    name: "smallest, macOS, notices, a transcription",
    size: SMALLEST,
    system: "macos",
    profiles: PROFILES,
    model: WHISPER,
    notices: true,
    job: { state: "running", percent: 42 },
  },
  {
    name: "smallest, macOS, all of it at once",
    size: SMALLEST,
    system: "macos",
    profiles: PROFILES,
    model: LONG_NAME,
    notices: true,
    job: { state: "post_processing" },
    updateAtQuit: true,
  },
  {
    name: "smallest, macOS, all of it while an update loads",
    size: SMALLEST,
    system: "macos",
    profiles: PROFILES,
    model: LONG_NAME,
    notices: true,
    job: { state: "post_processing" },
    updateLoading: true,
  },
  {
    name: "smallest, Windows, two profiles",
    size: SMALLEST,
    system: "windows",
    profiles: PROFILES,
    model: WHISPER,
  },
  {
    name: "smallest, Windows, text at 150 %, all of it while an update loads",
    size: SMALLEST_LARGE_TEXT,
    system: "windows",
    profiles: PROFILES,
    model: LONG_NAME,
    notices: true,
    job: { state: "post_processing" },
    updateLoading: true,
    largeText: true,
  },
];

/** The smallest size with Windows' text at 125 %. */
const SMALLEST_LARGER_TEXT = { width: 576, height: 480 };
const PROFILE_PAGE = `profile/${PROFILES[0].id}/profile`;
/** Pages of the settings, with the sizes and systems to look at them in. The
 * applications of a profile are typed in on Windows and Linux only. */
const PAGES: [string, { width: number; height: number }, System][] = [
  ["defaults/workflow", OPENING, "macos"],
  ["defaults/workflow", SMALLEST, "windows"],
  ["defaults/workflow", SMALLEST_LARGER_TEXT, "windows"],
  ["defaults/postprocessing", OPENING, "macos"],
  ["defaults/postprocessing", SMALLEST, "windows"],
  ["defaults/models", WIDE, "macos"],
  ["defaults/models", OPENING, "macos"],
  ["defaults/models", OPENING, "windows"],
  ["defaults/models", SMALLEST, "macos"],
  ["defaults/models", SMALLEST, "windows"],
  ["profiles", OPENING, "windows"],
  ["profiles", SMALLEST, "windows"],
  [PROFILE_PAGE, OPENING, "windows"],
  [PROFILE_PAGE, SMALLEST, "windows"],
  [PROFILE_PAGE, SMALLEST, "linux"],
];
/** The systems the sidebar's shown row is looked for on. */
const SIDEBARS: System[] = ["macos", "windows"];
const LONG_PROMPT = "Translate into English and write it formally";
const workflowViews = JSON.parse(
  readFileSync(
    new URL(
      "../src/components/settings/workflow/testdata/views.json",
      import.meta.url,
    ),
    "utf8",
  ),
) as Record<string, WorkflowView>;

/** A way through the diagram by keyboard: to the longest sentences, and
 * larger. */
const WALK = [
  ...["Home", "ArrowRight", "ArrowRight", "ArrowRight", "ArrowDown"],
  ...["ArrowDown", "ArrowRight", "ArrowRight", "+", "+", "+", "ArrowDown"],
  ...["ArrowRight", "ArrowLeft", "ArrowLeft", "Home"],
];

/** Two notices as the backend tells them: a server away, no microphone. */
const NOTICES = [
  { code: "RecordingFailed", level: "error", source: "dictation" },
  { code: "ServerDidNotTranscribe", level: "warning", source: "model" },
].map((notice) => ({ ...notice, detail: null, cause: "person" }));

type Measure = {
  /** How many pixels of the sidebar's tree lie out of sight. */
  navHidden: number;
  /** The rows not wholly in sight. */
  rowsHidden: string[];
  /** Whether the edge with hidden rows says that the tree goes on. */
  hint: boolean;
  /** The sidebar's headings that take two lines. */
  rowsWrapped: string[];
  /** History's head: the height of its row, and what's wrong in it. */
  head: number;
  headFaults: string[];
  /** How many lines the search's fields take. */
  searchLines: number;
  /** What of the footer lies outside the window or takes two lines. */
  footerFaults: string[];
  /** The footer's texts that are cut off, each with the width it has left;
   * `line`: the one that says where speech and text go, or the model's
   * name. */
  footerCut: { text: string; width: number; line: boolean }[];
  /** Texts cut off: how many pixels are missing, and whether the whole text
   * can be read by pointing at it and by a screen reader. */
  cut: { text: string; missing: number; whole: boolean }[];
};

/** Runs in the page. */
const measure = (): Measure => {
  const box = (element: Element) => element.getBoundingClientRect();
  // The settings' tree; the main window has none.
  const nav = document.querySelector("nav");
  const seen = nav ? box(nav) : new DOMRect();
  const rows = [...(nav?.querySelectorAll("button") ?? [])];
  const rowsHidden = rows
    .filter((row) => {
      const { top, bottom } = box(row);
      return top < seen.top - 0.5 || bottom > seen.bottom + 0.5;
    })
    .map((row) => row.title);
  const below = rowsHidden.length > 0;
  const hintBelow = document.querySelector('[data-more="below"]');

  /** The lines an element's text takes. */
  const linesOf = (element: Element): number => {
    const tops: number[] = [];
    const texts = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    while (texts.nextNode()) {
      const range = document.createRange();
      range.selectNodeContents(texts.currentNode);
      for (const rect of range.getClientRects()) {
        if (rect.width < 1) continue;
        if (!tops.some((top) => Math.abs(top - rect.top) < rect.height / 2))
          tops.push(rect.top);
      }
    }
    return tops.length;
  };
  const rowsWrapped = rows
    .filter((row) => {
      const text = row.querySelector("span");
      return text !== null && linesOf(text) > 1;
    })
    .map((row) => row.title);

  const page = document.querySelector("[data-scrolls-page]") as HTMLElement;
  // History's head: the row that holds the title and the last button before
  // the search's first field.
  const search = page.querySelector("input");
  let head = nav ? null : page.querySelector<HTMLElement>("h2");
  while (head?.parentElement && !head.parentElement.contains(search))
    head = head.parentElement;
  const inner = box(page);
  const headFaults: string[] = [];
  for (const button of head?.querySelectorAll("button") ?? []) {
    const name = button.textContent || button.title;
    const lines = linesOf(button);
    if (button.textContent && lines > 1)
      headFaults.push(`${name}: ${lines} lines`);
    const { left, right } = box(button);
    if (left < inner.left || right > inner.right)
      headFaults.push(`${name}: out of the page`);
  }

  // History's search is the main window's.
  const fields = nav
    ? []
    : [...page.querySelectorAll("input")].filter((input) => input.placeholder);
  const fieldTops = new Set(fields.map((input) => Math.round(box(input).top)));

  // The footer: the row that holds the model's state at the window's bottom.
  const footerFaults: string[] = [];
  const footer = document.querySelector("[data-footer]");
  for (const part of footer?.querySelectorAll("button, span") ?? []) {
    if (part.closest(".sr-only")) continue;
    const { left, right } = box(part);
    const text = part.textContent ?? "";
    if (left < 0 || right > innerWidth + 0.5)
      footerFaults.push(`${text}: out of the window`);
    if (linesOf(part) > 1) footerFaults.push(`${text}: ${linesOf(part)} lines`);
  }
  const footerCut: Measure["footerCut"] = [];
  for (const part of footer?.querySelectorAll<HTMLElement>("*") ?? []) {
    if (getComputedStyle(part).textOverflow !== "ellipsis") continue;
    if (part.scrollWidth <= part.clientWidth) continue;
    footerCut.push({
      text: part.textContent ?? "",
      width: Math.round(box(part).width),
      line: part.closest("[data-keeps-width]") !== null,
    });
  }

  const cut: Measure["cut"] = [];
  for (const element of document.querySelectorAll<HTMLElement>("body *")) {
    const style = getComputedStyle(element);
    if (style.textOverflow !== "ellipsis" && style.webkitLineClamp === "none")
      continue;
    const missing = Math.max(
      element.scrollWidth - element.clientWidth,
      element.scrollHeight - element.clientHeight,
    );
    if (missing <= 0) continue;
    // Some controls take their title only as the mouse comes.
    element.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    element.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    const text = (element.textContent ?? "").trim();
    // Cut text is whole for a screen reader, which reads the element's
    // text, not its box; pointing gives a title.
    const titled = element.closest("[title]");
    cut.push({
      text,
      missing,
      whole: (titled?.getAttribute("title") ?? "").includes(text),
    });
  }

  return {
    navHidden: nav ? Math.max(0, nav.scrollHeight - nav.clientHeight) : 0,
    rowsHidden,
    hint: !below || hintBelow !== null,
    rowsWrapped,
    head: head ? Math.round(box(head).height) : 0,
    headFaults,
    searchLines: fieldTops.size,
    footerFaults,
    footerCut,
    cut,
  };
};

/** What History was dictated in, made up, for the lists of its search. */
const SOME_APP = { kind: "id", id: "com.example.letters" };
const HISTORY_APPS = [
  { app: SOME_APP, name: "Letters", count: 1240 },
  {
    app: { kind: "id", id: "com.example.tables" },
    name: "Spreadsheets",
    count: 9,
  },
];
const HISTORY_WINDOWS = [
  "Meeting notes, planning round with the whole team and all of the suppliers",
  "Letter to Ada about the summer party",
  "Budget 2027 – first draft",
  ...Array.from({ length: 40 }, (_, i) => `Garden plan ${i}`),
].map((title) => ({
  window: { kind: "window", app: SOME_APP, title },
  app_name: "Letters",
  count: 12,
}));

/** Chooses two apps and three windows, and opens each list in turn. */
const chosenFaults = async (page: Page): Promise<string[]> => {
  const field = (index: number) =>
    page.locator("[data-history-search] input[role=combobox]").nth(index);
  const faults: string[] = [];
  for (const [index, count] of [
    [0, 2],
    [1, 3],
  ]) {
    await field(index).click();
    for (let i = 0; i < count; i++) {
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("Enter");
    }
    faults.push(...(await page.evaluate(measureChosen)));
    await page.keyboard.press("Escape");
  }
  const marks = await page.locator("[data-history-search] li").count();
  if (marks !== 5) faults.push(`${marks} marks instead of 5`);
  return faults;
};

/** Runs in the page: what of the marks and the open list doesn't fit. */
const measureChosen = (): string[] => {
  const faults: string[] = [];
  const page = document.querySelector("[data-scrolls-page]") as HTMLElement;
  const inner = page.getBoundingClientRect();
  for (const mark of document.querySelectorAll("[data-history-search] li")) {
    const { left, right } = mark.getBoundingClientRect();
    const text = mark.querySelector("[data-may-cut]") as HTMLElement;
    if (left < inner.left || right > inner.right)
      faults.push(`mark out of the page: ${mark.textContent}`);
    if (
      text.scrollWidth > text.clientWidth ||
      text.scrollHeight > text.clientHeight
    )
      faults.push(`mark cut: ${mark.textContent}`);
  }
  const list = document.querySelector("[role=listbox]");
  if (!list) return [...faults, "no list opened"];
  const { left, right, bottom } = list.getBoundingClientRect();
  if (left < 0 || right > innerWidth || bottom > innerHeight)
    faults.push("the open list reaches out of the window");
  return faults;
};

/** Runs in the page: each placeholder of the content area with the pixels
 * its field has left over for it, less than none where it is cut off. */
const measurePlaceholders = (): { text: string; left: number }[] => {
  const page = document.querySelector("[data-scrolls-page]") as HTMLElement;
  const ruler = document.createElement("span");
  ruler.style.cssText = "position:absolute;visibility:hidden;white-space:pre";
  document.body.append(ruler);
  const found = [...page.querySelectorAll("input")]
    .filter((input) => input.placeholder)
    .map((input) => {
      const style = getComputedStyle(input);
      ruler.style.font = style.font;
      ruler.style.letterSpacing = style.letterSpacing;
      ruler.textContent = input.placeholder;
      const room =
        input.clientWidth -
        parseFloat(style.paddingLeft) -
        parseFloat(style.paddingRight);
      const left = Math.floor(room - ruler.getBoundingClientRect().width);
      return { text: input.placeholder, left };
    });
  ruler.remove();
  return found;
};

type Placeholders = ReturnType<typeof measurePlaceholders>;

const placeholderFaults = (found: Placeholders): string[] =>
  found
    .filter(({ left }) => left < 0)
    .map(({ text, left }) => `placeholder cut: ${text}: ${-left}`);

/** Runs in the page: the sidebar's row of the page shown, how many pixels of
 * it lie outside the tree's box and how many under an arrow. */
const measureShownRow = () => {
  const nav = document.querySelector("nav") as HTMLElement;
  const row = nav.querySelector('[aria-current="page"]') as HTMLElement;
  const { top, bottom } = row.getBoundingClientRect();
  const seen = nav.getBoundingClientRect();
  const outside = Math.max(0, seen.top - top, bottom - seen.bottom);
  const under = [...document.querySelectorAll("[data-more]")].map((arrow) => {
    const sign = arrow.getBoundingClientRect();
    return Math.min(bottom, sign.bottom) - Math.max(top, sign.top);
  });
  return {
    name: row.title,
    index: [...nav.querySelectorAll("button")].indexOf(
      row as HTMLButtonElement,
    ),
    outside: Math.round(outside),
    under: Math.round(Math.max(0, ...under)),
  };
};

/** Runs in the page: what is wrong on a page of the settings; `roomy`: the
 * window has room for the filters beside the search for models. */
const measurePage = (roomy: boolean): string[] => {
  const root = document.documentElement;
  const faults: string[] = [];
  const down = root.scrollHeight - innerHeight;
  const across = root.scrollWidth - innerWidth;
  if (down > 0) faults.push(`the window scrolls down by ${down} px`);
  if (across > 0) faults.push(`the window scrolls sideways by ${across} px`);
  const page = document.querySelector("[data-scrolls-page]") as HTMLElement;
  const search = page.querySelector('label:has(input[type="search"])');
  const bar = search?.parentElement;
  const filters = bar?.querySelectorAll("button") ?? [];
  for (const filter of filters) {
    const { left, right, top } = filter.getBoundingClientRect();
    const inner = bar!.getBoundingClientRect();
    if (left < inner.left || right > inner.right)
      faults.push(`${filter.textContent}: out of the bar`);
    const { top: from, height } = search!.getBoundingClientRect();
    if (roomy && top > from + height / 2)
      faults.push(`${filter.textContent}: under the search`);
  }
  for (const part of [
    ...document.querySelectorAll("[data-workflow-bar] > *"),
    ...document.querySelectorAll("[data-picture-bar] > *"),
    ...filters,
  ]) {
    const { right } = part.getBoundingClientRect();
    if (right > page.getBoundingClientRect().right)
      faults.push(`${part.textContent}: out of the page`);
    if (part.hasAttribute("data-help")) continue;
    const range = document.createRange();
    range.selectNodeContents(part);
    const lines = new Set(
      [...range.getClientRects()].map((rect) => Math.round(rect.top)),
    ).size;
    if (lines > 1) faults.push(`${part.textContent}: ${lines} lines`);
  }
  for (const element of page.querySelectorAll<HTMLElement>("*")) {
    if (getComputedStyle(element).textOverflow !== "ellipsis") continue;
    if (element.scrollWidth <= element.clientWidth) continue;
    element.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    element.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    const text = (element.textContent ?? "").trim();
    const title = element.closest("[title]")?.getAttribute("title") ?? "";
    if (!title.includes(text)) faults.push(`cut without a hint: ${text}`);
  }
  return faults;
};

/** What a button above the diagram of the page Workflow opened: whether it
 * lies in the window and holds nothing wider than itself. */
const measurePanel = (): string[] => {
  const panel = document.querySelector('[role="dialog"][aria-modal="true"]');
  if (!panel) return ["nothing opened"];
  const name = panel.querySelector("h2")?.textContent;
  const { left, top, right, bottom } = panel.getBoundingClientRect();
  const faults: string[] = [];
  if (left < 0 || top < 0 || right > innerWidth || bottom > innerHeight)
    faults.push(`${name}: out of the window`);
  for (const part of panel.querySelectorAll("*")) {
    const lies = part.getBoundingClientRect();
    if (lies.width > 1 && (lies.right > right + 1 || lies.left < left - 1))
      faults.push(`${name}: ${part.textContent?.slice(0, 40)}: out of it`);
  }
  return faults;
};

/** Whether the sentence above the diagram and the part of it the keyboard
 * stands on lie wholly in sight, neither over the other. */
const measureStand = (): string[] => {
  const page = document
    .querySelector("[data-scrolls-page]")!
    .getBoundingClientRect();
  const says = document.querySelector('[data-testid="workflow-stand"]')!;
  const part = document.querySelector("[data-stands]");
  if (!part) return ["the keyboard stands nowhere in the diagram"];
  const [line, at] = [says, part].map((one) => one.getBoundingClientRect());
  const faults: string[] = [];
  // Half a pixel is a rounding, not a fault.
  if (line.top < page.top - 0.5 || line.bottom > page.bottom + 0.5)
    faults.push(`out of sight: ${says.textContent}`);
  if (at.top < line.bottom - 0.5 || at.bottom > page.bottom + 0.5)
    faults.push(`not wholly in sight at: ${says.textContent}`);
  return faults;
};

const outOfWindow = (found: Measure): string[] =>
  found.footerFaults
    .filter((fault) => fault.endsWith("out of the window"))
    .map((text) => `footer: ${text}`);

const faultsOf = (
  test: Case,
  found: Measure,
  placeholders: Placeholders,
): string[] => [
  ...(test.allRows && found.rowsHidden.length > 0
    ? [`${found.navHidden} px hide ${found.rowsHidden.join(", ")}`]
    : []),
  ...(found.hint ? [] : ["nothing says that the sidebar goes on"]),
  ...found.headFaults,
  ...found.footerFaults.map((text) => `footer: ${text}`),
  ...found.footerCut
    .filter(({ width, line }) => width < (line ? LEAST_LINE : LEAST_TEXT))
    .map(({ text, width }) => `footer: only ${width} px left of ${text}`),
  ...placeholderFaults(placeholders),
  ...found.cut
    .filter(({ whole }) => !whole)
    .map(({ text, missing }) => `cut without a hint: ${text}: ${missing}`),
];

const { server, origin } = serveBuild();
const browser = await { chromium, webkit }[engine].launch();

const open = async (
  test: Case,
  language: string,
  shown?: string,
): Promise<Page> => {
  const context = await browser.newContext({ viewport: test.size });
  const answers = {
    ...answersWith(true, {
      app: {
        app_language: language,
        selected_model: test.model ? "model" : "",
        ...(shown
          ? {
              start_page: "last_shown",
              last_shown_page: shown,
              post_process_prompts: [
                // The second runs alone, which its row says in a badge.
                { id: "prompt_1795300000001", name: "Tone", prompt: "Mend." },
                {
                  id: "prompt_1795300000002",
                  name: LONG_PROMPT,
                  prompt: "Translate: ${output}",
                },
              ],
            }
          : {}),
      },
      ...(shown
        ? {
            defaults: {
              post_process_prompt_order: [
                { id: "prompt_1795300000001", active: true },
                { id: "prompt_1795300000002", active: true },
              ],
            },
          }
        : {}),
      profiles: test.profiles,
    }),
    "plugin:os|locale": language,
    // Every system offers DanyWhere itself for a profile; only macOS lists
    // others, so elsewhere the field for a typed name stands beside it.
    list_applications: [
      { id: "com.yaccob.danywhere", name: "DanyWhere", running: true },
      ...(test.system === "macos"
        ? [{ id: "com.apple.Notes", name: "Notes", running: false }]
        : []),
    ],
    get_history_apps: HISTORY_APPS,
    get_history_windows: HISTORY_WINDOWS,
    get_workflow_view: workflowViews[`factory-${test.system}`],
    get_workflow_editing: editingOfView(
      workflowViews[`factory-${test.system}`],
    ),
    ...(test.model
      ? {
          get_available_models: [modelInfo("model", test.model)],
          get_current_model: "model",
          get_transcription_model_status: "model",
          get_dictation_place: { kind: "local", model: test.model },
          get_dictation_text_to: [{ kind: "provider", name: "OpenRouter" }],
        }
      : {}),
    ...(test.notices ? { get_active_notices: NOTICES } : {}),
    ...(test.job
      ? { get_transcription_jobs: [{ entry_id: 1, status: test.job }] }
      : {}),
    ...(test.updateAtQuit
      ? {
          get_update_load: {
            state: "loaded",
            version: "0.12.0",
            when: "at_quit",
            failed_before: null,
          },
        }
      : {}),
    ...(test.updateLoading
      ? {
          get_update_load: {
            state: "loading",
            version: "0.12.0",
            received_kb: 4200,
            percent: 42,
            when: "after_dictation",
          },
        }
      : {}),
  };
  await context.addInitScript(
    installBackend(test.window ?? "main", answers, test.system),
  );
  const page = await context.newPage();
  await page.goto(`${origin}/`);
  // In a window narrowed by larger text the sidebar opens from a button.
  await page.waitForSelector(test.window ? "nav button" : "[data-footer]", {
    state: "attached",
    timeout: 60000,
  });
  await page.waitForFunction(
    (tag) => document.documentElement.lang === tag,
    language,
  );
  if (!test.window || shown)
    await page.waitForSelector(
      shown === "defaults/workflow"
        ? '[data-testid="workflow-picture"] svg'
        : "[data-scrolls-page] input",
    );
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  await page.waitForTimeout(150);
  return page;
};

/** Two frames: what a change brought about is drawn and has scrolled. */
const drawn = (page: Page): Promise<void> =>
  page.evaluate(
    () =>
      new Promise<void>((done) =>
        requestAnimationFrame(() => requestAnimationFrame(() => done())),
      ),
  );

const pictures = args
  .find((arg) => arg.startsWith("--pictures="))
  ?.slice("--pictures=".length);

let failed = 0;
let total = 0;

/** Looks at one thing in every language, a few at a time, and prints what
 * is wrong (and with `--measures` the numbers) in the languages' order. */
const inEachLanguage = async (
  look: (language: string) => Promise<{ faults: string[]; found: unknown }>,
): Promise<void> => {
  const waiting = LANGUAGES.map((language, index) => ({ language, index }));
  const results: Awaited<ReturnType<typeof look>>[] = [];
  const work = async () => {
    for (let next = waiting.shift(); next; next = waiting.shift())
      results[next.index] = await look(next.language);
  };
  await Promise.all(Array.from({ length: 4 }, work));
  results.forEach(({ faults, found }, index) => {
    total++;
    if (faults.length > 0) failed++;
    const language = LANGUAGES[index];
    if (measures) console.log(`  ${language} ${JSON.stringify(found)}`);
    for (const fault of faults) console.log(`  ${language} ✗ ${fault}`);
  });
};

const picture = async (page: Page, name: string): Promise<void> => {
  if (!pictures) return;
  const file = `${name.replaceAll(/[ ,/]+/g, "-")}.png`;
  await page.screenshot({ path: `${pictures}/${file}` });
};

for (const test of CASES) {
  if (!test.name.includes(casesWith)) continue;
  console.log(`\n${test.name} (${test.size.width} × ${test.size.height})`);
  await inEachLanguage(async (language) => {
    const page = await open(test, language);
    const found = await page.evaluate(measure);
    const placeholders = await page.evaluate(measurePlaceholders);
    await picture(page, `${test.name}-${language}`);
    // History's search is the main window's.
    const searched = !test.window && !test.largeText;
    const chosen = searched ? await chosenFaults(page) : [];
    if (searched) await picture(page, `${test.name}-${language}-chosen`);
    await page.context().close();
    const faults = test.largeText
      ? outOfWindow(found)
      : [...faultsOf(test, found, placeholders), ...chosen];
    return { faults, found: { ...found, placeholders } };
  });
}

for (const [shown, size, system] of PAGES) {
  const name = `${shown.replaceAll("/", " ")}, ${system}`;
  if (!name.includes(casesWith)) continue;
  console.log(`\n${name} (${size.width} × ${size.height})`);
  // The pages of the profiles need some.
  const profiles = shown.startsWith("profile") ? PROFILES : [];
  await inEachLanguage(async (language) => {
    const test: Case = {
      name,
      window: "settings",
      size,
      system,
      profiles,
      model: WHISPER,
    };
    const page = await open(test, language, shown);
    const placeholders = await page.evaluate(measurePlaceholders);
    const faults = [
      ...(await page.evaluate(measurePage, size.width >= OPENING.width)),
      ...placeholderFaults(placeholders),
    ];
    await picture(page, `${name}-${size.width}-${language}`);
    if (shown === "defaults/workflow") {
      const opens = page.locator("[data-workflow-bar] [aria-haspopup]");
      const count = await opens.count();
      if (count !== 4) faults.push(`${count} buttons open something, not 4`);
      for (let i = 0; i < count; i++) {
        await opens.nth(i).click();
        await drawn(page);
        faults.push(...(await page.evaluate(measurePanel)));
        await picture(page, `${name}-${size.width}-${language}-opened${i + 1}`);
        await page.keyboard.press("Escape");
      }
      await page.locator('[data-testid="workflow-picture"]').focus();
      for (const key of WALK) {
        await page.keyboard.press(key);
        await drawn(page);
        faults.push(...(await page.evaluate(measureStand)));
      }
      await picture(page, `${name}-${size.width}-${language}-by-keys`);
    }
    await page.context().close();
    return { faults, found: { placeholders } };
  });
}

for (const system of SIDEBARS) {
  const name = `the sidebar's row of the page shown, ${system}`;
  if (!name.includes(casesWith)) continue;
  console.log(`\n${name} (${SMALLEST.width} × ${SMALLEST.height})`);
  await inEachLanguage(async (language) => {
    const test: Case = {
      name,
      window: "settings",
      size: SMALLEST,
      system,
      profiles: PROFILES,
    };
    const page = await open(test, language);
    const faults: string[] = [];
    const look = async (when: string) => {
      const row = await page.evaluate(measureShownRow);
      if (row.outside > 0)
        faults.push(`${row.name} ${when}: ${row.outside} px out of sight`);
      else if (row.under > 0)
        faults.push(`${row.name} ${when}: ${row.under} px under an arrow`);
      return row;
    };
    const rows = () =>
      page.evaluate(() => document.querySelectorAll("nav button").length);
    await page.click("nav button:last-child"); // Not the first one's page.
    await drawn(page);
    // Each page once, a profile's too, which its row opens: the row after
    // the one shown is the next.
    let pages = 0;
    for (
      let next = 0;
      next < (await rows());
      next = (await page.evaluate(measureShownRow)).index + 1
    ) {
      pages++;
      // Asked for from outside the tree (the tray, a key) while it stands
      // at its other end.
      await page.evaluate((index) => {
        const nav = document.querySelector("nav") as HTMLElement;
        const all = nav.querySelectorAll("button");
        nav.scrollTop = index < all.length / 2 ? nav.scrollHeight : 0;
        all[index].click();
      }, next);
      await drawn(page);
      await look("after the change to it");

      await page.setViewportSize(OPENING);
      await drawn(page);
      await look("in the larger window");
      await page.setViewportSize(SMALLEST);
      await drawn(page);
      await look("in the window made smaller");

      // A page loaded anew shows the one it showed (`lib/shownPage.ts`), the
      // way a start with the page shown last goes.
      await page.reload();
      await page.waitForSelector('nav [aria-current="page"]');
      await page.waitForFunction(
        (tag) => document.documentElement.lang === tag,
        language,
      );
      await page.evaluate(() => document.fonts.ready.then(() => undefined));
      await drawn(page);
      await look("after a start");
    }

    // About shows, the last one: somebody looks at the tree's beginning.
    await page.evaluate(() => {
      (document.querySelector("nav") as HTMLElement).scrollTop = 0;
    });
    await page.waitForTimeout(150);
    const top = await page.evaluate(
      () => (document.querySelector("nav") as HTMLElement).scrollTop,
    );
    if (top > 0) faults.push(`scrolled by hand to 0, stands at ${top}`);
    await page.context().close();
    return { faults, found: { pages } };
  });
}

await browser.close();
server.stop();

console.log(`\n${total - failed} of ${total} cases fit.`);
process.exit(failed > 0 ? 1 : 0);
