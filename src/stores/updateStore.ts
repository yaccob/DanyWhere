// DanyWhere: a newer version as the window meets it: the footer's look
// finds it (`UpdateChecker`), the rules of the core say what it is to the
// person (`get_update_offer`), the bar at the top of the page announces it
// once the backend's announcer says so (`UpdateAnnounced`), the view shows
// what is new before the install, opened also by the notification and the
// tray (`UpdateNewsAsked`), and its button asks the backend to install
// (`install.ts`), whose state it follows (`UpdateLoadChanged`).
import { create } from "zustand";
import { getVersion } from "@tauri-apps/api/app";
import { arch, platform } from "@tauri-apps/plugin-os";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  commands,
  events,
  type NotesFailure,
  type UpdateChoice,
  type UpdateNotesShown,
  type UpdateOffer,
  type UpdateLoad,
  type UpdateWay,
} from "@/bindings";
import {
  backendInstaller,
  meaningOf,
  versionUnderWay,
  type InstallState,
  type UpdateInstaller,
} from "@/components/update-checker/install";
import { resolvePortableInstallerUrl } from "@/components/update-checker/portableInstaller";
import {
  describeUpdateFailure,
  failureReasonKey,
  installFailure,
} from "@/components/update-checker/updateFailure";
import i18n from "i18next";
import { notify, useNoticeStore } from "@/stores/noticeStore";

// A failed install stays in the footer under this key until the next try
// (`notify`), where the view was closed meanwhile.
const INSTALL_FAILED_KEY = "update-install-failed";

const clearLocal = (key: string) => useNoticeStore.getState().clearLocal(key);

/** The version `latest.json` named, newer than the installed one. */
export interface FoundUpdate {
  version: string;
  /** `Update.rawJson`: where the portable copy's installer is. */
  rawJson: Record<string, unknown> | undefined;
}

/** The notes of the view, as far as they are known. */
export type NotesState =
  | { kind: "none" }
  | { kind: "loading"; version: string }
  | { kind: "shown"; version: string; shown: UpdateNotesShown }
  | { kind: "failed"; version: string; failure: NotesFailure };

export type { InstallState };

interface UpdateStore {
  installed: string | null;
  found: FoundUpdate | null;
  offer: UpdateOffer | null;
  way: UpdateWay | null;
  /** The bar shows this version, from its announcement until a choice. */
  barVersion: string | null;
  viewOpen: boolean;
  notes: NotesState;
  install: InstallState;
  /** The backend's state as last told. */
  load: UpdateLoad;
  /** A newer version came out while the view showed an older one. */
  newerCame: string | null;
  installer: UpdateInstaller;

  /** The footer's look found `found`, or nothing newer. */
  setFound: (found: FoundUpdate | null) => Promise<void>;
  /** Asks the rules again what the found version is to the person. */
  refreshOffer: () => Promise<void>;
  /** The backend announced `version` (`UpdateAnnounced`): the bar shows it
   * until a choice. */
  announced: (version: string) => Promise<void>;
  /** The backend's loading and installing changed. */
  loadChanged: (load: UpdateLoad) => Promise<void>;
  /** Follows the backend: its state now and each change, the
   * announcements and the asks for the news. Gives the function that
   * stops following. */
  follow: () => () => void;
  openView: () => void;
  /** The tray's line or the notification asked for `version`'s news. */
  openFor: (version: string) => Promise<void>;
  /** The view or the bar closed without a choice of its own: "Later". */
  closeView: () => Promise<void>;
  choose: (choice: UpdateChoice) => Promise<void>;
  loadNotes: (language: string) => Promise<void>;
  /** Loads the version found, where it isn't here yet, and installs it as
   * soon as no dictation runs; DanyWhere starts again then. */
  startInstall: () => Promise<void>;
  /** Loads the version found, where it isn't here yet, and installs it when
   * DanyWhere quits. */
  atNextStart: () => Promise<void>;
  /** The portable copy's button: the installer of DanyWhere's own
   * releases, or the releases page. */
  downloadInstaller: () => Promise<void>;
}

const installedVersion = async (): Promise<string | null> => {
  try {
    return await getVersion();
  } catch {
    return null;
  }
};

export const useUpdateStore = create<UpdateStore>()((set, get) => ({
  installed: null,
  found: null,
  offer: null,
  way: null,
  barVersion: null,
  viewOpen: false,
  notes: { kind: "none" },
  install: { kind: "idle" },
  load: { state: "idle" },
  newerCame: null,
  installer: backendInstaller,

  setFound: async (asked) => {
    // A version the backend keeps (loaded, for the Quit too, or under way)
    // stays the one the view speaks of, whatever a look found or forgot;
    // one whose loading failed is kept no more, so a withdrawn one goes.
    const load = get().load;
    const kept = load.state === "failed" ? null : meaningOf(load, null).version;
    const found =
      asked ?? (kept ? { version: kept, rawJson: undefined } : null);
    const before = get().found;
    if (before?.version !== found?.version) {
      set({
        found,
        offer: null,
        barVersion: null,
        notes: { kind: "none" },
      });
    } else {
      set({ found });
    }
    if (!found) {
      set({ viewOpen: false });
      return;
    }
    if (get().installed === null) set({ installed: await installedVersion() });
    if (get().way === null) {
      try {
        set({ way: await commands.getUpdateWay() });
      } catch (error) {
        console.error("Failed to read how updates reach this copy:", error);
      }
    }
    await get().refreshOffer();
  },

  refreshOffer: async () => {
    const found = get().found;
    if (!found) return;
    let offer: UpdateOffer | null = null;
    try {
      offer = await commands.getUpdateOffer(found.version);
    } catch (error) {
      console.error("Failed to ask what the update is:", error);
      return;
    }
    if (get().found?.version !== found.version) return;
    set({ offer });
  },

  announced: async (version) => {
    // A window loaded again meanwhile has no look of its own yet.
    if (get().found?.version !== version) {
      await get().setFound({ version, rawJson: get().found?.rawJson });
    }
    set({ barVersion: version });
  },

  loadChanged: async (load) => {
    const before = get().load;
    const meaning = meaningOf(load, before);
    set({ load, install: meaning.install });
    if (meaning.newer) {
      const found = get().found;
      set({ newerCame: meaning.newer });
      await get().setFound({
        version: meaning.newer,
        rawJson: found?.rawJson,
      });
      set({ viewOpen: true });
      return;
    }
    if (meaning.gone) {
      await get().setFound(null);
      return;
    }
    // A version the backend keeps from before (loaded for the Quit at an
    // earlier run) is the one the view speaks of.
    if (meaning.version && !get().found) {
      await get().setFound({ version: meaning.version, rawJson: undefined });
    }
    const failure =
      load.state === "failed"
        ? installFailure(load.reason, load.detail)
        : load.state === "loaded" && load.failed_before
          ? installFailure(load.failed_before, "")
          : null;
    const toldBefore =
      before.state === "loaded" &&
      load.state === "loaded" &&
      before.failed_before === load.failed_before;
    if (failure && !toldBefore) {
      console.error("Failed to install update:", failure.raw);
      // The view says it itself while open; else the footer keeps it until
      // the next try.
      if (!get().viewOpen) {
        notify({
          cause: "person",
          title: i18n.t("footer.updateInstallFailed"),
          detail: i18n.t(failureReasonKey(failure.reason), {
            error: failure.raw,
          }),
          key: INSTALL_FAILED_KEY,
        });
      }
    }
  },

  follow: () => {
    const stops: Promise<() => void>[] = [];
    let alive = true;
    const { installer } = get();
    stops.push(
      installer.follow((load) => {
        if (alive) void get().loadChanged(load);
      }),
    );
    installer
      .now()
      .then((load) => {
        if (alive) void get().loadChanged(load);
      })
      .catch((error) =>
        console.error("Failed to ask how far the update is:", error),
      );
    stops.push(
      events.updateAnnounced.listen((event) => {
        if (alive) void get().announced(event.payload.version);
      }),
    );
    stops.push(
      events.updateNewsAsked.listen((event) => {
        if (alive) void get().openFor(event.payload.version);
      }),
    );
    return () => {
      alive = false;
      for (const stop of stops) void stop.then((fn) => fn());
    };
  },

  openView: () => {
    if (!get().found) return;
    set({ viewOpen: true });
  },

  openFor: async (version) => {
    if (get().found?.version !== version) {
      await get().setFound({ version, rawJson: get().found?.rawJson });
    }
    get().openView();
  },

  closeView: async () => {
    const { found, install, viewOpen } = get();
    set({ viewOpen: false });
    // Closed while it loads, waits or installs: nothing was chosen, it
    // goes on. A version newer than the one that waits is put off.
    if (
      !viewOpen ||
      install.kind === "loading" ||
      install.kind === "waiting_for_dictation" ||
      install.kind === "installing" ||
      (install.kind === "at_quit" && install.version === found?.version)
    )
      return;
    await get().choose("later");
  },

  choose: async (choice) => {
    const found = get().found;
    if (!found) return;
    set({ barVersion: null, viewOpen: false });
    const stored = await commands.chooseForUpdate(found.version, choice);
    if (stored.status === "error") {
      console.error("Failed to store the choice for the update:", stored.error);
    }
    await get().refreshOffer();
  },

  loadNotes: async (language) => {
    const found = get().found;
    if (!found) return;
    const now = get().notes;
    if (
      (now.kind === "loading" || now.kind === "shown") &&
      now.version === found.version
    ) {
      return;
    }
    set({ notes: { kind: "loading", version: found.version } });
    const answer = await commands.getUpdateNotesShown(found.version, language);
    if (get().found?.version !== found.version) return;
    if (answer.status === "ok") {
      set({
        notes: { kind: "shown", version: found.version, shown: answer.data },
      });
    } else {
      set({
        notes: {
          kind: "failed",
          version: found.version,
          failure: answer.error,
        },
      });
    }
  },

  startInstall: async () => {
    const { found, install, installer } = get();
    if (!found) return;
    if (
      (install.kind === "loading" && install.when === "after_dictation") ||
      install.kind === "waiting_for_dictation" ||
      install.kind === "installing"
    )
      return;
    clearLocal(INSTALL_FAILED_KEY);
    set({ newerCame: null });
    // A package of this version loaded for the Quit is installed now,
    // without the net; one of an older version gives way to it. One that
    // loads goes on, also where a newer one was found meanwhile.
    try {
      await installer.begin(
        "after_dictation",
        versionUnderWay(get().load) ?? found.version,
      );
    } catch (error) {
      const failure = describeUpdateFailure(error);
      console.error("Failed to install update:", failure.raw);
      set({ install: { kind: "failed", failure } });
    }
  },

  atNextStart: async () => {
    const { found, install, installer } = get();
    if (!found || install.kind === "installing") return;
    clearLocal(INSTALL_FAILED_KEY);
    set({ newerCame: null });
    // Loaded already, there is nothing more to see; else the view shows
    // how far the loading is, or why it failed.
    if (install.kind === "waiting_for_dictation") set({ viewOpen: false });
    const chosen = versionUnderWay(get().load) ?? found.version;
    try {
      await installer.begin("at_quit", chosen);
    } catch (error) {
      const failure = describeUpdateFailure(error);
      console.error("Failed to keep the update for the quit:", failure.raw);
      set({ install: { kind: "failed", failure }, viewOpen: true });
      return;
    }
    // A newer one found while this one loads isn't decided on.
    if (chosen !== found.version) return;
    // Decided: the bar goes, and nothing announces this version by itself
    // any more, as after "Later". The dot and the footer's word stay.
    set({ barVersion: null });
    const stored = await commands.chooseForUpdate(found.version, "later");
    if (stored.status === "error") {
      console.error("Failed to store the choice for the update:", stored.error);
    }
    await get().refreshOffer();
  },

  downloadInstaller: async () => {
    const found = get().found;
    if (!found) return;
    const installer = resolvePortableInstallerUrl(
      found.rawJson,
      platform(),
      arch(),
    );
    if (installer.notOurs) void commands.reportUpdateAddressNotOurs();
    try {
      await openUrl(installer.url);
    } catch (error) {
      console.error("Failed to open the installer's address:", error);
    }
    set({ viewOpen: false });
  },
}));
