// DanyWhere: a place of the settings window asked for from outside the
// settings page, e.g. by a notice's action ("Set up" opens the setup of
// post-processing). The app shows it and takes the request back.
import { create } from "zustand";
import { events, type SettingsPage } from "@/bindings";
import {
  REPORT_PROBLEM,
  SEARCH_HISTORY,
  SERVER_PAGE,
  selectArea,
  type NavLocation,
} from "@/lib/navigation";

interface NavigationRequest {
  /** The place asked for, until the app shows it. */
  requested: NavLocation | null;
  open: (location: NavLocation) => void;
  /** The app showed it. */
  done: () => void;
}

export const useNavigationRequest = create<NavigationRequest>()((set) => ({
  requested: null,
  open: (location) => set({ requested: location }),
  done: () => set({ requested: null }),
}));

/** Whether a dialog is open over the page (`components/ui/Dialog.tsx`). */
const dialogOpen = (): boolean =>
  document.querySelector('[role="dialog"][aria-modal="true"]') !== null;

/** Asks the settings window to show `location`; whether it will. The one
 * place every such ask comes through: the window's keys, macOS's menu bar,
 * the tray's menu, a notice's button, files dropped on the window. A change
 * of the page would drop an open dialog with what is typed in it, so the ask
 * is refused then, and nothing shows it later. */
export const openLocation = (location: NavLocation): boolean => {
  if (dialogOpen()) return false;
  useNavigationRequest.getState().open(location);
  return true;
};

/** The place of each page the backend may ask for (`SettingsPage`). The
 * settings are their group in the sidebar, whatever page the window opens
 * with. */
const PAGE_LOCATIONS: Record<SettingsPage, NavLocation> = {
  history: selectArea("history"),
  settings: selectArea("settings"),
  server: SERVER_PAGE,
  history_search: SEARCH_HISTORY,
  manual: selectArea("manual"),
  about: selectArea("about"),
  report_problem: REPORT_PROBLEM,
};

/** DanyWhere: listens for the pages the backend asks the window to show
 * (the tray's "Open History" and "Settings…", and its line about the
 * DanyWhere server, which asks for the page Server; macOS's menu bar) and
 * asks for each; what it returns ends the listening. */
export const listenForPageRequests = (): Promise<() => void> =>
  events.showSettingsPage.listen(({ payload }) => {
    const location = PAGE_LOCATIONS[payload.page];
    // A page this window doesn't know (a newer backend) changes nothing.
    if (location) openLocation(location);
  });
