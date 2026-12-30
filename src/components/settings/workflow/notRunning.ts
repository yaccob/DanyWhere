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
import type { T } from "@/lib/workflowDiagram/fromView";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { actionInWords } from "./cannotWords";
import { circleName, drawnName } from "./circleNames";

const N = "settings.workflow.notRunning";

interface Around {
  drawn: Drawn;
  os: OSType;
  t: T;
}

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

/** What `lacks` names, one for each key whose release is missing. */
export const missingOf = (
  lacks: readonly Lacks[] | undefined,
  { drawn, os, t }: Around,
): Missing[] =>
  (lacks ?? []).flatMap((lack): Missing[] => {
    switch (lack.kind) {
      case "release": {
        return lack.keys.map((keys) => {
          const at = lacksReleaseAt(drawn, lack.state, keys);
          return {
            text: t(`${N}.release`, {
              release: t("settings.workflow.drawing.release", {
                key: formatKeyCombination(keys, os, t),
              }),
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
        return [
          {
            text: t(`${N}.recording`, {
              action: actionInWords(String(lack.action), "idle", t),
            }),
            release: null,
          },
        ];
      case "end-of-recording":
        return [{ text: t(`${N}.endOfRecording`), release: null }];
      case "never-happens":
        return [{ text: t(`${N}.neverHappens`), release: null }];
    }
  });

/** That `box` doesn't run yet and why; null for one that runs. */
export const notRunningSentence = (
  box: Pick<DrawnBox, "lacks">,
  around: Around,
): string | null => {
  const missing = missingOf(box.lacks, around);
  return missing.length === 0
    ? null
    : around.t(`${N}.says`, {
        why: missing.map(({ text }) => text).join(" "),
      });
};

/** The triangle's width at a box, its middle on the frame's upper right corner:
 * it reaches no further into the box than the room beside its words. */
const SIGN = 16;

export const signAtBox = ({ x, y, width }: DrawnAt): DrawnAt => ({
  x: x + width - SIGN / 2,
  y: y - SIGN / 2,
  width: SIGN,
  height: SIGN,
});
