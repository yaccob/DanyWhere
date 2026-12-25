// DanyWhere: looks at every page of the built windows as large as ⌘+ makes
// them (`danywhere_core::window_zoom`), after `bun run build`:
//
//   bun scripts/check-window-sizes-in-browser.ts [webkit|chromium]
//     [--languages=de,bg] [--cases=models] [--pictures=<folder>]
//
// At 200 % the smallest window (`WINDOW_MIN_SIZE`, 720 × 600) has 360 × 300 of
// the page's pixels, the smallest editor (`EDITOR_MIN_SIZE`) 180 × 140, which is
// how the web view lays the page out and how this script opens it: a page that is
// whole there is whole at every size between.
// At 85 %, the smallest, it only looks whether something small to press gets
// too small.
//
// On every page of the settings, in History, in the manual and in each step
// of the first setup, in every language, nothing may
//
// - make the whole window scroll, or its content scroll sideways;
// - lie outside the page's width where nobody can scroll to it;
// - lie under something else, a control or a text;
// - be cut off without pointing at it saying it whole.
//
// Then it presses every button there: what opens, a dialog, a list or an
// explanation, has to lie in the window and hold to the same, and its last
// button has to be within reach. That part looks at a few languages with
// long words only, unless `--languages` names others.
//
// What it doesn't prove is what `check-window-fit-in-browser.ts` doesn't
// either: the fonts are this computer's.
import { mkdirSync, readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium, webkit, type Page } from "playwright";
import type { HistoryEntry } from "../src/bindings";
import { modelInfo, type ProfileSpec } from "../src/test/fixtures";
import {
  APPLICATION_PAGES,
  DEFAULTS_PAGES,
  PROFILE_PAGES,
} from "../src/lib/navigation";
import {
  answersWith,
  installBackend,
  serveBuild,
  type System,
} from "./built-window";

const args = process.argv.slice(2);
const option = (name: string) =>
  args.find((arg) => arg.startsWith(`--${name}=`))?.slice(name.length + 3);
const engine = args.find((arg) => !arg.startsWith("--")) ?? "webkit";
if (engine !== "chromium" && engine !== "webkit") {
  console.error(`No browser ${engine}; chromium or webkit`);
  process.exit(2);
}
const only = option("languages")?.split(",");
const casesWith = option("cases") ?? "";
const pictures = option("pictures");
if (pictures) mkdirSync(pictures, { recursive: true });

const LANGUAGES = readdirSync(
  fileURLToPath(new URL("../src/i18n/locales", import.meta.url)),
)
  .filter((name) => /^[a-z]{2}(-[A-Z]{2})?$/.test(name))
  .filter((name) => !only || only.includes(name))
  .sort();
/** Those in which every button is pressed. */
const PRESSED = only ?? ["ar", "bg", "de"];

type Size = { width: number; height: number };
/** The smallest window at 200 %, at 115 % (just narrower than at 100 %) and at
 * 85 %. */
const sizesOf = (window: Shown["window"]): [Size, Size, Size] =>
  window === "editor"
    ? [
        { width: 180, height: 140 },
        { width: 313, height: 243 },
        { width: 423, height: 329 },
      ]
    : [
        { width: 360, height: 300 },
        { width: 626, height: 521 },
        { width: 847, height: 706 },
      ];
/** The least a thing to press may measure on the screen at 85 %, in points:
 * its width and height together with the room free around it are more. */
const LEAST_PRESSED = 11;

const PROFILES: ProfileSpec[] = [
  { id: "profile_1795300000001", name: "Terminal" },
  {
    id: "profile_1795300000002",
    name: "Correspondence with the suppliers",
    apps: ["com.example.chat"],
  },
];
const SETUP = [
  "welcome",
  "where",
  "signIn",
  "model",
  "permissions",
  "demo",
  "try",
  "postProcessSetup",
  "done",
];

type Shown = (
  | { window: "settings"; page: string }
  | { window: "main"; setup?: string }
  | { window: "manual" }
  | {
      window: "editor";
      /** What its search finds, with the bar open. */
      find?: string;
    }
) & {
  /** What the backend answers for this case alone. */
  answers?: Record<string, unknown>;
  /** The profiles of this case, where they are others. */
  profiles?: ProfileSpec[];
};
/** One more shown at a returning person's start, in the setup's frame. */
const RETURNING = "returning";
const NOTICES = [
  { code: "RecordingFailed", level: "error", source: "dictation" },
  { code: "ServerDidNotTranscribe", level: "warning", source: "model" },
].map((notice) => ({ ...notice, detail: null, cause: "person" }));
const CASES: [string, Shown][] = [
  ["history", { window: "main" }],
  [
    "history with notices, secure input and an update",
    {
      window: "main",
      answers: {
        get_active_notices: NOTICES,
        get_secure_input_status: {
          enabled: true,
          sustained: true,
          culprit_pid: 4711,
          culprit_name: "Terminal",
          fallback_active: false,
          covered_bindings: [],
          degraded_bindings: [],
          uncovered_bindings: ["cancel"],
          recorder_blocked: false,
        },
        get_update_load: {
          state: "loaded",
          version: "0.12.0",
          when: "at_quit",
          failed_before: null,
        },
      },
    },
  ],
  [
    "history with the news",
    {
      window: "main",
      answers: {
        get_news_after_update: {
          versions: ["0.12.0", "0.11.1"].map((version) => ({
            version,
            date: "2026-12-20",
            markdown:
              "## Larger and smaller\n\nEvery window has its own size, and `Ctrl+Shift+PageDown` is one long word.\n\n- One point of a list that goes on for more than a line\n- [A link](https://example.invalid/)",
            english_instead: true,
          })),
          folded: true,
          newest_has_note: true,
        },
      },
    },
  ],
  ["the manual", { window: "manual" }],
  [
    "the editor with a long text",
    {
      window: "editor",
      answers: {
        get_editor_sheet: {
          sheet: {
            title: "A title that goes on for longer than the window is wide",
            text: "One line of a letter that somebody dictates. ".repeat(60),
          },
          cleared: null,
          set_aside: "/Users/somebody/Library/DanyWhere/sheet-unreadable.json",
        },
      },
    },
  ],
  [
    "the editor with its search",
    {
      window: "editor",
      find: "line",
      answers: {
        get_editor_sheet: {
          sheet: {
            title: "A title that goes on for longer than the window is wide",
            text: "One line of a letter that somebody dictates. ".repeat(60),
          },
          cleared: null,
          set_aside: null,
        },
      },
    },
  ],
  [
    "the offer of the server",
    {
      window: "main",
      setup: RETURNING,
      answers: {
        get_server_offer: { models: 3, size_mb: 4200, speech_here: "yes" },
      },
    },
  ],
  [
    "an old model",
    {
      window: "main",
      setup: RETURNING,
      answers: {
        get_retired_models: [
          {
            id: "model",
            name: "Whisper Large v3 Turbo",
            size_mb: 1600,
            replacement_repo: "handy-computer/whisper-large-v3-turbo-gguf",
          },
        ],
      },
    },
  ],
  ...[
    ...DEFAULTS_PAGES.map((page) => `defaults/${page}`),
    "profiles",
    ...PROFILE_PAGES.map((page) => `profile/${PROFILES[0].id}/${page}`),
    ...APPLICATION_PAGES.map((page) => `application/${page}`),
    "about",
  ].map((page): [string, Shown] => [
    page.replace(/profile_\d+/, "one"),
    { window: "settings", page },
  ]),
  [
    "the question before a profile follows the defaults",
    {
      window: "settings",
      page: `profile/${PROFILES[1].id}/workflow`,
      profiles: [
        {
          ...PROFILES[1],
          own: ["post_process_mode"],
          values: { post_process_mode: "always" },
        },
      ],
      answers: {
        get_workflows_replaced_by: {
          layers: ["default", PROFILES[1].id],
          follows: [
            {
              profile: PROFILES[1].id,
              hold_ms: 300,
              changes: {
                keys: Array.from(
                  { length: 12 },
                  (_, n) => `ctrl+shift+f${n + 1}`,
                ),
                commands: true,
                hold_ms: 600,
                defaults: true,
                mode: null,
                follows_again: false,
                names: [],
                otherwise: true,
              },
            },
          ],
          undo: [],
        },
      },
    },
  ],
  ...SETUP.map((setup): [string, Shown] => [
    `setup ${setup}`,
    { window: "main", setup },
  ]),
];

const TEXT =
  "Please send the revised delivery schedule to everybody by Thursday, and ask the workshop whether the replacement parts have arrived.";
const entry = (id: number, more: Partial<HistoryEntry>): HistoryEntry => ({
  id,
  file_name: `danywhere-${id}.opus`,
  timestamp: 1_795_300_000 - id * 5_000,
  saved: id === 1,
  title: "Recording",
  transcription_text: TEXT,
  post_processed_text: null,
  post_process_prompt: null,
  post_process_requested: false,
  source_name: null,
  language: "en",
  language_source: null,
  transcription_model: "Nemotron 3.5 ASR Streaming 0.6B",
  recording_removed: false,
  versions: [
    {
      text: TEXT,
      steps: [{ by: "transcription", at: 1_795_300_000, prompt_name: null }],
    },
  ],
  window_context: {} as HistoryEntry["window_context"],
  ...more,
});
const ENTRIES = [
  entry(1, {
    post_processed_text: `${TEXT} Thank you.`,
    post_process_requested: true,
    versions: [
      ...entry(1, {}).versions,
      {
        text: `${TEXT} Thank you.`,
        steps: [{ by: "ai", at: 1_795_300_100, prompt_name: "Formal letter" }],
      },
    ],
  }),
  entry(2, { source_name: "Interview-with-the-workshop-manager.m4a" }),
];

const VIEWS = JSON.parse(
  readFileSync(
    new URL(
      "../src/components/settings/workflow/testdata/views.json",
      import.meta.url,
    ),
    "utf8",
  ),
) as Record<string, unknown>;

/** The speech models the setup offers, none of them here yet. */
const offered = (id: string, name: string) =>
  modelInfo(id, name, {
    source: {
      HuggingFace: {
        repo_id: `handy-computer/${id}-gguf`,
        revision: "main",
      },
    },
    is_downloaded: false,
  });
const OFFERED = [
  offered("parakeet-ultra", "Parakeet Ultra"),
  offered("nemotron-3.5-asr-streaming-0.6b", "Nemotron Streaming 3.5"),
  offered("whisper-large-v3-turbo", "Whisper Large v3 Turbo"),
];

/** Runs in the page: what doesn't fit, in the dialog in front, else in the
 * whole page. */
const look = (least: number): string[] => {
  const faults: string[] = [];
  const root = document.documentElement;
  const wide = innerWidth;
  const high = innerHeight;
  const dialog = [...document.querySelectorAll('[role="dialog"]')].pop();
  const within = (dialog ?? document.body) as HTMLElement;
  const name = (element: Element) =>
    (
      element.getAttribute("aria-label") ??
      element.textContent?.trim() ??
      element.tagName
    )
      .slice(0, 60)
      .replaceAll(/\s+/g, " ") || element.tagName.toLowerCase();
  if (root.scrollWidth > wide + 1)
    faults.push(`the window scrolls sideways by ${root.scrollWidth - wide}`);
  if (root.scrollHeight > high + 1)
    faults.push(`the window scrolls down by ${root.scrollHeight - high}`);

  const shows = (element: Element) => {
    // Chromium measures what a closed <details> holds as if it were open.
    if (!element.checkVisibility()) return false;
    for (let at: Element | null = element; at; at = at.parentElement) {
      const style = getComputedStyle(at);
      if (
        style.visibility === "hidden" ||
        style.opacity === "0" ||
        style.display === "none"
      )
        return false;
      if (
        at.classList.contains("sr-only") ||
        at.getAttribute("aria-hidden") === "true"
      )
        return false;
    }
    return true;
  };
  /** The nearest thing around `element` that scrolls sideways, or that
   * hides what reaches out of it. */
  const sideways = (element: Element): Element | null => {
    for (let at = element.parentElement; at; at = at.parentElement) {
      const { overflowX } = getComputedStyle(at);
      if (
        (overflowX === "auto" || overflowX === "scroll") &&
        !at.hasAttribute("data-scrolls-page")
      )
        return at;
    }
    return null;
  };

  // Nothing but a frame of its own (the diagram, a table) scrolls sideways.
  for (const element of within.querySelectorAll<HTMLElement>("*")) {
    const { overflowX, overflowY } = getComputedStyle(element);
    const own =
      element.dataset.testid === "workflow-picture" ||
      element.hasAttribute("data-scrolls-sideways");
    if (
      !own &&
      overflowY !== "visible" &&
      overflowX !== "hidden" &&
      overflowX !== "clip" &&
      element.clientWidth > 0 &&
      element.scrollWidth > element.clientWidth + 1 &&
      !["INPUT", "TEXTAREA"].includes(element.tagName)
    )
      faults.push(
        `scrolls sideways by ${element.scrollWidth - element.clientWidth}: ${element.className.slice(0, 80)}`,
      );
  }

  const controls = [
    ...within.querySelectorAll<HTMLElement>(
      "button, input, select, textarea, a[href], [role=button], [role=switch], [role=combobox]",
    ),
  ].filter((control) => shows(control) && !control.closest("[inert]"));
  for (const control of controls) {
    // A picture's own marks lie in it, however large it is.
    if (sideways(control)) continue;
    const box = control.getBoundingClientRect();
    if (box.width < 1 || box.height < 1) continue;
    if (box.left < -0.5 || box.right > wide + 0.5) {
      faults.push(`outside the window: ${name(control)}`);
      continue;
    }
    if (least > 0) {
      // A slider's track is thin, its thumb isn't.
      if ((control as HTMLInputElement).type === "range") continue;
      if (box.width < least || box.height < least)
        faults.push(
          `only ${Math.round(box.width)} × ${Math.round(box.height)}: ${name(control)}`,
        );
      continue;
    }
    // Brought into sight, its middle has to be its own.
    control.scrollIntoView({ block: "center", inline: "nearest" });
    const now = control.getBoundingClientRect();
    const x = (now.left + now.right) / 2;
    const y = (now.top + now.bottom) / 2;
    if (y < 0 || y > high) {
      faults.push(`out of reach: ${name(control)}`);
      continue;
    }
    const top = document.elementFromPoint(x, y);
    const label = control.closest("label");
    if (
      top &&
      !control.contains(top) &&
      !top.contains(control) &&
      !(label && label.contains(top)) &&
      getComputedStyle(control).pointerEvents !== "none"
    )
      faults.push(`${name(control)} lies under ${name(top)}`);
  }
  if (least > 0) return [...new Set(faults)];

  // Texts: whole, inside the window and on nothing else.
  type Text = { text: string; box: DOMRect; of: Element };
  const texts: Text[] = [];
  const walker = document.createTreeWalker(within, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const of = walker.currentNode.parentElement;
    const text = (walker.currentNode.textContent ?? "").trim();
    if (!of || !text || !shows(of) || of.closest("svg, option, [inert]"))
      continue;
    const frame = sideways(of);
    if (frame) continue;
    const range = document.createRange();
    range.selectNodeContents(walker.currentNode);
    for (const box of range.getClientRects())
      if (box.width > 1) texts.push({ text, box, of });
  }
  const cut = (of: Element): Element | null => {
    for (let at: Element | null = of; at; at = at.parentElement) {
      const style = getComputedStyle(at);
      if (
        style.overflowX !== "visible" &&
        style.overflowX !== "auto" &&
        (style.textOverflow === "ellipsis" || style.webkitLineClamp !== "none")
      )
        return at;
    }
    return null;
  };
  /** Whether what one reads at `text` is within what scrolls around it. */
  const seen = ({ box, of }: Text): boolean => {
    for (let at = of.parentElement; at; at = at.parentElement) {
      const { overflowX, overflowY } = getComputedStyle(at);
      if (overflowX === "visible" && overflowY === "visible") continue;
      const own = at.getBoundingClientRect();
      if (
        box.bottom <= own.top + 2 ||
        box.top >= own.bottom - 2 ||
        box.right <= own.left + 2 ||
        box.left >= own.right - 2
      )
        return false;
    }
    return true;
  };
  for (const { text, box, of } of texts) {
    if (!cut(of) && (box.left < -1 || box.right > wide + 1))
      faults.push(`text outside the window: ${text.slice(0, 60)}`);
  }
  const visible = texts.filter(seen);
  for (let i = 0; i < visible.length; i++) {
    for (let k = i + 1; k < visible.length; k++) {
      const [a, b] = [visible[i], visible[k]];
      if (a.of === b.of || a.of.contains(b.of) || b.of.contains(a.of)) continue;
      if (cut(a.of) || cut(b.of)) continue;
      const across =
        Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left);
      const down =
        Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top);
      // The lines of two texts may touch: letters don't fill them.
      if (across > 2 && down > Math.min(a.box.height, b.box.height) * 0.4)
        faults.push(`“${a.text.slice(0, 40)}” on “${b.text.slice(0, 40)}”`);
    }
  }
  for (const element of within.querySelectorAll<HTMLElement>("*")) {
    const style = getComputedStyle(element);
    const clamped = style.webkitLineClamp !== "none";
    if (style.textOverflow !== "ellipsis" && !clamped) continue;
    if (!shows(element) || element.hasAttribute("data-may-cut")) continue;
    // A line of History opens to its whole text.
    if (element.closest("[data-history-row]")) continue;
    if (
      element.scrollWidth <= element.clientWidth + 1 &&
      element.scrollHeight <= element.clientHeight + 1
    )
      continue;
    element.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    element.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    const text = (element.textContent ?? "").trim();
    const title = element.closest("[title]")?.getAttribute("title") ?? "";
    if (text && !title.includes(text))
      faults.push(`cut without a hint: ${text.slice(0, 60)}`);
  }
  return [...new Set(faults)];
};

/** Runs in the page: the open list or explanation that reaches out of the
 * window, if any. */
const lookAtOpened = (): string[] => {
  const faults: string[] = [];
  for (const opened of document.querySelectorAll<HTMLElement>(
    '[role="listbox"], [role="menu"], [role="tooltip"]',
  )) {
    const style = getComputedStyle(opened);
    let box = opened.getBoundingClientRect();
    if (style.visibility === "hidden" || style.opacity === "0") continue;
    if (box.width < 2 || opened.classList.contains("sr-only")) continue;
    // One that lies on the page goes along as the page scrolls.
    if (style.position !== "fixed") {
      opened.scrollIntoView({ block: "nearest" });
      box = opened.getBoundingClientRect();
    }
    if (box.left < -0.5 || box.right > innerWidth + 0.5)
      faults.push(
        `the open ${opened.getAttribute("role")} reaches out of the window sideways`,
      );
    if (box.top < -0.5 || box.bottom > innerHeight + 0.5)
      faults.push(
        `the open ${opened.getAttribute("role")} reaches out of the window: ${Math.round(box.top)} to ${Math.round(box.bottom)} of ${innerHeight}`,
      );
  }
  return faults;
};

const { server, origin } = serveBuild();
const browser = await { chromium, webkit }[engine].launch();

const open = async (
  shown: Shown,
  language: string,
  size: Size,
  system: System,
): Promise<Page> => {
  const context = await browser.newContext({ viewport: size });
  const setup = shown.window === "main" ? shown.setup : undefined;
  const answers: Record<string, unknown> = {
    ...answersWith(setup === undefined || setup === RETURNING, {
      app: {
        app_language: language,
        selected_model: "model",
        debug_mode: true,
        start_page: "last_shown",
        last_shown_page:
          shown.window === "settings" ? shown.page : "defaults/general",
        post_process_prompts: [
          { id: "prompt_1795300000001", name: "Tone", prompt: "Mend." },
          {
            id: "prompt_1795300000002",
            name: "Translate into English and write it formally",
            prompt: "Translate: ${output}",
          },
        ],
      },
      defaults: {
        post_process_prompt_order: [
          { id: "prompt_1795300000001", active: true },
          { id: "prompt_1795300000002", active: true },
        ],
      },
      profiles: shown.profiles ?? PROFILES,
    }),
    "plugin:os|locale": language,
    get_workflow_view: VIEWS[`factory-${system}`],
    get_available_models: [
      modelInfo("model", "Whisper Large v3 Turbo"),
      modelInfo("other", "Nemotron 3.5 ASR Streaming 0.6B"),
    ],
    get_current_model: "model",
    get_transcription_model_status: "model",
    get_dictation_place: { kind: "local", model: "Whisper Large v3 Turbo" },
    get_dictation_text_to: [{ kind: "provider", name: "OpenRouter" }],
    get_history_entries: { entries: ENTRIES, has_more: false },
    search_history_entries: { entries: ENTRIES, has_more: false },
    count_history_to_clear: {
      entries: 1240,
      saved: 3,
      newest: 1,
      set_aside: 0,
    },
    ...shown.answers,
  };
  if (setup && setup !== RETURNING)
    Object.assign(answers, {
      get_available_models: OFFERED,
      get_speech_devices: { devices: [], gpu: true },
      // The page that asks for them shows only while one is missing.
      ...(setup === "permissions"
        ? {
            "plugin:macos-permissions|check_accessibility_permission": false,
            "plugin:macos-permissions|check_microphone_permission": false,
          }
        : {}),
    });
  await context.addInitScript(installBackend(shown.window, answers, system));
  if (setup && setup !== RETURNING)
    await context.addInitScript(
      `localStorage.setItem("handy.onboarding", ${JSON.stringify(JSON.stringify({ step: setup, languages: ["de", "en"], way: setup === "signIn" ? "server" : "local" }))})`,
    );
  const page = await context.newPage();
  // A busy computer takes long to lay out a page.
  page.setDefaultTimeout(90000);
  await page.goto(`${origin}/`);
  await page.waitForSelector(
    setup
      ? "[data-onboarding] button"
      : shown.window === "manual"
        ? "iframe"
        : shown.window === "editor"
          ? "textarea"
          : "[data-scrolls-page]",
    { timeout: 90000 },
  );
  await page.waitForFunction(
    (tag) => document.documentElement.lang === tag,
    language,
  );
  if (shown.window === "manual")
    await page.frameLocator("iframe").locator("h1").first().waitFor();
  if (shown.window === "settings" && shown.page.endsWith("workflow"))
    await page.waitForSelector('[data-testid="workflow-picture"] svg');
  if (shown.window === "editor" && shown.find) {
    await page.keyboard.press(system === "macos" ? "Meta+f" : "Control+f");
    await page.keyboard.type(shown.find);
    await page.waitForSelector("mark[data-current]");
  }
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  await page.waitForTimeout(setup ? 900 : 200);
  return page;
};

/** Presses every button of the page in turn and looks at what opens. */
const pressAll = async (
  name: string,
  shown: Shown,
  language: string,
  system: System,
): Promise<string[]> => {
  const faults: string[] = [];
  const [largest] = sizesOf(shown.window);
  let page = await open(shown, language, largest, system);
  const area =
    (await page.locator('[role="dialog"]').count()) > 0
      ? '[role="dialog"]'
      : shown.window === "settings"
        ? "[data-scrolls-page]"
        : "body";
  const buttons = `${area} button:enabled, ${area} [role=combobox]`;
  const count = await page.locator(buttons).count();
  for (let index = 0; index < count; index++) {
    const button = page.locator(buttons).nth(index);
    if ((await button.count()) === 0) continue;
    const said = await button.evaluate(
      (element) =>
        element.getAttribute("aria-label") ?? element.textContent ?? "",
    );
    const before = await page.locator('[role="dialog"]').count();
    try {
      await button.click({ timeout: 1500 });
    } catch {
      // The first look says what lies in its way.
      continue;
    }
    await page.waitForTimeout(120);
    const found = await page.evaluate(lookAtOpened);
    const dialogs = await page.locator('[role="dialog"]').count();
    if (dialogs > before) found.push(...(await page.evaluate(look, 0)));
    faults.push(...found.map((fault) => `“${said.slice(0, 40)}”: ${fault}`));
    if (pictures && (dialogs > before || found.length > 0))
      await page.screenshot({
        path: `${pictures}/${name.replaceAll(/[ /]+/g, "-")}-${language}-${index}.png`,
      });
    // Closed again, or the page anew where that isn't all it did.
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    if (
      dialogs !== (await page.locator('[role="dialog"]').count()) ||
      dialogs > before ||
      (await page.locator(buttons).count()) !== count
    ) {
      await page.context().close();
      page = await open(shown, language, largest, system);
    }
  }
  await page.context().close();
  return faults;
};

let failed = 0;
let total = 0;
const systemOf = (language: string): System =>
  LANGUAGES.indexOf(language) % 2 === 0 ? "macos" : "windows";

const waiting = CASES.filter(([name]) => name.includes(casesWith)).flatMap(
  ([name, shown]) => LANGUAGES.map((language) => ({ name, shown, language })),
);
const work = async () => {
  for (let next = waiting.shift(); next; next = waiting.shift()) {
    const { name, shown, language } = next;
    // Each language on one system, so that all see many: Windows for Linux
    // too, both with a scroll bar that takes room.
    const system = systemOf(language);
    const faults: string[] = [];
    const [largest, larger, smallest] = sizesOf(shown.window);
    const looking = async () => {
      for (const [size, least] of [
        [largest, 0],
        [larger, 0],
        [smallest, LEAST_PRESSED],
      ] as const) {
        const page = await open(shown, language, size, system);
        if (pictures && size === largest)
          await page.screenshot({
            path: `${pictures}/${name.replaceAll(/[ /]+/g, "-")}-${language}.png`,
          });
        faults.push(...(await page.evaluate(look, least)));
        // Only the manual has a frame: its page has to break like the rest.
        if (shown.window === "manual")
          faults.push(
            ...(await page.evaluate(() => {
              const root =
                document.querySelector("iframe")?.contentDocument
                  ?.documentElement;
              const over = (root?.scrollWidth ?? 0) - (root?.clientWidth ?? 0);
              return over > 1 ? [`the manual scrolls sideways by ${over}`] : [];
            })),
          );
        // Two lines of the text one writes, whatever is said above it, and
        // in sight beside the open search.
        if (shown.window === "editor")
          faults.push(
            ...(await page.evaluate(() => {
              const high =
                document.querySelector("textarea")?.clientHeight ?? 0;
              const bar = document.querySelector('[role="search"]');
              const area = document.querySelector("textarea");
              const seen =
                innerHeight - (area?.getBoundingClientRect().top ?? 0);
              return [
                ...(high < 48 ? [`the text has ${high} pixels of height`] : []),
                ...(bar && seen < 48
                  ? [`${seen} pixels of the text show below the search`]
                  : []),
              ];
            })),
          );
        await page.context().close();
      }
      if (PRESSED.includes(language))
        faults.push(...(await pressAll(name, shown, language, system)));
    };
    await looking().catch((error: unknown) => {
      faults.push(`not looked at: ${String(error).split("\n")[0]}`);
    });
    total++;
    if (faults.length === 0) continue;
    failed++;
    console.log(`\n${name}, ${language}, ${system}`);
    for (const fault of faults) console.log(`  ✗ ${fault}`);
  }
};
await Promise.all(Array.from({ length: 5 }, work));

await browser.close();
server.stop();
console.log(`\n${total - failed} of ${total} cases fit.`);
process.exit(failed > 0 ? 1 : 0);
