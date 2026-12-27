// DanyWhere: "Insert" while a recording runs that no key ends with its text
// where it is (`danywhere_core::offered_recording`): the overlay says so under
// the recording's row and offers the button, in both looks, as long as the
// backend offers it.
import { describe, expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import React from "react";
import RecordingOverlay from "./RecordingOverlay";
import type { KeyLockHint } from "@/bindings";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, settle } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { expectSame } from "@/test/same";

const tell = async (emit: () => void) => {
  await act(async () => emit());
  await settle();
};
const show = (state: string) => tell(() => emitEvent("showOverlay", state));
const offer = (turn: number | null) =>
  tell(() => emitEvent("recordingInsertOffered", { turn }));
const lock = (hint: KeyLockHint | null) =>
  tell(() => emitEvent("keyLockHintChanged", { hint }));

const overlay = async (state = "recording") => {
  render(<RecordingOverlay />);
  await settle();
  await show(state);
};
const lines = (): string[] =>
  [...document.querySelectorAll(".slock-line")].map(
    (line) => line.textContent ?? "",
  );
const buttons = (name = "Insert") => screen.queryAllByRole("button", { name });
const SAYS = "No key ends this recording with its text. “Insert” does.";

const LOCK = {
  holder: "Google Chrome",
  remedy: "text_field",
  ends: ["return"],
  holds: [],
  instructions: [],
  others: [],
  end_with: "ctrl+space",
} as const;

describe("Insert while no key ends the recording", () => {
  for (const state of ["recording", "streaming"])
    test(`comes and goes with the offer (${state})`, async () => {
      await overlay(state);
      expect(lines()).toEqual([]);
      expect(buttons()).toHaveLength(0);
      await offer(1);
      expect(lines()).toEqual([SAYS]);
      expect(screen.getByRole("status").textContent).toBe(SAYS);
      expect(buttons()).toHaveLength(1);
      expect(buttons("Cancel")).toHaveLength(1);
      expect(rawTextIn()).toEqual([]);
      await offer(null);
      expect(lines()).toEqual([]);
      expect(buttons()).toHaveLength(0);
    });

  test("an offer told before the recording shows is there with it", async () => {
    render(<RecordingOverlay />);
    await settle();
    await offer(4);
    await show("recording");
    expect(buttons()).toHaveLength(1);
  });

  test("a click names the offer it was made for", async () => {
    await overlay();
    await offer(7);
    await press(buttons()[0]);
    expect(callsOf("insertRecording").at(-1)).toEqual([7]);
    expect(callsOf("endRecordingInsertingOnly")).toHaveLength(0);
  });

  test("nothing of it stays while the text is worked on", async () => {
    await overlay();
    await offer(1);
    await show("transcribing");
    expect(lines()).toEqual([]);
    expect(buttons()).toHaveLength(0);
  });

  test("keys another app holds keep their own words, and one button", async () => {
    await overlay();
    await offer(1);
    await lock({ kind: "ends", ...LOCK } as unknown as KeyLockHint);
    expect(lines()[0]).toContain("Blocked:");
    expect(buttons()).toHaveLength(1);
    // A hint without a button gives way to the one that has it.
    await lock({
      kind: "for_a_moment",
      ...LOCK,
      ends: [],
      holds: ["space"],
    } as unknown as KeyLockHint);
    expect(lines()).toEqual([SAYS]);
    expect(buttons()).toHaveLength(1);
  });

  test("in the person's language, the button's word in the sentence", async () => {
    await switchTestLanguage("de");
    await overlay();
    await offer(1);
    expect(lines()).toEqual([
      "Keine Taste beendet diese Aufnahme mit Text, nur „Einfügen“.",
    ]);
    expectSame(buttons("Einfügen").length, 1);
  });
});
