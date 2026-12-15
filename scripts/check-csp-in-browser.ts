// DanyWhere: opens the built windows (`bun run build`, then
// `bun scripts/check-csp-in-browser.ts [chromium|webkit]`, Chromium where
// nothing is said) in a headless browser of Playwright under the
// Content-Security-Policy of `src-tauri/tauri.conf.json`, sent as a header
// the way Tauri sends it: with the hash of every inline script of the page
// added to `script-src`, as Tauri does at build time for the scripts
// (`dangerousDisableAssetCspModification` leaves `style-src` alone). The
// backend is a stand-in that answers every command with an empty value of
// its type and the settings with the component tests' fixture.
//
// It walks every page of the settings window's sidebar (the manual in its
// frame and the manual's search among them), the onboarding's first
// screens and the recording overlay, and lists every violation the browser
// reports. Exit code 1 when there is one.
//
// What it doesn't prove: Playwright's WebKit stands near the one of macOS
// and WebKitGTK on Linux, its Chromium near WebView2 on Windows, but
// neither is the one the app runs in; Tauri's
// own injected scripts and its `ipc:` scheme don't exist here; and a page
// the stand-in backend can't fill shows less than the app would.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, webkit, type Frame, type Page } from "playwright";
import { settingsWith } from "../src/test/fixtures";
import { headerOf, securityConfig, type Policy } from "./webview-policy";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const DIST = join(ROOT, "dist");

if (!existsSync(join(DIST, "index.html"))) {
  console.error("No build in dist/: run `bun run build` first.");
  process.exit(2);
}

// ---- the policy as Tauri sends it ----------------------------------------

const POLICY = securityConfig().csp as Policy;

/** The hashes of a page's inline scripts, as Tauri adds them. */
const inlineScriptHashes = (html: string): string[] =>
  [...html.matchAll(/<script(?![^>]*\bsrc=)[^>]*>([\s\S]*?)<\/script>/g)]
    .map((match) => match[1])
    .filter((body) => body.length > 0)
    .map(
      (body) =>
        `'sha256-${createHash("sha256").update(body).digest("base64")}'`,
    );

const policyFor = (html: string | null): string => {
  const policy = { ...POLICY };
  if (html !== null) {
    const hashes = inlineScriptHashes(html);
    if (hashes.length > 0) {
      policy["script-src"] = `${policy["script-src"]} ${hashes.join(" ")}`;
    }
  }
  return headerOf(policy);
};

// ---- the built app, served ------------------------------------------------

const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".css": "text/css",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".woff2": "font/woff2",
  ".woff": "font/woff",
  ".json": "application/json",
  ".wasm": "application/wasm",
  ".wav": "audio/wav",
  ".mp3": "audio/mpeg",
  ".txt": "text/plain",
  ".md": "text/markdown",
};

const fileFor = (pathname: string): string | null => {
  const path = normalize(join(DIST, decodeURIComponent(pathname)));
  if (!path.startsWith(DIST)) return null;
  if (existsSync(path) && statSync(path).isFile()) return path;
  const index = join(path, "index.html");
  if (existsSync(index)) return index;
  return null;
};

const server = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  fetch(request) {
    const { pathname } = new URL(request.url);
    const file = fileFor(pathname) ?? join(DIST, "index.html");
    const body = readFileSync(file);
    const type = TYPES[extname(file)] ?? "application/octet-stream";
    const html = type.startsWith("text/html") ? body.toString("utf8") : null;
    return new Response(body, {
      headers: {
        "Content-Type": type,
        "Content-Security-Policy": policyFor(html),
      },
    });
  },
});
const ORIGIN = `http://127.0.0.1:${server.port}`;

// ---- the backend's stand-in -------------------------------------------------

/** Every command's empty answer by its return type, from the bindings. */
const commandDefaults = (): Record<string, unknown> => {
  const bindings = readFileSync(join(ROOT, "src/bindings.ts"), "utf8");
  const defaults: Record<string, unknown> = {};
  const pattern =
    /^async \w+\(.*\)\s*:\s*Promise<(.*)>\s*\{[\s\S]*?TAURI_INVOKE\("(\w+)"/gm;
  for (const [, answer, name] of bindings.matchAll(pattern)) {
    const data = /^Result<(.*), [^,]+>$/.exec(answer)?.[1] ?? answer;
    const type = data.trim();
    defaults[name] = type.endsWith("[]")
      ? []
      : type === "boolean"
        ? false
        : type === "string"
          ? ""
          : type === "number"
            ? 0
            : null;
  }
  return defaults;
};

const installBackend = (
  label: string,
  answers: Record<string, unknown>,
): string => `(() => {
  const answers = ${JSON.stringify(answers)};
  const callbacks = new Map();
  let next = 1;
  window.__TAURI_INTERNALS__ = {
    metadata: {
      currentWindow: { label: ${JSON.stringify(label)} },
      currentWebview: { windowLabel: ${JSON.stringify(label)}, label: ${JSON.stringify(label)} },
    },
    transformCallback(callback) { const id = next++; callbacks.set(id, callback); return id; },
    unregisterCallback(id) { callbacks.delete(id); },
    convertFileSrc(path) { return path; },
    invoke(cmd) {
      if (cmd === "plugin:event|listen") return Promise.resolve(next++);
      return Promise.resolve(cmd in answers ? answers[cmd] : null);
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_OS_PLUGIN_INTERNALS__ = {
    os_type: "linux", platform: "linux", family: "unix", version: "6.0.0",
    arch: "x86_64", eol: "\\n", exe_extension: "",
  };
})();`;

const answersWith = (onboardingDone: boolean): Record<string, unknown> => {
  const settings = {
    ...settingsWith({}),
    onboarding_completed: onboardingDone,
  };
  return {
    ...commandDefaults(),
    get_app_settings: settings,
    get_default_settings: settings,
    "plugin:app|version": "0.10.1",
    "plugin:app|name": "DanyWhere",
    "plugin:os|locale": "en-US",
    "plugin:autostart|is_enabled": false,
  };
};

// ---- the walk ----------------------------------------------------------------

type Violation = { where: string; directive: string; blocked: string };
const violations: Violation[] = [];
const visited: string[] = [];

const engines = { chromium, webkit };
const engine = process.argv[2] ?? "chromium";
if (engine !== "chromium" && engine !== "webkit") {
  console.error(`No browser ${engine}; chromium or webkit`);
  process.exit(2);
}
const browser = await engines[engine].launch();

const openPage = async (
  label: string,
  answers: Record<string, unknown>,
): Promise<{ page: Page; where: { now: string } }> => {
  const context = await browser.newContext();
  const where = { now: label };
  await context.exposeBinding(
    "__reportViolation",
    (_source, directive: string, blocked: string) => {
      violations.push({ where: where.now, directive, blocked });
    },
  );
  await context.addInitScript(installBackend(label, answers));
  await context.addInitScript(`document.addEventListener(
    "securitypolicyviolation",
    (event) => window.__reportViolation(event.effectiveDirective, event.blockedURI || event.sample || ""),
  );`);
  const page = await context.newPage();
  page.on("console", (message) => {
    if (message.text().includes("Content Security Policy")) {
      violations.push({
        where: where.now,
        directive: "console",
        blocked: message.text(),
      });
    }
  });
  return { page, where };
};

const settle = (page: Page) => page.waitForTimeout(400);

/** Every page of the sidebar, opened one after the other; areas that fold
 * open show their pages, which are opened too. */
const walkSidebar = async (page: Page, where: { now: string }) => {
  const seen = new Set<string>();
  for (let round = 0; round < 6; round++) {
    const titles = await page
      .locator("nav button")
      .evaluateAll((buttons) =>
        buttons.map((button) => button.getAttribute("title") ?? ""),
      );
    const fresh = titles.filter((title) => title && !seen.has(title));
    if (fresh.length === 0) break;
    for (const title of fresh) {
      seen.add(title);
      where.now = `settings › ${title}`;
      const button = page.locator(`nav button[title="${title}"]`).first();
      if ((await button.count()) === 0) continue;
      await button.click();
      await settle(page);
      visited.push(where.now);
      if (/manual/i.test(title)) await searchTheManual(page, where);
    }
  }
};

const manualFrame = (page: Page): Frame | undefined =>
  page.frames().find((frame) => frame.url().includes("/manual/"));

/** The manual's search: its dialog, a word typed, the results. */
const searchTheManual = async (page: Page, where: { now: string }) => {
  await page.waitForTimeout(800);
  const frame = manualFrame(page);
  if (!frame) return;
  where.now = "settings › manual › search";
  const open = frame.locator("button[data-open-modal]").first();
  if ((await open.count()) === 0) return;
  await open.click();
  const input = frame.locator("input[type=search], .pagefind-ui__search-input");
  await input
    .first()
    .fill("model", { timeout: 5000 })
    .catch(() => {});
  await page.waitForTimeout(1500);
  visited.push(where.now);
};

// The settings window.
{
  const { page, where } = await openPage("main", answersWith(true));
  await page.goto(`${ORIGIN}/`);
  await page.waitForSelector("nav button", { timeout: 15000 });
  visited.push("settings");
  await walkSidebar(page, where);
  await page.context().close();
}

// The onboarding: its screens, as far as "Continue" leads.
{
  const { page, where } = await openPage("main", answersWith(false));
  where.now = "onboarding";
  await page.goto(`${ORIGIN}/`);
  await settle(page);
  visited.push("onboarding");
  for (let step = 0; step < 8; step++) {
    const next = page
      .getByRole("button", { name: /continue|next|skip|get started/i })
      .first();
    if ((await next.count()) === 0) break;
    await next.click().catch(() => {});
    await settle(page);
    where.now = `onboarding › step ${step + 2}`;
    visited.push(where.now);
  }
  await page.context().close();
}

// The recording overlay.
{
  const { page, where } = await openPage(
    "recording_overlay",
    answersWith(true),
  );
  where.now = "overlay";
  await page.goto(`${ORIGIN}/src/overlay/index.html`);
  await settle(page);
  visited.push("overlay");
  await page.context().close();
}

await browser.close();
server.stop();

console.log(`Opened under the policy (${visited.length}):`);
for (const place of visited) console.log(`  ${place}`);
if (violations.length > 0) {
  console.log(`\n${violations.length} violation(s):`);
  for (const { where, directive, blocked } of violations) {
    console.log(`  ${where}: ${directive} blocked ${blocked}`);
  }
  process.exit(1);
}
console.log("\nNo violation.");
