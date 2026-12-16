// The badge "Runs alone" explains itself as an info button does: a screen
// reader hears its text on arrival, and the keyboard and assistive
// technology open it as the mouse does.
import { describe, expect, test } from "bun:test";
import React from "react";
import { act, fireEvent, screen } from "@testing-library/react";
import type { LLMPrompt, PromptOrderEntry } from "@/bindings";
import { renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { PromptLibraryList } from "./PromptLibraryList";

const RUNS_ALONE =
  "This prompt still contains ${output}, so it runs alone: while it is active, the other active prompts are left out.";

const PROMPTS: LLMPrompt[] = [
  { id: "prompt_1795300000001", name: "Dictation", prompt: "Fix it." },
  {
    id: "prompt_1795300000002",
    name: "Old Style",
    prompt: "Improve this: ${output}",
  },
];
const ORDER: PromptOrderEntry[] = [
  { id: "prompt_1795300000001", active: true },
  { id: "prompt_1795300000002", active: true },
];

const renderList = () =>
  renderPage(
    <PromptLibraryList
      prompts={PROMPTS}
      order={ORDER}
      onOrderChange={() => {}}
      onSave={async () => true}
      onCreate={async () => true}
      onDelete={async () => {}}
    />,
  );

const shownTexts = () =>
  screen.queryAllByRole("tooltip").map((tip) => tip.textContent ?? "");

const badge = () => screen.getByRole("button", { name: "Runs alone" });

const key = async (element: Element, name: string) => {
  await act(async () => {
    fireEvent.keyDown(element, {
      key: name,
      code: name === " " ? "Space" : name,
    });
    fireEvent.keyUp(element, {
      key: name,
      code: name === " " ? "Space" : name,
    });
  });
  await settle();
};

describe("the badge “Runs alone”", () => {
  test("is named by its word and described by its text on arrival", async () => {
    await renderList();
    const button = badge();

    const described = button.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(described)?.textContent).toBe(RUNS_ALONE);
    expect(button.getAttribute("aria-expanded")).toBe("false");
    expect(shownTexts()).toEqual([]);
  });

  test("opens and closes on Enter", async () => {
    await renderList();
    const button = badge();
    act(() => button.focus());
    await key(button, "Escape");
    expect(shownTexts()).toEqual([]);

    await key(button, "Enter");
    expect(shownTexts()).toEqual([RUNS_ALONE]);
    expect(button.getAttribute("aria-expanded")).toBe("true");

    await key(button, "Enter");
    expect(shownTexts()).toEqual([]);
  });

  test("opens on Space", async () => {
    await renderList();
    const button = badge();
    act(() => button.focus());
    await key(button, "Escape");

    await key(button, " ");

    expect(shownTexts()).toEqual([RUNS_ALONE]);
  });

  test("opens on a press without pointer and focus, and closes on the next", async () => {
    await renderList();
    const before = document.activeElement;
    const button = badge();

    await act(async () => {
      fireEvent.click(button, { detail: 0 });
    });
    await settle();
    expect(shownTexts()).toEqual([RUNS_ALONE]);
    expectSame(document.activeElement, before);

    await act(async () => {
      fireEvent.click(button, { detail: 0 });
    });
    await settle();
    expect(shownTexts()).toEqual([]);
  });
});
