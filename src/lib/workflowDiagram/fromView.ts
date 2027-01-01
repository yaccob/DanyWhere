/**
 * The program's view of a workflow (`get_workflow_view`,
 * `danywhere_core::workflow::view`) as the drawer reads it: the states and
 * transitions as they come, the keys named as the system names them, and
 * in each box only what happens (user, 2026-12-16, 23:47: "Ohne die
 * Textbausteine in den Kästen"), one action per step, what it is done with
 * below it. An end finishes its
 * recording, the text recording or the instruction recording, and says
 * so; recognizing and History, which every end does, stand in no box.
 * What becomes of the pieces stands once for the whole workflow, and in a
 * box only where its key differs. These are the one place the steps
 * become words: a script that draws a pattern takes them from here.
 */
import type {
  CircleName,
  Lacks,
  PieceRuleView,
  PiecesView,
  StatePhase,
  WorkflowStep,
  WorkflowTap,
  WorkflowTransition,
  WorkflowView,
} from "@/bindings";
import { mainKeyOf, shareMainKey } from "@/lib/keyPress";
import { either, marked, unmarked } from "@/lib/keyedText";
import {
  formatKeyCombination,
  modifierNames,
  type OSType,
} from "@/lib/utils/keyboard";
import { combosOf } from "./draw";
import type {
  DrawAction,
  DrawTransition,
  DrawWords,
  Graph,
  KeyNames,
  LackedRelease,
  Moves,
} from "./draw";

/** The translation function the words come from. */
export type T = (key: string, options?: Record<string, unknown>) => string;

/** The key any key no exit names stands for. */
export const OTHER_KEY = "other";
/** The key of its own box, which "press a key" can press. */
export const PRESSED_KEY = "pressed";

/** The key a box is on, "" for any other: which one that is nobody knows before
 * it is pressed; none for a command. */
export const keyOfBox = (box: { on: string; keys: string | null }) => {
  if (box.on === "command") return null;
  return box.keys === OTHER_KEY ? "" : box.keys;
};

/** The keys as the system names them, as the key fields do. */
export function keyNames(os: OSType, t: T): KeyNames {
  const modOrder = modifierNames(os).flatMap((m) => [
    m,
    `${m}_left`,
    `${m}_right`,
  ]);
  const isModifier = (part: string) => modOrder.includes(part);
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
    modOrder,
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
    tap: (name) => t("settings.workflow.drawing.tap", { key: name }),
    either,
    moves: {
      press: t("settings.workflow.edit.events.press"),
      release: t("settings.workflow.edit.events.release"),
      time: t("settings.workflow.possible.events.time"),
      tap: t("settings.workflow.possible.events.tap"),
    },
    otherKey: t("settings.workflow.drawing.otherKey"),
  };
}

/** What an action does that presses `key`, with that key marked: behind the
 * action's name, whatever the order of the words. */
const pressing = (key: string, own: string | null, t: T): string => {
  const isOwn = key === PRESSED_KEY;
  const name = t(
    `settings.workflow.box.actions.${isOwn ? "send_pressed_key" : "send_key"}`,
  );
  const keys = isOwn ? own : key;
  return keys
    ? t("settings.workflow.box.ownValue", { name, value: marked(keys) })
    : name;
};

/** A text a step types, as the box names it. */
function typed(text: string, t: T): string {
  if (text === " ") return t("settings.workflow.steps.space");
  if (text === "\n\n") return t("settings.workflow.steps.paragraph");
  if (text === "\n") return t("settings.workflow.steps.newLine");
  return t("settings.workflow.steps.typeText", { text });
}

/** Where a rule of an exit differs from the workflow's, in words: which
 * pieces go along, and what becomes of them after it (left active, which is
 * nothing done, among what goes along). */
function piecesWords(
  own: PiecesView | undefined,
  all: PiecesView,
  t: T,
): { along: string[]; after: string[] } {
  const along: string[] = [];
  const after: string[] = [];
  if (!own) return { along, after };
  const differs = (
    kind: "text" | "context",
    a: PieceRuleView,
    b: PieceRuleView,
  ) => {
    if (a.along !== b.along)
      along.push(
        t(`settings.workflow.steps.${kind}${a.along ? "Along" : "NotAlong"}`),
      );
    if (a.along && a.after !== b.after)
      (a.after === "kept" ? along : after).push(
        t(`settings.workflow.steps.${kind}After.${a.after}`, {
          defaultValue: a.after,
        }),
      );
  };
  differs("text", own.text, all.text);
  differs("context", own.context, all.context);
  return { along, after };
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

/** What runs, as the picture's words take it. */
export const phaseShown = (runs: StatePhase): Phase =>
  runs === "secret" ? "ahead" : runs === "idle" ? "rest" : runs;

/**
 * What a transition does, one action per step, in the order the steps run:
 * the recordings started, shown, discarded and finished by name, the
 * keys let through, then what becomes of the text. Recognizing and
 * History happen at every end and stand in no box; the end says so by
 * finishing its recording. Nothing is left out: a box that discards,
 * lets a key through and starts anew says all three. And nothing is said
 * where DanyWhere does nothing: a recording no step ends runs on (user,
 * 2026-12-27).
 */
export function stepActions(
  steps: WorkflowStep[],
  from: Phase,
  view: Pick<WorkflowView, "prompts">,
  os: OSType,
  t: T,
  valueWords?: ValueWords,
  own: string | null = null,
): DrawAction[] {
  const actions = actionsOfSteps(
    steps,
    from,
    view,
    os,
    t,
    valueWords,
    own,
  ).filter((one) => one !== null);
  // What two steps say alike stands in the box once.
  const seen = new Set<string>();
  return actions.filter((action) => {
    const line = inOneLine(action, t);
    return !seen.has(line) && seen.add(line);
  });
}

/** An action and what it is done with on one line, for the list beside the
 * picture and a screen reader: "post-process (with the instruction)".
 * `marks`: with the key it presses marked, to be drawn as caps. */
export const inOneLine = (action: DrawAction, t: T, marks = false): string => {
  const does = (marks && action.says) || action.does;
  return action.with.length
    ? `${does} (${action.with.join(t("settings.workflow.steps.separator"))})`
    : does;
};

/**
 * Each step as one action with what it is done with, for the field in which
 * the page changes them: the picture's words for it; null for one that
 * stands in no box (recognizing, History), but where it has values of its
 * own. One action each, whatever it is done with (user, 2026-12-27: with or
 * without earlier dictations is no action, there is one post-processing).
 * `own`: the key of the box.
 */
export function actionsOfSteps(
  steps: WorkflowStep[],
  from: Phase,
  view: Pick<WorkflowView, "prompts">,
  os: OSType,
  t: T,
  valueWords?: ValueWords,
  own: string | null = null,
): (DrawAction | null)[] {
  const word = (key: string, options?: Record<string, unknown>) =>
    t(`settings.workflow.steps.${key}`, options);
  const inserts = steps.some((step) => step.action === "insert");
  const passed = steps.filter((step) => step.action === "pass_key").length;
  const prompt = (id: string) =>
    view.prompts.find((p) => p.id === id)?.name ?? id;
  let phase = from;
  /** The recording finished here was the instruction's: post-processing
   * follows it, whichever of its two names the step has. */
  let instructed = false;
  const doesOf = (step: WorkflowStep): string | null => {
    switch (step.action) {
      case "start_recording":
        return word("startText");
      case "start_secret":
        return word("startTextAhead");
      case "reveal_recording":
        return word("showText");
      case "discard_recording":
        return word(
          phase === "instruction" ? "discardRecording" : "discardText",
        );
      case "pass_key":
        return word(passed >= 2 ? "passBothKeys" : "passKey");
      case "stop_recording":
        return word(
          phase === "instruction" ? "finishInstruction" : "finishText",
        );
      case "start_instruction":
        return word("startInstruction");
      case "post_process":
      case "post_process_with_instruction":
        return word("postProcess");
      case "insert":
        return word("insert");
      case "clipboard":
        return inserts ? null : word("clipboard");
      case "type_text":
        return step.text ? typed(step.text, t) : null;
      case "send_key":
        return step.key ? pressing(step.key, own, t) : null;
      case "append_typed":
        return t("settings.workflow.box.actions.append_typed");
      case "check_names":
        return word("checkNames");
      case "recognize":
      case "history":
        return null;
      default:
        return word("unknown", { name: step.action });
    }
  };
  const withOf = (step: WorkflowStep): string[] => {
    const along: string[] = [];
    if (POST_PROCESSING.has(step.action)) {
      if (instructed || step.action === "post_process_with_instruction")
        along.push(word("withInstruction"));
      if (step.prompt_id !== null)
        along.push(word("withPrompt", { prompt: prompt(step.prompt_id) }));
      if (step.earlier_dictations !== null)
        along.push(
          word(step.earlier_dictations ? "withEarlier" : "withoutEarlier"),
        );
    }
    // Where the step differs from the workflow's defaults (W11).
    for (const own of step.values ?? [])
      along.push(
        word("ownValue", {
          name: valueWords?.name(own.name) ?? own.name,
          value: valueWords?.value(own.name, own.json) ?? own.json,
        }),
      );
    return along;
  };
  return steps.map((step) => {
    const does = doesOf(step);
    const along = withOf(step);
    if (step.action === "stop_recording") instructed = phase === "instruction";
    phase = PHASE_AFTER[step.action] ?? phase;
    if (does !== null)
      return {
        does: unmarked(does, (keys) => formatKeyCombination(keys, os, t)),
        with: along,
        ...(step.action === "send_key" && { says: does }),
      };
    // Its name, where the box says something of it all the same.
    return along.length
      ? {
          does: t(`settings.workflow.box.actions.${step.action}`, {
            defaultValue: step.action,
          }),
          with: along,
        }
      : null;
  });
}

const POST_PROCESSING = new Set([
  "post_process",
  "post_process_with_instruction",
]);

/** The actions with the pieces an exit takes along otherwise than the
 * workflow: they go with the request where it post-processes, else with the
 * text it delivers. */
function withPieces(
  actions: DrawAction[],
  { along, after }: ReturnType<typeof piecesWords>,
  t: T,
): DrawAction[] {
  const own = after.map((does) => ({ does, with: [] }));
  if (!along.length) return [...actions, ...own];
  const all = actions.length
    ? actions
    : [{ does: along[0], with: along.slice(1) }];
  if (!actions.length) return [...all, ...own];
  const [found = -1] = [
    "postProcess",
    "insert",
    "clipboard",
    "finishText",
    "finishInstruction",
  ]
    .map((key) => t(`settings.workflow.steps.${key}`))
    .map((word) => actions.findIndex(({ does }) => does === word))
    .filter((place) => place >= 0);
  const at = found < 0 ? actions.length - 1 : found;
  return [
    ...actions.map((action, i) =>
      i === at ? { ...action, with: [...action.with, ...along] } : action,
    ),
    ...own,
  ];
}

/** How a step's own value is named in the picture: the field's name and
 * its value (given as JSON) as the page names them; without it, as
 * stored. */
export interface ValueWords {
  name: (field: string) => string;
  value: (field: string, json: string) => string;
}

/** Which state shows `circle` with the fewest keys down; -1 where none does. */
function withFewestDown(
  states: WorkflowView["diagram"]["states"],
  circle: number,
): number {
  let at = -1;
  states.forEach((state, i) => {
    if (state.circle !== circle) return;
    if (at < 0 || state.held.length < states[at].held.length) at = i;
  });
  return at;
}

/** The states that bear the name of the circle they show: the one with the
 * fewest keys down, so that a circle entered by a press has its name once,
 * where the key is up again (user, 2026-12-27). */
function namedStates(
  states: WorkflowView["diagram"]["states"],
  names: readonly CircleName[],
): Map<number, string> {
  const named = new Map<number, string>();
  for (const { circle, name } of names) {
    const at = withFewestDown(states, circle);
    if (at >= 0) named.set(at, name);
  }
  return named;
}

/** The keys whose release `lack` misses in its state: of a recording that
 * nothing ends too, where keys are down that could. */
export const keysMissed = (lack: Lacks): readonly string[] =>
  lack.kind === "release" || lack.kind === "end-of-recording" ? lack.keys : [];

/** `keys`, down in the state `at`, as the presses of `ways` have them, those that
 * lead there before all others: together those any of which one press is on. */
export const pressedTogether = (
  keys: readonly string[],
  at: number | null,
  ways: readonly Pick<DrawTransition, "on" | "key" | "more" | "to">[],
): string[][] => {
  if (keys.length === 0) return [];
  const [together = [keys[0]]] = [true, false].flatMap((isInto) =>
    ways
      .filter(({ on, to }) => on !== "release" && (to === at) === isInto)
      .map((way) => combosOf(way).filter((key) => keys.includes(key)))
      .filter((those) => those.includes(keys[0]))
      .sort((a, b) => b.length - a.length),
  );
  const left = keys.filter((key) => !together.includes(key));
  return [together, ...pressedTogether(left, at, ways)];
};

/** Every state from `first` on, the nearest first. */
function statesFrom(
  first: number,
  ways: readonly Pick<DrawTransition, "from" | "to">[],
): ReadonlySet<number> {
  const found = new Set([first]);
  for (const state of found)
    for (const { from, to } of ways)
      if (from === state && to !== null) found.add(to);
  return found;
}

/** A way of a picture, by its states' numbers there; null for rest. */
type LackingWay = Pick<
  DrawTransition,
  "from" | "to" | "on" | "key" | "more" | "lacks"
>;

/**
 * The releases missing by `lack` of `way`, each with the state of the picture it
 * is missing in. This is the one place that says which, asked once for each way
 * as the graph is made (`DrawTransition.releases`): a state of the workflow is
 * drawn once for each recording it is come to with, so it is the one that a
 * way with the same lack leads straight into, before others one on which the key
 * goes down, and of several the first that `way` comes to. `shows`: whether a
 * state of the picture shows one of the workflow's.
 */
export function releasesLacked(
  lack: Lacks,
  way: LackingWay,
  ways: readonly LackingWay[],
  shows: (state: number, circle: number) => boolean,
): { from: number; keys: string }[] {
  const missed = keysMissed(lack);
  if (missed.length === 0 || !("state" in lack)) return [];
  const isThere = (state: number) => shows(state, lack.state);
  const comesTo = way.to === null ? [] : [...statesFrom(way.to, ways)];
  const all = ways.flatMap(({ from, to }) =>
    to === null ? [from] : [from, to],
  );
  return missed.flatMap((keys) => {
    const isSame = (one: Lacks) =>
      "state" in one &&
      one.state === lack.state &&
      keysMissed(one).includes(keys);
    const into = ways.filter(
      ({ to, lacks }) => to !== null && isThere(to) && lacks?.some(isSame),
    );
    const down = into.filter(
      ({ on, key, more }) =>
        (on === "press" || on === "time") &&
        shareMainKey(combosOf({ key, more }), [keys]),
    );
    const first = (those: LackingWay[]) =>
      comesTo.find((state) => those.some(({ to }) => to === state));
    const from =
      first(down) ?? first(into) ?? [...comesTo, ...all].find(isThere);
    return from === undefined ? [] : [{ from, keys }];
  });
}

/** What the program says an exit lacks at the state of the picture at `at`, by
 * its place among the diagram's states; nothing where it runs there. `of`: what
 * that one of its combinations lacks, while others run. */
export function lacksOf(
  {
    diagram: { states, transitions },
    not_running,
  }: Pick<WorkflowView, "diagram" | "not_running">,
  of?: string,
): (exit: string, at: number) => readonly Lacks[] {
  const placeOf = (
    circle: number,
    down: readonly string[],
    phase: StatePhase,
  ) => JSON.stringify([circle, phase, ...[...down].sort()]);
  // A state no key leads to from rest is drawn as if nothing ran there, whatever
  // a command that does records.
  const byKeys = new Set(
    [...statesFrom(0, transitions)].map((at) => states[at].circle),
  );
  const lacks = new Map(
    not_running
      .filter(({ keys }) => keys === of)
      .map((one) => [
        // Where nobody comes no key is down, though the picture may show one.
        !byKeys.has(one.state) ||
        one.lacks.some(({ kind }) => kind === "nobody-comes")
          ? one.id
          : `${one.id} ${placeOf(one.state, one.down, one.phase)}`,
        one.lacks,
      ]),
  );
  return (exit, at) => {
    const { circle, held, phase } = states[at];
    return (
      lacks.get(`${exit} ${placeOf(circle, held, phase)}`) ??
      lacks.get(exit) ??
      []
    );
  };
}

/** What becomes of the key of those of `exits` that do nothing and stay, in
 * their box and as its field `says` it, with the end that it keeps off there;
 * where that isn't the same for all its keys, of which of them. */
export const ignoredWords = (
  { ignored = [] }: Pick<WorkflowView, "ignored">,
  exits: readonly (string | null)[],
  where: "box" | "says",
  os: OSType,
  t: T,
): string[] => {
  const word = (key: string, options?: Record<string, unknown>) =>
    t(`settings.workflow.ignored.${key}`, options);
  const named = (keys: string) => formatKeyCombination(keys, os, t);
  const own = ignored.filter(({ exit }) => exits.includes(exit));
  const goes = own.map((one) => word(`${where}.${one.goes}`));
  const all = [...new Set(goes)].map((value, _, { length }) => {
    const of = own.filter((_, i) => goes[i] === value).map(({ keys }) => keys);
    const name = either(of.map(named));
    return length > 1
      ? t("settings.workflow.box.ownValue", { name, value })
      : value;
  });
  const ends = own.flatMap(({ keeps_off }) => keeps_off ?? []);
  const kept = ends.map(({ keys, while_down }) => {
    const press = t("settings.workflow.drawing.press", { key: named(keys) });
    const box = t("settings.workflow.possible.quoted", { text: press });
    return word("keepsOff", { box, keys: named(while_down) });
  });
  return where === "box" ? all : [...all, ...kept];
};

/** A transition as the drawer takes it, with its lines. */
export type LinedTransition = DrawTransition & {
  /** What it does, one step per line (the drawer's `steps`). */
  steps: string[];
  actions: DrawAction[];
};

/** The drawer's graph of a view, with its lines. */
interface LinedGraph extends Graph {
  trans: LinedTransition[];
}

/** `graph` as the compact picture has it: the core says which press and which
 * release are a tap and what its key does held (`WorkflowView.taps`). The state
 * in between goes, and each of the two leaves the state of the press. */
function compacted(
  graph: LinedGraph,
  taps: readonly WorkflowTap[],
): LinedGraph {
  const inBetween = new Set(taps.map(({ state }) => state));
  const kept = graph.states.flatMap((_, i) => (inBetween.has(i) ? [] : [i]));
  const place = new Map(kept.map((state, i) => [state, i]));
  /** What the press at `index` comes to by the box `after`. */
  const from = (index: number, after: number, on: Moves): LinedTransition => {
    const press = graph.trans[index];
    // Nobody comes to it only where the press doesn't run, which says why.
    const own = graph.trans[after].lacks?.filter(
      ({ kind }) => kind !== "nobody-comes",
    );
    const { lacks, releases } = own?.length
      ? { ...graph.trans[after], lacks: own }
      : press;
    return {
      ...graph.trans[after],
      from: press.from,
      pressed: press.exit,
      on,
      key: press.key,
      more: press.more,
      // A key more at its release does no harm.
      stopped: (press.stopped ?? graph.trans[after].stopped)?.filter(
        ({ keys }) => combosOf(press).includes(keys),
      ),
      muted: press.muted,
      dead: press.dead || graph.trans[after].dead,
      lacks,
      releases,
    };
  };
  const begun = new Map(
    taps.flatMap(({ presses, release, hold }) =>
      presses.map((press) => [
        press,
        [
          from(press, release, "tap"),
          ...(hold === null ? [] : [from(press, hold, "time")]),
        ],
      ]),
    ),
  );
  return {
    states: kept.map((state) => graph.states[state]),
    trans: graph.trans
      .flatMap((way, i) =>
        inBetween.has(way.from) ? [] : (begun.get(i) ?? [way]),
      )
      .map((way) => ({
        ...way,
        from: place.get(way.from)!,
        to: way.to === null ? null : place.get(way.to)!,
        ...(way.releases && {
          releases: way.releases.flatMap((one) => {
            const from = place.get(one.from);
            return from === undefined ? [] : [{ ...one, from }];
          }),
        }),
      })),
  };
}

/** The view as the drawer's graph; `compact`: with a tap and a hold as one box
 * each where pressing the key does nothing yet. */
export function graphOf(
  view: WorkflowView,
  os: OSType,
  t: T,
  valueWords?: ValueWords,
  names: readonly CircleName[] = [],
  compact = false,
): LinedGraph {
  const unregistered = new Set(view.unregistered);
  const deadStates = new Set(view.unreached_states);
  const deadTransitions = new Set(view.unreached_transitions);
  const own = new Map(view.exit_pieces.map((e) => [e.exit, e.pieces]));
  const phases = view.diagram.states.map(({ phase }) => phaseShown(phase));
  const named = namedStates(view.diagram.states, names);
  const lacks = lacksOf(view);
  const taps = view.taps ?? [];
  const tapped = new Set(taps.map(({ release }) => release));
  const { states, transitions } = view.diagram;
  const oneOf = states.map(({ one_of }) =>
    one_of?.map((group) => group.map(({ keys }) => keys)),
  );
  /** The key an action of the exit presses that presses the pressed one: as it
   * was pressed on every way there; "" where one of several was. */
  const ownOf = ({ exit, on, keys, more }: WorkflowTransition) => {
    if (more) return "";
    if (on === "press") return keyOfBox({ on, keys });
    const pressed = new Set(
      transitions
        .filter((way) => way.exit === exit)
        .flatMap(({ from }) => [
          ...states[from].held,
          ...(oneOf[from]?.flat() ?? []),
        ])
        .filter((down) => mainKeyOf(down) === mainKeyOf(keys)),
    );
    return pressed.size > 1 ? "" : ([...pressed][0] ?? keys);
  };
  /** Those of its combinations that don't work here, and why. */
  const stoppedOf = ({ exit, from, ...way }: WorkflowTransition) =>
    combosOf({ key: way.keys, more: way.more?.map(({ keys }) => keys) })
      .map((keys) => ({
        keys,
        lacks: [
          ...(view.unregistered_keys?.some(
            (one) => one.exit === exit && one.keys === keys,
          )
            ? [{ kind: "fault", code: "not-on-this-system", exit } as Lacks]
            : []),
          ...lacksOf(view, keys)(exit ?? "", from),
        ],
      }))
      .filter((one) => one.lacks.length > 0);
  const lined = transitions.map((transition, index) => {
    const pressed = ownOf(transition);
    const more = transition.more?.map(({ keys }) => keys);
    const stopped = more ? stoppedOf(transition) : [];
    const actions = withPieces(
      stepActions(
        transition.steps,
        phases[transition.from],
        view,
        os,
        t,
        valueWords,
        pressed,
      ),
      piecesWords(
        transition.exit ? own.get(transition.exit) : undefined,
        view.pieces,
        t,
      ),
      t,
    );
    const lines = actions.map((action) => inOneLine(action, t));
    const before = phases[transition.from];
    const lack = [...lacks(transition.exit ?? "", transition.from)];
    const after = transition.steps.reduce(
      (phase, step) => PHASE_AFTER[step.action] ?? phase,
      before,
    );
    const muted =
      transition.on === "press" &&
      transition.exit !== null &&
      unregistered.has(transition.exit);
    return {
      from: transition.from,
      on: transition.on,
      key: transition.keys,
      ...(more && { more }),
      ...(stopped.length > 0 && { stopped }),
      own: pressed,
      other: transition.on === "press" && transition.keys === OTHER_KEY,
      to: transition.to,
      sig: JSON.stringify([transition.steps, lines]),
      text:
        lines.join(t("settings.workflow.steps.separator")) ||
        ignoredWords(view, [transition.exit], "box", os, t).join("\n"),
      steps: lines,
      actions,
      muted,
      dead: deadTransitions.has(index),
      ...(lack.length > 0 && { lacks: lack }),
      exit: transition.exit,
      ...(tapped.has(index) && { tap: true }),
      ...((before === "rest") !== (after === "rest") && {
        recording: before === "rest" ? ("begins" as const) : ("ends" as const),
      }),
    };
  });
  const missed = lined.map((way) =>
    [
      ...(way.lacks ?? []),
      ...(way.stopped ?? []).flatMap(({ lacks }) => lacks),
    ].flatMap((lack) =>
      releasesLacked(
        lack,
        way,
        lined,
        (state, circle) => states[state].circle === circle,
      ),
    ),
  );
  // Each place once, whichever ways lack it, and one for all the keys any of
  // which one press is on.
  const all = missed.flat();
  const places = [...new Set(all.map(({ from }) => from))].flatMap((from) => {
    const keys = all.flatMap((one) => (one.from === from ? one.keys : []));
    return pressedTogether(keys, from, lined).map(
      ([key, ...more]): LinedTransition => ({
        from,
        on: "release",
        key,
        ...(more.length > 0 && { more }),
        other: false,
        to: null,
        sig: "missing release",
        text: "",
        steps: [],
        actions: [],
        muted: false,
        dead: deadStates.has(from),
        missing: true,
      }),
    );
  });
  const ways = lined.map((way, at): LinedTransition => {
    const releases = places
      .filter((place) =>
        missed[at].some(
          ({ from, keys }) =>
            from === place.from && combosOf(place).includes(keys),
        ),
      )
      .map(({ from, key, more }) => ({ from, keys: key, more }));
    return releases.length > 0 ? { ...way, releases } : way;
  });
  const graph: LinedGraph = {
    states: view.diagram.states.map((state, index) => ({
      held: state.held,
      circle: state.circle,
      ...(state.number == null ? {} : { called: state.number }),
      name: named.get(index),
      oneOf: oneOf[index],
      phase: state.phase,
      dead: deadStates.has(index),
    })),
    trans: [...ways, ...places],
  };
  return compact ? compacted(graph, taps) : graph;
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
