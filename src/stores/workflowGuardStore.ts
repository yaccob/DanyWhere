// DanyWhere: the question before a change that replaces a workflow the
// person changed in the diagram. A change of the keys' lists or of when a
// dictation is post-processed makes a new workflow wherever it changes what
// they do; the backend says which changed workflows that replaces
// (`get_workflows_replaced_by`), and which profiles follow the defaults'
// workflow from then on, since the change takes the last thing that made
// theirs their own, with what else changes there: and nothing is changed before the answer.
// One place for every such change; the dialog is
// `components/shared/WorkflowGuard.tsx`.
import { create } from "zustand";
import i18n from "i18next";
import {
  commands,
  type FollowsNow,
  type JsonValue,
  type PlannedChange,
  type ReplacedWorkflows,
} from "@/bindings";
import { saving } from "@/lib/fieldSaves";
import { draftsChanged, holdDrafts } from "@/lib/heldDrafts";
import { OWN_WORKFLOW } from "@/lib/profileFields";
import { notify } from "./noticeStore";

/** The profile values a workflow is made from, the switch of the names'
 * check, which alone makes a profile's workflow its own, and a changed one
 * itself: only a change of one of them can replace a workflow. */
const WORKFLOW_FIELDS: readonly string[] = [
  "start_keys",
  "hold_keys",
  "end_keys",
  "instruction_keys",
  "post_process_mode",
  "word_list_llm_check",
  OWN_WORKFLOW,
];

/** Whether a change of `field` can replace a workflow. */
export const makesWorkflow = (field: string) => WORKFLOW_FIELDS.includes(field);

interface Asked {
  /** The layers whose changed workflow goes: `default` or profile ids. */
  layers: string[];
  /** The profiles that follow the defaults' workflow then, and what comes
   * from there with it. */
  follows: FollowsNow[];
  answer: (goOn: boolean) => void;
}

interface WorkflowGuardState {
  /** The question on the screen now. */
  asked: Asked | null;
  /** The last change made after the question, with what takes it back. */
  replaced: { planned: PlannedChange[]; undo: JsonValue } | null;
}

export const useWorkflowGuard = create<WorkflowGuardState>()(() => ({
  asked: null,
  replaced: null,
}));

// The change that waits for the answer is made nowhere yet: a restart would
// take it, as it takes text typed and not saved (`useUnsavedInputNote`).
holdDrafts({ holdsDraft: () => useWorkflowGuard.getState().asked !== null });
useWorkflowGuard.subscribe(draftsChanged);

const ask = ({ layers, follows }: ReplacedWorkflows): Promise<boolean> =>
  new Promise((resolve) => {
    // A second question takes the place of an unanswered one, which is a no.
    useWorkflowGuard.getState().asked?.answer(false);
    useWorkflowGuard.setState({
      asked: {
        layers,
        follows,
        answer: (goOn) => {
          useWorkflowGuard.setState({ asked: null });
          resolve(goOn);
        },
      },
    });
  });

/** Whether a change that replaces `replaced` has to be asked about. */
export const asksAbout = ({ layers, follows }: ReplacedWorkflows) =>
  layers.length > 0 || follows.length > 0;

/** Asks where `planned` replaces a changed workflow or takes a profile's
 * own from it. `null`: not to be made; else what it replaces (nothing where
 * nothing was asked, `asksAbout`). A field left at
 * a Quit asks here before it saves, so the Quit waits for the backend's
 * answer too (`fieldSaves.ts`), but not for the person's. */
export const askBeforeReplacing = async (
  planned: PlannedChange[],
): Promise<ReplacedWorkflows | null> => {
  let agreed: string | null = null;
  for (;;) {
    let replaced: ReplacedWorkflows;
    try {
      replaced = await saving(commands.getWorkflowsReplacedBy(planned));
    } catch (error) {
      notify({
        cause: { app: "SettingsNotChanged" },
        title: i18n.t("settings.profileView.errors.save"),
        detail: String(error),
        level: "warning",
      });
      return null;
    }
    // A yes is to what was named: another window may have changed the
    // settings while the question stood.
    const named = JSON.stringify([replaced.layers, replaced.follows]);
    if (!asksAbout(replaced) || named === agreed) return replaced;
    if (!(await ask(replaced))) return null;
    agreed = named;
  }
};

/** Makes the changes `planned` with `make`, after the question where one is
 * needed (`askBeforeReplacing`); false where it is a no or `make` failed. */
export const guardWorkflows = async (
  planned: PlannedChange[],
  make: () => Promise<boolean>,
): Promise<boolean> => {
  const replaced = await askBeforeReplacing(planned);
  if (replaced === null) return false;
  const made = await make();
  if (made && asksAbout(replaced))
    useWorkflowGuard.setState({ replaced: { planned, undo: replaced.undo } });
  return made;
};
