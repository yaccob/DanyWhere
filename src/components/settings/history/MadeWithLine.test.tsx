// DanyWhere: what made the version shown, under an entry's text in History
// (user, 2026-11-29): one line with the prompt and the profile. Since V1 of
// the sidecar's qa/2026-12-06_0515_verlauf-angaben-einheitlich.md it is
// always there: a version post-processing didn't make says so, and so does
// a dictation whose post-processing was asked for and gave nothing. The
// provider, the model and what was sent moved to the line "Sent"
// (`SentLine`).
import { describe, expect, test } from "bun:test";
import { cleanup, render, screen } from "@testing-library/react";
import React from "react";
import type { HistoryVersion, VersionStep } from "@/bindings";
import { MadeWithLine, type MadeWithLineEntry } from "./MadeWithLine";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";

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
  rest: Partial<MadeWithLineEntry> = {},
): MadeWithLineEntry => ({
  versions: [transcription, { text: "Clean words.", steps: [aiStep(step)] }],
  post_processed_text: null,
  post_process_prompt: null,
  post_process_requested: true,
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

const line = (entry: MadeWithLineEntry, shown = 1) => (
  <MadeWithLine entry={entry} shown={shown} />
);

const showButton = () =>
  screen.queryByRole("button", { name: /what was sent/u });

describe("what made the version shown", () => {
  test("names the prompt, the instruction and the profile in one line", () => {
    render(line(entryWith(RECORDED)));
    const text = visibleText(document.body);
    expect(text).toContain(
      "Post-processed with “Grammar + Formal” + your instruction · Profile “Arbeit”",
    );
    // Provider, model and what was sent are the line Sent's.
    expect(text).not.toContain("Anthropic");
    expect(text).not.toContain("claude-sonnet-4-5");
    expect(showButton() === null).toBe(true);
    expect(text).not.toContain("Fix the grammar.");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("a spoken instruction is named as spoken", () => {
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
  });

  test("an old version names its prompt", () => {
    render(line(entryWith({ prompt_name: "Grammar" })));
    expect(visibleText(document.body)).toContain(
      "Post-processed with “Grammar”",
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

// DanyWhere (V1): the line is always there, also where post-processing
// made nothing.
describe("a version post-processing didn't make", () => {
  const plain = (rest: Partial<MadeWithLineEntry> = {}): MadeWithLineEntry => ({
    versions: [transcription],
    post_processed_text: null,
    post_process_prompt: null,
    post_process_requested: false,
    spoken_instruction: null,
    ...rest,
  });

  test("a dictation without post-processing says it wasn't", () => {
    render(line(plain(), 0));
    expect(visibleText(document.body).trim()).toBe("Not post-processed");
  });

  test("one version of several is the transcription", () => {
    render(line(entryWith(RECORDED), 0));
    expect(visibleText(document.body).trim()).toBe(
      "This version is not post-processed",
    );
  });

  test("asked for, but no version came of it", () => {
    render(line(plain({ post_process_requested: true }), 0));
    expect(visibleText(document.body).trim()).toBe(
      "Post-processing requested, without a result",
    );
  });

  test("in the user's language", () => {
    switchTestLanguage("de");
    render(line(plain(), 0));
    expect(visibleText(document.body).trim()).toBe("Nicht nachbearbeitet");
    cleanup();
    render(line(entryWith(RECORDED), 0));
    expect(visibleText(document.body).trim()).toBe(
      "Diese Fassung ist nicht nachbearbeitet",
    );
    cleanup();
    render(line(plain({ post_process_requested: true }), 0));
    expect(visibleText(document.body).trim()).toBe(
      "Nachbearbeitung angefordert, ohne Ergebnis",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-08, "63: a"): the line of the post-processing says
// what a DanyWhere server had to do with it, in the words of the version's
// step (`stepLine`): it is the one line of an open entry that names the
// post-processing without a tooltip.
describe("a post-processing a DanyWhere server had to do with", () => {
  type Server = NonNullable<VersionStep["server"]>;
  const RAN: Server = { name: "trooper-frankfurt", part: "ran", sent: true };
  /** By a model of the server's own: the step has no provider. */
  const OWN_MODEL: Partial<VersionStep> = {
    ...RECORDED,
    provider: null,
    model: "gemma-4-12b",
    server: RAN,
  };

  test("a model of the server's own: on the server, after what it ran with", () => {
    render(line(entryWith(OWN_MODEL)));
    const text = visibleText(document.body);
    expect(text.trim()).toBe(
      "Post-processed with “Grammar + Formal” + your instruction on the server trooper-frankfurt · Profile “Arbeit”",
    );
    // A step without a provider leaves no gap and no id.
    expect(text).not.toContain("gemma-4-12b");
    expect(text).not.toContain("null");
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("handed on to the profile's provider: through the server", () => {
    render(line(entryWith({ ...RECORDED, instruction: null, server: RAN })));
    expect(visibleText(document.body).trim()).toBe(
      "Post-processed with “Grammar + Formal” through the server trooper-frankfurt · Profile “Arbeit”",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("made with the defaults, the provider is the one set at the time too", () => {
    render(
      line(
        entryWith({
          ...RECORDED,
          instruction: null,
          profile: { id: "default", name: "" },
          server: { name: "trooper-frankfurt", part: "failed" },
        }),
      ),
    );
    expect(visibleText(document.body).trim()).toStartWith(
      "Post-processed with “Grammar + Formal” by the provider set at the time, because the server couldn't do it · ",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("the server was to and didn't: the provider set at the time, and why", () => {
    for (const [part, why] of [
      ["unreachable", "because the server didn't answer"],
      ["failed", "because the server couldn't do it"],
      [
        "not_offered",
        "because the server doesn't offer the chosen post-processing",
      ],
    ] as const) {
      render(
        line(
          entryWith({
            ...RECORDED,
            instruction: null,
            server: { name: "trooper-frankfurt", part },
          }),
        ),
      );
      expect(visibleText(document.body).trim()).toBe(
        `Post-processed with “Grammar + Formal” by the provider set at the time, ${why} · Profile “Arbeit”`,
      );
      expect(rawTextIn(document.body)).toEqual([]);
      cleanup();
    }
  });

  test("a server whose name isn't known is the server", () => {
    render(
      line(
        entryWith({
          ...OWN_MODEL,
          instruction: null,
          server: { part: "ran", sent: true },
        }),
      ),
    );
    expect(visibleText(document.body).trim()).toBe(
      "Post-processed with “Grammar + Formal” on the server · Profile “Arbeit”",
    );
  });

  test("a post-processing no server was to run reads as before", () => {
    render(line(entryWith({ ...RECORDED, server: null })));
    expect(visibleText(document.body).trim()).toBe(
      "Post-processed with “Grammar + Formal” + your instruction · Profile “Arbeit”",
    );
  });

  test("in the user's language", async () => {
    await switchTestLanguage("de");
    render(line(entryWith({ ...OWN_MODEL, instruction: null })));
    expect(visibleText(document.body).trim()).toBe(
      "Nachbearbeitet mit „Grammar + Formal“ auf dem Server trooper-frankfurt · Profil „Arbeit“",
    );
    cleanup();
    render(
      line(
        entryWith({
          ...RECORDED,
          instruction: null,
          server: { name: "trooper-frankfurt", part: "failed", sent: true },
        }),
      ),
    );
    expect(visibleText(document.body).trim()).toBe(
      "Nachbearbeitet mit „Grammar + Formal“ von dem damals eingestellten Anbieter, weil der Server es nicht konnte · Profil „Arbeit“",
    );
    expect(rawTextIn(document.body)).toEqual([]);
  });
});
