/**
 * The approved picture of the user's keys (`users-keys-model.json`,
 * drawn again on 2026-12-18 from the model in main, `users_keys_model.txt`)
 * as its tests draw it: the pattern's format read by `../pattern.ts`, with
 * the drawing's own German words, its order of keys out of a circle and the
 * excerpt of the partial release.
 */
import type { DrawWords, KeyNames } from "../draw";
import { OTHER, PATTERN_KEYS } from "../pattern";

export {
  numbersOf,
  patternGraph as drawingGraph,
  withSteps,
  type Pattern as DrawingModel,
} from "../pattern";

/** The pattern's keys, any other one by the name the app has for it. */
export const DRAWING_KEYS: KeyNames = {
  ...PATTERN_KEYS,
  name: (mods, main) =>
    PATTERN_KEYS.name(mods, main === OTHER ? "andere Taste" : main),
};

export const DRAWING_WORDS: DrawWords = {
  title: "Workflow",
  corner: "esc: abbrechen",
  press: (name) => `${name} drücken`,
  release: (name) => `${name} loslassen`,
  hold: (name) => `${name} festhalten`,
  tap: (name) => `${name} tippen`,
  either: (names) => names.join(" oder "),
  moves: {
    press: "drücken",
    release: "loslassen",
    time: "festhalten",
    tap: "tippen",
  },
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
