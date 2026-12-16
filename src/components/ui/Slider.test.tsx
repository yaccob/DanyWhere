// The slider's value as the eye reads it beside it, for a screen reader
// too: the shown text, not the raw number.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { Slider } from "./Slider";

describe("the slider says its value as it shows it", () => {
  test("its shown text is its value text", () => {
    render(
      <Slider
        value={0.75}
        onChange={() => {}}
        min={0}
        max={1}
        label="Volume"
        description=""
        formatValue={(value) => `${Math.round(value * 100)}%`}
      />,
    );
    const slider = screen.getByRole("slider", { name: "Volume" });
    expect(slider.getAttribute("aria-valuetext")).toBe("75%");
  });

  test("with the value not shown, the same text", () => {
    render(
      <Slider
        value={3}
        onChange={() => {}}
        min={0}
        max={10}
        step={1}
        label="Days"
        description=""
        showValue={false}
        formatValue={(value) => `${value} days`}
      />,
    );
    expect(
      screen
        .getByRole("slider", { name: "Days" })
        .getAttribute("aria-valuetext"),
    ).toBe("3 days");
  });
});
