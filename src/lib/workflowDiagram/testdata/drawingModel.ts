/**
 * The model of the approved picture of the user's keys
 * (`issue-86-modell-berichtigt.json`, drawn again on 2026-12-18 from the
 * model in main, `users_keys_model.txt`: one state per circle of
 * `issue-296-B.svg`, one edge per box) as the drawer's graph, for the test
 * that the drawer still gives that picture byte for byte. The app unfolds
 * a workflow in the program instead (`danywhere_core::workflow::diagram`).
 */
import type { DrawTransition, DrawWords, Graph, KeyNames } from "../draw";

interface ModelEdge {
  von: number;
  art: "druecken" | "loslassen" | "zeit";
  taste: string;
  /** 0: back to rest, drawn as a ball. */
  nach: number;
  /** The box's first line as the picture writes it. */
  ereignis: string;
  /** Its second line. */
  kurz: string;
  aktionen: string[];
}

export interface DrawingModel {
  zustaende: { nr: number; name: string }[];
  kanten: ModelEdge[];
}

const MODS = "⌃⇧";
const OTHER = "eine andere Taste";

function combo(t: string): [string[], string] {
  let i = 0;
  while (i < t.length && MODS.includes(t[i])) i++;
  return [[...t.slice(0, i)], t.slice(i).trim()];
}

export const DRAWING_KEYS: KeyNames = {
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

export const DRAWING_WORDS: DrawWords = {
  title: "Workflow",
  corner: "esc: abbrechen",
  press: (name) => `${name} drücken`,
  release: (name) => `${name} loslassen`,
  hold: (name) => `${name} festhalten`,
  otherKey: "andere Taste drücken",
  footer:
    "Tasten für die ganze App, in jedem Kreis: ⌃⇧C Zum Kontext · " +
    "⌃⇧V Letzte Transkription einfügen · ⌃⇧L Profil wechseln · " +
    "⌃⇧A Profil nach Anwendung wählen",
};

export const DRAWING_START = [
  "⌃ Leertaste",
  "Leertaste",
  "⇧ Leertaste",
  "↩",
  "⌃↩",
  "⌃⇧↩",
];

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

export function drawingGraph(model: DrawingModel): Graph {
  const index = new Map(model.zustaende.map((s, i) => [s.nr, i]));
  const trans: DrawTransition[] = model.kanten.map((e) => ({
    from: index.get(e.von)!,
    on:
      e.art === "druecken"
        ? "press"
        : e.art === "loslassen"
          ? "release"
          : "time",
    key: e.art === "zeit" ? timeKey(e.taste) : e.taste,
    other: e.taste === OTHER,
    to: e.nach === 0 ? null : index.get(e.nach)!,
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

/** The numbers `drawingGraph` gives the model's states, in its order. */
export const numbersOf = (model: DrawingModel) =>
  model.zustaende.map((s) => s.nr);

/**
 * The excerpt of the partial release, ⇥ beside ⌃ Leertaste (the
 * coordinator's choice of 2026-12-18): the circles from ⇥'s press to the
 * end with every exit, the way in from rest, and, dashed, ⌃ released
 * alone, which the model in main and the app read differently.
 */
export const PARTIAL_RELEASE = {
  whole: [8, 15, 16, 24, 22, 23, 38, 39],
  wayIn: [
    [0, 1],
    [1, 8],
  ] as [number, number][],
  open: { from: 8, key: "⌃", to: null, text: "noch offen" },
};
