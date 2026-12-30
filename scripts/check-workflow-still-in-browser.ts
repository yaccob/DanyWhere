// DanyWhere: adds a box in the form on the page "Workflow", deletes it there
// and takes that back, in the built window (`bun run build`) in a headless
// browser:
//
//   bun scripts/check-workflow-still-in-browser.ts [webkit|chromium]
//     [--cases=<text>] [--trail]
//
// From the click on, at every frame the browser draws, the form's corner has
// to stay where it is on the screen and the diagram has to keep its size; the
// diagram may move once, to have what was added in sight. While nothing is
// pressed nothing changes at all. After "Add" the
// form goes on from the new box's form to the box itself, and shows nothing
// else in between. What stands above the diagram gets a line more or less
// with the change, as a hint on the workflow does. It exits with 1 where one
// of these fails; `--trail` prints what was measured in every case.
//
// happy-dom lays nothing out, so the component tests can't see any of this:
// there every part has the size the test gives it.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium, webkit, type Page } from "playwright";
import type {
  WorkflowEditing,
  WorkflowHint,
  WorkflowView,
} from "../src/bindings";
import { answersWith, installBackend, serveBuild } from "./built-window";

const args = process.argv.slice(2);
const engine = args.find((arg) => !arg.startsWith("--")) ?? "webkit";
if (engine !== "chromium" && engine !== "webkit") {
  console.error(`No browser ${engine}; chromium or webkit`);
  process.exit(2);
}
const casesWith =
  args.find((arg) => arg.startsWith("--cases="))?.slice("--cases=".length) ??
  "";
const trails = args.includes("--trail");

interface State {
  view: WorkflowView;
  editing: WorkflowEditing;
}
/** The workflow as it is, and with ⌃F9 tapped at rest into a new state;
 * later T goes from there into another one, further down in the diagram. */
const [BEFORE, AFTER, , , LOWER, LOWER_AFTER] = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../src/components/settings/workflow/testdata/states.json",
        import.meta.url,
      ),
    ),
    "utf8",
  ),
) as State[];

const HINT: WorkflowHint = {
  code: "unreachable",
  command: null,
  error: false,
  exit: null,
  keys: null,
};
const hinted = ({ view, editing }: State): State => ({
  view: { ...view, hints: [HINT] },
  editing,
});

const LARGE = { width: 1920, height: 1080 };
const MIDDLE = { width: 1500, height: 1000 };
const OPENING = { width: 960, height: 680 };
/** Where a box is added in the form: at a state, on a key, and what the box
 * is called then. */
interface Added {
  /** The state's name in the diagram; without one the state at rest. */
  at?: string;
  keys: string[];
  title: string;
}
const AT_REST: Added = { keys: ["Control", "F9"], title: "“press ⌃F9”" };
const FURTHER_DOWN: Added = { at: "Letters", keys: ["t"], title: "“press T”" };
interface Case {
  name: string;
  adds?: Added;
  size: { width: number; height: number };
  /** Without the box, and with it. */
  states: [State, State];
  /** How far the page is scrolled down before the form opens. */
  scrolled?: number;
  /** How far with the form open. */
  scrolls?: number;
  /** How often the diagram is made larger. */
  larger?: number;
}
const CASES: Case[] = [LARGE, MIDDLE, OPENING].flatMap((size) => {
  const at = `${size.width} × ${size.height}`;
  return [
    { name: `${at}, as it is`, size, states: [BEFORE, AFTER] },
    {
      name: `${at}, a line more above`,
      size,
      states: [BEFORE, hinted(AFTER)],
    },
    {
      name: `${at}, a line less above`,
      size,
      states: [hinted(BEFORE), AFTER],
    },
    {
      name: `${at}, scrolled, a line more above`,
      size,
      states: [BEFORE, hinted(AFTER)],
      scrolled: 60,
    },
    {
      name: `${at}, scrolled, a line less above`,
      size,
      states: [hinted(BEFORE), AFTER],
      scrolled: 60,
    },
    {
      name: `${at}, made larger, a line less above`,
      size,
      states: [hinted(BEFORE), AFTER],
      larger: 4,
    },
    ...[0, 1, 2].map((larger) => ({
      name: `${at}, further down, made larger ${larger}×, a line less above`,
      size,
      adds: FURTHER_DOWN,
      states: [hinted(LOWER), LOWER_AFTER],
      larger,
    })),
    {
      name: `${at}, further down, a line more above`,
      size,
      adds: FURTHER_DOWN,
      states: [LOWER, hinted(LOWER_AFTER)],
    },
    {
      name: `${at}, further down, scrolled later, a line more above`,
      size,
      adds: FURTHER_DOWN,
      states: [LOWER, hinted(LOWER_AFTER)],
      scrolls: 60,
    },
    {
      name: `${at}, further down, scrolled later, a line less above`,
      size,
      adds: FURTHER_DOWN,
      states: [hinted(LOWER), LOWER_AFTER],
      scrolls: 60,
    },
  ] as Case[];
});

/** Runs in the page: a backend that stores a change and takes its time for
 * it, tells the windows of it as the program does, and answers with the
 * workflow as it is then. */
const changes = (states: State[]) => {
  type Handler = (event: unknown) => void;
  const internals = (
    window as unknown as {
      __TAURI_INTERNALS__: {
        invoke: (
          cmd: string,
          args?: Record<string, unknown>,
        ) => Promise<unknown>;
        transformCallback: (callback: Handler) => number;
      };
    }
  ).__TAURI_INTERNALS__;
  const { invoke, transformCallback } = internals;
  const handlers = new Map<number, Handler>();
  const listeners: Handler[] = [];
  const wait = (ms: number) =>
    new Promise((resolve) => setTimeout(resolve, ms));
  let now = 0;
  internals.transformCallback = (callback) => {
    const id = transformCallback(callback);
    handlers.set(id, callback);
    return id;
  };
  internals.invoke = async (cmd, args) => {
    if (cmd === "plugin:event|listen" && args?.event === "settings-changed")
      listeners.push(handlers.get(args.handler as number)!);
    if (cmd === "get_workflow_view") {
      const { view } = states[now];
      await wait(40);
      return view;
    }
    if (cmd === "get_workflow_editing") {
      const { editing } = states[now];
      await wait(40);
      return editing;
    }
    if (cmd === "edit_workflow") {
      await wait(30);
      now = 1 - now;
      for (const tell of listeners)
        tell({ event: "settings-changed", id: 0, payload: null });
      await wait(20);
      return { told: { kind: "changed" }, undo: { op: "start_over" } };
    }
    return invoke(cmd, args);
  };
};

/** What one sees at one moment, in the window's pixels. */
interface Seen {
  ms: number;
  /** The form's corner; null while there is none. */
  form: [number, number] | null;
  height: number;
  /** How large the diagram is drawn. */
  scale: number;
  /** The middle of the state the box is added at. */
  state: [number, number] | null;
  /** Whether that lies in the frame, and not under the form. */
  inSight: boolean;
  head: string;
  /** Where the frame of the diagram begins, and how far the page is
   * scrolled. */
  frame: number;
  page: number;
}

/** Runs in the page: notes from now on what is seen at every frame, where
 * something of it is new. */
const watch = (name?: string) => {
  const kept: Seen[] = [];
  const since = performance.now();
  const to = (n: number) => Math.round(n * 10) / 10;
  const look = () => {
    const form = document.querySelector('[data-testid="workflow-field"]');
    const frame = document.querySelector('[data-testid="workflow-picture"]')!;
    const svg = document.querySelector<SVGSVGElement>(
      '[data-testid="workflow-svg"] svg',
    );
    const state = [...(svg?.querySelectorAll("[data-state]") ?? [])].find(
      (one) =>
        name === undefined
          ? one.getAttribute("data-state") === "0"
          : one.textContent!.includes(name),
    );
    const lies = form?.getBoundingClientRect();
    const at = state?.querySelector("circle")?.getBoundingClientRect();
    const room = frame.getBoundingClientRect();
    /** What the page keeps free around it. */
    const around = 12;
    const isBeside = (one: DOMRect, other: DOMRect) =>
      one.right + around <= other.left ||
      one.left - around >= other.right ||
      one.bottom + around <= other.top ||
      one.top - around >= other.bottom;
    const seen: Seen = {
      ms: Math.round(performance.now() - since),
      form: lies ? [to(lies.left), to(lies.top)] : null,
      height: to(lies?.height ?? 0),
      scale: Math.round((svg?.getScreenCTM()?.a ?? 0) * 10000) / 10000,
      state: at
        ? [to(at.left + at.width / 2), to(at.top + at.height / 2)]
        : null,
      inSight:
        !!at &&
        at.left - around >= room.left &&
        at.right + around <= room.right &&
        at.top - around >= room.top &&
        at.bottom + around <= room.bottom &&
        (!lies || isBeside(at, lies)),
      head: form?.getAttribute("aria-label") ?? "",
      frame: to(room.top),
      page: to(frame.closest("[data-scrolls-page]")?.scrollTop ?? 0),
    };
    const last = kept[kept.length - 1];
    if (
      !last ||
      JSON.stringify({ ...last, ms: 0 }) !== JSON.stringify({ ...seen, ms: 0 })
    )
      kept.push(seen);
  };
  // After each drawing, not before it: what the page measures once it is laid
  // out changes it again before one sees it.
  const drawn = new MessageChannel();
  drawn.port1.onmessage = look;
  let going = 0;
  const wait = () => {
    drawn.port2.postMessage(null);
    going = requestAnimationFrame(wait);
  };
  look();
  going = requestAnimationFrame(wait);
  (window as unknown as { __seen: () => Seen[] }).__seen = () => {
    cancelAnimationFrame(going);
    look();
    return kept;
  };
};

const { server, origin } = serveBuild();
const browser = await (engine === "webkit" ? webkit : chromium).launch();

const scroll = (page: Page, by: number) =>
  page.evaluate((by) => {
    document.querySelector("[data-scrolls-page]")!.scrollTop = by;
  }, by);

const open = async ({ size, states, scrolled, larger }: Case) => {
  const context = await browser.newContext({ viewport: size });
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
  await context.addInitScript(changes, states);
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  page.on("pageerror", (error) => console.log(`An error: ${error.message}`));
  page.on("console", (line) => {
    if (line.type() === "error") console.log(`An error: ${line.text()}`);
  });
  await page.goto(`${origin}/`);
  await page.waitForSelector('[data-testid="workflow-svg"] svg');
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  for (let i = 0; i < (larger ?? 0); i++)
    await page.getByRole("button", { name: "Larger", exact: true }).click();
  if (scrolled) await scroll(page, scrolled);
  await page.waitForTimeout(300);
  return page;
};

/** What was seen from the press on, until all of it came to rest. */
const during = async (
  page: Page,
  at: string | undefined,
  press: () => Promise<void>,
  isDone: () => Promise<unknown>,
): Promise<Seen[]> => {
  await page.evaluate(watch, at);
  await press();
  await isDone().catch(async (error) => {
    console.log(
      `The change didn't come; the form reads: ${await page
        .getByTestId("workflow-field")
        .innerText({ timeout: 1000 })
        .catch(() => "nothing")}`,
    );
    throw error;
  });
  await page.waitForTimeout(700);
  return page.evaluate(() =>
    (window as unknown as { __seen: () => Seen[] }).__seen(),
  );
};

/** Fractions of a pixel the layout rounds by. */
const NEAR = 1;
const differs = (a: [number, number] | null, b: [number, number] | null) =>
  a === null || b === null
    ? a !== b
    : Math.abs(a[0] - b[0]) > NEAR || Math.abs(a[1] - b[1]) > NEAR;
/** The positions one after the other, each only as it is another one. */
const ways = (at: ([number, number] | null)[]) =>
  at.filter((one, i) => i === 0 || differs(at[i - 1], one));
const said = (at: ([number, number] | null)[]) =>
  at.map((one) => (one ? one.join(",") : "none")).join(" -> ");

let failed = 0;
let total = 0;
const judge = (what: string, seen: Seen[], moves: number, heads?: string[]) => {
  total++;
  const faults: string[] = [];
  const forms = ways(seen.map(({ form }) => form));
  if (forms.length > 1) faults.push(`the form moves: ${said(forms)}`);
  const states = ways(seen.map(({ state }) => state));
  if (states.length > 1 + moves)
    faults.push(`the diagram moves: ${said(states)}`);
  // The browser rounds the drawing's width to a fraction of a pixel.
  const scales = [...new Set(seen.map(({ scale }) => scale))];
  if (Math.max(...scales) > Math.min(...scales) * 1.001)
    faults.push(`the diagram changes its size: ${scales.join(" -> ")}`);
  const shown = seen
    .map(({ head }) => head)
    .filter((head, i, all) => i === 0 || head !== all[i - 1]);
  if (heads && shown.join(" | ") !== heads.join(" | "))
    faults.push(`the form shows ${shown.join(" | ")}`);
  if (faults.length) failed++;
  console.log(`${faults.length ? "FAILED" : "ok"} ${what}`);
  for (const fault of faults) console.log(`    ${fault}`);
  if (trails)
    for (const { ms, form, height, scale, state, head, frame, page } of seen)
      console.log(
        `    ${String(ms).padStart(5)} form ${form} high ${height} state ${state} frame ${frame} page ${page} scale ${scale} "${head}"`,
      );
};

for (const test of CASES.filter(({ name }) => name.includes(casesWith))) {
  const page = await open(test);
  const form = page.getByTestId("workflow-field");
  const choose = async (list: string, option: RegExp) => {
    await form.getByRole("combobox", { name: list }).click();
    await page.getByRole("option", { name: option }).click();
  };
  const heads = async () => (await form.getAttribute("aria-label")) ?? "";

  const { at, keys, title } = test.adds ?? AT_REST;
  const its = await page.evaluate(
    (name) =>
      name === undefined
        ? "0"
        : [
            ...document.querySelectorAll<SVGElement>(
              '[data-testid="workflow-svg"] [data-state]',
            ),
          ].find((state) => state.textContent!.includes(name))?.dataset.state,
    at,
  );
  await page.locator(`circle[data-state="${its}"]`).click();
  await form.getByRole("button", { name: "Add a Transition" }).click();
  await form.getByRole("button", { name: "Choose Key" }).first().click();
  for (const key of keys) await page.keyboard.down(key);
  for (const key of [...keys].reverse()) await page.keyboard.up(key);
  await choose("Event", /^tap/);
  await choose("Leads to", /^a new state/);
  if (test.scrolls) await scroll(page, test.scrolls);
  await page.waitForTimeout(300);
  const newForm = await heads();
  const filled = await during(
    page,
    at,
    () => Promise.resolve(),
    () => Promise.resolve(),
  );
  total++;
  if (filled.length > 1) {
    failed++;
    console.log(
      `FAILED ${test.name}: nothing pressed\n    the form's height: ${filled.map(({ height }) => height).join(" -> ")}`,
    );
  }
  const added = await during(
    page,
    at,
    () => form.getByRole("button", { name: "Add", exact: true }).click(),
    () =>
      page.waitForFunction(
        (title) =>
          !!document
            .querySelector('[data-testid="workflow-field"]')
            ?.textContent?.includes(title),
        title,
      ),
  );
  judge(`${test.name}: “Add”`, added, 1, [newForm, await heads()]);

  const itsBox = await heads();
  const deleted = await during(
    page,
    at,
    () => form.getByRole("button", { name: "Delete Transition" }).click(),
    () =>
      page.waitForFunction((was) => {
        const now = document.querySelector('[data-testid="workflow-field"]');
        return !!now && now.getAttribute("aria-label") !== was;
      }, itsBox),
  );
  // The form is at the box's state then, which comes in where it wasn't seen.
  const moves = deleted[0].inSight ? 0 : 1;
  judge(`${test.name}: “Delete Transition”`, deleted, moves);

  const without = await page.locator("rect[data-box]").count();
  const undone = await during(
    page,
    at,
    () => page.getByRole("button", { name: /^Undo/ }).first().click(),
    () =>
      page.waitForFunction(
        (boxes) => document.querySelectorAll("rect[data-box]").length > boxes,
        without,
      ),
  );
  judge(`${test.name}: “Undo”`, undone, 1);
  await page.context().close();
}
await browser.close();
server.stop(true);
console.log(`${total - failed} of ${total} hold`);
process.exit(failed ? 1 : 0);
