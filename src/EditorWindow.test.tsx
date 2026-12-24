// DanyWhere: the editor window: a title and a sheet of text one types and
// dictates on (user, 2026-12-23). What is written is handed to the backend
// at once, one sheet after the other, so that neither a Quit nor a crash
// takes a character; "Clear" takes both away and can be undone until one
// writes again. A dictation comes as a paste does: as an `input` event.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type { EditorView, Sheet } from "@/bindings";
import EditorWindow from "./EditorWindow";
import { settingsWith } from "@/test/fixtures";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { asWindow, playBackend } from "@/test/windows";

const EMPTY: Sheet = { title: "", text: "" };
const MAIL: Sheet = { title: "Mail to Anna", text: "Hello Anna,\n\nphotos" };

let stop = () => {};
const undone = Object.getOwnPropertyDescriptor(document, "execCommand");
afterEach(() => {
  stop();
  if (undone) Object.defineProperty(document, "execCommand", undone);
  else delete (document as unknown as Record<string, unknown>).execCommand;
});

const open = async (view: Partial<EditorView> = {}): Promise<void> => {
  asWindow("editor");
  mockCommand("getEditorSheet", async () => ({
    sheet: EMPTY,
    cleared: null,
    set_aside: null,
    ...view,
  }));
  ({ stop } = await playBackend());
  await renderPage(<EditorWindow />, { settings: settingsWith() });
  await settle();
};

const text = () =>
  screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Text" });
const title = () =>
  screen.getByRole<HTMLInputElement>("textbox", { name: "Title" });
const button = (name: string) => screen.queryByRole("button", { name });
const write = async (
  field: HTMLInputElement | HTMLTextAreaElement,
  value: string,
) => {
  fireEvent.input(field, { target: { value } });
  await settle();
};
const kept = () => callsOf("keepEditorSheet");
const last = <T,>(calls: readonly T[]): T => calls[calls.length - 1];
const holds = () => ({ title: title().value, text: text().value });

/** Keeping answers only when told, as a slow disk does. */
const slowDisk = () => {
  const answers: ((result: "ok" | "error") => void)[] = [];
  mockCommand(
    "keepEditorSheet",
    () =>
      new Promise((resolve) =>
        answers.push((how) =>
          resolve(how === "ok" ? ok(null) : { status: "error", error: "full" }),
        ),
      ),
  );
  return async (how: "ok" | "error") => {
    await act(async () => answers.shift()?.(how));
    await settle();
  };
};

describe("the editor window", () => {
  test("shows the sheet as it was, with the cursor at the text's end", async () => {
    await open({ sheet: MAIL });
    expect(holds()).toEqual({ title: "Mail to Anna", text: MAIL.text ?? "" });
    expectSame(document.activeElement, text());
    expect(text().selectionStart).toBe(text().value.length);
    expect(text().selectionEnd).toBe(text().value.length);
    expect(rawTextIn()).toEqual([]);
    expect(kept()).toEqual([]);
  });

  test("keeps every change at once, of the text and of the title", async () => {
    await open();
    await write(text(), "H");
    await write(text(), "Hi");
    await write(title(), "Note");
    expect(kept()).toEqual([
      [{ title: "", text: "H" }, null],
      [{ title: "", text: "Hi" }, null],
      [{ title: "Note", text: "Hi" }, null],
    ]);
  });

  test("hands over one sheet after the other, the last one always", async () => {
    await open();
    const answer = slowDisk();
    for (const value of ["a", "ab", "abc"]) await write(text(), value);
    expect(kept()).toEqual([[{ title: "", text: "a" }, null]]);
    await answer("ok");
    expect(kept().slice(1)).toEqual([[{ title: "", text: "abc" }, null]]);
    await answer("ok");
    expect(kept()).toHaveLength(2);
  });

  test("a Quit waits for the last character", async () => {
    await open();
    const answer = slowDisk();
    await write(text(), "a");
    await write(text(), "ab");
    await act(async () => emitEvent("quitAsked", null));
    await settle();
    await answer("ok");
    expect(callsOf("answerQuit")).toEqual([]);
    await answer("ok");
    await act(async () => new Promise((done) => setTimeout(done, 5)));
    expect(callsOf("answerQuit")).toEqual([[]]);
    expect(kept()[1]).toEqual([{ title: "", text: "ab" }, null]);
  });

  test("a sheet that can't be kept says so and is handed over again", async () => {
    await open();
    const answer = slowDisk();
    await write(text(), "a");
    expectSame(screen.queryByRole("alert"), null);
    await answer("error");
    expect(screen.getByRole("alert").textContent).toContain("Not saved");
    expect(last(callsOf("noteUnsavedInput"))).toEqual([true, true]);
    await act(async () => new Promise((done) => setTimeout(done, 2100)));
    expect(kept()).toHaveLength(2);
    await answer("ok");
    expectSame(screen.queryByRole("alert"), null);
    expect(last(callsOf("noteUnsavedInput"))).toEqual([false, false]);
  });

  test("what is typed doesn't hold up a restart: it is kept", async () => {
    await open();
    await write(text(), "typed");
    expect(callsOf("noteUnsavedInput").every(([unsaved]) => !unsaved)).toBe(
      true,
    );
  });

  test("says where a file lies that couldn't be read", async () => {
    await open({ set_aside: "/data/editor_sheet.unreadable-1.json" });
    expect(screen.getByRole("alert").textContent).toContain(
      "/data/editor_sheet.unreadable-1.json",
    );
  });

  test("closed and opened again the cursor is in the text, where it was", async () => {
    await open({ sheet: MAIL });
    text().setSelectionRange(5, 5);
    title().focus();
    // Another application in front: the window stays as it is.
    mockIpc("plugin:window|is_visible", () => true);
    fireEvent.blur(window);
    await settle();
    expectSame(document.activeElement, title());
    mockIpc("plugin:window|is_visible", () => false);
    fireEvent.blur(window);
    await settle();
    expectSame(document.activeElement, text());
    expect(text().selectionStart).toBe(5);
  });
});

/** WebKit puts it at the beginning where Tab comes back to the text, right
 * after the focus event. */
test("the cursor is where it was after a word in the title", async () => {
  await open({ sheet: MAIL });
  text().setSelectionRange(5, 7);
  await act(async () => title().focus());
  await act(async () => {
    text().focus();
    text().setSelectionRange(0, 0);
  });
  await act(async () => new Promise((done) => setTimeout(done, 5)));
  expect([text().selectionStart, text().selectionEnd]).toEqual([5, 7]);
  // A click chooses its own place.
  await act(async () => title().focus());
  await act(async () => {
    fireEvent.pointerDown(text());
    text().focus();
    text().setSelectionRange(2, 2);
  });
  await act(async () => new Promise((done) => setTimeout(done, 5)));
  expect(text().selectionStart).toBe(2);
});

describe("Clear", () => {
  test("is off on an empty sheet", async () => {
    await open();
    expect((button("Clear") as HTMLButtonElement).disabled).toBe(true);
    await write(title(), "T");
    expect((button("Clear") as HTMLButtonElement).disabled).toBe(false);
  });

  test("takes text and title away without a question, and Undo brings both back", async () => {
    await open({ sheet: MAIL });
    await press(button("Clear") as HTMLElement);
    expect(holds()).toEqual({ title: "", text: "" });
    expect(kept()).toEqual([[EMPTY, MAIL]]);
    expectSame(button("Clear"), null);
    expectSame(document.activeElement, text());
    await press(button("Undo") as HTMLElement);
    expect(holds()).toEqual({ title: "Mail to Anna", text: MAIL.text ?? "" });
    expect(kept()[1]).toEqual([MAIL, null]);
    expectSame(button("Undo"), null);
    expect(text().selectionStart).toBe(text().value.length);
  });

  for (const [what, field] of [
    ["the text", text],
    ["the title", title],
  ] as const) {
    test(`writing or dictating into ${what} ends Undo`, async () => {
      await open({ sheet: MAIL });
      await press(button("Clear") as HTMLElement);
      await write(field(), "new");
      expectSame(button("Undo"), null);
      expect(button("Clear") !== null).toBe(true);
      expect(last(kept())?.[1]).toBeNull();
    });
  }

  test("Undo is still there after the page was loaded anew", async () => {
    await open({ cleared: MAIL });
    await press(button("Undo") as HTMLElement);
    expect(kept()).toEqual([[MAIL, null]]);
  });

  for (const os of ["macos", "windows", "linux"] as const) {
    test(`the key of Undo brings a cleared sheet back on ${os}`, async () => {
      setOsType(os);
      await open({ sheet: MAIL });
      await press(button("Clear") as HTMLElement);
      const taken = !fireEvent.keyDown(text(), {
        key: "z",
        code: "KeyZ",
        [os === "macos" ? "metaKey" : "ctrlKey"]: true,
      });
      await settle();
      expect(taken).toBe(true);
      expect(holds()).toEqual({ title: "Mail to Anna", text: MAIL.text ?? "" });
    });
  }

  /** The menu bar's "Undo" takes back the change of the text itself. */
  test("the system's own undo of it brings the title back too", async () => {
    await open({ sheet: MAIL });
    await press(button("Clear") as HTMLElement);
    text().value = MAIL.text ?? "";
    fireEvent(
      text(),
      new InputEvent("input", { inputType: "historyUndo", bubbles: true }),
    );
    await settle();
    expect(last(kept())).toEqual([MAIL, null]);
    expect(title().value).toBe("Mail to Anna");
  });
});

describe("undo while writing", () => {
  const ran: string[] = [];
  const listen = () => {
    ran.length = 0;
    Object.defineProperty(document, "execCommand", {
      configurable: true,
      value: (command: string) => {
        ran.push(command);
        return true;
      },
    });
  };
  const key = (init: KeyboardEventInit) =>
    !fireEvent.keyDown(text(), { ctrlKey: true, code: "KeyZ", ...init });

  test("WebKitGTK has no key for it, so the window runs it on Linux", async () => {
    setOsType("linux");
    await open({ sheet: MAIL });
    listen();
    expect(key({ key: "z" })).toBe(true);
    expect(key({ key: "Z", shiftKey: true })).toBe(true);
    expect(key({ key: "y", code: "KeyY" })).toBe(true);
    expect(ran).toEqual(["undo", "redo", "redo"]);
  });

  for (const os of ["macos", "windows"] as const) {
    test(`is the system's own on ${os}`, async () => {
      setOsType(os);
      await open({ sheet: MAIL });
      listen();
      expect(key({ key: "z" })).toBe(false);
      expect(key({ key: "y", code: "KeyY" })).toBe(false);
      expect(ran).toEqual([]);
    });
  }
});

test("every text of it is there in another language", async () => {
  await switchTestLanguage("de");
  await open({ sheet: MAIL });
  expect(screen.getByRole("textbox", { name: "Titel" })).toBeTruthy();
  expect(button("Leeren") !== null).toBe(true);
  await press(button("Leeren") as HTMLElement);
  expect(button("Rückgängig") !== null).toBe(true);
  expect(rawTextIn()).toEqual([]);
});
