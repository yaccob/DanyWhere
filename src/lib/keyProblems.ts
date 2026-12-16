import type { EndKey, StartKey } from "../bindings";
import { samePress } from "./keyPress";
import type { KeyboardImplementation } from "../bindings";
import { keyRegistration, type KeyRegistration } from "./keyRegistration";
import { hasCombination, type KeyKind } from "./startKeys";

/** The four lists of one layer: the defaults', a profile's or the values in
 * use. */
export interface KeyLists {
  start: readonly StartKey[];
  hold: readonly EndKey[];
  instruction: readonly EndKey[];
  end: readonly EndKey[];
}

/** A problem of one entry, as the code the backend refuses it with
 * (`keyRefusal`, `shortcutRefusalText`), so the row words it as the
 * refusal's notice does. An error keeps the entry from working or from
 * being saved; a warning means it is stored but not taken. */
export interface KeyProblem {
  code: string;
  level: "error" | "warning";
}

/** The code of a row whose combination this computer leaves untaken. */
const REGISTRATION_CODES: Partial<Record<KeyRegistration, string>> = {
  needs_modifier_on_system_shortcuts: "key-needs-modifier-on-system-shortcuts",
  needs_modifier_here: "key-needs-modifier-here",
  fn_not_reported: "key-fn-not-reported",
};

const LIST: Record<KeyKind, keyof KeyLists> = {
  start: "start",
  hold: "hold",
  instruction: "instruction",
  end: "end",
};

/**
 * DanyWhere: what is wrong with `entry` of the `kind` list, for its row to
 * show even while it is collapsed (sidecar qa
 * 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2: problems are never
 * hidden). The same rules the backend checks before it stores a list (qa
 * 2026-11-26_1810, "Prüfung und Garantien", "Schnittstelle Phase 2"): every
 * entry needs a combination, two entries of one list can't share one, an end
 * and an instruction shortcut can't share one (both are taken only during a
 * recording); and on Linux, where nothing is taken only during a recording,
 * an instruction or end shortcut without a start or hold shortcut's
 * combination isn't taken at all (`profile_sync.rs`). Two entries share a
 * combination when one press fires both (`samePress`, as the backend's
 * `key_sides::same_press`): `ctrl+e` and `ctrl_left+e` do, `ctrl_left+e`
 * and `ctrl_right+e` don't. Whether an end shortcut ends through a start or
 * hold shortcut asks for exactly its combination (`hasCombination`).
 */
export const keyProblems = (
  kind: KeyKind,
  entry: { id: string; shortcut: string },
  lists: KeyLists,
  os: string,
  implementation: KeyboardImplementation | undefined = "handy_keys",
): KeyProblem[] => {
  if (entry.shortcut.trim() === "") {
    return [{ code: `${kind}-key-needs-shortcut:${entry.id}`, level: "error" }];
  }
  const problems: KeyProblem[] = [];
  const twice = lists[LIST[kind]].some(
    (other) =>
      other.id !== entry.id &&
      other.shortcut.trim() !== "" &&
      samePress(other.shortcut, entry.shortcut),
  );
  if (twice) {
    problems.push({
      code: `${kind}-key-shortcut-twice:${entry.id}`,
      level: "error",
    });
  }
  const crossing =
    kind === "end"
      ? { list: lists.instruction, ref: "instruction_key" }
      : kind === "instruction"
        ? { list: lists.end, ref: "end_key" }
        : null;
  const holder = crossing?.list.find(
    (other) =>
      other.shortcut.trim() !== "" && samePress(other.shortcut, entry.shortcut),
  );
  if (crossing && holder) {
    problems.push({
      code: `conflict:${crossing.ref}:${holder.id}`,
      level: "error",
    });
  }
  // An end shortcut's own combination isn't taken there either
  // (`END_KEYS_WHILE_RECORDING`): it ends only through a start or hold
  // shortcut with its combination (user, 2026-12-11, 271 a: its row says
  // so). Not a refusal of the backend: the entry stays, since profiles move
  // between computers.
  if (
    (kind === "instruction" || kind === "end") &&
    os === "linux" &&
    !hasCombination(lists.start, entry.shortcut) &&
    !hasCombination(lists.hold, entry.shortcut)
  ) {
    problems.push({
      code: `${kind}-key-needs-start-or-hold:${entry.id}`,
      level: "warning",
    });
  }
  // DanyWhere: a start or hold shortcut that this computer leaves untaken,
  // since it would take its key from typing (`keyRegistration`, user
  // 2026-12-06). The entry stays: profiles move between computers.
  if (kind === "start" || kind === "hold") {
    const registration = keyRegistration(
      kind,
      entry.shortcut,
      kind === "hold" && hasCombination(lists.start, entry.shortcut),
      os,
      implementation,
    );
    const code = REGISTRATION_CODES[registration];
    if (code) problems.push({ code: `${code}:${entry.id}`, level: "warning" });
  }
  return problems;
};
