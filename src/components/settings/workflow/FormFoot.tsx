import React, { useEffect, useRef } from "react";
import { bringAboveButtons, stopAboveFeet } from "./fieldScroll";

/**
 * DanyWhere: the end of whatever the field asks before it changes anything:
 * the buttons that do it or leave it (`children`), and right above them what
 * one has to know for that, why one of them can't be pressed or what goes
 * along (`says`); at a new key also where it leads (`leads`), since people
 * added one without having seen that (2026-12-29). In sight however long the
 * form is and wherever one scrolled it, as long as one sees any of what it
 * belongs to. A low window has no room for all of it beside the form: there
 * the buttons stay, and what is said is brought above them as it comes
 * (`reason`: it as a text, null for nothing).
 * It covers what scrolls beneath it in the colour of what the form lies on: the
 * field, or a part in one of its own (`--form-under`, `ActionsPart`).
 */
export const FormFoot: React.FC<{
  leads?: React.ReactNode;
  says: React.ReactNode;
  reason: string | null;
  children: React.ReactNode;
}> = ({ leads, says, reason, children }) => {
  const foot = useRef<HTMLDivElement>(null);
  const reasons = useRef<HTMLDivElement>(null);
  useEffect(() => stopAboveFeet(foot.current), []);
  useEffect(() => {
    if (reason !== null) bringAboveButtons(reasons.current);
  }, [reason]);
  return (
    <div
      ref={foot}
      data-form-foot=""
      className="sticky bottom-0 z-10 -mb-2 space-y-1 bg-[var(--form-under,var(--color-background))] pt-1 pb-2 low:contents"
    >
      {leads && (
        <div className="space-y-1 border-t border-line pt-1.5 low:mt-2">
          {leads}
        </div>
      )}
      <div ref={reasons} className="space-y-1">
        {says}
      </div>
      <div
        data-form-foot=""
        className="flex flex-wrap gap-2 low:sticky low:bottom-0 low:z-10 low:-mb-2 low:bg-[var(--form-under,var(--color-background))] low:pt-1 low:pb-2"
      >
        {children}
      </div>
    </div>
  );
};
