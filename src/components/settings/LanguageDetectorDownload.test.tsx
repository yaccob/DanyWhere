// DanyWhere: the size beside the language detector's download is the size of
// the detector this computer fetches: the speech helper's folder (85 MB)
// where the helper runs, transcribe.cpp's one file (45 MB) elsewhere. The
// page used to say the file's size everywhere.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import React from "react";
import { mockCommand } from "@/test/bindings-mock";
import { renderPage } from "@/test/render";
import { visibleText } from "@/test/visible";
import { LanguageDetectorDownload } from "./LanguageDetectorDownload";

/** The speech helper's identifier, four files together. */
const FOLDER_BYTES = 85_240_633;
/** transcribe.cpp's detector. */
const GGUF_BYTES = 45_299_872;

const show = (bytes: number, downloading = false) => {
  mockCommand("getLanguageDetectorSizeBytes", async () => bytes);
  return renderPage(
    <LanguageDetectorDownload downloading={downloading} percent={40} />,
  );
};

describe("the language detector's download", () => {
  test("names the size of what this computer fetches", async () => {
    await show(FOLDER_BYTES);
    expect(visibleText()).toContain("81.3 MB");
  });

  test("names the file's size where transcribe.cpp detects", async () => {
    await show(GGUF_BYTES);
    expect(visibleText()).toContain("43.2 MB");
  });

  test("shows the progress instead of a size while it downloads", async () => {
    await show(FOLDER_BYTES, true);
    expect(screen.getByRole("status").textContent).toContain("40%");
    expect(visibleText()).not.toContain("MB");
  });
});
