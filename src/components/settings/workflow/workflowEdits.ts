/**
 * DanyWhere: a change of a workflow as the page hands it to the core
 * (`danywhere_core::workflow::edit::Edit` in its JSON form), and what the
 * page says after it: what was done (`Told`) or why it was refused (the
 * refusal's code, `Refused`).
 */
import type { EditableExit, Told, WorkflowEditing } from "@/bindings";
import type { T } from "@/lib/workflowDiagram/fromView";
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
  /** All the combinations of `exit`, or of the one added right before it. */
  | { op: "set_keys"; exit?: string; keys: string[] }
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
  | { op: "several"; edits: WorkflowEdit[] };

/** Several changes as one, which undo takes back as one. */
export const several = (edits: WorkflowEdit[]): WorkflowEdit =>
  edits.length === 1 ? edits[0] : { op: "several", edits };

/** A box is deleted: each exit it stands for, by their ids. What is left is what
 * one gets to from rest (user, 2026-12-31), so also what was loose before goes;
 * `gone` are the exits that go beside the box, `left` the circles that stay. */
export const removal = (
  editing: Pick<WorkflowEditing, "circle_names" | "exits">,
  deleted: readonly string[],
): { edit: WorkflowEdit; gone: string[]; left: ReadonlySet<number> } => {
  const own = editing.exits.filter(({ id }) => deleted.includes(id));
  const left = editing.exits.filter((exit) => !own.includes(exit));
  // No command runs to a state nothing leads out of, and no picture shows one
  // that no key leads to either.
  const leads = ({ on, to }: EditableExit) =>
    on !== "command" || left.some(({ from }) => from === to);
  const reached = new Set([0]);
  for (const at of reached)
    for (const exit of left)
      if (exit.from === at && leads(exit)) reached.add(exit.to);
  const along = left.filter(
    ({ from, to }) => !reached.has(from) || !reached.has(to),
  );
  return {
    edit: several([
      // The core would keep the name of a state that is gone.
      ...editing.circle_names
        .filter(({ circle }) => !reached.has(circle))
        .map(({ circle }) => ({
          op: "set_circle_name" as const,
          circle: { circle },
          name: null,
        })),
      ...[...own, ...along].map(({ id }) => ({
        op: "remove_exit" as const,
        exit: id,
      })),
    ]),
    gone: along.map(({ id }) => id),
    left: reached,
  };
};

/** The commands from outside an exit can stand for (`model.rs`). */
export const COMMANDS = ["toggle", "toggle_post_process"];

/** A command from outside as it is typed (`model.rs`, `TOGGLE`,
 * `TOGGLE_POST_PROCESS`; `src-tauri/src/cli.rs`). */
export const commandAsTyped = (command: string): string =>
  command === "toggle"
    ? "--toggle-transcription"
    : `--${command.split("_").join("-")}`;

/** The checks' problems a change is turned down for, each with its sentence:
 * what can't be read one way only. What a box lacks to run turns none down. */
const BREAKS = new Set(["key-twice", "missing-key", "unreadable-key"]);

/** A refusal's kind in the locale files' form: `not-editable` →
 * `notEditable`. */
const camel = (kind: string) =>
  kind.replace(/-([a-z])/g, (_, c: string) => c.toUpperCase());

/** The sentence for a refusal's code (`edit.rs`, `stored.rs`), under
 * `settings.workflow.refused`: by its kind, the code's part before `:`;
 * a profile a code names after `@` by `layerName`, an exit by `named`. */
export const refusalSentence = (
  code: string,
  t: T,
  layerName: LayerName = storeLayerName(t),
  named: (ids: string[]) => string[] = () => [],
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
    case "exit-not-found":
    case "circle-not-found":
    case "key-not-found":
    case "layer-not-found":
      return r("gone");
    case "exit-without-key":
      return r("breaks.missingKey");
    case "key-without-insert":
      return r("keyWithoutInsert", {
        insert: t("settings.workflow.box.actions.insert"),
      });
    default:
      return t(`settings.workflow.refused.${camel(kind)}`, {
        defaultValue: other(),
      });
  }
};

/** What the page says of a change. */
export interface Said {
  text: string;
  /** The end of `text` that is read whatever the room. */
  end?: string;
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
