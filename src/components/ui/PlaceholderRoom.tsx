import React from "react";

/** DanyWhere: the box around a text field that is never narrower than the
 * field's placeholder, whatever the language and the font: a line of no
 * height before the field measures it. `className` gives that line the
 * field's own font and padding, with two pixels to spare for rounding
 * (`before:text-sm before:ps-2 before:pe-2.5`); the field takes the box's
 * width. */
export const PlaceholderRoom: React.FC<{
  placeholder: string;
  className?: string;
  children: React.ReactElement<{ className?: string }>;
}> = ({ placeholder, className = "", children }) => (
  <span
    data-room-for={placeholder}
    className={`grid min-w-min items-center before:invisible before:col-start-1 before:row-start-1 before:h-0 before:whitespace-pre before:content-[attr(data-room-for)] *:col-start-1 *:row-start-1 *:w-full *:min-w-0 ${className}`}
  >
    {children}
  </span>
);
