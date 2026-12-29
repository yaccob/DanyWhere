import React from "react";
import { useTranslation } from "react-i18next";
import { combinationNamer } from "@/lib/keyLock";
import type { OSType } from "@/lib/utils/keyboard";
import type { T } from "@/lib/workflowDiagram/fromView";
import { Button } from "../../ui/Button";
import { NEW, type Impossible, type StateExit } from "./stateExit";

const P = "settings.workflow.possible";

/** What can't be, in words; empty where `HeldInstead` says it. */
export const impossibleWords = (
  why: Impossible,
  os: OSType,
  t: T,
  language: string,
): string => {
  if (why.kind === "needsHeld") return "";
  const named = combinationNamer(os, t, language);
  const keys = Array.isArray(why.keys)
    ? new Intl.ListFormat(language, { type: "conjunction" }).format(
        why.keys.map(named),
      )
    : named(why.keys);
  return t(`${P}.${why.kind}`, { keys });
};

/**
 * DanyWhere: said in the form of an exit, at once and where it was chosen,
 * why what is chosen can't be, with what can be instead, a press away. What
 * `HeldInstead` says of a state that takes a key for held isn't said here.
 */
export const ImpossibleHere: React.FC<{
  why: Impossible | null;
  os: OSType;
  onInstead: (part: Partial<StateExit>) => void;
  /** Goes to the box of an exit; undefined where the picture shows none. */
  toBox?: (exit: string) => (() => void) | undefined;
}> = ({ why, os, onInstead, toBox }) => {
  const { t, i18n } = useTranslation();
  if (!why || why.kind === "needsHeld") return null;
  const instead: Partial<StateExit> | null =
    why.kind === "restPress"
      ? { on: "tap" }
      : why.kind === "restKeys"
        ? { to: NEW }
        : null;
  const open = "by" in why ? toBox?.(why.by) : undefined;
  return (
    <div role="status" className="space-y-1" data-testid="workflow-impossible">
      <p className="text-error">{impossibleWords(why, os, t, i18n.language)}</p>
      {instead && (
        <Button
          variant="secondary"
          size="sm"
          onClick={() => onInstead(instead)}
        >
          {t(`${P}.${why.kind}Instead`)}
        </Button>
      )}
      {open && (
        <Button variant="secondary" size="sm" onClick={open}>
          {t(`${P}.openBox`)}
        </Button>
      )}
    </div>
  );
};
