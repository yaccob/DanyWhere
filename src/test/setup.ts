// DanyWhere: the preload of the component tests (`bunfig.toml`, `bun test`).
// It gives every test file a DOM, replaces `src/bindings.ts` and
// `src/i18n/index.ts` before any component loads, answers the Tauri plugins,
// lets frames load the user manual's pages (`manual-frame.ts`), and after
// every test puts back what a test may have changed (`putBack.ts`). How to
// write a test: AGENTS.md, "Component tests".
import "./dom";
import { afterEach, mock } from "bun:test";
import { create } from "zustand";
import * as zustand from "zustand";
import * as bindings from "./bindings-mock";
import * as testI18n from "./i18n";
import { tracking } from "./stores";

// Every store is made through zustand's `create`; noted there, each one goes
// back to its first state after every test (`stores.ts`). The real `create`
// is taken before the stand-in replaces it.
const realCreate = create;
mock.module("zustand", () => ({ ...zustand, create: tracking(realCreate) }));

mock.module("@/bindings", () => ({
  commands: bindings.commands,
  events: bindings.events,
}));
mock.module("@/i18n", () => testI18n);
// Modules that use Vite's `import.meta.glob`, which bun doesn't have, get a
// stand-in here (`src/i18n/index.ts` above). The release notes: none.
mock.module("@/components/whats-new/releaseNotes", () => ({
  findReleaseNoteToShow: () => null,
  findLatestReleaseNote: () => null,
}));

// Loaded only now, so they see the stand-ins above.
const { installTauriMocks } = await import("./tauri-mock");
const { installManualPages } = await import("./manual-frame");
const { putBack } = await import("./putBack");

installTauriMocks();
installManualPages();

afterEach(putBack);
