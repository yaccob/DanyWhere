import React, { useId } from "react";
import { KeyedText } from "@/components/shared/KeyedText";

/** DanyWhere: one row of a form in the field at a circle: what it chooses,
 * and the choice. `grouped` where the choice has no name that says what it
 * is for ("Choose Another Key"): the row is then a group named by its label
 * for a screen reader. The keys `marked` in the label are drawn as caps. */
export const FormRow: React.FC<{
  label: string;
  grouped?: boolean;
  children: React.ReactNode;
}> = ({ label, grouped = false, children }) => {
  const id = useId();
  return (
    <div
      role={grouped ? "group" : undefined}
      aria-labelledby={grouped ? id : undefined}
      className="flex flex-wrap items-center gap-x-2 gap-y-1"
    >
      <span id={id}>
        <KeyedText text={label} />
      </span>
      {children}
    </div>
  );
};
