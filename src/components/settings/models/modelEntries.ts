/** Models page data: the app's model list joined to the catalog by repo. */
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { create } from "zustand";
import { useModelStore } from "@/stores/modelStore";
import { areModelsLocked } from "@/stores/transcriptionJobsStore";
import { useSettings } from "@/hooks/useSettings";
import { useModelCatalog } from "@/hooks/useModelCatalog";
import { averageError, type Grading } from "@/lib/models/grading";
import { downloadStateOf } from "@/lib/models/downloadState";
import { serverIds, useModelPlaces } from "./modelPlaces";
import { chosenHere, modelOf, staysHere } from "@/lib/modelChoice";
import type { TableModel } from "@/components/shared/modelTable/context";
import { toTableModel } from "@/components/shared/modelTable/tableModel";
import { suggestedLanguages } from "@/lib/utils/languageSuggestions";
// DanyWhere (strand E2): on a page of the defaults or of a profile, the
// model chosen there, not the one in use.
import type { Scope } from "@/lib/profileScope";
import { useSettingsScope } from "@/components/settings/profiles/scope/SettingsScope";
import { writeValue } from "@/components/settings/profiles/scope/profileWriter";

/** The choice the page shows, the model with its place
 * (`lib/modelChoice`): its scope's, or the one in use. */
export const useChosenModel = (): string => {
  const scope = useSettingsScope();
  const { getSetting } = useSettings();
  const inUse = useModelStore((s) => s.currentModel);
  return scope ? (getSetting("selected_model") ?? "") : inUse;
};

/** A model on the page: the table's own shape. */
export type Entry = TableModel;

/** The table's grading, and where each model ranks for your languages. */
export type Facts = Grading & {
  /** Lower is a better fit; the uncurated after every curated model. */
  rankOf: (e: Entry) => number;
};

export interface Lists {
  /** DanyWhere: on the server in use, the chosen one first, then in the
   * server's order (`modelPlaces.serverIds`), files here or not; `null`
   * without a server in use. */
  server: Entry[] | null;
  /** On disk, also where the server offers the same model: that one stands
   * in both groups, since the place belongs to the choice (680 a). The
   * chosen one first, also without its files, then best fit; custom and old
   * last. Where no speech model runs here, only what the server hasn't. */
  yours: Entry[];
  /** Curated, not on disk, hearing all your languages: the picks first. */
  fits: Entry[];
  /** Curated, not on disk, missing one of your languages. */
  partial: Entry[];
  /** Not curated, not on disk: only found by searching. */
  untested: Entry[];
}

const KIND_ORDER = { curated: 0, catalog: 0, custom: 1 } as const;

/** Every model on the page, graded for `spoken_languages`, in sections. */
export const useModelEntries = () => {
  const { t, i18n } = useTranslation();
  const { getSetting } = useSettings();
  const spoken = getSetting("spoken_languages");
  const langs = spoken?.length ? spoken : suggestedLanguages();
  const { groups, grading } = useModelCatalog(langs);
  const infos = useModelStore((s) => s.models);
  const downloading = useModelStore((s) => s.downloadingModels);
  const verifying = useModelStore((s) => s.verifyingModels);
  const current = useChosenModel();
  const places = useModelPlaces((s) => s.places);
  const runsHere = useModelPlaces((s) => s.runsHere);

  const entries = useMemo(
    () => infos.map((info) => toTableModel(info, t, i18n.language)),
    [infos, t, i18n.language],
  );

  const facts = useMemo((): Facts => {
    const rank = new Map(
      [...groups.picks, ...groups.others, ...groups.partial].map((r, i) => [
        r.model.id,
        i,
      ]),
    );
    return {
      ...grading,
      rankOf: (e) => {
        const r = e.model && rank.get(e.model.id);
        if (r != null) return r;
        if (!e.model) return 10_000;
        return (
          1000 +
          grading.missing(e.model).length * 100 +
          (averageError(e.model, grading.langs) ?? 99)
        );
      },
    };
  }, [groups, grading]);

  const lists = useMemo((): Lists => {
    const infoById = new Map(infos.map((i) => [i.id, i]));
    // A download stays where it was pressed until it's done.
    const onDisk = (e: Entry) => !!infoById.get(e.id)?.is_downloaded;
    const byFit = (a: Entry, b: Entry) => facts.rankOf(a) - facts.rankOf(b);
    const inFlight = (id: string) => id in downloading || id in verifying;
    // DanyWhere: the server's models stand with the server, files here or
    // not (proposal A).
    const ids = serverIds(
      places,
      current,
      (id) => !!infoById.get(id)?.is_downloaded,
      runsHere,
    );
    const byId = new Map(entries.map((e) => [e.id, e]));
    const server = ids
      ? ids.flatMap((id) => {
          const entry = byId.get(id);
          return entry ? [entry] : [];
        })
      : null;
    const onServer = new Set(ids ?? []);
    const chosen = modelOf(current);
    const inYours = (e: Entry) =>
      runsHere
        ? onDisk(e) || (staysHere(current) && e.id === chosen)
        : onDisk(e) && !onServer.has(e.id);
    const yours = entries
      .filter(inYours)
      .sort(
        (a, b) =>
          Number(b.id === chosen) - Number(a.id === chosen) ||
          KIND_ORDER[a.kind] - KIND_ORDER[b.kind] ||
          byFit(a, b),
      );
    // A model the app lists only for a server is never one to download,
    // except while its files come down: what loads stays in sight.
    const serverOnly = new Set(places?.server_only ?? []);
    const rest = entries.filter(
      (e) =>
        !inYours(e) &&
        !onDisk(e) &&
        !onServer.has(e.id) &&
        (!serverOnly.has(e.id) || inFlight(e.id)),
    );
    const curated = rest.filter((e) => e.kind === "curated").sort(byFit);
    return {
      server,
      yours,
      fits: curated.filter((e) => !facts.missing(e.model).length),
      partial: curated.filter((e) => facts.missing(e.model).length > 0),
      untested: rest.filter((e) => e.kind !== "curated").sort(byFit),
    };
  }, [
    entries,
    infos,
    current,
    facts,
    places,
    runsHere,
    downloading,
    verifying,
  ]);

  return { facts, lists };
};

/* ---------------- where a model is, and what pressing it does ---------------- */

interface PageState {
  /** Loading into memory after it was picked. */
  switching: string | null;
  /** A download that becomes the model in use when it's done. */
  target: string | null;
}

const usePageState = create<PageState>(() => ({
  switching: null,
  target: null,
}));

/** Where a model is: in use, on disk, on its way, or only in the catalog.
 * DanyWhere: "server" is the chosen model of the server's group,
 * "server_offered" another one of it, its files here or not: the same model
 * on this computer has a line of its own;
 * "missing" the chosen model without files that no server takes now;
 * "stranded" a model here on a computer that runs no speech models, which
 * can only be deleted. */
export type Place =
  | "active"
  | "loading"
  | "ready"
  | "downloading"
  | "checking"
  | "server"
  | "server_offered"
  | "missing"
  | "stranded"
  | "remote";

/** Whether the model `id` stands in the server's group. */
export const useOnServer = (id: string): boolean => {
  const places = useModelPlaces((s) => s.places);
  const chosen = useChosenModel();
  const models = useModelStore((s) => s.models);
  const runsHere = useModelPlaces((s) => s.runsHere);
  const onDisk = (other: string) =>
    !!models.find((m) => m.id === other)?.is_downloaded;
  return !!serverIds(places, chosen, onDisk, runsHere)?.includes(id);
};

/** Whether the line of the model `id` is the chosen one: `here`, the line
 * of this computer, else the server's. A choice without a place is the
 * server's where the server has a line for it. */
export const useIsChosen = (id: string, here: boolean): boolean => {
  const choice = useChosenModel();
  const onServer = useOnServer(id);
  if (modelOf(choice) !== id) return false;
  if (staysHere(choice)) return here;
  return here ? !onServer : true;
};

/** Where the line of the model `id` stands, `here` on this computer or with
 * the server. */
export const usePlace = (id: string, here: boolean): Place => {
  const choice = here ? chosenHere(id) : id;
  const switching = usePageState(
    (s) => s.switching === choice || (here && s.switching === id),
  );
  const state = useModelStore((s) => downloadStateOf(s, id).state);
  const current = useIsChosen(id, here);
  const onServer = useOnServer(id);
  const runsHere = useModelPlaces((s) => s.runsHere);
  if (switching) return "loading";
  if (state === "checking" || state === "downloading") return state;
  if (onServer && !here) return current ? "server" : "server_offered";
  if (state === "ready") {
    if (!runsHere) return "stranded";
    return current ? "active" : "ready";
  }
  // A stale selection must never make a missing model look in use; the
  // line says "Chosen" where nothing transcribes with it.
  return current ? "missing" : "remote";
};
export const useIsTarget = (id: string) => usePageState((s) => s.target === id);

/** Chooses `id` in `scope`, a model of the server in use, without
 * downloading anything. */
export const chooseModel = (id: string, scope: Scope | null) =>
  void select(id, scope);

const select = async (id: string, scope: Scope | null) => {
  // A file is transcribing, so the model in use can't change.
  if (areModelsLocked()) {
    usePageState.setState({ target: null });
    return;
  }
  usePageState.setState({ switching: id, target: null });
  try {
    // DanyWhere: the model of the page's scope; the backend loads it when
    // that scope is in use.
    if (scope) {
      await writeValue(scope, "selected_model", id);
      await useModelStore.getState().loadCurrentModel();
    } else {
      await useModelStore.getState().selectModel(id);
    }
  } finally {
    if (usePageState.getState().switching === id)
      usePageState.setState({ switching: null });
  }
};

const isOnDisk = (id: string) =>
  !!useModelStore.getState().models.find((m) => m.id === id)?.is_downloaded;

/** Waits for a download started elsewhere; resolves to whether it's on disk. */
const whenDownloadEnds = (id: string) =>
  new Promise<boolean>((resolve) => {
    const unsubscribe = useModelStore.subscribe(
      (s) => id in s.downloadingModels || id in s.verifyingModels,
      async (inFlight) => {
        if (inFlight) return;
        unsubscribe();
        // The flag clears before the list reloads, so reload it first.
        await useModelStore.getState().loadModels();
        resolve(isOnDisk(id));
      },
    );
  });

/** Use the model `id`, downloading it first if needed. The last one pressed
 * wins. DanyWhere: `choice` is what is stored, the model with its place
 * (`lib/modelChoice`), `scope` the page's (the defaults or a profile). */
export const pickModel = (
  id: string,
  choice: string,
  scope: Scope | null = null,
) => {
  const store = useModelStore.getState();
  if (isOnDisk(id)) {
    void select(choice, scope);
    return;
  }
  // Locked: download it, but don't promise to switch to it.
  if (!areModelsLocked()) usePageState.setState({ target: id });
  const done =
    id in store.downloadingModels
      ? whenDownloadEnds(id)
      : store.downloadModel(id);
  void done.then((ok) => {
    if (ok && usePageState.getState().target === id) void select(choice, scope);
  });
};

export const cancelDownload = (id: string) => {
  if (usePageState.getState().target === id)
    usePageState.setState({ target: null });
  void useModelStore.getState().cancelDownload(id);
};
