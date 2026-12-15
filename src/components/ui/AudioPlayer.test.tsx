// The player's position as the eye reads it beside the bar, for a screen
// reader too: minutes and seconds, not the raw seconds.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { AudioPlayer } from "./AudioPlayer";

describe("the player's position", () => {
  test("says the time as the player shows it", () => {
    render(<AudioPlayer src="recording.wav" />);
    const position = screen.getByRole("slider", { name: "Playback position" });
    expect(position.getAttribute("aria-valuetext")).toBe("0:00");
  });
});
