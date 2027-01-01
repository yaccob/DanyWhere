// DanyWhere: the keys outside the page "Workflow" look as they always do: in
// the page's own colours, with no style of their own. Only the form of a
// transition draws its key by what happens to it (`keyLooks.test.tsx` there).
import { afterEach, expect, test } from "bun:test";
import { cleanup, screen } from "@testing-library/react";
import { marked } from "@/lib/keyedText";
import { renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { KeyedText } from "./KeyedText";
import { Keycaps } from "./Keycaps";

afterEach(cleanup);

const CAP =
  "relative inline-flex items-center justify-center border font-display font-semibold leading-none select-none transition-[transform,box-shadow,background-color] duration-[70ms] ease-out";
const SM = "h-[30px] min-w-[30px] px-[9px] rounded-[7px] text-small";
const LINE = "h-[25px] min-w-[25px] px-[7px] rounded-[6px] text-[13px]";
const UP =
  "shadow-[0_3px_0_0_var(--color-plum)] bg-background text-plum border-plum";
const DOWN =
  "translate-y-[3px] shadow-none bg-plum text-background border-plum";
const PARTIAL =
  "translate-y-[3px] shadow-none border-dashed bg-background text-plum border-plum";

/** The keys drawn, each by its classes and whether it has a style. */
const caps = () =>
  [...screen.getByRole("img").children].map((cap) => ({
    label: cap.textContent,
    looks: cap.className.trim().replace(/\s+/g, " "),
    style: cap.getAttribute("style"),
  }));

test("a key that is up, one that is down and one still being pressed", async () => {
  setOsType("macos");
  for (const [props, looks] of [
    [{}, `${CAP} ${SM} ${UP}`],
    [{ pressed: true }, `${CAP} ${SM} ${DOWN}`],
    [{ partial: true }, `${CAP} ${SM} ${PARTIAL}`],
    [{ size: "line" }, `${CAP} ${LINE} ${UP}`],
  ] as const) {
    await renderPage(<Keycaps binding="option+f9" osType="macos" {...props} />);
    expect(caps()).toEqual(
      ["⌥", "F9"].map((label) => ({ label, looks, style: null })),
    );
    cleanup();
  }
});

test("a key in a text", async () => {
  setOsType("macos");
  await renderPage(<KeyedText text={`press ${marked("f9")}`} />);
  expect(caps()).toEqual([
    { label: "F9", looks: `${CAP} ${LINE} ${UP}`, style: null },
  ]);
});
