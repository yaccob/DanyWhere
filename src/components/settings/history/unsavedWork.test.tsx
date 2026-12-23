// DanyWhere: what is being typed into an entry of History waits in the page
// while another entry shows (`entryWork.ts`), in no field. A restart into a
// package Homebrew, apt or dnf replaced would lose it all the same, so the
// backend hears of it as of any text typed and not saved
// (`useUnsavedInputNote`).
import { describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import React from "react";
import { useUnsavedInputNote } from "@/hooks/useUnsavedInputNote";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import type { EntryWorks } from "./entryWork";
import { useEntryWorks } from "./useEntryWorks";

let works: EntryWorks;

const Page: React.FC = () => {
  works = useEntryWorks().works;
  return null;
};

const Window: React.FC<{ history: boolean }> = ({ history }) => {
  useUnsavedInputNote();
  return history ? <Page /> : null;
};

/** What the backend heard last. */
const told = () => callsOf("noteUnsavedInput").slice(-1)[0]?.[0];

const change = (id: number, work: Parameters<EntryWorks["change"]>[1]) =>
  act(async () => works.change(id, work));

describe("text typed into an entry that doesn't show", () => {
  test("a correction counts as unsaved until it is saved or given up", async () => {
    render(<Window history />);
    expect(told()).toBe(false);
    await change(7, { editing: 0, draft: "nine", stored: "nine" });
    expect(told()).toBe(false);
    await change(7, { draft: "nine o'clock" });
    expect(told()).toBe(true);
    // Chosen another entry: nothing of the page's fields holds it.
    await act(async () =>
      emitEvent("unsavedInputAsked", { asked: 3, leave_field: false }),
    );
    expect(callsOf("answerUnsavedInput")).toEqual([[3, true]]);
    await change(7, { editing: null });
    expect(told()).toBe(false);
  });

  test("typed back to what is stored, it is no draft", async () => {
    render(<Window history />);
    await change(7, { editing: 0, draft: "nine!", stored: "nine" });
    expect(told()).toBe(true);
    await change(7, { draft: " nine " });
    expect(told()).toBe(false);
  });

  test("an instruction counts until it is empty or its field is closed", async () => {
    render(<Window history />);
    await change(8, { instructing: true });
    expect(told()).toBe(false);
    await change(8, { instruction: "  " });
    expect(told()).toBe(false);
    await change(8, { instruction: "shorter" });
    expect(told()).toBe(true);
    // Another entry's work beside it: both have to be over.
    await change(7, { editing: 0, draft: "b", stored: "a" });
    await change(8, { instructing: false, instruction: "" });
    expect(told()).toBe(true);
    await act(async () => works.forget(7));
    expect(told()).toBe(false);
  });

  test("the page left, it is gone and holds nothing up", async () => {
    const shown = render(<Window history />);
    await change(8, { instructing: true, instruction: "shorter" });
    expect(told()).toBe(true);
    await act(async () => shown.rerender(<Window history={false} />));
    expect(told()).toBe(false);
  });
});
