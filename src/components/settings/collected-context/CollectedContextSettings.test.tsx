// DanyWhere: the group "Pieces" on the page Post Process, below "Context
// from Earlier Dictations". It shows what is collected in its two
// collections, Text (put in with the next dictation) and Context (goes
// along with later post-processed dictations), each a list in its order;
// lets the person move a piece within a list and into the other by
// dragging, by the arrow keys and by a button, remove one at once, clear
// one collection or remove all after a question, and follows changes made
// elsewhere through the event `collectedContextChanged`. A file that
// couldn't be read or opened is named in one sentence, and Remove All
// deletes it.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type { CollectedContext, ListedPiece, Role } from "@/bindings";
import { useCollectedPieceRequest } from "@/stores/collectedPieceRequest";
import { CollectedContextSettings } from "./CollectedContextSettings";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { appBindings, binding, settingsWith } from "@/test/fixtures";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { switchTestLanguage } from "@/test/i18n";
import { setOsType } from "@/test/tauri-mock";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { expectNotSame, expectSame, expectSameList } from "@/test/same";
import { recordScrolls, replaceMethod } from "@/test/prototypes";

const TITLE = "Pieces";
/** The sentence of an empty collection, with Add to Context's
 * combination out of the box on macOS. */
const EMPTY =
  "No pieces yet. Select text in any app and press ⌃⇧C to add it as a piece.";
const EMPTY_WITHOUT_KEYS =
  "No pieces yet. Add to Context has no shortcut; set one under App Settings › General › Shortcuts for the Whole App.";
const SET_ASIDE =
  "Your pieces couldn't be read and their file was set aside. Remove All deletes it.";
const BLOCKED =
  "The pieces' file can't be opened, so no piece can be added now. Remove All deletes it.";
const UNKNOWN_APP = "Unknown application";
/** What the group says where no selection can be read
 * (`selection_request::reads_on_request`). */
const NOT_HERE =
  "Adding pieces doesn't work on this system yet: DanyWhere can't read the selected text here.";

// 2026-12-15 09:30 and later, local time of the test.
const AT = new Date(2026, 11, 15, 9, 30).getTime();

const piece = (
  id: string,
  text: string,
  part: Partial<ListedPiece> = {},
): ListedPiece => ({
  id,
  text,
  app_name: "Mail",
  window_title: "Re: the quarterly figures",
  taken_at_ms: AT,
  chars: [...text].length,
  role: "context",
  disabled: false,
  ...part,
});

/** What goes along with the next dictation: disabled text doesn't
 * (`context_collection::tallies_of`). */
const tallyOf = (pieces: ListedPiece[]) => {
  const going = pieces.filter((p) => !p.disabled);
  return {
    pieces: going.length,
    chars: going.reduce((sum, p) => sum + p.chars, 0),
  };
};

/** The collection with `pieces` in their order, each in its role's list. */
const collection = (
  pieces: ListedPiece[],
  unreadable: CollectedContext["unreadable"] = null,
): CollectedContext => {
  const text = pieces.filter((p) => p.role === "text");
  const context = pieces.filter((p) => p.role === "context");
  return {
    text,
    context,
    tallies: { text: tallyOf(text), context: tallyOf(context) },
    unreadable,
  };
};

const all = (shown: CollectedContext) => [...shown.text, ...shown.context];

/** The event's payload for `shown`: both tallies, never a text. */
const changed = (shown: CollectedContext) => ({
  text: shown.tallies.text,
  context: shown.tallies.context,
});

const MAIL = piece(
  "8c1f2a9b0d3e4f51",
  "Dear Ingrid,\nthe figures for March are attached.",
);
const CHAT = piece("2b7e0c4d9a1f3e62", "Lunch at noon?", {
  app_name: "Chat",
  window_title: "Ottokar Brennwald",
  taken_at_ms: AT + 60_000,
});
const NOTES = piece("f04a6b2c8e1d7395", "Buy oat milk", {
  app_name: "Notes",
  window_title: null,
  taken_at_ms: AT + 120_000,
});

/** What the backend holds: the list answers it, the removals change it. */
let held: CollectedContext = collection([]);

const hold = (next: CollectedContext) => {
  held = next;
  mockCommand("getCollectedContext", async () => held);
  mockCommand("removeCollectedPiece", async (id) => {
    const pieces = all(held).filter((p) => p.id !== id);
    held = collection(pieces, held.unreadable);
    return ok(held);
  });
  mockCommand("enableCollectedPiece", async (id) => {
    held = collection(
      all(held).map((p) => (p.id === id ? { ...p, disabled: false } : p)),
      held.unreadable,
    );
    return ok(held);
  });
  mockCommand("removeAllCollectedContext", async () => {
    held = collection([]);
    return ok(held);
  });
  mockCommand("clearCollectedRole", async (role) => {
    held = collection(
      all(held).filter((p) => p.role !== role),
      held.unreadable,
    );
    return ok(held);
  });
  // As `ContextCollection::place`: out of its place, then at `index` of
  // `role`'s pieces.
  mockCommand("placeCollectedPiece", async (id, role, index) => {
    const moved = all(held).find((p) => p.id === id);
    if (!moved) return err("no such piece");
    const rest = all(held).filter((p) => p.id !== id);
    const lists: Record<Role, ListedPiece[]> = {
      text: rest.filter((p) => p.role === "text"),
      context: rest.filter((p) => p.role === "context"),
    };
    lists[role].splice(Math.min(index, lists[role].length), 0, {
      ...moved,
      role,
    });
    held = collection([...lists.text, ...lists.context], held.unreadable);
    return ok(held);
  });
};

const renderGroup = async (shown: CollectedContext, addKeys?: string) => {
  hold(shown);
  // The page Post Process shows the group in the defaults' or a profile's
  // scope; "Add to Context" is the whole app's shortcut all the same.
  const result = await renderPage(<CollectedContextSettings />, {
    settings: settingsWith(
      addKeys === undefined
        ? {}
        : {
            app: {
              bindings: {
                ...appBindings(),
                add_collected_context: binding(
                  "add_collected_context",
                  addKeys,
                  { default_binding: "ctrl+shift+c" },
                ),
              },
            } as never,
          },
    ),
    scope: DEFAULTS_SCOPE,
  });
  return result;
};

const group = () =>
  document.querySelector("[data-collected-context]") as HTMLElement;
const rows = () =>
  Array.from(document.querySelectorAll<HTMLElement>("[data-piece]"));
const rowOf = (id: string) =>
  document.querySelector(`[data-piece="${id}"]`) as HTMLElement;
const opener = (id: string) =>
  rowOf(id).querySelector("[aria-expanded]") as HTMLButtonElement;
const removerOf = (id: string) =>
  rowOf(id).querySelector("[data-remove]") as HTMLButtonElement;
const wholeTextOf = (id: string) =>
  rowOf(id).querySelector("[data-whole-text]") as HTMLElement | null;
const removeAll = () => screen.queryByRole("button", { name: "Remove All" });
const focused = () => document.activeElement;

describe("what the group shows", () => {
  test("nothing collected: one sentence, no list and no Remove All", async () => {
    await renderGroup(collection([]));
    expect(screen.getByRole("heading", { name: TITLE })).toBeTruthy();
    expect(visibleText(group())).toContain(EMPTY);
    expectSameList(rows(), []);
    expectSame(removeAll(), null);
    // No tally: the sentence names pieces, but counts none.
    expect(visibleText(group())).not.toMatch(/\d piece/);
    expect(rawTextIn()).toEqual([]);
  });

  test("before the answer comes, nothing is claimed", async () => {
    mockCommand("getCollectedContext", () => new Promise(() => {}));
    await renderPage(<CollectedContextSettings />);
    expect(visibleText(group())).not.toContain(EMPTY);
    expectSameList(rows(), []);
  });

  test("one piece: its application, title, time, beginning and length", async () => {
    await renderGroup(collection([MAIL]));
    expect(rows()).toHaveLength(1);
    const row = visibleText(rowOf(MAIL.id));
    expect(row).toContain("Mail");
    expect(row).toContain("Re: the quarterly figures");
    expect(row).toContain("Dec 15, 2026");
    expect(row).toContain("9:30");
    // The beginning on one line: its line break is a space.
    expect(row).toContain("Dear Ingrid, the figures for March are attached.");
    expect(row).toContain("48 characters");
    expect(visibleText(group())).toContain("1 piece, 48 characters");
    expect(visibleText(group())).not.toContain(EMPTY);
    expectSame(wholeTextOf(MAIL.id), null);
    expect(rawTextIn()).toEqual([]);
  });

  test("in the collection's order, as the backend lists them", async () => {
    await renderGroup(collection([NOTES, CHAT, MAIL]));
    expect(rows().map((row) => row.dataset.piece)).toEqual([
      NOTES.id,
      CHAT.id,
      MAIL.id,
    ]);
    expect(visibleText(group())).toContain("3 pieces, 74 characters");
  });

  test("fifty pieces: fifty rows and their sum", async () => {
    const fifty = Array.from({ length: 50 }, (_, index) =>
      piece(`a${String(index).padStart(15, "0")}`, `Piece number ${index}`, {
        taken_at_ms: AT - index * 60_000,
      }),
    );
    await renderGroup(collection(fifty));
    expect(rows()).toHaveLength(50);
    const chars = fifty.reduce((sum, p) => sum + p.chars, 0);
    expect(chars).toBe(740);
    expect(visibleText(group())).toContain("50 pieces, 740 characters");
    expect(visibleText(rows()[49])).toContain("Piece number 49");
  });

  test("a large number is written as the language writes it", async () => {
    const long = piece("0a0b0c0d0e0f0102", "x".repeat(12_345));
    await renderGroup(collection([long]));
    expect(visibleText(group())).toContain("1 piece, 12,345 characters");
    await switchTestLanguage("de");
    await settle();
    expect(visibleText(group())).toContain("1 Baustein, 12.345 Zeichen");
  });

  test("a text of 200,000 characters renders within 300 ms, opened too", async () => {
    const huge = piece(
      "1234567890abcdef",
      `Start of a long text. ${"lorem ipsum dolor ".repeat(11_110)}`.slice(
        0,
        200_000,
      ),
    );
    expect(huge.chars).toBe(200_000);
    hold(collection([huge]));
    const started = performance.now();
    await renderPage(<CollectedContextSettings />);
    const rendered = performance.now() - started;
    console.log(`200,000 characters: rendered in ${rendered.toFixed(1)} ms`);
    expect(rendered).toBeLessThan(300);
    // The row's line holds the beginning only, not the whole text.
    const line = rowOf(huge.id).querySelector("[data-beginning]")!;
    expect(line.textContent!.length).toBeLessThan(400);
    expect(line.textContent).toStartWith("Start of a long text.");
    expect(visibleText(rowOf(huge.id))).toContain("200,000 characters");

    const opening = performance.now();
    await press(opener(huge.id));
    const opened = performance.now() - opening;
    console.log(`200,000 characters: opened in ${opened.toFixed(1)} ms`);
    expect(opened).toBeLessThan(300);
    expect(wholeTextOf(huge.id)!.textContent).toBe(huge.text);
  });

  test("a piece without application or title", async () => {
    const bare = piece("9f8e7d6c5b4a3921", "Bare words", {
      app_name: null,
      window_title: null,
    });
    await renderGroup(collection([bare]));
    const row = visibleText(rowOf(bare.id));
    expect(row).toContain(UNKNOWN_APP);
    expect(row).toContain("Bare words");
    expect(row).not.toContain("null");
    expectSame(rowOf(bare.id).querySelector("[data-window-title]"), null);
    expect(removerOf(bare.id).getAttribute("aria-label")).toContain(
      UNKNOWN_APP,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("a window title of 200 characters ends in an ellipsis, whole in its tooltip", async () => {
    const title = `${"Quarterly report draft, ".repeat(9)}end`.slice(0, 200);
    expect(title).toHaveLength(200);
    const long = piece("5a5b5c5d5e5f5051", "Short text", {
      window_title: title,
    });
    await renderGroup(collection([long]));
    const shown = rowOf(long.id).querySelector(
      "[data-window-title]",
    ) as HTMLElement;
    expect(shown.textContent).toBe(title);
    expect(shown.getAttribute("title")).toBe(title);
    // The line cuts with an ellipsis (`truncate`) and may shrink (`min-w-0`).
    expect(shown.className).toContain("truncate");
    expect(shown.className).toContain("min-w-0");
    // Its length and the remove button never shrink under it.
    expect(
      (rowOf(long.id).querySelector("[data-length]") as HTMLElement).className,
    ).toContain("shrink-0");
    expect(removerOf(long.id).className).toContain("shrink-0");
  });

  test("right to left: the texts are the language's and the sides logical", async () => {
    await switchTestLanguage("ar");
    await renderGroup(collection([MAIL, CHAT]));
    expect(rawTextIn()).toEqual([]);
    expect(visibleText(group())).not.toContain("Remove All");
    for (const element of group().querySelectorAll<HTMLElement>("*")) {
      // Only logical sides, which follow the direction.
      expect(element.className).not.toMatch(
        /\b(text-left|text-right|ml-|mr-|pl-|pr-|left-|right-)/,
      );
    }
  });

  test("a file that was set aside, and one that can't be opened, say so", async () => {
    await renderGroup(collection([], "set_aside"));
    expect(visibleText(group())).toContain(SET_ASIDE);
    expect(visibleText(group())).not.toContain(EMPTY);
    expect(removeAll()).toBeTruthy();
  });

  test("a file that can't be opened says so beside the pieces", async () => {
    await renderGroup(collection([MAIL], "blocked"));
    expect(visibleText(group())).toContain(BLOCKED);
    expect(rows()).toHaveLength(1);
  });
});

describe("disabled text", () => {
  const OFF = "Disabled";
  const offMail = { ...MAIL, role: "text" as const, disabled: true };
  const enablerOf = (id: string) =>
    rowOf(id).querySelector("[data-enable]") as HTMLButtonElement | null;

  test("stays in the list and says so in words, for a screen reader too", async () => {
    await renderGroup(collection([offMail, CHAT]));
    const row = rowOf(MAIL.id);
    expect(visibleText(row)).toContain(OFF);
    // The toggle's name, which a screen reader says, holds the word.
    expect(opener(MAIL.id).textContent).toContain(OFF);
    // A context piece and new text don't.
    expect(visibleText(rowOf(CHAT.id))).not.toContain(OFF);
    expectSame(enablerOf(CHAT.id), null);
    // The text's tally counts only what goes along: nothing here.
    const text = document.querySelector(
      '[data-collection="text"]',
    ) as HTMLElement;
    expect(visibleText(text)).not.toMatch(/\d piece/);
    expect(visibleText(text)).toContain("Clear Text");
    expect(rawTextIn()).toEqual([]);
  });

  test("new text says nothing of it and has nothing to switch on", async () => {
    await renderGroup(collection([{ ...MAIL, role: "text" }]));
    expect(visibleText(rowOf(MAIL.id))).not.toContain(OFF);
    expectSame(enablerOf(MAIL.id), null);
  });

  test("Enable switches it on: a button in the tab order, named for a screen reader", async () => {
    await renderGroup(collection([offMail, CHAT]));
    const enable = screen.getByRole("button", {
      name: new RegExp(`^Enable the piece from Mail, `),
    });
    expect(enable === enablerOf(MAIL.id)).toBe(true);
    expect(visibleText(enable)).toBe("Enable");
    expect(enable.tabIndex).toBe(0);
    await press(enable);
    expect(callsOf("enableCollectedPiece")).toEqual([[MAIL.id]]);
    expect(visibleText(rowOf(MAIL.id))).not.toContain(OFF);
    expectSame(enablerOf(MAIL.id), null);
    // The text's tally counts it again.
    const text = document.querySelector(
      '[data-collection="text"]',
    ) as HTMLElement;
    expect(visibleText(text)).toMatch(/1 piece/);
  });

  test("a switch on that fails keeps the row disabled and says so", async () => {
    await renderGroup(collection([offMail]));
    mockCommand("enableCollectedPiece", async () => err("disk full"));
    await press(enablerOf(MAIL.id) as HTMLButtonElement);
    expect(visibleText(rowOf(MAIL.id))).toContain(OFF);
    expect(raisedNotices().length).toBe(1);
  });

  test("in German", async () => {
    switchTestLanguage("de");
    await renderGroup(collection([offMail]));
    expect(visibleText(rowOf(MAIL.id))).toContain("Deaktiviert");
    expect(visibleText(enablerOf(MAIL.id) as HTMLElement)).toBe("Aktivieren");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("disabled context", () => {
  const HINT =
    "A disabled context piece no longer goes along with your dictations, until you enable it.";
  const offChat = { ...CHAT, disabled: true };
  const enablerOf = (id: string) =>
    rowOf(id).querySelector("[data-enable]") as HTMLButtonElement | null;
  const contextList = () =>
    document.querySelector('[data-collection="context"]') as HTMLElement;

  test("is shown as disabled text is, with its switch, and the list says what it means", async () => {
    await renderGroup(collection([offChat, NOTES]));
    expect(visibleText(rowOf(CHAT.id))).toContain("Disabled");
    expect(visibleText(rowOf(NOTES.id))).not.toContain("Disabled");
    expect(visibleText(contextList())).toContain(HINT);
    // Its tally counts only what goes along.
    expect(visibleText(contextList())).toMatch(/1 piece/);
    await press(enablerOf(CHAT.id) as HTMLButtonElement);
    expect(callsOf("enableCollectedPiece")).toEqual([[CHAT.id]]);
    expect(visibleText(contextList())).not.toContain(HINT);
    expect(visibleText(contextList())).toMatch(/2 pieces/);
    expect(rawTextIn()).toEqual([]);
  });

  test("without a disabled context piece the list says nothing of it", async () => {
    await renderGroup(
      collection([CHAT, { ...MAIL, role: "text" as const, disabled: true }]),
    );
    expect(visibleText(contextList())).not.toContain(HINT);
  });

  test("in German", async () => {
    switchTestLanguage("de");
    await renderGroup(collection([offChat]));
    expect(visibleText(contextList())).toContain(
      "Ein deaktivierter Baustein im Kontext geht nicht mehr mit deinen Diktaten mit, bis du ihn aktivierst.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("opening a row", () => {
  test("opens to the whole text and closes again", async () => {
    await renderGroup(collection([CHAT, MAIL]));
    const toggle = opener(MAIL.id);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    await press(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    const whole = wholeTextOf(MAIL.id)!;
    expect(isVisible(whole)).toBe(true);
    expect(whole.textContent).toBe(MAIL.text);
    expect(toggle.getAttribute("aria-controls")).toBe(whole.id);
    // At most 12 lines, scrolling inside, reachable by the keyboard.
    expect(whole.className).toContain("max-h-60");
    expect(whole.className).toContain("leading-5");
    expect(whole.className).toContain("overflow-y-auto");
    expect(whole.className).toContain("whitespace-pre-wrap");
    expect(whole.tabIndex).toBe(0);
    // Nothing was asked of the backend for it.
    expect(callsOf("getCollectedContext")).toHaveLength(1);
    // The other row stays closed.
    expectSame(wholeTextOf(CHAT.id), null);
    await press(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expectSame(wholeTextOf(MAIL.id), null);
  });

  test("Escape in an open row closes it and leaves the focus on its toggle", async () => {
    await renderGroup(collection([MAIL]));
    await press(opener(MAIL.id));
    const whole = wholeTextOf(MAIL.id)!;
    whole.focus();
    await act(async () => {
      fireEvent.keyDown(whole, { key: "Escape", code: "Escape" });
    });
    await settle();
    expectSame(wholeTextOf(MAIL.id), null);
    expectSame(focused(), opener(MAIL.id));
  });

  test("a row stays open while the collection changes elsewhere", async () => {
    await renderGroup(collection([CHAT, MAIL]));
    await press(opener(MAIL.id));
    // A piece added elsewhere, then another removed elsewhere.
    hold(collection([NOTES, CHAT, MAIL]));
    await act(async () => {
      emitEvent("collectedContextChanged", changed(held));
    });
    await settle();
    expect(rows().map((row) => row.dataset.piece)).toEqual([
      NOTES.id,
      CHAT.id,
      MAIL.id,
    ]);
    expect(wholeTextOf(MAIL.id)!.textContent).toBe(MAIL.text);
    hold(collection([NOTES, MAIL]));
    await act(async () => {
      emitEvent("collectedContextChanged", changed(held));
    });
    await settle();
    expect(rows().map((row) => row.dataset.piece)).toEqual([NOTES.id, MAIL.id]);
    expect(opener(MAIL.id).getAttribute("aria-expanded")).toBe("true");
    expect(visibleText(group())).toContain("2 pieces, 60 characters");
  });

  test("an event shows the first piece in an empty group without reopening", async () => {
    await renderGroup(collection([]));
    expect(visibleText(group())).toContain(EMPTY);
    hold(collection([CHAT]));
    await act(async () => {
      emitEvent("collectedContextChanged", changed(held));
    });
    await settle();
    expect(rows()).toHaveLength(1);
    expect(visibleText(group())).not.toContain(EMPTY);
  });
});

describe("removing one piece", () => {
  test("goes at once, without a question, and the focus moves to the next row", async () => {
    await renderGroup(collection([NOTES, CHAT, MAIL]));
    removerOf(CHAT.id).focus();
    await press(removerOf(CHAT.id));
    expect(callsOf("removeCollectedPiece")).toEqual([[CHAT.id]]);
    expectSame(rowOf(CHAT.id), null);
    expectSame(focused(), removerOf(MAIL.id));
    expect(visibleText(group())).toContain("2 pieces, 60 characters");
  });

  test("the open one goes, and the last row's removal moves the focus up", async () => {
    await renderGroup(collection([CHAT, MAIL]));
    await press(opener(MAIL.id));
    await press(removerOf(MAIL.id));
    expectSame(rowOf(MAIL.id), null);
    expectSame(document.querySelector("[data-whole-text]"), null);
    expectSame(focused(), removerOf(CHAT.id));
  });

  test("after the last piece the focus stays in the group, never at the page's top", async () => {
    await renderGroup(collection([CHAT]));
    await press(removerOf(CHAT.id));
    expect(visibleText(group())).toContain(EMPTY);
    expectNotSame(focused(), document.body);
    expect(group().contains(focused())).toBe(true);
  });

  test("a removal that fails keeps the row and says so", async () => {
    await renderGroup(collection([CHAT, MAIL]));
    mockCommand("removeCollectedPiece", async () =>
      err("the pieces can't be written: disk full"),
    );
    await press(removerOf(CHAT.id));
    expect(rowOf(CHAT.id)).toBeTruthy();
    expect(raisedNotices()).toEqual([
      "Pieces Not Removed | the pieces can't be written: disk full",
    ]);
  });
});

describe("Remove All", () => {
  const asks = async () => {
    await press(removeAll()!);
    return screen.getByRole("group", { name: "Remove All" });
  };

  test("asks first, saying how many pieces go, and Cancel keeps them", async () => {
    await renderGroup(collection([NOTES, CHAT, MAIL]));
    const question = await asks();
    expect(visibleText(question)).toContain("Remove all 3 pieces?");
    // The question's first button has the focus.
    expectSame(
      focused(),
      within(question).getByRole("button", { name: "Cancel" }),
    );
    await press(within(question).getByRole("button", { name: "Cancel" }));
    expect(callsOf("removeAllCollectedContext")).toEqual([]);
    expect(rows()).toHaveLength(3);
    expectSame(focused(), removeAll());
  });

  test("one piece is named as one", async () => {
    await renderGroup(collection([MAIL]));
    expect(visibleText(await asks())).toContain("Remove the 1 piece?");
  });

  test("Escape keeps them too", async () => {
    await renderGroup(collection([CHAT, MAIL]));
    const question = await asks();
    await act(async () => {
      fireEvent.keyDown(focused()!, { key: "Escape", code: "Escape" });
    });
    await settle();
    expectSame(screen.queryByRole("group", { name: "Remove All" }), null);
    expect(question.isConnected).toBe(false);
    expect(callsOf("removeAllCollectedContext")).toEqual([]);
    expect(rows()).toHaveLength(2);
    expectSame(focused(), removeAll());
  });

  test("its button removes them all, and the focus stays in the group", async () => {
    await renderGroup(collection([CHAT, MAIL]));
    await press(opener(MAIL.id));
    const question = await asks();
    await press(within(question).getByRole("button", { name: "Remove All" }));
    expect(callsOf("removeAllCollectedContext")).toHaveLength(1);
    expectSameList(rows(), []);
    expect(visibleText(group())).toContain(EMPTY);
    expectNotSame(focused(), document.body);
    expect(group().contains(focused())).toBe(true);
  });

  test("with a file set aside it names the file and deletes it", async () => {
    await renderGroup(collection([], "set_aside"));
    const question = await asks();
    expect(visibleText(question)).toContain(
      "Delete the file that couldn't be read?",
    );
    await press(within(question).getByRole("button", { name: "Remove All" }));
    expect(callsOf("removeAllCollectedContext")).toHaveLength(1);
    expect(visibleText(group())).not.toContain(SET_ASIDE);
    expect(visibleText(group())).toContain(EMPTY);
  });

  test("with pieces and a file that can't be opened it names both", async () => {
    await renderGroup(collection([CHAT, MAIL], "blocked"));
    expect(visibleText(await asks())).toContain(
      "Remove all 2 pieces? The file that couldn't be read goes too.",
    );
  });
});

describe("the sentence of an empty collection names the shortcut", () => {
  test("as it comes: ⌃⇧C", async () => {
    await renderGroup(collection([]));
    expect(visibleText(group())).toContain(EMPTY);
    expect(rawTextIn()).toEqual([]);
  });

  test("as the person set it", async () => {
    await renderGroup(collection([]), "alt+f12");
    expect(visibleText(group())).toContain(
      "Select text in any app and press ⌥F12 to add it as a piece.",
    );
    expect(visibleText(group())).not.toContain("⌃⇧C");
  });

  test("on Windows and Linux in their own way", async () => {
    setOsType("windows");
    await renderGroup(collection([]), "alt+shift+c");
    expect(visibleText(group())).toContain(
      "Select text in any app and press Alt+Shift+C to add it as a piece.",
    );
  });

  test("and says so when there is none", async () => {
    await renderGroup(collection([]), "");
    expect(visibleText(group())).toContain(EMPTY_WITHOUT_KEYS);
    expect(rawTextIn()).toEqual([]);
  });

  test("not while there are pieces", async () => {
    await renderGroup(collection([MAIL]));
    expect(visibleText(group())).not.toContain("⌃⇧C");
  });

  test("right to left, in Hebrew: the keys inside the sentence, no raw keys", async () => {
    await switchTestLanguage("he");
    await renderGroup(collection([]));
    const text = visibleText(group());
    expect(text).toContain("⌃⇧C");
    expect(text).not.toContain("No pieces yet");
    expect(rawTextIn()).toEqual([]);
    await renderGroup(collection([]), "");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the keyboard alone", () => {
  test("every control is a button in the tab order", async () => {
    await renderGroup(collection([CHAT, MAIL]));
    const controls = Array.from(
      group().querySelectorAll<HTMLElement>("button"),
    );
    // Per row a grip, a toggle, a move and a remove; Clear Context and
    // Remove All.
    expect(controls).toHaveLength(10);
    for (const control of controls) {
      expect(control.tabIndex).toBe(0);
      expect(control.getAttribute("type")).toBe("button");
      expect(
        control.getAttribute("aria-label") ?? control.textContent,
      ).toBeTruthy();
    }
  });
});

describe("where no selection can be read", () => {
  test("the group says so once at the top and explains no shortcut", async () => {
    mockCommand("getSelectionOnRequest", async () => false);
    setOsType("windows");
    await renderGroup(collection([]), "");
    const text = visibleText(group());
    expect(text.split(NOT_HERE)).toHaveLength(2);
    expect(text).not.toContain(EMPTY_WITHOUT_KEYS);
    expect(text).not.toContain("Select text in any app");
    expect(rawTextIn()).toEqual([]);
  });

  test("keys given by hand don't make it promise them", async () => {
    mockCommand("getSelectionOnRequest", async () => false);
    setOsType("windows");
    await renderGroup(collection([]), "f13");
    const text = visibleText(group());
    expect(text.split(NOT_HERE)).toHaveLength(2);
    expect(text).not.toContain("press F13");
  });

  test("pieces there are still show below it and can be removed", async () => {
    mockCommand("getSelectionOnRequest", async () => false);
    await renderGroup(collection([MAIL]));
    const text = visibleText(group());
    expect(text.indexOf(NOT_HERE)).toBe(0);
    expect(rows()).toHaveLength(1);
    expect(removeAll()).not.toBeNull();
  });

  test("where it can be read, it says nothing of the kind", async () => {
    await renderGroup(collection([]));
    expect(visibleText(group())).not.toContain(NOT_HERE);
    expect(visibleText(group())).toContain(EMPTY);
  });
});

// DanyWhere: the two collections, each a list of its own.
const LETTER = piece("7d3c1b0a9e8f6a52", "Thank you for the figures.", {
  app_name: "Mail",
  role: "text",
  taken_at_ms: AT + 180_000,
});
const ANSWER = piece("3e9a5f1c0b7d2c84", "See you at noon.", {
  app_name: "Chat",
  window_title: null,
  role: "text",
  taken_at_ms: AT + 240_000,
});

const listOf = (role: Role) =>
  document.querySelector(`[data-collection="${role}"]`) as HTMLElement;
const idsIn = (role: Role) =>
  Array.from(listOf(role).querySelectorAll<HTMLElement>("[data-piece]")).map(
    (row) => row.dataset.piece,
  );
const gripOf = (id: string) =>
  rowOf(id).querySelector("[data-grip]") as HTMLButtonElement;
const moverOf = (id: string) =>
  rowOf(id).querySelector("[data-move-other]") as HTMLButtonElement;
const clearOf = (role: Role) =>
  document.querySelector(`[data-clear="${role}"]`) as HTMLButtonElement | null;
const arrow = async (element: HTMLElement, key: "ArrowUp" | "ArrowDown") => {
  await act(async () => {
    fireEvent.keyDown(element, { key, code: key });
  });
  await settle();
};

describe("the two collections", () => {
  test("Text and Context each have their heading, list, tally and sentence", async () => {
    await renderGroup(collection([LETTER, MAIL, ANSWER, CHAT]));
    expect(screen.getByRole("heading", { name: "Text" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Context" })).toBeTruthy();
    expect(idsIn("text")).toEqual([LETTER.id, ANSWER.id]);
    expect(idsIn("context")).toEqual([MAIL.id, CHAT.id]);
    expect(visibleText(listOf("text"))).toContain("2 pieces, 42 characters");
    expect(visibleText(listOf("context"))).toContain("2 pieces, 62 characters");
    // Each list is named by its heading.
    const textList = listOf("text").querySelector("ul")!;
    expect(
      document.getElementById(textList.getAttribute("aria-labelledby")!)!
        .textContent,
    ).toBe("Text");
    expect(rawTextIn()).toEqual([]);
  });

  test("the group's info tells how a text piece goes, apart from the context", async () => {
    await renderGroup(collection([LETTER, MAIL]));
    const info = screen.getByRole("button", {
      name: "More information Pieces",
    });
    const said = (info.getAttribute("aria-describedby") ?? "")
      .split(" ")
      .map((id) => document.getElementById(id)?.textContent ?? "")
      .join(" ");
    expect(said).toContain(
      "A piece in the context goes along with your dictations until you remove it",
    );
    expect(said).toContain(
      "A piece in the text goes in once, with the next dictation, whichever shortcut ends it, post-processed or not.",
    );
  });

  test("a screen reader hears each piece's collection and place", async () => {
    await renderGroup(collection([LETTER, MAIL, ANSWER, CHAT]));
    expect(opener(ANSWER.id).textContent).toStartWith("Text, piece 2 of 2:");
    expect(opener(MAIL.id).textContent).toStartWith("Context, piece 1 of 2:");
    expect(gripOf(MAIL.id).getAttribute("aria-label")).toBe(
      "Move the piece from Mail: drag it, or use the up and down arrow keys",
    );
    expect(moverOf(MAIL.id).getAttribute("aria-label")).toStartWith(
      "Move to Text: Mail",
    );
    expect(moverOf(LETTER.id).getAttribute("aria-label")).toStartWith(
      "Move to Context: Mail",
    );
  });

  test("one text piece alone: no sentence of an empty collection, and Context says none", async () => {
    await renderGroup(collection([LETTER]));
    expect(visibleText(group())).not.toContain(EMPTY);
    expect(idsIn("text")).toEqual([LETTER.id]);
    expect(idsIn("context")).toEqual([]);
    expect(visibleText(listOf("context"))).toContain("No pieces.");
    expect(removeAll()).toBeTruthy();
  });

  test("Remove All with two context pieces and one text piece asks about 3 and removes 3", async () => {
    await renderGroup(collection([MAIL, LETTER, CHAT]));
    await press(removeAll()!);
    const question = screen.getByRole("group", { name: "Remove All" });
    expect(visibleText(question)).toContain("Remove all 3 pieces?");
    await press(within(question).getByRole("button", { name: "Remove All" }));
    expect(callsOf("removeAllCollectedContext")).toHaveLength(1);
    expectSameList(rows(), []);
  });

  test("its button moves a piece to the other collection's end, and the focus stays on it", async () => {
    await renderGroup(collection([LETTER, MAIL, CHAT]));
    await press(moverOf(LETTER.id));
    expect(callsOf("placeCollectedPiece")).toEqual([[LETTER.id, "context", 2]]);
    expect(idsIn("text")).toEqual([]);
    expect(idsIn("context")).toEqual([MAIL.id, CHAT.id, LETTER.id]);
    expectSame(focused(), moverOf(LETTER.id));
    expect(document.querySelector('[role="status"]')!.textContent).toBe(
      "Mail's piece is now piece 3 of 3 in Context.",
    );
    // And back to the text's end.
    await press(moverOf(LETTER.id));
    expect(callsOf("placeCollectedPiece")[1]).toEqual([LETTER.id, "text", 0]);
    expect(idsIn("text")).toEqual([LETTER.id]);
  });

  test("the arrow keys on the grip move it within its list and across, and the focus stays", async () => {
    await renderGroup(collection([LETTER, ANSWER, MAIL, CHAT]));
    gripOf(ANSWER.id).focus();
    await arrow(gripOf(ANSWER.id), "ArrowUp");
    expect(idsIn("text")).toEqual([ANSWER.id, LETTER.id]);
    expectSame(focused(), gripOf(ANSWER.id));
    // At the top of the text nothing is asked.
    await arrow(gripOf(ANSWER.id), "ArrowUp");
    expect(callsOf("placeCollectedPiece")).toHaveLength(1);
    // Past the text's end into the context's start.
    await arrow(gripOf(LETTER.id), "ArrowDown");
    expect(callsOf("placeCollectedPiece")[1]).toEqual([
      LETTER.id,
      "context",
      0,
    ]);
    expect(idsIn("context")).toEqual([LETTER.id, MAIL.id, CHAT.id]);
    expect(document.querySelector('[role="status"]')!.textContent).toBe(
      "Mail's piece is now piece 1 of 3 in Context.",
    );
    // And at the context's bottom nothing more.
    await arrow(gripOf(CHAT.id), "ArrowDown");
    expect(callsOf("placeCollectedPiece")).toHaveLength(2);
  });

  test("dragging a grip drops the piece where the pointer is let go, in either list", async () => {
    await renderGroup(collection([LETTER, MAIL, CHAT]));
    // happy-dom lays nothing out: each list and row gets a box here.
    const boxes = new Map<Element, DOMRect>([
      [listOf("text").querySelector("ul")!, new DOMRect(0, 0, 400, 40)],
      [listOf("context").querySelector("ul")!, new DOMRect(0, 100, 400, 80)],
      [rowOf(LETTER.id), new DOMRect(0, 0, 400, 40)],
      [rowOf(MAIL.id), new DOMRect(0, 100, 400, 40)],
      [rowOf(CHAT.id), new DOMRect(0, 140, 400, 40)],
    ]);
    const original = HTMLElement.prototype.getBoundingClientRect;
    const restore = replaceMethod(
      HTMLElement.prototype,
      "getBoundingClientRect",
      function (this: HTMLElement) {
        return boxes.get(this) ?? original.call(this);
      },
    );
    try {
      await act(async () => {
        fireEvent.pointerDown(gripOf(LETTER.id), { button: 0, pointerId: 1 });
      });
      await act(async () => {
        fireEvent.pointerMove(window, { clientY: 150 });
      });
      // The place it would land is shown before CHAT.
      expect(rowOf(CHAT.id).className).toContain("inset_0_2px_0_0");
      await act(async () => {
        fireEvent.pointerUp(window, {});
      });
      await settle();
    } finally {
      restore();
    }
    expect(callsOf("placeCollectedPiece")).toEqual([[LETTER.id, "context", 1]]);
    expect(idsIn("context")).toEqual([MAIL.id, LETTER.id, CHAT.id]);
  });

  test("Escape during a drag leaves the piece where it was", async () => {
    await renderGroup(collection([LETTER, MAIL]));
    await act(async () => {
      fireEvent.pointerDown(gripOf(LETTER.id), { button: 0, pointerId: 1 });
    });
    await act(async () => {
      fireEvent.pointerMove(window, { clientY: 500 });
    });
    await act(async () => {
      fireEvent.keyDown(window, { key: "Escape", code: "Escape" });
    });
    await act(async () => {
      fireEvent.pointerUp(window, {});
    });
    await settle();
    expect(callsOf("placeCollectedPiece")).toEqual([]);
  });

  test("Clear Text asks, naming the text and its count, and leaves the context", async () => {
    await renderGroup(collection([LETTER, MAIL, ANSWER]));
    await press(clearOf("text")!);
    const question = screen.getByRole("group", { name: "Clear Text" });
    expect(visibleText(question)).toContain("Remove 2 pieces from Text?");
    await press(within(question).getByRole("button", { name: "Clear Text" }));
    expect(callsOf("clearCollectedRole")).toEqual([["text"]]);
    expect(idsIn("text")).toEqual([]);
    expect(idsIn("context")).toEqual([MAIL.id]);
    // An empty collection offers no clearing.
    expectSame(clearOf("text"), null);
    expect(clearOf("context")).toBeTruthy();
  });

  test("Clear Context, cancelled, keeps everything and gives the focus back", async () => {
    await renderGroup(collection([LETTER, MAIL]));
    await press(clearOf("context")!);
    const question = screen.getByRole("group", { name: "Clear Context" });
    await press(within(question).getByRole("button", { name: "Cancel" }));
    expect(callsOf("clearCollectedRole")).toEqual([]);
    expectSame(focused(), clearOf("context"));
  });

  test("the tray's Look at It opens the piece", async () => {
    await renderGroup(collection([LETTER, MAIL]));
    await act(async () => {
      useCollectedPieceRequest.getState().request(MAIL.id);
    });
    await settle();
    expect(opener(MAIL.id).getAttribute("aria-expanded")).toBe("true");
    expect(wholeTextOf(MAIL.id)!.textContent).toBe(MAIL.text);
    expectSame(focused(), opener(MAIL.id));
    expect(useCollectedPieceRequest.getState().piece === null).toBe(true);
  });

  test("a profile's page leaves Look at It to the defaults' page", async () => {
    // The window shows a profile's Post Process when the tray asks; it
    // changes to the defaults' page, whose group takes the request.
    const WORK = "profile_1795300000001";
    hold(collection([LETTER, MAIL]));
    const profilePage = await renderPage(<CollectedContextSettings />, {
      settings: settingsWith({ profiles: [{ id: WORK, name: "Work" }] }),
      scope: { kind: "profile", id: WORK },
    });
    await act(async () => {
      useCollectedPieceRequest.getState().request(MAIL.id);
    });
    await settle();
    expect(useCollectedPieceRequest.getState().pending).toBe(true);
    expect(useCollectedPieceRequest.getState().piece === MAIL.id).toBe(true);
    expectSame(document.querySelector("[data-whole-text]"), null);
    profilePage.unmount();
    await renderGroup(collection([LETTER, MAIL]));
    await settle();
    expect(opener(MAIL.id).getAttribute("aria-expanded")).toBe("true");
    expect(useCollectedPieceRequest.getState().pending).toBe(false);
  });

  test("a move that fails says so and leaves the focus where it was", async () => {
    await renderGroup(collection([LETTER, MAIL]));
    // A browser takes the focus off a button that is disabled while the
    // move runs; happy-dom doesn't, so the answer does it here.
    mockCommand("placeCollectedPiece", async () => {
      (document.activeElement as HTMLElement | null)?.blur();
      return err("the pieces can't be written: disk full");
    });
    moverOf(LETTER.id).focus();
    await press(moverOf(LETTER.id));
    expect(raisedNotices()).toEqual([
      "Piece Not Moved | the pieces can't be written: disk full",
    ]);
    expect(idsIn("text")).toEqual([LETTER.id]);
    expectSame(focused(), moverOf(LETTER.id));
    // And with the keyboard on the grip.
    gripOf(LETTER.id).focus();
    await arrow(gripOf(LETTER.id), "ArrowDown");
    expectSame(focused(), gripOf(LETTER.id));
  });

  test("the tray's line of a collection brings the group into view, without a piece", async () => {
    await renderGroup(collection([LETTER, MAIL]));
    const scrolled: Element[] = [];
    const stopRecording = recordScrolls((element) => scrolled.push(element));
    try {
      await act(async () => {
        useCollectedPieceRequest.getState().request("");
      });
      await settle();
    } finally {
      stopRecording();
    }
    // Once, with the group's heading "Pieces" at its top.
    expect(scrolled.length).toBe(1);
    const heading = screen.getByRole("heading", { name: TITLE });
    expect(scrolled[0].contains(heading)).toBe(true);
    expect(scrolled[0].contains(group())).toBe(true);
    expectSame(focused(), group());
    expect(useCollectedPieceRequest.getState().pending).toBe(false);
    // No row opened.
    expectSame(document.querySelector("[data-whole-text]"), null);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderGroup(collection([LETTER, MAIL]));
    expect(screen.getByRole("heading", { name: "Text" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Kontext" })).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });

  test("right to left, in Hebrew: both lists, no raw keys", async () => {
    await switchTestLanguage("he");
    await renderGroup(collection([LETTER, MAIL]));
    expect(idsIn("text")).toEqual([LETTER.id]);
    expect(idsIn("context")).toEqual([MAIL.id]);
    expect(visibleText(group())).not.toContain("Context");
    expect(screen.getByRole("heading", { name: "הקשר" })).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });
});

describe("on Linux, which takes the primary selection", () => {
  const LINUX = "Under Wayland it can't tell which app";

  test("where it reads, the group says what it can't tell", async () => {
    setOsType("linux");
    await renderGroup(collection([]));
    expect(visibleText(group())).toContain(LINUX);
    expect(rawTextIn()).toEqual([]);
  });

  // A desktop session that offers no primary selection to read (GNOME
  // under Wayland): the session is named, not the system.
  test("where the session doesn't let it read, that is said and why", async () => {
    mockCommand("getSelectionOnRequest", async () => false);
    setOsType("linux");
    await renderGroup(collection([]));
    expect(visibleText(group())).toContain(
      "Adding pieces doesn't work in this desktop session: it doesn't let DanyWhere read the text you highlighted. That is so in GNOME under Wayland;",
    );
    expect(visibleText(group())).not.toContain(NOT_HERE);
    expect(visibleText(group())).not.toContain(LINUX);
    expect(rawTextIn()).toEqual([]);
  });

  test("on a Mac it isn't said", async () => {
    setOsType("macos");
    await renderGroup(collection([]));
    expect(visibleText(group())).not.toContain(LINUX);
  });
});
