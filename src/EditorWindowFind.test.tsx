// DanyWhere: ⌘F (Ctrl+F) in the editor window finds words in its sheet, with
// a small bar above the text: how many places there are, on to the next and
// back, and Escape, which leaves the place marked in the text. A dictation
// meanwhile goes where the cursor is, and undo and redo stay the sheet's.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type { Sheet } from "@/bindings";
import EditorWindow from "./EditorWindow";
import { drawnMarks } from "@/components/editor/FoundMarks";
import type { OSType } from "@/lib/utils/keyboard";
import { findStepOf, writesText } from "@/lib/windowKeys";
import { settingsWith } from "@/test/fixtures";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { notify, useNoticeStore } from "@/stores/noticeStore";
import { rawTextIn } from "@/test/visible";
import { asWindow, playBackend, type Backend } from "@/test/windows";

type Field = HTMLInputElement | HTMLTextAreaElement;
type System = "macos" | "windows" | "linux";

const SHEET = {
  title: "Mail to Anna",
  text: "Hello Anna,\nthe fence and the gate.\nBye, ANNA",
};

let stop = () => {};
let ask: Backend["ask"] = () => {};
let os: System = "macos";
afterEach(() => {
  stop();
  document.querySelector("#a-dialog")?.remove();
});

const open = async (sheet: Sheet = SHEET, system: System = "macos") => {
  os = system;
  setOsType(os);
  asWindow("editor");
  mockCommand("getEditorSheet", async () =>
    ok({ sheet, cleared: null, set_aside: null }),
  );
  ({ stop, ask } = await playBackend());
  await renderPage(<EditorWindow />, { settings: settingsWith() });
  await settle();
};

const text = () =>
  screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Text" });
const title = () =>
  screen.getByRole<HTMLInputElement>("textbox", { name: "Title" });
const bar = () => screen.queryByRole("search");
const sought = () =>
  screen.getByRole<HTMLInputElement>("textbox", { name: "Search the text" });
const count = () =>
  within(screen.getByRole("search")).getByRole("status").textContent;
const button = (name: string) => screen.getByRole("button", { name });
const holds = () => ({ title: title().value, text: text().value });
const selected = (field: Field) =>
  field.value.slice(field.selectionStart ?? 0, field.selectionEnd ?? 0);
/** What is framed as the place the search is at, and where it stands. */
const framed = () => {
  const marks = Array.from(document.querySelectorAll("mark[data-current]"));
  return marks.map((mark) => [
    mark.closest("label") ? "title" : "text",
    mark.textContent,
    (mark.previousSibling?.textContent ?? "").slice(-6),
  ]);
};

/** A key where the cursor is; whether the page kept it to itself. */
const key = async (
  init: Parameters<typeof fireEvent.keyDown>[1],
): Promise<boolean> => {
  let kept = false;
  await act(async () => {
    kept = !fireEvent.keyDown(document.activeElement ?? document.body, init);
  });
  await settle();
  return kept;
};
const main = () => ({ [os === "macos" ? "metaKey" : "ctrlKey"]: true });
const find = () => key({ key: "f", code: "KeyF", ...main() });
const again = (shiftKey = false) =>
  key(
    os === "macos"
      ? { key: "g", code: "KeyG", metaKey: true, shiftKey }
      : { key: "F3", code: "F3", shiftKey },
  );
const enter = (shiftKey = false) =>
  key({ key: "Enter", code: "Enter", shiftKey });
const escape = () => key({ key: "Escape", code: "Escape" });
const seek = async (value: string, inputType = "insertText") => {
  fireEvent.input(sought(), { target: { value }, inputType });
  await settle();
};
const putCursor = async (field: Field, from: number, to = from) => {
  await act(async () => field.focus());
  // The text puts its cursor back where it was first, right after the focus.
  await act(async () => new Promise<void>((done) => setTimeout(done, 1)));
  await act(async () => {
    field.setSelectionRange(from, to);
    fireEvent(document, new Event("selectionchange"));
  });
  await settle();
};

/** What a dictation pastes goes to where the cursor is once its key came. */
const dictate = async (said: string) => {
  await key({ key: "v", code: "KeyV", ...main() });
  const field = document.activeElement as Field;
  const from = field.selectionStart ?? 0;
  const value =
    field.value.slice(0, from) +
    said +
    field.value.slice(field.selectionEnd ?? from);
  await act(async () => {
    if (bar()?.contains(field)) {
      fireEvent.input(field, {
        target: { value },
        inputType: "insertFromPaste",
      });
      return;
    }
    fireEvent(
      field,
      new InputEvent("beforeinput", {
        inputType: "insertFromPaste",
        bubbles: true,
        cancelable: true,
      }),
    );
    field.value = value;
    field.setSelectionRange(from + said.length, from + said.length);
    fireEvent(
      field,
      new InputEvent("input", { inputType: "insertFromPaste", bubbles: true }),
    );
  });
  await settle();
};

for (const system of ["macos", "windows", "linux"] as const)
  describe(`the search in the text on ${system}`, () => {
    test("its key opens it here and never goes to History", async () => {
      await open(SHEET, system);
      expectSame(bar(), null);
      expect(await find()).toBe(true);
      expectSame(document.activeElement, sought());
      expect(callsOf("openPage")).toEqual([]);
      expect(count()).toBe("");
      expect(rawTextIn()).toEqual([]);
    });

    test("Enter and its own key go on, Shift goes back, both go round", async () => {
      await open(SHEET, system);
      await putCursor(text(), 0);
      await find();
      await seek("anna");
      // From the cursor on, not from the top.
      expect([count(), framed()]).toEqual([
        "2 of 3",
        [["text", "Anna", "Hello "]],
      ]);
      const seen: unknown[] = [];
      for (const go of [enter, again]) {
        for (const shift of [false, false, false, true, true, true]) {
          expect(await go(shift)).toBe(true);
          seen.push(count());
        }
      }
      const round = ["3 of 3", "1 of 3", "2 of 3", "1 of 3", "3 of 3"];
      expect(seen).toEqual([...round, "2 of 3", ...round, "2 of 3"]);
      expectSame(document.activeElement, sought());
      expect(holds()).toEqual(SHEET);
    });

    test("its key goes on in the text, with the bar closed too", async () => {
      await open(SHEET, system);
      await find();
      await seek("the");
      await escape();
      await putCursor(text(), 0);
      expectSame(bar(), null);
      await again();
      expectSame(document.activeElement, text());
      expect([selected(text()), text().selectionStart]).toEqual(["the", 12]);
      expect(count()).toBe("1 of 2");
      await again();
      expect([selected(text()), text().selectionStart]).toEqual(["the", 26]);
      await again(true);
      expect(text().selectionStart).toBe(12);
    });

    test("with nothing sought yet, its key opens the search", async () => {
      await open(SHEET, system);
      await again();
      expectSame(document.activeElement, sought());
    });
  });

describe("the search in the text", () => {
  test("macOS's menu bar opens it, and again marks what is looked for", async () => {
    await open();
    const clicked = () =>
      act(async () => {
        ask({ kind: "page", value: "editor_search" });
        await Promise.resolve();
      });
    await clicked();
    await settle();
    expectSame(document.activeElement, sought());
    await seek("Anna");
    await putCursor(text(), 0);
    await clicked();
    await settle();
    expectSame(document.activeElement, sought());
    expect(selected(sought())).toBe("Anna");
  });

  test("Escape closes it and leaves the place marked", async () => {
    await open();
    await putCursor(text(), 0);
    await find();
    await seek("ANNA");
    await enter();
    await escape();
    expectSame(bar(), null);
    expectSame(document.activeElement, text());
    expect([selected(text()), text().selectionStart]).toEqual(["ANNA", 41]);
    // One in the title too.
    await find();
    await enter();
    expect(count()).toBe("1 of 3");
    await escape();
    expectSame(document.activeElement, title());
    expect(selected(title())).toBe("Anna");
  });

  test("Escape with the cursor in the text closes it and moves nothing", async () => {
    await open();
    await find();
    await seek("fence");
    await putCursor(text(), 3);
    await escape();
    expectSame(bar(), null);
    expect([text().selectionStart, text().selectionEnd]).toEqual([3, 3]);
  });

  test("what isn't there leaves the cursor where it was", async () => {
    await open();
    await putCursor(text(), 5);
    await find();
    await seek("fence");
    await seek("fences");
    expect([count(), framed()]).toEqual(["No matches", []]);
    expect((button("Next match") as HTMLButtonElement).disabled).toBe(true);
    await enter();
    await escape();
    expect([text().selectionStart, text().selectionEnd]).toEqual([5, 5]);
  });

  test("what is selected is sought", async () => {
    await open();
    await putCursor(text(), 6, 10);
    await find();
    expect([sought().value, count()]).toEqual(["Anna", "2 of 3"]);
    expect(selected(sought())).toBe("Anna");
    // Another part, with the bar open.
    await putCursor(text(), 16, 21);
    await find();
    expect([sought().value, count()]).toEqual(["fence", "1 of 1"]);
    // Over two lines, which the field can't hold.
    await putCursor(text(), 6, 15);
    await find();
    expect([sought().value, count()]).toEqual(["Anna, the", "1 of 1"]);
    // In the title.
    await putCursor(title(), 0, 4);
    await find();
    expect([sought().value, count()]).toEqual(["Mail", "1 of 1"]);
  });

  test("with nothing selected it has what was sought last, marked", async () => {
    await open();
    await find();
    await seek("gate");
    await escape();
    await putCursor(text(), 0);
    await find();
    expect([sought().value, selected(sought()), count()]).toEqual([
      "gate",
      "gate",
      "Matches: 1",
    ]);
    // The cursor stays until one goes on.
    await escape();
    expect([text().selectionStart, text().selectionEnd]).toEqual([0, 0]);
  });

  test("a click on its buttons leaves the cursor where it is", async () => {
    await open();
    await putCursor(text(), 0);
    await find();
    await seek("anna");
    for (const [name, due] of [
      ["Next match", "3 of 3"],
      ["Previous match", "2 of 3"],
    ]) {
      expect(fireEvent.mouseDown(button(name))).toBe(false);
      await press(button(name));
      expect(count()).toBe(due);
      expectSame(document.activeElement, sought());
    }
    await press(button("Close"));
    expectSame(bar(), null);
    expect(selected(text())).toBe("Anna");
  });

  test("Escape closes the open list of notices first, then the search", async () => {
    await open();
    await find();
    await act(async () => {
      notify({ level: "error", title: "It failed", cause: "person" });
      useNoticeStore.getState().openPanel();
    });
    expect(useNoticeStore.getState().panelOpen).toBe(true);
    await escape();
    expect([useNoticeStore.getState().panelOpen, bar() !== null]).toEqual([
      false,
      true,
    ]);
    await escape();
    expectSame(bar(), null);
  });

  test("a key of an input method neither goes on nor closes it", async () => {
    await open();
    await find();
    await seek("anna");
    const before = count();
    for (const name of ["Enter", "Escape"])
      await key({ key: name, keyCode: 229 });
    expect(count()).toBe(before);
  });

  test("behind a dialog nothing of it happens", async () => {
    await open();
    await find();
    await seek("anna");
    const dialog = document.createElement("div");
    dialog.id = "a-dialog";
    dialog.setAttribute("role", "dialog");
    dialog.setAttribute("aria-modal", "true");
    document.body.append(dialog);
    const before = count();
    expect(await find()).toBe(true);
    await again();
    expect(await escape()).toBe(false);
    expect(bar() !== null).toBe(true);
    expect(count()).toBe(before);
    expect(callsOf("openPage")).toEqual([]);
  });

  test("the words are there in another language", async () => {
    await switchTestLanguage("de");
    await open();
    await putCursor(text(), 6, 10);
    await find();
    expect(count()).toBe("2 von 3");
    for (const name of ["Nächster Treffer", "Voriger Treffer", "Schließen"])
      button(name);
    expect(rawTextIn()).toEqual([]);
  });
});

describe("a dictation while the search is open", () => {
  test("goes into the text at its cursor, and the places are counted anew", async () => {
    await open();
    await find();
    await seek("anna");
    await putCursor(text(), 5);
    await dictate(" dear Anna and");
    expect(text().value.startsWith("Hello dear Anna and Anna,")).toBe(true);
    expect(sought().value).toBe("anna");
    expect(count()).toBe("Matches: 4");
    expect(text().selectionStart).toBe(19);
  });

  test("goes into the search's field with the cursor there", async () => {
    await open();
    await find();
    await dictate("gate");
    expect([sought().value, count()]).toEqual(["gate", "1 of 1"]);
    expect(holds()).toEqual(SHEET);
    expect(callsOf("keepEditorSheet")).toEqual([]);
  });

  // The text shows no cursor then: nobody marked the place to be written over.
  for (const [how, init] of [
    ["by the paste keys", { key: "v", code: "KeyV", metaKey: true }],
    ["typed, on macOS several letters at once", { key: "do", code: "KeyA" }],
    ["typed, on Windows by a key without a name", { key: "Unidentified" }],
    ["typed, a character of two units", { key: "😀" }],
  ] as const)
    test(`goes behind the place with a button of the bar in focus, ${how}`, async () => {
      await open();
      await find();
      await seek("gate");
      await act(async () => button("Next match").focus());
      await act(async () => void fireEvent.keyDown(button("Next match"), init));
      expectSame(document.activeElement, text());
      await dictate("door");
      expect(text().value).toBe(SHEET.text.replace("gate", "gatedoor"));
      expect(sought().value).toBe("gate");
    });

  test("takes no place away where nothing has the focus any more", async () => {
    await open();
    await putCursor(text(), 6, 10);
    await find();
    await seek("gate");
    await act(async () => sought().blur());
    // The text comes with the key, before the page does anything else.
    await act(async () => {
      fireEvent.keyDown(document.body, {
        key: "v",
        code: "KeyV",
        metaKey: true,
      });
      expect([text().selectionStart, text().selectionEnd]).toEqual([34, 34]);
    });
    expectSame(document.activeElement, text());
    await dictate("door");
    expect(text().value).toBe(SHEET.text.replace("gate", "gatedoor"));
  });

  test("takes no place away after the window was closed over the search", async () => {
    await open();
    await find();
    await seek("gate");
    mockIpc("plugin:window|is_visible", () => false);
    await act(async () => void fireEvent.blur(window));
    await settle();
    expectSame(document.activeElement, text());
    await dictate("door");
    expect(text().value).toBe(SHEET.text.replace("gate", "gatedoor"));
  });
});

describe("undo and redo with the search open", () => {
  const undo = (shiftKey = false) =>
    key({ key: shiftKey ? "Z" : "z", code: "KeyZ", shiftKey, ...main() });

  test("in the text they are the sheet's, and what was found is counted anew", async () => {
    await open();
    await find();
    await seek("anna");
    await putCursor(text(), 0);
    await dictate("Anna! ");
    expect(count()).toBe("Matches: 4");
    await undo();
    expect([holds(), count()]).toEqual([SHEET, "Matches: 3"]);
    await undo(true);
    expect(text().value.startsWith("Anna! ")).toBe(true);
    expect(count()).toBe("Matches: 4");
  });

  test("in the search's field they never touch the sheet", async () => {
    await open();
    await putCursor(text(), 0);
    await dictate("Anna! ");
    const sheet = holds();
    await find();
    await seek("gate");
    await seek("fence", "insertFromPaste");
    expect(await undo()).toBe(true);
    expect(sought().value).toBe("gate");
    for (const _ of [1, 2, 3]) expect(await undo()).toBe(true);
    expect([sought().value, holds()]).toEqual(["", sheet]);
    await undo(true);
    expect([sought().value, holds()]).toEqual(["gate", sheet]);
    expectSame(document.activeElement, sought());
  });

  /** The system's list has the text's changes only, so its "Undo" comes for
   * the text, wherever the cursor is. */
  for (const cancelable of [true, false])
    test(`the menu bar's Undo there leaves the sheet, stopped or not (${cancelable})`, async () => {
      await open();
      await putCursor(text(), 0);
      await dictate("Anna! ");
      const sheet = holds();
      await find();
      await seek("gate");
      await act(async () => {
        const init = { inputType: "historyUndo", bubbles: true };
        if (
          fireEvent(
            text(),
            new InputEvent("beforeinput", { ...init, cancelable }),
          )
        ) {
          text().value = SHEET.text;
          fireEvent(text(), new InputEvent("input", init));
        }
      });
      await settle();
      expect(holds()).toEqual(sheet);
      expectSame(document.activeElement, sought());
    });
});

test("the menu bar's Undo of what was sought is one step, stopped or not", async () => {
  for (const cancelable of [true, false]) {
    await open();
    await find();
    for (const value of ["gate", "fence", "Anna"])
      await seek(value, "insertFromPaste");
    await act(async () => {
      const init = { inputType: "historyUndo", bubbles: true, cancelable };
      if (!fireEvent(sought(), new InputEvent("beforeinput", init))) return;
      // What the system's own list has there may be anything.
      fireEvent.input(sought(), {
        target: { value: "fen" },
        inputType: "historyUndo",
      });
    });
    await settle();
    expect([cancelable, sought().value]).toEqual([cancelable, "fence"]);
    await key({ key: "z", code: "KeyZ", ...main() });
    expect([cancelable, sought().value]).toEqual([cancelable, "gate"]);
    stop();
    document.body.replaceChildren();
  }
});

test("which keys go on, on each system", () => {
  const step = (system: OSType, init: KeyboardEventInit) =>
    findStepOf(new KeyboardEvent("keydown", init), system);
  const G = { key: "g", code: "KeyG" };
  const F3 = { key: "F3", code: "F3" };
  expect(step("macos", { ...G, metaKey: true })).toBe("next");
  expect(step("macos", { key: "G", metaKey: true, shiftKey: true })).toBe(
    "previous",
  );
  // ⌘ with a Russian keyboard.
  expect(step("macos", { key: "п", code: "KeyG", metaKey: true })).toBe("next");
  for (const system of ["windows", "linux"] as const) {
    expect(step(system, F3)).toBe("next");
    expect(step(system, { ...F3, shiftKey: true })).toBe("previous");
    expect(step(system, { ...G, ctrlKey: true })).toBe("next");
    for (const init of [
      G,
      { ...G, metaKey: true },
      { ...G, ctrlKey: true, altKey: true },
      { ...F3, altKey: true },
      { ...F3, ctrlKey: true },
    ])
      expect(step(system, init)).toBeNull();
  }
  for (const init of [
    G,
    { ...G, ctrlKey: true },
    { ...G, metaKey: true, ctrlKey: true },
  ])
    expect(step("macos", init)).toBeNull();
});

test("which keys write something", () => {
  const writes = (init: KeyboardEventInit) =>
    writesText(new KeyboardEvent("keydown", init));
  for (const init of [
    { key: "a" },
    { key: "@", ctrlKey: true, altKey: true },
    { key: "€", altKey: true },
    { key: "v", metaKey: true },
    { key: "v", ctrlKey: true },
    { key: "V", ctrlKey: true, shiftKey: true },
    { key: "Insert", shiftKey: true },
    // What is typed for the person: one key for several letters, or no name.
    { key: "Hello Anna", code: "KeyA" },
    { key: "Dead", code: "KeyE", altKey: true },
    { key: "Unidentified" },
    { key: "😀" },
  ])
    expect([init, writes(init)]).toEqual([init, true]);
  for (const init of [
    { key: " " },
    { key: "Enter" },
    { key: "Tab", code: "Tab" },
    { key: "ArrowDown", code: "ArrowDown" },
    { key: "Shift", code: "ShiftLeft", shiftKey: true },
    { key: "Insert", ctrlKey: true },
    { key: "c", metaKey: true },
    { key: "a", ctrlKey: true },
  ])
    expect([init, writes(init)]).toEqual([init, false]);
});

test("in a long text the marks around the place are drawn", () => {
  expect(drawnMarks(3, -1)).toEqual([0, 3]);
  expect(drawnMarks(5000, -1)).toEqual([0, 1000]);
  expect(drawnMarks(5000, 2500)).toEqual([2000, 3000]);
  expect(drawnMarks(5000, 4999)).toEqual([4000, 5000]);
});
