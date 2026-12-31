/**
 * DanyWhere: what a key does in words, from the one place that says which
 * press and release belong together (`landing.ts`): "tap Space", and for each
 * of the two moments what happens then.
 */
import type { EditableExit } from "@/bindings";
import { either, marked } from "@/lib/keyedText";
import { keysOfExit } from "@/lib/keyPress";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import {
  combosOf,
  type DrawAction,
  type Drawn,
  type DrawnBox,
} from "@/lib/workflowDiagram/draw";
import { oneTapOf, type KeyWay } from "./landing";
import { inOneLine, OTHER_KEY, type T } from "@/lib/workflowDiagram/fromView";

const EVENTS: Record<string, string> = {
  press: "press",
  release: "release",
  time: "hold",
  tap: "tap",
};

/** How an event writes its key: as the system names it, in words
 * (`spokenKeyCombination`), or marked, to be drawn as caps (`marked`). */
type Naming = typeof formatKeyCombination | typeof marked;

/** `keys`, any of which is meant, written so. */
const keyWords = (keys: readonly string[], os: OSType, t: T, named: Naming) =>
  named === marked
    ? marked(keys)
    : either(keys.map((one) => named(one, os, t)));

/** What moves at `first` as one event, a tap where its press and its release
 * are one. */
export const wayEvent = (
  { first, tap }: { first: DrawnBox; tap?: boolean },
  os: OSType,
  t: T,
  named: Naming = formatKeyCombination,
): string =>
  first.other && named !== marked
    ? first.event
    : t(`settings.workflow.drawing.${tap ? "tap" : EVENTS[first.on]}`, {
        key: keyWords(combosOf(first), os, t, named),
      });

/** What moves at `box` as its field names it: the tap it is a half of, where
 * that is one tap alone. */
export const boxEvent = (
  drawn: Drawn,
  box: DrawnBox,
  os: OSType,
  t: T,
): string => {
  const tap = oneTapOf(drawn, box);
  return tap ? wayEvent(tap, os, t) : box.event;
};
/** The event of an exit that no box of the picture stands for. */
export const exitEvent = (
  exit: Pick<EditableExit, "on" | "keys" | "more_keys">,
  os: OSType,
  t: T,
  named: Naming = formatKeyCombination,
): string =>
  exit.on === "press" && exit.keys === OTHER_KEY && named !== marked
    ? t("settings.workflow.drawing.otherKey")
    : t(`settings.workflow.drawing.${EVENTS[exit.on]}`, {
        key: keyWords(keysOfExit(exit), os, t, named),
      });

/** What moves at `first`, its key marked, as the lists draw it. */
export const shownEvent = (first: DrawnBox, t: T): string =>
  wayEvent({ first }, "unknown", t, marked);

/** The actions on one line; `marks`: as `inOneLine` has them. */
export const actionsInWords = (
  actions: readonly DrawAction[],
  t: T,
  marks = false,
): string =>
  actions
    .map((action) => inOneLine(action, t, marks))
    .join(t("settings.workflow.steps.separator"));

/** The moments at which `way` does something, each with what it does and,
 * where the key's release is part of it, when; those without an action are
 * left out; `shown`: the same with its keys marked. */
export const wayDoes = ({ does, release }: KeyWay, t: T) =>
  does
    .filter(({ actions }) => actions.length > 0)
    .map(({ on, box, actions }) => ({
      on,
      box,
      when: release ? t(`settings.workflow.keys.on.${on}`) : null,
      what: actionsInWords(actions, t),
      shown: actionsInWords(actions, t, true),
    }));
