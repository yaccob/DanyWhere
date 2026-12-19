// DanyWhere: the language picker shows what a dictation's run does. Where
// the server that runs the model is told the language, the picker names
// that language and says why Auto is off, and it asks again once the place
// a dictation goes to changes (the server holds the model, or no longer).
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import React from "react";
import type { LanguageStatus } from "@/bindings";
import { callsOf, emitEvent, mockCommand } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { LanguageSelector } from "./LanguageSelector";

const MODEL =
  "handy-computer/whisper-large-v3-turbo-gguf/whisper-large-v3-turbo-q8_0.gguf";

const TOLD_CHINESE: LanguageStatus = {
  kind: "auto_unavailable",
  language: "zh",
  reason: { kind: "server_tells_language" },
};

const NOTE =
  "The server tells this model your language: on its own it mistakes one language for another";

const show = () =>
  renderPage(<LanguageSelector modelId={MODEL} />, {
    settings: settingsWith({
      app: { selected_language: "auto", spoken_languages: ["zh"] },
    }),
  });

/** The button that shows the language in use and opens the list. */
const picker = () => {
  const found = screen
    .getAllByRole("button")
    .find(
      (button) =>
        button.getAttribute("aria-haspopup") !== null ||
        button.querySelector("svg path[d='M19 9l-7 7-7-7']"),
    );
  if (!found) throw new Error("no language picker");
  return found;
};

describe("the language picker with a model the server is told the language of", () => {
  test("names the language told and says why Auto is off", async () => {
    mockCommand("getLanguageStatus", async () => TOLD_CHINESE);
    await show();
    expect(picker().textContent).toContain("Chinese");
    await press(picker());
    expect(document.body.textContent ?? "").toContain(NOTE);
    expect(rawTextIn()).toEqual([]);
  });

  test("asks again once the place a dictation goes to changes", async () => {
    let status: LanguageStatus = { kind: "auto" };
    mockCommand("getLanguageStatus", async () => status);
    await show();
    expect(picker().textContent).toContain("Auto");
    const asked = callsOf("getLanguageStatus").length;

    status = TOLD_CHINESE;
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: null,
        text_to: [],
        text_fallback: null,
      });
    });

    expect(callsOf("getLanguageStatus").length).toBeGreaterThan(asked);
    expect(picker().textContent).toContain("Chinese");
  });
});
