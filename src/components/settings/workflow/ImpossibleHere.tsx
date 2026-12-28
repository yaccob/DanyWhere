import React from "react";
import { useTranslation } from "react-i18next";
import { combinationNamer } from "@/lib/keyLock";
import type { OSType } from "@/lib/utils/keyboard";
import { Button } from "../../ui/Button";
import { isOther, keyInWords } from "./anyOtherKey";
import { letGo, NEW, type Impossible, type StateExit } from "./stateExit";

const P = "settings.workflow.possible";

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
  toBox: (exit: string) => (() => void) | undefined;
}> = ({ why, os, onInstead, toBox }) => {
  const { t, i18n } = useTranslation();
  if (!why || why.kind === "needsHeld") return null;
  const combination = combinationNamer(os, t, i18n.language);
  const named = (keys: string) =>
    isOther(keys) ? keyInWords(keys, os, t) : combination(keys);
  const keys = Array.isArray(why.keys)
    ? new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(
        why.keys.map(named),
      )
    : named(why.keys);
  const instead: Partial<StateExit> | null =
    why.kind === "stillDown"
      ? letGo(why.keys)
      : why.kind === "restPress"
        ? { on: "tap" }
        : why.kind === "restKeys"
          ? { to: NEW }
          : null;
  const open = "by" in why ? toBox(why.by) : undefined;
  return (
    <div role="status" className="space-y-1" data-testid="workflow-impossible">
      <p className="text-error">{t(`${P}.${why.kind}`, { keys })}</p>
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
