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
import { serverIsSet } from "@/lib/serverIsSet";
import type { TableModel } from "@/components/shared/modelTable/context";
import {
  isLegacyModel,
  toTableModel,
} from "@/components/shared/modelTable/tableModel";
import { suggestedLanguages } from "@/lib/utils/languageSuggestions";
// DanyWhere (strand E2): on a page of the defaults or of a profile, the
// model chosen there, not the one in use.
import type { Scope } from "@/lib/profileScope";
import { useSettingsScope } from "@/components/settings/profiles/scope/SettingsScope";
import { writeValue } from "@/components/settings/profiles/scope/profileWriter";

/** The model the page shows as chosen: its scope's, or the one in use. */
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
  /** On disk: the one in use first, then best fit; custom and old last. */
  yours: Entry[];
  /** Curated, not on disk, hearing all your languages: the picks first. */
  fits: Entry[];
  /** Curated, not on disk, missing one of your languages. */
  partial: Entry[];
  /** Not curated, not on disk: only found by searching. */
  untested: Entry[];
}

const KIND_ORDER = { curated: 0, catalog: 0, custom: 1, legacy: 2 } as const;

/** Every model on the page, graded for `spoken_languages`, in sections. */
export const useModelEntries = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const spoken = getSetting("spoken_languages");
  const langs = spoken?.length ? spoken : suggestedLanguages();
  const { groups, grading } = useModelCatalog(langs);
  const infos = useModelStore((s) => s.models);
  const current = useChosenModel();

  const entries = useMemo(
    () =>
      infos
        // Old .bin downloads only while they're still on disk.
        .filter((info) => !isLegacyModel(info) || info.is_downloaded)
        .map((info) => toTableModel(info, t)),
    [infos, t],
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
    const yours = entries
      .filter(onDisk)
      .sort(
        (a, b) =>
          Number(b.id === current) - Number(a.id === current) ||
          KIND_ORDER[a.kind] - KIND_ORDER[b.kind] ||
          byFit(a, b),
      );
    const rest = entries.filter((e) => !onDisk(e));
    const curated = rest.filter((e) => e.kind === "curated").sort(byFit);
    return {
      yours,
      fits: curated.filter((e) => !facts.missing(e.model).length),
      partial: curated.filter((e) => facts.missing(e.model).length > 0),
      untested: rest.filter((e) => e.kind !== "curated").sort(byFit),
    };
  }, [entries, infos, current, facts]);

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
 * DanyWhere: "server" is the chosen model without files here while a
 * server is set, which dictates through the server. */
export type Place =
  | "active"
  | "loading"
  | "ready"
  | "downloading"
  | "checking"
  | "server"
  | "remote";

export const usePlace = (id: string): Place => {
  const switching = usePageState((s) => s.switching === id);
  const state = useModelStore((s) => downloadStateOf(s, id).state);
  const current = useChosenModel() === id;
  const { getSetting } = useSettings();
  const server = serverIsSet({
    server_kind: getSetting("server_kind"),
    server_enabled: getSetting("server_enabled"),
    server_address: getSetting("server_address"),
    sharplight_address: getSetting("sharplight_address"),
  });
  if (switching) return "loading";
  if (state === "checking" || state === "downloading") return state;
  // A stale selection must never make a missing model look in use. DanyWhere:
  // unless a server is set, through which the chosen model dictates without
  // files here (branch feat/dictate-without-local-model).
  if (state !== "ready") return current && server ? "server" : "remote";
  return current ? "active" : "ready";
};

export const useIsTarget = (id: string) => usePageState((s) => s.target === id);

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

/** Use a model, downloading it first if needed. The last one pressed wins.
 * DanyWhere: `scope` is the page's (the defaults or a profile). */
export const pickModel = (id: string, scope: Scope | null = null) => {
  const store = useModelStore.getState();
  if (isOnDisk(id)) {
    void select(id, scope);
    return;
  }
  // Locked: download it, but don't promise to switch to it.
  if (!areModelsLocked()) usePageState.setState({ target: id });
  const done =
    id in store.downloadingModels
      ? whenDownloadEnds(id)
      : store.downloadModel(id);
  void done.then((ok) => {
    if (ok && usePageState.getState().target === id) void select(id, scope);
  });
};

export const cancelDownload = (id: string) => {
  if (usePageState.getState().target === id)
    usePageState.setState({ target: null });
  void useModelStore.getState().cancelDownload(id);
};
