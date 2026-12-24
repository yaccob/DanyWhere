// DanyWhere: a dictation into the editor window comes as in any other
// application: the paste keys, then the text where the cursor is, in one
// piece or in several, and the keys its end presses. Whatever is done in
// the window meanwhile, it stands there once, in the field one writes in.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type { Sheet } from "@/bindings";
import EditorWindow from "./EditorWindow";
import { settingsWith } from "@/test/fixtures";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { mockIpc } from "@/test/tauri-mock";
import { asWindow, playBackend } from "@/test/windows";

type Field = HTMLInputElement | HTMLTextAreaElement;

let stop = () => {};
afterEach(() => {
  stop();
  document.querySelector("#a-dialog")?.remove();
});

const open = async (sheet: Sheet): Promise<void> => {
  asWindow("editor");
  mockCommand("getEditorSheet", async () =>
    ok({ sheet, cleared: null, set_aside: null }),
  );
  ({ stop } = await playBackend());
  await renderPage(<EditorWindow />, { settings: settingsWith() });
  await settle();
};

const text = () =>
  screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Text" });
const title = () =>
  screen.getByRole<HTMLInputElement>("textbox", { name: "Title" });
const holds = () => ({ title: title().value, text: text().value });
const isField = (at: Element | null): at is Field =>
  at instanceof HTMLTextAreaElement || at instanceof HTMLInputElement;
/** The places beside the fields: the word before the title, the row it
 * stands in, the window's edge and the bar the notices stand in. */
const beside = (): Element[] => {
  const word = screen.getByText("Title");
  const row = word.closest("div") as Element;
  const edge = row.parentElement as Element;
  return [word, row, edge, edge.nextElementSibling as Element];
};

/** The mouse goes down on `at`, as a browser takes it: a text field gets
 * the focus, anything else takes it away, unless the page says no. */
const mouseDown = (at: Element) => {
  if (!fireEvent.mouseDown(at)) return;
  if (isField(at)) at.focus();
  else (document.activeElement as HTMLElement | null)?.blur();
};

/** The key goes down, and what it writes goes where the focus is then. */
const keyWrites = (
  key: Parameters<typeof fireEvent.keyDown>[1],
  written: string,
  inputType: string,
) => {
  fireEvent.keyDown(document.activeElement ?? document.body, key);
  const field = document.activeElement;
  if (!isField(field)) return;
  const from = field.selectionStart ?? 0;
  const { value } = field;
  field.value =
    value.slice(0, from) + written + value.slice(field.selectionEnd ?? from);
  field.setSelectionRange(from + written.length, from + written.length);
  fireEvent.input(field, { inputType });
};

const pasted = async (said: string) => {
  await act(async () =>
    keyWrites(
      { key: "v", code: "KeyV", metaKey: true },
      said,
      "insertFromPaste",
    ),
  );
  await settle();
};
const enter = async (shiftKey: boolean) => {
  await act(async () => {
    const field = document.activeElement;
    // A field of one line has no line break.
    if (field === text() || !isField(field))
      keyWrites({ key: "Enter", shiftKey }, "\n", "insertLineBreak");
  });
  await settle();
};
const timers = () =>
  act(async () => new Promise<void>((done) => setTimeout(done, 1)));

describe("a dictation into the editor", () => {
  test("lands where the cursor was after a click beside the fields", async () => {
    await open({ title: "Mail", text: "Hello Anna" });
    for (const [n, place] of beside().entries()) {
      text().focus();
      text().setSelectionRange(5, 5);
      await act(async () => mouseDown(place));
      await pasted(` ${n}`);
    }
    expect(holds()).toEqual({ title: "Mail", text: "Hello 3 2 1 0 Anna" });
  });

  test("goes on in the title after a click beside it", async () => {
    await open({ title: "Mail", text: "Hello" });
    title().focus();
    title().setSelectionRange(4, 4);
    await act(async () => mouseDown(beside()[1]));
    await pasted(" to Anna");
    expect(holds()).toEqual({ title: "Mail to Anna", text: "Hello" });
  });

  // A notice that had the focus and is gone, or a window that comes back.
  test("lands in the field one wrote in last where nothing has the focus", async () => {
    for (const field of [text, title]) {
      await open({ title: "Mail", text: "Hello" });
      field().focus();
      field().setSelectionRange(field().value.length, field().value.length);
      field().blur();
      await pasted(" Anna");
      expect(field().value.endsWith(" Anna")).toBe(true);
      field().blur();
      fireEvent.focus(window);
      expectSame(document.activeElement, field());
      stop();
      document.body.replaceChildren();
    }
  });

  test("goes nowhere behind an open dialog", async () => {
    await open({ title: "", text: "Hello" });
    text().blur();
    const dialog = document.createElement("div");
    dialog.id = "a-dialog";
    dialog.setAttribute("role", "dialog");
    dialog.setAttribute("aria-modal", "true");
    document.body.append(dialog);
    await pasted(" Anna");
    expect(text().value).toBe("Hello");
  });

  test("in the place of what is marked, also after another window", async () => {
    await open({ title: "", text: "Hello dear Anna" });
    text().focus();
    text().setSelectionRange(6, 10);
    mockIpc("plugin:window|is_visible", () => true);
    await act(async () => {
      fireEvent.blur(text());
      fireEvent.blur(window);
    });
    await act(async () => {
      fireEvent.focus(window);
      fireEvent.focus(text());
    });
    await timers();
    await pasted("lovely");
    expect(text().value).toBe("Hello lovely Anna");
  });
});

const dice = (seed: number) => {
  let state = seed;
  return (below: number) => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return (state >>> 8) % below;
  };
};

// Against a second description: a title and a text with a cursor in one of
// them, as any application has them.
for (let seed = 1; seed <= 25; seed++)
  test(`whatever happens meanwhile, each dictation stands there once (${seed})`, async () => {
    const roll = dice(seed * 7919);
    await open({ title: "", text: "" });
    const seen = { title: "", text: "" };
    const at = { title: [0, 0], text: [0, 0] };
    let field: "title" | "text" = "text";
    let undo: typeof seen | null = null;
    let away = false;
    let said = 0;
    const writes = (what: string) => {
      const [from, to] = at[field];
      seen[field] = seen[field].slice(0, from) + what + seen[field].slice(to);
      at[field] = [from + what.length, from + what.length];
      undo = null;
    };
    const leaves = async (visible: boolean) => {
      mockIpc("plugin:window|is_visible", () => visible);
      await act(async () => {
        fireEvent.blur(document.activeElement ?? document.body);
        fireEvent.blur(window);
      });
      await settle();
      away = true;
      // Closed, it goes on in the text.
      if (!visible) field = "text";
    };
    const steps: Record<string, () => Promise<void>> = {
      dictates: async () => {
        // Into another window it isn't the editor's.
        if (away) return;
        for (let parts = 1 + roll(3); parts > 0; parts--) {
          const part = `<${++said}>`;
          await pasted(part);
          writes(part);
          if (roll(3) === 0) await steps[names[2 + roll(names.length - 2)]]();
          if (away) return;
        }
        if (roll(2) === 0) {
          await enter(roll(2) === 0);
          if (field === "text") writes("\n");
        }
      },
      "dictates again": async () => steps.dictates(),
      selects: async () => {
        if (away) return;
        const from = roll(seen[field].length + 1);
        const to = from + roll(seen[field].length - from + 1);
        (field === "text" ? text() : title()).setSelectionRange(from, to);
        at[field] = [from, to];
      },
      "clicks beside": async () => {
        if (away) return;
        await act(async () => mouseDown(beside()[roll(4)]));
      },
      "goes to the other field": async () => {
        if (away) return;
        field = field === "text" ? "title" : "text";
        await act(async () => (field === "text" ? text() : title()).focus());
        await timers();
        // A field one comes to by the keyboard may mark all of it.
        if (field === "title") {
          title().setSelectionRange(seen.title.length, seen.title.length);
          at.title = [seen.title.length, seen.title.length];
        }
      },
      clears: async () => {
        const button = screen.queryByRole("button", { name: "Clear" });
        if (away || !button || (button as HTMLButtonElement).disabled) return;
        await act(async () => mouseDown(button));
        await press(button);
        undo = { ...seen };
        Object.assign(seen, { title: "", text: "" });
        Object.assign(at, { title: [0, 0], text: [0, 0] });
        field = "text";
      },
      "takes it back": async () => {
        if (away || !undo) return;
        await act(async () => {
          fireEvent.keyDown(text(), { key: "z", code: "KeyZ", metaKey: true });
        });
        await settle();
        Object.assign(seen, undo);
        at.text = [seen.text.length, seen.text.length];
        field = "text";
        undo = null;
      },
      "goes to another window": async () => {
        if (!away) await leaves(true);
      },
      closes: async () => {
        if (!away) await leaves(false);
      },
      "comes back": async () => {
        if (!away) return;
        await act(async () => {
          fireEvent.focus(window);
          fireEvent.focus(document.activeElement ?? document.body);
        });
        await timers();
        away = false;
      },
      "comes back at once": async () => steps["comes back"](),
    };
    const names = Object.keys(steps);
    const done: string[] = [];
    for (let n = 0; n < 60; n++) {
      const step = names[roll(names.length)];
      done.push(step);
      await steps[step]();
      await timers();
      const story = done.slice(-6).join(", ");
      expect([story, holds()]).toEqual([story, seen]);
      if (away) continue;
      const active = field === "text" ? text() : title();
      expectSame(document.activeElement, active);
      const cursor = [active.selectionStart, active.selectionEnd];
      expect([story, ...cursor]).toEqual([story, ...at[field]]);
    }
    // What was kept last is what stands there.
    const kept = callsOf("keepEditorSheet");
    if (kept.length) expect(kept[kept.length - 1][0]).toEqual(seen);
    expect(said).toBeGreaterThan(0);
  });
