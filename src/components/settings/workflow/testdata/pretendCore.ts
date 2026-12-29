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
import {
  identicalPress,
  mainKeyOf as readMainKey,
  samePress,
} from "@/lib/keyPress";
import { OTHER_KEY } from "@/lib/workflowDiagram/fromView";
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

/** The keys `exit` hands on to the app in front. */
const handedOnBy = (exit: EditableExit): string[] =>
  stepsOf(exit).flatMap((step) =>
    step.do === "pass_key" && typeof step.key === "string" ? [step.key] : [],
  );

/** The steps of `exit`, handing on `to` in place of each key that `is` one. */
const handingOn = (
  exit: EditableExit,
  is: (key: string) => boolean,
  to: string,
): JsonValue =>
  stepsOf(exit).map((step) =>
    step.do === "pass_key" && typeof step.key === "string" && is(step.key)
      ? { ...step, key: to }
      : step,
  ) as JsonValue;

/** Where `exit` leads from `place`; null where its key can't do that. A key
 * handed on to the app in front is down there no more. */
export const stepTo = (exit: EditableExit, place: Place): Place | null => {
  const next = moved(exit, place);
  const handedOn = handedOnBy(exit);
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

/** Whether `circle` has a box for letting go of `keys`. */
const letsGo = (exits: EditableExit[], circle: number, keys: string) =>
  exits.some(
    (exit) =>
      exit.from === circle &&
      exit.on === "release" &&
      same(exit.keys ?? "", keys),
  );

/** Of each place in `drawn` the first it is drawn as one with (`as_one` in
 * `workflow/diagram.rs`): the same with a key up whose release isn't there, and
 * where the same box of two such places leads. */
const asOne = (
  exits: EditableExit[],
  drawn: Place[],
  indexOf: (place: Place) => number,
): number[] => {
  const first = drawn.map((_, at) => at);
  const join = (a: number, b: number) => {
    const [low, high] = [first[a], first[b]].sort((x, y) => x - y);
    if (low === high || low < 0 || high === undefined) return false;
    first.forEach((of, at) => {
      if (of === high) first[at] = low;
    });
    return true;
  };
  drawn.forEach((place, at) => {
    for (const { keys } of place.down) {
      if (letsGo(exits, place.circle, keys)) continue;
      const down = place.down.filter((key) => key.keys !== keys);
      const up = indexOf({ ...place, down });
      if (up >= 0) join(at, up);
    }
  });
  for (let again = true; again; ) {
    again = false;
    for (const exit of exits.filter(({ on }) => on !== "command")) {
      const leads = new Map<number, number>();
      drawn.forEach((place, at) => {
        const next = exit.from === place.circle ? stepTo(exit, place) : null;
        const to = next && next.circle !== 0 ? indexOf(next) : -1;
        if (to < 0) return;
        const before = leads.get(first[at]);
        if (before === undefined) leads.set(first[at], to);
        else if (join(before, to)) again = true;
      });
    }
  }
  return first;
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
  const one = asOne(exits, drawn, indexOf);
  const shown = drawn.map((_, at) => at).filter((at) => one[at] === at);
  const ways: WorkflowTransition[] = drawn.flatMap((place, from) =>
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
  const known = new Set<string>();
  const transitions = ways
    .map((way) => ({
      ...way,
      from: shown.indexOf(one[way.from]),
      to: way.to === null ? null : shown.indexOf(one[way.to]),
    }))
    .filter((way) => {
      const name = JSON.stringify([way.from, way.exit, way.to]);
      return !known.has(name) && !!known.add(name);
    });
  const states = shown.map((at) => {
    const alike = drawn.filter((_, other) => one[other] === at);
    const down = drawn[at].down.filter(({ keys }) =>
      alike.every((other) => other.down.some((key) => key.keys === keys)),
    );
    const { circle } = drawn[at];
    const loose = [
      ...new Set(alike.flatMap((place) => place.down.map(({ keys }) => keys))),
    ];
    const missing = loose.filter((keys) => !letsGo(exits, circle, keys));
    return { circle, down, missing };
  });
  const editing = editingOf({ exits, names: [] });
  return {
    follows_defaults: false,
    hold_ms: 300,
    pieces: PIECES,
    diagram: {
      states: states.map(({ circle, down }) => ({
        circle,
        held: down.map(({ keys }) => keys),
        main_keys: down.map(({ keys }) => mainName(keys)),
      })),
      transitions,
      missing_ends: states.flatMap(({ circle, missing }, from) =>
        missing.map((keys) => ({
          from,
          keys,
          main_key: mainName(keys),
          without_end:
            phaseOfCircle(editing, circle) !== "idle" &&
            !transitions.some((way) => way.from === from),
        })),
      ),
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
    without_end: states.flatMap(({ circle }, state) =>
      phaseOfCircle(editing, circle) === "idle" ||
      endsFrom(editing.exits, circle)
        ? []
        : [{ state, commands: [] }],
    ),
    no_way_to_rest: withoutRest(states, transitions),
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

/** Whether one state can't have both `a` and `b`, since a key would do two
 * things there. */
const sameEvent = (a: EditableExit, b: EditableExit): boolean =>
  a.from === b.from &&
  a.on === b.on &&
  a.keys !== null &&
  b.keys !== null &&
  (a.on === "press"
    ? samePress(a.keys, b.keys)
    : a.on !== "command" && same(a.keys, b.keys));

/** Whether a key does two things in one state. */
const keyTwice = (exits: EditableExit[]): boolean =>
  exits.some((exit, at) =>
    exits.some((one, i) => i < at && sameEvent(one, exit)),
  );

/** Why `exit` can never happen where only `places` are come to, if it can't. */
const impossibleOf = (exit: EditableExit, places: Place[]): string | null =>
  happensIn(exit, places)
    ? null
    : exit.on === "press"
      ? `key-still-down:${exit.keys}`
      : exit.on === "time"
        ? `key-already-held:${exit.keys}`
        : "breaks:release-without-press";

/** An id no exit has. */
const freshId = (exits: EditableExit[]): string => {
  let n = 1;
  while (exits.some(({ id }) => id === `w${n}`)) n += 1;
  return `w${n}`;
};

// Another key for a box, as `key_of_box.rs` has it: a box is one press on one
// way, and with it change the hold times and releases of its key on the ways it
// leads to, and nothing else.

/** A key no exit is on, nor `to`. */
const freeKey = (exits: EditableExit[], to: string | null): string => {
  for (let n = 24; n > 0; n -= 1) {
    const key = `f${n}`;
    const isTaken = exits.some(({ keys }) => keys !== null && same(keys, key));
    if (!isTaken && (to === null || !same(to, key))) return key;
  }
  throw new Error("The pretended program has no key left to try");
};

/** Whether `exit` waits for the release or the hold time of `key`. */
const waitsFor = (exit: EditableExit, key: string): boolean =>
  (exit.on === "release" || exit.on === "time") && same(exit.keys ?? "", key);

/** `exit` as the changed way has it: on `to` where `onIt`, and handing `to` on
 * where it handed on `old`. */
const renamed = (
  exit: EditableExit,
  onIt: boolean,
  old: string,
  to: string,
): EditableExit => ({
  ...exit,
  ...(onIt && { keys: to }),
  steps: handingOn(exit, (key) => same(key, old), to),
});

/** Where presses lead while their key is down by them, and where every other
 * way does. */
interface Way {
  states: Set<number>;
  /** The exits taken there. */
  taken: Set<string>;
  /** The states others come to with the same key down by another press. */
  othersOnOld: Set<number>;
}

/** The ways of `presses`, on the key `old` and to be on `to`. They go on a key
 * nothing else is on, and what waits for the old one waits for that one, too:
 * so the key down by them is told apart from the same key down by another. */
const wayOf = (
  exits: EditableExit[],
  presses: ReadonlySet<string>,
  old: string,
  to: string | null,
): Way => {
  const mark = freeKey(exits, to);
  const ways = grouped(
    [
      ...exits.map((was) => ({
        was,
        exit: presses.has(was.id) ? renamed(was, true, old, mark) : was,
        isMarked: false,
      })),
      ...exits
        .filter((was) => waitsFor(was, old))
        .map((was) => ({
          was,
          exit: renamed(was, true, old, mark),
          isMarked: true,
        })),
    ],
    ({ was }) => was.from,
  );
  const outOf = (circle: number) => ways.get(circle) ?? [];
  const isDown = ({ down }: Place, key: string) =>
    down.some(({ keys }) => same(keys, key));
  // Up, the key that began a secret recording drops it, and any other that no
  // exit there waits for only goes up.
  const holdsSecret = (circle: number, key: string) =>
    [...ways.values()]
      .flat()
      .some(
        ({ exit }) =>
          exit.to === circle &&
          same(exit.keys ?? "", key) &&
          stepsOf(exit).some((step) => step.do === "start_secret"),
      );
  const goingUp = (place: Place): Place[] =>
    place.down
      .filter(
        ({ keys }) =>
          !outOf(place.circle).some(
            ({ exit }) => exit.on === "release" && same(exit.keys ?? "", keys),
          ) && !holdsSecret(place.circle, keys),
      )
      .map((one) => ({
        ...place,
        down: place.down.filter((other) => other !== one),
      }));
  /** Whether where `exit` leads is on their way still: not once their key goes
   * up, on to the app in front or down anew, nor beyond rest. */
  const goesOn = (exit: EditableExit) =>
    exit.from !== 0 &&
    !(
      (exit.on === "release" || exit.on === "press") &&
      same(exit.keys ?? "", old)
    ) &&
    !handedOnBy(exit).some((key) => same(key, old));

  const way: Way = {
    states: new Set(),
    taken: new Set(),
    othersOnOld: new Set(),
  };
  const open = [{ at: { circle: 0, down: [] } as Place, onIt: false }];
  const seen = new Set([`${nameOf(open[0].at)} false`]);
  for (const { at, onIt } of open) {
    if (onIt) way.states.add(at.circle);
    else if (isDown(at, old)) way.othersOnOld.add(at.circle);
    const follow = (next: Place, isOnIt: boolean) => {
      const stays = isOnIt && isDown(next, mark);
      const name = `${nameOf(next)} ${stays}`;
      if (seen.has(name)) return;
      seen.add(name);
      open.push({ at: next, onIt: stays });
    };
    for (const { was, exit, isMarked } of outOf(at.circle)) {
      // A press that does nothing is a key its state ignores: it is up.
      const isIgnored =
        exit.on === "press" &&
        exit.to === exit.from &&
        stepsOf(exit).length === 0;
      const next = isIgnored ? null : stepTo(exit, at);
      // The new key can't go down a second time while they hold it, and of two
      // exits that wait each for its own key only one is theirs.
      if (!next || (to !== null && isDown(next, mark) && isDown(next, to)))
        continue;
      if (waitsFor(was, old) && isMarked !== onIt) continue;
      if (onIt) way.taken.add(was.id);
      follow(next, presses.has(was.id) || (onIt && goesOn(was)));
    }
    for (const next of goingUp(at)) follow(next, onIt);
  }
  return way;
};

/** The presses the boxes `ids` belong to: a press is its own, a hold time or a
 * release belongs to the one whose key is down there. Refused where there are
 * several. */
const pressesOf = (exits: EditableExit[], ids: string[]): string[] | string => {
  const found = new Set<string>();
  for (const id of ids) {
    const exit = exits.find((one) => one.id === id);
    if (!exit) return `exit-not-found:${id}`;
    if (exit.on === "command") return `key-not-found:${id}`;
    const key = exit.keys ?? "";
    const presses = !waitsFor(exit, key)
      ? []
      : exits.filter(
          (one) =>
            one.on === "press" &&
            same(one.keys ?? "", key) &&
            wayOf(exits, new Set([one.id]), key, null).taken.has(id),
        );
    // One that no press belongs to stands for itself.
    for (const one of presses.length ? presses : [exit]) found.add(one.id);
  }
  return found.size > 1 && !ids.some((id) => found.has(id))
    ? `several-presses:${found.size}`
    : [...found];
};

/** `exits` with `presses`, all on the key `old`, on `to`, and what belongs to
 * them: where others come with the old key down, too, theirs stays and the new
 * one gets its own beside it, which does the same. */
const takenAlong = (
  exits: EditableExit[],
  presses: ReadonlySet<string>,
  old: string,
  to: string,
): EditableExit[] | string => {
  const way = wayOf(exits, presses, old, to);
  const does = (exit: EditableExit) =>
    JSON.stringify([exit.to, exit.steps, exit.pieces, exit.ms]);
  const now: EditableExit[] = [];
  const added: EditableExit[] = [];
  for (const exit of exits) {
    const waits = waitsFor(exit, old);
    const isShared = way.othersOnOld.has(exit.from);
    const isOfAnother =
      !waits && exit.on !== "command" && same(exit.keys ?? "", old);
    if (presses.has(exit.id)) now.push(renamed(exit, true, old, to));
    else if (
      !way.states.has(exit.from) ||
      (isShared ? !waits || same(old, to) : isOfAnother)
    )
      now.push(exit);
    else {
      const is = renamed(exit, waits, old, to);
      const there = waits
        ? exits.find((one) => one.id !== exit.id && sameEvent(one, is))
        : undefined;
      if (there && does(there) !== does(is)) return `key-in-state:${there.id}`;
      // Back on the key of the others, theirs does the same.
      if (isShared) now.push(exit);
      if (!there) (isShared ? added : now).push(is);
    }
  }
  for (const exit of added) {
    const id = freshId(now);
    now.push({ ...exit, id, end: exit.end === null ? null : `own ${id}` });
  }
  return now;
};

/** `exits` with the boxes `ids`, and what belongs to their presses, on `to`. */
const keyChanged = (
  exits: EditableExit[],
  ids: string[],
  to: string,
): EditableExit[] | string => {
  const presses = pressesOf(exits, ids);
  if (typeof presses === "string") return presses;
  for (const exit of exits.filter(({ id }) => presses.includes(id))) {
    const there = exits.find(
      (one) =>
        !presses.includes(one.id) && sameEvent(one, { ...exit, keys: to }),
    );
    if (there) return `key-in-state:${there.id}`;
  }
  let now = exits;
  const left = new Set(presses);
  // Those on one key change together: a release is that of each of them.
  for (const first of presses) {
    if (!left.has(first)) continue;
    const keysOf = (id: string) => now.find((exit) => exit.id === id)!.keys!;
    const old = keysOf(first);
    const together = new Set(
      [...left].filter((id) => id === first || same(keysOf(id), old)),
    );
    for (const id of together) left.delete(id);
    const isPress = now
      .filter(({ id }) => together.has(id))
      .every(({ on, keys }) => on === "press" && keys !== OTHER_KEY);
    const made = isPress
      ? takenAlong(now, together, old, to)
      : now.map((exit) =>
          together.has(exit.id) ? { ...exit, keys: to } : exit,
        );
    if (typeof made === "string") return made;
    now = made;
  }
  return now;
};

/** Whether `edit` changes the key of boxes on one: where it stands, so that no
 * state is made anew and nothing goes, not even what can't come. */
const changesOneKey = (workflow: Pretended, edit: WorkflowEdit): boolean =>
  edit.op === "change_key" &&
  workflow.exits.some(
    ({ id, keys }) => edit.exits.includes(id) && keys !== OTHER_KEY,
  );

/** `edit` at the copies of the exits it names. */
const atCopies = (
  edit: WorkflowEdit,
  copies: ReadonlyMap<string, string>,
): WorkflowEdit => {
  const now = (id: string) => copies.get(id) ?? id;
  if (edit.op === "several")
    return { ...edit, edits: edit.edits.map((one) => atCopies(one, copies)) };
  if ("exits" in edit) return { ...edit, exits: edit.exits.map(now) };
  return "exit" in edit ? { ...edit, exit: now(edit.exit) } : edit;
};

/** `workflow` after `edit`, or the code it is refused with. */
export const editedBy = (
  workflow: Pretended,
  edit: WorkflowEdit,
): Pretended | string => {
  let { exits, names } = structuredClone(workflow);
  const news = new Map<number, number>();
  /** The first state named that isn't there as that part of the change is made. */
  let missing: number | null = null;
  let refused: string | null = null;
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
        const id = freshId(exits);
        const ends = (one.steps as { do: string }[]).some(
          (step) => step.do === "stop_recording",
        );
        exits.push({
          id,
          from,
          on: one.on,
          keys: one.keys,
          ms: null,
          to,
          steps: one.steps as JsonValue,
          pieces: null,
          end: ends
            ? (exits.find((exit) => exit.id === one.like)?.end ?? `own ${id}`)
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
        // They are those of the exit named, alone: one that shared an end
        // has one of its own from then on.
        const { end } = exits.find(({ id }) => id === one.exit)!;
        const of = one.steps as JsonValue & { do: string }[];
        const others = exits.filter(({ id }) => id !== one.exit);
        const isTaken = (name: string | null) =>
          others.some((exit) => exit.end === name);
        let own = `own ${one.exit}`;
        while (isTaken(own)) own += " alone";
        const ends = of.some((step) => step.do === "stop_recording");
        exits = exits.map((exit) =>
          exit.id === one.exit
            ? {
                ...exit,
                steps: of,
                end: !ends ? null : end !== null && !isTaken(end) ? end : own,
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
          steps: handingOn(
            exit,
            (key) => identicalPress(key, one.from),
            one.to,
          ),
        }));
        return;
      case "own_state": {
        const { ways, edit: then } = one;
        const shared = exits.find(({ id }) => id === ways[0])!.to;
        const isAlone = exits.every(
          ({ id, to }) => to !== shared || ways.includes(id),
        );
        if (isAlone) return then ? make(then) : undefined;
        const own = circle({ new: -1 });
        const copies = new Map<string, string>();
        for (const exit of exits.filter(({ from }) => from === shared)) {
          const id = freshId(exits);
          copies.set(exit.id, id);
          exits.push({
            ...structuredClone(exit),
            id,
            from: own,
            to: exit.to === shared ? own : exit.to,
            end: exit.end === null ? null : `own ${id}`,
          });
        }
        exits = exits.map((exit) =>
          ways.includes(exit.id) ? { ...exit, to: own } : exit,
        );
        if (then) make(atCopies(then, copies));
        return;
      }
      case "change_key": {
        const made = keyChanged(exits, one.exits, one.keys);
        if (typeof made === "string") refused ??= made;
        else exits = made;
        return;
      }
      default:
        throw new Error(`The pretended program knows no ${one.op}`);
    }
  };
  make(edit);
  if (missing !== null) return `circle-not-found:${missing}`;
  if (refused !== null) return refused;
  if (!keyTwice(workflow.exits) && keyTwice(exits)) return "breaks:key-twice";
  // What happened before and can never happen any more goes along.
  const happened = new Set(
    workflow.exits
      .filter((exit) => happensIn(exit, placesOf(workflow.exits)))
      .map(({ id }) => id),
  );
  let places = placesOf(exits);
  const isAsItStands = changesOneKey(workflow, edit);
  for (let more = !isAsItStands; more; places = placesOf(exits)) {
    exits = exits.filter(({ from }) =>
      places.some((place) => place.circle === from),
    );
    const stay = exits.filter(
      (exit) => !happened.has(exit.id) || happensIn(exit, places),
    );
    more = stay.length < exits.length;
    exits = stay;
  }
  if (workflow.complete && !isAsItStands) {
    exits = waitingFor(exits);
    places = placesOf(exits);
  }
  const had = new Map(
    workflow.exits.map((exit) => [
      exit.id,
      impossibleOf(exit, placesOf(workflow.exits)),
    ]),
  );
  // Led through the state that waits, only a key is left that may be down; where
  // nothing was led anew, only one of a workflow that had such a key already.
  const mayBeDownAtRest = isAsItStands
    ? placesOf(workflow.exits).some((place) =>
        workflow.exits.some((exit) => {
          const next = exit.from === place.circle && stepTo(exit, place);
          return next && next.circle === 0 && next.down.length > 0;
        }),
      )
    : workflow.complete;
  for (const exit of exits) {
    const ways = places.filter(({ circle: at }) => at === exit.from);
    const next = ways.map((place) => stepTo(exit, place));
    // What couldn't be before the change is none of its doing
    // (`impossible.rs`).
    const cannot = impossibleOf(exit, places);
    if (cannot !== null && cannot !== had.get(exit.id)) return cannot;
    const left = next.find((one) => one?.circle === 0 && one.down.length);
    if (left && !mayBeDownAtRest)
      return `rest-with-key-down:${left.down[0].keys}`;
  }
  const wrong = recordingWrong(exits);
  if (wrong) return wrong;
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
    : edit.op === "own_state"
      ? edit.edit
        ? exitsNamed(edit.edit)
        : []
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
  // Put back on the key of the others a box takes along only what it had of its
  // own beside theirs.
  const left = changesOneKey(workflow, edit)
    ? { circles: [], exits: [] }
    : {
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

/** Where the key of the box `edit` put on another still is: the presses alone
 * (`page.rs`, `Stays`). Nothing where there is none. */
export const staysAfter = (workflow: Pretended, edit: WorkflowEdit) => {
  if (edit.op !== "change_key") return undefined;
  const { keys } = workflow.exits.find(({ id }) => edit.exits.includes(id))!;
  const exits = workflow.exits
    .filter(
      (exit) =>
        exit.on === "press" &&
        exit.keys === keys &&
        !edit.exits.includes(exit.id),
    )
    .map(({ id }) => id);
  if (!exits.length || keys === null) return undefined;
  const there_too = { op: "rename_key", from: keys, to: edit.keys };
  return { keys, exits, moved: edit.exits, there_too: there_too as never };
};

/** The states of `workflow` no key leads back to rest from. */
const noWayToRestIn = (workflow: Pretended): number[] => {
  const { diagram, no_way_to_rest } = viewOf(workflow);
  return no_way_to_rest.map(({ state }) => diagram.states[state].circle);
};

/** What the program foresees of `edit`: refused with a code, or what goes
 * along and the states it leaves without an end. */
export const foreseenBy = (
  workflow: Pretended,
  edit: WorkflowEdit,
): Result<WorkflowForeseen, string> => {
  // Asked which key it is to be, before one is pressed, it goes by any.
  const asked =
    edit.op === "change_key" && edit.keys === ""
      ? { ...edit, keys: freeKey(workflow.exits, null) }
      : edit;
  const next = editedBy(workflow, asked);
  if (typeof next === "string") {
    const [code, presses] = next.split(":");
    if (asked === edit || code !== "several-presses")
      return { status: "error", error: next };
    const told = { kind: "unchanged" as const };
    const none = {
      without_end: [],
      shared: [],
      handing_on: 0,
    };
    return { status: "ok", data: { told, ...none, pressed_at: +presses } };
  }
  const had = withoutEndIn(workflow.exits);
  const [stuckBefore, stuck] = [workflow, next].map(noWayToRestIn);
  return {
    status: "ok",
    data: {
      told: toldOf(workflow, next, edit),
      without_end: withoutEndIn(next.exits)
        .filter((circle) => !had.includes(circle))
        .map((circle) => ({ circle, number: null })),
      shared: [],
      handing_on: 0,
      pressed_at: 0,
      without_rest: stuck
        .filter((circle) => !stuckBefore.includes(circle))
        .map((circle) => ({ circle, number: null })),
    },
  };
};
