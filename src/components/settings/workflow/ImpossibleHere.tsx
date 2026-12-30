import React from "react";
import { useTranslation } from "react-i18next";
import { combinationNamer } from "@/lib/keyLock";
import type { OSType } from "@/lib/utils/keyboard";
import { Button } from "../../ui/Button";
import type { Impossible } from "./stateExit";

const P = "settings.workflow.possible";

/**
 * DanyWhere: said in the form of an exit, at once and where it was chosen,
 * why what is chosen can't be, with the way to the box that is in its place.
 */
export const ImpossibleHere: React.FC<{
  why: Impossible | null;
  os: OSType;
  /** Goes to the box of an exit; undefined where the picture shows none. */
  toBox?: (exit: string) => (() => void) | undefined;
}> = ({ why, os, toBox }) => {
  const { t, i18n } = useTranslation();
  if (!why) return null;
  const open = toBox?.(why.by);
  const keys = combinationNamer(os, t, i18n.language)(why.keys);
  return (
    <div role="status" className="space-y-1" data-testid="workflow-impossible">
      <p className="text-error">{t(`${P}.${why.kind}`, { keys })}</p>
      {open && (
        <Button variant="secondary" size="sm" onClick={open}>
          {t(`${P}.openBox`)}
        </Button>
      )}
    </div>
  );
};
