// DanyWhere: the text selected when a recording starts, in the dictation's
// pill (user, 2026-11-29, sidecar qa/2026-11-29_2235_markierung-als-kontext.md):
// the overlay shows that a selection was taken, with its length, and whether
// it goes along as context, which follows the end shortcut's "Send Context".
import { describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import React from "react";
import RecordingOverlay from "./RecordingOverlay";
import { switchTestLanguage } from "@/test/i18n";
import { settle } from "@/test/render";
import { emitTauriEvent } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";

const send = async (event: string, payload?: unknown) => {
  await act(async () => {
    await emitTauriEvent(event, payload);
  });
  await settle();
};

/** The overlay as a recording starts: whether the dictation sends context,
 * the selection taken (or none), then the pill. */
const recording = async (
  sends: boolean,
  selection: { chars: number; truncated: boolean } | null,
  state = "recording",
) => {
  render(<RecordingOverlay />);
  await settle();
  await send("overlay-dictation-context", sends);
  await send("overlay-dictation-selection", selection);
  await send("show-overlay", state);
};

const mark = () => document.querySelector<HTMLElement>(".ssel");

describe("the selected text in a dictation's pill", () => {
  test("shows its glyph and length while it goes along", async () => {
    await recording(true, { chars: 342, truncated: false });
    const shown = mark();
    expect(shown).not.toBeNull();
    expect(shown!.classList.contains("off")).toBe(false);
    expect(shown!.textContent).toBe("342");
    expect(shown!.getAttribute("aria-label")).toBe(
      "Selected text (342) goes along as context",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("is crossed out while the dictation doesn't send context", async () => {
    await recording(false, { chars: 1234, truncated: false });
    const shown = mark();
    expect(shown).not.toBeNull();
    expect(shown!.classList.contains("off")).toBe(true);
    expect(shown!.textContent).toBe("1.2K");
    expect(shown!.getAttribute("aria-label")).toBe(
      "Selected text (1.2K) doesn't go along",
    );
    // The bubble of earlier dictations shows only while context goes along.
    expect(document.querySelector(".sctx")).toBeNull();
  });

  test("counts a selection cut to the limit as the limit and more", async () => {
    await recording(true, { chars: 25_000, truncated: true });
    expect(mark()!.textContent).toBe("8K+");
  });

  test("shows nothing without a selection", async () => {
    await recording(false, null);
    expect(mark()).toBeNull();
    expect(document.querySelector(".sprofile")).toBeNull();
  });

  test("stays in the working pill", async () => {
    await recording(true, { chars: 342, truncated: false });
    await send("show-overlay", "transcribing");
    expect(mark()).not.toBeNull();
    expect(mark()!.textContent).toBe("342");
  });

  test("goes away with the next recording's empty selection", async () => {
    await recording(true, { chars: 342, truncated: false });
    await send("overlay-dictation-selection", null);
    expect(mark()).toBeNull();
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    await recording(false, { chars: 1234, truncated: false });
    expect(mark()!.textContent).toBe("1234");
    expect(mark()!.getAttribute("aria-label")).toBe(
      "Markierter Text (1234) geht nicht mit",
    );
  });
});
