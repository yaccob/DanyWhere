import React from "react";
import { useOsType } from "@/hooks/useOsType";
import { keyedParts } from "@/lib/keyedText";
import { Keycaps } from "./Keycaps";

/** A text whose keys (`marked`) are drawn as caps; a screen reader says their
 * names in it. */
export const KeyedText: React.FC<{ text: string }> = ({ text }) => {
  const osType = useOsType();
  return (
    <>
      {keyedParts(text).map((part, at) =>
        at % 2 ? (
          // Clear of the line below by the height of its drop.
          <Keycaps
            key={at}
            binding={part}
            osType={osType}
            size="line"
            className="mb-[3px]"
          />
        ) : (
          part
        ),
      )}
    </>
  );
};
