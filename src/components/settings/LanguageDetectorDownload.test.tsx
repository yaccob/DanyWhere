// DanyWhere: the size beside the language detector's download is the size of
// what this computer fetches for it: the speech helper's folder, four files
// together (85 MB).
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import React from "react";
import { mockCommand } from "@/test/bindings-mock";
import { renderPage } from "@/test/render";
import { visibleText } from "@/test/visible";
import { LanguageDetectorDownload } from "./LanguageDetectorDownload";

/** The speech helper's identifier, four files together. */
const FOLDER_BYTES = 85_240_633;

const show = (downloading = false) => {
  mockCommand("getLanguageDetectorSizeBytes", async () => FOLDER_BYTES);
  return renderPage(
    <LanguageDetectorDownload downloading={downloading} percent={40} />,
  );
};

describe("the language detector's download", () => {
  test("names the size of what this computer fetches", async () => {
    await show();
    expect(visibleText()).toContain("81.3 MB");
  });

  test("shows the progress instead of a size while it downloads", async () => {
    await show(true);
    expect(screen.getByRole("status").textContent).toContain("40%");
    expect(visibleText()).not.toContain("MB");
  });
});
