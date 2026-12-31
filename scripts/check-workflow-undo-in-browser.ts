// DanyWhere: deletes a transition of a large workflow in its form on the page
// "Workflow" and takes that back while the form is still open, in the built
// window (`bun run build`) in a headless browser:
//
//   bun scripts/check-workflow-undo-in-browser.ts [webkit|chromium]
//     [--cases=<text>] [--pictures=<folder>]
//
// The transition brought back has to lie wholly in sight in the diagram, and
// not under the form, which is at the state before it by then. It exits with 1
// where one doesn't; `--pictures` keeps the window of each such case as a PDF
// (Chromium) or PNG (WebKit).
//
// happy-dom lays nothing out: the component tests give the form one size,
// while here it is as high as what it holds.
import { join } from "node:path";
import { chromium, webkit, type Page } from "playwright";
import { LARGE } from "../src/components/settings/workflow/testdata/largeWorkflow";
import {
  editedBy,
  editingOf,
  viewOf,
  type Pretended,
} from "../src/components/settings/workflow/testdata/pretendCore";
import type { WorkflowEdit } from "../src/components/settings/workflow/workflowEdits";
import { answersWith, installBackend, serveBuild } from "./built-window";

const args = process.argv.slice(2);
const engine = args.find((arg) => !arg.startsWith("--")) ?? "webkit";
if (engine !== "chromium" && engine !== "webkit") {
  console.error(`No browser ${engine}; chromium or webkit`);
  process.exit(2);
}
const valueOf = (name: string) =>
  args.find((arg) => arg.startsWith(`--${name}=`))?.slice(name.length + 3);
const casesWith = valueOf("cases") ?? "";
const pictures = valueOf("pictures");

/** The window as it opens, and larger ones. */
const SIZES = [
  { width: 960, height: 680 },
  { width: 1300, height: 900 },
  { width: 1920, height: 1080 },
];
type Place = [which: number, left: number, top: number];
/** By diagram: which transition, as a part of all of them, and where in the
 * frame, as a part of its width and height, its corner is brought before one
 * clicks it. */
const PLACES: Record<"compact" | "full", Place[]> = {
  compact: [
    [0.01, 0.34, 0.25],
    [0.05, 0.56, 0.2],
    [0.15, 0.05, 0.6],
    [0.25, 0.48, 0.73],
    [0.431, 0.65, 0.08],
    [0.5, 0.3, 0.2],
    [0.625, 0.35, 0.36],
    [0.736, 0.53, 0],
    [0.85, 0.2, 0.45],
    [0.93, 0.42, 0.25],
  ],
  full: [
    [0.01, 0.34, 0.25],
    [0.05, 0.56, 0.2],
    [0.15, 0.05, 0.6],
    [0.25, 0.48, 0.73],
    [0.35, 0.65, 0.45],
    [0.5, 0.3, 0.2],
    [0.6, 0.1, 0.1],
    [0.7, 0.6, 0.8],
    [0.85, 0.2, 0.45],
    [0.93, 0.42, 0.25],
  ],
};

/** Runs in the page: what the page reads and changes of the workflow comes
 * from this script, and a change is told to the windows before its answer, as
 * by the program. */
const asksThis = () => {
  type Handler = (event: unknown) => void;
  const { __TAURI_INTERNALS__: internals, __program: program } =
    window as unknown as {
      __TAURI_INTERNALS__: {
        invoke: (cmd: string, args?: object) => Promise<unknown>;
        transformCallback: (callback: Handler) => number;
      };
      __program: (cmd: string, args?: object) => Promise<unknown>;
    };
  const { invoke, transformCallback } = internals;
  const handlers = new Map<number, Handler>();
  const listeners: Handler[] = [];
  internals.transformCallback = (callback) => {
    const id = transformCallback(callback);
    handlers.set(id, callback);
    return id;
  };
  internals.invoke = async (cmd, args) => {
    const { event, handler } = (args ?? {}) as {
      event?: string;
      handler?: number;
    };
    if (cmd === "plugin:event|listen" && event === "settings-changed")
      listeners.push(handlers.get(handler!)!);
    if (!/^(get_workflow_(view|editing)|edit_workflow)$/.test(cmd))
      return invoke(cmd, args);
    const answer = await program(cmd, args);
    if (cmd === "edit_workflow")
      for (const tell of listeners)
        tell({ event: "settings-changed", id: 0, payload: null });
    return answer;
  };
};

const { server, origin } = serveBuild();
const browser = await (engine === "webkit" ? webkit : chromium).launch();

const open = async (
  size: { width: number; height: number },
  compact: boolean,
) => {
  const context = await browser.newContext({ viewport: size });
  let stored = LARGE;
  await context.exposeFunction(
    "__program",
    (cmd: string, { edit }: { edit?: unknown } = {}) => {
      if (cmd === "get_workflow_view") return viewOf(stored);
      if (cmd === "get_workflow_editing") return editingOf(stored);
      const back = stored;
      const next =
        (edit as { back?: Pretended }).back ??
        editedBy(stored, edit as WorkflowEdit);
      if (typeof next === "string") throw new Error(next);
      stored = next;
      return { told: { kind: "changed" }, undo: { back } };
    },
  );
  await context.addInitScript(
    installBackend(
      "settings",
      {
        ...answersWith(true, {
          app: {
            app_language: "en",
            start_page: "last_shown",
            last_shown_page: "defaults/workflow",
          },
        }),
        "plugin:os|locale": "en",
        // No workflow of the person's own that a change would replace.
        get_workflows_replaced_by: { layers: [], follows: [], undo: [] },
      },
      "macos",
    ),
  );
  await context.addInitScript(asksThis);
  await context.addInitScript(
    (compact) =>
      localStorage.setItem("danywhere.workflow.compact", String(compact)),
    compact,
  );
  const page = await context.newPage();
  page.setDefaultTimeout(60_000);
  page.on("pageerror", (error) => console.log(`An error: ${error.message}`));
  await page.goto(`${origin}/`);
  await page.waitForSelector('[data-testid="workflow-svg"] svg');
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  // As large as one reads it.
  while ((await look(page, 0)).scale < 0.9)
    await page.getByRole("button", { name: "Larger", exact: true }).click();
  return page;
};

interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}
/** What one sees of the transition with the number `k`, in the window's
 * pixels. */
const look = (page: Page, k: number) =>
  page.evaluate((k) => {
    const lies = (part: Element): Rect => {
      const { left, top, right, bottom } = part.getBoundingClientRect();
      return { left, top, right, bottom };
    };
    const svg = document.querySelector<SVGSVGElement>(
      '[data-testid="workflow-svg"] svg',
    )!;
    const boxes = svg.querySelectorAll("[data-box]");
    const el = document.querySelector('[data-testid="workflow-picture"]')!;
    const form = document.querySelector('[data-testid="workflow-field"]');
    const { left, top } = lies(el);
    // The frame may reach past the bottom of the area that scrolls the page.
    const area = lies(el.closest("[data-scrolls-page]")!);
    return {
      count: boxes.length,
      scale: svg.getScreenCTM()!.a,
      box: lies(boxes[Math.min(k, boxes.length - 1)].querySelector("rect")!),
      /** What one sees of the diagram's frame. */
      frame: {
        left: left + el.clientLeft,
        top: Math.max(area.top, top + el.clientTop),
        right: left + el.clientLeft + el.clientWidth,
        bottom: Math.min(area.bottom, top + el.clientTop + el.clientHeight),
      },
      form: form && lies(form),
      head: form?.getAttribute("aria-label"),
    };
  }, k);

/** Once nothing on the page moves any more. */
const atRest = async (page: Page, k: number) => {
  let last = "";
  for (;;) {
    await page.waitForTimeout(250);
    const seen = await look(page, k);
    if (JSON.stringify(seen) === last) return seen;
    last = JSON.stringify(seen);
  }
};

const isWithin = (one: Rect, other: Rect) =>
  one.left > other.left - 1 &&
  one.top > other.top - 1 &&
  one.right < other.right + 1 &&
  one.bottom < other.bottom + 1;
/** How much of `one` lies under `other`, as a part of it. */
const under = (one: Rect, other: Rect) =>
  (Math.max(
    0,
    Math.min(one.right, other.right) - Math.max(one.left, other.left),
  ) *
    Math.max(
      0,
      Math.min(one.bottom, other.bottom) - Math.max(one.top, other.top),
    )) /
  ((one.right - one.left) * (one.bottom - one.top));

let failed = 0;
let total = 0;
for (const size of SIZES)
  for (const diagram of ["compact", "full"] as const)
    for (const [which, left, top] of PLACES[diagram]) {
      const name = `${size.width} × ${size.height}, ${diagram}, ${which} at ${left}, ${top}`;
      if (!name.includes(casesWith)) continue;
      const page = await open(size, diagram === "compact");
      const { count } = await look(page, 0);
      const k = Math.floor(which * count);
      const { box, frame } = await look(page, k);
      await page.evaluate(
        ([x, y]) => {
          const el = document.querySelector(
            '[data-testid="workflow-picture"]',
          )!;
          el.scrollLeft += x;
          el.scrollTop += y;
        },
        [
          box.left - frame.left - left * (frame.right - frame.left),
          box.top - frame.top - top * (frame.bottom - frame.top),
        ],
      );
      const clicked = (await atRest(page, k)).box;
      await page.mouse.click(clicked.left + 12, clicked.top + 8);
      const form = page.getByTestId("workflow-field");
      await form.waitFor();
      const opened = await atRest(page, k);

      const drawn = (boxes: string) =>
        page.waitForFunction(
          `document.querySelectorAll('[data-testid="workflow-svg"] svg [data-box]').length ${boxes}`,
        );
      await form.getByRole("button", { name: /^Delete Transition/ }).click();
      await drawn(`< ${count}`);
      await atRest(page, 0);
      await page.getByRole("button", { name: /^Undo/ }).first().click();
      await drawn(`=== ${count}`);
      const undone = await atRest(page, k);

      total++;
      const faults: string[] = [];
      if (!undone.form) faults.push("the form is closed");
      if (!isWithin(undone.box, undone.frame))
        faults.push("it isn't wholly in sight");
      const covered = undone.form ? under(undone.box, undone.form) : 0;
      if (covered > 0)
        faults.push(
          `${Math.round(covered * 100)} % of it lie under the form (${Math.round(under(opened.box, opened.form!) * 100)} % before it was deleted)`,
        );
      if (faults.length) failed++;
      console.log(`${faults.length ? "FAILED" : "ok"} ${name}: ${opened.head}`);
      for (const fault of faults) console.log(`    ${fault}`);
      if (faults.length && pictures) {
        const path = join(pictures, name.replace(/[^\w.]+/g, "-"));
        if (engine === "chromium") {
          await page.emulateMedia({ media: "screen" });
          await page.pdf({
            path: `${path}.pdf`,
            width: `${size.width}px`,
            height: `${size.height}px`,
            printBackground: true,
            pageRanges: "1",
          });
        } else await page.screenshot({ path: `${path}.png` });
      }
      await page.context().close();
    }
await browser.close();
server.stop(true);
console.log(`${total - failed} of ${total} hold`);
process.exit(failed || !total ? 1 : 0);
