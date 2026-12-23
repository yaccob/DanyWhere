// The footer's model state in words, for a screen reader: the dot's colour
// says it to the eye only. The button keeps the text it shows as its name
// and gets the state's words as its description; a polite live region says
// a change, and a download once as it starts, not each percent.
import { describe, expect, test } from "bun:test";
import React from "react";
import { act, render, screen } from "@testing-library/react";
import { switchTestLanguage } from "@/test/i18n";
import ModelStatusButton from "./ModelStatusButton";

type Status = React.ComponentProps<typeof ModelStatusButton>["status"];

const button = (status: Status, displayText: string, busy = false) => (
  <ModelStatusButton
    status={status}
    displayText={displayText}
    isDropdownOpen={false}
    busy={busy}
    onClick={() => {}}
  />
);

/** Each state, the text the footer shows for it, and the words it says. */
const STATES: [Status, string, string][] = [
  ["ready", "Parakeet V3", "Model Ready"],
  ["loading", "Loading Parakeet V3...", "Loading Parakeet V3..."],
  ["downloading", "Downloading 42%", "Downloading 42%"],
  ["verifying", "Verifying Parakeet V3...", "Verifying Parakeet V3..."],
  ["error", "Failed to load model", "Model Error"],
  ["unloaded", "Parakeet V3", "Model Unloaded"],
  ["none", "No Model - Download Required", "No Model - Download Required"],
];

const said = () => screen.getByRole("status");

describe("the model's state in words", () => {
  for (const [status, shown, words] of STATES) {
    test(`${status}: “${words}”`, () => {
      render(button(status, shown));
      expect(
        screen.getByRole("button", { name: shown, description: words }),
      ).toBeTruthy();
    });
  }

  test("ready while History transcribes is still ready", () => {
    render(button("ready", "Parakeet V3", true));
    expect(
      screen.getByRole("button", {
        name: "Parakeet V3",
        description: "Model Ready",
      }),
    ).toBeTruthy();
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    render(button("unloaded", "Parakeet V3"));
    expect(
      screen.getByRole("button", {
        name: "Parakeet V3",
        description: "Modell entladen",
      }),
    ).toBeTruthy();
  });
});

describe("pointing at the model", () => {
  test("shows the whole text, in the app's language", async () => {
    await switchTestLanguage("de");
    const text = "Kein Modell - Download erforderlich";
    render(button("none", text));
    expect(screen.getByRole("button", { name: text }).title).toBe(text);
  });
});

describe("a change is said politely", () => {
  test("the live region is polite and says the state", () => {
    render(button("ready", "Parakeet V3"));
    expect(said().getAttribute("aria-live")).toBe("polite");
    expect(said().textContent).toBe("Model Ready");
  });

  test("each change of state, in order", () => {
    const { rerender } = render(button("ready", "Parakeet V3"));
    rerender(button("loading", "Loading Whisper Turbo..."));
    expect(said().textContent).toBe("Loading Whisper Turbo...");
    rerender(button("ready", "Whisper Turbo"));
    expect(said().textContent).toBe("Model Ready");
    rerender(button("error", "Failed to switch model"));
    expect(said().textContent).toBe("Model Error");
  });

  test("a download once as it starts, not each percent", () => {
    const { rerender } = render(button("ready", "Parakeet V3"));
    rerender(button("downloading", "Downloading 0%"));
    expect(said().textContent).toBe("Downloading 0%");
    for (const percent of [1, 2, 37, 99]) {
      act(() => {
        rerender(button("downloading", `Downloading ${percent}%`));
      });
      expect(said().textContent).toBe("Downloading 0%");
    }
    rerender(button("verifying", "Verifying Parakeet V3..."));
    expect(said().textContent).toBe("Verifying Parakeet V3...");
  });

  test("the words are no part of what the eye sees", () => {
    render(button("ready", "Parakeet V3"));
    expect(said().className).toContain("sr-only");
  });
});
