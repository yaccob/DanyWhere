/**
 * DanyWhere: what a key does in words, from the one place that says which
 * press and release belong together (`landing.ts`): "tap Space", and for each
 * of the two moments what happens then.
 */
import type { EditableExit } from "@/bindings";
import {
  formatKeyCombination,
  spokenKeyCombination,
  type OSType,
} from "@/lib/utils/keyboard";
import type {
  DrawAction,
  Drawn,
  DrawnBox,
  Moves,
} from "@/lib/workflowDiagram/draw";
import { oneTapOf, type KeyWay } from "./landing";
import { inOneLine, OTHER_KEY, type T } from "@/lib/workflowDiagram/fromView";

const EVENTS: Record<string, string> = {
  press: "press",
  release: "release",
  time: "hold",
};

/** What moves at `box` as one event, a tap where its press and its release
 * are one, a key held where it is held to talk; `spoken`: the key in words, for a sentence. */
export const wayEvent = (
  { first, tap, talks }: Pick<KeyWay, "first" | "tap" | "talks">,
  os: OSType,
  t: T,
  spoken = false,
): string =>
  first.other
    ? first.event
    : t(
        `settings.workflow.drawing.${talks ? "hold" : tap ? "tap" : EVENTS[first.on]}`,
        {
          key: (spoken ? spokenKeyCombination : formatKeyCombination)(
            first.names,
            os,
            t,
          ),
        },
      );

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
  { on, keys }: Pick<EditableExit, "on" | "keys">,
  os: OSType,
  t: T,
): string =>
  on === "press" && keys === OTHER_KEY
    ? t("settings.workflow.drawing.otherKey")
    : t(`settings.workflow.drawing.${EVENTS[on]}`, {
        key: formatKeyCombination(keys ?? "", os, t),
      });

export const actionsInWords = (actions: readonly DrawAction[], t: T): string =>
  actions
    .map((action) => inOneLine(action, t))
    .join(t("settings.workflow.steps.separator"));

/** The moments at which `way` does something, each with what it does and,
 * where the key's release is part of it, when; those without an action are
 * left out. */
export const wayDoes = (
  { does, release }: KeyWay,
  t: T,
): { on: Moves; box: DrawnBox; when: string | null; what: string }[] =>
  does
    .filter(({ actions }) => actions.length > 0)
    .map(({ on, box, actions }) => ({
      on,
      box,
      when: release ? t(`settings.workflow.keys.on.${on}`) : null,
      what: actionsInWords(actions, t),
    }));
