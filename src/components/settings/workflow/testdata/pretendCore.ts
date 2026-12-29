// The program's side of the page "Workflow" as far as the form of a new exit
// needs it: a workflow made of the changes the page hands over, which keys
// are down in each of its states (`keys_at`), and its diagram. It refuses
// what the program refuses of a key that is down. What a box can do, and what
// runs then, it asks where the page does (`boxActions.ts`), which one table of
// cases holds to the core's checks (`box_actions_cases.json`). For tests and
// pictures of the page only; what the program really does its own tests hold.
import type {
  CircleName,
  EditableExit,
  JsonValue,
  KeyDownAt,
  KeysAt,
  Result,
  Told,
  StateWithoutRest,
  WorkflowEditing,
  WorkflowForeseen,
  WorkflowMoves,
  WorkflowTransition,
  WorkflowView,
} from "@/bindings";
import { identicalPress, mainKeyOf as readMainKey } from "@/lib/keyPress";
import { endsFrom, withoutEndIn } from "./afterEdit";
import { phaseThrough, stands } from "../boxActions";
import { onlyWaits, phaseOfCircle, type CirclePhase } from "../circleFacts";
import { asDrawn, stepsOf } from "../stepsOfExit";
import type { WorkflowEdit, WorkflowTarget } from "../workflowEdits";

interface Down {
  keys: string;
  held: boolean;
}
/** A state with the keys that are down in it. */
export interface Place {
  circle: number;
  down: Down[];
}

/** Read once for each combination: a large workflow asks for a few of them
 * hundreds of thousands of times. */
const mainKeys = new Map<string, string>();
const mainKeyOf = (keys: string): string => {
  const known = mainKeys.get(keys);
  if (known !== undefined) return known;
  const read = readMainKey(keys);
  mainKeys.set(keys, read);
  return read;
};

const mainName = (keys: string) => {
  const main = mainKeyOf(keys);
  return main.startsWith("modifiers ") ? keys : main;
};
const same = (a: string, b: string) => mainKeyOf(a) === mainKeyOf(b);
export const nameOf = ({ circle, down }: Place) =>
  JSON.stringify([
    circle,
    down.map(({ keys, held }) => `${mainKeyOf(keys)} ${held}`).sort(),
  ]);

/** Where `exit` leads from `place`; null where its key can't do that. A key
 * handed on to the app in front is down there no more. */
export const stepTo = (exit: EditableExit, place: Place): Place | null => {
  const next = moved(exit, place);
  const handedOn = stepsOf(exit).flatMap((step) =>
    step.do === "pass_key" && typeof step.key === "string" ? [step.key] : [],
  );
  return (
    next && {
      ...next,
      down: next.down.filter(
        ({ keys }) => !handedOn.some((key) => same(key, keys)),
      ),
    }
  );
};

/** Where the key of `exit` leads from `place` by itself. */
const moved = (exit: EditableExit, { down }: Place): Place | null => {
  const keys = exit.keys ?? "";
  const others = down.filter((one) => !same(one.keys, keys));
  const own = down.find((one) => same(one.keys, keys));
  switch (exit.on) {
    case "command":
      return { circle: exit.to, down };
    case "press":
      return own
        ? null
        : { circle: exit.to, down: [...others, { keys, held: false }] };
    case "release":
      return own ? { circle: exit.to, down: others } : null;
    default:
      return own && !own.held
        ? { circle: exit.to, down: [...others, { ...own, held: true }] }
        : null;
  }
};

/** The places of a list of exits already walked; none is changed in place
 * after that. */
const placesKnown = new WeakMap<
  EditableExit[],
  { count: number; places: Place[] }
>();

/** `of` by what `by` says of each. */
const grouped = <V>(of: readonly V[], by: (one: V) => number) => {
  const all = new Map<number, V[]>();
  for (const one of of) all.set(by(one), [...(all.get(by(one)) ?? []), one]);
  return all;
};

/** Every state with the keys that can be down in it, from rest on. */
const placesOf = (exits: EditableExit[]): Place[] => {
  const known = placesKnown.get(exits);
  if (known?.count === exits.length) return known.places;
  const places: Place[] = [{ circle: 0, down: [] }];
  const seen = new Set(places.map(nameOf));
  const out = grouped(exits, ({ from }) => from);
  for (const place of places)
    for (const exit of out.get(place.circle) ?? []) {
      const next = stepTo(exit, place);
      // Rest is without keys, also where a workflow of before leads there
      // with one down.
      const there = next && next.circle === 0 ? { ...next, down: [] } : next;
      if (!there || seen.has(nameOf(there))) continue;
      seen.add(nameOf(there));
      places.push(there);
    }
  placesKnown.set(exits, { count: exits.length, places });
  return places;
};

/** Which keys are down in each state, as the program says it. */
export const keysAtOf = (
  editing: Pick<WorkflowEditing, "exits" | "circles">,
): KeysAt[] => {
  const places = placesOf(editing.exits);
  const phases = new Map<number, CirclePhase>([[0, "idle"]]);
  for (const { circle } of places)
    for (const exit of editing.exits)
      if (exit.from === circle && !phases.has(exit.to))
        phases.set(
          exit.to,
          phaseThrough(stepsOf(exit), phases.get(circle) ?? "idle"),
        );
  const toRest = new Set([0]);
  for (let more = true; more; ) {
    more = false;
    for (const { from, to } of editing.exits)
      if (toRest.has(to) && !toRest.has(from)) {
        toRest.add(from);
        more = true;
      }
  }
  return editing.circles.map((circle) => {
    const ways = places.filter((place) => place.circle === circle);
    const all = ways.flatMap(({ down }) => down);
    const down: KeyDownAt[] = [];
    for (const { keys } of all) {
      if (down.some((one) => same(one.keys, keys))) continue;
      const own = all.filter((one) => same(one.keys, keys));
      const always = own.length === ways.length;
      // Where no exit waits for its release it goes up all the same and can
      // be pressed again; with a secret recording's key, that one ends.
      const waitedFor = editing.exits.some(
        (exit) =>
          exit.from === circle &&
          exit.on === "release" &&
          same(exit.keys ?? "", keys),
      );
      const goesUp = !waitedFor && phases.get(circle) !== "secret";
      down.push({
        keys,
        main_key: mainName(keys),
        always,
        held: own.every((one) => one.held),
        pressable: !always || goesUp,
      });
    }
    return {
      circle,
      phase: phases.get(circle) ?? "idle",
      down,
      leads_to_rest: toRest.has(circle),
    };
  });
};

const PIECES: WorkflowView["pieces"] = {
  text: { along: true, after: "disabled" },
  context: { along: true, after: "kept" },
};

export interface Pretended {
  exits: EditableExit[];
  names: CircleName[];
  /** As the lists make it: an exit that leads to rest with a key down goes
   * through a state that waits for its release, one for each set of keys
   * (`complete.rs`). Else such an exit is refused. */
  complete?: boolean;
}

/** Rest, and nothing else. */
export const NOTHING_YET: Pretended = { exits: [], names: [] };

/** What the page reads of `workflow` to change it. */
export const editingOf = ({ exits, names }: Pretended): WorkflowEditing => {
  const circles = [
    ...new Set([0, ...exits.flatMap(({ from, to }) => [from, to])]),
  ].sort((a, b) => a - b);
  const defaults = { earlier_dictations: false, pieces: PIECES };
  const editing = {
    editable: true,
    runs: true,
    changed: true,
    hold_ms: 300,
    own_entries: 0,
    circles,
    circle_names: names,
    exits,
    defaults,
    factory: defaults,
    parameters: [],
    keys_at: [],
  } as WorkflowEditing;
  const keys_at = keysAtOf(editing);
  const phase = new Map(keys_at.map((one) => [one.circle, one.phase]));
  return {
    ...editing,
    exits: exits.map((exit) => ({ ...exit, phase: phase.get(exit.from)! })),
    keys_at,
  } as WorkflowEditing;
};

/** The states drawn, `drawn`, that no key leads back to rest from, each with the
 * nearest where an exit can be added that does: one where no key is down, or
 * one alone that has no release yet. */
const withoutRest = (
  drawn: Place[],
  transitions: WorkflowTransition[],
): StateWithoutRest[] => {
  const takesOne = (at: number) => {
    const [first, ...others] = drawn[at].down;
    const letGo = ({ from, on, keys }: WorkflowTransition) =>
      from === at && on === "release" && same(keys, first.keys);
    return !first || (!others.length && !transitions.some(letGo));
  };
  // Those that lead back to rest at all, from rest backwards.
  const into = grouped(transitions, ({ to }) => to ?? 0);
  const back = new Set([0]);
  for (const at of back)
    for (const { from } of into.get(at) ?? []) back.add(from);
  return drawn.flatMap(({ circle }, state) => {
    if (back.has(state)) return [];
    const reached = new Set([state]);
    for (const at of reached)
      for (const { from, to } of transitions)
        if (from === at) reached.add(to ?? 0);
    return circle === 0 || reached.has(0)
      ? []
      : [{ state, mend: [...reached].find(takesOne) ?? null }];
  });
};

/** What the page reads of `workflow` to draw it. */
export const viewOf = ({ exits }: Pretended): WorkflowView => {
  // The hold time alone tells no two states of a circle apart.
  const places = placesOf(exits).map(({ circle, down }) => ({
    circle,
    down: down.map(({ keys }) => ({ keys, held: false })),
  }));
  const drawn: Place[] = [];
  const at = new Map<string, number>();
  for (const place of places)
    if (!at.has(nameOf(place))) {
      at.set(nameOf(place), drawn.length);
      drawn.push(place);
    }
  const indexOf = (place: Place) => {
    const down = place.down.map(({ keys }) => ({ keys, held: false }));
    return at.get(nameOf({ ...place, down })) ?? -1;
  };
  const transitions: WorkflowTransition[] = drawn.flatMap((place, from) =>
    exits.flatMap((exit) => {
      const next =
        exit.from === place.circle && exit.on !== "command"
          ? stepTo(exit, place)
          : null;
      if (!next) return [];
      const keys = exit.keys ?? "";
      return [
        {
          from,
          on: exit.on as WorkflowMoves,
          keys,
          main_key: mainName(keys),
          modifiers:
            exit.on === "press"
              ? keys
                  .split("+")
                  .slice(0, -1)
                  .map((part) => (part === "alt" ? "option" : part))
              : [],
          to: next.circle === 0 ? null : indexOf(next),
          exit: exit.id,
          steps: stepsOf(exit).map(asDrawn),
        },
      ];
    }),
  );
  const editing = editingOf({ exits, names: [] });
  return {
    follows_defaults: false,
    hold_ms: 300,
    pieces: PIECES,
    diagram: {
      states: drawn.map(({ circle, down }) => ({
        circle,
        held: down.map(({ keys }) => keys),
        main_keys: down.map(({ keys }) => mainName(keys)),
      })),
      transitions,
    },
    exit_pieces: [],
    hints: [],
    prompts: [],
    unregistered: [],
    unreached_states: [],
    unreached_transitions: [],
    left_out: [],
    cancel_keys: "escape",
    keys_unheard: null,
    without_end: drawn.flatMap(({ circle }, state) =>
      phaseOfCircle(editing, circle) === "idle" ||
      endsFrom(editing.exits, circle)
        ? []
        : [{ state, commands: [] }],
    ),
    no_way_to_rest: withoutRest(drawn, transitions),
  } as unknown as WorkflowView;
};

/** What the program says of a recording that runs where it can't: into a state
 * another way reaches with something else, or a step without what it needs. */
const recordingWrong = (exits: EditableExit[]): string | null => {
  const phases = new Map<number, CirclePhase>([[0, "idle"]]);
  const open = [0];
  for (const circle of open)
    for (const exit of exits.filter(({ from }) => from === circle)) {
      const phase = phases.get(circle)!;
      if (!stands(stepsOf(exit), phase)) return `breaks:step-needs`;
      const after = phaseThrough(stepsOf(exit), phase);
      const there = phases.get(exit.to);
      if (there === undefined) {
        phases.set(exit.to, after);
        open.push(exit.to);
      } else if (there !== after)
        return there === "idle"
          ? "breaks:recording-left-running"
          : "breaks:phase-conflict";
    }
  return null;
};

/** The states no key leads back to rest from. */
const deadIn = (exits: EditableExit[]): number[] => {
  const alive = new Set([0]);
  for (let more = true; more; ) {
    more = false;
    for (const { from, to, on } of exits)
      if (on !== "command" && alive.has(to) && !alive.has(from)) {
        alive.add(from);
        more = true;
      }
  }
  const all = new Set(exits.flatMap(({ from, to }) => [from, to]));
  return [...all].filter((circle) => !alive.has(circle));
};

/** Whether `edit` only takes boxes or actions away, as the program sees it
 * (`edit/taken_away.rs`): it may leave a state without a way to rest. */
const onlyTakesAway = (exits: EditableExit[], edit: WorkflowEdit): boolean => {
  const parts: WorkflowEdit[] = [];
  const flatten = (one: WorkflowEdit): void => {
    if (one.op === "several") one.edits.forEach(flatten);
    else parts.push(one);
  };
  flatten(edit);
  const exitOf = (id: string) => exits.find((exit) => exit.id === id);
  const loses = (one: WorkflowEdit) => {
    if (one.op !== "set_steps_of_end") return false;
    const had = stepsOf(exitOf(one.exit)!).map((step) => step.do);
    const has = (one.steps as { do: string }[]).map((step) => step.do);
    let at = 0;
    return (
      has.length < had.length &&
      has.every((step) => (at = had.indexOf(step, at) + 1) > 0)
    );
  };
  const losing = parts.flatMap((one) =>
    one.op === "remove_exit" || loses(one)
      ? [exitOf((one as { exit: string }).exit)!]
      : [],
  );
  return (
    losing.length > 0 &&
    parts.every((one) => {
      if (one.op === "remove_exit") return true;
      if (one.op === "set_steps_of_end") return loses(one);
      if (one.op === "set_target") {
        const exit = exitOf(one.exit)!;
        return (
          losing.includes(exit) ||
          (exit.on === "release" && stepsOf(exit).length === 0)
        );
      }
      return (
        one.op === "add_exit" &&
        (one.steps as unknown[]).length === 0 &&
        losing.some(
          (exit) =>
            same(exit.keys ?? "", one.keys ?? "") &&
            (one.on === exit.on || one.on === "release"),
        )
      );
    })
  );
};

/** Whether `edit` only leads boxes to other states there are, which may leave a
 * state without a way to rest too. */
const onlyLeads = (edit: WorkflowEdit): boolean =>
  edit.op === "several"
    ? edit.edits.every(onlyLeads)
    : edit.op === "set_target" && "circle" in edit.to;

/** Whether the key of `exit` can do that in one of `places`. */
const happensIn = (exit: EditableExit, places: Place[]): boolean =>
  places.some(
    (place) => place.circle === exit.from && stepTo(exit, place) !== null,
  );

/** `exits` with each of those that lead to rest with a key down led through the
 * state that waits for it to go up: one there is already, by its keys, else a
 * new one (`complete.rs`). */
const waitingFor = (exits: EditableExit[]): EditableExit[] => {
  const made = [...exits];
  const places = placesOf(exits);
  const downIn = (ways: Place[]) =>
    (ways[0]?.down ?? []).filter(({ keys }) =>
      ways.every(({ down }) => down.some((one) => same(one.keys, keys))),
    );
  const nameOfKeys = (down: Down[]) =>
    JSON.stringify(down.map(({ keys }) => mainKeyOf(keys)).sort());
  const waits = new Map<string, number>([["[]", 0]]);
  for (const circle of new Set(exits.map(({ from }) => from)))
    if (onlyWaits(exits, circle, (one) => stepsOf(one).length > 0)) {
      const down = downIn(places.filter((place) => place.circle === circle));
      if (!waits.has(nameOfKeys(down))) waits.set(nameOfKeys(down), circle);
    }
  const waitingState = (down: Down[]): number => {
    const known = waits.get(nameOfKeys(down));
    if (known !== undefined) return known;
    const circle = Math.max(...made.flatMap(({ from, to }) => [from, to])) + 1;
    waits.set(nameOfKeys(down), circle);
    // Its number is taken from here on.
    for (const { keys } of down) {
      const release = {
        id: `wait ${circle} ${keys}`,
        from: circle,
        on: "release",
        keys,
        ms: null,
        to: circle,
        steps: [],
        pieces: null,
        end: null,
        phase: "idle",
        entry: null,
      } as EditableExit;
      made.push(release);
      release.to = waitingState(down.filter((one) => one.keys !== keys));
    }
    return circle;
  };
  exits.forEach((exit, at) => {
    if (exit.to !== 0) return;
    const next = places.flatMap((place) => {
      const one = place.circle === exit.from ? stepTo(exit, place) : null;
      return one ? [one] : [];
    });
    const to = waitingState(downIn(next));
    if (to !== 0) made[at] = { ...exit, to };
  });
  return made;
};

/** Whether a key does two things in one state. */
const keyTwice = (exits: EditableExit[]): boolean =>
  exits.some((exit, at) =>
    exits.some(
      (one, i) =>
        i < at &&
        one.from === exit.from &&
        one.on === exit.on &&
        exit.keys !== null &&
        one.keys !== null &&
        (exit.on === "press"
          ? identicalPress(one.keys, exit.keys)
          : exit.on !== "command" && same(one.keys, exit.keys)),
    ),
  );

/** Whether `edit` leaves a state it may not without a way to rest: one it
 * brings may be gone on from where a key is still down. */
const leavesNoWay = (
  before: EditableExit[],
  after: EditableExit[],
  edit: WorkflowEdit,
): boolean => {
  // A test's workflow is made at once, whatever it lacks.
  if (before.length === 0 || onlyTakesAway(before, edit) || onlyLeads(edit))
    return false;
  const had = deadIn(before);
  const known = new Set([0, ...before.flatMap(({ from, to }) => [from, to])]);
  const places = placesOf(after);
  const goesOn = (circle: number): boolean => {
    const seen = new Set([circle]);
    for (const at of seen) {
      if (had.includes(at)) return true;
      const out = after.filter(({ from }) => from === at);
      if (
        !known.has(at) &&
        out.length === 0 &&
        places.some((place) => place.circle === at && place.down.length > 0)
      )
        return true;
      for (const { to } of out) if (to !== 0) seen.add(to);
    }
    return false;
  };
  return deadIn(after).some(
    (circle) => !had.includes(circle) && (known.has(circle) || !goesOn(circle)),
  );
};

/** Why `exit` can never happen where only `places` are come to, if it can't. */
const impossibleOf = (exit: EditableExit, places: Place[]): string | null =>
  happensIn(exit, places)
    ? null
    : exit.on === "press"
      ? `key-still-down:${exit.keys}`
      : exit.on === "time"
        ? `key-already-held:${exit.keys}`
        : "breaks:release-without-press";

/** `workflow` after `edit`, or the code it is refused with. */
export const editedBy = (
  workflow: Pretended,
  edit: WorkflowEdit,
): Pretended | string => {
  let { exits, names } = structuredClone(workflow);
  const news = new Map<number, number>();
  /** The first state named that isn't there as that part of the change is made. */
  let missing: number | null = null;
  const circle = (target: WorkflowTarget): number => {
    if ("circle" in target) {
      const { circle: nr } = target;
      const isThere =
        nr === 0 ||
        // A test's workflow is made with the numbers it names.
        workflow.exits.length === 0 ||
        exits.some(({ from, to }) => from === nr || to === nr);
      if (!isThere) missing ??= nr;
      return nr;
    }
    const known = news.get(target.new);
    if (known !== undefined) return known;
    const next =
      Math.max(0, ...news.values(), ...exits.flatMap((e) => [e.from, e.to])) +
      1;
    news.set(target.new, next);
    return next;
  };
  const make = (one: WorkflowEdit): void => {
    switch (one.op) {
      case "several":
        return one.edits.forEach(make);
      case "add_exit": {
        const from = circle(one.from);
        const to = circle(one.to);
        let n = 1;
        while (exits.some(({ id }) => id === `w${n}`)) n += 1;
        const ends = (one.steps as { do: string }[]).some(
          (step) => step.do === "stop_recording",
        );
        exits.push({
          id: `w${n}`,
          from,
          on: one.on,
          keys: one.keys,
          ms: null,
          to,
          steps: one.steps as JsonValue,
          pieces: null,
          end: ends
            ? (exits.find(({ id }) => id === one.like)?.end ?? `own w${n}`)
            : null,
          phase: "idle",
          entry: null,
        });
        return;
      }
      case "set_circle_name": {
        const named = circle(one.circle);
        names = names.filter((name) => name.circle !== named);
        if (one.name) names.push({ circle: named, name: one.name });
        return;
      }
      case "remove_exit":
        exits = exits.filter(({ id }) => id !== one.exit);
        return;
      case "set_event":
        exits = exits.map((exit) =>
          exit.id === one.exit ? { ...exit, on: one.on, keys: one.keys } : exit,
        );
        return;
      case "set_target": {
        const to = circle(one.to);
        exits = exits.map((exit) =>
          exit.id === one.exit ? { ...exit, to } : exit,
        );
        return;
      }
      case "set_steps_of_end": {
        const { end } = exits.find(({ id }) => id === one.exit)!;
        const of = one.steps as JsonValue & { do: string }[];
        const stops = of.some((step) => step.do === "stop_recording");
        exits = exits.map((exit) =>
          exit.id === one.exit || (end !== null && exit.end === end)
            ? {
                ...exit,
                steps: of,
                end: stops ? (end ?? `own ${exit.id}`) : null,
              }
            : exit,
        );
        return;
      }
      case "set_pieces_of_end":
        exits = exits.map((exit) =>
          exit.id === one.exit
            ? { ...exit, pieces: one.pieces as JsonValue }
            : exit,
        );
        return;
      case "rename_key":
        exits = exits.map((exit) => ({
          ...exit,
          ...(exit.on !== "command" &&
            identicalPress(exit.keys ?? "", one.from) && { keys: one.to }),
          // The key a step hands on is the one that was pressed.
          steps: stepsOf(exit).map((step) =>
            step.do === "pass_key" &&
            typeof step.key === "string" &&
            identicalPress(step.key, one.from)
              ? { ...step, key: one.to }
              : step,
          ) as JsonValue,
        }));
        return;
      default:
        throw new Error(`The pretended program knows no ${one.op}`);
    }
  };
  make(edit);
  if (missing !== null) return `circle-not-found:${missing}`;
  if (!keyTwice(workflow.exits) && keyTwice(exits)) return "breaks:key-twice";
  // What happened before and can never happen any more goes along.
  const happened = new Set(
    workflow.exits
      .filter((exit) => happensIn(exit, placesOf(workflow.exits)))
      .map(({ id }) => id),
  );
  let along = false;
  let places = placesOf(exits);
  for (let more = true; more; places = placesOf(exits)) {
    exits = exits.filter(({ from }) =>
      places.some((place) => place.circle === from),
    );
    const stay = exits.filter(
      (exit) => !happened.has(exit.id) || happensIn(exit, places),
    );
    more = stay.length < exits.length;
    along ||= more;
    exits = stay;
  }
  if (workflow.complete) {
    exits = waitingFor(exits);
    places = placesOf(exits);
  }
  const had = new Map(
    workflow.exits.map((exit) => [
      exit.id,
      impossibleOf(exit, placesOf(workflow.exits)),
    ]),
  );
  for (const exit of exits) {
    const ways = places.filter(({ circle: at }) => at === exit.from);
    const next = ways.map((place) => stepTo(exit, place));
    // What couldn't be before the change is none of its doing
    // (`impossible.rs`).
    const cannot = impossibleOf(exit, places);
    if (cannot !== null && cannot !== had.get(exit.id)) return cannot;
    const left = next.find((one) => one?.circle === 0 && one.down.length);
    // Led through the state that waits, only a key is left that may be down.
    if (left && !workflow.complete)
      return `rest-with-key-down:${left.down[0].keys}`;
  }
  const wrong = recordingWrong(exits);
  if (wrong) return wrong;
  if (!along && leavesNoWay(workflow.exits, exits, edit))
    return "breaks:no-way-to-rest";
  return {
    ...(workflow.complete && { complete: true }),
    exits: editingOf({ exits, names }).exits,
    names: names.filter((name) =>
      places.some((place) => place.circle === name.circle),
    ),
  };
};

/** The exits `edit` changes or takes away by name. */
const exitsNamed = (edit: WorkflowEdit): string[] =>
  edit.op === "several"
    ? edit.edits.flatMap(exitsNamed)
    : "exit" in edit
      ? [edit.exit]
      : [];

/** What the picture shows of `exits`, which follows the keys alone. */
const shownOf = (exits: EditableExit[]) => {
  const byKeys = exits.filter(({ on }) => on !== "command");
  const places = placesOf(byKeys);
  return {
    circles: new Set(places.map(({ circle }) => circle)),
    exits: new Set(
      byKeys
        .filter((exit) =>
          places.some(
            (place) => place.circle === exit.from && stepTo(exit, place),
          ),
        )
        .map(({ id }) => id),
    ),
  };
};

/** What the program tells of `edit`, which made `next` of `workflow`: what
 * went along, and what left the picture since only a command leads there
 * (`page/left_picture.rs`). A state that only waits for the changed box's own
 * key to go up before rest, and that no other box leads to, is part of it; a
 * command that leads there is no box. */
export const toldOf = (
  workflow: Pretended,
  next: Pretended,
  edit: WorkflowEdit,
): Told => {
  const named = exitsNamed(edit);
  const keys = workflow.exits
    .filter(({ id }) => named.includes(id))
    .map((exit) => exit.keys ?? "");
  const isOwn = (circle: number) =>
    onlyWaits(workflow.exits, circle, (one) => stepsOf(one).length > 0) &&
    workflow.exits
      .filter(({ from }) => from === circle)
      .every((exit) => keys.some((one) => same(one, exit.keys ?? ""))) &&
    workflow.exits.every(
      ({ id, on, to }) =>
        on === "command" || to !== circle || named.includes(id),
    );
  const [was, is] = [shownOf(workflow.exits), shownOf(next.exits)];
  const there = new Set(editingOf(next).circles);
  const kept = new Set(next.exits.map(({ id }) => id));
  const circles = editingOf(workflow).circles.filter((one) => !isOwn(one));
  const exits = workflow.exits.filter(
    ({ id, from }) => !named.includes(id) && !isOwn(from),
  );
  const left = {
    circles: circles.filter((one) => !there.has(one)),
    exits: exits.map(({ id }) => id).filter((one) => !kept.has(one)),
  };
  const by_command = {
    circles: circles.filter(
      (one) => there.has(one) && was.circles.has(one) && !is.circles.has(one),
    ),
    exits: exits
      .map(({ id }) => id)
      .filter(
        (one) => kept.has(one) && was.exits.has(one) && !is.exits.has(one),
      ),
  };
  const isAny = (one: { circles: number[]; exits: string[] }) =>
    one.circles.length + one.exits.length > 0;
  return isAny(left) || isAny(by_command)
    ? { kind: "removed_with", ...left, by_command }
    : { kind: "changed" };
};

/** What the program foresees of `edit`: refused with a code, or what goes
 * along and the states it leaves without an end. */
export const foreseenBy = (
  workflow: Pretended,
  edit: WorkflowEdit,
): Result<WorkflowForeseen, string> => {
  const next = editedBy(workflow, edit);
  if (typeof next === "string") return { status: "error", error: next };
  const had = withoutEndIn(workflow.exits);
  return {
    status: "ok",
    data: {
      told: toldOf(workflow, next, edit),
      stays: [],
      without_end: withoutEndIn(next.exits)
        .filter((circle) => !had.includes(circle))
        .map((circle) => ({ circle, number: null })),
    },
  };
};
