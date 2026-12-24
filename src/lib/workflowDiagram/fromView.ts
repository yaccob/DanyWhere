/**
 * The program's view of a workflow (`get_workflow_view`,
 * `danywhere_core::workflow::view`) as the drawer reads it: the states and
 * transitions as they come, the keys named as the system names them, and
 * in each box only what happens (user, 2026-12-16, 23:47: "Ohne die
 * Textbausteine in den Kästen"), one step per line. An end finishes its
 * recording, the text recording or the instruction recording, and says
 * so; recognizing and History, which every end does, stand in no box.
 * What becomes of the pieces stands once for the whole workflow, and in a
 * box only where its key differs. These are the one place the steps
 * become words: a script that draws a pattern takes them from here.
 */
import type {
  CircleName,
  PieceRuleView,
  PiecesView,
  WorkflowStep,
  WorkflowTransition,
  WorkflowView,
} from "@/bindings";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { DrawTransition, DrawWords, Graph, KeyNames } from "./draw";

/** The translation function the words come from. */
export type T = (key: string, options?: Record<string, unknown>) => string;

/** The key any key no exit names stands for. */
export const OTHER_KEY = "other";

const MODIFIERS = new Set([
  "fn",
  "function",
  "ctrl",
  "control",
  "option",
  "opt",
  "alt",
  "shift",
  "command",
  "cmd",
  "meta",
  "super",
  "win",
  "windows",
]);

const isModifier = (part: string) =>
  MODIFIERS.has(part.replace(/_(left|right)$/, ""));

/** The keys as the system names them, as the key fields do. */
export function keyNames(os: OSType, t: T): KeyNames {
  return {
    parts(key) {
      const parts = key
        .split("+")
        .map((part) => part.trim().toLowerCase())
        .filter((part) => part);
      const mods = parts.filter(isModifier);
      const main = parts.filter((part) => !isModifier(part)).join("+");
      return { mods, main };
    },
    modOrder: [...MODIFIERS].flatMap((m) => [m, `${m}_left`, `${m}_right`]),
    name(mods, main) {
      return formatKeyCombination(
        [...mods, main].filter((p) => p).join("+"),
        os,
        t,
      );
    },
  };
}

/** The drawing's words in the app's language. */
export function drawWords(view: WorkflowView, os: OSType, t: T): DrawWords {
  return {
    title: t("settings.workflow.drawing.title"),
    corner: view.cancel_keys
      ? t("settings.workflow.drawing.corner", {
          key: formatKeyCombination(view.cancel_keys, os, t),
        })
      : "",
    press: (name) => t("settings.workflow.drawing.press", { key: name }),
    release: (name) => t("settings.workflow.drawing.release", { key: name }),
    hold: (name) => t("settings.workflow.drawing.hold", { key: name }),
    otherKey: t("settings.workflow.drawing.otherKey"),
  };
}

/** A key a step sends ("Enter", "Shift+Enter") as the box names it. */
function sentKey(key: string, os: OSType, t: T): string {
  const parts = key.split("+").map((part) => part.trim());
  const main = parts.pop() ?? "";
  if (!parts.length) return main;
  const mods = formatKeyCombination(parts.join("+").toLowerCase(), os, t);
  return os === "macos" ? `${mods}${main}` : `${mods}+${main}`;
}

/** A text a step types, as the box names it. */
function typed(text: string, t: T): string {
  if (text === " ") return t("settings.workflow.steps.space");
  if (text === "\n\n") return t("settings.workflow.steps.paragraph");
  if (text === "\n") return t("settings.workflow.steps.newLine");
  return t("settings.workflow.steps.typeText", { text });
}

/** Where a rule of an exit differs from the workflow's, in words. */
function piecesWords(
  own: PiecesView | undefined,
  all: PiecesView,
  t: T,
): string[] {
  if (!own) return [];
  const words: string[] = [];
  const differs = (
    kind: "text" | "context",
    a: PieceRuleView,
    b: PieceRuleView,
  ) => {
    if (a.along !== b.along)
      words.push(
        t(`settings.workflow.steps.${kind}${a.along ? "Along" : "NotAlong"}`),
      );
    if (a.along && a.after !== b.after)
      words.push(
        t(`settings.workflow.steps.${kind}After.${a.after}`, {
          defaultValue: a.after,
        }),
      );
  };
  differs("text", own.text, all.text);
  differs("context", own.context, all.context);
  return words;
}

/**
 * What runs in a circle: nothing (rest), a text recording started ahead
 * by a tap-through hold key, which nobody sees yet, a text recording, or
 * an instruction recording (user, 2026-12-18: "Textaufnahme" and
 * "Anweisungsaufnahme", each started and finished; Escape cancels).
 */
export type Phase = "rest" | "ahead" | "text" | "instruction";

/** The phase each step leaves the recording in, where it changes it. */
const PHASE_AFTER: Record<string, Phase> = {
  start_recording: "text",
  start_secret: "ahead",
  reveal_recording: "text",
  start_instruction: "instruction",
  // Where nothing else starts after it, no recording runs any more: a key
  // may lead to another circle than rest then.
  stop_recording: "rest",
  discard_recording: "rest",
};

/**
 * The phase of each state, by walking from rest along the transitions:
 * a state is in the phase the steps of the first way into it leave.
 * A workflow whose ways into one circle disagree fails its checks
 * (`phase-conflict`).
 */
export function phasesOf(view: WorkflowView): Phase[] {
  const phases: (Phase | undefined)[] = view.diagram.states.map((_, i) =>
    i === 0 ? "rest" : undefined,
  );
  for (let changed = true; changed; ) {
    changed = false;
    for (const transition of view.diagram.transitions) {
      const from = phases[transition.from];
      if (from === undefined || transition.to === null) continue;
      if (phases[transition.to] !== undefined) continue;
      let phase = from;
      for (const step of transition.steps)
        phase = PHASE_AFTER[step.action] ?? phase;
      phases[transition.to] = phase;
      changed = true;
    }
  }
  return phases.map((phase) => phase ?? "rest");
}

/** Where a transition stands, for the words that depend on it. */
export interface Place {
  /** The phase of the circle it leaves. */
  phase: Phase;
  /** A release within its key's hold time that leaves the recording
   * running without the key: the key was tapped, and the recording stays
   * on until an end key comes. */
  locks: boolean;
}

/** Whether `transition` is a tap that locks the recording: a release
 * without steps, out of a circle in which the key's hold time still runs,
 * into another circle of a recording. */
function locks(
  transition: WorkflowTransition,
  view: WorkflowView,
  phase: Phase,
): boolean {
  if (transition.on !== "release" || transition.to === null) return false;
  if (transition.steps.length) return false;
  if (phase !== "text" && phase !== "instruction") return false;
  return view.diagram.transitions.some(
    (other) =>
      other.from === transition.from &&
      other.on === "time" &&
      other.main_key === transition.main_key,
  );
}

/**
 * What a transition does, one line per step, in the order the steps run:
 * the recordings started, shown, discarded and finished by name, the
 * keys let through, then what becomes of the text. Recognizing and
 * History happen at every end and stand in no box; the end says so by
 * finishing its recording. Nothing is left out: a box that discards,
 * lets a key through and starts anew says all three.
 */
export function stepLines(
  steps: WorkflowStep[],
  place: Place,
  view: Pick<WorkflowView, "prompts">,
  os: OSType,
  t: T,
  valueWords?: ValueWords,
): string[] {
  const lines = new Set<string>();
  if (place.locks)
    lines.add(
      t(
        `settings.workflow.steps.${place.phase === "instruction" ? "instructionRuns" : "textRuns"}`,
      ),
    );
  for (const own of linesOfSteps(steps, place.phase, view, os, t, valueWords))
    for (const line of own) lines.add(line);
  return [...lines];
}

/**
 * Each step's own lines, for the field in which the page changes them: the
 * picture's words for it, one that stands in no box (recognizing, History)
 * without any. A line two steps share stands in the picture once.
 */
export function linesOfSteps(
  steps: WorkflowStep[],
  from: Phase,
  view: Pick<WorkflowView, "prompts">,
  os: OSType,
  t: T,
  valueWords?: ValueWords,
): string[][] {
  const word = (key: string, options?: Record<string, unknown>) =>
    t(`settings.workflow.steps.${key}`, options);
  const inserts = steps.some((step) => step.action === "insert");
  const passed = steps.filter((step) => step.action === "pass_key").length;
  const prompt = (id: string | null) =>
    id === null ? null : (view.prompts.find((p) => p.id === id)?.name ?? id);
  let phase = from;
  return steps.map((step) => {
    const lines: string[] = [];
    const add = (line: string) => lines.push(line);
    switch (step.action) {
      case "start_recording":
        add(word("startText"));
        break;
      case "start_secret":
        add(word("startTextAhead"));
        break;
      case "reveal_recording":
        add(word("showText"));
        break;
      case "discard_recording":
        add(word(phase === "instruction" ? "discardRecording" : "discardText"));
        break;
      case "pass_key":
        add(word(passed >= 2 ? "passBothKeys" : "passKey"));
        break;
      case "stop_recording":
        add(word(phase === "instruction" ? "finishInstruction" : "finishText"));
        break;
      case "start_instruction":
        add(word("startInstruction"));
        break;
      case "post_process":
      case "post_process_with_instruction": {
        const name = prompt(step.prompt_id);
        const instruction = step.action === "post_process_with_instruction";
        add(
          name === null
            ? word(instruction ? "postProcessInstruction" : "postProcess")
            : word(
                instruction ? "postProcessInstructionWith" : "postProcessWith",
                { prompt: name },
              ),
        );
        if (step.earlier_dictations !== null)
          add(word(step.earlier_dictations ? "withEarlier" : "withoutEarlier"));
        break;
      }
      case "insert":
        add(word("insert"));
        break;
      case "clipboard":
        if (!inserts) add(word("clipboard"));
        break;
      case "type_text":
        if (step.text) add(typed(step.text, t));
        break;
      case "send_key":
        if (step.key) add(sentKey(step.key, os, t));
        break;
      case "check_names":
        add(word("checkNames"));
        break;
      case "recognize":
      case "history":
        break;
      default:
        add(word("unknown", { name: step.action }));
    }
    // Where the step differs from the workflow's defaults (W11): each
    // value of its own on a line of its own.
    for (const own of step.values ?? [])
      add(
        word("ownValue", {
          name: valueWords?.name(own.name) ?? own.name,
          value: valueWords?.value(own.name, own.json) ?? own.json,
        }),
      );
    phase = PHASE_AFTER[step.action] ?? phase;
    return lines;
  });
}

/** How a step's own value is named in the picture: the field's name and
 * its value (given as JSON) as the page names them; without it, as
 * stored. */
export interface ValueWords {
  name: (field: string) => string;
  value: (field: string, json: string) => string;
}

/** A transition as the drawer takes it, with its lines. */
export type LinedTransition = DrawTransition & {
  /** What it does, one step per line (the drawer's `steps`). */
  steps: string[];
};

/** The view as the drawer's graph. */
export function graphOf(
  view: WorkflowView,
  os: OSType,
  t: T,
  valueWords?: ValueWords,
  names: readonly CircleName[] = [],
): Graph & { trans: LinedTransition[] } {
  const unregistered = new Set(view.unregistered);
  const deadStates = new Set(view.unreached_states);
  const deadTransitions = new Set(view.unreached_transitions);
  const own = new Map(view.exit_pieces.map((e) => [e.exit, e.pieces]));
  const phases = phasesOf(view);
  return {
    states: view.diagram.states.map((state, index) => ({
      held: state.held,
      circle: state.circle,
      name: names.find((one) => one.circle === state.circle)?.name,
      dead: deadStates.has(index),
    })),
    trans: view.diagram.transitions.map((transition, index) => {
      const phase = phases[transition.from];
      const pieces = piecesWords(
        transition.exit ? own.get(transition.exit) : undefined,
        view.pieces,
        t,
      );
      const lines = [
        ...stepLines(
          transition.steps,
          { phase, locks: locks(transition, view, phase) },
          view,
          os,
          t,
          valueWords,
        ),
        ...pieces,
      ];
      const muted =
        transition.on === "press" &&
        transition.exit !== null &&
        unregistered.has(transition.exit);
      return {
        from: transition.from,
        on: transition.on,
        key: transition.keys,
        other: transition.on === "press" && transition.keys === OTHER_KEY,
        to: transition.to,
        sig: JSON.stringify([transition.steps, lines]),
        text: lines.join(t("settings.workflow.steps.separator")),
        steps: lines,
        muted,
        dead: deadTransitions.has(index),
        exit: transition.exit,
      };
    }),
  };
}

/** The keys rest's boxes list first, in the workflow's order. */
export function startOrder(view: WorkflowView): string[] {
  const keys: string[] = [];
  for (const transition of view.diagram.transitions)
    if (
      transition.from === 0 &&
      transition.on === "press" &&
      !keys.includes(transition.keys)
    )
      keys.push(transition.keys);
  return keys;
}
