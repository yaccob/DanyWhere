// DanyWhere: the built windows (`bun run build`) in a headless browser of
// Playwright, for the checks that need a real layout or a real policy
// (`check-csp-in-browser.ts`, `check-window-fit-in-browser.ts`): the files
// served from `dist/`, and a stand-in for the backend that answers every
// command with an empty value of its type and the settings with the
// component tests' fixture.
import { existsSync, readFileSync, statSync } from "node:fs";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";
import { settingsWith } from "../src/test/fixtures";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const DIST = join(ROOT, "dist");

if (!existsSync(join(DIST, "index.html"))) {
  console.error("No build in dist/: run `bun run build` first.");
  process.exit(2);
}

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

/** Serves the built app on this computer; `headers`: what a file gets
 * besides its type, `html` being the page's text and `null` for any other
 * file. */
export const serveBuild = (
  headers: (html: string | null) => Record<string, string> = () => ({}),
) => {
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
        headers: { "Content-Type": type, ...headers(html) },
      });
    },
  });
  return { server, origin: `http://127.0.0.1:${server.port}` };
};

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

/** The system the window believes it runs on. */
export type System = "macos" | "windows" | "linux";

const SYSTEMS: Record<System, Record<string, string>> = {
  macos: {
    os_type: "macos",
    platform: "macos",
    family: "unix",
    version: "26.0.0",
    arch: "aarch64",
    eol: "\n",
    exe_extension: "",
  },
  windows: {
    os_type: "windows",
    platform: "windows",
    family: "windows",
    version: "10.0.26100",
    arch: "x86_64",
    eol: "\r\n",
    exe_extension: "exe",
  },
  linux: {
    os_type: "linux",
    platform: "linux",
    family: "unix",
    version: "6.0.0",
    arch: "x86_64",
    eol: "\n",
    exe_extension: "",
  },
};

/** The script that puts the stand-in in the backend's place, for the window
 * `label` on `system`. */
export const installBackend = (
  label: string,
  answers: Record<string, unknown>,
  system: System = "linux",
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
  window.__TAURI_OS_PLUGIN_INTERNALS__ = ${JSON.stringify(SYSTEMS[system])};
})();`;

/** The stand-in's answers: the component tests' settings, with `spec` in
 * them, and an empty value of its type for every other command. */
export const answersWith = (
  onboardingDone: boolean,
  spec: Parameters<typeof settingsWith>[0] = {},
): Record<string, unknown> => {
  const settings = {
    ...settingsWith(spec),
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
    "plugin:macos-permissions|check_accessibility_permission": true,
    "plugin:macos-permissions|check_microphone_permission": true,
  };
};
