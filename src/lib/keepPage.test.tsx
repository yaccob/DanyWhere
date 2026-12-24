// DanyWhere: a window keeps its page (`keepPage.ts`): a right click offers
// "Reload" nowhere, only the menu for text where there is text to edit or
// selected text, and the browser's keys and mouse buttons for loading anew,
// back and forward do nothing. What the webview would do shows in whether
// the event was prevented.
import { beforeEach, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { keepPage } from "./keepPage";

/** A document of its own: the listeners stay with it. */
let doc: Document;
const PAGE = `
  <p id="text">An entry</p>
  <div id="empty"></div>
  <button id="button"><span id="label">Delete</span></button>
  <a id="link" href="/manual/">Manual</a>
  <select id="select"><option>One</option></select>
  <textarea id="area">typed</textarea>
  <input id="input" type="text" value="typed" />
  <input id="search" type="search" />
  <input id="bare" />
  <input id="check" type="checkbox" />
  <input id="slider" type="range" />
  <input id="fixed" readonly value="https://example.com" />
  <input id="off" disabled value="gone" />
  <div contenteditable="true"><b id="rich">rich</b></div>
  <div contenteditable="false" id="plain">plain</div>
  <iframe id="frame"></iframe>`;

const open = (os: string, options?: { goesBack: boolean }) => {
  doc = document.implementation.createHTMLDocument("");
  doc.body.innerHTML = PAGE;
  keepPage(doc, os, options);
};
beforeEach(() => open("linux"));

const at = (id: string) => doc.getElementById(id) as HTMLElement;

/** Whether the webview still does its own thing with `event`. */
const goesOn = (target: EventTarget, event: Event): boolean =>
  target.dispatchEvent(event);
const menuOpens = (target: EventTarget, x = 0, y = 0): boolean =>
  goesOn(
    target,
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      button: 2,
      clientX: x,
      clientY: y,
    }),
  );
const keyWorks = (key: string, held: KeyboardEventInit = {}, id = "area") =>
  goesOn(
    at(id),
    new KeyboardEvent("keydown", {
      key,
      bubbles: true,
      cancelable: true,
      ...held,
    }),
  );
const mouseWorks = (type: string, button: number, id = "text") =>
  goesOn(
    at(id),
    new MouseEvent(type, { button, bubbles: true, cancelable: true }),
  );

/** "An entry" selected, shown at (10, 10) to (60, 24). */
const select = (collapsed = false) => {
  const box = new DOMRect(10, 10, 50, 14);
  doc.getSelection = () =>
    ({
      isCollapsed: collapsed,
      rangeCount: 1,
      getRangeAt: () => ({ getClientRects: () => [box] }),
    }) as unknown as Selection;
};

describe("a right click", () => {
  for (const id of [
    "text",
    "empty",
    "label",
    "link",
    "select",
    "check",
    "slider",
    "fixed",
    "off",
    "plain",
  ])
    test(`opens no menu on ${id}`, () => expect(menuOpens(at(id))).toBe(false));

  test("opens none on the page itself", () => {
    expect(menuOpens(doc.body)).toBe(false);
    expect(menuOpens(doc.documentElement)).toBe(false);
    expect(menuOpens(doc)).toBe(false);
  });

  for (const id of ["area", "input", "search", "bare", "rich"])
    test(`opens the menu for text in ${id}`, () =>
      expect(menuOpens(at(id))).toBe(true));

  test("opens the menu for text on selected text, and only on it", () => {
    select();
    expect(menuOpens(at("text"), 30, 15)).toBe(true);
    // The word itself may be what the event names.
    expect(menuOpens(at("text").firstChild!, 30, 15)).toBe(true);
    expect(menuOpens(at("text"), 200, 15)).toBe(false);
    expect(menuOpens(at("empty"), 30, 90)).toBe(false);
  });

  test("a cursor in a text is no selection", () => {
    select(true);
    expect(menuOpens(at("text"), 30, 15)).toBe(false);
  });

  test("copies from a field nobody can type in once all of it is selected", () => {
    const field = at("fixed") as HTMLInputElement;
    field.setSelectionRange(0, 5);
    expect(menuOpens(field)).toBe(false);
    field.select();
    expect(menuOpens(field)).toBe(true);
  });
});

describe("the browser's keys", () => {
  for (const os of ["linux", "windows", "macos"])
    test(`load nothing anew on ${os}, also from a text field`, () => {
      open(os);
      expect(keyWorks("F5")).toBe(false);
      expect(keyWorks("F5", { ctrlKey: true })).toBe(false);
      expect(keyWorks("F5", { shiftKey: true })).toBe(false);
      expect(keyWorks("r", { ctrlKey: true })).toBe(false);
      expect(keyWorks("R", { ctrlKey: true, shiftKey: true })).toBe(false);
      expect(keyWorks("r", { metaKey: true }, "button")).toBe(false);
      expect(keyWorks("BrowserRefresh")).toBe(false);
      // The key of R on a Russian and on a Dvorak keyboard.
      expect(keyWorks("к", { ctrlKey: true, code: "KeyR" })).toBe(false);
      expect(keyWorks("p", { ctrlKey: true, code: "KeyR" })).toBe(true);
    });

  test("leave the page on no system", () => {
    for (const os of ["linux", "windows"]) {
      open(os);
      expect(keyWorks("ArrowLeft", { altKey: true })).toBe(false);
      expect(keyWorks("ArrowRight", { altKey: true })).toBe(false);
      expect(keyWorks("BrowserBack")).toBe(false);
      expect(keyWorks("BrowserForward")).toBe(false);
    }
  });

  test("on macOS ⌥← goes a word back in a text", () => {
    open("macos");
    expect(keyWorks("ArrowLeft", { altKey: true })).toBe(true);
    expect(keyWorks("BrowserBack")).toBe(false);
  });

  test("every other key stays", () => {
    expect(keyWorks("r")).toBe(true);
    expect(keyWorks("ArrowLeft")).toBe(true);
    expect(keyWorks("ArrowLeft", { ctrlKey: true })).toBe(true);
    expect(keyWorks("ArrowDown", { altKey: true })).toBe(true);
    expect(keyWorks("c", { ctrlKey: true })).toBe(true);
    // AltGr is Ctrl+Alt on Windows.
    expect(keyWorks("r", { ctrlKey: true, altKey: true })).toBe(true);
  });

  test("are taken and nothing beside them, on each system", () => {
    // Keys that mean something in a text, a list or a shortcut's field, with
    // every way to hold the modifiers.
    const keys =
      "ArrowLeft ArrowRight ArrowUp ArrowDown Home End Backspace Delete " +
      "Enter Escape Tab a c f r v x z [ ] F1 F4 F5 F6";
    const modifiers = ["ctrlKey", "altKey", "shiftKey", "metaKey"];
    const taken = (os: string) => {
      open(os);
      return keys.split(" ").flatMap((key) =>
        Array.from({ length: 16 }, (_, held) =>
          modifiers.filter((_, bit) => held & (1 << bit)),
        )
          .filter(
            (held) =>
              !keyWorks(key, Object.fromEntries(held.map((m) => [m, true]))),
          )
          .map((held) => [...held.map((m) => m.slice(0, -3)), key].join("+")),
      );
    };
    const loads =
      "ctrl+r meta+r ctrl+shift+r shift+meta+r " +
      "F5 ctrl+F5 shift+F5 meta+F5 ctrl+shift+F5 ctrl+meta+F5 shift+meta+F5 " +
      "ctrl+shift+meta+F5";
    const goes =
      "alt+ArrowLeft alt+ArrowRight alt+shift+ArrowLeft alt+shift+ArrowRight";
    const list = (...presses: string[]) => presses.join(" ").split(" ").sort();
    // On macOS ⌥← and ⌥→ go a word on, with Shift they select it.
    expect(taken("macos").sort()).toEqual(list(loads));
    expect(taken("windows").sort()).toEqual(list(loads, goes));
    expect(taken("linux").sort()).toEqual(list(loads, goes));
  });

  test("still reach the page, which may record them", () => {
    const heard: string[] = [];
    doc.addEventListener("keydown", (event) => heard.push(event.key));
    keyWorks("F5");
    expect(heard).toEqual(["F5"]);
  });
});

test("the mouse's back and forward buttons do nothing, the others work", () => {
  for (const type of ["mousedown", "mouseup", "auxclick"]) {
    expect(mouseWorks(type, 3)).toBe(false);
    expect(mouseWorks(type, 4)).toBe(false);
    expect(mouseWorks(type, 0)).toBe(true);
    expect(mouseWorks(type, 1)).toBe(true);
  }
  // Over the manual, whose page before it is.
  expect(mouseWorks("mouseup", 3, "frame")).toBe(true);
});

test("the manual goes back to the page read before, and loads nothing anew", () => {
  open("windows", { goesBack: true });
  expect(keyWorks("ArrowLeft", { altKey: true })).toBe(true);
  expect(mouseWorks("mouseup", 3)).toBe(true);
  expect(keyWorks("F5")).toBe(false);
  expect(menuOpens(at("text"))).toBe(false);
});

test("every window's page is kept", () => {
  const root = `${import.meta.dir}/../..`;
  const pages = [
    ...readFileSync(`${root}/vite.config.ts`, "utf8").matchAll(
      /resolve\(__dirname, "([^"]+\.html)"\)/g,
    ),
  ].map(([, page]) => page);
  expect(pages.length).toBeGreaterThan(1);
  const without = pages.filter((page) => {
    const html = readFileSync(`${root}/${page}`, "utf8");
    const script = /<script type="module" src="([^"]+)"/.exec(html)![1];
    const file = script.startsWith("/")
      ? `${root}${script}`
      : `${root}/${page}/../${script}`;
    return !/^ *keepPage\(document, /m.test(readFileSync(file, "utf8"));
  });
  expect(without).toEqual([]);
});
