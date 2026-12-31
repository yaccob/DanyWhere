import React from "react";
import { useTranslation } from "react-i18next";
import { KeyedText } from "@/components/shared/KeyedText";
import { marked } from "@/lib/keyedText";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import type { Releasing } from "./stateExit";

/**
 * DanyWhere: the way to the box that is missing where a key is let go of in
 * `circle`, as a button one presses: it opens a new box there with the key and
 * "let go" filled in and nothing else (user, 2026-12-29). Nothing where the
 * program misses none there (`Drawn.missing`).
 */
export const AddRelease: React.FC<{
  circle: DrawnCircle;
  drawn: Drawn;
  /** Only for these. */
  releases?: readonly Releasing[];
  /** Whether the button names its key beside the only one. */
  named?: boolean;
  onAddRelease: (circle: DrawnCircle, release: Releasing) => void;
}> = ({ circle, drawn, releases: only, named = false, onAddRelease }) => {
  const { t } = useTranslation();
  const missing =
    only ??
    drawn.missing
      .filter(({ from }) => from === circle.number)
      .map(({ key, more }) => ({ keys: key, more }));
  if (missing.length === 0) return null;
  const text = t("settings.workflow.form.addRelease");
  return (
    <div className="flex flex-wrap gap-2">
      {missing.map(({ keys, more = [] }) => (
        <Button
          key={keys}
          variant="secondary"
          size="sm"
          onClick={() => onAddRelease(circle, { keys, more })}
        >
          {named || missing.length > 1 ? (
            <KeyedText text={`${text}: ${marked([keys, ...more])}`} />
          ) : (
            text
          )}
        </Button>
      ))}
    </div>
  );
};
