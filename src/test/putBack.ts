// DanyWhere: what the preload (`src/test/setup.ts`) does after every test.
// All test files run in one process, in an order that differs from machine
// to machine (and with `bun test --randomize`, from run to run), so every
// test must leave the next one, in its own file or in another, what the
// first one found: nothing rendered, the stand-ins without answers or
// calls, every zustand store at its first state (`stores.ts`), no saving
// and no change under way that a test never answered, no sizes a test gave
// (`layout.ts`), empty storages, the
// real clock, the language English. `environment.test.tsx` holds it to that.
import { setSystemTime } from "bun:test";
import { cleanup } from "@testing-library/react";
import { forgetSavings } from "@/lib/fieldSaves";
import { forgetTurns } from "@/lib/inTurn";
import * as bindings from "./bindings-mock";
import * as testI18n from "./i18n";
import { forgetSizes } from "./layout";
import { resetManualPages } from "./manual-frame";
import { resetStores } from "./stores";
import { resetTauriMocks } from "./tauri-mock";

export const putBack = async (): Promise<void> => {
  cleanup();
  bindings.resetBindingsMock();
  resetTauriMocks();
  localStorage.clear();
  sessionStorage.clear();
  resetStores();
  forgetSavings();
  forgetTurns();
  resetManualPages();
  forgetSizes();
  setSystemTime();
  await testI18n.resetTestLanguage();
  document.body.innerHTML = "";
};
