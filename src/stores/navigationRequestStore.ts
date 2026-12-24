// DanyWhere: a place asked for: by a button (a notice's "Set up", the footer,
// History), a key, or from outside the windows (the tray's menu, macOS's menu
// bar). One of this window's own is shown here; one of the other window's
// goes over the backend, which brings that window forward and hands it the
// place (`danywhere_core::places`), with what opens there.
import { create } from "zustand";
import {
  commands,
  events,
  type AskedPage,
  type AskedPlace,
  type Place,
} from "@/bindings";
import {
  HISTORY_LOCATION,
  EDITOR_LOCATION,
  MANUAL_LOCATION,
  REPORT_PROBLEM,
  SEARCH_HISTORY,
  SERVER_PAGE,
  locationKey,
  locationOfKey,
  selectArea,
  windowOf,
  type NavLocation,
} from "@/lib/navigation";
import { runOpens, type Opens } from "@/lib/placeOpens";
import { thisWindow } from "@/lib/thisWindow";
import { useWindowSearchAsk } from "./windowSearchStore";
import { useSetupScreens } from "./setupScreensStore";

interface NavigationRequest {
  /** The place asked for, until the window shows it. */
  requested: NavLocation | null;
  open: (location: NavLocation) => void;
  /** The window showed it. */
  done: () => void;
}

export const useNavigationRequest = create<NavigationRequest>()((set) => ({
  requested: null,
  open: (location) => set({ requested: location }),
  done: () => set({ requested: null }),
}));

interface YieldingDialog {
  close: () => void;
  closed: boolean;
}

/** Modal dialogs that explicitly declared they may close for navigation
 * (`Dialog`'s `closeOnNavigation`), keyed by their `[role="dialog"]` element
 * so entries disappear with the element. */
const yieldingDialogs = new WeakMap<Element, YieldingDialog>();

/** Marks `element` (`[role="dialog"][aria-modal="true"]`) as a dialog that
 * yields to `openLocation` by calling `close`, instead of blocking the page
 * request. Returns a cleanup that removes the mark. */
export const registerNavigationYield = (
  element: Element,
  close: () => void,
): (() => void) => {
  const entry: YieldingDialog = { close, closed: false };
  yieldingDialogs.set(element, entry);
  return () => {
    if (yieldingDialogs.get(element) === entry) {
      yieldingDialogs.delete(element);
    }
  };
};

/** Modal dialogs currently open over the page (`components/ui/Dialog.tsx`),
 * the one in front last. */
export const openModalDialogs = (): Element[] =>
  Array.from(document.querySelectorAll('[role="dialog"][aria-modal="true"]'));

/** Shows `location`, a place of this window, and opens `opens` there;
 * whether it will. A change of the page would drop an open dialog with what
 * is typed in it, so the ask is refused whenever any open modal dialog has
 * not declared `closeOnNavigation`, and nothing shows it later. Where every
 * open modal dialog declared `closeOnNavigation`, each is closed first and
 * the page opens in the same turn; where the window wasn't on the screen
 * (`windowWasShown`), nobody has seen them yet, and they stay over it. */
const showHere = (
  location: NavLocation,
  opens: Opens | null,
  windowWasShown: boolean,
): boolean => {
  const dialogs = openModalDialogs();
  const entries: YieldingDialog[] = [];
  for (const dialog of dialogs) {
    const entry = yieldingDialogs.get(dialog);
    if (!entry) return false;
    entries.push(entry);
  }
  for (const entry of entries) {
    if (entry.closed || !windowWasShown) continue;
    entry.closed = true;
    entry.close();
  }
  useNavigationRequest.getState().open(location);
  if (opens) runOpens(opens);
  return true;
};

/** `location` with `opens` as the other window hears of it. */
export const placeOf = (location: NavLocation, opens: Opens | null): Place => {
  if (opens?.kind === "piece") return opens;
  if (location.kind === "history" && location.search)
    return { kind: "page", value: "history_search" };
  if (location.kind === "about" && location.report)
    return { kind: "page", value: "report_problem" };
  if (location.kind === "manual" && location.search !== undefined)
    return {
      kind: "named",
      value: {
        page: locationKey(location),
        opens: { kind: "manual_search", value: location.search },
      },
    };
  const chapter = location.kind === "manual" ? location.page : undefined;
  return {
    kind: "named",
    value: {
      page: locationKey(location),
      opens: chapter ? { kind: "manual_chapter", value: chapter } : opens,
    },
  };
};

/** Asks for `location`, in whichever window it is, and for `opens` there;
 * whether it was refused here (`false`). The one place every such ask comes
 * through: a notice's button, the footer, files dropped on the window, and
 * the places the backend hands this window. A dialog holds up its own window
 * only: it stays where the other one comes forward. While the main window
 * shows the first setup, or a screen that comes once, a place of the settings
 * waits until that is over (`setupScreensStore`). */
export const openLocation = (
  location: NavLocation,
  opens: Opens | null = null,
  windowWasShown = true,
): boolean => {
  if (windowOf(location) === thisWindow())
    return showHere(location, opens, windowWasShown);
  const place = placeOf(location, opens);
  const setup = useSetupScreens.getState();
  if (setup.show) setup.wait(place);
  else void commands.showPlace(place);
  return true;
};

/** Shows the user manual in its window, at `page` or where one read last. */
export const showManual = (page?: string): void =>
  void openLocation({ kind: "manual", page });

/** Puts the cursor into the search of this window, the settings' or the
 * editor's; a dialog over them keeps it. */
export const searchThisWindow = (): void => {
  if (openModalDialogs().length === 0) useWindowSearchAsk.getState().ask();
};

/** Opens the manual's search with `typed` in it, over the page one read
 * last. */
export const searchManual = (typed: string): void =>
  void openLocation({ kind: "manual", search: typed });

/** The place of each page the backend may ask for (`AskedPage`). The
 * settings come as they were left, so the backend names no page for them. */
const PAGE_LOCATIONS: Record<AskedPage, NavLocation | null> = {
  history: HISTORY_LOCATION,
  settings: null,
  server: SERVER_PAGE,
  history_search: SEARCH_HISTORY,
  // Over the page they show.
  settings_search: null,
  // In the sheet it holds.
  editor_search: null,
  manual_search: { kind: "manual", search: "" },
  manual: MANUAL_LOCATION,
  editor: EDITOR_LOCATION,
  about: selectArea("about"),
  report_problem: REPORT_PROBLEM,
};

/** Where the group "Pieces" is. */
const PIECES_PAGE: NavLocation = { kind: "defaults", page: "postprocessing" };

/** Shows `place`, which the backend handed this window. A page this window
 * doesn't know (a newer backend) changes nothing. */
const showAsked = ({ place, window_was_shown }: AskedPlace): void => {
  const show = (location: NavLocation, opens: Opens | null = null) =>
    openLocation(location, opens, window_was_shown);
  switch (place.kind) {
    case "page": {
      if (place.value === "settings_search" || place.value === "editor_search")
        searchThisWindow();
      const location = PAGE_LOCATIONS[place.value];
      if (location) show(location);
      return;
    }
    case "piece":
      show(PIECES_PAGE, { kind: "piece", value: place.value });
      return;
    case "named": {
      const location = locationOfKey(place.value.page);
      const { opens } = place.value;
      if (!location) return;
      if (location.kind === "manual" && opens?.kind === "manual_chapter")
        show({ ...location, page: opens.value });
      else if (location.kind === "manual" && opens?.kind === "manual_search")
        show({ ...location, search: opens.value });
      else show(location, opens);
    }
  }
};

/** Takes the places the backend has for this window: one that waits for it
 * already, as for a window made to show it, and each one it tells of; what it
 * returns ends the listening. */
export const listenForPlaces = async (): Promise<() => void> => {
  const take = async () => {
    const asked = await commands.takeAskedPlace();
    if (asked) showAsked(asked);
  };
  // Listened first: a place asked for while this one is taken isn't missed.
  const stop = await events.placeAsked.listen(({ payload }) => {
    if (payload.window === thisWindow()) void take();
  });
  await take();
  return stop;
};
