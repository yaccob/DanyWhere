// The program's side of the page "Workflow" as far as the form of a new exit
// needs it: a workflow made of the changes the page hands over, which keys
// are down in each of its states (`keys_at`), and its diagram. A change makes
// the box it names another one and leaves every other as it is, and refused is
// only what can't be read in one way alone (`workflow/change.rs`). For tests and
// pictures of the page only; what the program really does its own tests hold.
import type {
  CircleName,
  EditableExit,
  JsonValue,
  KeyDownAt,
  KeysAt,
  Lacks,
  Result,
  Told,
  WorkflowCombo,
  WorkflowEditing,
  WorkflowMoves,
  WorkflowTransition,
  WorkflowView,
} from "@/bindings";
import {
  keysOfExit,
  mainKeyOf as readMainKey,
  samePress,
} from "@/lib/keyPress";
import { phaseThrough } from "../boxActions";
import type { CirclePhase } from "../circleFacts";
import { asDrawn, stepsOf } from "../stepsOfExit";
import type { WorkflowEdit, WorkflowTarget } from "../workflowEdits";

interface Down {
  keys: string;
  held: boolean;
  /** The others of its transition, one of which may be down in its place. */
  more?: string[];
}
/** A state with the keys that are down in it and what records there. */
interface Place {
  circle: number;
  down: Down[];
  phase: CirclePhase;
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
const allOf = ({ keys, more = [] }: Pick<Down, "keys" | "more">) => [
  keys,
  ...more,
];
const sameAny = (a: readonly string[], b: readonly string[]) =>
  a.some((one) => b.some((other) => same(one, other)));
const nameOf = ({ circle, down, phase }: Place) =>
  JSON.stringify([
    circle,
    phase,
    down
      .map((one) => `${allOf(one).map(mainKeyOf).join("|")} ${one.held}`)
      .sort(),
  ]);

/** The keys `exit` hands on to the app in front. */
const handedOnBy = (exit: EditableExit): string[] =>
  stepsOf(exit).flatMap((step) =>
    step.do === "pass_key" && typeof step.key === "string" ? [step.key] : [],
  );

/** Where `exit` leads from `place`; null where its key can't do that. A key
 * handed on to the app in front is down there no more, and what records changes
 * by its actions alone. */
const stepTo = (exit: EditableExit, place: Place): Place | null => {
  const next = moved(exit, place);
  const handedOn = handedOnBy(exit);
  return (
    next && {
      ...next,
      phase: phaseThrough(stepsOf(exit), place.phase),
      down: next.down.filter(
        ({ keys }) => !handedOn.some((key) => same(key, keys)),
      ),
    }
  );
};

/** Where the key of `exit` leads from `place` by itself. */
const moved = (
  exit: EditableExit,
  { down }: Place,
): Omit<Place, "phase"> | null => {
  const all = keysOfExit(exit);
  const [keys, ...more] = all;
  const others = down.filter((one) => !sameAny(allOf(one), all));
  const own = down.find((one) => sameAny(allOf(one), all));
  switch (exit.on) {
    case "command":
      return { circle: exit.to, down };
    case "press":
      return own
        ? null
        : {
            circle: exit.to,
            down: [
              ...others,
              { keys, held: false, ...(more.length > 0 && { more }) },
            ],
          };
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
  const rest: Place = { circle: 0, down: [], phase: "idle" };
  const places = [rest];
  const seen = new Set(places.map(nameOf));
  const out = grouped(exits, ({ from }) => from);
  for (const place of places)
    for (const exit of out.get(place.circle) ?? []) {
      const next = stepTo(exit, place);
      // Rest is without keys, also where a workflow of before leads there
      // with one down.
      const there = next?.circle === 0 ? rest : next;
      if (!there || seen.has(nameOf(there))) continue;
      seen.add(nameOf(there));
      places.push(there);
    }
  placesKnown.set(exits, { count: exits.length, places });
  return places;
};

/** Whether `circle` has a box for letting go of `keys`. */
const letsGo = (exits: EditableExit[], circle: number, keys: string) =>
  exits.some(
    (exit) =>
      exit.from === circle &&
      exit.on === "release" &&
      keysOfExit(exit).some((key) => same(key, keys)),
  );

/** Of each place in `drawn` the first it is drawn as one with (`as_one` in
 * `workflow/diagram.rs`): the same but for keys whose release isn't there, and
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
  const alike = new Map<string, number>();
  drawn.forEach((place, at) => {
    const down = place.down.filter(({ keys }) =>
      letsGo(exits, place.circle, keys),
    );
    const name = nameOf({ ...place, down });
    if (!alike.has(name)) alike.set(name, at);
    join(alike.get(name)!, at);
  });
  // Those of several presses that share a key are come to with that one alike.
  drawn.forEach((place, at) =>
    drawn.slice(0, at).forEach((other, before) => {
      const areAlike =
        nameOf({ ...place, down: [] }) === nameOf({ ...other, down: [] }) &&
        place.down.length === other.down.length &&
        place.down.every((one) =>
          other.down.some(
            (key) =>
              (one.more && key.more && sameAny(allOf(one), allOf(key))) ||
              nameOf({ ...place, down: [one] }) ===
                nameOf({ ...place, down: [key] }),
          ),
        );
      if (areAlike) join(before, at);
    }),
  );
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

interface DrawnState extends Place {
  /** Its number, where the picture draws its circle once more. */
  number?: number;
}

/** Whether `exit` says only that its state ignores the key. */
const ignores = (exit: EditableExit): boolean =>
  exit.on === "press" && exit.from === exit.to && stepsOf(exit).length === 0;

/** `all` as an exit of the file has them. */
const asExitKeys = ([keys, ...more_keys]: readonly string[]) => ({
  keys,
  ...(more_keys.length > 0 && { more_keys }),
});

const comboOf = (keys: string): WorkflowCombo => ({
  keys,
  main_key: mainName(keys),
  modifiers: [],
});

/** The picture of `exits`: its states and transitions, the places each state is
 * drawn for, and the boxes no key ever comes to, which stand there all the
 * same. */
const drawnOf = (exits: EditableExit[]) => {
  const places = placesOf(exits);
  // The hold time alone tells no two states of a circle apart.
  const unheld = ({ down, ...place }: Place): Place => ({
    ...place,
    down: down.map((one) => ({ ...one, held: false })),
  });
  const drawn: Place[] = [];
  const at = new Map<string, number>();
  for (const place of places.map(unheld))
    if (!at.has(nameOf(place))) {
      at.set(nameOf(place), drawn.length);
      drawn.push(place);
    }
  const indexOf = (place: Place) => at.get(nameOf(unheld(place))) ?? -1;
  const one = asOne(exits, drawn, indexOf);
  const shown = drawn.map((_, at) => at).filter((at) => one[at] === at);
  const wayOf = (
    exit: EditableExit,
    from: number,
    to: number | null,
  ): WorkflowTransition => {
    const keys = exit.keys ?? "";
    return {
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
      to,
      exit: exit.id,
      steps: stepsOf(exit).map(asDrawn),
      ...(exit.more_keys?.length && { more: exit.more_keys.map(comboOf) }),
    };
  };
  const ways = drawn.flatMap((place, from) =>
    exits.flatMap((exit) => {
      const after =
        exit.from === place.circle && exit.on !== "command"
          ? stepTo(exit, place)
          : null;
      // The key is as it was.
      const next = after && ignores(exit) ? place : after;
      return next
        ? [wayOf(exit, from, next.circle === 0 ? null : indexOf(next))]
        : [];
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
    const groups = alike.flatMap((other) =>
      other.down.filter(({ more }) => more),
    );
    const known = new Map(groups.map((one) => [allOf(one).join(), one]));
    return {
      ...drawn[at],
      down: [...down.filter(({ more }) => !more), ...known.values()],
    };
  });
  const stateOf = (circle: number) => {
    const at = states.findIndex((one) => one.circle === circle);
    return at >= 0 ? at : states.push({ circle, down: [], phase: "idle" }) - 1;
  };
  const never = exits.filter(
    (one) =>
      one.on !== "command" && !transitions.some(({ exit }) => exit === one.id),
  );
  for (const exit of never)
    transitions.push(
      wayOf(exit, stateOf(exit.from), exit.to === 0 ? null : stateOf(exit.to)),
    );
  let last = Math.max(...states.map(({ circle }) => circle));
  const isFirst = (circle: number, at: number) =>
    states.findIndex((one) => one.circle === circle) === at;
  return {
    // Drawn once more, a state has a number of its own.
    states: states.map(
      (state, at): DrawnState => ({
        ...state,
        ...(isFirst(state.circle, at) ? {} : { number: ++last }),
      }),
    ),
    places: grouped(places, (place) => shown.indexOf(one[indexOf(place)])),
    transitions,
    never,
  };
};

/** Which keys are down in each state as it is drawn, as the program says it. */
export const keysAtOf = (
  editing: Pick<WorkflowEditing, "exits" | "circles">,
): KeysAt[] => {
  const { exits, circles } = editing;
  const { states, places } = drawnOf(exits);
  const all = states.map(({ circle, number }, at): KeysAt => {
    const ways = places.get(at) ?? [];
    // Of a transition's several keys each is down on some ways only.
    const all = ways.flatMap(({ down }) =>
      down.flatMap((one) =>
        allOf(one).map((keys) => ({ keys, held: one.held, more: one.more })),
      ),
    );
    const down: KeyDownAt[] = [];
    for (const { keys, more } of all) {
      if (down.some((one) => same(one.keys, keys))) continue;
      const own = all.filter((one) => same(one.keys, keys));
      const always = !more && own.length === ways.length;
      // Where no exit waits for its release it goes up all the same and can
      // be pressed again; with a secret recording's key, that one ends.
      const goesUp =
        !letsGo(exits, circle, keys) &&
        !ways.some(({ phase }) => phase === "secret");
      down.push({
        keys,
        main_key: mainName(keys),
        always,
        held: own.every((one) => one.held),
        pressable: !always || goesUp,
      });
    }
    return { circle, ...(number === undefined ? {} : { number }), down };
  });
  return circles.flatMap((circle) => {
    const drawn = all.filter((one) => one.circle === circle);
    return drawn.length > 0 ? drawn : [{ circle, down: [] }];
  });
};

const PIECES: WorkflowView["pieces"] = {
  text: { along: true, after: "disabled" },
  context: { along: true, after: "kept" },
};

export interface Pretended {
  exits: EditableExit[];
  names: CircleName[];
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
  return { ...editing, keys_at: keysAtOf(editing) };
};

const mainKeysOf = ({ main_key, more = [] }: WorkflowTransition) => [
  main_key,
  ...more.map((one) => one.main_key),
];

/** The taps the core names in a picture (`workflow/diagram/taps.rs`), none at the
 * states `unseen`: those with a name, and those a release is missing in. */
const tapsIn = (
  { states, transitions }: WorkflowView["diagram"],
  unseen: ReadonlySet<number>,
): WorkflowView["taps"] =>
  states.flatMap(({ circle }, state) => {
    const all = transitions.map((way, index) => ({ ...way, index }));
    const into = all.filter(({ to }) => to === state);
    const out = all.filter(({ from }) => from === state);
    const [release, ...more] = out.filter(({ on }) => on === "release");
    const holds = out.filter(({ on }) => on === "time");
    const isTap =
      into.length > 0 &&
      release !== undefined &&
      more.length === 0 &&
      holds.length < 2 &&
      out.length === 1 + holds.length &&
      into.every(({ on, steps }) => on === "press" && steps.length === 0) &&
      into.every((press) =>
        out.every((way) =>
          mainKeysOf(press).every((key) => mainKeysOf(way).includes(key)),
        ),
      ) &&
      !unseen.has(circle);
    return isTap
      ? [
          {
            state,
            presses: into.map(({ index }) => index),
            release: release.index,
            hold: holds[0]?.index ?? null,
          },
        ]
      : [];
  });

/** The keys down for sure, not those one of which is. */
const heldIn = ({ down }: Pick<Place, "down">) =>
  down.filter(({ more }) => !more).map(({ keys }) => keys);

/** What the page reads of `workflow` to draw it. */
export const viewOf = ({ exits, names }: Pretended): WorkflowView => {
  const { states, places, transitions, never } = drawnOf(exits);
  // The box into a state where nothing says what the release of a key does, by
  // `nothing_ends` in `workflow/runnable.rs`: where a recording runs and no box
  // is drawn, what is missing is its end.
  const lacking = transitions.flatMap(({ exit, from, to }) => {
    const at = states[from];
    const lacks = (...all: Lacks[]) => [
      {
        id: exit,
        state: at.circle,
        down: heldIn(at),
        phase: at.phase,
        lacks: all,
      },
    ];
    if (to === null) {
      const steps = exits.find(({ id }) => id === exit);
      return steps && phaseThrough(stepsOf(steps), at.phase) !== "idle"
        ? lacks({ kind: "end-of-recording", state: at.circle, keys: [] })
        : [];
    }
    const { circle } = states[to];
    const there = places.get(to) ?? [];
    const down = there.flatMap((place) => place.down.flatMap(allOf));
    const keys = [...new Set(down)].filter(
      (key) => !letsGo(exits, circle, key),
    );
    // Of several those that are let go of there work.
    const own = keysOfExit(exits.find(({ id }) => id === exit)!);
    const off = keys.filter((key) => own.includes(key));
    if (off.length > 0 && off.length < own.length)
      return off.flatMap((key) =>
        lacks({ kind: "release", keys: [key], state: circle }).map((one) => ({
          ...one,
          keys: key,
        })),
      );
    const isEmpty = !exits.some((one) => one.from === circle);
    const kind =
      states[to].phase !== "idle" && isEmpty ? "end-of-recording" : "release";
    return keys.length === 0 || at.circle === circle
      ? []
      : lacks(
          ...keys.map((key): Lacks => ({ kind, keys: [key], state: circle })),
        );
  });
  // Said of the keys whose way goes on there, where that are several.
  const oneOfIn = (circle: number, down: Place["down"]) => {
    const groups = down
      .map((one) => allOf(one).filter((key) => letsGo(exits, circle, key)))
      .filter((keys) => keys.length > 1);
    return groups.length > 0
      ? { one_of: groups.map((keys) => keys.map(comboOf)) }
      : {};
  };
  const diagram = {
    states: states.map(({ down, ...state }) => ({
      ...state,
      held: heldIn({ down }),
      main_keys: heldIn({ down }).map(mainName),
      ...oneOfIn(state.circle, down),
    })),
    transitions,
  };
  return {
    follows_defaults: false,
    hold_ms: 300,
    pieces: PIECES,
    diagram,
    taps: tapsIn(
      diagram,
      new Set([
        ...names.map(({ circle }) => circle),
        // A key let go of nowhere is missed by nobody.
        ...lacking.flatMap(({ lacks }) =>
          lacks.flatMap((lack) =>
            "keys" in lack &&
            "state" in lack &&
            lack.keys.some((key) =>
              exits.some(({ from }) => letsGo(exits, from, key)),
            )
              ? [lack.state]
              : [],
          ),
        ),
      ]),
    ),
    // Who registers a key, the pretended core doesn't know: each is caught.
    ignored: exits.filter(ignores).flatMap((exit) =>
      keysOfExit(exit).map((keys) => ({
        exit: exit.id,
        keys,
        goes: "caught" as const,
        keeps_off: null,
      })),
    ),
    exit_pieces: [],
    hints: [],
    prompts: [],
    unregistered: [],
    unreached_states: [],
    unreached_transitions: [],
    left_out: [],
    cancel_keys: "escape",
    keys_unheard: null,
    not_running: [
      ...never.map(({ id, from }) => {
        const at = states.findIndex(({ circle }) => circle === from);
        return {
          id,
          state: from,
          down: heldIn(states[at]),
          phase: states[at].phase,
          lacks: [{ kind: places.has(at) ? "never-happens" : "nobody-comes" }],
        };
      }),
      ...lacking,
      // A key more at a release or a hold is down there on no way.
      ...transitions.flatMap(({ exit, from, on, keys, more = [] }) => {
        const down = (places.get(from) ?? []).flatMap((one) =>
          one.down.flatMap(allOf),
        );
        const all = [keys, ...more.map((one) => one.keys)];
        const extra = all.filter((key) => !sameAny([key], down));
        return on === "press" || extra.length === all.length
          ? []
          : extra.map((key) => ({
              id: exit!,
              state: states[from].circle,
              down: heldIn(states[from]),
              phase: states[from].phase,
              keys: key,
              lacks: [{ kind: "never-happens" as const }],
            }));
      }),
    ],
  } as unknown as WorkflowView;
};

/** Whether one state can't have both `a` and `b`, since a key would do two
 * things there. */
const sameEvent = (a: EditableExit, b: EditableExit): boolean =>
  a.from === b.from &&
  a.on === b.on &&
  a.on !== "command" &&
  keysOfExit(a).some((one) =>
    keysOfExit(b).some((other) => samePress(one, other)),
  );

/** The exits that share their key with another one in their state. */
const keyTwice = (exits: EditableExit[]): EditableExit[] =>
  exits.filter(
    (exit) =>
      exits.some((one) => one !== exit && sameEvent(one, exit)) ||
      keysOfExit(exit).some((key, at, all) =>
        all.slice(0, at).some((one) => samePress(one, key)),
      ),
  );

/** An id no exit has. */
const freshId = (exits: EditableExit[]): string => {
  let n = 1;
  while (exits.some(({ id }) => id === `w${n}`)) n += 1;
  return `w${n}`;
};

const onlyRemoves = (edit: WorkflowEdit): boolean =>
  edit.op === "several"
    ? edit.edits.length > 0 && edit.edits.every(onlyRemoves)
    : edit.op === "remove_exit";

/** The exits that can happen: whose key is down, or up, on some way to their
 * state (`happening.rs`). */
const happening = (exits: EditableExit[]): Set<string> => {
  const places = placesOf(exits);
  return new Set(
    exits
      .filter((exit) =>
        places.some((at) => at.circle === exit.from && stepTo(exit, at)),
      )
      .map(({ id }) => id),
  );
};

/** What `edit`, which left `exits` of those `before`, leaves in the end: where it
 * deletes and does nothing else, what one gets to from rest, and no release or
 * hold time that could come before and can't any more
 * (`change::leave_possible`). */
export const leftBy = (
  edit: WorkflowEdit,
  before: EditableExit[],
  exits: EditableExit[],
): EditableExit[] => {
  if (!onlyRemoves(edit)) return exits;
  const [came, comes] = [happening(before), happening(exits)];
  const reached = new Set([0]);
  for (const at of reached)
    for (const { from, to } of exits) if (from === at) reached.add(to);
  return exits.filter(
    ({ id, on, from }) =>
      reached.has(from) &&
      (!["release", "time"].includes(on) || !came.has(id) || comes.has(id)),
  );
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
  /** What a part of the change is refused with by itself. */
  let refused: string | null = null;
  const make = (one: WorkflowEdit): void => {
    if ("exit" in one && one.exit && !exits.some(({ id }) => id === one.exit))
      refused ??= `exit-not-found:${one.exit}`;
    if (one.op === "set_keys" && one.keys.length === 0)
      refused ??= "exit-without-key";
    if (refused !== null) return;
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
          exit.id === one.exit
            ? { ...exit, on: one.on, keys: one.keys, more_keys: undefined }
            : exit,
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
      case "set_keys": {
        const of = one.exit ?? exits[exits.length - 1].id;
        exits = exits.map((exit) =>
          exit.id === of
            ? { ...exit, more_keys: undefined, ...asExitKeys(one.keys) }
            : exit,
        );
        return;
      }
      default:
        throw new Error(`The pretended program knows no ${one.op}`);
    }
  };
  make(edit);
  if (refused !== null) return refused;
  if (missing !== null) return `circle-not-found:${missing}`;
  exits = leftBy(edit, workflow.exits, exits);
  const twice = keyTwice(workflow.exits).length > 0 ? [] : keyTwice(exits);
  const there = twice.find((exit) =>
    workflow.exits.some(
      (was) =>
        was.id === exit.id &&
        was.on === exit.on &&
        keysOfExit(was).join() === keysOfExit(exit).join(),
    ),
  );
  if (twice.length > 0) return `key-in-state:${(there ?? twice[0]).id}`;
  return {
    exits: editingOf({ exits, names }).exits,
    names: names.filter((name) =>
      exits.some(({ from, to }) => [from, to].includes(name.circle)),
    ),
  };
};

/** What the program answers where the page has `edit` tried
 * (`page::tried`): the exits that would go, or why it wouldn't go in. */
export const triedBy = (
  workflow: Pretended,
  edit: WorkflowEdit,
): Result<string[], string> => {
  const next = editedBy(workflow, edit);
  if (typeof next === "string") return { status: "error", error: next };
  const left = new Set(next.exits.map(({ id }) => id));
  const gone = workflow.exits.map(({ id }) => id).filter((id) => !left.has(id));
  return { status: "ok", data: gone };
};
