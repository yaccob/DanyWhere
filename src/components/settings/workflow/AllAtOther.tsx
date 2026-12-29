import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { FIELD_BUTTON } from "./fieldStyle";

/**
 * DanyWhere: below the actions of one half of a tap: all of them apply only as
 * its key goes up, or already as it goes down, a press away; where they can't
 * the button is grey and, pressed, says why.
 */
export const AllAtOther: React.FC<{
  half: "press" | "release";
  /** Why they can't; null where they can. */
  why: string | null;
  onMove: () => void;
}> = ({ half, why, onMove }) => {
  const { t } = useTranslation();
  const [asked, setAsked] = useState(false);
  return (
    <div className="py-1 ps-3">
      <button
        type="button"
        aria-disabled={why !== null}
        className={`${FIELD_BUTTON} text-start aria-disabled:opacity-50`}
        onClick={() => {
          setAsked(why !== null);
          if (why === null) onMove();
        }}
      >
        {t(
          `settings.workflow.form.${half === "press" ? "allAtRelease" : "allAtPress"}`,
        )}
      </button>
      {asked && why !== null && (
        <p role="status" className="text-ink-2">
          {why}
        </p>
      )}
    </div>
  );
};
