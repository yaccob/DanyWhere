/**
 * DanyWhere: what an exit can do, in the diagram's words, for the lists of the
 * form that adds one: never a command as one types it, and where two say the
 * same, with where each of them stands in the workflow.
 */
import type { WorkflowEditing } from "@/bindings";
import type { DropdownOption } from "@/components/ui/Dropdown";
import { KeyedText } from "@/components/shared/KeyedText";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import {
  actionsOfSteps,
  inOneLine,
  phaseShown,
  type T,
} from "@/lib/workflowDiagram/fromView";
import type { OSType } from "@/lib/utils/keyboard";
import { circleName, exitName } from "./circleNames";
import type { CirclePhase } from "./circleFacts";
import { SWITCH, type Effect } from "./boxActions";
import { asDrawn, POST_PROCESS } from "./stepsOfExit";

interface Told {
  editing: WorkflowEditing;
  drawn: Drawn;
  os: OSType;
  t: T;
  prompts: { id: string; name: string }[];
}

/** What `effect` does where `phase` runs. `end`: what becomes of the text,
 * without that the recording is finished, which every end does. */
const wordsOf = (
  { id, steps }: Effect,
  phase: CirclePhase,
  end: boolean,
  { os, t, prompts }: Told,
  /** Whether the keys in it are marked. */
  marks = false,
): string => {
  if (id === SWITCH) return t("settings.workflow.edit.onlySwitches");
  // There is one post-processing: that a spoken instruction goes along
  // follows from what was recorded, and earlier dictations are a value of
  // it, which the form asks for beside it.
  const plain = steps.map((step) =>
    step.do.startsWith(POST_PROCESS)
      ? { ...step, do: POST_PROCESS, earlier_dictations: undefined }
      : step,
  );
  const instruction = t("settings.workflow.steps.withInstruction");
  const lines = [
    ...new Set(
      actionsOfSteps(plain.map(asDrawn), phaseShown(phase), { prompts }, os, t)
        .filter((action) => action !== null)
        .map((action) =>
          inOneLine(
            {
              ...action,
              with: action.with.filter((one) => one !== instruction),
            },
            t,
            marks,
          ),
        ),
    ),
  ];
  const finishes = ["finishText", "finishInstruction"].map((name) =>
    t(`settings.workflow.steps.${name}`),
  );
  const does = lines.filter((line) => !end || !finishes.includes(line));
  // A text that goes nowhere else is said too.
  const typed = t("settings.workflow.box.actions.append_typed");
  const kept =
    steps.some((step) => step.do === "history") &&
    lines.every((line) => line === typed || finishes.includes(line));
  if (kept || !does.length) {
    const at = does.includes(typed) ? does.indexOf(typed) : does.length;
    does.splice(at, 0, t("settings.workflow.possible.textOnlyHistory"));
  }
  return does.join(t("settings.workflow.steps.separator"));
};

/** `effects` as the options of a list. */
export const effectOptions = (
  effects: Effect[],
  phase: CirclePhase,
  end: boolean,
  told: Told,
): DropdownOption[] => {
  const { editing, drawn, os, t } = told;
  const labels = effects.map((one) => wordsOf(one, phase, end, told));
  return effects.map(({ id, like }, at) => {
    const twice = labels.filter((label) => label === labels[at]).length > 1;
    const exit = editing.exits.find((one) => one.id === like);
    return {
      value: id,
      label: <KeyedText text={wordsOf(effects[at], phase, end, told, true)} />,
      text: labels[at],
      description:
        twice && exit
          ? t("settings.workflow.possible.asThere", {
              exit: exitName({ ...exit, steps: [] }, null, os, t),
              circle: circleName(exit.from, drawn, t, "in"),
            })
          : undefined,
    };
  });
};
