import { describe, expect, setSystemTime, test } from "bun:test";
import { render } from "@testing-library/react";
import { callsOf } from "@/test/bindings-mock";
import { TOLD_EVERY_MS, useWindowUseNote } from "./useWindowUseNote";

function Window() {
  useWindowUseNote();
  return <input id="field" type="text" />;
}

const T0 = new Date("2026-12-19T01:00:00Z").getTime();

function at(ms: number) {
  setSystemTime(new Date(T0 + ms));
}

describe("useWindowUseNote", () => {
  test("a key, a click, a scroll or a touch tells a use, at most every 30 s", () => {
    at(0);
    render(<Window />);
    expect(callsOf("noteWindowUse")).toEqual([]);
    document
      .getElementById("field")!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "a", bubbles: true }));
    expect(callsOf("noteWindowUse")).toHaveLength(1);
    at(1_000);
    document.dispatchEvent(new Event("pointerdown"));
    document.dispatchEvent(new Event("wheel"));
    expect(callsOf("noteWindowUse")).toHaveLength(1);
    at(TOLD_EVERY_MS);
    document.dispatchEvent(new Event("wheel"));
    expect(callsOf("noteWindowUse")).toHaveLength(2);
    at(2 * TOLD_EVERY_MS + 1);
    document.dispatchEvent(new Event("touchstart"));
    expect(callsOf("noteWindowUse")).toHaveLength(3);
  });

  test("a window nobody touches tells nothing", () => {
    at(0);
    render(<Window />);
    at(10 * TOLD_EVERY_MS);
    document.dispatchEvent(new Event("mousemove"));
    expect(callsOf("noteWindowUse")).toEqual([]);
  });
});
