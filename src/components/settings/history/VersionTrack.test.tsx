// DanyWhere: a version's chip names in its tooltip how the version was
// made; a post-processing with the instruction spoken for the dictation
// says so (sidecar qa/2026-11-26_1720_nachbearbeitung-gesprochene-anweisung.md,
// F6).
import { describe, expect, test } from "bun:test";
import { render } from "@testing-library/react";
import React from "react";
import type { HistoryEntry, VersionAuthor, VersionStep } from "@/bindings";
import { VersionTrack } from "./VersionTrack";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";

const step = (
  by: VersionAuthor,
  extra: Partial<VersionStep> = {},
): VersionStep => ({ by, at: null, prompt_name: null, model: null, ...extra });

/** A dictation and its post-processing, with or without the instruction. */
const entry = (
  spokenInstruction: boolean,
): Pick<HistoryEntry, "versions" | "timestamp"> => ({
  timestamp: 1764180000,
  versions: [
    { text: "dzien dobry", steps: [step("transcription")] },
    {
      text: "Dzień dobry.",
      steps: [
        step("ai", {
          prompt_name: "Dictation (DE/EN)",
          spoken_instruction: spokenInstruction,
        }),
      ],
    },
  ],
});

/** The track, open (the version below the top is shown). */
const track = (spokenInstruction: boolean) =>
  render(
    <VersionTrack
      entry={entry(spokenInstruction)}
      shown={0}
      matching={[]}
      onShow={() => {}}
      onMove={() => {}}
      onDelete={() => {}}
    />,
  );

/** The first line of each chip's tooltip: how its version was made. */
const madeBy = (): string[] =>
  Array.from(document.querySelectorAll("button[aria-pressed]")).map(
    (chip) => (chip.getAttribute("title") ?? "").split("\n")[0],
  );

describe("a version's chip", () => {
  test("names a post-processing with the spoken instruction", () => {
    track(true);
    expect(madeBy()[1]).toBe(
      "Post-processed with “Dictation (DE/EN)” + spoken instruction",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("names one without it as before", () => {
    track(false);
    expect(madeBy()[1]).toBe("Post-processed with “Dictation (DE/EN)”");
  });

  // DanyWhere: the text selected when the dictation started (user,
  // 2026-11-29), as context or as the text an instruction alone reworked.
  const trackWithSelection = (selection: "context" | "rework") => {
    const made = entry(true);
    made.versions[1].steps[0].selection = selection;
    render(
      <VersionTrack
        entry={made}
        shown={0}
        matching={[]}
        onShow={() => {}}
        onMove={() => {}}
        onDelete={() => {}}
      />,
    );
  };

  test("names a post-processing with the selected text as context", () => {
    trackWithSelection("context");
    expect(madeBy()[1]).toBe(
      "Post-processed with “Dictation (DE/EN)” + spoken instruction + selected text",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("names one that reworked the selected text", () => {
    trackWithSelection("rework");
    expect(madeBy()[1]).toBe(
      "Post-processed with “Dictation (DE/EN)” + spoken instruction, selected text reworked",
    );
  });

  // DanyWhere (user, 2026-11-29): a speech bubble marks a version made
  // with an instruction, spoken or typed, and its tooltip shows the text.
  const withInstruction = (
    extra: Partial<VersionStep>,
  ): Pick<HistoryEntry, "versions" | "timestamp"> => ({
    timestamp: 1764180000,
    versions: [
      { text: "raw", steps: [step("transcription")] },
      {
        text: "Clean.",
        steps: [step("ai", { prompt_name: "Grammar", ...extra })],
      },
    ],
  });
  const trackOf = (value: Pick<HistoryEntry, "versions" | "timestamp">) =>
    render(
      <VersionTrack
        entry={value}
        shown={0}
        matching={[]}
        onShow={() => {}}
        onMove={() => {}}
        onDelete={() => {}}
      />,
    );
  const chips = () =>
    Array.from(document.querySelectorAll("button[aria-pressed]"));
  const bubbles = () =>
    chips().map(
      (chip) => chip.querySelector("svg[class*='message-square']") !== null,
    );

  test("marks a version made with a typed instruction and shows it", () => {
    trackOf(withInstruction({ instruction: "translate it into English" }));
    expect(madeBy()[1]).toBe(
      "Post-processed with “Grammar” + your instruction",
    );
    expect(chips()[1]?.getAttribute("title")).toContain(
      "Instruction: “translate it into English”",
    );
    expect(bubbles()).toEqual([false, true]);
    expect(rawTextIn()).toEqual([]);
  });

  test("marks one made with the spoken instruction and shows it", () => {
    trackOf(
      withInstruction({
        spoken_instruction: true,
        instruction: "auf Polnisch",
      }),
    );
    expect(chips()[1]?.getAttribute("title")).toContain(
      "Instruction: “auf Polnisch”",
    );
    expect(bubbles()).toEqual([false, true]);
  });

  test("no bubble without an instruction", () => {
    trackOf(withInstruction({}));
    expect(bubbles()).toEqual([false, false]);
    expect(chips()[1]?.getAttribute("title")).not.toContain("Instruction:");
  });

  test("says it in German without raw keys", async () => {
    await switchTestLanguage("de");
    track(true);
    expect(madeBy()[1]).toBe(
      "Nachbearbeitet mit „Dictation (DE/EN)“ + gesprochene Anweisung",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// A chip of ✨ and ✎ shows only icons; its tooltip alone names it for the
// mouse, a screen reader needs a name of its own.
describe("a chip that shows only icons", () => {
  const names = () =>
    Array.from(document.querySelectorAll("button[aria-pressed]")).map((chip) =>
      chip.getAttribute("aria-label"),
    );

  test("is named by how its version was made", () => {
    track(true);
    // The transcription's chip shows its word, which names it.
    expect(names()).toEqual([
      null,
      "Post-processed with “Dictation (DE/EN)” + spoken instruction",
    ]);
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    track(true);
    expect(names()[1]).toBe(
      "Nachbearbeitet mit „Dictation (DE/EN)“ + gesprochene Anweisung",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
