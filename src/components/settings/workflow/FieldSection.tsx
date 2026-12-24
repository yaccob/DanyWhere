import React, { useId } from "react";

/**
 * DanyWhere: one part of the field at a box or a circle (`BoxField`,
 * `CircleField`), below the one before it and apart from it by a line. With
 * a `title` it is a group of that name for a screen reader too.
 */
export const FieldSection: React.FC<{
  title?: string;
  testId?: string;
  children: React.ReactNode;
}> = ({ title, testId, children }) => {
  const id = useId();
  return (
    <div
      role={title ? "group" : undefined}
      aria-labelledby={title ? id : undefined}
      data-testid={testId}
      className="space-y-2 border-t border-line pt-2 first:border-t-0 first:pt-0"
    >
      {title && (
        <p id={id} className="font-semibold">
          {title}
        </p>
      )}
      {children}
    </div>
  );
};
