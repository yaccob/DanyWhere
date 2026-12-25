// DanyWhere: the search of this window, the settings' or the editor's, asked for by its key or by macOS's
// menu bar, until the sidebar or the sheet has the cursor in its field.
import { create } from "zustand";

interface WindowSearchAsk {
  asked: boolean;
  ask: () => void;
  done: () => void;
}

export const useWindowSearchAsk = create<WindowSearchAsk>()((set) => ({
  asked: false,
  ask: () => set({ asked: true }),
  done: () => set({ asked: false }),
}));
