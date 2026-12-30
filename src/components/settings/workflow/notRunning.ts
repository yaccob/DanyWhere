/**
 * DanyWhere: the boxes that don't run where they stand in the picture, since
 * something is still missing (user, 2026-12-29: a branch that can't work isn't
 * run, and the editor says what it lacks and adds nothing by itself). Which do,
 * and what each lacks, the program says (`WorkflowView.not_running`); the page
 * only puts it into words, with the picture's numbers.
 */
import type {
  EditableExit,
  WorkflowMoves,
  WorkflowTransition,
  WorkflowView,
} from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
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
import { circleNumbered } from "./pictureWalk";
import { asDrawn, stepsOf } from "./stepsOfExit";

const N = "settings.workflow.notRunning";

interface Around {
  drawn: Drawn;
  os: OSType;
  t: T;
}

type Lacking = Pick<DrawnBox, "lacks" | "from" | "on">;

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

/** Which sentence says what an action lacks: another action, its own key or
 * text, or something no action gives it. */
const stepLack = (need: string): string =>
  need === "key" || need === "text"
    ? need
    : need === "history"
      ? // It belongs to the box, not to the action the program names with it.
        "missing"
      : ["recognize", "insert", "stop_recording", "discard_recording"].includes(
            need,
          )
        ? "needs"
        : "other";

/** What `box` lacks, one for each key whose release is missing. */
export const missingOf = (
  { lacks, from, on }: Lacking,
  { drawn, os, t }: Around,
): Missing[] =>
  (lacks ?? []).flatMap((lack): Missing[] => {
    switch (lack.kind) {
      case "release": {
        return lack.keys.map((keys) => {
          const key = formatKeyCombination(keys, os, t);
          const release = t("settings.workflow.drawing.release", { key });
          // Every key is up at rest, so no box belongs there.
          if (lack.state === 0)
            return {
              text: t(`${N}.releaseAtRest`, { key, release }),
              release: null,
            };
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
        return [
          {
            text: t(`${N}.recording`, {
              action: actionInWords(String(lack.action), "idle", t),
            }),
            release: null,
          },
        ];
      case "step":
        return [
          {
            text: t(`${N}.step.${stepLack(lack.need)}`, {
              action: actionInWords(lack.action, "idle", t),
              need: actionInWords(lack.need, "idle", t),
            }),
            release: null,
          },
        ];
      case "end-of-recording": {
        // Missing in the state it leaves, it is its own action.
        const own = circleNumbered(drawn, from)?.circles.includes(lack.state);
        const text = t(`${N}.${own ? "endOfRecording" : "noKeyEnds"}`);
        return [{ text, release: null }];
      }
      case "never-happens":
        return [{ text: t(`${N}.never.${on}`), release: null }];
    }
  });

/** That `box` doesn't run yet and why; null for one that runs. */
export const notRunningSentence = (
  box: Lacking,
  around: Around,
): string | null => {
  const missing = missingOf(box, around);
  return missing.length === 0
    ? null
    : around.t(`${N}.says`, {
        why: missing.map(({ text }) => text).join(" "),
      });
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

/**
 * `view` with the boxes among `exits` whose event can't happen where they stand.
 * The program draws a workflow by following it from rest, so it draws none of
 * them; but they are stored, and only one that is seen can be taken away.
 */
export const withThoseThatNeverHappen = (
  view: WorkflowView,
  exits: readonly EditableExit[],
): WorkflowView => {
  const states = [...view.diagram.states];
  const transitions: WorkflowTransition[] = [...view.diagram.transitions];
  for (const { id, state, down, lacks } of view.not_running ?? []) {
    const exit = exits.find((one) => one.id === id);
    if (!exit?.keys || !lacks.some(({ kind }) => kind === "never-happens"))
      continue;
    const from = states.findIndex(
      ({ circle, held }) =>
        circle === state &&
        held.length === down.length &&
        held.every((key) => down.includes(key)),
    );
    if (
      from < 0 ||
      transitions.some((one) => one.from === from && one.exit === id)
    )
      continue;
    let to = states.findIndex(({ circle }) => circle === exit.to);
    if (to < 0)
      to = states.push({ circle: exit.to, held: [], main_keys: [] }) - 1;
    transitions.push({
      from,
      on: exit.on as WorkflowMoves,
      keys: exit.keys,
      main_key: mainKeyOf(exit.keys),
      modifiers: [],
      to: exit.to === 0 ? null : to,
      exit: id,
      steps: stepsOf(exit).map(asDrawn),
    });
  }
  return { ...view, diagram: { ...view.diagram, states, transitions } };
};
