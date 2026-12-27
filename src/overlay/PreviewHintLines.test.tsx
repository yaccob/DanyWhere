// DanyWhere: a recording that shows no words only because the preview's model
// isn't downloaded says so under its row (user, 2026-12-27, question 678), and
// takes nothing away from what else the overlay shows.
import { describe, expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import React from "react";
import RecordingOverlay from "./RecordingOverlay";
import type { KeyLockHint, Notice, PreviewHint } from "@/bindings";
import { emitEvent } from "@/test/bindings-mock";
import { settle } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { expectSame } from "@/test/same";

const MISSING: PreviewHint = { model: "Nemotron Streaming 3.5" };
const LINES = [
  "No live preview: Nemotron Streaming 3.5 isn\u2019t downloaded.",
  "Download: Advanced \u203a Output \u203a Live Preview with Any Speech Model",
];
const KEYS: KeyLockHint = {
  kind: "ends",
  holder: "Google Chrome",
  remedy: "text_field",
  ends: ["return"],
  holds: [],
  instructions: [],
  others: [],
  end_with: "ctrl+space",
};

const send = async (tell: () => void) => {
  await act(async () => tell());
  await settle();
};
const show = (state: string) => send(() => emitEvent("showOverlay", state));
const hint = (next: PreviewHint | null) =>
  send(() => emitEvent("previewHintChanged", { hint: next }));
const keys = (next: KeyLockHint | null) =>
  send(() => emitEvent("keyLockHintChanged", { hint: next }));
const words = (committed: string, tentative: string) =>
  send(() =>
    emitEvent("streamTextEvent", {
      committed,
      tentative,
      confirms_while_recording: true,
    }),
  );

/** As the app tells it: the hint first, then the recording. */
const recording = async (state = "recording") => {
  render(<RecordingOverlay />);
  await settle();
  await hint(MISSING);
  await show(state);
};
const lines = (): string[] =>
  [...document.querySelectorAll(".slock-line")].map(
    (line) => line.textContent ?? "",
  );
const cloud = () => screen.queryByRole("img", { name: /server/i });
const buttons = () =>
  screen
    .queryAllByRole("button")
    .map((button) => button.getAttribute("aria-label") ?? button.textContent);

const WARNING: Notice = {
  code: "ServerNeededForDictation",
  level: "warning",
  source: "dictation",
  detail: null,
  cause: "person",
};
/** The bars' heights, and the words of the notice in the pill's place. */
const bars = (): string[] =>
  [...document.querySelectorAll<HTMLElement>(".swave i")].map(
    (bar) => bar.style.height,
  );
const warning = (): string | null =>
  document.querySelector(".snotice .nlabel")?.textContent ?? null;

describe("the overlay of a recording whose preview's model is missing", () => {
  test("says so and where to download it, with the pill's row above", async () => {
    render(<RecordingOverlay />);
    await settle();
    await show("recording");
    const row = buttons();
    expect(lines()).toEqual([]);

    await hint(MISSING);
    expect(lines()).toEqual(LINES);
    expect(buttons()).toEqual(row);
    expect(rawTextIn()).toEqual([]);

    await hint(null);
    expect(lines()).toEqual([]);
    expect(buttons()).toEqual(row);
  });

  test("has nothing to press and takes no focus", async () => {
    const before = document.activeElement;
    await recording();
    const said = document.querySelector(".spreview")!;
    expect(said.getAttribute("role")).toBe("status");
    expect(
      said.querySelectorAll("a, button, input, [tabindex], [onclick]").length,
    ).toBe(0);
    expect(said.hasAttribute("tabindex")).toBe(false);
    expectSame(document.activeElement, before);
  });

  test("leaves its place to the hint about held keys", async () => {
    await recording();
    await keys(KEYS);
    expect(lines()).toHaveLength(2);
    expect(lines()[0]).toStartWith("Blocked: ");
    await keys(null);
    expect(lines()).toEqual(LINES);
  });

  test("stands beside the cloud, which stays", async () => {
    await recording();
    expectSame(cloud(), null);
    await send(() =>
      emitEvent("serverSignChanged", {
        sign: { kind: "server", name: "Mac mini" },
        text: { sent: null, with_audio: null, along: null },
      }),
    );
    expect(cloud()).not.toBeNull();
    expect(lines()).toEqual(LINES);
  });

  test("goes with the first word and stays away while words show", async () => {
    await recording("streaming");
    expect(lines()).toEqual(LINES);
    await words("", "Hello");
    expect(lines()).toEqual([]);
    await words("Hello", "");
    expect(lines()).toEqual([]);
  });

  test("goes with the recording's end, and comes with the next one", async () => {
    await recording();
    for (const state of ["transcribing", "processing"]) {
      await show(state);
      expect(lines()).toEqual([]);
    }
    await hint(null);
    await show("recording");
    expect(lines()).toEqual([]);
    await hint(MISSING);
    expect(lines()).toEqual(LINES);
  });

  test("the levels move above it, as they do without it", async () => {
    await recording();
    await send(() => emitEvent("recordingReady", null));
    const quiet = bars();
    expect(quiet.length).toBeGreaterThan(0);
    await send(() => emitEvent("micLevel", Array(16).fill(0.8)));
    const loud = bars();
    expect(loud).not.toEqual(quiet);
    expect(lines()).toEqual(LINES);
    await hint(null);
    expect(bars()).toEqual(loud);
  });

  test("a warning shows whole in the pill's place and gives levels and hint back", async () => {
    await recording();
    const row = buttons();
    await send(() => emitEvent("overlayNotice", WARNING));
    await show("notice");
    expect(warning()).toBe("Server Needed for Dictation");
    expect(lines()).toEqual([]);
    // A hint that comes or goes under it takes nothing from it.
    await hint(null);
    await hint(MISSING);
    expect(warning()).toBe("Server Needed for Dictation");
    await send(() => emitEvent("overlayGivenBack", { live: false }));
    expect(warning()).toBeNull();
    expect(bars().length).toBeGreaterThan(0);
    expect(buttons()).toEqual(row);
    expect(lines()).toEqual(LINES);
  });
});
