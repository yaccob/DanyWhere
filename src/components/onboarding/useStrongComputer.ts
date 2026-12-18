import { useEffect, useRef, useState } from "react";
import { commands } from "@/bindings";

/**
 * DanyWhere: whether this computer is strong enough for the setup to start
 * on it (`get_strong_computer`: Gemma 4 12B and Whisper Large v3 Turbo fit
 * its graphics together, as Sharplight judges it). Asked once, as soon as
 * `ask` holds; null until the answer, false where asking fails.
 */
export const useStrongComputer = (ask: boolean): boolean | null => {
  const [strong, setStrong] = useState<boolean | null>(null);
  const asked = useRef(false);
  useEffect(() => {
    if (!ask || asked.current) return;
    asked.current = true;
    Promise.resolve()
      .then(() => commands.getStrongComputer())
      .then(setStrong)
      .catch(() => setStrong(false));
  }, [ask]);
  return strong;
};
