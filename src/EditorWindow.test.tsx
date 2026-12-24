// DanyWhere: the editor window: a title and a sheet of text one types and
// dictates on (user, 2026-12-23). What is written is handed to the backend
// at once, one sheet after the other, so that neither a Quit nor a crash
// takes a character; "Clear" takes both away and can be undone until one
// writes again. A dictation comes as a paste does: as an `input` event.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type { EditorView, Sheet } from "@/bindings";
import EditorWindow from "./EditorWindow";
import { ownSelection } from "@/lib/ownSelection";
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
  mockCommand("getEditorSheet", async () =>
    ok({ sheet: EMPTY, cleared: null, set_aside: null, ...view }),
  );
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
/** The menu bar's "Undo" or "Redo". The system plays its own list back onto
 * what stands there now, which puts a title in twice, unless it is stopped. */
let clock = 0;
const menuBar = async (does: "undo" | "redo", canBeStopped = true) => {
  clock += 1000;
  const inputType = does === "undo" ? "historyUndo" : "historyRedo";
  const tell = (kind: string, cancelable: boolean) => {
    const event = new InputEvent(kind, {
      inputType,
      bubbles: true,
      cancelable,
    });
    Object.defineProperty(event, "timeStamp", { value: clock });
    return fireEvent(text(), event);
  };
  // One "Undo" can take back several changes of the system's list.
  for (const _ of [1, 2])
    if (tell("beforeinput", canBeStopped)) {
      title().value += "Mail to Anna";
      tell("input", false);
    }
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

/** "Add to Text" and "Add to Context": the part marked in the field with the
 * cursor, and never the rest of the sheet. */
test("what is selected in the text or the title can become a piece", async () => {
  await open({ sheet: MAIL });
  text().setSelectionRange(6, 10);
  expect(ownSelection()).toEqual({ kind: "selected", text: "Anna" });
  text().setSelectionRange(6, 6);
  expect(ownSelection()).toEqual({ kind: "nothing" });
  title().focus();
  title().setSelectionRange(0, 4);
  expect(ownSelection()).toEqual({ kind: "selected", text: "Mail" });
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

/** Windows and Linux hand the click on to a window that wasn't in front: its
 * focus comes first, the click right behind it. */
test("a click that brings the window in front chooses its own place", async () => {
  await open({ sheet: MAIL });
  text().setSelectionRange(5, 5);
  await act(async () => title().focus());
  await act(async () => {
    text().focus();
    fireEvent.pointerDown(text());
    text().setSelectionRange(2, 2);
  });
  await act(async () => new Promise((done) => setTimeout(done, 5)));
  expect(text().selectionStart).toBe(2);
});

/** A dictation goes in as soon as the window is in front. */
test("what is written right as the text gets the focus keeps the cursor behind it", async () => {
  await open({ sheet: MAIL });
  text().setSelectionRange(5, 5);
  await act(async () => title().focus());
  await act(async () => {
    text().focus();
    text().value = "Hello dear Anna";
    text().setSelectionRange(10, 10);
    fireEvent.input(text());
  });
  await act(async () => new Promise((done) => setTimeout(done, 5)));
  expect(text().selectionStart).toBe(10);
});

/** Half of a character of two code units, as a program that cuts a text off
 * by its length leaves it on the clipboard: no JSON file holds one, so the
 * whole sheet would stay unsaved. */
test("half a character doesn't keep the rest from being kept", async () => {
  await open();
  await write(text(), "photos \ud83d\ude00 \ud83d");
  await write(title(), "\ude00 T");
  expect(last(kept())?.[0]).toEqual({
    title: "\ufffd T",
    text: "photos \ud83d\ude00 \ufffd",
  });
});

test("says where a file lies that was moved aside only now", async () => {
  await open();
  mockCommand("keepEditorSheet", async () =>
    ok("/data/editor_sheet.unreadable-2.json"),
  );
  await write(text(), "a");
  expect(screen.getByRole("alert").textContent).toContain(
    "/data/editor_sheet.unreadable-2.json",
  );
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

  /** The menu bar's "Undo", which the page hears of as the system's own. */
  test("the menu bar's Undo brings the title back too", async () => {
    await open({ sheet: MAIL });
    await press(button("Clear") as HTMLElement);
    await menuBar("undo");
    expect(last(kept())).toEqual([MAIL, null]);
    expect(holds()).toEqual({ title: "Mail to Anna", text: MAIL.text ?? "" });
  });

  /** A dictation under way as one cleared came in and ended "Undo", whose
   * place on the page "Clear" has then, under the pointer. */
  test("undo brings the title back past what came after", async () => {
    await open({ sheet: MAIL });
    await press(button("Clear") as HTMLElement);
    await write(text(), "late words");
    await press(button("Clear") as HTMLElement);
    for (const _ of [1, 2, 3]) await menuBar("undo");
    expect(last(kept())).toEqual([MAIL, null]);
    expect(title().value).toBe("Mail to Anna");
  });
});

describe("undo and redo", () => {
  type Way = (does: "undo" | "redo") => Promise<void>;
  let os: "macos" | "windows" | "linux" = "linux";
  const openOn = async (system: typeof os, view?: Partial<EditorView>) => {
    os = system;
    setOsType(os);
    await open(view);
  };
  const byKey: Way = async (does) => {
    const stopped = !fireEvent.keyDown(document.activeElement ?? text(), {
      key: does === "undo" ? "z" : "Z",
      code: "KeyZ",
      shiftKey: does === "redo",
      [os === "macos" ? "metaKey" : "ctrlKey"]: true,
    });
    await settle();
    // The system's own list never runs beside the window's.
    expect(stopped).toBe(true);
  };

  /** One change at the cursor, as a browser tells of it. */
  const change = async (
    field: HTMLInputElement | HTMLTextAreaElement,
    inputType: string,
    data: string,
  ) => {
    fireEvent(
      field,
      new InputEvent("beforeinput", {
        inputType,
        bubbles: true,
        cancelable: true,
      }),
    );
    const [from, to] = [field.selectionStart ?? 0, field.selectionEnd ?? 0];
    const { value } = field;
    field.value = value.slice(0, from) + data + value.slice(to);
    field.setSelectionRange(from + data.length, from + data.length);
    fireEvent(field, new InputEvent("input", { inputType, bubbles: true }));
    await settle();
  };
  const type = async (
    field: HTMLInputElement | HTMLTextAreaElement,
    words: string,
  ) => {
    act(() => field.focus());
    for (const letter of words)
      await change(
        field,
        letter === "\n" ? "insertLineBreak" : "insertText",
        letter,
      );
  };

  for (const [name, system, way] of [
    ["the keys of macOS", "macos", byKey],
    ["the keys of Windows", "windows", byKey],
    ["the keys of Linux", "linux", byKey],
    ["the menu bar", "macos", (does) => menuBar(does)],
  ] as [string, typeof os, Way][]) {
    test(`by ${name}: each step is a whole sheet, past Clear and back`, async () => {
      await openOn(system);
      await type(text(), "The fence.\n\n");
      await type(title(), "Mail to Anna");
      await press(button("Clear") as HTMLElement);
      await type(text(), "New.");
      const stands = [
        { title: "", text: "" },
        { title: "", text: "The fence.\n\n" },
        { title: "Mail to Anna", text: "The fence.\n\n" },
        { title: "", text: "" },
        { title: "", text: "New." },
      ];
      const back: unknown[] = [holds()];
      for (const _ of [1, 2, 3, 4]) {
        await way("undo");
        back.unshift(holds());
      }
      expect(back).toEqual(stands);
      await way("undo");
      expect(holds()).toEqual(stands[0]);
      const forth: unknown[] = [holds()];
      for (const _ of [1, 2, 3, 4]) {
        await way("redo");
        forth.push(holds());
        expect(last(kept())?.[0]).toEqual(holds());
      }
      expect(forth).toEqual(stands);
      await way("redo");
      expect(holds()).toEqual(stands[4]);
    });
  }

  test("a system's undo that can't be stopped leaves the window's step", async () => {
    await openOn("macos");
    await type(title(), "Mail to Anna");
    await press(button("Clear") as HTMLElement);
    await menuBar("undo", false);
    expect(holds()).toEqual({ title: "Mail to Anna", text: "" });
    await menuBar("redo", false);
    expect(holds()).toEqual({ title: "", text: "" });
    expect(button("Undo") !== null).toBe(true);
  });

  test("the cursor goes to where the change was", async () => {
    await openOn("macos", { sheet: MAIL });
    text().setSelectionRange(5, 5);
    await change(text(), "insertFromPaste", " dear");
    text().setSelectionRange(0, 0);
    await byKey("undo");
    expect(text().selectionStart).toBe(5);
    await byKey("redo");
    expect(text().selectionStart).toBe(10);
  });

  test("a dictation is a step of its own between what is typed", async () => {
    await openOn("windows");
    await type(text(), "a");
    await change(text(), "insertFromPaste", " dictated");
    await type(text(), " b");
    const back: string[] = [];
    for (const _ of [1, 2, 3]) {
      await byKey("undo");
      back.push(text().value);
    }
    expect(back).toEqual(["a dictated", "a", ""]);
  });

  /** A plain list of sheets says what each step has to show. */
  test("whatever comes in whatever order, no step shows anything else", async () => {
    await openOn("macos");
    let seed = 631;
    const below = (count: number) => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return Math.floor((seed / 2147483648) * count);
    };
    let past: ReturnType<typeof holds>[] = [];
    let future: ReturnType<typeof holds>[] = [];
    const steps = { undo: 0, redo: 0 };
    for (let turn = 0; turn < 250; turn++) {
      const now = holds();
      const what = below(9);
      if (what >= 4) {
        const does = what > 6 ? "redo" : "undo";
        const [from, to] = does === "undo" ? [past, future] : [future, past];
        const due = from.pop();
        if (due) to.push(now);
        await (below(2) ? byKey : menuBar)(does);
        expect([turn, does, holds()]).toEqual([turn, does, due ?? now]);
        if (due) steps[does]++;
        continue;
      }
      const field = below(3) ? text() : title();
      if (what === 0) {
        const clear = button("Clear") as HTMLButtonElement | null;
        if (!clear || clear.disabled) continue;
        await press(clear);
      } else {
        const at = below(field.value.length + 1);
        act(() => field.focus());
        field.setSelectionRange(
          at,
          Math.min(at + below(3), field.value.length),
        );
        await change(
          field,
          "insertFromPaste",
          `${turn}${field === text() ? "\n" : " "}`,
        );
      }
      past = [...past, now];
      future = [];
    }
    expect(steps.undo > 30 && steps.redo > 15).toBe(true);
  });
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
