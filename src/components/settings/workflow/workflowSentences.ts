/**
 * DanyWhere: what the page "Workflow" says of a workflow as the program
 * shows it (`get_workflow_view`), in sentences: the rules of the pieces, an
 * entry of the lists left out, a hint of the checks.
 */
import type { PieceRuleView, WorkflowHint, WorkflowLeftOut } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { T } from "@/lib/workflowDiagram/fromView";
import { keyInWords, unheardSentence } from "./anyOtherKey";
import { commandAsTyped } from "./workflowEdits";

export const keysOf = (keys: string, os: OSType, t: T) =>
  keyInWords(keys, os, t);

/** One rule of the pieces as the page says it. */
export const ruleLine = (
  t: T,
  kind: "text" | "context",
  rule: PieceRuleView,
): string =>
  t(`settings.workflow.pieces.${kind}`, {
    along: t(
      rule.along
        ? "settings.workflow.pieces.yes"
        : "settings.workflow.pieces.no",
    ),
    after: t(`settings.workflow.pieces.after.${rule.after}`, {
      defaultValue: rule.after,
    }),
  });

/** An entry of the lists left out, in a sentence. */
export const leftOutSentence = (
  entry: WorkflowLeftOut,
  os: OSType,
  t: T,
): string => {
  const list = (name: string) =>
    t(`settings.workflow.leftOut.lists.${name}`, { defaultValue: name });
  switch (entry.kind) {
    case "twice":
      return t("settings.workflow.leftOut.twice", {
        list: list(entry.list),
        keys: keysOf(entry.keys, os, t),
      });
    case "unreadable":
      return t("settings.workflow.leftOut.unreadable", {
        list: list(entry.list),
        keys: entry.keys,
      });
    case "overlap":
      return t("settings.workflow.leftOut.overlap", {
        first: keysOf(entry.first, os, t),
        keys: keysOf(entry.keys, os, t),
      });
    case "other":
      return t("settings.workflow.leftOut.other", { reason: entry.reason });
  }
};

/** Hints that speak of the profile, and of the defaults on their page. */
const HINTS_OF_DEFAULTS: Record<string, string> = {
  "instruction-as-dictation": "instruction-as-dictation-in-defaults",
};

/** A hint of the checks, in a sentence: a command's names the command as it
 * is typed, since the diagram doesn't draw it. `inDefaults`: the workflow is
 * the defaults', so no sentence speaks of a profile. */
export const hintSentence = (
  hint: WorkflowHint,
  os: OSType,
  t: T,
  inDefaults: boolean,
): string => {
  const unheard = unheardSentence(hint.code, t);
  if (unheard) return unheard;
  const name = (inDefaults && HINTS_OF_DEFAULTS[hint.code]) || hint.code;
  return t(`settings.workflow.hints.${name}`, {
    keys: hint.keys
      ? keysOf(hint.keys, os, t)
      : hint.command
        ? commandAsTyped(hint.command)
        : "",
    defaultValue: t("settings.workflow.hints.other", { code: hint.code }),
  });
};
