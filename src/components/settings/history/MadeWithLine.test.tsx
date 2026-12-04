// DanyWhere: what made the version shown, under an entry's text in History
// (user, 2026-11-29): one line with the prompt, profile, provider and model,
// and on request the prompts' texts as sent and the instruction. Versions
// from before keep what they kept: the prompt's name, and for the latest
// post-processing the text Handy's column holds.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import React from "react";
import type { HistoryVersion, VersionStep } from "@/bindings";
import { MadeWithLine } from "./MadeWithLine";
import type { MadeWithEntry } from "./madeWith";
import { switchTestLanguage } from "@/test/i18n";
import { press, settle } from "@/test/render";
import {
  answerLocalModels,
  localModel,
  smallModel,
} from "@/test/postProcessSetupFixtures";
import { rawTextIn, visibleText } from "@/test/visible";

const PROVIDERS = [
  { id: "anthropic", label: "Anthropic" },
  { id: "custom", label: "Custom" },
];

const transcription: HistoryVersion = {
  text: "raw words",
  steps: [{ by: "transcription", at: 1_000, prompt_name: null }],
};

const aiStep = (step: Partial<VersionStep>): VersionStep => ({
  by: "ai",
  at: 2_000,
  prompt_name: null,
  ...step,
});

const entryWith = (
  step: Partial<VersionStep>,
  rest: Partial<MadeWithEntry> = {},
): MadeWithEntry => ({
  versions: [transcription, { text: "Clean words.", steps: [aiStep(step)] }],
  post_processed_text: null,
  post_process_prompt: null,
  spoken_instruction: null,
  ...rest,
});

const RECORDED: Partial<VersionStep> = {
  prompt_name: "Grammar + Formal",
  prompts: [
    { name: "Grammar", text: "Fix the grammar." },
    { name: "Formal", text: "Make it formal.\nKeep the names." },
  ],
  profile: { id: "profile_1795300000001", name: "Arbeit" },
  provider: "anthropic",
  model: "claude-sonnet-4-5",
  instruction: "translate it into English",
};

const line = (entry: MadeWithEntry, shown = 1) => (
  <MadeWithLine entry={entry} shown={shown} providers={PROVIDERS} />
);

const toggle = () => screen.getByRole("button", { name: /what was sent/u });

describe("what made the version shown", () => {
  test("names the prompt, profile, provider and model in one line", () => {
    render(line(entryWith(RECORDED)));
    const text = visibleText(document.body);
    expect(text).toContain("Post-processed with “Grammar + Formal”");
    expect(text).toContain("+ your instruction");
    expect(text).toContain("Profile “Arbeit”");
    expect(text).toContain("Anthropic");
    expect(text).toContain("claude-sonnet-4-5");
    // The texts only on request.
    expect(text).not.toContain("Fix the grammar.");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("opens to the prompts' texts as sent and the instruction", async () => {
    render(line(entryWith(RECORDED)));
    expect(toggle().getAttribute("aria-expanded")).toBe("false");
    await press(toggle());
    expect(toggle().getAttribute("aria-expanded")).toBe("true");
    const text = visibleText(document.body);
    expect(text).toContain("Grammar");
    expect(text).toContain("Fix the grammar.");
    expect(text).toContain("Make it formal.");
    expect(text).toContain("Keep the names.");
    expect(text).toContain("Your instruction:");
    expect(text).toContain("translate it into English");
    await press(toggle());
    expect(visibleText(document.body)).not.toContain("Fix the grammar.");
  });

  test("a spoken instruction is named as spoken", async () => {
    render(
      line(
        entryWith(
          {
            ...RECORDED,
            spoken_instruction: true,
            instruction: "auf Polnisch",
          },
          { spoken_instruction: "auf Polnisch" },
        ),
      ),
    );
    expect(visibleText(document.body)).toContain("+ spoken instruction");
    await press(toggle());
    const text = visibleText(document.body);
    expect(text).toContain("Spoken instruction:");
    expect(text).toContain("auf Polnisch");
  });

  test("nothing for a version post-processing didn't make", () => {
    render(line(entryWith(RECORDED), 0));
    expect(visibleText(document.body)).toBe("");
  });

  test("an old version shows the text Handy's column kept for it", async () => {
    render(
      line(
        entryWith(
          { prompt_name: "Grammar" },
          {
            post_processed_text: "Clean words.",
            post_process_prompt: "Fix the grammar, old text.",
          },
        ),
      ),
    );
    expect(visibleText(document.body)).toContain(
      "Post-processed with “Grammar”",
    );
    await press(toggle());
    const text = visibleText(document.body);
    expect(text).toContain("Sent:");
    expect(text).toContain("Fix the grammar, old text.");
  });

  test("an old version without it says only the name was kept", async () => {
    render(line(entryWith({ prompt_name: "Grammar" })));
    await press(toggle());
    expect(visibleText(document.body)).toContain(
      "Only the prompt's name was kept for this version.",
    );
  });

  test("a profile without a name is the defaults", () => {
    render(
      line(entryWith({ ...RECORDED, profile: { id: "default", name: "" } })),
    );
    expect(visibleText(document.body)).toContain("Profile “Defaults”");
  });

  // DanyWhere: the text selected when the dictation started (user,
  // 2026-11-29): as context, or the text an instruction alone reworked.
  test("a version made with the selection as context says so", () => {
    render(line(entryWith({ ...RECORDED, selection: "context" })));
    expect(visibleText(document.body)).toContain(
      "Post-processed with “Grammar + Formal” + your instruction + selected text",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a version that reworked the selection says so", () => {
    render(
      line(
        entryWith(
          {
            prompt_name: "Grammar",
            spoken_instruction: true,
            instruction: "translate it into English",
            selection: "rework",
          },
          { spoken_instruction: "translate it into English" },
        ),
      ),
    );
    expect(visibleText(document.body)).toContain(
      "Post-processed with “Grammar” + spoken instruction, selected text reworked",
    );
  });

  test("a version without the selection says nothing of one", () => {
    render(line(entryWith(RECORDED)));
    expect(visibleText(document.body)).not.toContain("selected text");
  });

  test("names the selection in the user's language", () => {
    switchTestLanguage("de");
    render(line(entryWith({ prompt_name: "Grammar", selection: "rework" })));
    expect(visibleText(document.body)).toContain(
      "Nachbearbeitet mit „Grammar“, markierter Text überarbeitet",
    );
  });

  test("speaks the user's language", () => {
    switchTestLanguage("de");
    render(line(entryWith(RECORDED)));
    const text = visibleText(document.body);
    expect(text).toContain("Nachbearbeitet mit „Grammar + Formal“");
    expect(text).toContain("Profil „Arbeit“");
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// A model on this computer by its name, as its menu shows it (sidecar qa
// 2026-12-04_1255); an id the catalog doesn't know as stored. A cloud
// provider's model keeps its id.
describe("what made the version: a model on this computer", () => {
  const LOCAL = [...PROVIDERS, { id: "local", label: "DanyWhere (local)" }];
  const localLine = (model: string) => (
    <MadeWithLine
      entry={entryWith({ ...RECORDED, provider: "local", model })}
      shown={1}
      providers={LOCAL}
    />
  );

  test("names the model, not its id", async () => {
    answerLocalModels([localModel(), smallModel()]);
    render(localLine("gemma-4-4b"));
    await settle();
    const text = visibleText(document.body);
    expect(text).toContain("DanyWhere (local) · Gemma 4 4B");
    expect(text).not.toContain("gemma-4-4b");
  });

  test("an id the catalog doesn't know as stored", async () => {
    answerLocalModels([localModel(), smallModel()]);
    render(localLine("gemma-3-12b-old"));
    await settle();
    expect(visibleText(document.body)).toContain("gemma-3-12b-old");
  });
});
