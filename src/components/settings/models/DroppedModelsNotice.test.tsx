// DanyWhere (the user's 173 a): model files in the models folder DanyWhere
// no longer runs (Whisper files in the old .bin format, models of other
// families placed by hand) are no models in the list any more. The Models page names them, says what they take
// up, and deletes them with one click.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { DroppedModel } from "@/bindings";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { press, raisedNotices, renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";
import DroppedModelsNotice from "./DroppedModelsNotice";

const dropped = (id: string, name: string, size_mb: number): DroppedModel => ({
  id,
  name,
  filename: `${id}.bin`,
  size_mb,
  in_models_folder: true,
});

const SMALL = dropped("small", "Whisper Small", 465);
const MOONSHINE = dropped("moonshine-base", "Moonshine Base", 55);

describe("DroppedModelsNotice", () => {
  test("shows nothing while nothing fell away", async () => {
    mockCommand("getDroppedModels", async () => []);
    const { container } = await renderPage(<DroppedModelsNotice />);
    expect(container.textContent).toBe("");
  });

  test("names the files that fell away and what they take up", async () => {
    mockCommand("getDroppedModels", async () => [SMALL, MOONSHINE]);
    const { container } = await renderPage(<DroppedModelsNotice />);
    const text = visibleText(container);
    expect(text).toContain("Some models no longer work with DanyWhere");
    expect(text).toContain(
      "Whisper Small, Moonshine Base: DanyWhere no longer supports some model families or Whisper files in the old .bin format.",
    );
    expect(text).toContain("520 MB");
    expect(rawTextIn(container)).toEqual([]);
  });

  test("says what they take up in the app's language", async () => {
    await switchTestLanguage("de");
    mockCommand("getDroppedModels", async () => [
      dropped("large", "Whisper Large", 1000),
      MOONSHINE,
    ]);
    const { container } = await renderPage(<DroppedModelsNotice />);
    expect(visibleText(container).replace(/\s/g, " ")).toContain(
      "Sie belegen 1,0 GB auf deinem Computer.",
    );
  });

  test("deletes every one of them and goes away", async () => {
    let left = [SMALL, MOONSHINE];
    mockCommand("getDroppedModels", async () => left);
    mockCommand("deleteDroppedModel", async (id) => {
      left = left.filter((m) => m.id !== id);
      return ok(null);
    });
    const { container } = await renderPage(<DroppedModelsNotice />);

    await press(screen.getByRole("button", { name: "Delete models" }));

    expect(callsOf("deleteDroppedModel")).toEqual([
      ["small"],
      ["moonshine-base"],
    ]);
    expect(container.textContent).toBe("");
    expect(raisedNotices()).toEqual([]);
  });

  test("says so when a file can't be deleted", async () => {
    mockCommand("getDroppedModels", async () => [SMALL]);
    mockCommand("deleteDroppedModel", async () => err("permission denied"));
    await renderPage(<DroppedModelsNotice />);

    await press(screen.getByRole("button", { name: "Delete models" }));

    expect(raisedNotices()).toEqual([
      "Some old models couldn't be deleted. Check the log for details.",
    ]);
  });
});
