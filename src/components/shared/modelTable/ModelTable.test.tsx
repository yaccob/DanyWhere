// DanyWhere: the filters over the models, which stand under the search where
// they don't fit beside it. Where they fit is the browser's to say
// (`scripts/check-window-fit-in-browser.ts`); here: the bar knows where they
// stand, and with it their room under the search.
import { describe, expect, test } from "bun:test";
import { ModelsSettings } from "@/components/settings/models/ModelsSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { renderPage, settle } from "@/test/render";

const MODEL = "parakeet-ultra";

/** Whether the bar takes the filters to be under the search, with the
 * search at `top` and the filters at `filters`. */
const below = async (top: number, filters: number): Promise<boolean> => {
  withSizes({
    label: { top, height: 46 },
    "label + div": { top: filters, height: 26 },
  });
  mockCommand("getAvailableModels", () =>
    ok([modelInfo(MODEL, "Parakeet Ultra")]),
  );
  mockCommand("getCurrentModel", () => ok(MODEL));
  await useModelStore.getState().initialize();
  await renderPage(<ModelsSettings />, {
    settings: settingsWith({ defaults: { selected_model: MODEL } }),
    scope: DEFAULTS_SCOPE,
  });
  await settle();
  return document.querySelector("[data-filters-below]") !== null;
};

describe("the filters over the models", () => {
  test("beside the search", async () => {
    expect(await below(113, 123)).toBe(false);
  });

  test("under the search", async () => {
    expect(await below(113, 159)).toBe(true);
  });

  // Windows at 150 %: the web view divides the screen's pixels by the scale,
  // and the edge the two share comes out as two numbers.
  test("under the search on a screen scaled to 150 %", async () => {
    const top = Math.fround(170 / 1.5);
    const filters = Math.fround(239 / 1.5);
    expect(filters).toBeLessThan(top + 46);
    expect(await below(top, filters)).toBe(true);
  });
});
