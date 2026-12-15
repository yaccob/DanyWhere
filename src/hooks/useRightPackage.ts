import { useEffect, useState } from "react";
import { commands, type RightPackage } from "@/bindings";

/**
 * DanyWhere: the package this computer should run, where the app runs in
 * the one for another processor (`get_right_package`); null where it fits,
 * where the system doesn't say, and while it isn't known.
 */
export const useRightPackage = (): RightPackage | null => {
  const [right, setRight] = useState<RightPackage | null>(null);
  useEffect(() => {
    let current = true;
    Promise.resolve()
      .then(() => commands.getRightPackage())
      .then((answer) => {
        if (current) setRight(answer ?? null);
      })
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, []);
  return right;
};
