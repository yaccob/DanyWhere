/**
 * DanyWhere: the key test of Try it (the user's card "Die erste Taste").
 * The person presses the keys they practise with while DanyWhere's own
 * window is in front, so the window sees a press that DanyWhere's shortcuts
 * may not hear. What the step shows follows from three things: what the
 * window learns of a recording (it starts, its key goes up, it ends), the
 * presses of the shortcut's keys the window sees itself, and the time.
 *
 * - DanyWhere heard the keys: they light up, and once they are up the step
 *   says how long they were held.
 * - The window saw the whole shortcut and DanyWhere didn't start within
 *   `ANSWER_MS`: the keys arrived in the window, not at DanyWhere, with the
 *   reason the backend knows (`danywhere_core::key_test`).
 * - Nothing heard for `NOTHING_MS`: "Nothing has arrived yet?", with the
 *   keys of the shortcut the window saw last.
 *
 * A start that failed counts as heard: the keys arrived, and the app's
 * own notice says why nothing records.
 *
 * A heard press takes every reason away, and after one nothing in this
 * visit of the step accuses anybody. The window keeps only keys of the
 * shortcut, never another key it sees: no letters typed into the note.
 */
import { samePress } from "@/lib/keyPress";
import { bindingKeys, MODIFIERS } from "@/lib/utils/keyboard";

/** How long DanyWhere may take to start a recording after the window saw
 * its keys go down, before the window says they didn't arrive. Its start
 * waits for the microphone to open. */
export const ANSWER_MS = 1500;

/** How long nothing may arrive before the step asks. */
export const NOTHING_MS = 8000;

/** The timers the key test waits with, which a test replaces to let the
 * eight seconds pass without waiting for them (`keyTest.test.tsx`). */
export const keyTestTimers = {
  after: (ms: number, run: () => void): (() => void) => {
    const timer = setTimeout(run, ms);
    return () => clearTimeout(timer);
  },
};

export interface KeyTestState {
  /** DanyWhere heard the keys in this visit of the step, with these keys. */
  heard: boolean;
  /** When the recording DanyWhere started (ms), while its keys are down. */
  downAt: number | null;
  /** How long the keys of the last heard press were held (ms); null
   * while they are down or before a press. */
  heldMs: number | null;
  /** The number of the window's last whole press of the shortcut that
   * waits for DanyWhere's answer; null when none waits. */
  asking: number | null;
  /** Presses the window saw, counted, so a late answer to an earlier one
   * changes nothing. */
  presses: number;
  /** The window saw the whole shortcut, and DanyWhere didn't hear it. */
  unheard: boolean;
  /** The shortcut's keys the window saw down together last, as a
   * combination ("ctrl+alt"); null before any. */
  seen: string | null;
  /** The round of waiting for anything to arrive; null while nothing is
   * waited for (heard, paused, or the time is over). */
  quiet: number | null;
  rounds: number;
  /** Nothing arrived for `NOTHING_MS`. */
  nothing: boolean;
}

export type KeyTestEvent =
  /** The step opens, or the keys practised change: everything anew. */
  | { type: "begin" }
  /** Waiting stops for a while (new keys are being recorded, a take
   * runs, the server lets nobody in), or goes on. */
  | { type: "pause" }
  | { type: "resume" }
  /** What the window learns of a recording. */
  | { type: "started"; at: number }
  /** DanyWhere heard the press, but its recording didn't begin (no
   * microphone, one that won't open, a model that doesn't load): the keys
   * arrived, and the app's own notice says why. */
  | { type: "startFailed" }
  | { type: "locked"; at: number }
  | { type: "ended"; at: number }
  /** The shortcut's keys the window holds down now; `whole` when they are
   * the shortcut. */
  | { type: "windowKeys"; keys: string; whole: boolean }
  /** `ANSWER_MS` after the window's press `press`. */
  | { type: "noAnswer"; press: number }
  /** `NOTHING_MS` after round `round` began. */
  | { type: "quietOver"; round: number };

export const initialKeyTest: KeyTestState = {
  heard: false,
  downAt: null,
  heldMs: null,
  asking: null,
  presses: 0,
  unheard: false,
  seen: null,
  quiet: null,
  rounds: 0,
  nothing: false,
};

const waiting = (state: KeyTestState): KeyTestState =>
  state.heard || state.quiet !== null
    ? state
    : { ...state, quiet: state.rounds + 1, rounds: state.rounds + 1 };

export const keyTestStep = (
  state: KeyTestState,
  event: KeyTestEvent,
): KeyTestState => {
  switch (event.type) {
    case "begin":
      return waiting({
        ...initialKeyTest,
        presses: state.presses,
        rounds: state.rounds,
      });
    case "pause":
      return { ...state, quiet: null, asking: null };
    case "resume":
      return state.nothing || state.unheard ? state : waiting(state);
    case "started":
      return {
        ...state,
        heard: true,
        downAt: event.at,
        heldMs: null,
        asking: null,
        unheard: false,
        nothing: false,
        quiet: null,
      };
    case "startFailed":
      return {
        ...state,
        heard: true,
        downAt: null,
        heldMs: null,
        asking: null,
        unheard: false,
        nothing: false,
        quiet: null,
      };
    case "locked":
    case "ended":
      if (state.downAt === null) return state;
      return {
        ...state,
        heldMs: Math.max(0, event.at - state.downAt),
        downAt: null,
      };
    case "windowKeys": {
      const seen = event.keys || state.seen;
      // A recording runs: the press is its own key, or its end's.
      if (!event.whole || state.downAt !== null) return { ...state, seen };
      return {
        ...state,
        seen,
        presses: state.presses + 1,
        asking: state.presses + 1,
      };
    }
    case "noAnswer":
      if (state.asking !== event.press) return state;
      return {
        ...state,
        asking: null,
        unheard: true,
        nothing: false,
        quiet: null,
      };
    case "quietOver":
      if (state.quiet !== event.round || state.heard || state.unheard)
        return state;
      return { ...state, quiet: null, nothing: true };
  }
};

/** What the step says of the keys now. */
export type KeyTestView =
  | { kind: "none" }
  | { kind: "heard"; heldMs: number }
  | { kind: "unheard" }
  | { kind: "nothing"; seen: string | null };

export const keyTestView = (state: KeyTestState): KeyTestView => {
  if (state.heard)
    return state.heldMs === null
      ? { kind: "none" }
      : { kind: "heard", heldMs: state.heldMs };
  if (state.unheard) return { kind: "unheard" };
  if (state.nothing) return { kind: "nothing", seen: state.seen };
  return { kind: "none" };
};

/* ---------- the window's keys ---------- */

const isModifier = (key: string) => MODIFIERS.includes(key.toLowerCase());

/** The shortcut's keys the window can see: Fn is reported to no window. */
const visibleKeys = (shortcut: string): string[] =>
  bindingKeys(shortcut).filter((key) => {
    const name = key.toLowerCase();
    return name !== "fn" && name !== "function";
  });

/**
 * Of the keys the window holds down (`down`, named as `getKeyName` names
 * them, in the order they went down), those that belong to `shortcut`, as
 * a combination with the modifiers first; "" for none. Every other key is
 * left out, so nothing typed into the note is ever kept.
 */
export const shortcutKeysIn = (
  down: readonly string[],
  shortcut: string,
): string => {
  const parts = visibleKeys(shortcut);
  const ours = down.filter((key) => parts.some((part) => samePress(key, part)));
  return [
    ...ours.filter(isModifier),
    ...ours.filter((key) => !isModifier(key)),
  ].join("+");
};

/** Whether the keys held down (`down`) are the shortcut: all of its keys
 * the window can see, and no other modifier or key. */
export const isWholePress = (
  down: readonly string[],
  shortcut: string,
): boolean => {
  const parts = visibleKeys(shortcut);
  if (parts.length === 0 || down.length === 0) return false;
  const modifiers = down.filter(isModifier);
  const keys = down.filter((key) => !isModifier(key));
  if (keys.length > 1) return false;
  return samePress(
    [...modifiers, ...keys].join("+"),
    [...parts.filter(isModifier), ...parts.filter((p) => !isModifier(p))].join(
      "+",
    ),
  );
};
