/**
 * DanyWhere: the names of a box's actions, and why one can't be there
 * (`boxActions.ts`), in the page's words.
 */
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { T } from "@/lib/workflowDiagram/fromView";
import type { Cannot } from "./boxActions";
import type { CirclePhase } from "./circleFacts";
import { refusalSentence } from "./workflowEdits";

const B = "settings.workflow.box";

/** The actions the picture has words of its own for. */
const SEEN: Record<string, string> = {
  start_recording: "startText",
  start_instruction: "startInstruction",
  start_secret: "startTextAhead",
  reveal_recording: "showText",
  stop_recording: "finishText",
  discard_recording: "discardRecording",
};

/** What `action` is called in the picture, where `runs` does. */
export const actionInWords = (
  action: string,
  runs: CirclePhase,
  t: T,
): string =>
  SEEN[action]
    ? t(
        `settings.workflow.steps.${
          action === "stop_recording" && runs === "instruction"
            ? "finishInstruction"
            : SEEN[action]
        }`,
      )
    : t(`${B}.actions.${action}`, { defaultValue: action });

export const cannotWords = ({
  runs,
  scope,
  os,
  t,
}: {
  /** What runs where the box stands. */
  runs: CirclePhase;
  scope: Scope;
  os: OSType;
  t: T;
}) => {
  const named = (action: string): string => actionInWords(action, runs, t);
  const why = ({ because, action }: Cannot): string => {
    if (because === "neverPostProcesses")
      return refusalSentence(
        "post-process-never",
        t,
        scope.kind === "defaults",
        os,
      );
    if (because === "takeAwayFirst" && action === "post_process")
      // Its post-processing gets the word lists itself.
      return t("settings.workflow.checkNames.besidePostProcess");
    return t(`${B}.cannot.${because}`, {
      ...(action && { action: named(action) }),
    });
  };
  return { named, why };
};
