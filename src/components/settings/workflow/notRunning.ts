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
import type { CirclePhase } from "./circleFacts";
import { circleName, drawnName, exitName } from "./circleNames";
import {
  actionLacks,
  neverHappens,
  recordingGoesOn,
  type Around,
} from "./lackWords";
import { entriesOf } from "./landing";
import { phaseAt } from "./pictureWalk";
import { stepsOf } from "./stepsOfExit";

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

/** `circle` where the picture draws it, else the one its key is pressed in: a tap
 * leaves out the state in between. */
const drawnFor = (circle: number, { drawn, editing }: Around): number =>
  drawn.states.some(({ circles }) => circles.includes(circle))
    ? circle
    : (editing.exits.find(({ to }) => to === circle)?.from ?? circle);

/** The box that `exit` is drawn as: `box`, where it is one of its own, and of
 * several the one that doesn't run. None for a command from outside. */
const boxOf = (
  exit: string,
  box: DrawnBox,
  { boxes }: Drawn,
): DrawnBox | undefined => {
  if (box.exits.includes(exit)) return box;
  const all = boxes.filter(({ exits }) => exits.includes(exit));
  return all.find(({ lacks }) => lacks?.length) ?? all[0];
};

/** What `says` has of `exit` in the state it leaves; it is named where it isn't
 * `box`. */
const atItsBox = (
  exit: string,
  box: DrawnBox,
  { drawn, editing, os, t }: Around,
  says: (circle: string, runs: CirclePhase) => string,
): Missing => {
  const own = editing.exits.find(({ id }) => id === exit);
  const at = boxOf(exit, box, drawn) ?? (own ? null : box);
  const circle = at
    ? drawnName(at.from, drawn, t, "in")
    : circleName(own!.from, drawn, t, "in");
  const why = says(circle, phaseAt(drawn, (at ?? box).from));
  if (at === box) return { text: why, release: null };
  const text = t(`${N}.${at?.lacks?.length ? "atBox" : "atBoxThisWay"}`, {
    box: at
      ? t("settings.workflow.edit.boxIn", { event: at.event, circle })
      : exitName(own!, drawn, os, t),
    why,
  });
  return { text, release: null };
};

/** What `box` lacks, one for each key whose release is missing. */
export const missingOf = (box: DrawnBox, around: Around): Missing[] => {
  const { drawn, os, t } = around;
  const notCarriedOut = (circle: string): string =>
    t(`${N}.notCarriedOut`, { circle });
  const releaseOf = (keys: string) => {
    const key = formatKeyCombination(keys, os, t);
    return { key, release: t("settings.workflow.drawing.release", { key }) };
  };
  // A command lacks the same as the box beside it, which one can go to.
  const lacks = box.lacks ?? [];
  const inPicture = lacks.filter(
    (lack) => !("exit" in lack) || boxOf(lack.exit, box, drawn),
  );
  const said = inPicture.length > 0 ? inPicture : lacks;
  const all = said.flatMap((lack): Missing[] | Missing => {
    switch (lack.kind) {
      case "release":
        return lack.keys.map((keys) => {
          const at = lacksReleaseAt(drawn, lack.state, keys);
          return {
            text: t(`${N}.release`, {
              ...releaseOf(keys),
              circle: at
                ? drawnName(at.number, drawn, t, "in")
                : circleName(lack.state, drawn, t, "in"),
            }),
            release: at ? { circle: at, keys } : null,
          };
        });
      case "down-at-rest":
        return lack.keys.map((keys) =>
          atItsBox(lack.exit, box, around, () =>
            t(`${N}.releaseAtRest`, releaseOf(keys)),
          ),
        );
      case "way-to-rest": {
        const at = drawnFor(lack.state, around);
        const circle = circleName(at, drawn, t, "from");
        return { text: t(`${N}.wayToRest`, { circle }), release: null };
      }
      case "step":
        return atItsBox(
          lack.exit,
          box,
          around,
          (circle, runs) =>
            actionLacks(lack, circle, runs, around) ?? notCarriedOut(circle),
        );
      case "end-of-recording": {
        // Missing in the state it leaves, it is its own action, unless that
        // discards the recording: no key ends it all the same.
        const own = entriesOf(drawn, box, around.editing.exits).own.find(
          (exit) =>
            exit.from === lack.state &&
            !stepsOf(exit).some((step) => step.do === "discard_recording"),
        );
        const at = drawnFor(lack.state, around);
        const text = own
          ? recordingGoesOn(own, box, around)
          : t(`${N}.noKeyEnds`, { circle: circleName(at, drawn, t, "in") });
        return { text, release: null };
      }
      case "never-happens":
        return { text: neverHappens(box, around), release: null };
      case "nobody-comes": {
        const circle = drawnName(box.from, drawn, t, "to");
        return { text: t(`${N}.never.nobodyComes`, { circle }), release: null };
      }
      // What the program can't carry out there (`not-carried-out`), and any
      // reason this page has no words of its own for.
      default:
        return atItsBox(lack.exit, box, around, notCarriedOut);
    }
  });
  // Exits drawn as one box may lack the same, each its own.
  const texts = all.map(({ text }) => text);
  return all.filter(({ text }, at) => texts.indexOf(text) === at);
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
    "state" in lack
      ? circle.circles.includes(drawnFor(lack.state, around))
      : "exit" in lack &&
        boxOf(lack.exit, box, around.drawn)?.from === circle.number;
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
