import { describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import { callsOf } from "@/test/bindings-mock";
import { setOsType, type TestOsType } from "@/test/tauri-mock";
import { SETTLE_MS, useOwnSelectionNote } from "./useOwnSelectionNote";

const PARAGRAPH = "Ein Absatz im Fenster";

function Window() {
  useOwnSelectionNote();
  return (
    <div>
      <p id="text">{PARAGRAPH}</p>
      <input id="field" type="text" defaultValue="Feld mit Text" />
      <input id="secret" type="password" defaultValue="hunter2" />
    </div>
  );
}

async function settle() {
  await act(async () => {
    await new Promise((done) => setTimeout(done, SETTLE_MS + 50));
  });
}

function selectParagraph() {
  const node = document.getElementById("text")!.firstChild!;
  const range = document.createRange();
  range.setStart(node, 4);
  range.setEnd(node, 10);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  document.dispatchEvent(new Event("selectionchange"));
}

function selectIn(id: string, start: number, end: number) {
  const field = document.getElementById(id) as HTMLInputElement;
  field.focus();
  field.setSelectionRange(start, end);
  document.dispatchEvent(new Event("selectionchange"));
}

describe("useOwnSelectionNote", () => {
  test("on Linux it tells a selection in the window once it rests", async () => {
    setOsType("linux");
    render(<Window />);
    selectParagraph();
    expect(callsOf("noteOwnSelection")).toEqual([]);
    await settle();
    expect(callsOf("noteOwnSelection")).toEqual([["Absatz"]]);
  });

  test("a text field's selected part is told, a password field's never", async () => {
    setOsType("linux");
    render(<Window />);
    selectIn("field", 0, 4);
    await settle();
    selectIn("secret", 0, 7);
    await settle();
    expect(callsOf("noteOwnSelection")).toEqual([["Feld"]]);
  });

  // The backend forgets the window's word once a read brings another text
  // (`OwnWindowSelection::seen`): the same text selected here again is
  // told again.
  test("the same text selected again after the selection went is told again", async () => {
    setOsType("linux");
    render(<Window />);
    selectParagraph();
    await settle();
    document.getSelection()!.removeAllRanges();
    document.dispatchEvent(new Event("selectionchange"));
    await settle();
    selectParagraph();
    await settle();
    expect(callsOf("noteOwnSelection")).toEqual([["Absatz"], ["Absatz"]]);
  });

  // The backend may have forgotten it since, or another window of DanyWhere's
  // told of its own: a key selected here again must not count as another
  // application's.
  test("the same text selected again without a pause is told again", async () => {
    setOsType("linux");
    render(<Window />);
    selectIn("field", 0, 4);
    await settle();
    selectIn("field", 0, 0);
    selectIn("field", 0, 4);
    await settle();
    expect(callsOf("noteOwnSelection")).toEqual([["Feld"], ["Feld"]]);
  });

  test("an empty selection tells nothing", async () => {
    setOsType("linux");
    render(<Window />);
    document.getSelection()!.removeAllRanges();
    document.dispatchEvent(new Event("selectionchange"));
    await settle();
    expect(callsOf("noteOwnSelection")).toEqual([]);
  });

  for (const os of ["macos", "windows"] as TestOsType[]) {
    test(`on ${os} nothing is told`, async () => {
      setOsType(os);
      render(<Window />);
      selectParagraph();
      await settle();
      expect(callsOf("noteOwnSelection")).toEqual([]);
    });
  }
});
