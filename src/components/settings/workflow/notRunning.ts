/**
 * DanyWhere: the boxes that don't run where they stand in the picture, since
 * something is still missing (user, 2026-12-29: a branch that can't work isn't
 * run, and the editor says what it lacks and adds nothing by itself). Which do,
 * and what each lacks, the program says (`WorkflowView.not_running`); the page
 * only puts it into words, with the picture's numbers.
 */
import type { EditableExit, Lacks, WorkflowView } from "@/bindings";
import type {
  Drawn,
  DrawnAt,
  DrawnBox,
  DrawnCircle,
} from "@/lib/workflowDiagram/draw";
import {
  keysMissed,
  lacksOf,
  pressedTogether,
  type T,
} from "@/lib/workflowDiagram/fromView";
import { either } from "@/lib/keyedText";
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
import type { Releasing } from "./stateExit";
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
  only?: string,
): string => {
  if (code === "post-process-never") return neverPostProcesses(scope, t);
  const own = editing.exits.find(({ id }) => id === exit);
  const keys = only ?? own?.keys ?? null;
  const isCommand = own?.on === "command";
  const hint = {
    code: SAID_AS[code] ?? code,
    error: true,
    exit,
    keys: isCommand ? null : keys,
    command: isCommand ? keys : null,
  };
  return hintSentence(hint, os, t, scope.kind === "defaults");
};

/** What lacks something: a box of the picture, or a command from outside, which
 * stands in none (`commandAt`). */
type Stopped = Pick<
  DrawnBox,
  "k" | "from" | "exits" | "lacks" | "releases" | "stopped"
> & {
  /** Only this one of its combinations lacks it. */
  only?: string;
};

/** One thing a box lacks. */
export interface Missing {
  /** What it is, as a sentence. */
  text: string;
  /** The boxes that are missing, where they are releases: at which circle, and
   * of which key. */
  releases: (Releasing & { circle: DrawnCircle })[];
  /** The box that lacks it, and why without its name; `isOther` where it isn't
   * the one asked of. */
  at?: { box: string; why: string; isOther: boolean };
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
    : (editing.exits.find(({ to, on }) => to === circle && on !== "command")
        ?.from ?? circle);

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

/** No number of a box: that of a command from outside. */
const NO_BOX = -1;

/** The releases missing by `lack` of `box`, at the places the picture has for
 * them (`DrawnBox.releases`); a command has no line there, so by its state. */
const releasesOf = (
  lack: LacksInState,
  box: Stopped,
  { drawn }: Around,
): Missing["releases"] =>
  (box.k === NO_BOX
    ? drawn.missing.map(({ key: keys, ...one }) => ({ ...one, keys }))
    : (box.releases ?? [])
  ).flatMap(({ from, keys, more = [] }) => {
    const circle = circleNumbered(drawn, from);
    const isLacked = (key: string) => keysMissed(lack).includes(key);
    const all = [keys, ...more];
    if (!circle?.circles.includes(lack.state) || !all.some(isLacked)) return [];
    // At one of several keys, that one's release alone.
    const [first, ...others] = box.only ? all.filter(isLacked) : all;
    return [{ circle, keys: first, more: others }];
  });

/** Where the picture draws what `lack` of `box` names: the state with the place
 * of the release that is missing; without one those where the sentence holds:
 * with a recording that nothing ends, or without one and no way to rest, and
 * never where a box leads on that runs. */
const lackedAt = (
  lack: LacksInState,
  box: Stopped,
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
  box: Stopped,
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
const boxOf = (of: Of, box: Stopped, drawn: Drawn): DrawnBox | undefined => {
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
  box: Stopped,
  { drawn, editing, os, t }: Around,
  says: (circle: string, places: DrawnCircle[]) => string,
): Missing => {
  const own = editing.exits.find(({ id }) => id === of.exit);
  const at = boxOf(of, box, drawn);
  const isOther = at ? at.k !== box.k : !!own && !box.exits.includes(of.exit);
  const from =
    at?.from ?? (isOther || box.from === NO_BOX ? undefined : box.from);
  const places =
    from === undefined
      ? drawnWhere(own!.from, drawn, of.holds)
      : drawn.states.filter(({ number }) => number === from);
  const there = { ...drawn, states: places };
  const circle =
    from === undefined
      ? circleName(own!.from, there, t, "in")
      : drawnName(from, drawn, t, "in");
  const why = says(circle, places);
  const name = at
    ? t("settings.workflow.edit.boxIn", { event: at.event, circle })
    : own
      ? exitName(own, there, os, t)
      : circle;
  const text = isOther
    ? t(`${N}.${at?.lacks?.length ? "atBox" : "atBoxThisWay"}`, {
        box: name,
        why,
      })
    : why;
  return { text, releases: [], at: { box: name, why, isOther } };
};

/** The exits that lead to rest from the state of `lack` with its recording
 * still running: those of `box`, else those of the boxes that lack the same.
 * With none the keys lead nowhere, or discard the recording. */
const leavesRunning = (
  lack: Extract<Lacks, { kind: "end-of-recording" }>,
  box: Stopped,
  { drawn, editing }: Around,
): EditableExit[] => {
  const of = (one: Stopped) =>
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
export const missingOf = (box: Stopped, around: Around): Missing[] => {
  const { drawn, os, t, language } = around;
  const notCarriedOut = (circle: string): string =>
    t(`${N}.notCarriedOut`, { circle });
  const releaseOf = (...keys: string[]) => {
    const key = either(keys.map((one) => formatKeyCombination(one, os, t)));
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
      case "release": {
        const circle = nameLacked(lack, box, around, "in");
        const found = releasesOf(lack, box, around);
        const all = found.map(({ keys, more = [] }) => [keys, ...more]);
        return (all.length > 0 ? all : [[...lack.keys]]).map((keys, at) => ({
          text: t(`${N}.release`, { ...releaseOf(...keys), circle }),
          releases: found.slice(at, at + 1),
        }));
      }
      case "down-at-rest": {
        // The program names each key by itself.
        const down = said.flatMap((one) =>
          one.kind === lack.kind && one.exit === lack.exit ? one.keys : [],
        );
        return pressedTogether(down, null, drawn.boxes).map((keys) =>
          atItsBox(ofLack(lack), box, around, () =>
            t(`${N}.releaseAtRest`, releaseOf(...keys)),
          ),
        );
      }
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
        // Where the program names keys, one of them could end it; what leads out
        // of the state then, if anything, leads back into it.
        const running =
          lack.keys.length === 0 ? leavesRunning(lack, box, around) : [];
        if (running.length > 0)
          return running.map((exit) =>
            atItsBox(
              { exit: exit.id, holds: ({ phase }) => phase !== "idle" },
              box,
              around,
              // A state the picture doesn't show has no place in it.
              (_, [place]) =>
                recordingGoesOn(exit, place?.phase ?? "idle", around),
            ),
          );
        const circle = nameLacked(lack, box, around, "in");
        return {
          text: t(`${N}.noKeyEnds`, { circle }),
          releases: releasesOf(lack, box, around),
        };
      }
      case "never-happens": {
        // A command from outside always can.
        const own = drawn.boxes.find(({ k }) => k === box.k);
        return own
          ? { text: neverHappens(own, around, box.only), releases: [] }
          : [];
      }
      case "nobody-comes": {
        const circle = drawnName(box.from, drawn, t, "to");
        return { text: t(`${N}.never.nobodyComes`, { circle }), releases: [] };
      }
      case "fault":
        return atItsBox(ofLack(lack), box, around, () =>
          faultSentence(lack, around, box.only),
        );
      case "key-not-sent":
        return atItsBox(ofLack(lack), box, around, () =>
          t(`${N}.keyNotSent.${lack.why}`, {
            key: formatKeyCombination(lack.keys, os, t),
          }),
        );
      // What the program can't carry out there (`not-carried-out`), and any
      // reason this page has no words of its own for.
      default:
        return atItsBox(ofLack(lack), box, around, notCarriedOut);
    }
  });
  // Exits drawn as one box may lack the same, and so may boxes further on.
  const same = together(all, ({ text, at }) => at?.why ?? text);
  return same.map(([why, those]) => {
    const own = those.find(({ at }) => !at?.isOther);
    const others = those.flatMap(({ at }) => (at?.isOther ? at.box : []));
    const releases = together(
      those.flatMap((one) => one.releases),
      ({ circle, keys }) => `${circle.id} ${keys}`,
    ).map(([, [one]]) => one);
    if (new Set(others).size < 2) return { ...(own ?? those[0]), releases };
    // The box asked of stands first among them.
    const named = [...new Set([own?.at?.box ?? [], others].flat())];
    const boxes = new Intl.ListFormat(language).format(named);
    return { text: t(`${N}.atBoxes`, { why, boxes }), releases: [] };
  });
};

/** What those of several combinations of `box` lack that don't work though the
 * others do, each with the combination. */
export const stoppedKeys = (
  { stopped = [], ...box }: Stopped,
  around: Around,
): (Missing & { keys: string })[] =>
  stopped.flatMap(({ keys, lacks }) =>
    missingOf({ ...box, lacks, only: keys }, around).map((one) => ({
      ...one,
      keys,
    })),
  );

/** What `box` and each of its combinations lack. */
export const lacksOfBox = ({
  lacks = [],
  stopped = [],
}: Pick<Stopped, "lacks" | "stopped">): Lacks[] => [
  ...lacks,
  ...stopped.flatMap((one) => one.lacks),
];

/** That `box`, or which of its combinations, named by `name`, doesn't run yet,
 * as short as it stands behind its event, with what parts the two: a key named
 * there would run into those of the event. Empty where all run. */
export const notRunningShort = (
  { lacks, stopped = [] }: Pick<Stopped, "lacks" | "stopped">,
  t: T,
  name: (keys: string) => string,
): string => {
  const short = ` ${t(`${N}.short`)}`;
  if (lacks?.length) return short;
  const separator = t("settings.workflow.steps.separator");
  const named = new Set(stopped.map(({ keys }) => name(keys)));
  return [...named].map((key) => `${separator}${key}${short}`).join("");
};

/** That `box` doesn't run yet and why, or why some of its combinations don't;
 * null for one that runs. */
export const notRunningSentence = (
  box: Stopped,
  around: Around,
): string | null => {
  const inWords = (all: Missing[]) =>
    [...new Set(all.map(({ text }) => text))].join(" ");
  const why = inWords(missingOf(box, around));
  return why
    ? around.t(`${N}.says`, { why })
    : inWords(stoppedKeys(box, around)) || null;
};

/** What the program says an exit lacks at a circle of the picture, at any of the
 * states that one is drawn for; without one, for a state it doesn't show,
 * wherever the exit lacks something. */
export type LacksAt = (
  exit: string,
  circle?: Pick<DrawnCircle, "called">,
) => readonly Lacks[];

/** Of a command from outside too, which no box of the picture says it for. */
export const lacksIn = (view: WorkflowView): LacksAt => {
  // Worked out as a circle asks: a view that couldn't be drawn has none.
  let lacks: ReturnType<typeof lacksOf> | undefined;
  return (exit, circle) => {
    if (!circle)
      return view.not_running.find(({ id }) => id === exit)?.lacks ?? [];
    const there = (lacks ??= lacksOf(view));
    return view.diagram.states.flatMap(({ circle: own, number }, at) =>
      circle.called.includes(number ?? own) ? there(exit, at) : [],
    );
  };
};

/** The command from outside `exit` at `circle` as what lacks something, `lacks`;
 * of a state the picture doesn't show without one. */
export const commandAt = (
  exit: EditableExit,
  circle: DrawnCircle | undefined,
  lacks: readonly Lacks[],
): Stopped => ({
  k: NO_BOX,
  from: circle?.number ?? NO_BOX,
  exits: [exit.id],
  lacks: [...lacks],
});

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
    const lacks = lacksOfBox(box);
    if (box.from === circle.number || !lacks.length) return false;
    const isNew = before && !box.exits.some((exit) => before.has(exit));
    return isNew || lacks.some((lack) => isHere(lack, box));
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
  drawn.boxes.flatMap(({ k, at, ...box }) =>
    lacksOfBox(box).length ? [[k, signAtBox(at)] as const] : [],
  );
