import { useEffect } from "react";
import { create } from "zustand";
import { commands } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";

interface LaptopAnswer {
  /** The answer of `is_laptop`, null until there is one. */
  laptop: boolean | null;
  asking: boolean;
  ask: () => Promise<void>;
}

/** Asked once per window: a computer stays what it is while the app runs,
 * and the command starts a program (`pmset`). A page opened later knows the
 * answer at its first look; a check that failed is asked again by the next
 * page. */
export const useLaptopAnswer = create<LaptopAnswer>()((set, get) => ({
  laptop: null,
  asking: false,
  ask: async () => {
    if (get().laptop !== null || get().asking) return;
    set({ asking: true });
    try {
      const answer = await commands.isLaptop();
      if (answer.status === "error") throw new Error(answer.error);
      set({ laptop: answer.data });
    } catch (error) {
      console.error("Failed to ask whether this Mac is portable:", error);
    } finally {
      set({ asking: false });
    }
  },
}));

/**
 * DanyWhere: whether this computer is a Mac with a lid (`is_laptop`).
 * False on other systems, while the answer hasn't arrived yet, and when
 * the check fails.
 */
export const useIsLaptop = (os: OSType): boolean => {
  const laptop = useLaptopAnswer((state) => state.laptop);
  const ask = useLaptopAnswer((state) => state.ask);
  useEffect(() => {
    if (os === "macos") void ask();
  }, [os, ask]);
  return os === "macos" && laptop === true;
};
