// What a box says of a key, in every language: beside the caps of its event
// stands once what happens to them; an action that presses a key says so in the
// words the page has for it, and the caps follow right behind them, wherever
// the language puts a key in its sentences.
// Run with: bun src/lib/workflowDiagram/keysInActions.test.ts
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import {
  editedBy,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "@/components/settings/workflow/testdata/pretendCore";
import type { WorkflowEdit } from "@/components/settings/workflow/workflowEdits";
import type { Drawn } from "./draw";
import { drawView } from "./drawView";

const LOCALES = join(import.meta.dir, "../../i18n/locales");
const languages = readdirSync(LOCALES).filter((name) => !name.includes("."));
assert.ok(languages.length >= 28);
await i18next.init({
  lng: "en",
  interpolation: { escapeValue: false },
  resources: Object.fromEntries(
    languages.map((language) => [
      language,
      {
        translation: JSON.parse(
          readFileSync(join(LOCALES, language, "translation.json"), "utf8"),
        ),
      },
    ]),
  ),
});

const END = [{ do: "stop_recording" }, { do: "insert" }];
const ways: [number, string, string, number, object[]][] = [
  [0, "press", "f9", 1, [{ do: "start_recording" }]],
  [1, "time", "f9", 2, []],
  [2, "release", "f9", 0, [...END, { do: "send_key", key: "pressed" }]],
  [1, "release", "f9", 3, []],
  [3, "press", "f8", 0, [...END, { do: "send_key", key: "Shift+Enter" }]],
  [3, "press", "other", 0, END],
];
const made = editedBy(NOTHING_YET, {
  op: "several",
  edits: ways.map(
    ([from, on, keys, to, steps]): WorkflowEdit => ({
      op: "add_exit",
      from: { circle: from },
      on,
      keys,
      to: { circle: to },
      steps: steps as never,
      like: null,
    }),
  ),
}) as Pretended;
const view = viewOf(made);
/** F7 tapped at rest, as the compact picture has it. */
const tapped = viewOf(
  editedBy(NOTHING_YET, {
    op: "several",
    edits: [
      [0, "press", "f7", 1, []],
      [1, "release", "f7", 0, [{ do: "start_recording" }]],
    ].map(([from, on, keys, to, steps]) => ({
      op: "add_exit",
      from: { circle: from },
      on,
      keys,
      to: { circle: to },
      steps,
      like: null,
    })) as WorkflowEdit[],
  }) as Pretended,
);

interface Piece {
  y: number;
  x: number;
  /** Where it ends: known of a cap, and of words written to a length. */
  end: number | null;
  text: string;
  cap: boolean;
}
/** What stands in the box of `event`, in the order it is drawn. */
const piecesOf = ({ svg, boxes }: Drawn, key: string, on: string): Piece[] => {
  // Of several the one furthest on, which does something.
  const { k } = boxes.filter((box) => box.key === key && box.on === on).pop()!;
  const box = new RegExp(`<g data-box="${k}"[^]*?</g>(?=\n<|\n</svg>)`).exec(
    svg.replace(/<g data-clock[^]*?<\/g>/g, ""),
  )![0];
  const all =
    /(?:<rect data-cap[^>]* x="([\d.]+)"[^>]* width="([\d.]+)"[^>]*>\s*(?:<path data-cap[^>]*>\s*)?)?<text x="([\d.]+)" y="([\d.]+)"([^>]*)>([^<]*)</g;
  return [...box.matchAll(all)].map(([, x, width, at, y, rest, text]) => {
    const length = /textLength="([\d.]+)"/.exec(rest)?.[1];
    const begins = Number(x ?? at);
    const long = width ?? length;
    return {
      y: Number(y),
      x: begins,
      end: long === undefined ? null : begins + Number(long),
      text,
      cap: x !== undefined,
    };
  });
};
const NEAR = 8;

for (const language of languages) {
  const t = i18next.getFixedT(language);
  const w = (key: string) => t(`settings.workflow.${key}`);
  const drawn = await drawView(view, "macos", t, undefined, true);
  const compact = await drawView(
    tapped,
    "macos",
    t,
    undefined,
    true,
    undefined,
    [],
    true,
  );
  // What happens to the key, once, right behind its caps.
  for (const [picture, key, on, word] of [
    [drawn, "f9", "press", w("edit.events.press")],
    [drawn, "f9", "release", w("edit.events.release")],
    [drawn, "f9", "time", w("possible.events.time")],
    [drawn, "other", "press", w("edit.events.press")],
    [compact, "f7", "tap", w("possible.events.tap")],
  ] as const) {
    const pieces = piecesOf(picture, key, on);
    const at = pieces.findIndex(({ cap }) => !cap);
    assert.equal(pieces[at].text, word, `${language}: ${on} ${key}`);
    assert.equal(pieces.filter(({ text }) => text === word).length, 1);
    assert.ok(at > 0 && pieces[at - 1].cap);
    // The clock of a hold time stands between.
    const gap = pieces[at].x - pieces[at - 1].end!;
    assert.ok(gap > 0 && gap <= (on === "time" ? 4 * NEAR : NEAR));
  }
  // What an action does with a key, and the caps right behind the words.
  for (const [key, action, caps] of [
    ["f9", "send_pressed_key", ["F9"]],
    ["f8", "send_key", ["⇧", "↩"]],
  ] as const) {
    const pieces = piecesOf(drawn, key, key === "f9" ? "release" : "press");
    const name = w(`box.actions.${action}`);
    const at = pieces.findIndex(({ text }) => text.includes(name));
    assert.ok(at >= 0, `${language}: "${name}"`);
    const line = pieces.slice(at + 1, at + 1 + caps.length);
    assert.deepEqual(
      line.map(({ text, cap }) => [text, cap]),
      caps.map((text) => [text, true]),
    );
    const gap = line[0].x - pieces[at].end!;
    assert.ok(gap > 0 && gap <= NEAR, `${language}: ${gap} before the cap`);
  }
}

console.log(`keys in actions, ${languages.length} languages: ok`);
process.exit(0);
