// A download's speed reads in the app's language: "1,5 MB/s" in German,
// whatever the system's locale.
import { describe, expect, test } from "bun:test";
import { renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { visibleText } from "@/test/visible";
import ProgressBar from "./ProgressBar";

const speedShown = async () => {
  const { container } = await renderPage(
    <ProgressBar
      progress={[{ id: "small", percentage: 40, speed: 1.46 }]}
      showSpeed
    />,
  );
  return visibleText(container).replace(/\s/g, " ");
};

describe("ProgressBar", () => {
  test("says the speed in English", async () => {
    expect(await speedShown()).toBe("1.5 MB/s");
  });

  test("says the speed in German with a decimal comma", async () => {
    await switchTestLanguage("de");
    expect(await speedShown()).toBe("1,5 MB/s");
  });
});
