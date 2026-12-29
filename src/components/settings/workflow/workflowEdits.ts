/**
 * DanyWhere: a change of a workflow as the page hands it to the core
 * (`danywhere_core::workflow::edit::Edit` in its JSON form), and what the
 * page says after it: what was done (`Told`) or why it was refused (the
 * refusal's code, `Refused`).
 */
import type { Told } from "@/bindings";
import type { T } from "@/lib/workflowDiagram/fromView";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { LayerName } from "@/lib/shortcutRefusal";
import { storeLayerName } from "../end-keys/keyRefLabel";

/** A circle an exit leaves or reaches: one the workflow has, or a new one
 * (the same `new` number is the same circle within one change). */
export type WorkflowTarget = { circle: number } | { new: number };

/** One change, as `Edit` reads it. A box's steps and pieces go for every
 * exit of its end (`set_steps_of_end`, `set_pieces_of_end`, W11); the
 * workflow's own defaults are `set_earlier_dictations` and
 * `set_default_pieces`. */
export type WorkflowEdit =
  | { op: "set_event"; exit: string; on: string; keys: string | null }
  | { op: "rename_key"; from: string; to: string }
  | { op: "change_key"; exits: string[]; keys: string }
  | { op: "set_target"; exit: string; to: WorkflowTarget }
  | {
      op: "add_exit";
      from: WorkflowTarget;
      on: string;
      keys: string | null;
      ms?: number | null;
      to: WorkflowTarget;
      steps: unknown;
      like: string | null;
    }
  | { op: "remove_exit"; exit: string }
  | { op: "set_hold_ms"; ms: number }
  | { op: "set_exit_ms"; exit: string; ms: number | null }
  | { op: "set_steps_of_end"; exit: string; steps: unknown }
  | { op: "set_pieces_of_end"; exit: string; pieces: unknown }
  | { op: "set_earlier_dictations"; value: boolean }
  | {
      op: "set_default_pieces";
      pieces: {
        text: { along: boolean; after: string };
        context: { along: boolean; after: string };
      };
    }
  | { op: "set_circle_name"; circle: WorkflowTarget; name: string | null }
  | { op: "several"; edits: WorkflowEdit[] }
  /** The entries `ways`, which lead to one state, get a state of their own that
   * does what that one does, and `edit` is made there; it names the exits of the
   * state they shared, and the program carries it over (`own_state.rs`). */
  | { op: "own_state"; ways: string[]; edit: WorkflowEdit | null };

/** Several changes as one, which undo takes back as one. */
export const several = (edits: WorkflowEdit[]): WorkflowEdit =>
  edits.length === 1 ? edits[0] : { op: "several", edits };

/** A box goes: each exit it stands for, by their ids. */
export const removal = (exits: string[]): WorkflowEdit =>
  several(exits.map((exit) => ({ op: "remove_exit", exit })));

/** The commands from outside an exit can stand for (`model.rs`). */
export const COMMANDS = ["toggle", "toggle_post_process"];

/** A command from outside as it is typed (`model.rs`, `TOGGLE`,
 * `TOGGLE_POST_PROCESS`; `src-tauri/src/cli.rs`). */
export const commandAsTyped = (command: string): string =>
  command === "toggle"
    ? "--toggle-transcription"
    : `--${command.split("_").join("-")}`;

/** The checks' problems a refusal names its own sentence for. */
const BREAKS = new Set([
  "key-twice",
  "release-without-press",
  "time-where-none-runs",
  "no-way-to-rest",
  "recording-left-running",
  "step-needs",
  "phase-conflict",
  "missing-key",
  "unreadable-key",
]);

/** A refusal's kind in the locale files' form: `key-not-taken` →
 * `keyNotTaken`. */
const camel = (kind: string) =>
  kind.replace(/-([a-z])/g, (_, c: string) => c.toUpperCase());

/** The sentence for a refusal's code (`edit.rs`, `stored.rs`), under
 * `settings.workflow.refused`: by its kind, the code's part before `:`;
 * a profile a code names after `@` by `layerName`, an exit by `named`, and
 * by `unseen` the press that keeps a key from changing (`unseenPress.ts`).
 * `inDefaults`: the change
 * was one of the defaults, so the sentence speaks of no profile. */
export const refusalSentence = (
  code: string,
  t: T,
  inDefaults: boolean,
  os: OSType,
  layerName: LayerName = storeLayerName(t),
  named: (ids: string[]) => string[] = () => [],
  unseen: { press: string; n: string } | null = null,
): string => {
  const kind = code.split(":")[0];
  const rest = code.split(":").slice(1).join(":");
  const r = (name: string, values?: Record<string, string>) =>
    t(`settings.workflow.refused.${name}`, values);
  const other = () => r("other", { code });
  switch (kind) {
    case "hold-time-out-of-range":
      return r("holdTime", { min: "50", max: "3000" });
    case "breaks": {
      const problem = rest.split(",").find((p) => BREAKS.has(p));
      return problem ? r(`breaks.${camel(problem)}`) : other();
    }
    case "key-of-shortcut": {
      // `key-of-shortcut:<binding id>:<exit>[@<profile id>]`: named as the
      // shortcuts' page names it, with the profile that follows the
      // workflow where it is that profile's own.
      const [where, profileId] = rest.split("@");
      const binding = where.split(":")[0];
      const name = t(`settings.general.shortcut.bindings.${binding}.name`, {
        defaultValue: binding,
      });
      const profile = profileId ? layerName(profileId) : null;
      return profile
        ? r("keyOfProfileShortcut", { name, profile })
        : r("keyOfShortcut", { name });
    }
    case "key-in-state": {
      const [box] = named([rest]);
      return box
        ? t("settings.workflow.onlyThisKey.there", { box })
        : r("breaks.keyTwice");
    }
    case "several-presses":
      return t("settings.workflow.onlyThisKey.pressedAt", { n: rest });
    case "end-not-on-linux":
      // The core says it on Linux alone, so the key is written as there.
      return r("endNotOnLinux", {
        keys: formatKeyCombination(rest, "linux", t),
      });
    case "key-still-down":
    case "key-already-held":
    case "rest-with-key-down":
      if (unseen && kind === "rest-with-key-down")
        return t("settings.workflow.possible.refused.pressUnseen", unseen);
      return t(`settings.workflow.possible.refused.${camel(kind)}`, {
        keys: formatKeyCombination(rest, os, t),
      });
    case "exit-not-found":
    case "circle-not-found":
    case "key-not-found":
    case "layer-not-found":
      return r("gone");
    case "key-without-insert":
      return r("keyWithoutInsert", {
        insert: t("settings.workflow.box.actions.insert"),
      });
    case "post-process-never":
      return r(inDefaults ? "postProcessNeverInDefaults" : "postProcessNever");
    default:
      return t(`settings.workflow.refused.${camel(kind)}`, {
        defaultValue: other(),
      });
  }
};

/** What the page says of a change. */
export interface Said {
  text: string;
  /** The end of `text` that is read whatever the room: how to take back what
   * went along unasked. */
  end?: string;
}

/** Stands for the list while a sentence is parted at it. */
const LIST = "\u0000";

/** How many exits that went with a change are named. */
const NAMED_AT_MOST = 4;
/** Up to how many states are named with their keys, else each with the number
 * of its boxes: a tap has two, one of them while its key is down. */
export const STATES_BY_KEYS = 6;

/** What went with a change, or left the picture, in words, as it stood before:
 * each state with its keys and how many boxes it had, or that it was `empty`, and the exits of states
 * that stay, each quoted with its state. */
export interface Along {
  states: { name: string; boxes: number; keys: string[]; empty: boolean }[];
  exits: string[];
}

/** The marks of a quotation that stands within another one. */
const WITHIN: Record<string, string> = {
  "„": "‚",
  "“": "‘",
  "”": "’",
  "«": "‹",
  "»": "›",
  "「": "『",
  "」": "』",
};

/** `text` as it stands in quotation marks: with the text it appends an action has
 * some of its own. */
export const inQuotes = (text: string): string =>
  text.replace(/[„“”«»「」]/g, (mark) => WITHIN[mark]);

/** The actions `names` in one list, each in quotation marks. */
export const quotedList = (
  names: readonly string[],
  t: T,
  language: string,
): string =>
  new Intl.ListFormat(language, { type: "conjunction" }).format(
    names.map((name) =>
      t("settings.workflow.possible.quoted", { text: inQuotes(name) }),
    ),
  );

/** Each part of `along` in words, before the change as after it: a state by its
 * keys, which say more to a person than its number. */
export const wordsOf = (along: Along, t: T): string[] => {
  const boxes = (count: number) =>
    t("settings.workflow.stand.boxes", { count });
  const exits = [...new Set(along.exits)];
  // A whole branch is no list anybody reads.
  const isBranch = along.states.length > STATES_BY_KEYS;
  return [
    ...along.states.map(({ name, boxes: count, keys, empty }) => {
      const has = empty
        ? t("settings.workflow.edit.emptyState")
        : isBranch
          ? count > 0 && boxes(count)
          : keys.join(", ");
      return has ? `${name} (${has})` : name;
    }),
    ...(exits.length > NAMED_AT_MOST ? [boxes(exits.length)] : exits),
  ];
};

/** `along` as one list. */
export const listOf = (along: Along, t: T, language: string): string =>
  new Intl.ListFormat(language, { type: "conjunction" }).format(
    wordsOf(along, t),
  );

/** What the page says after a change that went in; `named`: these circles and
 * exits in words, as they stood before it. */
export const toldSentence = (
  told: Told,
  t: T,
  language: string,
  named: (circles: number[], exits: string[]) => Along,
): Said => {
  const e = (name: string, values?: Record<string, string>) =>
    t(`settings.workflow.edit.told.${name}`, values);
  if (told.kind !== "removed_with") return { text: e(told.kind) };
  const isAny = ({ states, exits }: Along) => states.length + exits.length > 0;
  const gone = named(told.circles, told.exits);
  const unseen = named(told.by_command.circles, told.by_command.exits);
  if (!isAny(gone) && !isAny(unseen)) {
    // Only what the picture didn't show.
    const text = e("removedWith");
    return { text, end: text };
  }
  const why =
    !gone.states.length && gone.exits.length <= NAMED_AT_MOST
      ? t("settings.workflow.possible.removedWith", { exits: LIST })
      : e("wentWith", { what: LIST });
  const [before, after] = why.split(LIST);
  // Without the full stop that ends the list's sentence.
  const end = after.replace(/^[.。।]\s*/u, "");
  const text = [
    isAny(gone)
      ? before +
        listOf(gone, t, language) +
        after.slice(0, after.length - end.length).trimEnd()
      : e("changed"),
    isAny(unseen) && e("onlyByCommand", { what: listOf(unseen, t, language) }),
    end,
  ];
  // Chinese and Japanese set no space behind a full stop.
  const all = text.filter(Boolean).join(" ").replace(/。 /g, "。");
  return { text: all, end };
};

/** What the page says beside it where one box got another key and `where` is
 * still on its old one, `keys`. */
export const staysSentence = (
  where: { boxes: number; isStart: boolean },
  keys: string,
  t: T,
  os: OSType,
): string => {
  const key = formatKeyCombination(keys, os, t);
  return where.isStart
    ? t("settings.workflow.onlyThisKey.start", { keys: key })
    : t("settings.workflow.onlyThisKey.others", {
        count: where.boxes,
        keys: key,
      });
};
