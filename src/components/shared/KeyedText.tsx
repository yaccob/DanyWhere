import React from "react";
import { useOsType } from "@/hooks/useOsType";
import { combosIn, keyedParts } from "@/lib/keyedText";
import { Keycaps } from "./Keycaps";

/** `look`: of each of the keys, where that isn't a key's own. */
type Props = { text: string; look?: React.CSSProperties };

/** A text whose keys (`marked`) are drawn as caps; a screen reader says their
 * names in it. Several, any of which is meant, stand one below the other. */
export const KeyedText: React.FC<Props> = ({ text, look }) => {
  const osType = useOsType();
  return (
    <>
      {keyedParts(text).map((part, at) =>
        at % 2 ? (
          <span
            key={at}
            className="inline-flex flex-col items-start gap-1 align-middle"
          >
            {combosIn(part).map((binding) => (
              // Clear of the line below by the height of its drop.
              <Keycaps
                key={binding}
                binding={binding}
                osType={osType}
                size="line"
                look={look}
                className="mb-[3px]"
              />
            ))}
          </span>
        ) : (
          part
        ),
      )}
    </>
  );
};
