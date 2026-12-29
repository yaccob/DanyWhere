import React, { useEffect, useRef } from "react";
import { stopAboveFeet } from "./fieldScroll";

/**
 * DanyWhere: the end of the field at a box, with its removal: in sight however
 * long the form is, as "Add" is at a new key, since people looked for it
 * (2026-12-29). While the form asks something, that one's buttons stand there
 * (`FormFoot`), and this is the last thing of the form; so it is in a low
 * window, which has no room to spare for it.
 */
export const RemovalFoot: React.FC<{ children: React.ReactNode }> = ({
  children,
}) => {
  const foot = useRef<HTMLDivElement>(null);
  useEffect(() => stopAboveFeet(foot.current), []);
  return (
    <div
      ref={foot}
      data-form-foot=""
      className="sticky bottom-0 z-10 -mb-2 flex flex-wrap items-center gap-2 border-t border-line bg-background pt-1.5 pb-2 low:static low:border-t-0 [[data-testid=workflow-box]:has([data-testid=action-leads])_&]:static"
    >
      {children}
    </div>
  );
};
