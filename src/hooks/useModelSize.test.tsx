// A model's or a download's size reads in the app's language, not in the
// system's: with the app in German on an English system, "1,000 MB" would
// read as one megabyte. From 1000 MB on the size is told in GB, so no size
// needs a thousands separator.
import { describe, expect, test } from "bun:test";
import { renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { useModelSize } from "./useModelSize";

const Sizes: React.FC<{ sizes: (number | null | undefined)[] }> = ({
  sizes,
}) => {
  const size = useModelSize();
  return <p>{sizes.map((mb) => size(mb)).join(" | ")}</p>;
};

/** What the page shows, with a no-break space as a plain one. */
const shown = async (sizes: (number | null | undefined)[]) => {
  const { container } = await renderPage(<Sizes sizes={sizes} />);
  return (container.textContent ?? "").replace(/\s/g, " ");
};

describe("useModelSize", () => {
  test("the system's locale is English here, so the cases below tell", () => {
    expect(new Intl.NumberFormat().format(1.5)).toBe("1.5");
  });

  test("writes German sizes in German on an English system", async () => {
    await switchTestLanguage("de");
    expect(await shown([1536, 1000, 999, 465, 42.5, 15360])).toBe(
      "1,5 GB | 0,98 GB | 999 MB | 465 MB | 42,5 MB | 15 GB",
    );
  });

  test("writes English sizes in English", async () => {
    expect(await shown([1536, 1000, 999.4, 999.6, 42.5])).toBe(
      "1.5 GB | 0.98 GB | 999 MB | 0.98 GB | 42.5 MB",
    );
  });

  test("an unknown size is a text in the app's language", async () => {
    expect(await shown([null, 0, undefined, Number.NaN, -3])).toBe(
      "Unknown size | Unknown size | Unknown size | Unknown size | Unknown size",
    );
    await switchTestLanguage("de");
    expect(await shown([null])).toBe("Größe unbekannt");
  });
});
