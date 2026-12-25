// DanyWhere: deletes entries of History in the built window (`bun run build`)
// one after the other without moving the mouse, in a headless browser:
//
//   bun scripts/check-history-undo-in-browser.ts [webkit|chromium]
//     [--languages=de,hu] [--pictures=<folder>]
//
// After each click the next entry of the list has to lie under the mouse, or
// the heading of its day, which no click changes, where the one deleted was
// the last of a day that has others, also at the list's end; and
// nothing may move there any more: not when the notice with "Undo" comes, not
// when the search counts anew, not when the notices end one by one. The
// notices themselves have to lie in the window, "Undo" within reach. The room
// the list keeps at its end must never be all there is to see, not after the
// last entries in sight are deleted and not after the view is changed, and
// the arrow keys lead to no row that something covers. It exits with 1 where
// one of these fails.
import { mkdirSync } from "node:fs";
import { chromium, webkit, type Page } from "playwright";
import type { HistoryEntry } from "../src/bindings";
import { answersWith, installBackend, serveBuild } from "./built-window";

const args = process.argv.slice(2);
const option = (name: string) =>
  args.find((arg) => arg.startsWith(`--${name}=`))?.slice(name.length + 3);
const engine = args.find((arg) => !arg.startsWith("--")) ?? "webkit";
if (engine !== "chromium" && engine !== "webkit") {
  console.error(`No browser ${engine}; chromium or webkit`);
  process.exit(2);
}
const LANGUAGES = option("languages")?.split(",") ?? ["en", "de", "hu", "ar"];
const pictures = option("pictures");
if (pictures) mkdirSync(pictures, { recursive: true });

/** The window as it opens, a wide one, the smallest, and that at 200 %. */
const SIZES = [
  { width: 900, height: 700 },
  { width: 1300, height: 800 },
  { width: 720, height: 600 },
  { width: 360, height: 300 },
];
const SEARCHED = "schedule";

/** The day of an entry, three to each. */
const dayOf = (id: number) => Math.floor((30 - id) / 3);

const entry = (id: number): HistoryEntry => {
  const text = `Number ${id}: please send the revised delivery schedule to everybody by Thursday.`;
  return {
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_795_300_000 - dayOf(id) * 86_400 + id,
    saved: false,
    title: "Recording",
    transcription_text: text,
    post_processed_text: null,
    post_process_prompt: null,
    post_process_requested: false,
    source_name: null,
    language: "en",
    language_source: null,
    transcription_model: null,
    recording_removed: false,
    versions: [
      {
        text,
        steps: [{ by: "transcription", at: 1_795_300_000, prompt_name: null }],
      },
    ],
    window_context: {} as HistoryEntry["window_context"],
  } as HistoryEntry;
};
const ENTRIES = Array.from({ length: 30 }, (_, index) => entry(30 - index));

/** Runs in the page: a backend that deletes, brings back and counts, and that
 * takes its time to count, as a large History does. */
const deletes = () => {
  type Entry = { id: number };
  const internals = (
    window as unknown as {
      __TAURI_INTERNALS__: {
        invoke: (cmd: string, args?: Record<string, unknown>) => unknown;
      };
    }
  ).__TAURI_INTERNALS__;
  const before = internals.invoke;
  let gone = 0;
  internals.invoke = async (cmd, args) => {
    if (cmd === "delete_history_entry") return { batch: ++gone, count: 1 };
    if (cmd === "count_history_search_matches") {
      await new Promise((resolve) => setTimeout(resolve, 300));
      const { entries } = (await before("get_history_entries")) as {
        entries: Entry[];
      };
      return entries.length - gone;
    }
    return before(cmd, args);
  };
};

const { server, origin } = serveBuild();
const browser = await (engine === "webkit" ? webkit : chromium).launch();

type Size = (typeof SIZES)[number];
const open = async (language: string, size: Size, dark: boolean) => {
  const context = await browser.newContext({
    viewport: size,
    colorScheme: dark ? "dark" : "light",
  });
  await context.addInitScript(
    installBackend("main", {
      ...answersWith(true, { app: { app_language: language } }),
      "plugin:os|locale": language,
      get_history_entries: { entries: ENTRIES, has_more: false },
      search_history_entries: { entries: ENTRIES, has_more: false },
    }),
  );
  await context.addInitScript(deletes);
  const page = await context.newPage();
  page.setDefaultTimeout(30_000);
  await page.clock.install();
  await page.goto(`${origin}/`);
  await page.waitForSelector("[data-history-row]");
  await page.waitForFunction(
    (tag) => document.documentElement.lang === tag,
    language,
  );
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  return page;
};

type Point = { x: number; y: number };
/** The entry under the mouse, whether its trash can is what a click would
 * press, and where the line of the entry `expected` begins. */
const under = (page: Page, point: Point, expected: number) =>
  page.evaluate(
    ({ x, y, expected }) => {
      const hit = document.elementFromPoint(x, y);
      const line = hit?.closest('[id^="history-entry-"]');
      return {
        heading: hit?.closest("h3") != null,
        id: Number(line?.id.replace("history-entry-", "") ?? NaN),
        top: Math.round(
          document
            .getElementById(`history-entry-${expected}`)
            ?.getBoundingClientRect().top ?? NaN,
        ),
        trash: hit?.closest("button")?.querySelector(".lucide-trash-2") != null,
      };
    },
    { ...point, expected },
  );

/** What the page shows at `point` over the next `ms` of its clock. */
const watch = async (
  page: Page,
  point: Point,
  ms: number,
  expected: number,
) => {
  const seen = [await under(page, point, expected)];
  for (let past = 0; past < ms; past += 250) {
    await page.clock.runFor(250);
    seen.push(await under(page, point, expected));
  }
  return seen;
};

/** Runs in the page: where a notice doesn't lie in the window. */
const noticesOutside = () => {
  const faults: string[] = [];
  const buttons = [
    ...document.querySelectorAll('[role="status"] button'),
  ].filter((button) => {
    const { left, top, width, height } = button.getBoundingClientRect();
    const hit = document.elementFromPoint(left + width / 2, top + height / 2);
    return hit !== null && button.contains(hit);
  });
  if (buttons.length === 0) faults.push("no “Undo” within reach");
  for (const button of buttons) {
    const { left, right } = button.getBoundingClientRect();
    if (left < 0 || right > innerWidth)
      faults.push("a button of a notice reaches out of the window");
  }
  return faults;
};

let failed = 0;
let total = 0;
const run = async (
  language: string,
  size: Size,
  searching: boolean,
  start: number,
) => {
  const name = `${language} ${size.width}×${size.height}${searching ? " searching" : ""} from line ${start + 1}`;
  const faults: string[] = [];
  const page = await open(language, size, searching);
  if (searching) {
    await page.locator("[data-history-search] input").first().fill(SEARCHED);
    await page.clock.runFor(2000);
  }
  const row = page.locator(`#history-entry-${ENTRIES[start].id}`);
  await row.scrollIntoViewIfNeeded();
  await row.locator("[data-history-row]").hover();
  const box = await row.locator(".lucide-trash-2").boundingBox();
  if (!box) throw new Error("no trash can");
  const point = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await page.mouse.move(point.x, point.y);
  const { top } = await under(page, point, ENTRIES[start].id);
  let shift = 0;
  /** `expected`: null for the heading of a day. */
  const hold = async (when: string, expected: number | null, ms: number) => {
    for (const seen of await watch(page, point, ms, expected ?? 0)) {
      if (expected === null) {
        if (!seen.heading)
          faults.push(`${when} no heading of a day lies under the mouse`);
        continue;
      }
      shift = Math.max(shift, Math.abs(seen.top - top) || 0);
      if (seen.id !== expected || !seen.trash)
        faults.push(
          `${when} ${seen.id}${seen.trash ? "" : ", not its trash can,"} lies under the mouse instead of ${expected}`,
        );
    }
  };
  let last: number | null = ENTRIES[start].id;
  let presses = 0;
  while (presses < 3 && last !== null) {
    await page.mouse.click(point.x, point.y);
    presses++;
    const deleted: number = last;
    const next = deleted - 1;
    // The day's entries above the first click are still there.
    last =
      dayOf(next) !== dayOf(deleted) &&
      dayOf(deleted) === dayOf(ENTRIES[start].id) &&
      start % 3 !== 0
        ? null
        : next;
    await hold(`after click ${presses}`, last, 1000);
  }
  faults.push(...(await page.evaluate(noticesOutside)));
  if (pictures)
    await page.screenshot({
      path: `${pictures}/${name.replaceAll(/[ ×]+/g, "-")}.png`,
    });
  await hold("as the notices end", last, 12_000);
  if ((await page.locator('[role="status"] button').count()) > 0)
    faults.push("a notice is still there after its ten seconds");
  if (shift > 0) faults.push(`the line moves by up to ${shift}px`);

  // The notices, asked for all at once.
  for (const at of [0, 1, 2]) {
    const next = page.locator("[data-history-row]").nth(at);
    await next.scrollIntoViewIfNeeded();
    await next.hover();
    await page
      .locator('[id^="history-entry-"]')
      .nth(at)
      .locator(".lucide-trash-2")
      .click();
    await page.clock.runFor(100);
  }
  const more = page.locator("[data-history-notices] button[aria-expanded]");
  if ((await more.count()) > 0) {
    await more.first().scrollIntoViewIfNeeded();
    await more.first().click();
    await page.clock.runFor(100);
  }
  faults.push(...(await page.evaluate(noticesOutside)));
  if (pictures)
    await page.screenshot({
      path: `${pictures}/${name.replaceAll(/[ ×]+/g, "-")}-all.png`,
    });
  await page.context().close();
  total++;
  if (faults.length > 0) failed++;
  console.log(`${faults.length === 0 ? "ok  " : "FAIL"} ${name}`);
  for (const fault of new Set(faults)) console.log(`       ${fault}`);
};

/** Runs in the page: scrolls to the end of History. */
const toEnd = () => {
  for (const element of document.querySelectorAll(
    "[data-history-list], [data-scrolls-page]",
  ))
    element.scrollTop = element.scrollHeight;
};
/** Runs in the page: the entries whose row lies in sight, from the top. */
const rowsInSight = () =>
  [...document.querySelectorAll<HTMLElement>("[data-history-row]")]
    .filter((row) => {
      const { left, top, width, height } = row.getBoundingClientRect();
      const hit = document.elementFromPoint(left + width / 2, top + height / 2);
      return hit !== null && row.contains(hit);
    })
    .map((row) => Number(row.dataset.historyRow));

const check = async (
  name: string,
  language: string,
  size: Size,
  body: (page: Page, faults: string[]) => Promise<void>,
) => {
  const page = await open(language, size, false);
  const faults: string[] = [];
  await body(page, faults);
  await page.context().close();
  total++;
  if (faults.length > 0) failed++;
  const title = `${language} ${size.width}×${size.height} ${name}`;
  console.log(`${faults.length === 0 ? "ok  " : "FAIL"} ${title}`);
  for (const fault of faults) console.log(`       ${fault}`);
};

const deleteLastInSight = async (page: Page): Promise<boolean> => {
  const last = (await page.evaluate(rowsInSight)).pop();
  if (last === undefined) return false;
  const line = page.locator(`#history-entry-${last}`);
  await line.locator("[data-history-row]").hover();
  await line.locator(".lucide-trash-2").click();
  await page.clock.runFor(300);
  return true;
};

/** The first entry in sight goes, wherever the list is scrolled to: the next
 * one takes its place (Chromium would keep that one where it is instead and
 * scroll the list back). */
const atTheTop = async (page: Page, faults: string[]) => {
  for (let step = 1; step <= 12; step++) {
    await page.evaluate(
      (by) => {
        for (const element of document.querySelectorAll(
          "[data-history-list], [data-scrolls-page]",
        ))
          element.scrollTop = by;
      },
      170 + step * 11,
    );
    await page.clock.runFor(100);
    const [first] = await page.evaluate(rowsInSight);
    // One open entry may fill the smallest window.
    if (first === undefined) continue;
    const trash = page.locator(`#history-entry-${first} .lucide-trash-2`);
    await page.locator(`[data-history-row="${first}"]`).hover();
    const box = await trash.boundingBox();
    if (!box) throw new Error("no trash can");
    const point = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    const next = await page.evaluate((id) => {
      const rows = [
        ...document.querySelectorAll<HTMLElement>("[data-history-row]"),
      ].map((row) => Number(row.dataset.historyRow));
      return rows[rows.indexOf(id) + 1];
    }, first);
    await page.mouse.click(point.x, point.y);
    await page.clock.runFor(500);
    const seen = await under(page, point, first);
    if (!seen.heading && seen.id !== next)
      faults.push(`${seen.id} takes the place of ${first}, not ${next}`);
  }
};

/** The last entry in sight goes, again and again, until few are left. */
const fromTheEnd = async (page: Page, faults: string[]) => {
  await page.evaluate(toEnd);
  await page.clock.runFor(300);
  for (let gone = 1; gone < ENTRIES.length - 2; gone++) {
    if (await deleteLastInSight(page)) continue;
    faults.push(`no entry is in sight after ${gone - 1} are deleted`);
    return;
  }
};

/** Deleted at the end with every entry open, then all of them closed. */
const thenCompact = async (page: Page, faults: string[]) => {
  const views = page.locator("[role=group] button[aria-pressed]");
  await views.nth(1).click();
  await page.clock.runFor(300);
  await page.evaluate(toEnd);
  await page.clock.runFor(300);
  const last = page.locator('[id^="history-entry-"]').last();
  await last.locator(".lucide-trash-2").click();
  await page.clock.runFor(300);
  // Pressed in the page, so that nothing scrolls to the button first.
  await views.nth(0).evaluate((button) => (button as HTMLElement).click());
  await page.clock.runFor(300);
  if ((await page.evaluate(rowsInSight)).length === 0)
    faults.push("no entry is in sight in the compact view");
};

/** Up the list by the arrow key, from below the window's height. */
const byKeys = async (page: Page, faults: string[]) => {
  await page.locator("[data-history-row]").nth(20).focus();
  for (let step = 0; step < 19; step++) {
    await page.keyboard.press("ArrowUp");
    await page.clock.runFor(50);
    const id = await page.evaluate(() =>
      Number((document.activeElement as HTMLElement).dataset.historyRow),
    );
    if (!(await page.evaluate(rowsInSight)).includes(id))
      faults.push(`the focused row of ${id} is covered`);
  }
};

try {
  for (const language of LANGUAGES)
    for (const size of SIZES) {
      for (const searching of [false, true])
        for (const start of [0, 1, 12, 24])
          await run(language, size, searching, start);
      await check("from the end", language, size, fromTheEnd);
      await check("at the top edge", language, size, atTheTop);
      await check("up by the keys", language, size, byKeys);
      // The wide form has one view only.
      if (size.width < 1200)
        await check("then compact", language, size, thenCompact);
    }
} finally {
  await browser.close();
  server.stop();
}
console.log(`\n${total - failed} of ${total} hold.`);
if (failed > 0) process.exit(1);
