/**
 * DanyWhere: what a box lacks to run, in the names its form shows. What it is,
 * and at which box, the program says; it names the steps as the file has them,
 * recognition and History among them, which no form shows as an action: they are
 * part of the one that finishes the recording (`actionsOfSteps`).
 */
import type {
  EditableExit,
  Lacks,
  Recorded,
  WorkflowEditing,
} from "@/bindings";
import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import {
  actionsOfSteps,
  phaseShown,
  type T,
} from "@/lib/workflowDiagram/fromView";
import { identicalPress, mainKeyOf } from "@/lib/keyPress";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { CirclePhase } from "./circleFacts";
import { entriesOf } from "./landing";
import { circleNumbered } from "./pictureWalk";
import { keysAt } from "./possibleHere";
import {
  asDrawn,
  CHECK_NAMES,
  lacks as lacksOwn,
  POST_PROCESS,
  standsInNoBox,
  stepsOf,
  type Step,
} from "./stepsOfExit";
import { inQuotes } from "./workflowEdits";

const N = "settings.workflow.notRunning";

/** What the sentences are made of: the picture, the workflow it is drawn from
 * and the language. */
export interface Around {
  drawn: Drawn;
  editing: WorkflowEditing;
  os: OSType;
  t: T;
  language: string;
}

const exitOf = (
  ids: readonly string[],
  editing: WorkflowEditing,
): EditableExit | undefined => editing.exits.find(({ id }) => ids.includes(id));

// ---- the actions ---------------------------------------------------------------

/** What `steps` are called in the form, where `runs` runs. */
const namesOf = (
  steps: readonly Step[],
  runs: CirclePhase,
  { os, t }: Pick<Around, "os" | "t">,
): string[] =>
  actionsOfSteps(
    steps.map(asDrawn),
    phaseShown(runs),
    { prompts: [] },
    os,
    t,
  ).map(
    (own, at) =>
      (!lacksOwn(steps[at]) && own?.does) ||
      t(`settings.workflow.box.actions.${steps[at].do}`, {
        defaultValue: steps[at].do,
      }),
  );

const FINISH = "stop_recording";

/** What records where an action stands that no drawn state is named for. */
const RECORDS: Partial<Record<Recorded, CirclePhase>> = {
  shown: "text",
  secret: "secret",
};

/** What an action lacks in the state named `circle`, drawn as `places`; null
 * where the workflow has no such action. */
export const actionLacks = (
  lack: Extract<Lacks, { kind: "step" }>,
  circle: string,
  places: readonly DrawnCircle[],
  around: Around,
): string | null => {
  const { drawn, editing, t } = around;
  const runs = places[0]?.phase ?? RECORDS[lack.recorded] ?? "idle";
  // The way on which one runs is another drawing of the state.
  const recordsBeside = drawn.states.some(
    (one) =>
      one.phase !== "idle" &&
      !places.includes(one) &&
      places.some(({ circles }) =>
        circles.some((circle) => one.circles.includes(circle)),
      ),
  );
  const exit = exitOf([lack.exit], editing);
  const steps = exit ? stepsOf(exit) : [];
  // Its name in the file, whatever the type calls it.
  const lacking = String(lack.action);
  const at = steps.findIndex((step) => step.do === lacking);
  if (!exit || at < 0) return null;
  const names = namesOf(steps, runs, around);
  // What the form shows for it: recognition and History are part of the end.
  const ends = steps.findIndex((step) => step.do === FINISH);
  const action = names[standsInNoBox(steps[at]) && ends >= 0 ? ends : at];
  const say = (name: string, words: Record<string, string> = {}) =>
    t(`${N}.${name}`, {
      circle,
      ...Object.fromEntries(
        Object.entries({ action, ...words }).map(([key, word]) => [
          key,
          inQuotes(word),
        ]),
      ),
    });
  const needs = (need: string) =>
    say("step.needs", {
      need: namesOf([{ do: need }], runs, around)[0],
    });
  const needsRecording = (need: string) =>
    lack.recorded === "no" ||
    (lack.recorded === "on_other_ways" && recordsBeside)
      ? say("noRecording")
      : lack.recorded === "on_other_ways"
        ? say("notAlwaysRecording")
        : needs(need);
  switch (lack.need) {
    case "key":
    case "text":
      return say(`step.${lack.need}`);
    case "no_recording":
      return say("recordsAlready");
    case "secret_recording":
    case "any_recording":
    case "shown_recording":
      if (lack.recorded !== "shown") return needsRecording("reveal_recording");
      return say(
        lack.need === "secret_recording" ? "alreadyShown" : "step.other",
      );
    case FINISH:
    case "recognize":
    case "history":
      // Recognition or History went from the end, or the names aren't checked
      // right after it.
      return ends < 0
        ? needsRecording(FINISH)
        : say(
            "step.again",
            lacking === CHECK_NAMES ? {} : { action: names[ends] },
          );
    case "discard_recording":
      return needsRecording(lack.need);
    case "insert":
      return needs(lack.need);
    case "text_recording":
    case "instruction_recording":
      return lacking.startsWith(POST_PROCESS)
        ? say("step.again")
        : say("step.after", { before: names[ends] });
    default:
      return say("step.other");
  }
};

/** That the recording would go on after `exit`, drawn where `runs` runs, by what
 * runs once it did what it does. */
export const recordingGoesOn = (
  exit: EditableExit,
  runs: CirclePhase,
  around: Around,
): string => {
  const steps = stepsOf(exit);
  const [finish, discard] = [FINISH, "discard_recording"].map(
    (action) => namesOf([...steps, { do: action }], runs, around)[steps.length],
  );
  return around.t(`${N}.endOfRecording`, { finish, discard });
};

// ---- the keys down -------------------------------------------------------------

const isKey = (a: string, b: string) => mainKeyOf(a) === mainKeyOf(b);

/** The keys down where `box` stands, in the order the workflow has them, each
 * with whether it is on every way there; one pressed as two combinations stands
 * there twice. The picture draws the state once for
 * each set of those whose release has a box. */
const downAt = (exit: EditableExit, box: DrawnBox, around: Around) => {
  const { drawn, editing } = around;
  const held = circleNumbered(drawn, box.from)?.held ?? [];
  const isDrawn = (keys: string) =>
    editing.exits.some(
      (one) =>
        one.from === exit.from &&
        one.on === "release" &&
        one.keys !== null &&
        isKey(one.keys, keys),
    );
  const down = exit.from === 0 ? [] : keysAt(editing, exit.from)?.down;
  return (down ?? []).flatMap((key) =>
    !isDrawn(key.keys)
      ? [key]
      : held.some((keys) => identicalPress(keys, key.keys))
        ? [{ ...key, always: true }]
        : [],
  );
};

/** Why what `box` waits for never happens there: which keys are down instead,
 * as the program knows them, and never which one was meant. */
export const neverHappens = (box: DrawnBox, around: Around): string => {
  const { editing, os, t, language } = around;
  const never = (name: string, words: Record<string, string>) =>
    t(`${N}.never.${name}`, words);
  const exit = exitOf(box.exits, editing);
  const keys = exit?.keys ?? box.key;
  const key = formatKeyCombination(box.names || keys, os, t);
  // Once it is pressed, it is let go of or held for sure.
  const { press } = entriesOf(around.drawn, box, editing.exits);
  if (box.on === "press" || press) return never("press", { key });
  const all = exit ? downAt(exit, box, around) : [];
  const own = all.filter((one) => isKey(one.keys, keys));
  if (box.on === "time" && own.length > 0 && own.every(({ held }) => held))
    return never("holdOver", { key });
  // Its own may be down on a way that doesn't run.
  const down = all.filter((one) => !own.includes(one));
  if (down.length === 0) return never("none", { key });
  const listed = (of: typeof down, type: "conjunction" | "disjunction") =>
    new Intl.ListFormat(language, { type }).format([
      ...new Set(of.map((one) => formatKeyCombination(one.keys, os, t))),
    ]);
  const sure = down.filter(({ always }) => always);
  const others = down.filter(({ always }) => !always);
  if (sure.length === 0)
    return never("byWay", { key, down: listed(others, "disjunction") });
  return [
    never(sure.length === 1 ? "one" : "all", {
      key,
      down: listed(sure, "conjunction"),
    }),
    ...(others.length > 0
      ? [never("also", { down: listed(others, "disjunction") })]
      : []),
  ].join(" ");
};
