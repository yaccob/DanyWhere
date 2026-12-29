import React, { useLayoutEffect, useRef, useState } from "react";

/**
 * DanyWhere: what stands above the diagram: while a field is open (`still`) it is
 * as high as it was when that opened, whatever sentences come or go with a
 * change, so that neither the diagram nor the field moves under the pointer. What
 * is new there is said in the field too, and here once it is closed.
 */
export const KeepsHeight: React.FC<{
  still: boolean;
  className?: string;
  children: React.ReactNode;
}> = ({ still, className, children }) => {
  const part = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState<number | null>(null);
  useLayoutEffect(
    () => setHeight(still ? (part.current?.offsetHeight ?? null) : null),
    [still],
  );
  return (
    <div
      ref={part}
      className={className}
      style={height === null ? undefined : { height, overflowY: "auto" }}
    >
      {children}
    </div>
  );
};
