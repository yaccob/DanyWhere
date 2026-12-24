// DanyWhere: the search in the editor window's sheet, whatever is pressed,
// clicked and dictated in whatever order, against a second description: a
// title and a text with one selection, and places counted letter by letter.
// No word goes that nobody saw selected where the cursor was.
import { afterEach, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import EditorWindow from "./EditorWindow";
import { settingsWith } from "@/test/fixtures";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { mockIpc } from "@/test/tauri-mock";
import { asWindow, playBackend } from "@/test/windows";

type Name = "title" | "text";
type Field = HTMLInputElement | HTMLTextAreaElement;
interface Part {
  field: Name;
  from: number;
  to: number;
}

let stop = () => {};
afterEach(() => stop());

const dice = (seed: number) => {
  let state = seed;
  return (below: number) => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return (state >>> 8) % below;
  };
};

const fieldOf = (name: Name | "sought") =>
  screen.queryByRole<Field>("textbox", {
    name: { title: "Title", text: "Text", sought: "Search the text" }[name],
  }) as Field;
const nextButton = () =>
  screen.queryByRole<HTMLButtonElement>("button", { name: "Next match" });
const timers = () =>
  act(async () => new Promise<void>((done) => setTimeout(done, 1)));

const down = (init: Parameters<typeof fireEvent.keyDown>[1]) =>
  fireEvent.keyDown(document.activeElement ?? document.body, init);
const key = async (init: Parameters<typeof fireEvent.keyDown>[1]) => {
  await act(async () => void down(init));
  await settle();
};
const cmd = (letter: string, shiftKey = false) =>
  key({
    key: letter,
    code: `Key${letter.toUpperCase()}`,
    metaKey: true,
    shiftKey,
  });

/** The paste keys, and what they paste where the cursor is then. */
const dictate = async (said: string) => {
  await act(async () => {
    down({ key: "v", code: "KeyV", metaKey: true });
    const field = document.activeElement as Field;
    const [from, to] = [field.selectionStart ?? 0, field.selectionEnd ?? 0];
    const value = field.value.slice(0, from) + said + field.value.slice(to);
    if (field === fieldOf("sought")) {
      const inputType = "insertFromPaste";
      fireEvent.input(field, { target: { value }, inputType });
      return;
    }
    const init = { inputType: "insertFromPaste", bubbles: true };
    fireEvent(field, new InputEvent("beforeinput", init));
    field.value = value;
    field.setSelectionRange(from + said.length, from + said.length);
    fireEvent(field, new InputEvent("input", init));
  });
  await settle();
  await timers();
};

for (let seed = 1; seed <= 16; seed++)
  test(`whatever comes in whatever order, only what is seen selected goes (${seed})`, async () => {
    const roll = dice(seed * 7919);
    let sheet = { title: "ab Ba", text: "aB ab\nba  ABab" };
    asWindow("editor");
    mockCommand("getEditorSheet", async () =>
      ok({ sheet, cleared: null, set_aside: null }),
    );
    ({ stop } = await playBackend());
    await renderPage(<EditorWindow />, { settings: settingsWith() });
    await settle();

    const past: (typeof sheet)[] = [];
    let future: (typeof sheet)[] = [];
    const end = sheet.text.length;
    let at: Part = { field: "text", from: end, to: end };
    let start = at;
    // The text's own cursor, also while the search is in the title.
    let inText = at;
    // Whether the search went there while the cursor was in its bar.
    let unseen = false;
    let focus: "sheet" | "sought" | "button" = "sheet";
    let isOpen = false;
    let query = "";
    let said = 0;

    const places = (): Part[] => {
      const found: Part[] = [];
      const plain = (text: string) => text.replace("\n", " ").toLowerCase();
      for (const field of ["title", "text"] as const)
        for (let from = 0; query && from < sheet[field].length; from++) {
          const to = from + query.length;
          if (plain(sheet[field].slice(from, to)) !== plain(query)) continue;
          found.push({ field, from, to });
          from = to - 1;
        }
      return found;
    };
    const rank = ({ field }: Part, n: number) =>
      (field === "text" ? 1000 : 0) + n;
    const go = (part: Part) => {
      at = part;
      if (part.field === "text") inText = part;
      unseen = focus !== "sheet";
    };
    const seeks = (what: string) => {
      query = what;
      const all = places();
      go(
        all.find((p) => rank(p, p.from) >= rank(start, start.from)) ??
          all[0] ??
          start,
      );
    };
    const asks = () => {
      if (focus !== "sought") {
        start = at;
        const chosen = sheet[at.field].slice(at.from, at.to);
        query = chosen.replace(/\n/g, " ") || query;
      }
      [isOpen, focus] = [true, "sought"];
    };
    const goesOn = (back: boolean) => {
      if (!query) return asks();
      isOpen = true;
      const all = places();
      const due = back
        ? (all.filter((p) => rank(p, p.to) <= rank(at, at.from)).pop() ??
          all[all.length - 1])
        : (all.find((p) => rank(p, p.from) >= rank(at, at.to)) ?? all[0]);
      if (due) go((start = due));
    };
    const behind = (part: Part) => ({ ...part, from: part.to });
    const cursorIs = (part: Part) => {
      [at, focus, unseen] = [part, "sheet", false];
      if (part.field === "text") inText = part;
    };
    /** After a change in the title the text has the cursor it had itself. */
    const textIsItsOwn = () => {
      if (at.field === "text") return;
      const { selectionStart, selectionEnd } = fieldOf("text");
      inText = {
        field: "text",
        from: selectionStart ?? 0,
        to: selectionEnd ?? 0,
      };
    };
    const writes = (what: string) => {
      const [before, after] = [
        sheet[at.field].slice(0, at.from),
        sheet[at.field].slice(at.to),
      ];
      past.push(sheet);
      future = [];
      sheet = { ...sheet, [at.field]: before + what + after };
      const to = at.from + what.length;
      cursorIs({ field: at.field, from: to, to });
      textIsItsOwn();
    };

    const steps: Record<string, () => Promise<void>> = {
      "⌘F": async () => {
        await cmd("f");
        asks();
      },
      seeks: async () => {
        if (focus !== "sought") return;
        const value = ["a", "ab", "B", "b a", "x", "", "1"][roll(7)];
        if (value === query) return;
        fireEvent.input(fieldOf("sought"), {
          target: { value },
          inputType: "insertFromPaste",
        });
        await settle();
        seeks(value);
      },
      "⌘G": async () => {
        const back = roll(3) === 0;
        await cmd("g", back);
        goesOn(back);
      },
      Enter: async () => {
        if (focus !== "sought") return;
        const shiftKey = roll(3) === 0;
        await key({ key: "Enter", code: "Enter", shiftKey });
        goesOn(shiftKey);
      },
      Escape: async () => {
        await key({ key: "Escape", code: "Escape" });
        if (isOpen && focus !== "sheet") cursorIs(at);
        isOpen = false;
      },
      dictates: async () => {
        const what = `<${++said}>`;
        await dictate(what);
        if (focus === "sought") return seeks(fieldOf("sought").value);
        if (focus === "button") at = behind(at);
        writes(what);
      },
      "dictates with the focus gone": async () => {
        await act(async () => (document.activeElement as HTMLElement).blur());
        if (unseen) at = behind(at);
        focus = "sheet";
        await steps.dictates();
      },
      "marks a part": async () => {
        const field = roll(3) === 0 ? "title" : "text";
        const from = roll(sheet[field].length + 1);
        const to = Math.min(sheet[field].length, from + roll(4));
        await act(async () => fieldOf(field).focus());
        await timers();
        await act(async () => fieldOf(field).setSelectionRange(from, to));
        fireEvent(document, new Event("selectionchange"));
        await settle();
        cursorIs({ field, from, to });
      },
      "goes to a button": async () => {
        const button = nextButton();
        if (!button || button.disabled) return;
        await act(async () => button.focus());
        focus = "button";
      },
      "⌘Z": async () => {
        const again = roll(3) === 0;
        await cmd("z", again);
        if (focus === "sought") {
          const { value } = fieldOf("sought");
          if (value !== query) seeks(value);
          return;
        }
        const [from, to] = again ? [future, past] : [past, future];
        const due = from.pop();
        if (!due) return;
        to.push(sheet);
        sheet = due;
        const field = document.activeElement as Field;
        cursorIs({
          field: field === fieldOf("title") ? "title" : "text",
          from: field.selectionStart ?? 0,
          to: field.selectionEnd ?? 0,
        });
        textIsItsOwn();
      },
      "closes the window and opens it again": async () => {
        mockIpc("plugin:window|is_visible", () => false);
        await act(async () => void fireEvent.blur(window));
        await settle();
        await act(async () => void fireEvent.focus(window));
        await timers();
        if (at.field === "text" && focus === "sheet") return;
        cursorIs(unseen ? behind(inText) : inText);
      },
    };
    const names = Object.keys(steps);
    const done: string[] = [];
    for (let n = 0; n < 40; n++) {
      const step = names[roll(names.length)];
      done.push(step);
      await steps[step]();
      const story = done.slice(-6).join(", ");
      const holds = {
        title: fieldOf("title").value,
        text: fieldOf("text").value,
      };
      expect([story, holds]).toEqual([story, sheet]);
      const field = fieldOf("sought");
      expect([story, field !== null, field?.value ?? ""]).toEqual([
        story,
        isOpen,
        isOpen ? query : "",
      ]);
      const marks = document.querySelectorAll("mark").length;
      expect([story, marks]).toEqual([story, isOpen ? places().length : 0]);
      if (focus !== "sheet") continue;
      const active = fieldOf(at.field);
      expectSame(document.activeElement, active);
      expect([story, active.selectionStart, active.selectionEnd]).toEqual([
        story,
        at.from,
        at.to,
      ]);
    }
    const kept = callsOf("keepEditorSheet");
    if (kept.length) expect(kept[kept.length - 1][0]).toEqual(sheet);
  });
