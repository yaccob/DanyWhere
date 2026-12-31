// DanyWhere: the steps of "Undo" on the page "Workflow", for the defaults and
// each profile apart. They live here and not in the page, so another page,
// another profile and a closed window (which is only hidden) leave them; they
// end with DanyWhere, and nothing of them is stored. At most `MOST_KEPT`
// changes of each workflow are kept (`lib/stepHistory.ts`).
//
// What an "Undo" puts back is a whole workflow, so nothing but the page's own
// changes may lie between: once anything else changed what it writes over (a
// choice or a key on another page, an import, a profile gone), the steps end
// there, and the page says why. The program has the last word: it takes none
// whose change isn't what stands there now (`workflow/stored/since.rs`).
import { create } from "zustand";
import { commands, type JsonValue } from "@/bindings";
import {
  sameValue,
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import {
  EMPTY,
  endedBy,
  withChange,
  withoutChange,
  type Change,
  type History,
} from "@/lib/stepHistory";
import { useSettingsStore } from "@/stores/settingsStore";
import { isMadeIn, useWorkflowGuard } from "@/stores/workflowGuardStore";

/** What the program turns an undo down with once anything it writes over,
 * in any of its layers, is otherwise than the change left it
 * (`danywhere_core::workflow::stored::since::CHANGED_SINCE`): that may be
 * newer than what this window has read, or be in a layer it doesn't show. */
export const CHANGED_SINCE = "changed-since";

/** What takes one change back: a change of the workflow handed back by
 * `edit_workflow`, or what brings back whole workflows with their lists and
 * mode (`undo_workflow_template`): a template's, a change's that replaced a
 * changed one, or the one a state brought back took the place of. */
export type WorkflowChange = Change &
  (
    | {
        edit: JsonValue;
        /** The key it gives another name; `only`: at these boxes alone. */
        renamed: { from: string; to: string; only: string[] } | null;
      }
    | { replaced: JsonValue }
  );

/** Why there is nothing to take back from further back: something else
 * changed the workflow, or its starting picture was brought back. */
export type Ended = "changed" | "startedOver";

export type WorkflowHistory = History<WorkflowChange, Ended>;

interface WorkflowSteps {
  /** By layer, its `Scope` as text. */
  histories: Readonly<Record<string, WorkflowHistory>>;
  /** The values of each layer with steps as last read, none on its way. */
  read: Readonly<Record<string, Values>>;
  /** How many changes of the page are under way or wait for their turn, by
   * layer. */
  underWay: Readonly<Record<string, number>>;
  /** The layer the page shows; null while it doesn't. */
  shown: string | null;
}

export const useWorkflowSteps = create<WorkflowSteps>()(() => ({
  histories: {},
  read: {},
  underWay: {},
  shown: null,
}));

export const historyOf = (
  { histories }: Pick<WorkflowSteps, "histories">,
  scopeKey: string,
): WorkflowHistory => histories[scopeKey] ?? EMPTY;

type Values = Readonly<Record<string, unknown>> | null;

/** The workflow and what it is made from: once one of them is stored
 * otherwise, a step may no longer go in. */
const MADE_FROM = [
  "workflow",
  "start_keys",
  "hold_keys",
  "end_keys",
  "instruction_keys",
  "word_list_llm_check",
];

const valuesIn = (settings: unknown, scopeKey: string): Values =>
  scopeValues((settings ?? {}) as LayeredSettings, JSON.parse(scopeKey));

const put = (scopeKey: string, next: WorkflowHistory) =>
  useWorkflowSteps.setState(({ histories, read }) => ({
    histories: { ...histories, [scopeKey]: next },
    read:
      scopeKey in read
        ? read
        : {
            ...read,
            [scopeKey]: valuesIn(
              useSettingsStore.getState().settings,
              scopeKey,
            ),
          },
  }));

const now = (scopeKey: string) =>
  historyOf(useWorkflowSteps.getState(), scopeKey);

/** The page made a change; `change` takes it back. */
export const addStep = (scopeKey: string, change: WorkflowChange) =>
  put(scopeKey, withChange(now(scopeKey), change));

/** `change` was taken back. */
export const dropStep = (scopeKey: string, change: WorkflowChange) =>
  put(scopeKey, withoutChange(now(scopeKey), change));

/** The steps of a layer end here. */
export const endSteps = (scopeKey: string, why: Ended) =>
  put(scopeKey, endedBy(why));

/** Counts a change of the page, from when it is asked for until it is over. */
export const countUnderWay = (scopeKey: string, by: 1 | -1) =>
  useWorkflowSteps.setState(({ underWay }) => ({
    underWay: {
      ...underWay,
      [scopeKey]: Math.max(0, (underWay[scopeKey] ?? 0) + by),
    },
  }));

/** Whether any change of the page is under way or waits for its turn, one
 * asked for before the page was left and opened again too. */
export const isAnyUnderWay = () =>
  Object.values(useWorkflowSteps.getState().underWay).some((n) => n > 0);

/** Whether the page itself is changing the layer now: what is stored then is
 * read before its undo is a step. A choice of when a dictation is
 * post-processed becomes one only on the page that shows the layer. */
const isChanging = (scopeKey: string): boolean => {
  const { shown, underWay } = useWorkflowSteps.getState();
  return (
    (underWay[scopeKey] ?? 0) > 0 ||
    (shown === scopeKey &&
      useWorkflowGuard
        .getState()
        .making.some((planned) =>
          planned.some((change) => isMadeIn(change, scopeKey)),
        ))
  );
};

const lastOf = (scopeKey: string): WorkflowChange | undefined =>
  now(scopeKey).done.slice(-1)[0];

/** Asks the program whether the newest step would still go in, and ends them
 * all where it wouldn't. */
const check = async (scopeKey: string) => {
  const newest = lastOf(scopeKey);
  if (!newest || !("edit" in newest)) return;
  const tried = await commands
    .checkWorkflowEdit(JSON.parse(scopeKey) as Scope, newest.edit)
    .catch(() => null);
  if (tried?.status !== "error" || tried.error !== CHANGED_SINCE) return;
  if (isChanging(scopeKey)) return;
  if (lastOf(scopeKey) === newest) endSteps(scopeKey, "changed");
};

useSettingsStore.subscribe((is, was) => {
  // One still on its way to the program may be refused.
  const asked = Object.values(is.shownValues).some((v) => !v.answered);
  if (asked || is.settings === was.settings || !is.settings) return;
  const { histories, read: before } = useWorkflowSteps.getState();
  const read: Record<string, Values> = {};
  for (const [scopeKey, { done }] of Object.entries(histories)) {
    const values = valuesIn(is.settings, scopeKey);
    read[scopeKey] = values;
    if (done.length === 0 || isChanging(scopeKey)) continue;
    const isOther = (field: string) =>
      !sameValue(values?.[field], before[scopeKey]?.[field]);
    // When a dictation is post-processed is part of what every step puts
    // back. A profile that comes back is a change too: no step goes past it.
    if ((before[scopeKey] && !values) || isOther("post_process_mode"))
      endSteps(scopeKey, "changed");
    else if (MADE_FROM.some(isOther)) void check(scopeKey);
  }
  useWorkflowSteps.setState({ read });
});
