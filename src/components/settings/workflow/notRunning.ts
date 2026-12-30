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
import { phaseAt, placesWhere } from "./pictureWalk";
import { stepsOf } from "./stepsOfExit";

const N = "settings.workflow.notRunning";

/** One thing a box lacks. */
export interface Missing {
  /** What it is, as a sentence. */
  text: string;
  /** The box that is missing, where it is a release: at which circle, and of
   * which key. */
  release: { circle: DrawnCircle; keys: string } | null;
  /** Another box that lacks it, and why without its name. */
  other?: { box: string; why: string };
}

/** `all` by what `says` has of each, in their order: those that lack the same
 * stand together. */
const together = <One>(
  all: readonly One[],
  says: (one: One) => string,
): [string, One[]][] => {
  const found = new Map<string, One[]>();
  for (const one of all)
    found.set(says(one), [...(found.get(says(one)) ?? []), one]);
  return [...found];
};

/** The circle of the picture where the release of `keys` is missing: of those
 * that show the state `circle` the one with a place for it. */
const lacksReleaseAt = (
  drawn: Drawn,
  circle: number,
  keys: string,
): DrawnCircle | undefined => {
  const there = drawn.states.filter(({ circles }) => circles.includes(circle));
  const [at] = placesWhere(
    drawn,
    there.map(({ number }) => number),
    ({ number }) =>
      drawn.missing.some(({ from, key }) => from === number && key === keys),
  );
  return there.find(({ number }) => number === at);
};

/** `circle` where the picture draws it, else the one its key is pressed in: a tap
 * leaves out the state in between. */
const drawnFor = (circle: number, { drawn, editing }: Around): number =>
  drawn.states.some(({ circles }) => circles.includes(circle))
    ? circle
    : (editing.exits.find(({ to }) => to === circle)?.from ?? circle);

/** What is missing in a state that the program names. */
type LacksInState = Extract<Lacks, { state: number }>;

/** The state of `lack` as `circleName` takes it, with those of its drawings
 * where the sentence holds: with a recording that nothing ends, or without one
 * and no way to rest, and never where a box leads on that runs. A release has a
 * place of its own (`lacksReleaseAt`). */
const lackedAt = (lack: LacksInState, around: Around) => {
  const { boxes, states } = around.drawn;
  const at = drawnFor(lack.state, around);
  const all = states.filter(({ circles }) => circles.includes(at));
  const there = placesWhere(
    around.drawn,
    all.map(({ number }) => number),
    ({ number, phase }) =>
      lack.kind !== "release" &&
      (phase !== "idle") === (lack.kind === "end-of-recording") &&
      !boxes.some(({ from, lacks }) => from === number && !lacks?.length),
  );
  return [at, { states: all.filter((s) => there.includes(s.number)) }] as const;
};

/** What an exit lacks that the program names. */
type LacksAtExit = Extract<Lacks, { exit: string }>;

/** What `lack` says is recorded where its exit stands: a state may be drawn
 * once for each recording it is come to with. */
const speaksOf = (lack: LacksAtExit, phase: CirclePhase): boolean => {
  if (lack.kind !== "step") return true;
  if (lack.recorded === "shown")
    return phase === "text" || phase === "instruction";
  return phase === (lack.recorded === "secret" ? "secret" : "idle");
};

/** The box that the exit of `lack` is drawn as, where it is recorded as `lack`
 * says: `box`, where it is one of its own, and of several the one that doesn't
 * run. None for a command from outside. */
const boxOf = (
  lack: LacksAtExit,
  box: DrawnBox,
  drawn: Drawn,
): DrawnBox | undefined => {
  const all = drawn.boxes.filter(({ exits }) => exits.includes(lack.exit));
  const places = placesWhere(
    drawn,
    all.map(({ from }) => from),
    ({ phase }) => speaksOf(lack, phase),
  );
  const among = all.filter(({ from }) => places.includes(from));
  return (
    among.find(({ k }) => k === box.k) ??
    among.find(({ lacks }) => lacks?.length) ??
    among[0]
  );
};

/** What `says` has of the exit of `lack` in the state it leaves; it is named
 * where it isn't `box`. */
const atItsBox = (
  lack: LacksAtExit,
  box: DrawnBox,
  { drawn, editing, os, t }: Around,
  says: (circle: string, runs: CirclePhase) => string,
): Missing => {
  const own = editing.exits.find(({ id }) => id === lack.exit);
  const at = boxOf(lack, box, drawn) ?? (own ? null : box);
  const circle = at
    ? drawnName(at.from, drawn, t, "in")
    : circleName(own!.from, drawn, t, "in");
  const why = says(circle, phaseAt(drawn, (at ?? box).from));
  if (at?.k === box.k) return { text: why, release: null };
  const other = {
    box: at
      ? t("settings.workflow.edit.boxIn", { event: at.event, circle })
      : exitName(own!, drawn, os, t),
    why,
  };
  const text = t(`${N}.${at?.lacks?.length ? "atBox" : "atBoxThisWay"}`, other);
  return { text, release: null, other };
};

/** What `box` lacks, one for each key whose release is missing. */
export const missingOf = (box: DrawnBox, around: Around): Missing[] => {
  const { drawn, os, t, language } = around;
  const notCarriedOut = (circle: string): string =>
    t(`${N}.notCarriedOut`, { circle });
  const releaseOf = (keys: string) => {
    const key = formatKeyCombination(keys, os, t);
    return { key, release: t("settings.workflow.drawing.release", { key }) };
  };
  // A command lacks the same as the box beside it, which one can go to.
  const lacks = box.lacks ?? [];
  const inPicture = lacks.filter(
    (lack) => !("exit" in lack) || boxOf(lack, box, drawn),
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
          atItsBox(lack, box, around, () =>
            t(`${N}.releaseAtRest`, releaseOf(keys)),
          ),
        );
      case "way-to-rest": {
        const circle = circleName(...lackedAt(lack, around), t, "from");
        return { text: t(`${N}.wayToRest`, { circle }), release: null };
      }
      case "step":
        return atItsBox(
          lack,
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
        const text = own
          ? recordingGoesOn(own, box, around)
          : t(`${N}.noKeyEnds`, {
              circle: circleName(...lackedAt(lack, around), t, "in"),
            });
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
        return atItsBox(lack, box, around, notCarriedOut);
    }
  });
  // Exits drawn as one box may lack the same, and so may boxes further on.
  const same = together(all, ({ text, other }) => other?.why ?? text);
  return same.map(([why, those]) => {
    const others = those.flatMap(({ other }) => other?.box ?? []);
    const named = [...new Set(others)];
    if (named.length < 2) return those.find(({ other }) => !other) ?? those[0];
    const boxes = new Intl.ListFormat(language).format(named);
    return { text: t(`${N}.atBoxes`, { why, boxes }), release: null };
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
    "state" in lack
      ? lackedAt(lack, around)[1].states.includes(circle)
      : "exit" in lack &&
        boxOf(lack, box, around.drawn)?.from === circle.number;
  const stopped = around.drawn.boxes.filter((box) => {
    if (box.from === circle.number || !box.lacks?.length) return false;
    const isNew = before && !box.exits.some((exit) => before.has(exit));
    return isNew || box.lacks.some((lack) => isHere(lack, box));
  });
  const same = together(stopped, (box) => notRunningSentence(box, around)!);
  return same.map(([says, boxes]) => ({ boxes, says }));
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
