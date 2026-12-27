// DanyWhere: the field for an instruction of one's own when post-processing
// a version in History (user, 2026-11-29): typed or dictated with its
// microphone button, which starts an ordinary dictation whose text comes
// back into the field (`field_dictation`), then run with the active
// prompts. What stands in it is the page's (`useEntryWorks`), which the
// tests give it here; `HistoryWide.test.tsx` has the page around it.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, render, screen } from "@testing-library/react";
import React, { useRef, useSyncExternalStore } from "react";
import { InstructionField } from "./InstructionField";
import { useEntryWorks } from "./useEntryWorks";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, pressKeys, raisedNotices } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const ENTRY = 8;

const Field: React.FC<{
  onRun: (instruction: string) => void;
  onCancel: () => void;
}> = ({ onRun, onCancel }) => {
  const { works, dictation } = useEntryWorks();
  const boxRef = useRef<HTMLTextAreaElement>(null);
  const { instruction } = useSyncExternalStore(
    (tell) => works.subscribe(ENTRY, tell),
    () => works.of(ENTRY),
  );
  return (
    <InstructionField
      entryId={ENTRY}
      text={instruction}
      onChange={(next) => works.change(ENTRY, { instruction: next })}
      dictation={dictation}
      boxRef={boxRef}
      onRun={onRun}
      onCancel={onCancel}
    />
  );
};

const field = (runs: string[] = [], cancels: number[] = []) =>
  render(
    <Field
      onRun={(instruction) => runs.push(instruction)}
      onCancel={() => cancels.push(1)}
    />,
  );

const box = () =>
  screen.getByRole("textbox", {
    name: "Your instruction for this post-processing",
  }) as HTMLTextAreaElement;
const runButton = () => screen.getByRole("button", { name: "Post-Process" });
const mic = () =>
  screen.getByRole("button", {
    name: /^(Dictate the instruction|Stop dictating)$/u,
  });

const type = (text: string) =>
  act(() => {
    fireEvent.change(box(), { target: { value: text } });
  });

describe("the instruction field", () => {
  test("says what it does and runs only with an instruction", async () => {
    const runs: string[] = [];
    field(runs);
    expect(box().getAttribute("placeholder")).toBe(
      "e.g. Translate it into English",
    );
    expect(visibleText(document.body)).toContain(
      "Runs with the active prompts, like a spoken instruction",
    );
    // The defaults may be in use, and the field doesn't know.
    expect(visibleText(document.body)).not.toMatch(/profile/i);
    expect(runButton().hasAttribute("disabled")).toBe(true);
    await type("  translate it into English ");
    await press(runButton());
    expect(runs).toEqual(["translate it into English"]);
    expect(rawTextIn(document.body)).toEqual([]);
  });

  test("⌘↩ runs it, Escape and Cancel close it", async () => {
    const runs: string[] = [];
    const cancels: number[] = [];
    field(runs, cancels);
    await type("shorter");
    box().focus();
    await act(async () => {
      fireEvent.keyDown(box(), { key: "Enter", metaKey: true });
    });
    expect(runs).toEqual(["shorter"]);
    await press(screen.getByRole("button", { name: "Cancel" }));
    await pressKeys("Escape");
    expect(cancels.length).toBe(2);
  });

  test("the microphone dictates into the field", async () => {
    field();
    await type("make it formal,");
    await press(mic());
    expect(callsOf("dictateIntoField").length).toBe(1);
    expect(mic().getAttribute("aria-pressed")).toBe("true");
    expect(mic().getAttribute("aria-label")).toBe("Stop dictating");
    await press(mic());
    expect(callsOf("stopFieldDictation").length).toBe(1);
    await act(async () => {
      emitEvent("fieldDictation", { text: "and translate it into English" });
    });
    expect(box().value).toBe("make it formal, and translate it into English");
    expect(mic().getAttribute("aria-pressed")).toBe("false");
  });

  test("a dictation that brought nothing leaves the field as it was", async () => {
    field();
    await type("shorter");
    await press(mic());
    await act(async () => {
      emitEvent("fieldDictation", { text: null });
    });
    expect(box().value).toBe("shorter");
    expect(mic().getAttribute("aria-pressed")).toBe("false");
  });

  test("a dictation that can't start says so", async () => {
    mockCommand("dictateIntoField", async () => err("busy"));
    field();
    await press(mic());
    expect(mic().getAttribute("aria-pressed")).toBe("false");
    expect(raisedNotices()).toEqual([
      "The instruction couldn't be dictated. Please try again, or type it.",
    ]);
  });

  test("a field given up while its dictation begins isn't waited for", async () => {
    let begin: (answer: ReturnType<typeof ok<null>>) => void = () => {};
    mockCommand(
      "dictateIntoField",
      () => new Promise((begun) => (begin = begun)),
    );
    const { unmount } = field();
    await press(mic());
    unmount();
    expect(callsOf("releaseFieldDictation").length).toBe(0);
    await act(async () => begin(ok(null)));
    expect(callsOf("releaseFieldDictation").length).toBe(1);
  });

  test("a dictation over before the word that it began leaves it off", async () => {
    let begin: (answer: ReturnType<typeof ok<null>>) => void = () => {};
    mockCommand(
      "dictateIntoField",
      () => new Promise((begun) => (begin = begun)),
    );
    field();
    await press(mic());
    await act(async () => emitEvent("fieldDictation", { text: "shorter" }));
    await act(async () => begin(ok(null)));
    expect(box().value).toBe("shorter");
    expect(mic().getAttribute("aria-pressed")).toBe("false");
    expect(callsOf("releaseFieldDictation").length).toBe(0);
  });

  // A wait no dictation answers would swallow the next dictation into a
  // field that is gone.
  test("leaving the page gives its wait up", async () => {
    const { unmount } = field();
    await press(mic());
    expect(callsOf("releaseFieldDictation").length).toBe(0);
    unmount();
    expect(callsOf("releaseFieldDictation").length).toBe(1);
  });

  test("speaks the user's language", async () => {
    await switchTestLanguage("de");
    field();
    expect(visibleText(document.body)).toContain("Nachbearbeiten");
    expect(rawTextIn(document.body)).toEqual([]);
  });
});
