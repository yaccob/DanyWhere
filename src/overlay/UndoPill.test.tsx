// DanyWhere: the overlay's "Undo" beside what a shortcut or the tray removed
// of the collected pieces (`danywhere_core::context_keys`): it names the
// removal it belongs to, and works once.
import { expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import type { CollectedNotice } from "@/bindings";
import RecordingOverlay from "./RecordingOverlay";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import { settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";

const say = async (notice: CollectedNotice, removal: number | null) => {
  await act(async () => {
    emitEvent("collectedContextNotice", { notice, removal });
    emitEvent("showOverlay", removal === null ? "collected" : "collected_undo");
  });
  await settle();
};
const undo = () =>
  screen.queryByRole<HTMLButtonElement>("button", { name: "Undo" });

test("a removal has an Undo, which brings back that one, once", async () => {
  render(<RecordingOverlay />);
  await settle();
  await say({ kind: "cleared", role: "text", pieces: 3 }, 7);
  expect(visibleText()).toContain("Cleared the text: 3 pieces removed");
  expect(rawTextIn()).toEqual([]);
  await act(async () => undo()!.click());
  await act(async () => undo()!.click());
  expect(callsOf("bringBackFromOverlay")).toEqual([[7]]);
  expect(undo()!.disabled).toBe(true);

  await say({ kind: "brought_back", pieces: 3 }, null);
  expect(visibleText()).toBe("Brought back: 3 pieces");
  expectSame(undo(), null);
});

test("one that couldn't be written can be pressed again", async () => {
  render(<RecordingOverlay />);
  await settle();
  await say({ kind: "removed_all", pieces: 2 }, 8);
  await act(async () => undo()!.click());
  await say({ kind: "not_brought_back" }, 8);
  expect(visibleText()).toContain("Nothing brought back");
  await act(async () => undo()!.click());
  expect(callsOf("bringBackFromOverlay")).toEqual([[8], [8]]);
});

test("one whose time is over says so", async () => {
  render(<RecordingOverlay />);
  await settle();
  await say({ kind: "too_late" }, null);
  expect(visibleText()).toBe("Too late: these pieces are gone");
});
