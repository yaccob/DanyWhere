/**
 * A pattern's model as the drawer's graph: the format the pictures of the
 * user's keys and every pattern beside them are written in
 * (`testdata/users-keys-model.json`: one state per circle, named
 * with the combinations down, one edge per box), so that a pattern draws
 * with the drawer the app draws with (`scripts/workflow-draw.ts`). The app
 * unfolds a workflow in the program instead.
 */
import {
  formatKeyCombination,
  type KeyNameT,
  type OSType,
} from "../utils/keyboard";
import type { DrawTransition, Graph, KeyNames } from "./draw";

interface PatternEdge {
  von: number;
  art: "druecken" | "loslassen" | "zeit";
  taste: string;
  /** 0: back to rest, drawn as a ball. */
  nach: number;
  /** The box's first line as the picture writes it. */
  ereignis?: string;
  /** Its second line. */
  kurz: string;
  aktionen: string[];
}

export interface Pattern {
  zustaende: { nr: number; name: string }[];
  kanten: PatternEdge[];
}

/** The modifiers a pattern writes as symbols, in macOS's order. */
const MODS = "⌃⌥⇧⌘";
/** The edge's key that stands for any key the state names no exit for. */
export const OTHER = "eine andere Taste";

function combo(t: string): [string[], string] {
  let i = 0;
  while (i < t.length && MODS.includes(t[i])) i++;
  return [[...t.slice(0, i)], t.slice(i).trim()];
}

/** How a pattern's keys read: "⌃ Leertaste", "⌃⇥", "↩". */
export const PATTERN_KEYS: KeyNames = {
  parts(t) {
    const [mods, main] = combo(t);
    return { mods, main };
  },
  modOrder: [...MODS],
  name(mods, main) {
    const m = mods.join("");
    return main ? m + (main.length > 1 && m ? " " : "") + main : m;
  },
};

/** A pattern's key as the settings store it, for the app's key names. */
const STORED: Record<string, string> = {
  "⌃": "ctrl",
  "⌥": "alt",
  "⇧": "shift",
  "⌘": "command",
  "↩": "enter",
  "⇥": "tab",
  "⌫": "backspace",
  "⎋": "escape",
  Leertaste: "space",
  Space: "space",
  [OTHER]: "other",
};

/** A pattern's keys named as the app's shortcut fields name them on `os` in the
 * language of `t` (⌃ or Ctrl, Leertaste or Space). */
export function patternKeysOn(os: OSType, t: KeyNameT): KeyNames {
  const stored = (k: string) => STORED[k] ?? k.toLowerCase();
  return {
    ...PATTERN_KEYS,
    name: (mods, main) =>
      formatKeyCombination(
        [...mods, main].filter(Boolean).map(stored).join("+"),
        os,
        t,
      ),
  };
}

/** The combinations a state's name says are down, in the order pressed:
 * "Anweisung, ⌃ Leertaste gehalten, 300 ms laufen; ⌃⇥ gehalten, …". */
function heldOf(name: string): string[] {
  const rest = name.slice(name.indexOf(", ") + 2);
  if (rest === "nichts gehalten") return [];
  return rest
    .split("; ")
    .map((part) =>
      part.replace(
        / (lang gehalten|gehalten, 300 ms laufen|noch unten, ohne Wirkung)$/,
        "",
      ),
    );
}

/** The instruction key ⇥ is one key whatever modifiers are down with it
 * (`tab` in the program), so its hold time names it alone. */
const timeKey = (t: string) => (combo(t)[1] === "⇥" ? "⇥" : t);

export function patternGraph(model: Pattern): Graph {
  const index = new Map(model.zustaende.map((s, i) => [s.nr, i]));
  const at = (nr: number) => {
    const i = index.get(nr);
    if (i === undefined) throw new Error(`no state ${nr} in the pattern`);
    return i;
  };
  const trans: DrawTransition[] = model.kanten.map((e) => ({
    from: at(e.von),
    on:
      e.art === "druecken"
        ? "press"
        : e.art === "loslassen"
          ? "release"
          : "time",
    key: e.art === "zeit" ? timeKey(e.taste) : e.taste,
    other: e.taste === OTHER,
    to: e.nach === 0 ? null : at(e.nach),
    sig: JSON.stringify(e.aktionen),
    text: e.kurz,
    muted: false,
  }));
  return {
    states: model.zustaende.map((s) => ({ held: heldOf(s.name) })),
    trans,
  };
}

/** Each box's steps one per line, from the line the picture writes. */
export function withSteps(graph: Graph): Graph {
  return {
    ...graph,
    trans: graph.trans.map((t) => ({
      ...t,
      steps: t.text ? t.text.split(", ") : [],
    })),
  };
}

/** The numbers `patternGraph` gives the model's states, in its order. */
export const numbersOf = (model: Pattern) => model.zustaende.map((s) => s.nr);
