// DanyWhere: the way the overlay's hint about the preview's missing model
// names (`PreviewHintLines.tsx`) is every click up to the tab with the
// switch, by the names the page, the button and the tab have in each language.
import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { render } from "@testing-library/react";
import React from "react";
import { switchTestLanguage } from "@/test/i18n";
import { PreviewHintLines } from "./PreviewHintLines";

const LOCALES = join(import.meta.dir, "../i18n/locales");

for (const language of readdirSync(LOCALES).sort()) {
  test(`the way in ${language}`, async () => {
    const names = JSON.parse(
      readFileSync(join(LOCALES, language, "translation.json"), "utf8"),
    );
    await switchTestLanguage(language);
    const { container } = render(
      <PreviewHintLines hint={{ model: "Nemotron Streaming 3.5" }} />,
    );
    const way = [
      names.sidebar.areas.defaults,
      names.sidebar.workflow,
      // The button's name with its dots on one line, as "Vorgaben …" in German.
      names.settings.workflow.bar.defaults.replace(" \u2026", "\u00a0\u2026"),
      names.settings.workflow.defaults.tabs.recording,
    ].join(" › ");
    expect(
      [...container.querySelectorAll("p")].map((line) => line.textContent),
    ).toEqual([
      names.overlay.previewHint.missing.replace(
        "{{model}}",
        "Nemotron Streaming 3.5",
      ),
      names.overlay.previewHint.download.replace("{{place}}", way),
    ]);
  });
}
