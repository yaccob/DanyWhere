/**
 * DanyWhere: the boxes that don't run where they stand in the picture, since
 * something is still missing (user, 2026-12-29: a branch that can't work isn't
 * run, and the editor says what it lacks and adds nothing by itself). Which do,
 * and what each lacks, the program says (`WorkflowView.not_running`); the page
 * only puts it into words, with the picture's numbers.
 */
import type { EditableExit, Lacks } from "@/bindings";
import type {
  Drawn,
  DrawnAt,
  DrawnBox,
  DrawnCircle,
} from "@/lib/workflowDiagram/draw";
import { releasesLacked } from "@/lib/workflowDiagram/fromView";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { phaseThrough } from "./boxActions";
import { neverPostProcesses } from "./cannotWords";
import type { CirclePhase } from "./circleFacts";
import { circleName, drawnName, exitName, type NameAfter } from "./circleNames";
import {
  actionLacks,
  neverHappens,
  recordingGoesOn,
  type Around,
} from "./lackWords";
import { entriesOf } from "./landing";
import { circleNumbered, phaseAt, placesWhere } from "./pictureWalk";
import { stepsOf } from "./stepsOfExit";
import { hintSentence } from "./workflowSentences";

const N = "settings.workflow.notRunning";

/** The codes that say no more than the sentence of a hint there is already. */
const SAID_AS: Record<string, string> = {
  "key-not-taken": "not-on-this-system",
  "unknown-step-value": "unknown-step",
  "step-value-not-of-action": "unknown-step",
  "step-value-of-wrong-kind": "unknown-step",
};

/** What is wrong with an exit itself, by the program's code: a hint's
 * sentence. */
const faultSentence = (
  { code, exit }: Extract<Lacks, { kind: "fault" }>,
  { editing, scope, os, t }: Around,
): string => {
  if (code === "post-process-never") return neverPostProcesses(scope, t);
  const keys = editing.exits.find(({ id }) => id === exit)?.keys ?? null;
  const hint = {
    code: SAID_AS[code] ?? code,
    error: true,
    exit,
    keys,
    command: null,
  };
  return hintSentence(hint, os, t, scope.kind === "defaults");
};

/** One thing a box lacks. */
export interface Missing {
  /** What it is, as a sentence. */
  text: string;
  /** The boxes that are missing, where they are releases: at which circle, and
   * of which key. */
  releases: { circle: DrawnCircle; keys: string }[];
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

/** `circle` where the picture draws it, else the one its key is pressed in: a tap
 * leaves out the state in between. */
const drawnFor = (circle: number, { drawn, editing }: Around): number =>
  drawn.states.some(({ circles }) => circles.includes(circle))
    ? circle
    : (editing.exits.find(({ to }) => to === circle)?.from ?? circle);

/** What is missing in a state that the program names. */
type LacksInState = Extract<Lacks, { state: number }>;

/** The drawings of the state `circle` where `is` says so, all of them where none
 * is. */
const drawnWhere = (
  circle: number,
  drawn: Drawn,
  is: (place: DrawnCircle) => boolean,
): DrawnCircle[] => {
  const all = drawn.states.filter(({ circles }) => circles.includes(circle));
  const numbers = all.map(({ number }) => number);
  const there = placesWhere(drawn, numbers, is);
  return all.filter(({ number }) => there.includes(number));
};

/** The places of the releases missing by `lack` of `box`, by the rule that drew
 * them (`releasesLacked`). */
const releasesOf = (
  lack: Lacks,
  box: DrawnBox,
  { drawn }: Around,
): Missing["releases"] =>
  releasesLacked(
    lack,
    box,
    drawn.boxes,
    (number, circle) =>
      !!circleNumbered(drawn, number)?.circles.includes(circle),
  ).flatMap(({ from, keys }) => {
    const circle = circleNumbered(drawn, from);
    const has = drawn.missing.some(
      (one) => one.from === from && one.key === keys,
    );
    return circle && has ? [{ circle, keys }] : [];
  });

/** Where the picture draws what `lack` of `box` names: the state with the place
 * of the release that is missing; without one those where the sentence holds:
 * with a recording that nothing ends, or without one and no way to rest, and
 * never where a box leads on that runs. */
const lackedAt = (
  lack: LacksInState,
  box: DrawnBox,
  around: Around,
): DrawnCircle[] => {
  const { drawn } = around;
  const releases = releasesOf(lack, box, around);
  if (releases.length > 0) return releases.map(({ circle }) => circle);
  return drawnWhere(
    drawnFor(lack.state, around),
    drawn,
    ({ number, phase }) =>
      lack.kind !== "release" &&
      (phase !== "idle") === (lack.kind === "end-of-recording") &&
      !drawn.boxes.some(({ from, lacks }) => from === number && !lacks?.length),
  );
};

/** The state of `lack` by the numbers of `lackedAt`. */
const nameLacked = (
  lack: LacksInState,
  box: DrawnBox,
  around: Around,
  after: NameAfter,
): string =>
  circleName(
    drawnFor(lack.state, around),
    { states: lackedAt(lack, box, around) },
    around.t,
    after,
  );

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

/** An exit something is said of, and the drawings of its state where that holds. */
interface Of {
  exit: string;
  holds: (place: DrawnCircle) => boolean;
}

const ofLack = (lack: LacksAtExit): Of => ({
  exit: lack.exit,
  holds: ({ phase }) => speaksOf(lack, phase),
});

/** The box that the exit of `of` is drawn as, where what is said of it holds:
 * `box`, where it is one of its own, and of several the one that doesn't run.
 * None for a command from outside. */
const boxOf = (of: Of, box: DrawnBox, drawn: Drawn): DrawnBox | undefined => {
  const all = drawn.boxes.filter(({ exits }) => exits.includes(of.exit));
  const places = placesWhere(
    drawn,
    all.map(({ from }) => from),
    of.holds,
  );
  const among = all.filter(({ from }) => places.includes(from));
  return (
    among.find(({ k }) => k === box.k) ??
    among.find(({ lacks }) => lacks?.length) ??
    among[0]
  );
};

/** What `says` has of the exit of `of` in the state it leaves, drawn as
 * `places`; it is named where it isn't `box`. */
const atItsBox = (
  of: Of,
  box: DrawnBox,
  { drawn, editing, os, t }: Around,
  says: (circle: string, places: DrawnCircle[]) => string,
): Missing => {
  const own = editing.exits.find(({ id }) => id === of.exit);
  const at = boxOf(of, box, drawn) ?? (own ? null : box);
  const places = at
    ? drawn.states.filter(({ number }) => number === at.from)
    : drawnWhere(own!.from, drawn, of.holds);
  const there = { ...drawn, states: places };
  const circle = at
    ? drawnName(at.from, drawn, t, "in")
    : circleName(own!.from, there, t, "in");
  const why = says(circle, places);
  if (at?.k === box.k) return { text: why, releases: [] };
  const other = {
    box: at
      ? t("settings.workflow.edit.boxIn", { event: at.event, circle })
      : exitName(own!, there, os, t),
    why,
  };
  const text = t(`${N}.${at?.lacks?.length ? "atBox" : "atBoxThisWay"}`, other);
  return { text, releases: [], other };
};

/** The exits that lead to rest from the state of `lack` with its recording
 * still running: those of `box`, else those of the boxes that lack the same.
 * With none the keys lead nowhere, or discard the recording. */
const leavesRunning = (
  lack: Extract<Lacks, { kind: "end-of-recording" }>,
  box: DrawnBox,
  { drawn, editing }: Around,
): EditableExit[] => {
  const of = (one: DrawnBox) =>
    entriesOf(drawn, one, editing.exits).own.filter(
      (exit) =>
        exit.from === lack.state &&
        exit.to === 0 &&
        phaseThrough(stepsOf(exit), phaseAt(drawn, one.from)) !== "idle",
    );
  const own = of(box);
  if (own.length > 0) return own;
  const same = drawn.boxes.filter(({ lacks }) =>
    lacks?.some((one) => one.kind === lack.kind && one.state === lack.state),
  );
  return [...new Set(same.flatMap(of))];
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
    (lack) => !("exit" in lack) || boxOf(ofLack(lack), box, drawn),
  );
  const said = inPicture.length > 0 ? inPicture : lacks;
  const all = said.flatMap((lack): Missing[] | Missing => {
    switch (lack.kind) {
      case "release":
        return lack.keys.map((keys) => {
          const one = { ...lack, keys: [keys] };
          const circle = nameLacked(one, box, around, "in");
          return {
            text: t(`${N}.release`, { ...releaseOf(keys), circle }),
            releases: releasesOf(one, box, around),
          };
        });
      case "down-at-rest":
        return lack.keys.map((keys) =>
          atItsBox(ofLack(lack), box, around, () =>
            t(`${N}.releaseAtRest`, releaseOf(keys)),
          ),
        );
      case "way-to-rest": {
        const circle = nameLacked(lack, box, around, "from");
        return { text: t(`${N}.wayToRest`, { circle }), releases: [] };
      }
      case "step":
        return atItsBox(
          ofLack(lack),
          box,
          around,
          (circle, places) =>
            actionLacks(lack, circle, places, around) ?? notCarriedOut(circle),
        );
      case "end-of-recording": {
        // Where the program names keys, nothing leads on at all.
        const running =
          lack.keys.length === 0 ? leavesRunning(lack, box, around) : [];
        if (running.length > 0)
          return running.map((exit) =>
            atItsBox(
              { exit: exit.id, holds: ({ phase }) => phase !== "idle" },
              box,
              around,
              (_, [place]) => recordingGoesOn(exit, place.phase, around),
            ),
          );
        const circle = nameLacked(lack, box, around, "in");
        return {
          text: t(`${N}.noKeyEnds`, { circle }),
          releases: releasesOf(lack, box, around),
        };
      }
      case "never-happens":
        return { text: neverHappens(box, around), releases: [] };
      case "nobody-comes": {
        const circle = drawnName(box.from, drawn, t, "to");
        return { text: t(`${N}.never.nobodyComes`, { circle }), releases: [] };
      }
      case "fault":
        return atItsBox(ofLack(lack), box, around, () =>
          faultSentence(lack, around),
        );
      // What the program can't carry out there (`not-carried-out`), and any
      // reason this page has no words of its own for.
      default:
        return atItsBox(ofLack(lack), box, around, notCarriedOut);
    }
  });
  // Exits drawn as one box may lack the same, and so may boxes further on.
  const same = together(all, ({ text, other }) => other?.why ?? text);
  return same.map(([why, those]) => {
    const others = those.flatMap(({ other }) => other?.box ?? []);
    const named = [...new Set(others)];
    const releases = those.flatMap((one) => one.releases);
    if (named.length < 2)
      return { ...(those.find(({ other }) => !other) ?? those[0]), releases };
    const boxes = new Intl.ListFormat(language).format(named);
    return { text: t(`${N}.atBoxes`, { why, boxes }), releases: [] };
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
      ? lackedAt(lack, box, around).includes(circle)
      : "exit" in lack &&
        boxOf(ofLack(lack), box, around.drawn)?.from === circle.number;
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
