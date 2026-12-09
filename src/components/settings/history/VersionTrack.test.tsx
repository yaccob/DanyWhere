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
import { rawTextIn, visibleText } from "@/test/visible";
import { formatDateTime } from "@/utils/dateFormat";
import { timeOfDay } from "./historyDays";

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

// DanyWhere (V1 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md): the versions line is
// always there. An entry with one version names it as one, with how it was
// made, in the words and times of the chips' tooltips; nothing to open.
describe("an entry with one version", () => {
  const AT = Math.floor(new Date(2026, 11, 6, 4, 53).getTime() / 1000);
  const single = (steps: VersionStep[]) =>
    render(
      <VersionTrack
        entry={{ timestamp: AT, versions: [{ text: "Übergib das", steps }] }}
        shown={0}
        matching={[]}
        onShow={() => {}}
        onMove={() => {}}
        onDelete={() => {}}
      />,
    );

  test("says one version and how it was made", () => {
    single([
      step("transcription", { at: AT * 1000, model: "whisper-large-v3-turbo" }),
      step("user", { at: (AT + 35) * 1000 }),
    ]);
    const time = timeOfDay(AT, "en");
    const edited = timeOfDay(AT + 35, "en");
    expect(visibleText().trim()).toBe(
      `1 version: Transcribed with whisper-large-v3-turbo, ${time} · Edited by you, ${edited}`,
    );
    // Nothing to open, show or move.
    expect(document.querySelectorAll("button").length).toBe(0);
    expect(rawTextIn()).toEqual([]);
  });

  // DanyWhere (user, 2026-12-08: "es gibt nichts, woran ich es erkennen
  // könnte"): a transcription made while a DanyWhere server was set says
  // where it was computed, and why on this computer.
  const heard = (server: NonNullable<VersionStep["server"]>) =>
    single([
      step("transcription", {
        at: AT * 1000,
        model: "parakeet-ultra",
        server,
      }),
    ]);

  test("says that the server computed its transcription", () => {
    heard({ name: "trooper-frankfurt", part: "ran", sent: true });
    expect(visibleText().trim()).toBe(
      `1 version: Transcribed with parakeet-ultra on the server trooper-frankfurt, ${timeOfDay(AT, "en")}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("says why this computer computed it although a server was set", () => {
    const time = timeOfDay(AT, "en");
    for (const [part, why] of [
      ["unreachable", "on this computer, because the server didn't answer"],
      ["failed", "on this computer, because the server couldn't do it"],
      [
        "not_offered",
        "on this computer, because the server doesn't offer this model",
      ],
      ["not_asked", "on this computer; the server wasn't asked"],
    ] as const) {
      const { unmount } = heard({ name: "trooper-frankfurt", part });
      expect(visibleText().trim()).toBe(
        `1 version: Transcribed with parakeet-ultra ${why}, ${time}`,
      );
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("a server whose name isn't known is the server", () => {
    heard({ part: "ran", sent: true });
    expect(visibleText().trim()).toBe(
      `1 version: Transcribed with parakeet-ultra on the server, ${timeOfDay(AT, "en")}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    heard({ name: "trooper-frankfurt", part: "unreachable" });
    expect(visibleText().trim()).toBe(
      `1 Fassung: Transkribiert mit parakeet-ultra auf diesem Computer, weil der Server nicht antwortete, ${timeOfDay(AT, "de")}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  // The lines under it start with a 12px icon and 6px of space; this one
  // does too, so their texts align (Dev check, 2026-12-06).
  test("starts with an icon, as the lines under it do", () => {
    single([step("transcription", { at: AT * 1000 })]);
    const line = document.querySelector("p");
    const icons = Array.from(line?.querySelectorAll("svg") ?? []);
    expect(icons.length).toBe(1);
    expect(line?.firstElementChild === icons[0]).toBe(true);
    expect(icons[0].getAttribute("aria-hidden")).toBe("true");
    expect(icons[0].getAttribute("width")).toBe("12");
    expect(icons[0].getAttribute("class") ?? "").toContain("me-1.5");
  });

  test("a step on another day names its date", () => {
    const nextDay = AT + 24 * 3600;
    single([
      step("transcription", { at: AT * 1000 }),
      step("user", { at: nextDay * 1000 }),
    ]);
    expect(visibleText()).toContain(
      `Edited by you, ${formatDateTime(String(nextDay), "en")}`,
    );
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    single([
      step("transcription", { at: AT * 1000, model: "whisper-large-v3-turbo" }),
    ]);
    expect(visibleText().trim()).toBe(
      `1 Fassung: Transkribiert mit whisper-large-v3-turbo, ${timeOfDay(AT, "de")}`,
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere (V5): while a version is edited the track stays, but nothing on
// it can be chosen: showing another version would drop the draft.
describe("a track while a version is edited", () => {
  test("its chips can't be chosen", () => {
    const shown: number[] = [];
    render(
      <VersionTrack
        entry={entry(true)}
        shown={0}
        matching={[]}
        onShow={(index) => shown.push(index)}
        onMove={() => {}}
        onDelete={() => {}}
        disabled
      />,
    );
    const chipButtons = Array.from(
      document.querySelectorAll<HTMLButtonElement>("button[aria-pressed]"),
    );
    expect(chipButtons.length).toBe(2);
    expect(chipButtons.every((chip) => chip.disabled)).toBe(true);
    chipButtons[1].click();
    expect(shown.length).toBe(0);
  });
});

// DanyWhere (Dev check, 2026-12-06): the summary "2 versions" keeps its text
// where the lines under it have theirs: its chevron is 12px wide with 6px
// after it, like their icons.
describe("the summary of several versions", () => {
  test("spaces its chevron like the other lines' icons", () => {
    track(true);
    const summary = Array.from(document.querySelectorAll("button, span")).find(
      (element) => element.textContent === "2 versions",
    );
    expect(summary).toBeTruthy();
    expect((summary as Element).className).toContain("gap-1.5");
    expect((summary as Element).className).not.toContain("gap-1 ");
  });
});

// DanyWhere (user, 2026-12-08, "63: a"): the step of a post-processing says
// what a DanyWhere server had to do with it, in the form a transcription
// says where it was computed: in the chips' tooltips and names, and in the
// line of an entry with one version.
describe("a post-processing a DanyWhere server had to do with", () => {
  type Server = NonNullable<VersionStep["server"]>;
  const AT = Math.floor(new Date(2026, 11, 8, 10, 31).getTime() / 1000);
  const RAN: Server = { name: "trooper-frankfurt", part: "ran", sent: true };

  /** A dictation and its post-processing: by a model of the server's own
   * (no provider), or by `provider`. */
  const polished = (
    server: Server | undefined,
    provider: string | null = null,
    more: Partial<VersionStep> = {},
  ): Pick<HistoryEntry, "versions" | "timestamp"> => ({
    timestamp: AT,
    versions: [
      { text: "raw", steps: [step("transcription", { at: AT * 1000 })] },
      {
        text: "Clean.",
        steps: [
          step("ai", {
            prompt_name: "Grammar",
            provider,
            model: provider === null ? "gemma-4-12b" : "claude-fable-5-2",
            server,
            ...more,
          }),
        ],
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
  const names = () =>
    Array.from(document.querySelectorAll("button[aria-pressed]")).map((chip) =>
      chip.getAttribute("aria-label"),
    );

  test("the chip says that a model of the server's own post-processed", () => {
    trackOf(polished(RAN));
    expect(madeBy()[1]).toBe(
      "Post-processed with “Grammar” on the server trooper-frankfurt",
    );
    expect(names()[1]).toBe(
      "Post-processed with “Grammar” on the server trooper-frankfurt",
    );
    // The transcription's chip stays as it was.
    expect(madeBy()[0]).toBe(
      `Transcribed, ${formatDateTime(String(AT), "en")}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("that the server handed it on to the profile's provider", () => {
    trackOf(polished(RAN, "anthropic"));
    expect(madeBy()[1]).toBe(
      "Post-processed with “Grammar” through the server trooper-frankfurt",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("and why the profile's provider post-processed although the server was to", () => {
    for (const [part, why] of [
      ["unreachable", "because the server didn't answer"],
      ["failed", "because the server couldn't do it"],
      [
        "not_offered",
        "because the server doesn't offer the chosen post-processing",
      ],
    ] as const) {
      const { unmount } = trackOf(
        polished({ name: "trooper-frankfurt", part }, "anthropic"),
      );
      expect(madeBy()[1]).toBe(
        `Post-processed with “Grammar” by the provider set in the profile, ${why}`,
      );
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("after the instruction, before the time", () => {
    trackOf(
      polished(RAN, null, {
        at: (AT + 4) * 1000,
        spoken_instruction: true,
        instruction: "auf Englisch",
      }),
    );
    expect(madeBy()[1]).toBe(
      `Post-processed with “Grammar” + spoken instruction on the server trooper-frankfurt, ${formatDateTime(String(AT + 4), "en")}`,
    );
  });

  test("an entry with one version says it in its line", () => {
    render(
      <VersionTrack
        entry={{
          timestamp: AT,
          versions: [
            {
              text: "Clean.",
              steps: [
                step("transcription", { at: AT * 1000 }),
                step("ai", {
                  at: (AT + 4) * 1000,
                  prompt_name: "Grammar",
                  model: "gemma-4-12b",
                  server: RAN,
                }),
              ],
            },
          ],
        }}
        shown={0}
        matching={[]}
        onShow={() => {}}
        onMove={() => {}}
        onDelete={() => {}}
      />,
    );
    const time = timeOfDay(AT, "en");
    expect(visibleText().trim()).toBe(
      `1 version: Transcribed, ${time} · Post-processed with “Grammar” on the server trooper-frankfurt, ${timeOfDay(AT + 4, "en")}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("a post-processing no server was to run is named as before", () => {
    trackOf(polished(undefined, "anthropic"));
    expect(madeBy()[1]).toBe("Post-processed with “Grammar”");
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    const { unmount } = trackOf(polished(RAN));
    expect(madeBy()[1]).toBe(
      "Nachbearbeitet mit „Grammar“ auf dem Server trooper-frankfurt",
    );
    unmount();
    trackOf(polished({ part: "unreachable" }, "anthropic"));
    expect(madeBy()[1]).toBe(
      "Nachbearbeitet mit „Grammar“ von dem im Profil eingestellten Anbieter, weil der Server nicht antwortete",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
