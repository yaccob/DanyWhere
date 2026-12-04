// DanyWhere: the connected card of the model on this computer describes the
// model the setup uses, not the suggested one (review of
// feat/more-local-models, finding 3; sidecar qa 2026-12-04_1255). With
// Gemma 4 E4B in the defaults the card named Gemma 4 12B with its state,
// and its "Delete model" deleted the 12B's file, a model the user didn't
// use. The card now takes the model its way names (`way.model`); a blank
// id or one the catalog doesn't know stands for the suggested model, as the
// backend runs it.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { press, raisedNotices, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  answerLocalModels,
  answerStatus,
  localModel,
  readyLocal,
  setupSettings,
  smallModel,
} from "@/test/postProcessSetupFixtures";
import type { LocalModelStatus } from "@/bindings";

const SMALL = "gemma-4-4b";

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

/** The suggested model downloaded and ready, the smaller one downloaded
 * and idle: the two states tell the models apart. */
const bothDownloaded = (): LocalModelStatus[] => [
  localModel({ downloaded: true, activity: { state: "ready" } }),
  smallModel({ downloaded: true }),
];

/** The defaults' page with the provider `local` and `stored` as its model,
 * set up; the backend's setup status names the same id. */
const renderWith = async (
  stored: string,
  models: LocalModelStatus[] | (() => LocalModelStatus[]) = bothDownloaded,
) => {
  answerStatus(
    readyLocal({
      model: stored,
      way: { kind: "local_model", model: stored },
    }),
  );
  answerLocalModels(models);
  return renderPage(<PostProcessingSettings />, {
    settings: setupSettings(
      null,
      {
        defaults: {
          post_process_provider_id: "local",
          post_process_models: { local: stored },
        },
      },
      { finished: true },
    ),
    scope: DEFAULTS_SCOPE,
  });
};

/** Opens the card, folded to one line on the page. */
const openCard = async () => {
  const change = button("Change …");
  if (change?.getAttribute("aria-expanded") === "false") await press(change);
};

beforeEach(() => {
  setOsType("macos");
});

describe("the connected card follows the model the setup uses", () => {
  test("folded: the title names that model with its state", async () => {
    await renderWith(SMALL);
    expect(visibleText()).toContain(
      "On this computer: Gemma 4 4B · downloaded",
    );
    expect(visibleText()).not.toContain("Gemma 4 12B");
    expect(rawTextIn()).toEqual([]);
  });

  test("open: the state line is that model's", async () => {
    await renderWith(SMALL);
    await openCard();
    expect(visibleText()).toContain("On this computer: Gemma 4 4B");
    expect(visibleText()).toContain(
      "Downloaded. Loads with the next dictation, which takes about half a minute.",
    );
    expect(visibleText()).not.toContain("Downloaded and ready.");
    expect(rawTextIn()).toEqual([]);
  });

  test("Delete model asks with that model's size and deletes that model", async () => {
    let models = bothDownloaded();
    mockCommand("deleteLocalModel", async () => {
      models = [models[0], smallModel()];
      return ok(null);
    });
    await renderWith(SMALL, () => models);
    await openCard();
    await press(button("Delete model")!);
    expect(callsOf("deleteLocalModel")).toEqual([]);
    const confirm = button("Click again to delete the model (3.0 GB)");
    expect(confirm).not.toBeNull();
    await press(confirm!);
    expect(callsOf("deleteLocalModel")).toEqual([[SMALL]]);
  });

  test("a failed delete says that model's reason", async () => {
    mockCommand("deleteLocalModel", async () => err("the file is in use"));
    await renderWith(SMALL);
    await openCard();
    await press(button("Delete model")!);
    await press(button(/^Click again to delete the model/)!);
    expect(callsOf("deleteLocalModel")).toEqual([[SMALL]]);
    expect(raisedNotices()).toContain("Model Not Deleted | the file is in use");
  });

  test("Try it says when that model loads, not when another one does", async () => {
    mockCommand("runPostProcessSample", () => new Promise(() => {}));
    await renderWith(SMALL);
    await press(button("Try it")!);
    const loading = "The model is loading, which takes about half a minute";
    await act(async () => {
      emitEvent("localModelActivityChanged", {
        model_id: SMALL,
        activity: { state: "loading" },
        request_waits: true,
      });
    });
    expect(visibleText()).toContain(loading);
    await act(async () => {
      emitEvent("localModelActivityChanged", {
        model_id: "gemma-4-12b",
        activity: { state: "loading" },
        request_waits: false,
      });
    });
    expect(visibleText()).not.toContain(loading);
  });

  test("the sample's answer names that model, not its id", async () => {
    mockCommand("runPostProcessSample", async () =>
      ok({ output: "Done.", model: SMALL, millis: 4000 }),
    );
    await renderWith(SMALL);
    await press(button("Try it")!);
    expect(visibleText()).toContain("4.0 s with Gemma 4 4B");
    expect(visibleText()).not.toContain(SMALL);
  });

  for (const [what, stored] of [
    ["an id the catalog doesn't know", "gemma-3-12b-old"],
    ["a blank id", "  "],
  ] as const) {
    test(`${what}: the suggested model, which the backend runs`, async () => {
      await renderWith(stored);
      expect(visibleText()).toContain("On this computer: Gemma 4 12B · ready");
      await openCard();
      await press(button("Delete model")!);
      await press(button("Click again to delete the model (6.5 GB)")!);
      expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-12b"]]);
      expect(rawTextIn()).toEqual([]);
    });
  }
});
