import React from "react";

/** DanyWhere: one row of a form in the field at a circle: what it chooses,
 * and the choice. */
export const FormRow: React.FC<{
  label: string;
  children: React.ReactNode;
}> = ({ label, children }) => (
  <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
    <span>{label}</span>
    {children}
  </div>
);
