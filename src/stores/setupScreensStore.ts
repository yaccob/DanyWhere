// DanyWhere: the first setup and the screens that come once, which the main
// window shows in its page's place. While one shows, a place of the settings
// asked for in this window waits here, and is asked for once it is over
// (`App`); the backend, told of it (`note_setup_screens`), brings only this
// window forward meanwhile. And the screens the page Debug asks for, which is
// in the settings window.
import { create } from "zustand";
import type { Place, PlaceOpens } from "@/bindings";

export type AskedScreen = Extract<
  PlaceOpens,
  { kind: "setup_preview" | "run_setup" | "run_model_migration" }
>;

interface SetupScreens {
  /** Such a screen shows. */
  show: boolean;
  /** The place asked for meanwhile, the last one. */
  waiting: Place | null;
  /** A screen asked for by the page Debug, until the window shows it. */
  asked: AskedScreen | null;
  wait: (place: Place) => void;
}

export const useSetupScreens = create<SetupScreens>()((set) => ({
  show: false,
  waiting: null,
  asked: null,
  wait: (place) => set({ waiting: place }),
}));
