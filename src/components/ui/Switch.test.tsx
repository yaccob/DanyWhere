// The switch is switched by its own track, never by the room beside it: a
// page may stretch what the component draws outermost over a whole line
// (a block in a list, a column), and a click there does nothing.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { press } from "@/test/render";
import { Switch } from "./Switch";
import { ToggleSwitch } from "./ToggleSwitch";

const shown = (disabled = false) => {
  const changes: boolean[] = [];
  const { container } = render(
    <Switch
      ariaLabel="Sounds"
      checked={false}
      onChange={(checked) => changes.push(checked)}
      disabled={disabled}
    />,
  );
  const input = screen.getByRole("checkbox", { name: "Sounds" });
  return {
    changes,
    input,
    outermost: container.firstElementChild!,
    track: input.nextElementSibling!,
  };
};

describe("the switch", () => {
  test("a click beside it, in the room a page gives it, does nothing", async () => {
    const { changes, outermost } = shown();
    await press(outermost);
    expect(changes).toEqual([]);
  });

  test("a click on its track switches it, once", async () => {
    const { changes, track } = shown();
    await press(track);
    expect(changes).toEqual([true]);
  });

  test("the keyboard and a screen reader reach the checkbox, which has its name", async () => {
    const { changes, input } = shown();
    input.focus();
    expect(document.activeElement === input).toBe(true);
    // Space, and assistive technology, click the checkbox itself.
    await press(input);
    expect(changes).toEqual([true]);
  });

  test("switched off, no click changes it", async () => {
    const { changes, input, outermost, track } = shown(true);
    for (const part of [input, outermost, track]) await press(part);
    expect(changes).toEqual([]);
  });

  test("in a settings row its text doesn't switch it, its track does", async () => {
    const changes: boolean[] = [];
    render(
      <ToggleSwitch
        label="Sounds"
        description="Plays a sound."
        checked={false}
        onChange={(checked) => changes.push(checked)}
      />,
    );
    await press(screen.getByRole("heading", { name: "Sounds" }));
    expect(changes).toEqual([]);
    await press(
      screen.getByRole("checkbox", { name: "Sounds" }).nextElementSibling!,
    );
    expect(changes).toEqual([true]);
  });
});
