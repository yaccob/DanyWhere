import React, { useId } from "react";

/** DanyWhere: one row of a form in the field at a circle: what it chooses,
 * and the choice. `grouped` where the choice has no name that says what it
 * is for ("Choose Another Key"): the row is then a group named by its label
 * for a screen reader. */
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
      <span id={id}>{label}</span>
      {children}
    </div>
  );
};
