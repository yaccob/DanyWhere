// What "Find" on the page "Workflow" finds, held against a second, plainer
// search over every circle and box: which key a box has, in every way to
// write it, which circles it lies between and what it does, read from the
// picture and not from the text that is searched.
import { expect, setDefaultTimeout, test } from "bun:test";
import i18n from "i18next";
import type { WorkflowView } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import { SUPPORTED_LANGUAGES } from "@/test/i18n";
import { findEntries, narrowed, withKeys, type FindEntry } from "./findEntries";
import stored from "./testdata/views.json";

setDefaultTimeout(120_000);

const VIEWS = stored as unknown as Record<string, WorkflowView>;
/** A name with numbers in it that are no circle's. */
const PROMPT = "Glätten 2.1";
const FACTORY = [
  ["factory-macos", "macos"],
  ["factory-windows", "windows"],
  ["factory-linux", "linux"],
] as const;
const ALL = [
  ...FACTORY,
  ["users-keys", "macos"],
  ["users-keys", "linux"],
  ["file-0.10.0-defaults", "windows"],
] as const;

const drawnIn = async (
  name: string,
  os: OSType,
  lang: string,
  rename: Record<string, string> = {},
) => {
  let text = JSON.stringify(VIEWS[name]);
  for (const [from, to] of Object.entries(rename))
    text = text.split(`"${from}"`).join(`"${to}"`);
  const view = JSON.parse(text) as WorkflowView;
  const t = i18n.getFixedT(lang) as never;
  const drawn = await drawView(view, os, t, undefined, true);
  return { drawn, t, entries: findEntries(drawn, view, PROMPT, os, t) };
};
const ids = (entries: FindEntry[]) => entries.map(({ id }) => id).sort();

/** The keys of a combination, each by one name, without its side. */
const SAME: Record<string, string> = {
  control: "ctrl",
  option: "alt",
  command: "super",
  cmd: "super",
  return: "enter",
};
const partsOf = (keys: string) =>
  keys.split("+").map((part) => {
    const plain = part.replace(/_(left|right)$/, "");
    return SAME[plain] ?? plain;
  });
/** Every entry whose box moves by keys, or whose circle holds some, that
 * `fits` takes. */
const withPart = (drawn: Drawn, fits: (parts: string[]) => boolean) => [
  ...drawn.states
    .filter(({ held }) => held.some((keys) => fits(partsOf(keys))))
    .map(({ id }) => `circle-${id}`),
  ...drawn.boxes
    .filter((box) => !box.other)
    .filter((box) => fits(partsOf(box.key)))
    .map(({ k }) => `box-${k}`),
];
/** The boxes that say `text` of what they do. */
const doing = (drawn: Drawn, text: string) =>
  drawn.boxes
    .filter((box) =>
      (box.steps.length ? box.steps : [box.text])
        .join("\n")
        .toLowerCase()
        .includes(text.toLowerCase()),
    )
    .map(({ k }) => `box-${k}`);
/** The circles `box` is said to lead to: its own, and where letting go of
 * its key leads on from there, if that is all there is to do in it. */
const leadsTo = ({ boxes }: Drawn, box: DrawnBox): number[] => {
  // A key that does nothing there and stays leads nowhere.
  const leads = (one: DrawnBox) =>
    one.to !== one.from || one.actions.length > 0;
  const next = boxes.filter((one) => one.from === box.to && leads(one));
  const up =
    box.on !== "release" &&
    next.length === 1 &&
    next[0].on === "release" &&
    next[0].key === box.key;
  return [box.to ?? 0, ...(up ? [next[0].to ?? 0] : [])];
};
const either = (...lists: string[][]) => [...new Set(lists.flat())].sort();

test("a modifier is found by every name it has, on every system, and nothing that only holds its letters", async () => {
  const names: Record<string, string[]> = {
    ctrl: ["⌃", "Control", "ctrl", "CTRL", "Strg"],
    alt: ["⌥", "Option", "alt"],
    shift: ["⇧", "Umschalt", "shift"],
    super: [],
  };
  let found = 0;
  for (const [name, os] of ALL) {
    const { drawn, t, entries } = await drawnIn(name, os, "de");
    for (const [key, words] of Object.entries(names))
      for (const word of words) {
        const expected = either(
          withPart(drawn, (parts) => parts.includes(key)),
          // A step that sends keys shows them.
          doing(drawn, word).filter(() => /[⌃⌥⇧]/u.test(word)),
        );
        found += expected.length;
        expect([name, os, word, ids(narrowed(entries, word, t))]).toEqual([
          name,
          os,
          word,
          expected,
        ]);
      }
  }
  expect(found).toBeGreaterThan(500);
});

test("a whole combination is found however it is written, with its side, a mouse's button and Shift alone", async () => {
  const cases: [string, Partial<Record<OSType, string>>, string[]][] = [
    [
      "ctrl+space",
      {},
      ["⌃Leertaste", "⌃ Leertaste", "Strg+Leertaste", "strg + leertaste"],
    ],
    ["ctrl+space", {}, ["control+space", "ctrl+space", "⌃space"]],
    [
      "ctrl_right+space",
      {},
      ["strg rechts", "⌃ rechts", "ctrl_right+space", "rechts leertaste"],
    ],
    ["alt_left+return", {}, ["alt links", "option enter", "⌥ return", "⌥ ↩"]],
    ["shift_left", {}, ["umschalt links", "⇧ links", "shift_left"]],
    ["shift", {}, ["umschalt", "⇧", "shift"]],
    ["mousex1", {}, ["Maustaste 4", "mousex1"]],
    ["f1", {}, ["F1", "f1"]],
    ["ctrl+1", {}, ["⌃1", "strg+1", "ctrl+1"]],
    [
      "super+k",
      { macos: "⌘K", windows: "Win+K", linux: "Super+K" },
      ["super+k"],
    ],
    ["command+k", { macos: "cmd+k" }, []],
  ];
  for (const [name, os] of FACTORY)
    for (const [keys, here, words] of cases) {
      const main = name === "factory-linux" ? "ctrl+alt+space" : "ctrl+space";
      const { drawn, t, entries } = await drawnIn(name, os, "de", {
        [main]: keys,
        tab: "f12",
        // Linux' other factory key, which has some of the same.
        "ctrl+alt+shift+space": "f3",
      });
      const expected = withPart(
        drawn,
        (parts) => parts.join() === partsOf(keys).join(),
      ).sort();
      expect(expected.length).toBeGreaterThan(3);
      for (const word of [...words, ...(here[os] ? [here[os]] : [])])
        expect([os, word, ids(narrowed(entries, word, t))]).toEqual([
          os,
          word,
          expected,
        ]);
    }
});

test("a key an action presses is found however it is written, as a box's own key is", async () => {
  let found = 0;
  for (const os of ["macos", "linux"] as const)
    for (const lang of ["de", "en"]) {
      const { drawn, t, entries } = await drawnIn("users-keys", os, lang);
      const view = VIEWS["users-keys"];
      // The exits that press Enter, read from the file and not from the picture.
      const pressing = new Set(
        view.diagram.transitions
          .filter(({ steps }) =>
            steps.some(
              ({ action, key }) =>
                action === "send_key" &&
                partsOf((key ?? "").toLowerCase()).includes("enter"),
            ),
          )
          .flatMap(({ exit }) => (exit === null ? [] : [exit])),
      );
      const sending = drawn.boxes
        .filter(({ exits }) => exits?.some((exit) => pressing.has(exit)))
        .map(({ k }) => `box-${k}`);
      found += sending.length;
      const expected = either(
        withPart(drawn, (parts) => parts.includes("enter")),
        sending,
      );
      for (const word of ["return", "↩", "Enter"])
        expect([os, lang, word, ids(narrowed(entries, word, t))]).toEqual([
          os,
          lang,
          word,
          expected,
        ]);
    }
  expect(found).toBeGreaterThan(50);
});

test("Backspace, which Windows' keyboard library calls delete, isn't found as the Delete key", async () => {
  const { t, entries } = await drawnIn("factory-windows", "windows", "en", {
    tab: "delete",
  });
  expect(narrowed(entries, "backspace", t).length).toBeGreaterThan(3);
  expect(narrowed(entries, "delete", t)).toEqual([]);
});

test("a number is its circle first, then its boxes, then what leads there, and no other number", async () => {
  for (const [name, os] of ALL) {
    const { drawn, t, entries } = await drawnIn(name, os, "de");
    for (const { id, number } of drawn.states) {
      const own = drawn.boxes.filter((box) => box.from === number);
      const to = drawn.boxes.filter(
        (box) => box.from !== number && leadsTo(drawn, box).includes(number),
      );
      for (const typed of [
        `${number}`,
        `Zustand ${number}`,
        `zustand${number}`,
      ]) {
        const found = narrowed(entries, typed, t);
        const said = [name, typed];
        expect([...said, found[0]?.id]).toEqual([...said, `circle-${id}`]);
        // What says "Rest (0)" has no "state" in it.
        expect([...said, ids(found)]).toEqual([
          ...said,
          either(
            [`circle-${id}`],
            [...own, ...to].map(({ k }) => `box-${k}`),
          ),
        ]);
        expect(ids(found.slice(1, own.length + 1))).toEqual(
          own.map(({ k }) => `box-${k}`).sort(),
        );
      }
    }
  }
});

test("in every language a circle is found as it is called, with or without the space, and with the digits of one's keyboard", async () => {
  for (const { code } of SUPPORTED_LANGUAGES) {
    const name = "file-0.13.0-defaults";
    const { t, entries, drawn } = await drawnIn(name, "macos", code);
    for (const number of [1, 8, 20]) {
      const called = (t as (key: string, of: object) => string)(
        "settings.workflow.list.circleNumber",
        { n: number },
      );
      const count = drawn.boxes.filter(
        (box) => box.from === number || leadsTo(drawn, box).includes(number),
      ).length;
      for (const typed of [
        called,
        called.replace(/\s(?=\d)|(?<=\d\.)\s/u, ""),
        String(number).replace(/\d/g, (d) =>
          String.fromCodePoint(0x660 + Number(d)),
        ),
        String(number).replace(/\d/g, (d) =>
          String.fromCodePoint(0x966 + Number(d)),
        ),
      ]) {
        const found = narrowed(entries, typed, t);
        expect([code, typed, found[0]?.circle, found[0]?.at.kind]).toEqual([
          code,
          typed,
          number,
          "circle",
        ]);
        expect([code, typed, found.length]).toEqual([code, typed, count + 1]);
      }
    }
  }
});

test("a step and a prompt are found by any part of their names, a prompt's number only as it stands there", async () => {
  for (const [name, os] of ALL) {
    const { drawn, t, entries } = await drawnIn(name, os, "de");
    for (const step of ["einfügen", "EINFÜGEN", "verwerfen", "starten"])
      expect([name, step, ids(narrowed(entries, step, t))]).toEqual([
        name,
        step,
        either(doing(drawn, step)),
      ]);
    const taking = entries.filter(({ prompt }) => prompt?.includes(PROMPT));
    if (name !== "file-0.10.0-defaults")
      expect(taking.length).toBeGreaterThan(0);
    for (const typed of ["glätten", "2.1", "glätten 2.1"])
      expect(ids(narrowed(entries, typed, t))).toEqual(ids(taking));
    expect(narrowed(entries, "2.10", t)).toEqual([]);
  }
});

test("the keys pressed leave the boxes that one press of them moves, on either side where the press or the box names none", async () => {
  const BOX = ["ctrl+space", "ctrl_right+space", "shift", "mousex2", "f1"];
  const PRESSED = [
    ...BOX,
    "ctrl_left+space",
    "shift_right",
    "mousex1",
    "f12",
    "f2",
    "space",
    "ctrl+shift+space",
  ];
  const side = (keys: string) => /_(left|right)/.exec(keys)?.[1];
  for (const [name, os] of FACTORY)
    for (const keys of BOX) {
      const main = name === "factory-linux" ? "ctrl+alt+space" : "ctrl+space";
      const { drawn, entries } = await drawnIn(name, os, "en", {
        [main]: keys,
        tab: "f12",
      });
      for (const pressed of PRESSED) {
        const expected = drawn.boxes
          .filter((box) => !box.other)
          .filter((box) =>
            [box.key].some(
              (own) =>
                partsOf(own).join() === partsOf(pressed).join() &&
                (!side(own) || !side(pressed) || side(own) === side(pressed)),
            ),
          )
          .map(({ k }) => `box-${k}`)
          .sort();
        expect([keys, pressed, ids(withKeys(entries, pressed))]).toEqual([
          keys,
          pressed,
          expected,
        ]);
      }
    }
});
