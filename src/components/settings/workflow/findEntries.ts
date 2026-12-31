/**
 * DanyWhere: what "Find" on the page "Workflow" looks through
 * (`FindPart.tsx`): every circle and box of the picture in words, and which
 * of them what is typed or a key pressed leaves. Pure functions of what the
 * picture shows.
 */
import type { WorkflowView } from "@/bindings";
import { APP_BINDINGS } from "@/lib/appKeys";
import { samePress } from "@/lib/keyPress";
import { fold, wordsOf } from "@/lib/listFilter";
import { digitOf } from "@/lib/promptLibrary";
import {
  keyCombinationLabels,
  printedOn,
  MODIFIERS,
  spokenSymbols,
  type OSType,
} from "@/lib/utils/keyboard";
import {
  combosOf,
  type Drawn,
  type DrawnBox,
} from "@/lib/workflowDiagram/draw";
import { PRESSED_KEY, type T } from "@/lib/workflowDiagram/fromView";
import { drawnName } from "./circleNames";
import type { Chosen } from "./followPicture";
import { standSentence } from "./pictureSentence";
import { landingOf, landsIn } from "./landing";
import { boxesFrom } from "./pictureWalk";
import { actionsInWords, shownEvent } from "./wayWords";

export interface FindEntry {
  id: string;
  at: Chosen;
  /** Its circle's number: its own, or the one the box leaves. */
  circle: number;
  title: string;
  /** A box's title and what it does with their keys marked, as the list draws
   * them. */
  shown?: { title: string; does: string };
  /** What the box does, and below it the prompts it takes from the settings. */
  does?: string;
  prompt?: string;
  /** Where the box lies and leads. */
  place?: string;
  /** The name a person gave the circle, folded as `text` is. */
  name?: string;
  /** What is searched, folded. */
  text: string;
  /** The keys that lead to it: as the workflow and as its box names them. */
  keys: string[];
}

/** The keys of a box, for a press: one that moves with others held is found
 * by all of them and by itself, as the box shows it. */
const keysOf = (box: DrawnBox): string[] => (box.other ? [] : combosOf(box));

/** Another name of a key than the one it is stored by. */
const ALSO: Record<string, string> = {
  return: "enter",
  enter: "return",
  escape: "esc",
  esc: "escape",
  forwarddelete: "delete",
};

const SYMBOLS = /^[⌃⌥⇧⌘]+$/u;

const SYSTEMS: OSType[] = ["macos", "windows", "linux"];

/** The words for the modifiers of `keys` that somebody may type, each list
 * in the order its system writes them: every system's, since "⌃", "Control",
 * "Ctrl" and "Strg" are one key wherever the workflow is looked at. Only the
 * key of ⌘ and Windows goes by the name it has here. */
const modifierWords = (keys: string, os: OSType, t: T): string[][] => {
  const [here] = keyCombinationLabels("super", os, t);
  return SYSTEMS.flatMap((system) => {
    const [there] = keyCombinationLabels("super", system, t);
    const [own, english] = [t, undefined].map((words) =>
      keyCombinationLabels(keys, system, words).map((label) =>
        label.replace(there, here),
      ),
    );
    return [own, own.map((label) => spokenSymbols(label, t)), english];
  });
};

/** Every way to write `keys` that finds them. */
const spellings = (keys: string, os: OSType, t: T): string => {
  const parts = keys.toLowerCase().split("+").filter(Boolean);
  const modifies = (part: string) =>
    MODIFIERS.includes(part.replace(/_(left|right)$/, ""));
  const modifiers = parts.filter(modifies);
  const main = parts.filter((part) => !modifies(part)).join("+");
  const [label = ""] = main ? keyCombinationLabels(main, os, t) : [];
  // handy-keys calls Backspace "delete", which on Windows is another key.
  // Nor is a writing key the one it is stored as where another is printed on
  // it: "y" is stored for the key that says Z on a German keyboard.
  const elsewhere = printedOn(main) !== undefined;
  const stored = os === "windows" && main === "delete" ? "backspace" : main;
  const mains = [
    label,
    spokenSymbols(label, t),
    elsewhere ? "" : stored,
    ALSO[main] ?? "",
  ];
  if (main !== "delete")
    mains.push(...keyCombinationLabels(main, "macos", t).slice(0, 1));
  const all = modifiers.length
    ? [...modifierWords(modifiers.join("+"), os, t), modifiers]
    : [[]];
  if (os === "macos" && modifiers.length)
    all.push(modifiers.map((part) => part.replace(/^(command|super)/, "cmd")));
  const written = all.flatMap((words) =>
    (main ? mains.filter(Boolean) : [""]).flatMap((key) => {
      const whole = [...words, key].filter(Boolean);
      return SYMBOLS.test(words.join(""))
        ? [whole.join("+"), whole.join("")]
        : [whole.join("+")];
    }),
  );
  return [...new Set(written)].join(" ");
};

/** Every circle by its number, each with its boxes after it, from the top
 * down. `prompts`: what a post-processing step takes that names no prompt of its
 * own, the settings' active ones. */
export const findEntries = (
  drawn: Drawn,
  view: WorkflowView,
  prompts: string,
  os: OSType,
  t: T,
): FindEntry[] => {
  const circleName = (n: number | null) =>
    n ? drawnName(n, drawn, t) : t("settings.workflow.list.rest");
  const ofSettings = new Set(
    view.diagram.transitions.flatMap(({ exit, steps }) =>
      exit !== null &&
      steps.some(
        (step) =>
          step.action.startsWith("post_process") &&
          step.prompt_id === null &&
          // It has others of its own, which its lines name.
          !step.values?.some(
            ({ name }) => name === "post_process_prompt_order",
          ),
      )
        ? [exit]
        : [],
    ),
  );
  // The keys the actions of each exit press; the pressed key is the box's own.
  const pressing = new Map(
    view.diagram.transitions.map(({ exit, steps }) => [
      exit,
      steps.flatMap(({ action, key }) =>
        action === "send_key" && key && key !== PRESSED_KEY ? [key] : [],
      ),
    ]),
  );
  const pressedBy = (box: DrawnBox) => [
    ...new Set((box.exits ?? []).flatMap((exit) => pressing.get(exit) ?? [])),
  ];
  // A large workflow has many boxes and few keys.
  const known = new Map<string, string>();
  const spelled = (keys: string): string => {
    const text = known.get(keys) ?? spellings(keys, os, t);
    known.set(keys, text);
    return text;
  };
  return drawn.states.flatMap((state) => {
    const at: Chosen = { kind: "circle", id: state.id };
    const title = standSentence(drawn, at, os, t);
    const own = boxesFrom(drawn, state.number);
    // How many boxes it has is no number one looks for.
    const count = t("settings.workflow.stand.boxes", { count: own.length });
    const circle: FindEntry = {
      id: `circle-${state.id}`,
      at,
      circle: state.number,
      title,
      name: state.name && compared(state.name),
      text: searched(
        title.replace(count, ""),
        // Rest is circle 0, which its name doesn't say.
        state.number
          ? ""
          : t("settings.workflow.list.circleNumber", { n: state.number }),
        ...[...state.held, ...(state.oneOf ?? []).flat()].map(spelled),
      ),
      keys: [],
    };
    const boxes = own.map((box): FindEntry => {
      const titled = (event: string) =>
        box.muted ? `${event} ${t("settings.workflow.list.notHere")}` : event;
      const doing = (marks: boolean) =>
        actionsInWords(box.actions, t, marks) ||
        t("settings.workflow.list.nothing");
      const title = titled(box.event);
      const does = doing(false);
      const taken =
        prompts && box.exits.some((exit) => ofSettings.has(exit))
          ? t("settings.workflow.box.ownValue", {
              name: t("settings.workflow.box.prompt"),
              value: prompts,
            })
          : undefined;
      const place = `${circleName(box.from)} → ${landsIn(landingOf(drawn, box), drawn, t, circleName)}`;
      return {
        id: `box-${box.k}`,
        at: { kind: "box", k: box.k },
        circle: state.number,
        title,
        shown: {
          title: titled(shownEvent(box, t)),
          does: doing(true),
        },
        does,
        prompt: taken,
        place,
        text: searched(
          title,
          ...keysOf(box).map(spelled),
          ...pressedBy(box).map(spelled),
          does,
          taken ?? "",
          place,
        ),
        keys: keysOf(box),
      };
    });
    return [circle, ...boxes];
  });
};

const DIGIT = /\p{Nd}/gu;
/** `text` as it is compared, its digits those of a circle's number, whatever
 * keyboard typed them. */
const compared = (text: string): string =>
  fold(text).replace(DIGIT, (digit) => String(digitOf(digit) ?? digit));
const searched = (...parts: string[]): string => compared(parts.join(" "));

const NUMBER = /^\d+$/;
/** What of a word mustn't go on beyond the one typed. */
const WHOLE = { before: /[\p{L}\p{M}\p{N}]$/u, after: /^[\p{L}\p{N}]/u };

/** Whether `word` stands in `text`: a number only whole, so that "1" is
 * neither circle 12 nor F1 nor in "2.1", nor "F1" in F12, and `whole` words
 * only as such. */
const holds = (text: string, word: string, whole: boolean): boolean => {
  const number = NUMBER.test(word);
  for (let at = text.indexOf(word); at >= 0; at = text.indexOf(word, at + 1)) {
    const before = text.slice(Math.max(0, at - 2), at);
    const after = text.slice(at + word.length, at + word.length + 2);
    if (/^\d/.test(word) && /\d$/.test(before)) continue;
    if (/\d$/.test(word) && /^\d/.test(after)) continue;
    if (number && (/\d[.,]$/.test(before) || /^[.,]\d/.test(after))) continue;
    if (
      (number || whole) &&
      (WHOLE.before.test(before) || WHOLE.after.test(after))
    )
      continue;
    return true;
  }
  return false;
};

/** The names of the modifiers, which stand for a key only as whole words:
 * "alt" isn't in "gehalten". */
const modifierNames = (t: T): Set<string> =>
  new Set(
    [
      ...MODIFIERS,
      ...SYSTEMS.flatMap((system) =>
        ["ctrl", "alt", "shift", "super"].flatMap((key) =>
          keyCombinationLabels(key, system, t).map((one) =>
            spokenSymbols(one, t),
          ),
        ),
      ),
    ].map(compared),
  );

/** The entries what is typed leaves: each word stands somewhere in them. A
 * circle asked for by its number or its name, with or without the word for
 * it, goes first, then its boxes. */
export const narrowed = (
  entries: FindEntry[],
  typed: string,
  t: T,
): FindEntry[] => {
  const named = wordsOf(
    t("settings.workflow.list.circleNumber", { n: "" }),
  ).filter((word) => /\p{L}/u.test(word));
  // A circle's number may stand right at the word for it ("Kreis7"), or have
  // the point some languages put after it ("7. kör").
  const words = wordsOf(typed)
    .map(compared)
    .flatMap((word) => {
      const [, before, number, after] =
        /^([\p{L}\p{M}]*)(\d+)\.?([\p{L}\p{M}]*)$/u.exec(word) ?? [];
      const around = [before, after].filter(Boolean);
      return number && around.every((one) => named.includes(one))
        ? [...around, number]
        : [word];
    });
  if (!words.length) return entries;
  const modifiers = modifierNames(t);
  const found = entries.filter(({ text }) =>
    words.every((word) => holds(text, word, modifiers.has(word))),
  );
  const isWord = (word: string) =>
    !NUMBER.test(word) && named.some((name) => name.startsWith(word));
  const numbers = words.filter((word) => NUMBER.test(word));
  const own = words.filter((word) => !isWord(word));
  const asked = new Set(
    numbers.length === 1 && own.length === 1
      ? [Number(numbers[0])]
      : found
          .filter(
            ({ name, circle }) =>
              name !== undefined &&
              (own.length ? own : words).every(
                (word) =>
                  holds(name, word, false) ||
                  // As the page writes both: "circle 3 · Letters".
                  word === String(circle) ||
                  !/[\p{L}\p{N}]/u.test(word),
              ),
          )
          .map(({ circle }) => circle),
  );
  const far = (one: FindEntry) =>
    !asked.has(one.circle) ? 2 : one.at.kind === "circle" ? 0 : 1;
  // `sort` keeps the order of what is as far.
  return [...found].sort((a, b) => far(a) - far(b));
};

/** The boxes `keys` move. */
export const withKeys = (entries: FindEntry[], keys: string): FindEntry[] =>
  entries.filter((one) => one.keys.some((own) => samePress(own, keys)));

/** The shortcuts of the whole app `keys` are, by their ids. */
export const appKeysOn = (
  keys: string,
  bindings:
    | Partial<Record<string, { current_binding?: string | null }>>
    | null
    | undefined,
): string[] =>
  APP_BINDINGS.filter((id) => {
    const own = bindings?.[id]?.current_binding?.trim();
    return !!own && samePress(own, keys);
  });
