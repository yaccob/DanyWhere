/**
 * DanyWhere: "any other key" as the key of a box: every key its state has no
 * box of its own for. Where it may be chosen says one file, which the
 * program's check reads too (`workflow/any_other_key.rs`); that its release
 * can't be heard makes its box a press alone, which leads at once to where
 * the key is up again. Here also stands how it is called, and the change that
 * makes a box one of any other key, or such a box one of a key by its name.
 */
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import { pageLabelKey } from "@/lib/navigation";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { OTHER_KEY, type T } from "@/lib/workflowDiagram/fromView";
import rules from "../../../../src-tauri/crates/danywhere-core/src/workflow/any-other-key.json";
import { phaseOfCircle } from "./circleFacts";
import { releaseOf } from "./landing";
import { stepsOf } from "./stepsOfExit";
import {
  several,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

const P = "settings.workflow.possible.anyOther";

export const isOther = (keys: string | null): boolean => keys === OTHER_KEY;

/** `keys` as a form names them, any other key in words. */
export const keyInWords = (keys: string, os: OSType, t: T): string =>
  isOther(keys) ? t(`${P}.name`) : formatKeyCombination(keys, os, t);

/** Which keys any other key stands for, as the program takes them
 * (`other_keys` in `registration/by_state.rs`). */
export const otherMeans = (os: OSType, t: T, language: string): string => {
  const named = (keys: string) => formatKeyCombination(keys, os, t);
  const oneOf = (keys: string[]) =>
    new Intl.ListFormat(language, { type: "disjunction" }).format(
      keys.map(named),
    );
  return t(`${P}.means`, {
    enter: named("return"),
    left: named("left"),
    shift: named("shift"),
    others: oneOf(["super", "ctrl", "alt"]),
    never: oneOf([
      ...rules.never.everywhere,
      ...(os === "macos" ? rules.never.macos : []),
    ]),
  });
};

/** Why any other key does nothing on this computer, by the program's code for
 * it (`any_other_key::why_unheard`). */
const UNHEARD = {
  "other-key-not-through-system": "notThroughSystem",
  "other-key-not-on-linux": "notOnLinux",
} as const;
type Unheard = (typeof UNHEARD)[keyof typeof UNHEARD];

/** `why` in a sentence; the setting that lets it is named where one does. */
export const whySentence = (why: NotOther, t: T): string => {
  const keyboard = "settings.debug.keyboardImplementation";
  return t(`${P}.${why}`, {
    way: `${t(pageLabelKey("accessibility"))} › ${t(`${keyboard}.title`)}`,
    system: t(`${keyboard}.options.systemShortcuts`),
    read: t(`${keyboard}.options.readKeyboard`),
  });
};

/** The program's `code` in a sentence; null where it is none of these. */
export const unheardSentence = (code: string, t: T): string | null => {
  const why = UNHEARD[code as keyof typeof UNHEARD];
  return why ? whySentence(why, t) : null;
};

/** Why it does nothing with the workflow the page shows, if so. */
export const whyUnheard = (
  editing: Pick<WorkflowEditing, "others_unheard">,
): Unheard | null =>
  UNHEARD[editing.others_unheard as keyof typeof UNHEARD] ?? null;

/** Why any other key can't be chosen, as `settings.workflow.possible.anyOther`
 * says it: on this computer, for what happens while a key is held or let go
 * of, where no recording shows, where it has its box, or at a box after which
 * holding the key does something else than letting go of it. */
export type NotOther =
  | Unheard
  | "onlyTap"
  | "onlyRecording"
  | "taken"
  | "between";

/** Whether a recording in `phase` leaves room for it. */
export const otherWhile = (phase: string): boolean =>
  rules.recording.includes(phase);

/** Why `on` of any other key can't be a box out of the states `from`; null
 * where it can. `but`: the exits that become it. */
export const whyNotOther = (
  editing: Pick<WorkflowEditing, "exits" | "keys_at" | "others_unheard">,
  from: readonly number[],
  on: string,
  but: readonly EditableExit[] = [],
): NotOther | null =>
  whyUnheard(editing) ??
  (!from.every((circle) =>
    otherWhile(phaseOfCircle(editing as WorkflowEditing, circle)),
  )
    ? "onlyRecording"
    : // A tap writes the press alone for it (`events` in the file).
      on !== "tap"
      ? "onlyTap"
      : editing.exits.some(
            (exit) =>
              from.includes(exit.from) &&
              exit.on === "press" &&
              isOther(exit.keys) &&
              !but.some(({ id }) => id === exit.id),
          )
        ? "taken"
        : null);

/** Out of `from` any other key to `to`. */
export const otherExit = (
  from: WorkflowTarget,
  to: WorkflowTarget,
  does: { steps: unknown; like: string | null } | null,
): WorkflowEdit => ({
  op: "add_exit",
  from,
  on: rules.events[0],
  keys: OTHER_KEY,
  to,
  steps: does?.steps ?? [],
  like: does?.like ?? null,
});

/** The change that makes the box of `exits` one of any other key: what
 * its key does as it goes down and up is then done at once, and where it is up
 * again is where the box leads. Or why that can't be. An exit stays the one it
 * is, with what it ends as and its pieces, but where its key does something
 * only as it goes up. */
export const toOther = (
  editing: WorkflowEditing,
  exits: readonly EditableExit[],
): { edit: WorkflowEdit } | { why: NotOther } => {
  const why = whyNotOther(
    editing,
    exits.map((exit) => exit.from),
    exits.every((exit) => exit.on === "press") ? "tap" : "release",
    exits,
  );
  if (why) return { why };
  const edits: WorkflowEdit[] = [];
  for (const exit of exits) {
    const up = releaseOf(editing.exits, exit, ({ keys }) =>
      keys === null ? null : mainKeyOf(keys),
    );
    const alone =
      !up ||
      editing.exits.every(
        ({ id, from, on }) =>
          from !== exit.to || on === "command" || id === up.id,
      );
    const [down, later] = [stepsOf(exit), up ? stepsOf(up) : []];
    if (!alone || (down.length > 0 && later.length > 0))
      return { why: "between" };
    const to = { circle: up ? up.to : exit.to };
    if (up && later.length > 0) {
      // Its pieces stay only with an entry of the lists it stands for.
      if (up.pieces !== null && up.entry === null) return { why: "between" };
      edits.push(
        otherExit({ circle: exit.from }, to, {
          steps: later,
          like: up.entry === null ? null : up.id,
        }),
        { op: "remove_exit", exit: exit.id },
      );
    } else
      edits.push(
        {
          op: "set_event",
          exit: exit.id,
          on: rules.events[0],
          keys: OTHER_KEY,
        },
        { op: "set_target", exit: exit.id, to },
      );
  }
  return { edit: several(edits) };
};

/** The change that makes the box of any other key, `exits`, one that taps
 * `keys`: from now on that key goes down, and up again to where the box led. */
export const toNamed = (
  exits: readonly EditableExit[],
  keys: string,
): WorkflowEdit =>
  several(
    exits.flatMap((exit, at): WorkflowEdit[] => [
      { op: "set_event", exit: exit.id, on: "press", keys },
      { op: "set_target", exit: exit.id, to: { new: at } },
      {
        op: "add_exit",
        from: { new: at },
        on: "release",
        keys,
        to: { circle: exit.to },
        steps: [],
        like: null,
      },
    ]),
  );
