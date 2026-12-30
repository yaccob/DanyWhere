/**
 * DanyWhere: what a box lacks to run, in the names its form shows, and at which
 * box. The program names the steps as the file has them, recognition
 * and History among them, which no form shows as an action: they are part of
 * the one that finishes the recording (`actionsOfSteps`).
 */
import type { EditableExit, Lacks, WorkflowEditing } from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import {
  actionsOfSteps,
  OTHER_KEY,
  type Phase,
  type T,
} from "@/lib/workflowDiagram/fromView";
import { identicalPress, mainKeyOf } from "@/lib/keyPress";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { stands } from "./boxActions";
import type { CirclePhase } from "./circleFacts";
import { drawnName } from "./circleNames";
import { boxesFrom, circleNumbered } from "./pictureWalk";
import { keysAt } from "./possibleHere";
import {
  asDrawn,
  CHECK_NAMES,
  lacks as lacksOwn,
  phaseOf,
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
  box: Pick<DrawnBox, "exits">,
  editing: WorkflowEditing,
): EditableExit | undefined =>
  editing.exits.find(({ id }) => box.exits.includes(id));

// ---- at which box --------------------------------------------------------------

/** Whether `box` says that it lacks `lack`. */
export const saysLack = (box: DrawnBox, lack: Lacks): boolean =>
  !!box.lacks?.some((other) => JSON.stringify(other) === JSON.stringify(lack));

/** The boxes that lack `lack` themselves: `box`, or the nearest after it, for
 * want of which it doesn't run either. One after it may run on another way
 * there and not say so. None where the picture has none. */
export const boxesLacking = (
  lack: Lacks,
  box: DrawnBox,
  { drawn, editing }: Pick<Around, "drawn" | "editing">,
): DrawnBox[] => {
  /** The boxes after `one`; at rest every way is over. */
  const following = (one: DrawnBox) => (one.to ? boxesFrom(drawn, one.to) : []);
  /** Those of them that say the same. */
  const after = (one: DrawnBox) =>
    following(one).filter((next) => saysLack(next, lack));
  const nearest = (
    is: (one: DrawnBox) => boolean,
    after: (one: DrawnBox) => DrawnBox[],
  ): DrawnBox[] => {
    const known = new Set([box.k]);
    let level = [box];
    while (level.length > 0) {
      const found = level.filter(is);
      if (found.length > 0) return found;
      level = level.flatMap(after).filter(({ k }) => {
        const isNew = !known.has(k);
        known.add(k);
        return isNew;
      });
    }
    return [];
  };
  if (lack.kind === "release") return nearest(({ to }) => !to, after);
  if (lack.kind !== "step" && lack.kind !== "recording")
    return nearest((one) => after(one).every(({ k }) => k === one.k), after);
  const action = String(lack.action);
  const does = (one: DrawnBox, alone: boolean) => {
    const exit = exitOf(one, editing);
    const steps = exit ? stepsOf(exit) : [];
    return (
      steps.some((step) => step.do === action) &&
      (alone || !stands(steps, exit?.phase as CirclePhase))
    );
  };
  // One before it may do the same action and have all it needs.
  for (const [alone, next] of [
    [false, after],
    [true, after],
    [true, following],
  ] as const) {
    const found = nearest((one) => does(one, alone), next);
    if (found.length > 0) return found;
  }
  return [];
};

// ---- the actions ---------------------------------------------------------------

/** What `steps` are called in the form, where `phase` runs. */
const namesOf = (
  steps: readonly Step[],
  phase: Phase,
  { os, t }: Pick<Around, "os" | "t">,
): string[] =>
  actionsOfSteps(steps.map(asDrawn), phase, { prompts: [] }, os, t).map(
    (own, at) =>
      (!lacksOwn(steps[at]) && own?.does) ||
      t(`settings.workflow.box.actions.${steps[at].do}`, {
        defaultValue: steps[at].do,
      }),
  );

const FINISH = "stop_recording";
const DISCARD = "discard_recording";
const INSTRUCT = "start_instruction";

/** What an action of `box` lacks, which `box` lacks itself; null where it has
 * no such action. */
export const actionLacks = (
  lack: Extract<Lacks, { kind: "step" | "recording" }>,
  box: DrawnBox,
  around: Around,
): string | null => {
  const { drawn, editing, t } = around;
  const say = (name: string, words: Record<string, string>) =>
    t(
      `${N}.${name}`,
      Object.fromEntries(
        Object.entries(words).map(([key, word]) => [key, inQuotes(word)]),
      ),
    );
  // Its name in the file, whatever the type calls it.
  const lacking = String(lack.action);
  const exit = exitOf(box, editing);
  const steps = exit ? stepsOf(exit) : [];
  const all = steps.flatMap((step, at) => (step.do === lacking ? at : []));
  if (!exit || all.length === 0) return null;
  const phase = phaseOf(exit);
  const names = namesOf(steps, phase, around);
  const missing = (action: string) =>
    namesOf([{ do: action }], phase, around)[0];
  const at = all[0];
  // What the form shows for it: recognition and History are part of the end.
  const ends = steps.findIndex((step) => step.do === FINISH);
  const shown = standsInNoBox(steps[at]) && ends >= 0 ? ends : at;
  const action = names[shown];
  const again = (which = action) => say("step.again", { action: which });
  const needs = (need: string) =>
    say("step.needs", { action, need: missing(need) });
  const beside = (other: number) =>
    say("step.beside", { action, other: names[other] });
  const before = (...actions: string[]) =>
    steps.findIndex((step, i) => i < at && actions.includes(step.do));
  const twice = () => say("step.twice", { action });
  const afterOne = (other: number) =>
    say("step.after", { action, before: names[other] });
  const circle = drawnName(box.from, drawn, t, "in");
  const unrecorded = () =>
    t(`${N}.${phase === "rest" ? "noRecording" : "notAlwaysRecording"}`, {
      action: inQuotes(action),
      circle,
    });

  if (lack.kind === "recording") {
    if (all.length > 1 && lacking === FINISH) return twice();
    const over = before(FINISH, DISCARD);
    if (over >= 0) return afterOne(over);
    if (phase !== "rest" && lacking === "reveal_recording")
      return say("alreadyShown", { action });
    return phase === "ahead" && lacking === FINISH
      ? needs("reveal_recording")
      : unrecorded();
  }
  switch (lack.need) {
    case "key":
    case "text":
      return say(`step.${lack.need}`, { action });
    case FINISH:
    case "recognize":
    case "history": {
      const dropped = before(DISCARD);
      if (dropped >= 0) return afterOne(dropped);
      // Recognition or History went from the end, or the names aren't checked
      // right after it.
      if (ends >= 0)
        return again(lacking === CHECK_NAMES ? action : names[ends]);
      return phase === "rest" ? unrecorded() : needs(FINISH);
    }
    case DISCARD:
      return phase === "rest" ? unrecorded() : needs(DISCARD);
    case "insert": {
      const other = steps.findIndex((step) => step.do === "clipboard");
      return other >= 0 && steps.some((step) => step.do === "insert")
        ? beside(other)
        : needs("insert");
    }
    case "insert_or_clipboard": {
      const other = steps.findIndex(
        (step) => step.do === (lacking === "insert" ? "clipboard" : "insert"),
      );
      return all.length > 1 || other < 0 ? twice() : beside(other);
    }
    case "not_on_to_instruction": {
      if (lacking !== INSTRUCT) {
        const on = before(INSTRUCT);
        return on >= 0 ? afterOne(on) : again();
      }
      if (all.length > 1) return twice();
      const given = before("insert", "clipboard");
      return given >= 0 ? beside(given) : again();
    }
    case "text_recording":
    case "instruction_recording":
      return lacking.startsWith(POST_PROCESS) || ends < 0
        ? again()
        : afterOne(ends);
    case "once":
      return standsInNoBox(steps[at]) ? again() : twice();
    default:
      return say("step.other", { action });
  }
};

/** That the recording would go on after `box`, or that it begins one where one
 * runs, which it lacks itself. */
export const recordingGoesOn = (box: DrawnBox, around: Around): string => {
  const { drawn, editing, t } = around;
  const exit = exitOf(box, editing);
  const phase = exit ? phaseOf(exit) : "text";
  const steps = exit ? stepsOf(exit) : [];
  const starts = steps.findIndex(({ do: does }) => does.startsWith("start_"));
  if (starts >= 0 && phase !== "rest")
    return t(`${N}.recordsAlready`, {
      action: namesOf(steps, phase, around)[starts],
      circle: drawnName(box.from, drawn, t, "in"),
    });
  // By what runs once the box did what it does.
  const [finish, discard] = [FINISH, DISCARD].map(
    (action) =>
      namesOf([...steps, { do: action }], phase, around)[steps.length],
  );
  return t(`${N}.endOfRecording`, { finish, discard });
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

/** Whether anything that happens leads to the state `box` leaves. */
const isComeTo = (box: DrawnBox, { drawn, editing }: Around): boolean => {
  const circles = circleNumbered(drawn, box.from)?.circles ?? [];
  return (
    box.from === 0 ||
    editing.exits.some(
      ({ from, to, on }) =>
        on === "command" && circles.includes(to) && !circles.includes(from),
    ) ||
    drawn.boxes.some(
      ({ from, to, lacks }) =>
        to === box.from &&
        from !== box.from &&
        !lacks?.some(({ kind }) => kind === "never-happens"),
    )
  );
};

/** Why what `box` waits for never happens there: which keys are down instead,
 * as the program knows them, and never which one was meant. */
export const neverHappens = (box: DrawnBox, around: Around): string => {
  const { drawn, editing, os, t, language } = around;
  const never = (name: string, words: Record<string, string>) =>
    t(`${N}.never.${name}`, words);
  const nobodyComes = () =>
    never("nobodyComes", { circle: drawnName(box.from, drawn, t, "to") });
  const exit = exitOf(box, editing);
  const keys = exit?.keys ?? box.key;
  if (!exit || keys === OTHER_KEY) return nobodyComes();
  const key = formatKeyCombination(box.names || keys, os, t);
  const down = downAt(exit, box, around);
  const own = down.filter((one) => isKey(one.keys, keys));
  if (box.on === "press" && (own.length > 0 || isComeTo(box, around)))
    return never("press", { key });
  if (box.on === "time" && own.length > 0 && own.every(({ held }) => held))
    return never("holdOver", { key });
  // Its key would be down, but the way there itself doesn't run.
  if (box.on === "press" || own.length > 0) return nobodyComes();
  if (down.length === 0)
    return isComeTo(box, around) ? never("none", { key }) : nobodyComes();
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
