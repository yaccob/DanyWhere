// DanyWhere: the question before a change that replaces a workflow the
// person changed in the diagram. A change of the keys' lists or of when a
// dictation is post-processed makes a new workflow wherever it changes what
// they do; the backend says which changed workflows that replaces
// (`get_workflows_replaced_by`), and nothing is changed before the answer.
// One place for every such change; the dialog is
// `components/shared/WorkflowGuard.tsx`.
import { create } from "zustand";
import i18n from "i18next";
import {
  commands,
  type JsonValue,
  type PlannedChange,
  type ReplacedWorkflows,
} from "@/bindings";
import { saving } from "@/lib/fieldSaves";
import { OWN_WORKFLOW } from "@/lib/profileFields";
import { notify } from "./noticeStore";

/** The profile values a workflow is made from, and a changed one itself:
 * only a change of one of them can replace a changed one. */
const WORKFLOW_FIELDS: readonly string[] = [
  "start_keys",
  "hold_keys",
  "end_keys",
  "instruction_keys",
  "post_process_mode",
  OWN_WORKFLOW,
];

/** Whether a change of `field` can replace a changed workflow. */
export const makesWorkflow = (field: string) => WORKFLOW_FIELDS.includes(field);

interface Asked {
  /** The layers whose changed workflow goes: `default` or profile ids. */
  layers: string[];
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

const ask = (layers: string[]): Promise<boolean> =>
  new Promise((resolve) => {
    // A second question takes the place of an unanswered one, which is a no.
    useWorkflowGuard.getState().asked?.answer(false);
    useWorkflowGuard.setState({
      asked: {
        layers,
        answer: (goOn) => {
          useWorkflowGuard.setState({ asked: null });
          resolve(goOn);
        },
      },
    });
  });

/** Asks where `planned` replaces a changed workflow. `null`: not to be made;
 * else what it replaces (no layers where nothing was asked). A field left at
 * a Quit asks here before it saves, so the Quit waits for the backend's
 * answer too (`fieldSaves.ts`), but not for the person's. */
export const askBeforeReplacing = async (
  planned: PlannedChange[],
): Promise<ReplacedWorkflows | null> => {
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
  if (replaced.layers.length === 0) return replaced;
  return (await ask(replaced.layers)) ? replaced : null;
};

/** Makes the changes `planned` with `make`, after the question where they
 * replace a changed workflow; false where it is a no or `make` failed. */
export const guardWorkflows = async (
  planned: PlannedChange[],
  make: () => Promise<boolean>,
): Promise<boolean> => {
  const replaced = await askBeforeReplacing(planned);
  if (replaced === null) return false;
  const made = await make();
  if (made && replaced.layers.length > 0)
    useWorkflowGuard.setState({ replaced: { planned, undo: replaced.undo } });
  return made;
};
