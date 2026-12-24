// DanyWhere: the search in the settings asked for by its key or by macOS's
// menu bar, until the sidebar has the cursor in its field.
import { create } from "zustand";

interface SettingsSearchAsk {
  asked: boolean;
  ask: () => void;
  done: () => void;
}

export const useSettingsSearchAsk = create<SettingsSearchAsk>()((set) => ({
  asked: false,
  ask: () => set({ asked: true }),
  done: () => set({ asked: false }),
}));
