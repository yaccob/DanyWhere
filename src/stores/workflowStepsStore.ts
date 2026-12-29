// DanyWhere: the steps of "Undo" and "Redo" on the page "Workflow", for the defaults and
// each profile apart. They live here and not in the page, so another page,
// another profile and a closed window (which is only hidden) leave them; they
// end with DanyWhere, and nothing of them is stored. At most `MOST_KEPT`
// changes of each workflow are kept (`lib/stepHistory.ts`).
//
// What either puts back is a whole workflow, so nothing but the page's own
// changes may lie between: once anything else changed what it writes over (a
// choice or a key on another page, an import, a profile gone), the steps end
// there, and the page says why. The program has the last word: it takes none
// whose change isn't what stands there now (`workflow/stored/since.rs`).
import { create } from "zustand";
import i18n from "i18next";
import { commands, type JsonValue, type PlannedChange } from "@/bindings";
import {
  sameValue,
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import {
  EMPTY,
  endedBy,
  madeAgain,
  takenBack,
  undoneEndedBy,
  withChange,
  type Change,
  type History,
  type Turned,
} from "@/lib/stepHistory";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  isMadeIn,
  useWorkflowGuard,
  WORKFLOW_FIELDS,
} from "@/stores/workflowGuardStore";

/** What the program turns an undo down with once anything it writes over,
 * in any of its layers, is otherwise than the change left it
 * (`danywhere_core::workflow::stored::since::CHANGED_SINCE`): that may be
 * newer than what this window has read, or be in a layer it doesn't show. */
export const CHANGED_SINCE = "changed-since";

/** What takes one change back, or makes it again: a change of the workflow handed back by
 * `edit_workflow`, or what brings back whole workflows with their lists and
 * mode (`undo_workflow_template`): a template's, a change's that replaced a
 * changed one, or the one a state brought back took the place of. */
export type WorkflowChange = Change &
  (
    | {
        edit: JsonValue;
        /** The key it gives another name. */
        renamed: { from: string; to: string; only?: string[] } | null;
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
  /** The changes that leave an undo and began on the page (`making` of
   * `workflowGuardStore.ts`), with the layer it showed then. */
  begun: readonly { planned: PlannedChange[]; scopeKey: string }[];
}

export const useWorkflowSteps = create<WorkflowSteps>()(() => ({
  histories: {},
  read: {},
  underWay: {},
  shown: null,
  begun: [],
}));

export const historyOf = (
  { histories }: Pick<WorkflowSteps, "histories">,
  scopeKey: string,
): WorkflowHistory => histories[scopeKey] ?? EMPTY;

type Values = Readonly<Record<string, unknown>> | null;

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

/** `change`, the newest, was taken back or made again; `turned` turns that
 * round. */
export const turnStep = (
  scopeKey: string,
  way: "undo" | "redo",
  change: WorkflowChange,
  turned: Turned<WorkflowChange>,
) =>
  put(
    scopeKey,
    (way === "undo" ? takenBack : madeAgain)(now(scopeKey), change, turned),
  );

/** The steps of a layer end here. */
export const endSteps = (scopeKey: string, why: Ended) =>
  put(scopeKey, endedBy(now(scopeKey), why));

/** What was taken back in a layer can't be made again any more. */
export const endUndone = (scopeKey: string) =>
  put(scopeKey, undoneEndedBy(now(scopeKey)));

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
 * read before its undo is a step. */
const isChanging = (scopeKey: string): boolean => {
  const { underWay, begun } = useWorkflowSteps.getState();
  return (
    (underWay[scopeKey] ?? 0) > 0 ||
    begun.some((one) => one.scopeKey === scopeKey)
  );
};

/** What a change beside the diagram is about: there is one only, when a
 * dictation is post-processed. */
const wordsOfPlanned = (planned: PlannedChange[]): string | undefined =>
  planned.some(
    (change) =>
      change.kind === "set_value" && change.field === "post_process_mode",
  )
    ? i18n.t("settings.postProcessing.mode.title")
    : undefined;

// A change beside the diagram that began on the page that shows its layer is
// a step of that layer, also where the page is left before it is made.
useWorkflowGuard.subscribe((is, was) => {
  const { shown, begun } = useWorkflowSteps.getState();
  if (is.making !== was.making && shown !== null) {
    const begins = is.making
      .filter((planned) => !was.making.includes(planned))
      .filter((planned) => planned.some((one) => isMadeIn(one, shown)))
      .map((planned) => ({ planned, scopeKey: shown }));
    if (begins.length > 0)
      useWorkflowSteps.setState({ begun: [...begun, ...begins] });
  }
  const made = is.replaced !== was.replaced ? is.replaced : null;
  const step = made && begun.find(({ planned }) => planned === made.planned);
  if (made && step)
    addStep(step.scopeKey, {
      replaced: made.undo,
      what: wordsOfPlanned(made.planned),
    });
  if (is.making !== was.making)
    useWorkflowSteps.setState(({ begun }) => ({
      begun: begun.filter(({ planned }) => is.making.includes(planned)),
    }));
});

/** Asks the program whether the newest step each way would still go in, and
 * ends what wouldn't: with "Undo" both, since the workflow is another. */
const check = async (scopeKey: string) => {
  for (const way of ["done", "undone"] as const) {
    const newest = now(scopeKey)[way].slice(-1)[0];
    if (!newest) continue;
    const refused = await (
      "edit" in newest
        ? commands.checkWorkflowEdit(JSON.parse(scopeKey) as Scope, newest.edit)
        : commands.checkWorkflowUndo(newest.replaced)
    ).catch(() => null);
    if (isChanging(scopeKey)) return;
    if (refused !== CHANGED_SINCE) continue;
    if (now(scopeKey)[way].slice(-1)[0] !== newest) return;
    if (way === "done") return endSteps(scopeKey, "changed");
    endUndone(scopeKey);
  }
};

useSettingsStore.subscribe((is, was) => {
  // One still on its way to the program may be refused.
  const asked = Object.values(is.shownValues).some((v) => !v.answered);
  if (asked || is.settings === was.settings || !is.settings) return;
  const { histories, read: before } = useWorkflowSteps.getState();
  const read: Record<string, Values> = {};
  for (const [scopeKey, { done, undone }] of Object.entries(histories)) {
    const values = valuesIn(is.settings, scopeKey);
    read[scopeKey] = values;
    if (done.length + undone.length === 0 || isChanging(scopeKey)) continue;
    const isOther = (field: string) =>
      !sameValue(values?.[field], before[scopeKey]?.[field]);
    // When a dictation is post-processed is part of what every step puts
    // back. A profile that comes back is a change too: no step goes past it.
    if ((before[scopeKey] && !values) || isOther("post_process_mode"))
      endSteps(scopeKey, "changed");
    else if (WORKFLOW_FIELDS.some(isOther)) void check(scopeKey);
  }
  useWorkflowSteps.setState({ read });
});
