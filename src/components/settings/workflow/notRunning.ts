/**
 * DanyWhere: the boxes that don't run where they stand in the picture, since
 * something is still missing (user, 2026-12-29: a branch that can't work isn't
 * run, and the editor says what it lacks and adds nothing by itself). Which do,
 * and what each lacks, the program says (`WorkflowView.not_running`); the page
 * only puts it into words, with the picture's numbers.
 */
import type { Lacks } from "@/bindings";
import type {
  Drawn,
  DrawnAt,
  DrawnBox,
  DrawnCircle,
} from "@/lib/workflowDiagram/draw";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { circleName, drawnName } from "./circleNames";
import {
  actionLacks,
  boxesLacking,
  neverHappens,
  recordingGoesOn,
  saysLack,
  type Around,
} from "./lackWords";
import { circleNumbered } from "./pictureWalk";

const N = "settings.workflow.notRunning";

/** One thing a box lacks. */
export interface Missing {
  /** What it is, as a sentence. */
  text: string;
  /** The box that is missing, where it is a release: at which circle, and of
   * which key. */
  release: { circle: DrawnCircle; keys: string } | null;
}

/** The circle of the picture where the release of `keys` is missing: of those
 * that show the state `circle` the one with a place for it. */
const lacksReleaseAt = (
  drawn: Drawn,
  circle: number,
  keys: string,
): DrawnCircle | undefined => {
  const there = drawn.states.filter(({ circles }) => circles.includes(circle));
  return (
    there.find(({ number }) =>
      drawn.missing.some(({ from, key }) => from === number && key === keys),
    ) ?? there[0]
  );
};

/** What `lack` is at each box that lacks it itself, as `says` has it: at `box`,
 * also where the picture shows none, or at the ones after it, which are named
 * then. */
const atItsBoxes = (
  lack: Lacks,
  box: DrawnBox,
  around: Around,
  says: (at: DrawnBox) => string,
): Missing[] => {
  const { drawn, t } = around;
  const boxes = boxesLacking(lack, box, around);
  return boxes.length === 0 || boxes.includes(box)
    ? [{ text: says(box), release: null }]
    : boxes.map((at) => ({
        text: t(`${N}.${saysLack(at, lack) ? "atBox" : "atBoxThisWay"}`, {
          box: t("settings.workflow.edit.boxIn", {
            event: at.event,
            circle: drawnName(at.from, drawn, t, "in"),
          }),
          why: says(at),
        }),
        release: null,
      }));
};

/** What `box` lacks, one for each key whose release is missing. */
export const missingOf = (box: DrawnBox, around: Around): Missing[] => {
  const { drawn, os, t } = around;
  const notCarriedOut = (at: DrawnBox): string =>
    t(`${N}.notCarriedOut`, { circle: drawnName(at.from, drawn, t, "in") });
  return (box.lacks ?? []).flatMap((lack): Missing[] => {
    switch (lack.kind) {
      case "release": {
        return lack.keys.flatMap((keys): Missing[] | Missing => {
          const key = formatKeyCombination(keys, os, t);
          const release = t("settings.workflow.drawing.release", { key });
          // Every key is up at rest, so no box belongs there.
          if (lack.state === 0)
            return atItsBoxes(lack, box, around, () =>
              t(`${N}.releaseAtRest`, { key, release }),
            );
          const at = lacksReleaseAt(drawn, lack.state, keys);
          return {
            text: t(`${N}.release`, {
              release,
              circle: at
                ? drawnName(at.number, drawn, t, "in")
                : circleName(lack.state, drawn, t, "in"),
            }),
            release: at ? { circle: at, keys } : null,
          };
        });
      }
      case "way-to-rest":
        return [
          {
            text: t(`${N}.wayToRest`, {
              circle: circleName(lack.state, drawn, t, "from"),
            }),
            release: null,
          },
        ];
      case "recording":
      case "step":
        return atItsBoxes(
          lack,
          box,
          around,
          (at) => actionLacks(lack, at, around) ?? notCarriedOut(at),
        );
      case "end-of-recording": {
        // Missing in the state it leaves, it is its own action.
        const own = circleNumbered(drawn, box.from)?.circles.includes(
          lack.state,
        );
        const text = own
          ? recordingGoesOn(box, around)
          : t(`${N}.noKeyEnds`, {
              circle: circleName(lack.state, drawn, t, "in"),
            });
        return [{ text, release: null }];
      }
      case "never-happens":
        return [{ text: neverHappens(box, around), release: null }];
      // What the program can't carry out there (`not-carried-out`), and any
      // reason this page has no words of its own for.
      default:
        return atItsBoxes(lack, box, around, notCarriedOut);
    }
  });
};

/** That `box` doesn't run yet and why; null for one that runs. */
export const notRunningSentence = (
  box: DrawnBox,
  around: Around,
): string | null => {
  const missing = missingOf(box, around);
  return missing.length === 0
    ? null
    : around.t(`${N}.says`, {
        why: missing.map(({ text }) => text).join(" "),
      });
};

/** The boxes that don't run for want of something in the state `circle` they
 * don't leave, and those that stopped by the change made there last: all but
 * those of the exits that didn't run `before` it. Those that lack the same stand
 * together. */
export const stoppedElsewhere = (
  circle: DrawnCircle,
  before: ReadonlySet<string> | null,
  around: Around,
): { boxes: DrawnBox[]; says: string }[] => {
  const isHere = (lack: Lacks, box: DrawnBox) =>
    "state" in lack && lack.state !== 0
      ? circle.circles.includes(lack.state)
      : boxesLacking(lack, box, around).some(
          ({ from }) => from === circle.number,
        );
  const found = new Map<string, DrawnBox[]>();
  for (const box of around.drawn.boxes) {
    if (box.from === circle.number || !box.lacks?.length) continue;
    const isNew = before && !box.exits.some((exit) => before.has(exit));
    if (!isNew && !box.lacks.some((lack) => isHere(lack, box))) continue;
    const says = notRunningSentence(box, around)!;
    found.set(says, [...(found.get(says) ?? []), box]);
  }
  return [...found].map(([says, boxes]) => ({ boxes, says }));
};

/** The triangle's width at a box, its middle on the frame's upper right corner:
 * it reaches no further into the box than the room beside its words. */
const SIGN = 16;

const signAtBox = ({ x, y, width }: DrawnAt): DrawnAt => ({
  x: x + width - SIGN / 2,
  y: y - SIGN / 2,
  width: SIGN,
  height: SIGN,
});

/** The triangle of each box that doesn't run, by its index. */
export const signsOf = (drawn: Drawn): (readonly [number, DrawnAt])[] =>
  drawn.boxes.flatMap(({ k, at, lacks }) =>
    lacks?.length ? [[k, signAtBox(at)] as const] : [],
  );
