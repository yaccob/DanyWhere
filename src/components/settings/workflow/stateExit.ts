/**
 * DanyWhere: a new way out of a circle without a recording, rest or one a
 * key switches to, as its field asks for it (`StateExitField`): what the key
 * does there, where it may lead, and the change that adds it. Only what the
 * program carries out as it is drawn is offered: a key switches to another
 * such circle, or it starts a recording, into one the workflow has or into a
 * new one that ends as an end the workflow has does.
 */
import type { WorkflowEditing } from "@/bindings";
import {
  circlesIn,
  endsOf,
  heldIn,
  phaseOfCircle,
  type CirclePhase,
} from "./circleFacts";
import { stepsOf } from "./stepsOfExit";
import { several, type WorkflowEdit } from "./workflowEdits";

/** A new circle, as a target of the form. */
export const NEW = "new";

/** What a key does that only leads to another circle. */
export const SWITCH = "switch";

/** The recordings a key can start, each with what then runs. */
const STARTS: Record<string, CirclePhase> = {
  start_recording: "text",
  start_instruction: "instruction",
  start_secret: "secret",
};

/** The form as far as it is chosen; empty where nothing is, which stands
 * for what the page proposes. */
export interface StateExit {
  on: string;
  keys: string;
  /** `SWITCH`, a step that starts a recording, or the exit it does as. */
  does: string;
  to: string;
  /** The new circle's name. */
  name: string;
  /** The new circle's way out: its key, the end it does as, and where it
   * leads. */
  backKeys: string;
  backLike: string;
  backTo: string;
}

export const NOTHING_CHOSEN: StateExit = {
  on: "press",
  keys: "",
  does: SWITCH,
  to: "",
  name: "",
  backKeys: "",
  backLike: "",
  backTo: "",
};

/** The exit `does` names, for one that does as another of rest does. */
const likeOf = (editing: WorkflowEditing, does: string) =>
  editing.exits.find((exit) => exit.id === does);

/** The recording that runs once the key was pressed; idle where it only
 * switches. */
export const phaseAfter = (
  editing: WorkflowEditing,
  does: string,
): CirclePhase => {
  if (does in STARTS) return STARTS[does];
  const steps = likeOf(editing, does);
  const starts =
    steps && [...stepsOf(steps)].reverse().find((step) => step.do in STARTS);
  return starts ? STARTS[starts.do] : "idle";
};

/** Whether a new circle may be the target: one that only stands, or one of
 * a recording the workflow has an end for. */
const mayBeNew = (editing: WorkflowEditing, does: string) => {
  const phase = phaseAfter(editing, does);
  return phase === "idle" || (does in STARTS && endsOf(editing, phase).length);
};

/** Where the key may lead, for what it does, out of the circles `from`. */
export const targetsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  does: string,
): string[] => [
  ...circlesIn(editing, phaseAfter(editing, does))
    .filter((circle) => !from.includes(circle))
    .map(String),
  ...(mayBeNew(editing, does) ? [NEW] : []),
];

/** What a press can do out of the circles `from`: switch, start a
 * recording that can end, and at rest what its keys do otherwise there (a
 * recording started ahead, a step with values of its own). A key let go of
 * and the hold time only switch. */
export const effectsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  on: string,
): string[] => {
  if (on !== "press") return [SWITCH];
  const starts = ["start_recording", "start_instruction"].filter(
    (does) => targetsOf(editing, from, does).length > 0,
  );
  const seen = new Set<string>();
  const others = from.includes(0)
    ? editing.exits.filter((exit) => {
        const steps = stepsOf(exit);
        const does = JSON.stringify(steps);
        const plain =
          steps.length === 1 &&
          Object.keys(steps[0]).length === 1 &&
          starts.includes(steps[0].do);
        if (exit.from !== 0 || exit.on !== "press" || !steps.length || plain)
          return false;
        if (seen.has(does)) return false;
        seen.add(does);
        return true;
      })
    : [];
  return [SWITCH, ...starts, ...others.map((exit) => exit.id)];
};

/** The target proposed: what the person chose where it still fits. Else a
 * key that switches leads from rest to a new circle, from any other back to
 * rest; a recording started at rest runs as those there are, one started
 * elsewhere in a new circle, which leads back here, since the others end at
 * rest. */
export const targetOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): string => {
  const may = targetsOf(editing, from, form.does);
  if (may.includes(form.to)) return form.to;
  const switches = form.does === SWITCH;
  if (switches && !from.includes(0)) return "0";
  if (may.includes(NEW) && (switches || !from.includes(0))) return NEW;
  const like = likeOf(editing, form.does);
  if (like && may.includes(String(like.to))) return String(like.to);
  return (
    may.find((to) => heldIn(editing, Number(to)).length === 0) ?? may[0] ?? ""
  );
};

/** What the key does so that it can lead to `circle`, clicked in the
 * picture: it starts the recording that runs there, or only switches. */
export const effectInto = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  circle: number,
): string => {
  const phase = phaseOfCircle(editing, circle);
  if (phaseAfter(editing, form.does) === phase) return form.does;
  return (
    effectsOf(editing, from, form.on).find(
      (does) => phaseAfter(editing, does) === phase,
    ) ?? form.does
  );
};

/** The way out of the new circle: the key chosen, else the one that led
 * there; the end chosen, else the first; back to where it came from. */
export const wayBackOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): { keys: string; like: string; to: string } => {
  const ends = endsOf(editing, phaseAfter(editing, form.does));
  const like = ends.find((end) => end.id === form.backLike) ?? ends[0];
  const idle = circlesIn(editing, "idle").map(String);
  return {
    keys: form.backKeys || form.keys,
    like: like?.id ?? "",
    to: idle.includes(form.backTo) ? form.backTo : String(from[0] ?? 0),
  };
};

/** `form` without what is there only as the page proposes it anyway, or
 * doesn't show with the target chosen: what a restart would take. */
export const chosenOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): StateExit => {
  const to = targetOf(editing, from, form);
  const back = (backTo: string) =>
    wayBackOf(editing, from, { ...form, backTo }).to;
  return {
    ...form,
    name: form.name.trim(),
    to: to === targetOf(editing, from, { ...form, to: "" }) ? "" : form.to,
    backTo: to !== NEW || back(form.backTo) === back("") ? "" : form.backTo,
  };
};

/** The change that adds the way out, to each of the circles `from` one box
 * of the picture stands for; null while its key is missing. */
export const addingOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): WorkflowEdit | null => {
  const to = targetOf(editing, from, form);
  if (!form.keys || !to) return null;
  const isNew = to === NEW;
  const like = likeOf(editing, form.does);
  const edits: WorkflowEdit[] = from.map((circle) => ({
    op: "add_exit",
    from: { circle },
    on: form.on,
    keys: form.keys,
    to: isNew ? { new: 0 } : { circle: Number(to) },
    steps:
      form.does in STARTS ? [{ do: form.does }] : like ? stepsOf(like) : [],
    like: like?.id ?? null,
  }));
  if (!isNew) return several(edits);
  const back = wayBackOf(editing, from, form);
  const end = editing.exits.find((exit) => exit.id === back.like);
  edits.push({
    op: "add_exit",
    from: { new: 0 },
    on: "press",
    keys: back.keys,
    to: { circle: Number(back.to) },
    steps: end ? stepsOf(end) : [],
    like: end?.id ?? null,
  });
  const name = form.name.trim();
  if (name && phaseAfter(editing, form.does) === "idle")
    edits.push({ op: "set_circle_name", circle: { new: 0 }, name });
  return several(edits);
};
