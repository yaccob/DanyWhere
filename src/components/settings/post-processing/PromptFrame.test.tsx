// The prompt editor says what DanyWhere sends around a prompt: the fixed form
// of `danywhere-core`'s `llm_request.rs`, never the frame with <transcript>
// tags that went before it, which no request carries any more.
import { describe, expect, test } from "bun:test";
import React from "react";
import { screen } from "@testing-library/react";
import type { LLMPrompt, PromptOrderEntry } from "@/bindings";
import { press, renderPage } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { PromptLibraryList } from "./PromptLibraryList";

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
  { id: "prompt_1795300000002", active: false },
];

const openEditor = async (name: string) => {
  await renderPage(
    <PromptLibraryList
      prompts={PROMPTS}
      order={ORDER}
      onOrderChange={() => {}}
      onSave={async () => true}
      onCreate={async () => true}
      onDelete={async () => {}}
    />,
  );
  await press(screen.getByRole("button", { name: `Edit “${name}”` }));
};

describe("the prompt editor's words on what is sent", () => {
  test("show no frame with <transcript> tags", async () => {
    await openEditor("Dictation");
    const shown = visibleText();
    expect(shown.includes("Sent Before Your Instructions")).toBe(false);
    expect(shown.includes("<transcript>")).toBe(false);
    expect(shown.includes("between <transcript> tags")).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("say that the dictation and what goes along follow in a fixed form", async () => {
    await openEditor("Dictation");
    const shown = visibleText();
    expect(
      shown.includes(
        "DanyWhere sends your instructions in a fixed form of its own: an opening that explains the request before them, the dictation after them and, depending on the profile, your word lists, earlier dictations and pieces.",
      ),
    ).toBe(true);
    expect(shown.includes("“Show what was sent”")).toBe(true);
  });

  test("ask a prompt with ${output} to drop it, without a text above that no longer shows", async () => {
    await openEditor("Old Style");
    const shown = visibleText();
    expect(
      shown.includes(
        "DanyWhere now sends the dictation by itself, in a fixed form of its own",
      ),
    ).toBe(true);
    expect(shown.includes("the text above")).toBe(false);
  });
});
