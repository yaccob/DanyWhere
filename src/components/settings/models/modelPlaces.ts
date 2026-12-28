/**
 * DanyWhere: what the page Models knows of where its models run (the
 * user's choice of 2026-12-16, proposal A): the footer's line for the
 * page's settings, the server in use with the models it writes text with
 * now, and why this computer transcribes (`get_model_places`,
 * `danywhere_core::model_places`). The page asks for it with the settings
 * it shows (the defaults or a profile), again at each stored change and at
 * each `DictationPlaceChanged`, which a change of the server's offer
 * brings too; its lines read it here.
 */
import { useEffect, useRef } from "react";
import { create } from "zustand";
import { commands, type DictationPlace, type ModelPlaces } from "@/bindings";
import { useAskedScope } from "@/hooks/useAskedScope";
import { useSettings } from "@/hooks/useSettings";
import { useSettingsStore } from "@/stores/settingsStore";
import { useModelStore } from "@/stores/modelStore";
import { useLookAtServer } from "@/lib/serverLook";
import { modelOf, staysHere } from "@/lib/modelChoice";

interface PlacesState {
  /** The backend's answer; `null` until it came. */
  places: ModelPlaces | null;
  /** The chosen model the places were asked for, so the card's name
   * changes together with its line and reason. */
  chosen: string;
  /** Speech models run on this computer (`speech_here`); a computer that
   * runs none keeps the ones here only to delete them. */
  runsHere: boolean;
}

export const useModelPlaces = create<PlacesState>(() => ({
  places: null,
  chosen: "",
  runsHere: true,
}));

/** Asks for the places while the page shows, and whenever they may have
 * changed; `runsHere` is what the page knows of this computer. */
export const useFollowModelPlaces = (runsHere: boolean, chosen: string) => {
  const { scope, settings, placeChanged } = useAskedScope();
  const scopeKey =
    scope.kind === "profile" ? `profile:${scope.id}` : "defaults";
  const models = useModelStore((s) => s.models);
  // The ids of the server's models the app's list was reloaded for, so a
  // model the backend just listed (`know_for_server`) shows, once.
  const reloadedFor = useRef("");
  // It looks at the server as the page Server does, so a server gone or
  // back while the page is open shows (`DictationPlaceChanged`).
  useLookAtServer();

  useEffect(() => {
    useModelPlaces.setState({ runsHere });
  }, [runsHere]);

  useEffect(() => {
    let current = true;
    Promise.resolve()
      .then(() => commands.getModelPlaces(scope))
      .then((places) => {
        if (!current || !places) return;
        useModelPlaces.setState({ places, chosen });
        const ids = places.server?.models ?? [];
        const known = new Set(useModelStore.getState().models.map((m) => m.id));
        const missing = ids.filter((id) => !known.has(id)).join("\n");
        if (missing && missing !== reloadedFor.current) {
          reloadedFor.current = missing;
          void useModelStore.getState().loadModels();
        }
      })
      // Without an answer the page stays as it was.
      .catch(() => {});
    return () => {
      current = false;
    };
    // `scope` is a new object at each render of a page without its own
    // scope; its key says all.
  }, [scopeKey, settings, placeChanged, models, chosen]);
};

/** Whether a dictation with the chosen model goes nowhere now: the card
 * and its line say "Chosen", not "In use". `null` while the first
 * connection is made: see [`useWorksNow`]. */
export const nothingWorks = (place: DictationPlace | null): boolean =>
  !!place &&
  (place.kind === "waits_in_history" ||
    place.kind === "server_does_not_offer_no_files" ||
    place.kind === "no_server_no_files" ||
    place.kind === "no_server_does_not_run_here");

/** Whether the page's model is the one a dictation would transcribe
 * with now: the model of the settings in use (the profile in use, or the
 * defaults), whichever page shows it. Without the settings yet, it counts
 * as that model. */
export const isModelInUse = (
  pageModel: string | undefined,
  modelInUse: string | undefined,
): boolean =>
  pageModel === undefined ||
  modelInUse === undefined ||
  pageModel === modelInUse;

/** Whether the card and the chosen model's line say "In use" rather than
 * "Chosen": the one place both ask. A dictation with the chosen model
 * works now, and (our assumption A217, not the user's words) the page's
 * model is the one a dictation would transcribe with now; to take A217
 * back, drop that condition here. While the first connection is made, a
 * model whose files are here works on this computer. */
export const useWorksNow = (): boolean => {
  const places = useModelPlaces((s) => s.places);
  const chosen = useModelPlaces((s) => s.chosen);
  const runsHere = useModelPlaces((s) => s.runsHere);
  const filesHere = useModelStore(
    (s) => !!s.models.find((m) => m.id === modelOf(chosen))?.is_downloaded,
  );
  // The page's settings (its scope's) and the flat ones, which are those
  // in use; both of the same moment.
  const pageModel = useSettings().settings?.selected_model;
  const modelInUse = useSettingsStore((s) => s.settings?.selected_model);
  // A217: "In use" only for the model a dictation would take now.
  if (!isModelInUse(pageModel, modelInUse)) return false;
  if (!places?.place) return !!chosen && runsHere && filesHere;
  return !nothingWorks(places.place);
};

/**
 * The models the server's group shows, by their ids, in the server's
 * order with the chosen one first: those the server writes text with now;
 * while nobody knows that (no session), only the model chosen for the
 * server, so that the choice stays where it was made while the server is
 * away. Signed out, a model whose files are here and can run (`runsHere`)
 * stands with this computer, which then writes. A model chosen for this
 * computer (`staysHere`) never stands with the server for being chosen.
 * `null` without a server in use.
 */
export const serverIds = (
  places: ModelPlaces | null,
  chosen: string,
  onDisk: (id: string) => boolean,
  runsHere: boolean,
): string[] | null => {
  const server = places?.server;
  if (!server) return null;
  const here = runsHere && onDisk(chosen) && server.down === "not_signed_in";
  const alone = chosen && !staysHere(chosen) && !here ? [chosen] : [];
  const ids = server.models ?? alone;
  return ids.includes(chosen)
    ? [chosen, ...ids.filter((id) => id !== chosen)]
    : ids;
};
