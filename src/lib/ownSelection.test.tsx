import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import { Glob } from "bun";
import { readFileSync } from "node:fs";
import { callsOf, emitEvent } from "@/test/bindings-mock";
import { answerSelectionAsks, ownSelection } from "./ownSelection";

const field = (id: string) =>
  document.getElementById(id) as HTMLInputElement | HTMLTextAreaElement;

/** Selects `start` to `end` in the field `id`, which gets the focus. */
function select(id: string, start: number, end: number) {
  field(id).focus();
  field(id).setSelectionRange(start, end);
}

/** Selects all of `element`, as a drag over the page does. */
function selectAll(element: HTMLElement) {
  const range = document.createRange();
  range.selectNodeContents(element);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
}

const PAGE = "Ein Satz auf der Seite";
const BUTTON = "Speichern";
const FREE = "Freier Text";

function Fields() {
  return (
    <div>
      <p id="page">{PAGE}</p>
      <input id="text" type="text" defaultValue="Lindenweg 4" />
      <input id="plain" defaultValue="ohne Typ" />
      <input id="search" type="search" defaultValue="Äpfel" />
      <textarea id="area" defaultValue={"Hallo Anna,\ndie Fotos"} />
      <textarea id="read-only" readOnly defaultValue="Aus dem Verlauf" />
      <input id="secret" type="password" defaultValue="sk-made-up" />
      <input id="shown" type="text" data-secret defaultValue="sk-made-up" />
      <div data-secret>
        <textarea id="inside" defaultValue="sk-made-up" />
      </div>
      <input id="check" type="checkbox" />
      <button id="button">{BUTTON}</button>
      <div id="editor" contentEditable suppressContentEditableWarning>
        {FREE}
      </div>
    </div>
  );
}

const selected = (text: string) => ({ kind: "selected" as const, text });

describe("ownSelection", () => {
  test("the selected part of the text field with the focus, whole", () => {
    render(<Fields />);
    select("text", 0, 9);
    expect(ownSelection()).toEqual(selected("Lindenweg"));
    select("plain", 0, 4);
    expect(ownSelection()).toEqual(selected("ohne"));
    select("search", 0, 5);
    expect(ownSelection()).toEqual(selected("Äpfel"));
    select("area", 6, 15);
    expect(ownSelection()).toEqual(selected("Anna,\ndie"));
    select("read-only", 0, 3);
    expect(ownSelection()).toEqual(selected("Aus"));
  });

  test("a field that is edited in place", () => {
    render(<Fields />);
    const editor = document.getElementById("editor")!;
    editor.tabIndex = 0;
    editor.focus();
    selectAll(editor);
    expect(ownSelection()).toEqual(selected(FREE));
  });

  test("a field that is edited in place counts only what is selected in it", () => {
    render(<Fields />);
    const editor = document.getElementById("editor")!;
    editor.tabIndex = 0;
    editor.focus();
    // On the page beside it, and from the page into it.
    selectAll(document.getElementById("page")!);
    expect(ownSelection()).toEqual({ kind: "nothing" });
    const across = document.createRange();
    across.setStart(document.getElementById("page")!, 0);
    across.setEnd(editor, 1);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(across);
    expect(ownSelection()).toEqual({ kind: "nothing" });
  });

  test("nothing selected in the field, also with words selected on the page", () => {
    render(<Fields />);
    selectAll(document.getElementById("page")!);
    select("text", 3, 3);
    expect(ownSelection()).toEqual({ kind: "nothing" });
  });

  test("a field for a key or a password never gives its text, shown or not", () => {
    render(<Fields />);
    for (const id of ["secret", "shown", "inside"]) {
      select(id, 0, 10);
      expect(ownSelection()).toEqual({ kind: "secret" });
    }
    // Nor does it say that nothing is selected.
    select("shown", 2, 2);
    expect(ownSelection()).toEqual({ kind: "secret" });
  });

  test("without a text field in focus nothing on the page counts", () => {
    render(<Fields />);
    selectAll(document.getElementById("page")!);
    expect(ownSelection()).toEqual({ kind: "no_field" });
    for (const id of ["button", "check"]) {
      document.getElementById(id)!.focus();
      expect(ownSelection()).toEqual({ kind: "no_field" });
    }
  });
});

describe("answerSelectionAsks", () => {
  let stop = () => {};
  beforeEach(async () => {
    stop = await answerSelectionAsks();
  });
  afterEach(() => stop());

  test("answers a question to this window once, with its number", async () => {
    render(<Fields />);
    select("text", 0, 9);
    await act(async () =>
      emitEvent("ownSelectionAsked", { asked: 7, window: "main" }),
    );
    expect(callsOf("answerOwnSelection")).toEqual([[7, selected("Lindenweg")]]);
  });

  test("a question to another window is left to that one", async () => {
    render(<Fields />);
    select("text", 0, 9);
    await act(async () =>
      emitEvent("ownSelectionAsked", { asked: 8, window: "settings" }),
    );
    expect(callsOf("answerOwnSelection")).toEqual([]);
  });
});

describe("the app's fields for keys and passwords", () => {
  // A field whose type changes shows its key as text for a while.
  test("each one that can show its text is marked", () => {
    const root = new URL("..", import.meta.url).pathname;
    let found = 0;
    for (const path of new Glob("**/*.tsx").scanSync(root)) {
      if (path.endsWith(".test.tsx")) continue;
      const source = readFileSync(`${root}/${path}`, "utf8");
      for (const match of source.matchAll(/type=\{[^}]*"password"[^}]*\}/g)) {
        found += 1;
        // The element's opening tag around it.
        const from = source.lastIndexOf("<", match.index);
        const before = source.slice(from, match.index);
        expect(`${path}: ${before}`).toContain("data-secret");
      }
    }
    expect(found).toBe(2);
  });
});
