// DanyWhere: the app's windows in component tests. A test plays one of
// them, whose label the page reads (`asWindow`), with a backend that opens
// places as the real one does (`danywhere_core::places`): it brings the
// window of a place forward and has it take the place, whichever window was
// asked in (`playBackend`).
import { mockWindows } from "@tauri-apps/api/mocks";
import type { Place, PlaceOpens } from "@/bindings";
import { thisWindow, type AppWindow } from "@/lib/thisWindow";
import { listenForPlaces } from "@/stores/navigationRequestStore";
import { callsOf, emitEvent, mockCommand } from "./bindings-mock";

/** From here on the page is that of the window labelled `label`. */
export const asWindow = (label: AppWindow): void => mockWindows(label);

const windowOfPlace = (place: Place): AppWindow => {
  if (place.kind === "piece") return "settings";
  const page = place.kind === "page" ? place.value : place.value.page;
  if (page === "manual" || page === "editor") return page;
  if (page === "manual_search") return "manual";
  if (page === "editor_search") return "editor";
  return page === "history" || page === "history_search" ? "main" : "settings";
};

/** The window comes as it was left: nothing in it is asked for. */
const asLeft = (place: Place): boolean =>
  place.kind === "page"
    ? ["settings", "manual", "editor"].includes(place.value)
    : place.kind === "named" &&
      ["manual", "editor"].includes(place.value.page) &&
      place.value.opens === null;

export interface Backend {
  /** The windows brought forward so far, in order. */
  forward: AppWindow[];
  /** The places that wait for a window that isn't this one. */
  waiting: Partial<Record<AppWindow, Place>>;
  /** Opens `place`, as the tray's menu or macOS's menu bar asks. */
  ask: (place: Place) => void;
  /** This window is on the screen, as the backend sees it. */
  shown: boolean;
  /** Ends what the window listens to. */
  stop: () => void;
}

/** The backend, and this window listening for its places as `main.tsx` has
 * it listen. `setupShows` as the main window told last. */
export const playBackend = async (
  waiting: Backend["waiting"] = {},
): Promise<Backend> => {
  let setup = false;
  const backend: Backend = {
    forward: [],
    waiting,
    shown: true,
    ask: (place) => {
      if (setup) {
        backend.forward.push("main");
        return;
      }
      const window = windowOfPlace(place);
      if (!asLeft(place)) {
        backend.waiting[window] = place;
        emitEvent("placeAsked", { window });
      }
      backend.forward.push(window);
    },
    stop: () => undefined,
  };
  mockCommand("noteSetupScreens", async (show) => {
    setup = show;
  });
  mockCommand("openPage", async (value) =>
    backend.ask({ kind: "page", value }),
  );
  mockCommand("showPlace", async (place) => backend.ask(place));
  mockCommand("takeAskedPlace", async () => {
    const place = backend.waiting[thisWindow()] ?? null;
    delete backend.waiting[thisWindow()];
    return place && { place, window_was_shown: backend.shown };
  });
  // A Quit asks every window; this one answers with `answerQuit`.
  mockCommand("quitApp", async () => emitEvent("quitAsked", null));
  backend.stop = await listenForPlaces();
  return backend;
};

/** The places this window asked the others for, in order: each page by
 * the windows' name for it (`locationKey`), and what is to open there. */
export const askedOfTheOther = (): (
  | string
  | { page: string; opens: PlaceOpens }
)[] =>
  callsOf("showPlace").map(([place]) =>
    place.kind !== "named"
      ? place.value
      : place.value.opens === null
        ? place.value.page
        : { page: place.value.page, opens: place.value.opens },
  );
