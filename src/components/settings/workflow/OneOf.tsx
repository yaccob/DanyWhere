import React from "react";

/**
 * DanyWhere: one of several texts in one place, which is as high as the
 * highest of them, whatever the font, the language and the width: what
 * stands below never moves as one takes another's place. Those that don't
 * count now are neither seen nor read.
 */
export const OneOf: React.FC<{
  shown: number;
  className?: string;
  children: React.ReactNode[];
}> = ({ shown, className = "", children }) => (
  <div className={`grid ${className}`}>
    {children.map((child, i) => (
      <div
        key={i}
        aria-hidden={i === shown ? undefined : true}
        className={`col-start-1 row-start-1 min-w-0 ${i === shown ? "" : "invisible"}`}
      >
        {child}
      </div>
    ))}
  </div>
);
