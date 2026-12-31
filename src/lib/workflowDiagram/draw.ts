/**
 * The drawer of the workflow diagram, the one of the approved drawing
 * (the first approved drawing's `core.js`, and the user's keys drawn again from the
 * model in main as `users-keys.svg`): it numbers the states of an unfolded
 * workflow, merges equal ones, names each event by the key that moves,
 * lays the picture out with ELK, takes the needless steps out of its lines
 * (`straighten.ts`) and draws it as SVG.
 *
 * Every step keeps the order of the original, so the drawing's own model
 * gives the approved picture byte for byte (`draw.test.ts`). What is new
 * beside it: the keys' names and the words come from outside (`KeyNames`,
 * `DrawWords`), the colours too (`Palette`, light and dark), and a box can
 * be drawn muted, for a key this system doesn't register, and with the
 * circles and lines beside it where nothing leads there.
 */

import type { Lacks, StatePhase } from "@/bindings";
import {
  CAP_ROW,
  capFoot,
  capsOf,
  CLOCK,
  drawCaps,
  keysOf,
  lineParts,
  PART_GAP,
  partWidth,
  type Cap,
  type LinePart,
} from "./caps";
import { stateNumbers } from "./stateNumbers";
import { SPACING, straighten, type JumpRoom } from "./straighten";
import { esc, f1, fits, FS, natural, type Widths } from "./svgText";

/** What the drawer uses of an ELK instance. */
export interface Layouter {
  layout(graph: ElkNode): Promise<ElkNode>;
  /** Lays `graph` out and straightens its lines (`straighten`), both away
   * from this thread; where not given, the drawer does the second itself. */
  layoutStraight?(graph: ElkNode, room: JumpRoom): Promise<ElkNode>;
}

/** The part of ELK's graph the drawer reads and writes. */
export interface ElkNode {
  id: string;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  children?: ElkNode[];
  ports?: { id: string; layoutOptions?: Record<string, string> }[];
  labels?: { text?: string; width?: number; height?: number }[];
  edges?: ElkEdge[];
  layoutOptions?: Record<string, string>;
}

interface ElkEdge {
  id: string;
  sources: string[];
  targets: string[];
  sections?: {
    startPoint: { x: number; y: number };
    endPoint: { x: number; y: number };
    bendPoints?: { x: number; y: number }[];
  }[];
}

/** The combinations a transition is on, in the file's order: any of them does
 * it. */
export const combosOf = ({
  key,
  more = [],
}: {
  key: string;
  more?: string[];
}) => [key, ...more];

/** What moves a box's key; a "tap" is its press and its release at once, which
 * only the compact picture draws. */
export type Moves = "press" | "release" | "time" | "tap";

/** A state of the unfolded workflow: the keys down. The first is rest. */
export interface DrawState {
  held: string[];
  /** The circle's number as a larger picture writes it, for an excerpt
   * of that picture; where not given, the one of the workflow's circle
   * (`stateNumbers.ts`), and without that one the layout numbers it. */
  number?: number;
  /** The workflow's circle it shows, for a page that changes it. */
  circle?: number;
  /** The number the core calls it by, where that isn't its circle's. */
  called?: number;
  /** The name a person gave it, below the circle; the circles without one
   * are drawn as if there were no names. */
  name?: string;
  /** Of each group exactly one is down, which isn't among `held`. */
  oneOf?: string[][];
  /** What records there; where not given, nothing. */
  phase?: StatePhase;
  /** Nothing leads there: drawn grey and dashed. */
  dead?: boolean;
}

/** What a box does in one step: the action, and what it does it with ("with
 * the instruction"), which is none of its own. */
export interface DrawAction {
  does: string;
  /** The same with the key it presses marked (`keyedText.ts`), as it is
   * drawn; where not given, it presses none. */
  says?: string;
  with: string[];
}

/** A release that isn't there: of which key, and in which state. */
export interface LackedRelease {
  from: number;
  keys: string;
  /** The others one of which is down there in its place. */
  more?: string[];
}

/** One way out of a state. */
export interface DrawTransition {
  from: number;
  on: Moves;
  /** The key that moves, as `KeyNames` reads it. */
  key: string;
  /** Further combinations that do the same, each on its own. */
  more?: string[];
  /** Those of them that don't work there, though others do, and why. */
  stopped?: { keys: string; lacks: Lacks[] }[];
  /** The key it is pressed with, for an action that presses that one again: ""
   * where it is one of several, null where it has none. */
  own?: string | null;
  /** Any key the state names no exit for. */
  other: boolean;
  /** The state it leads to; null for rest. */
  to: number | null;
  /** What it does, for comparing two transitions. */
  sig: string;
  /** What it does, in words (the box's second line). */
  text: string;
  /** What it does, one step per line, each after a bullet; where given,
   * the box draws these lines in place of `text`. */
  steps?: string[];
  /** The same steps with what each is done with apart, which the box then
   * draws below its action, set in and without a bullet. */
  actions?: DrawAction[];
  /** Drawn grey and dashed: the system doesn't register its key. */
  muted: boolean;
  /** It never happens: drawn grey and dashed as a muted one, with its
   * lines. Unlike `muted` it doesn't keep two states apart that go on
   * alike, so the picture lies as if everything happened. */
  dead?: boolean;
  /** What it lacks to run in the state it leaves: drawn grey and dashed
   * with its lines, and marked by the page. */
  lacks?: Lacks[];
  /** The releases missing by that, each with the state it is missing in. */
  releases?: LackedRelease[];
  /** The workflow's exit it takes, for a page that changes it. */
  exit?: string | null;
  /** The exit of the press a tap or a hold of the compact picture begins
   * with. */
  pressed?: string | null;
  /** It lets go of a key that is tapped, as the core says. */
  tap?: boolean;
  /** It begins a recording where none runs, or ends the one that runs. */
  recording?: "begins" | "ends";
  /** No way out but the place of a release a box lacks and nothing is stored
   * for: drawn empty and dashed with nothing behind it. */
  missing?: boolean;
}

export interface Graph {
  states: DrawState[];
  trans: DrawTransition[];
}

/** How keys read: a combination's modifiers and main key, and its name. */
export interface KeyNames {
  parts(key: string): { mods: string[]; main: string };
  /** The modifiers in the order a name lists them. */
  modOrder: string[];
  /** The name of `mods` with `main` ("" for modifiers alone). */
  name(mods: string[], main: string): string;
  /** One key's label on its cap (a modifier or a main key); the name of
   * the key alone where not given. */
  cap?(key: string): string;
}

export interface DrawWords {
  title: string;
  corner: string;
  press(name: string): string;
  release(name: string): string;
  /** A hold time that ran out, named by its whole combination ("⌃ Leertaste
   * festhalten"; the user's choice of 2026-12-18 for "Zeit abgelaufen"). */
  hold(name: string): string;
  /** Pressed and let go of, in the compact picture. */
  tap(name: string): string;
  /** Several names, any of which is meant. */
  either(names: string[]): string;
  /** What happens to the key without its name, beside its caps. */
  moves: Record<Moves, string>;
  otherKey: string;
  /** The label of the cap that stands for any other key; `otherKey`
   * where not given. */
  otherKeyCap?: string;
  /** A line below the picture, outside the graph; none where empty. */
  footer?: string;
}

export interface Palette {
  background: string;
  ink: string;
  line: string;
  circleFill: string;
  circleStroke: string;
  boxFill: string;
  boxStroke: string;
  corner: string;
  mutedFill: string;
  mutedInk: string;
  /** A key's cap up, down, and held past its hold time, with its ink:
   * the three fills must stay apart in brightness (`levelContrast`). */
  capUp: string;
  capUpInk: string;
  capDown: string;
  capDownInk: string;
  capHeld: string;
  capHeldInk: string;
  /** A cap's edge, the drop of a key that is up, and the clock. */
  capEdge: string;
}

/** The approved drawing's colours. */
export const LIGHT: Palette = {
  background: "white",
  ink: "#1d2433",
  line: "#5b6372",
  circleFill: "#D6E6FF",
  circleStroke: "#3D6FB6",
  boxFill: "#FFF1C2",
  boxStroke: "#C9A227",
  corner: "#3b4456",
  mutedFill: "#F1F2F4",
  mutedInk: "#6b7280",
  capUp: "#FBFBFB",
  capUpInk: "#1E3A44",
  capDown: "#8AA4AE",
  capDownInk: "#0B1A1F",
  capHeld: "#1E3A44",
  capHeldInk: "#FBFBFB",
  capEdge: "#1E3A44",
};

export const DARK: Palette = {
  background: "#16181d",
  ink: "#e6e8ec",
  line: "#9aa3b2",
  circleFill: "#1f3556",
  circleStroke: "#7aa7e6",
  boxFill: "#3a3218",
  boxStroke: "#c9a227",
  corner: "#b8bfcc",
  mutedFill: "#24262b",
  mutedInk: "#9095a0",
  capUp: "#e6e8ec",
  capUpInk: "#16181d",
  capDown: "#7D8797",
  capDownInk: "#0b0d10",
  capHeld: "#101216",
  capHeldInk: "#e6e8ec",
  capEdge: "#b8bfcc",
};

const R0 = 18,
  BALL = 5,
  PAD = 6,
  LINE = 16;

const key = (v: unknown) => JSON.stringify(v);
// Python's default string order (code points); the keys here are in the BMP
const cmp = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
type Tuple = (string | number | boolean | Tuple)[];
function cmpTuple(a: Tuple, b: Tuple): number {
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    const x = a[i],
      y = b[i];
    let c: number;
    if (Array.isArray(x)) c = cmpTuple(x, y as Tuple);
    else if (typeof x === "boolean") c = (x ? 1 : 0) - (y ? 1 : 0);
    else if (typeof x === "number" && typeof y === "number") c = x - y;
    else c = cmp(String(x), String(y));
    if (c) return c;
  }
  return a.length - b.length;
}
const sortedTuples = (l: Tuple[]) => l.slice().sort(cmpTuple);

/** What is grey is dashed too, for eyes that don't tell the greys apart. */
const DASHED = ` stroke-dasharray="4 3"`;

/** The head of a line, as the marker `id`. */
const arrow = (id: string, fill: string) =>
  `<marker id="${id}" viewBox="0 0 10 10" refX="10" refY="5" markerWidth="7" markerHeight="7" orient="auto">` +
  `<path d="M0,0 L10,5 L0,10 z" fill="${fill}"/></marker>`;

/** Whether a box is drawn grey: its key isn't registered here, or it
 * never happens. */
const isGrey = (b: Pick<DrawTransition, "muted" | "dead">) =>
  b.muted || !!b.dead;

/** Whether something is missing for it to run where it stands. */
const stops = (b: Pick<DrawTransition, "lacks"> | undefined) =>
  !!b?.lacks?.length;

interface Box extends DrawTransition {
  /** The exits of every transition the box stands for. */
  exits?: string[];
  id?: number;
  event?: string;
  /** The combination the event names. */
  names?: string;
  caps?: Cap[];
  lines?: BoxLine[];
  /** How many of them name its event. */
  heads?: number;
  k?: number;
  bw?: number;
  bh?: number;
}

/** The states numbered by a walk from rest in the transitions' order, then
 * those no way from rest leads to. */
function topo(g: Graph): number[] {
  const succ = new Map<number, number[]>();
  for (const t of g.trans) {
    if (t.to !== null && t.to !== t.from) {
      if (!succ.has(t.from)) succ.set(t.from, []);
      succ.get(t.from)!.push(t.to);
    }
  }
  const seen = new Set<number>();
  const from = (start: number) => {
    const post: number[] = [];
    const dfs = (u: number) => {
      seen.add(u);
      for (const v of (succ.get(u) || []).slice().reverse())
        if (!seen.has(v)) dfs(v);
      post.push(u);
    };
    if (!seen.has(start)) dfs(start);
    return post.reverse();
  };
  return g.states.flatMap((_, start) => from(start));
}

function physical(names: KeyNames, held: string[]): Set<string> {
  const k = new Set<string>();
  for (const c of held) {
    const { mods, main } = names.parts(c);
    mods.forEach((x) => k.add(x));
    k.add(main);
  }
  return k;
}

/** The keys of `whole` a name of `moved` lists. */
function namedKeys(
  names: KeyNames,
  moved: Set<string>,
  whole: string,
): ReturnType<KeyNames["parts"]> {
  const { mods, main } = names.parts(whole);
  const all = new Set([...mods, main]);
  if (moved.size === all.size && [...moved].every((x) => all.has(x)))
    return { mods, main };
  return {
    mods: names.modOrder.filter((c) => moved.has(c)),
    main: moved.has(main) ? main : "",
  };
}

export function moving(
  names: KeyNames,
  on: Moves,
  t: string,
  held: string[],
): Set<string> {
  const { mods, main } = names.parts(t);
  if (on === "press" || on === "tap") {
    const k = physical(names, held);
    return new Set([...mods, main].filter((x) => !k.has(x)));
  }
  // modifiers going up while their combination stays down
  if (!held.includes(t)) return new Set([...mods, main].filter((x) => x));
  const others = physical(
    names,
    held.filter((c) => c !== t),
  );
  return new Set([...physical(names, [t])].filter((x) => !others.has(x)));
}

/**
 * A box's event in words, on the combinations `named`. As the approved drawing
 * does, a key names only what moves: the modifiers already down are left out. A
 * hold time names its whole combination. Where leaving keys out would give two
 * boxes of one circle the same words (⇧↩ while ⇧ is down beside ↩), or where any
 * of several combinations does it, each is named whole.
 */
function eventOf(words: DrawWords, b: DrawTransition, named: string[]): string {
  const name = words.either(named);
  if (b.on === "time") return words.hold(name);
  if (b.on === "tap") return words.tap(name);
  if (b.other) return words.otherKey;
  return b.on === "press" ? words.press(name) : words.release(name);
}

/** The keys a box's event names. */
const keysNamed = (
  names: KeyNames,
  b: DrawTransition,
  held: string[],
  whole: boolean,
) =>
  whole || b.on === "time" || b.other
    ? names.parts(b.key)
    : namedKeys(names, moving(names, b.on, b.key, held), b.key);

/** Each box's event; where two different events of one circle would read
 * alike, those name their whole keys. */
function nameEvents(
  names: KeyNames,
  words: DrawWords,
  boxes: Box[],
  held: Map<number, string[]>,
) {
  const name = (b: Box, whole: boolean) => {
    const down = held.get(b.from)!;
    const each = combosOf(b).map((key) =>
      keysNamed(names, { ...b, key }, down, whole || !!b.more),
    );
    b.event = eventOf(
      words,
      b,
      each.map(({ mods, main }) => names.name(mods, main)),
    );
    b.names = [...each[0].mods, each[0].main].filter((x) => x).join("+");
  };
  for (const b of boxes) name(b, false);
  const alike = new Map<string, Box[]>();
  for (const b of boxes) {
    const at = key([b.from, b.event!]);
    alike.set(at, [...(alike.get(at) ?? []), b]);
  }
  for (const group of alike.values()) {
    const events = new Set(group.map((b) => key([b.on, b.key, b.other])));
    if (events.size < 2) continue;
    for (const b of group) name(b, true);
  }
}

/**
 * The combinations whose hold time ran out in each state: one a time
 * transition led there with, kept while all its keys stay down.
 */
function longOf(graph: Graph, names: KeyNames): Map<number, string[]> {
  const long = new Map<number, Set<string>>([[0, new Set()]]);
  for (let changed = true; changed; ) {
    changed = false;
    for (const t of graph.trans) {
      const from = long.get(t.from);
      if (!from || t.to === null) continue;
      let next = [...from];
      if (t.on === "time") next.push(t.key);
      if (t.on === "release") {
        const gone = moving(names, "release", t.key, graph.states[t.from].held);
        next = next.filter((c) => !keysOf(names, [c]).some((k) => gone.has(k)));
      }
      const to = long.get(t.to) ?? new Set<string>();
      for (const c of next)
        if (!to.has(c)) {
          to.add(c);
          changed = true;
        }
      long.set(t.to, to);
    }
  }
  return new Map([...long].map(([s, l]) => [s, [...l]]));
}

export interface Merged {
  /** Each state with the combinations down and those of them whose hold
   * time ran out (`long`). */
  states: {
    id: number;
    held: string[];
    long: string[];
    number?: number;
    name?: string;
    oneOf?: string[][];
    phase: StatePhase;
    /** The workflow's circles of the states merged into it. */
    circles: number[];
    /** The numbers the core calls those states by. */
    called: number[];
    /** Nothing leads to any of them. */
    dead: boolean;
  }[];
  boxes: Box[];
}

/** The graph numbered from rest, equal states merged, each box named. */
export function mergedGraph(
  graph: Graph,
  names: KeyNames,
  words: DrawWords,
): Merged {
  const order = topo(graph);
  const ids = new Map(order.map((s, i) => [s, i]));
  const longs = longOf(graph, names);
  const allStates = order.map((s) => ({
    id: ids.get(s)!,
    held: graph.states[s].held.slice(),
    long: longs.get(s) ?? [],
    number: graph.states[s].number,
    name: graph.states[s].name,
    oneOf: graph.states[s].oneOf,
    phase: graph.states[s].phase ?? "idle",
    circles: [] as number[],
    called: [] as number[],
    dead: !!graph.states[s].dead,
  }));
  const allBoxes: Box[] = graph.trans
    .filter((t) => ids.has(t.from))
    .map((t) => ({
      ...t,
      from: ids.get(t.from)!,
      to: t.to === null ? null : ids.get(t.to)!,
      ...(t.releases && {
        releases: t.releases.map((one) => ({
          ...one,
          from: ids.get(one.from)!,
        })),
      }),
    }));
  const states = allStates.map((s) => s.id);
  const out = new Map<number, Box[]>(states.map((s) => [s, []]));
  for (const b of allBoxes) out.get(b.from)!.push(b);
  // Only one state of a workflow's file is drawn as one, whichever keys are
  // down in it, and only where the same records: a box is one entry of the file, and two that do the same are
  // two (user, 2026-12-29). States numbered by a larger picture stay apart, and
  // so do two of different names, and those of a workflow no key leads out of
  // yet: each is where one goes on from, with its own keys down.
  const named = [...new Set(allStates.map((s) => s.name ?? ""))].sort(
    (a, b) => Number(a !== "") - Number(b !== ""),
  );
  const isEnd = (id: number) =>
    out.get(id)!.length === 0 && graph.states[order[id]].circle !== undefined;
  const kinds = new Map<string, number>();
  let block = new Map(
    allStates.map((s) => {
      const kind = key([
        s.number ?? -1,
        named.indexOf(s.name ?? ""),
        graph.states[order[s.id]].circle ?? -1,
        s.phase,
        isEnd(s.id) ? s.id : -1,
      ]);
      if (!kinds.has(kind)) kinds.set(kind, kinds.size);
      return [s.id, kinds.get(kind)!];
    }),
  );
  // Rest as a target is a block of its own from the start: with that of a
  // state without a number and a name, a key that leads away from rest and
  // back would do the same at both ends, and the two were drawn as one.
  const REST_BLOCK = -2;
  for (;;) {
    const sigs = new Map<string, number>(),
      nb = new Map<number, number>();
    for (const s of states) {
      const sig = key([
        block.get(s)!,
        sortedTuples(
          out
            .get(s)!
            .map((b) => [
              b.on,
              combosOf(b),
              b.other,
              b.sig,
              b.muted,
              b.to === null ? REST_BLOCK : block.get(b.to)!,
            ]),
        ),
      ]);
      if (!sigs.has(sig)) sigs.set(sig, sigs.size);
      nb.set(s, sigs.get(sig)!);
    }
    if (sigs.size === new Set(block.values()).size) break;
    block = nb;
  }
  const rep = new Map<number, number>();
  for (const s of states)
    if (!rep.has(block.get(s)!)) rep.set(block.get(s)!, s);
  // One drawn for several is dead only where each of them is.
  const alive = new Set(
    allStates.filter((s) => !s.dead).map((s) => block.get(s.id)!),
  );
  const keep = allStates
    .filter((s) => rep.get(block.get(s.id)!) === s.id)
    .map((s) => ({ ...s, dead: !alive.has(block.get(s.id)!) }));
  const boxKey = (b: Box) =>
    key([
      block.get(b.from)!,
      b.on,
      combosOf(b),
      b.other,
      b.sig,
      b.muted,
      b.to === null ? REST_BLOCK : block.get(b.to)!,
    ]);
  const happens = new Set(allBoxes.filter((b) => !b.dead).map(boxKey));
  // One drawn for several says what any of them lacks.
  const lacking = new Map<string, Lacks[]>();
  for (const b of allBoxes)
    for (const lack of b.lacks ?? []) {
      const all = lacking.get(boxKey(b)) ?? [];
      if (!all.some((one) => key(one) === key(lack)))
        lacking.set(boxKey(b), [...all, lack]);
    }
  const released = new Map<string, LackedRelease[]>();
  for (const b of allBoxes)
    for (const release of b.releases ?? []) {
      const all = released.get(boxKey(b)) ?? [];
      const one = { ...release, from: rep.get(block.get(release.from)!)! };
      if (!all.some((other) => key(one) === key(other)))
        released.set(boxKey(b), [...all, one]);
    }
  const boxes = allBoxes
    .filter((b) => rep.get(block.get(b.from)!) === b.from)
    .map((b) => ({
      ...b,
      dead: !happens.has(boxKey(b)),
      lacks: lacking.get(boxKey(b)),
      releases: released.get(boxKey(b)),
      to: b.to === null ? null : rep.get(block.get(b.to)!)!,
    }));
  // What a page changes: the workflow's circles each drawn state shows,
  // and the exits each box stands for, its merged states' too.
  for (const s of allStates) {
    const kept = keep.find((k) => k.id === rep.get(block.get(s.id)!))!;
    const { circle, called = circle } = graph.states[order[s.id]];
    if (called !== undefined) kept.called.push(called);
    if (circle !== undefined && !kept.circles.includes(circle))
      kept.circles.push(circle);
  }
  const blockOf = (to: number | null) =>
    to === null ? REST_BLOCK : block.get(to)!;
  for (const b of allBoxes) {
    if (!b.exit) continue;
    const r = rep.get(block.get(b.from)!)!;
    const into = boxes.find(
      (k) =>
        k.from === r &&
        k.on === b.on &&
        key(combosOf(k)) === key(combosOf(b)) &&
        k.other === b.other &&
        k.sig === b.sig &&
        k.muted === b.muted &&
        blockOf(k.to) === blockOf(b.to),
    );
    for (const exit of [b.exit, b.pressed])
      if (into && exit && !(into.exits ??= []).includes(exit))
        into.exits.push(exit);
  }
  const held = new Map(keep.map((s) => [s.id, s.held]));
  nameEvents(names, words, boxes, held);
  return { states: keep, boxes };
}

function orderStates(g: Merged, startOrder: string[]) {
  const out = new Map<number, Box[]>(g.states.map((s) => [s.id, []]));
  for (const b of g.boxes) out.get(b.from)!.push(b);
  const k = (b: Box): Tuple => [
    startOrder.includes(b.key) ? startOrder.indexOf(b.key) : 9,
    b.on !== "time",
    b.on !== "release",
    b.key,
  ];
  for (const [, l] of out) l.sort((a, b) => cmpTuple(k(a), k(b)));
  const seen = new Set<number>(),
    order: number[] = [];
  const dfs = (u: number) => {
    seen.add(u);
    order.push(u);
    for (const b of out.get(u)!)
      if (b.to !== null && !seen.has(b.to)) dfs(b.to);
  };
  for (const { id } of g.states) if (!seen.has(id)) dfs(id);
  return { order, out };
}

/** The bullet before each step of a box drawn line by line. */
export const BULLET = "• ";

/** How far in the line below an action begins: under its words. */
const INDENT = 11;

/** The longest line of what an action is done with, in characters: more goes
 * on below, so that the box stays narrow. */
const WITH_LINE = 38;

/** A line of a box, and how far in it begins. */
interface BoxLine {
  parts: LinePart[];
  indent: number;
  bold?: boolean;
  /** Its keys don't work there. */
  muted?: boolean;
  /** How far up it stands beside the lines before it, taking no room below. */
  up?: number;
}

/** The last cap in a line, where it has any. */
const capIn = ({ parts }: BoxLine): Cap | undefined =>
  parts.flatMap((part) => (typeof part === "string" ? [] : part)).pop();
const lineHeight = (line: BoxLine) =>
  line.up ? 0 : capIn(line) ? CAP_ROW : LINE;
const lineWidth = (widths: Widths, { parts, indent, bold }: BoxLine) =>
  parts.reduce(
    (sum, part) => sum + partWidth(widths, part, bold) + PART_GAP,
    indent - PART_GAP,
  );

/** What an action is done with in lines, broken between two of them only. */
function withLines(all: readonly string[]): string[] {
  const lines: string[] = [];
  all.forEach((one, i) => {
    const text = i < all.length - 1 ? `${one},` : one;
    const last = lines[lines.length - 1];
    if (last !== undefined && last.length + 1 + text.length <= WITH_LINE)
      lines[lines.length - 1] = `${last} ${text}`;
    else lines.push(text);
  });
  return lines;
}

/** The lines under a box's event: its steps after bullets, each with what it
 * is done with below it, else its text on one line, else none. */
function lowerLines(b: DrawTransition, names: KeyNames): BoxLine[] {
  const line = (text: string, indent = 0) => ({
    parts: lineParts(names, text),
    indent,
  });
  if (b.missing) return [];
  if (b.actions?.length)
    return b.actions.flatMap((action) => [
      line(BULLET + (action.says ?? action.does)),
      ...withLines(action.with).map((text) => line(text, INDENT)),
    ]);
  if (b.steps?.length) return b.steps.map((s) => line(BULLET + s));
  return b.text ? [line(b.text)] : [];
}

/** The longest line of a circle's name, in characters: a longer name goes on
 * below. */
const NAME_LINE = 18;

/** Between a circle and its name: the page marks a chosen circle with a ring
 * around it. */
const NAME_GAP = 4;

/** A circle's name in lines, broken at its blanks, a word longer than a
 * line within it. */
export function nameLines(name: string): string[] {
  const lines: string[] = [];
  for (const word of name.split(/\s+/).filter((w) => w)) {
    const letters = [...word];
    for (let i = 0; i < letters.length; i += NAME_LINE) {
      const part = letters.slice(i, i + NAME_LINE).join("");
      const last = lines[lines.length - 1];
      if (
        i === 0 &&
        last !== undefined &&
        [...last].length + 1 + letters.length <= NAME_LINE
      )
        lines[lines.length - 1] = `${last} ${part}`;
      else lines.push(part);
    }
  }
  return lines;
}

/** How a circle is laid out: the room to the next one, which only those of a
 * stored workflow ask for (a pattern stays as it was approved), and the room
 * its name takes below it. */
function circleOptions(
  { name, circles }: Merged["states"][number],
  widths: Widths,
): Pick<ElkNode, "labels" | "layoutOptions"> {
  const layoutOptions: Record<string, string> = {
    "elk.portConstraints": "FIXED_SIDE",
  };
  if (circles.length)
    layoutOptions["elk.spacing.individual"] =
      `elk.spacing.nodeNode:${SPACING.circle}`;
  if (!name) return { layoutOptions };
  const lines = nameLines(name);
  return {
    labels: [
      {
        text: name,
        width: Math.max(...lines.map((line) => fits(widths, line, true))),
        height: lines.length * LINE + NAME_GAP,
      },
    ],
    layoutOptions: {
      ...layoutOptions,
      "elk.nodeLabels.placement": "OUTSIDE V_BOTTOM H_CENTER",
    },
  };
}

function elkGraph(
  g: Merged,
  startOrder: string[],
  widths: Widths,
  names: KeyNames,
  words: DrawWords,
) {
  const stateOf = new Map(g.states.map((s) => [s.id, s]));
  const { order, out } = orderStates(g, startOrder);
  const inc = new Map<number, Box[]>(order.map((s) => [s, []]));
  const nodes: ElkNode[] = [],
    edges: ElkEdge[] = [],
    boxes: Box[] = [];
  for (const sid of order)
    for (const b of out.get(sid)!) {
      boxes.push(b);
      if (b.to !== null) inc.get(b.to)!.push(b);
    }
  let r = 0;
  for (const sid of order)
    r = Math.max(
      r,
      Math.max(
        R0,
        5 * (Math.max(out.get(sid)!.length, inc.get(sid)!.length) + 1),
      ),
    );
  for (const sid of order) {
    const ports = out
      .get(sid)!
      .map((_, i) => ({
        id: `s${sid}o${i}`,
        layoutOptions: { "elk.port.side": "EAST" },
      }))
      .concat(
        inc.get(sid)!.map((_, i) => ({
          id: `s${sid}i${i}`,
          layoutOptions: { "elk.port.side": "WEST" },
        })),
      );
    nodes.push({
      id: `s${sid}`,
      width: 2 * r,
      height: 2 * r,
      ports,
      ...circleOptions(stateOf.get(sid)!, widths),
    });
  }
  boxes.forEach((b, k) => {
    b.k = k;
    const st = stateOf.get(b.from)!;
    // One row for each combination, and once beside them, in the middle, what
    // happens to it.
    const rows = combosOf(b).map((key): BoxLine => {
      const moves =
        b.on === "time" || b.other
          ? new Set<string>()
          : moving(names, b.on, key, st.held);
      const row = capsOf(names, words, { ...b, key }, st.held, st.long, moves);
      const muted = b.stopped?.some(({ keys }) => keys === key);
      return { parts: [row], indent: 0, muted };
    });
    b.caps = rows.flatMap(({ parts }) => parts[0] as Cap[]);
    const happens: BoxLine = {
      parts: [...(b.on === "time" ? [[CLOCK]] : []), words.moves[b.on]],
      indent: Math.max(...rows.map((row) => lineWidth(widths, row))) + PART_GAP,
      bold: true,
      up: ((rows.length + 1) / 2) * CAP_ROW,
    };
    const lower = lowerLines(b, names);
    b.lines = [...rows, happens, ...lower];
    b.heads = rows.length + 1;
    const w =
      Math.max(...b.lines.map((line) => lineWidth(widths, line))) + 2 * PAD + 2;
    const h = b.lines.reduce(
      (sum, line) => sum + lineHeight(line),
      lower.length ? 6 : 0,
    );
    b.bw = w;
    b.bh = h;
    const ball = b.to === null && !b.missing;
    const ports = [
      { id: `b${k}i`, layoutOptions: { "elk.port.side": "WEST" } },
    ];
    if (b.to !== null)
      ports.push({ id: `b${k}o`, layoutOptions: { "elk.port.side": "EAST" } });
    nodes.push({
      id: `b${k}`,
      width: w + (ball ? 2 * BALL + 8 : 0),
      height: h,
      ports,
      layoutOptions: { "elk.portConstraints": "FIXED_SIDE" },
    });
  });
  const oi = new Map<number, number>(),
    ii = new Map<number, number>();
  for (const b of boxes) {
    const s = b.from,
      o = oi.get(s) || 0;
    edges.push({
      id: `e${b.k}a`,
      sources: [`s${s}o${o}`],
      targets: [`b${b.k}i`],
    });
    oi.set(s, o + 1);
    if (b.to !== null) {
      const t = b.to,
        i = ii.get(t) || 0;
      edges.push({
        id: `e${b.k}b`,
        sources: [`b${b.k}o`],
        targets: [`s${t}i${i}`],
      });
      ii.set(t, i + 1);
    }
  }
  const graph: ElkNode = {
    id: "root",
    layoutOptions: {
      "elk.algorithm": "layered",
      "elk.direction": "RIGHT",
      "elk.edgeRouting": "ORTHOGONAL",
      "elk.layered.considerModelOrder.strategy": "NODES_AND_EDGES",
      "elk.layered.crossingMinimization.forceNodeModelOrder": "false",
      "elk.spacing.nodeNode": String(SPACING.node),
      "elk.layered.spacing.nodeNodeBetweenLayers": "34",
      "elk.spacing.edgeEdge": String(SPACING.edge),
      "elk.layered.spacing.edgeEdgeBetweenLayers": "16",
      "elk.spacing.edgeNode": String(SPACING.edgeNode),
      "elk.layered.spacing.edgeNodeBetweenLayers": "24",
      "elk.spacing.portPort": String(SPACING.port),
      "elk.layered.nodePlacement.strategy": "NETWORK_SIMPLEX",
      "elk.layered.mergeEdges": "false",
    },
    children: nodes,
    edges,
  };
  columns(graph);
  return { graph, boxes };
}

/** What leads to every node that no way from another begins at. */
const BEGIN = "";

/**
 * The start circles in one column, as in the approved picture: each node
 * gets the column of its longest way from rest, counted without the
 * takeovers (a box of a start circle that leads to another start circle),
 * and ELK takes the columns from there. A line never stays in a column:
 * circles have the even ones, boxes the odd. Where the ways from rest run in
 * a circle all the same, the boxes in it that lead no farther from rest
 * don't count either. A circle no way from rest leads to begins in rest's
 * column.
 */
function columns(graph: ElkNode) {
  const nodeOf = (port: string) =>
    port[0] === "s" ? port.split("o")[0].split("i")[0] : port.slice(0, -1);
  const begins: string[] = [];
  const succ = new Map([[BEGIN, begins]]);
  const into = new Set<string>();
  for (const e of graph.edges!) {
    const u = nodeOf(e.sources[0]),
      v = nodeOf(e.targets[0]);
    succ.set(u, [...(succ.get(u) ?? []), v]);
    into.add(v);
  }
  const rest = graph.children!.find(
    (n) => n.id.startsWith("s") && !into.has(n.id),
  )?.id;
  if (rest === undefined) return;
  const after = (u: string) => succ.get(u) ?? [];
  const reached = new Set<string>();
  const follow = (u: string) => {
    if (reached.has(u)) return;
    reached.add(u);
    after(u).forEach(follow);
  };
  for (const u of [rest, ...graph.children!.map((n) => n.id)]) {
    if (!reached.has(u)) begins.push(u);
    follow(u);
  }
  const starts = new Set(after(rest).flatMap(after));
  const takeover = new Set<string>();
  for (const c of starts)
    for (const box of after(c))
      for (const t of after(box))
        if (starts.has(t)) takeover.add(`${box}>${t}`);
  const depth =
    depths(graph, succ, takeover) ?? depths(graph, succ, waysBack(graph, succ));
  if (depth === null) return;
  // Two ways to say it, with the same columns: neither has ELK work them out
  // itself (its network simplex), which took most of a large picture's time.
  if (graph.children!.some((n) => n.labels)) {
    // By partitions, which tie each node of a column to each of the next: a
    // third slower than the other. That one moves what has a label (a
    // circle's name) by a rounding, a tenth of a pixel in a few pictures.
    for (const n of graph.children!)
      n.layoutOptions = {
        ...n.layoutOptions,
        "elk.partitioning.partition": String(depth.get(n.id)),
      };
    Object.assign(graph.layoutOptions!, {
      "elk.partitioning.activate": "true",
      "elk.layered.layering.strategy": "LONGEST_PATH_SOURCE",
    });
    return;
  }
  // By where the nodes lie, columns apart by more than the widest one.
  const apart = 2 * Math.max(...graph.children!.map((n) => n.width!));
  for (const n of graph.children!) n.x = depth.get(n.id)! * apart;
  Object.assign(graph.layoutOptions!, {
    "elk.layered.cycleBreaking.strategy": "INTERACTIVE",
    "elk.layered.layering.strategy": "INTERACTIVE",
  });
}

/** Each node's longest way from rest without the ways in `skip`; null
 * where the others run in a circle. */
function depths(
  graph: ElkNode,
  succ: Map<string, string[]>,
  skip: Set<string>,
): Map<string, number> | null {
  const depth = new Map([[BEGIN, -1]]);
  let changed = true,
    rounds = 0;
  while (changed) {
    if (rounds++ > graph.children!.length) return null;
    changed = false;
    for (const [u, vs] of succ)
      for (const v of vs) {
        const du = depth.get(u);
        if (du === undefined || skip.has(`${u}>${v}`)) continue;
        if ((depth.get(v) ?? -1) < du + 1) {
          depth.set(v, du + 1);
          changed = true;
        }
      }
  }
  return depth;
}

/** The ways out of a box that can lead back to it and whose circle is no
 * farther from rest than the box: without them no way runs in a circle. */
function waysBack(graph: ElkNode, succ: Map<string, string[]>): Set<string> {
  const reach = (from: string) => {
    const steps = new Map([[from, 0]]);
    for (const u of steps.keys())
      for (const v of succ.get(u) ?? [])
        if (!steps.has(v)) steps.set(v, steps.get(u)! + 1);
    return steps;
  };
  const far = reach(BEGIN);
  const back = new Set<string>();
  for (const { id } of graph.children!) {
    if (id.startsWith("s")) continue;
    for (const to of succ.get(id) ?? [])
      if (far.get(to)! < far.get(id)! && reach(to).has(id))
        back.add(`${id}>${to}`);
  }
  return back;
}

const M = 24,
  TOP = 56,
  /** Room for the footer's line. */
  FOOT = 34;
const FONT = "Helvetica Neue, Arial, DejaVu Sans, sans-serif";
const JUMP = 5,
  NEAR = 2 * JUMP + 6,
  CLEAR = 8,
  CLEAR_ARROW = 17;

/** Where a box or a circle lies in the picture, in its own units. */
export interface DrawnAt {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** A box as the list beside the picture reads it. */
export interface DrawnBox {
  from: number;
  event: string;
  text: string;
  /** Its steps, one per line, where the box draws them so. */
  steps: string[];
  /** The same steps, with what each is done with apart. */
  actions: DrawAction[];
  /** The keycaps its event is drawn with. */
  caps: Cap[];
  /** The circle it leads to; null for rest. */
  to: number | null;
  muted: boolean;
  /** What it lacks to run in the state it leaves; none where it runs. */
  lacks?: Lacks[];
  /** The releases missing by that, each with the circle it is missing at, by its
   * number: there is its place (`Drawn.missing`). */
  releases?: LackedRelease[];
  /** Its index, as `data-box` names it in a picture drawn with `ids`. */
  k: number;
  /** The workflow's exits it stands for, a tap or a hold of the compact
   * picture for its press too. */
  exits: string[];
  /** It lets go of a key that is tapped, as the core says. */
  tap?: boolean;
  /** The key that moves and how, as the workflow names them. */
  on: Moves;
  key: string;
  /** The combination its event names, of its key only what moves; and
   * whether it stands for any other key. */
  names: string;
  /** The other combinations it is on, and those that don't work, as the graph
   * has them (`DrawTransition`), and its own key. */
  more?: string[];
  stopped?: DrawTransition["stopped"];
  own?: string | null;
  other: boolean;
  recording?: "begins" | "ends";
  /** Where its frame lies, without the ball of a way back to rest. */
  at: DrawnAt;
}

/** A circle as a page that changes the workflow reads it. */
export interface DrawnCircle {
  /** Its index, as `data-state` names it in a picture drawn with `ids`. */
  id: number;
  /** Its number in the picture. */
  number: number;
  /** The workflow's circles it shows. */
  circles: number[];
  /** The numbers the core calls the states by that it is drawn for. */
  called: number[];
  /** The keys down in it, as the workflow names them. */
  held: string[];
  /** Of each group exactly one is down. */
  oneOf?: string[][];
  /** The name a person gave it. */
  name?: string;
  /** What records in it: whether something does goes by the way there, and a
   * state of the workflow come to with and without is drawn twice. */
  phase: StatePhase;
  at: DrawnAt;
}

/** The place of a release a box lacks: no box, nothing is stored for it. */
export interface DrawnMissing {
  /** The circle it is missing at, by its number in the picture. */
  from: number;
  /** The key that would go up, as the workflow names it, or one of several. */
  key: string;
  more?: string[];
  /** Its line. */
  text: string;
  /** Its index, as `data-place` names it in a picture drawn with `ids`, and
   * as its line has it. */
  k: number;
  at: DrawnAt;
}

/** A line as a page that lets the others recede reads it. */
export interface DrawnLine {
  k: number;
  into: boolean;
  /** Its corners, without the jumps over other lines. */
  points: [number, number][];
  /** Its way as the picture draws it (an SVG path), jumps included. */
  path: string;
  /** It never happens and is drawn grey and dashed. */
  dead: boolean;
}

export interface Drawn {
  svg: string;
  width: number;
  height: number;
  /** The circles' numbers as the picture writes them, rest first. */
  circles: number[];
  /** Every box, by the circle it leaves, in the picture's numbers. */
  boxes: DrawnBox[];
  /** The places of missing releases, which are none of the boxes. */
  missing: DrawnMissing[];
  /** Every circle, by its number. */
  states: DrawnCircle[];
  /** The lines, each by the box it leads to (`into`) or away from. */
  lines: DrawnLine[];
  /** The colours of the lines' heads, by whether a line ever happens, for a
   * page that draws paler ones. */
  heads: { line: string; dead: string };
  /** What didn't fit the drawing's rules (none for a good picture). */
  problems: string[];
}

function render(
  boxesList: Box[],
  L: ElkNode,
  words: DrawWords,
  palette: Palette,
  widths: Widths,
  given: Map<number, number>,
  names: Map<number, string>,
  deadStates: Set<number>,
  ids = false,
) {
  const T = (
    x: number,
    y: number,
    s: string,
    size = FS,
    weight = "normal",
    anchor = "start",
    fill = palette.ink,
    length?: number,
  ) =>
    `<text x="${f1(x)}" y="${f1(y)}" font-size="${size}" font-weight="${weight}" text-anchor="${anchor}" fill="${fill}"${length ? ` textLength="${f1(length)}" lengthAdjust="spacingAndGlyphs"` : ""}>${esc(s)}</text>`;
  const boxes = new Map(boxesList.map((b) => [b.k!, b]));
  const children = L.children!;
  const nodes = new Map(children.map((n) => [n.id, n]));
  const st = children
    .filter((n) => n.id.startsWith("s"))
    .slice()
    .sort((a, b) => a.x! + a.width! / 2 - (b.x! + b.width! / 2));
  const col = new Map<string, number>();
  let c = 0,
    last: number | null = null;
  for (const n of st) {
    const centre = n.x! + n.width! / 2;
    if (last !== null && centre - last > 60) c++;
    col.set(n.id, c);
    last = centre;
  }
  // Rest is 0 wherever it lies, the others count on column by column.
  const isRest = (n: ElkNode) => Number(n.id === "s0");
  st.sort(
    (a, b) =>
      isRest(b) - isRest(a) || col.get(a.id)! - col.get(b.id)! || a.y! - b.y!,
  );
  const num = new Map(
    st.map((n, i) => {
      const id = Number(n.id.slice(1));
      return [id, given.get(id) ?? i];
    }),
  );
  const ox = M,
    oy = TOP;
  const parts: string[] = [],
    lines: { id: string; pts: [number, number][]; path: string }[] = [],
    problems: string[] = [];
  for (const e of L.edges!) {
    const sec = e.sections![0];
    const pts: [number, number][] = [
      [sec.startPoint.x, sec.startPoint.y],
      ...(sec.bendPoints || []).map((p): [number, number] => [p.x, p.y]),
      [sec.endPoint.x, sec.endPoint.y],
    ];
    const src = e.sources[0],
      tgt = e.targets[0];
    for (const [end, pid] of [
      [0, src],
      [pts.length - 1, tgt],
    ] as [number, string][]) {
      if (pid.startsWith("s")) {
        const nid = pid.split("o")[0].split("i")[0];
        const n = nodes.get(nid)!;
        const r = n.width! / 2,
          cx = n.x! + r,
          cy = n.y! + r;
        const [x, y] = pts[end];
        const dy = y - cy;
        if (!(Math.abs(dy) < r * 0.9)) problems.push("port");
        const dx = Math.sqrt(Math.max(0, r * r - dy * dy));
        pts[end] = [end === 0 ? cx + dx : cx - dx, y];
        void x;
      }
    }
    lines.push({
      id: e.id,
      pts: pts.map(([x, y]): [number, number] => [x + ox, y + oy]),
      path: "",
    });
  }
  // Every upright: whose it is, where it stands, and from where to where.
  const uprights = lines.flatMap((B, j) =>
    B.pts.slice(1).flatMap((d, i) => {
      const c = B.pts[i];
      return c[0] === d[0] && c[1] !== d[1]
        ? [
            {
              j,
              x: c[0],
              top: Math.min(c[1], d[1]),
              bottom: Math.max(c[1], d[1]),
            },
          ]
        : [];
    }),
  );
  const jumps = new Map<string, number[]>();
  lines.forEach((A, i) => {
    for (let k = 0; k < A.pts.length - 1; k++) {
      const a = A.pts[k],
        b = A.pts[k + 1];
      if (a[1] !== b[1] || a[0] === b[0]) continue;
      const left = Math.min(a[0], b[0]),
        right = Math.max(a[0], b[0]);
      for (const { j, x, top, bottom } of uprights) {
        if (x <= left || x >= right || top >= a[1] || a[1] >= bottom) continue;
        if (i === j) continue;
        const kk = i + "," + k;
        if (!jumps.has(kk)) jumps.set(kk, []);
        jumps.get(kk)!.push(x);
      }
    }
  });
  const arcsOf = (
    a: [number, number],
    b: [number, number],
    xs: number[],
    lastSeg: boolean,
  ) => {
    xs = [...new Set(xs)].sort((p, q) => p - q);
    if (b[0] < a[0]) xs.reverse();
    const groups = [[xs[0]]];
    for (const x of xs.slice(1)) {
      const g = groups[groups.length - 1];
      if (Math.abs(x - g[g.length - 1]) < NEAR) g.push(x);
      else groups.push([x]);
    }
    return groups.map((g) => {
      const sgn = b[0] > a[0] ? 1 : -1;
      const x0 = g[0] - sgn * JUMP,
        x1 = g[g.length - 1] + sgn * JUMP;
      if (
        !(
          Math.abs(x0 - a[0]) >= CLEAR &&
          Math.abs(x1 - b[0]) >= (lastSeg ? CLEAR_ARROW : CLEAR)
        )
      )
        problems.push("jump");
      return [x0, x1];
    });
  };
  lines.forEach((LN, i) => {
    const p = LN.pts;
    const d = [`M${f1(p[0][0])},${f1(p[0][1])}`];
    for (let k = 0; k < p.length - 1; k++) {
      const a = p[k],
        b = p[k + 1];
      const kk = i + "," + k;
      if (jumps.has(kk)) {
        for (const [x0, x1] of arcsOf(
          a,
          b,
          jumps.get(kk)!,
          k === p.length - 2,
        )) {
          const rx = Math.abs(x1 - x0) / 2;
          d.push(`L${f1(x0)},${f1(a[1])}`);
          d.push(
            `A${f1(rx)},${JUMP} 0 0 ${x1 > x0 ? 1 : 0} ${f1(x1)},${f1(a[1])}`,
          );
        }
      }
      d.push(`L${f1(b[0])},${f1(b[1])}`);
    }
    LN.path = d.join(" ");
    const box = boxes.get(Number(LN.id.slice(1, -1)));
    const [stroke, dash, head] =
      box?.dead || stops(box)
        ? [palette.mutedInk, DASHED, "g"]
        : [palette.line, box?.missing ? DASHED : "", "a"];
    parts.push(
      `<path d="${LN.path}" fill="none" stroke="${stroke}" stroke-width="1.2"${dash} marker-end="url(#${head})"/>`,
    );
  });
  for (const [nid, n] of nodes) {
    const x = n.x! + ox,
      y = n.y! + oy;
    if (ids) {
      const place = boxes.get(Number(nid.slice(1)))?.missing ? "place" : "box";
      parts.push(
        nid.startsWith("s")
          ? `<g data-state="${nid.slice(1)}">`
          : `<g data-${place}="${nid.slice(1)}" aria-label="${esc(boxes.get(Number(nid.slice(1)))!.event!)}">`,
      );
    }
    if (nid.startsWith("s")) {
      const r = n.width! / 2;
      const dead = deadStates.has(Number(nid.slice(1)));
      parts.push(
        `<circle cx="${f1(x + r)}" cy="${f1(y + r)}" r="${f1(r)}" fill="${dead ? palette.mutedFill : palette.circleFill}" stroke="${dead ? palette.mutedInk : palette.circleStroke}" stroke-width="1.5"${dead ? DASHED : ""}/>`,
      );
      parts.push(
        T(
          x + r,
          y + r + 5.5,
          String(num.get(Number(nid.slice(1)))),
          16,
          "normal",
          "middle",
          dead ? palette.mutedInk : palette.ink,
        ),
      );
      nameLines(names.get(Number(nid.slice(1))) ?? "").forEach((line, i) =>
        parts.push(
          T(
            x + r,
            y + 2 * r + NAME_GAP + (i + 1) * LINE,
            line,
            FS,
            "bold",
            "middle",
            dead ? palette.mutedInk : palette.ink,
          ),
        ),
      );
    } else {
      const b = boxes.get(Number(nid.slice(1)))!;
      const w = b.bw!,
        h = b.bh!;
      const grey = isGrey(b) || stops(b);
      // An empty place is no box: no fill, no line under its first words.
      const empty = !!b.missing;
      const fill = empty ? "none" : grey ? palette.mutedFill : palette.boxFill;
      const ink = grey ? palette.mutedInk : palette.ink;
      const dash = grey || empty ? DASHED : "";
      const placed = empty ? palette.line : palette.boxStroke;
      const stroke = grey ? palette.mutedInk : placed;
      parts.push(
        `<rect x="${f1(x)}" y="${f1(y)}" width="${f1(w)}" height="${f1(h)}" fill="${fill}" stroke="${stroke}" stroke-width="1"${empty ? ` rx="6"` : ""}${dash}/>`,
      );
      let top = y;
      b.lines!.forEach((line, i) => {
        if (i === b.heads)
          parts.push(
            `<line x1="${f1(x)}" y1="${f1(top)}" x2="${f1(x + w)}" y2="${f1(top)}" stroke="${stroke}" stroke-width="1"${dash}/>`,
          );
        const y = top - (line.up ?? 0);
        // Words stand as high as those on the caps beside them.
        const cap = line.up ? b.caps![b.caps!.length - 1] : capIn(line);
        const foot = y + (cap ? capFoot(cap) : LINE);
        const weight = line.bold ? "bold" : "normal";
        let at = x + PAD + line.indent;
        line.parts.forEach((part, k) => {
          let width = partWidth(widths, part, line.bold);
          if (typeof part !== "string")
            parts.push(
              ...drawCaps(widths, part, at, y, palette, grey || !!line.muted),
            );
          else {
            // Caps follow right behind the words, however wide this font is.
            const next = k + 1 < line.parts.length;
            if (next) width = natural(widths, part);
            const long = next ? width : undefined;
            parts.push(T(at, foot, part, FS, weight, "start", ink, long));
          }
          at += width + PART_GAP;
        });
        top += lineHeight(line);
      });
      if (b.to === null && !empty) {
        const cy = y + h / 2;
        parts.push(
          `<line x1="${f1(x + w)}" y1="${f1(cy)}" x2="${f1(x + w + 8)}" y2="${f1(cy)}" stroke="${b.dead || stops(b) ? palette.mutedInk : palette.line}" stroke-width="1.2"/>`,
        );
        parts.push(
          `<circle cx="${f1(x + w + 8 + BALL)}" cy="${f1(cy)}" r="${BALL}" fill="${b.dead || stops(b) ? palette.mutedInk : palette.ink}"/>`,
        );
      }
    }
    if (ids) parts.push("</g>");
  }
  // The words above it stand side by side also where the graph is narrower.
  const above =
    (fits(widths, words.title, true) * 18) / FS +
    2 * PAD +
    fits(widths, words.corner, false);
  const W = Math.max(L.width!, above) + 2 * M,
    H = L.height! + TOP + M + (words.footer ? FOOT : 0);
  const head = [
    T(M, 32, words.title, 18, "bold"),
    T(W - M, 32, words.corner, 12, "normal", "end", palette.corner),
  ];
  if (words.footer)
    head.push(T(M, H - M, words.footer, 12, "normal", "start", palette.corner));
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${f1(W, 0)}" height="${f1(H, 0)}" viewBox="0 0 ${f1(W, 0)} ${f1(H, 0)}" ` +
    `font-family="${FONT}">\n` +
    `<defs>${arrow("a", palette.line)}${[...boxes.values()].some((b) => b.dead || stops(b)) ? arrow("g", palette.mutedInk) : ""}</defs>\n` +
    `<rect width="100%" height="100%" fill="${palette.background}"/>\n` +
    head.concat(parts).join("\n") +
    "\n</svg>\n";
  return { svg, W, H, num, problems, lines };
}

export interface DrawInput {
  graph: Graph;
  names: KeyNames;
  words: DrawWords;
  widths: Widths;
  /** The keys whose boxes go first out of a circle, in this order. */
  startOrder: string[];
  palette?: Palette;
  /** Marks each box (`data-box`, with its event in words) and circle
   * (`data-state`) in the SVG, for a page that changes the workflow; the picture is otherwise the
   * same. */
  ids?: boolean;
  /** The lines as ELK routed them, with the steps `straighten` takes out:
   * for the checks that compare the two. */
  asLaidOut?: boolean;
}

/** Pictures drawn before, by all they show: `make` runs only for one that
 * isn't among them. */
export type Drawings = (
  shows: string,
  make: () => Promise<Drawn>,
) => Promise<Drawn>;

/** The room a jump over another line takes on its line. */
const JUMP_ROOM: JumpRoom = { corner: CLEAR + JUMP, head: CLEAR_ARROW + JUMP };

/** The picture of `graph`; with `drawings` the one drawn before, where it
 * shows the same. */
export async function draw(
  input: DrawInput,
  elk: Layouter,
  drawings?: Drawings,
): Promise<Drawn> {
  const merged = mergedGraph(input.graph, input.names, input.words);
  const { graph, boxes } = elkGraph(
    merged,
    input.startOrder,
    input.widths,
    input.names,
    input.words,
  );
  const make = () => drawLaidOut(input, merged, graph, boxes, elk);
  if (!drawings) return make();
  // All the rest reads: the graph and the boxes hold every word but these.
  const { title, corner, footer } = input.words;
  const { palette, ids, asLaidOut } = input;
  return drawings(
    JSON.stringify([
      graph,
      boxes,
      merged.states,
      [title, corner, footer],
      palette,
      [ids, asLaidOut],
    ]),
    make,
  );
}

/** Lays the graph out and draws it. */
async function drawLaidOut(
  input: DrawInput,
  merged: Merged,
  graph: ElkNode,
  boxes: Box[],
  elk: Layouter,
): Promise<Drawn> {
  let L: ElkNode;
  if (input.asLaidOut) L = await elk.layout(graph);
  else if (elk.layoutStraight) L = await elk.layoutStraight(graph, JUMP_ROOM);
  else {
    L = await elk.layout(graph);
    straighten(L, JUMP_ROOM);
  }
  const given = merged.states.some((s) => s.number !== undefined)
    ? new Map(
        merged.states.flatMap((s) =>
          s.number === undefined ? [] : [[s.id, s.number] as [number, number]],
        ),
      )
    : (stateNumbers(merged.states, 0) ?? new Map<number, number>());
  const r = render(
    boxes,
    L,
    input.words,
    input.palette ?? LIGHT,
    input.widths,
    given,
    new Map(merged.states.flatMap((s) => (s.name ? [[s.id, s.name]] : []))),
    new Set(merged.states.filter((s) => s.dead).map((s) => s.id)),
    input.ids,
  );
  const numbered = (s: number) => r.num.get(s)!;
  const palette = input.palette ?? LIGHT;
  const nodes = new Map(L.children!.map((n) => [n.id, n]));
  const place = (id: string, width?: number, height?: number): DrawnAt => {
    const n = nodes.get(id)!;
    return {
      x: n.x! + M,
      y: n.y! + TOP,
      width: width ?? n.width!,
      height: height ?? n.height!,
    };
  };
  return {
    svg: r.svg,
    width: Number(f1(r.W, 0)),
    height: Number(f1(r.H, 0)),
    problems: r.problems,
    // An edge is called `e<box>a` on its way in and `e<box>b` on its way out.
    lines: r.lines.map(({ id, pts, path }) => ({
      k: Number(id.slice(1, -1)),
      into: id.endsWith("a"),
      points: pts,
      path,
      dead:
        !!boxes[Number(id.slice(1, -1))].dead ||
        stops(boxes[Number(id.slice(1, -1))]),
    })),
    heads: {
      line: palette.line,
      dead: palette.mutedInk,
    },
    circles: merged.states.map((s) => numbered(s.id)).sort((a, b) => a - b),
    missing: boxes
      .filter((b) => b.missing)
      .map((b) => ({
        from: numbered(b.from),
        key: b.key,
        ...(b.more && { more: b.more }),
        text: b.event!,
        k: b.k!,
        at: place(`b${b.k}`, b.bw, b.bh),
      })),
    boxes: boxes
      .filter((b) => !b.missing)
      .map((b) => ({
        from: numbered(b.from),
        event: b.event!,
        text: b.text,
        steps: b.steps ?? [],
        actions:
          b.actions ?? (b.steps ?? []).map((does) => ({ does, with: [] })),
        caps: b.caps!,
        to: b.to === null ? null : numbered(b.to),
        muted: isGrey(b),
        ...(stops(b) && { lacks: b.lacks }),
        ...(b.releases && {
          releases: b.releases.map((one) => ({
            ...one,
            from: numbered(one.from),
          })),
        }),
        k: b.k!,
        exits: b.exits ?? [],
        ...(b.tap && { tap: true }),
        on: b.on,
        key: b.key,
        names: b.names!,
        ...(b.more && { more: b.more }),
        ...(b.stopped && { stopped: b.stopped }),
        own: b.own,
        other: b.other,
        ...(b.recording ? { recording: b.recording } : {}),
        at: place(`b${b.k}`, b.bw, b.bh),
      }))
      .sort((a, b) => a.from - b.from),
    states: merged.states
      .map((s) => ({
        id: s.id,
        number: numbered(s.id),
        circles: s.circles,
        called: s.called,
        held: s.held,
        ...(s.oneOf && { oneOf: s.oneOf }),
        ...(s.name ? { name: s.name } : {}),
        phase: s.phase,
        at: place(`s${s.id}`),
      }))
      .sort((a, b) => a.number - b.number),
  };
}
