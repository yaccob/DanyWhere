// DanyWhere: what the app's windows may load, the Content-Security-Policy
// of `src-tauri/tauri.conf.json` (`app.security.csp`, and `devCsp` for
// `bun run tauri dev`), with one reason for every source it allows.
// `webview-policy.test.ts` keeps the policy and these reasons in step, and
// `check-csp-in-browser.ts` opens the built pages under it.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export type Policy = Record<string, string>;

const CONFIG = fileURLToPath(
  new URL("../src-tauri/tauri.conf.json", import.meta.url),
);

export const securityConfig = (): Record<string, unknown> =>
  JSON.parse(readFileSync(CONFIG, "utf8")).app.security;

/** Why each directive allows each source, in the built app. */
export const REASONS: Record<string, Record<string, string>> = {
  "default-src": {
    "'self'": "everything not named below comes from the app itself",
  },
  "script-src": {
    "'self'":
      "the app's own scripts, and the worker that lays out the workflow pictures (no worker-src names it, so this one holds); Tauri adds the hashes of the manual's inline scripts and a nonce for its own",
    "'wasm-unsafe-eval'":
      "the manual's search (Pagefind) compiles its WebAssembly index",
  },
  "style-src": {
    "'self'": "the app's own style sheets",
    "'unsafe-inline'":
      "inline styles: the user's theme and the onboarding's transitions add <style> elements, components and the manual set style attributes",
  },
  "img-src": {
    "'self'": "the app's icons, images and the release notes' pictures",
    "data:": "icons Vite inlines into the bundle as data URLs",
  },
  "font-src": {
    "'self'": "the bundled fonts (the CJK subset, the manual's)",
    "data:": "fonts a bundler inlines as data URLs",
  },
  "media-src": {
    "'self'": "the app's feedback sounds",
    "blob:":
      "History's player plays a recording from memory (URL.createObjectURL)",
  },
  "connect-src": {
    "'self'":
      "the app's own files fetched at run time (the manual's search index, the release notes)",
    "ipc:": "Tauri's calls to the backend on macOS and Linux",
    "http://ipc.localhost":
      "Tauri's calls to the backend on Windows, and its fallback elsewhere",
  },
  "frame-src": {
    "'self'": "the manual, shown in a frame of the manual window",
  },
  "object-src": {
    "'none'": "no plugins",
  },
  "base-uri": {
    "'self'": "no page may move its relative addresses elsewhere",
  },
};

/** What `bun run tauri dev` adds, and why. */
export const DEV_ONLY: Record<string, Record<string, string>> = {
  "script-src": {
    "'unsafe-inline'":
      "Vite's React refresh preamble is an inline script of the dev server's page",
  },
  "connect-src": {
    "ws://localhost:1420":
      "Vite's hot reload talks to the dev server (vite.config.ts, port 1420)",
  },
};

/** The policy as a header's value. */
export const headerOf = (policy: Policy): string =>
  Object.entries(policy)
    .map(([directive, sources]) => `${directive} ${sources}`)
    .join("; ");
