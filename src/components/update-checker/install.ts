// DanyWhere: the one way the window installs an update. The backend loads
// and installs (`danywhere_core::updates::install`, `app_ports::update_install`):
// loading goes on while one dictates, installing and the restart wait for
// the dictation's end, "Install at the next start" keeps the package for the
// Quit, and one at a time, whoever asks (the view, the footer, the menu).
// The window only asks and follows how far it is, which it may ask at any
// time, so a window opened again finds the loading where it is.
import {
  commands,
  events,
  type InstallFailure,
  type InstallWhen,
  type UpdateLoad,
} from "@/bindings";
import { installFailure, type UpdateFailure } from "./updateFailure";

/** The state of the view's button and the footer's word. */
export type InstallState =
  | { kind: "idle" }
  /** It looks once more or the package comes in; `percent` where the
   * server said its size, `when` it is installed then. */
  | { kind: "loading"; percent: number | null; when: InstallWhen }
  /** Loaded; it waits for the dictation at work to end. */
  | { kind: "waiting_for_dictation" }
  /** The files take the old one's place; then DanyWhere starts again, or,
   * `at_quit`, ends. */
  | { kind: "installing"; when: InstallWhen }
  /** `version` is loaded and installed when DanyWhere quits, also where a
   * look found a newer one meanwhile; `failedBefore`: why the last try, at
   * a Quit or a start, didn't install it. */
  | { kind: "at_quit"; version: string; failedBefore: InstallFailure | null }
  | { kind: "failed"; failure: UpdateFailure };

/** What a change of the backend's state means to the window. */
export interface LoadMeaning {
  install: InstallState;
  /** The version the backend works on, where it says one. */
  version: string | null;
  /** A newer version than the one read came out: nothing was loaded. */
  newer: string | null;
  /** The look found no update any more (it was withdrawn). */
  gone: boolean;
}

/** `load`, the backend's state after `before`, as the window shows it. */
export const meaningOf = (
  load: UpdateLoad,
  before: UpdateLoad | null,
): LoadMeaning => {
  const plain = { version: null, newer: null, gone: false };
  switch (load.state) {
    case "idle":
      // Idle right after a look: the look found nothing newer.
      return {
        ...plain,
        install: { kind: "idle" },
        gone: before?.state === "looking",
      };
    case "looking":
      return {
        ...plain,
        install: { kind: "loading", percent: null, when: load.when },
      };
    case "loading":
      return {
        ...plain,
        version: load.version,
        install: { kind: "loading", percent: load.percent, when: load.when },
      };
    case "loaded":
      return {
        ...plain,
        version: load.version,
        install:
          load.when === "at_quit"
            ? {
                kind: "at_quit",
                version: load.version,
                failedBefore: load.failed_before,
              }
            : { kind: "loading", percent: 100, when: load.when },
      };
    case "waiting_for_dictation":
      return {
        ...plain,
        version: load.version,
        install: load.installed
          ? { kind: "installing", when: "after_dictation" }
          : { kind: "waiting_for_dictation" },
      };
    case "installing":
    case "restarting":
      return {
        ...plain,
        version: load.version,
        install: { kind: "installing", when: load.when },
      };
    case "newer_than_shown":
      return { ...plain, install: { kind: "idle" }, newer: load.found };
    case "failed":
      return {
        ...plain,
        version: load.version,
        install: {
          kind: "failed",
          failure: installFailure(load.reason, load.detail),
        },
      };
  }
};

/** The version the backend loads, keeps for a dictation's end or installs
 * now, where a look may have found a newer one meanwhile; `null` where none
 * is under way. */
export const versionUnderWay = (load: UpdateLoad): string | null =>
  load.state === "loading" ||
  load.state === "waiting_for_dictation" ||
  load.state === "installing" ||
  load.state === "restarting" ||
  (load.state === "loaded" && load.when === "after_dictation")
    ? load.version
    : null;

export interface UpdateInstaller {
  /** Loads `shown`, the version whose notes the person read, and installs
   * it `when`. Throws where the backend refused (this copy doesn't install
   * itself). */
  begin: (when: InstallWhen, shown: string | null) => Promise<void>;
  /** How far it is now. */
  now: () => Promise<UpdateLoad>;
  /** Hears each change; gives the function that stops hearing. */
  follow: (heard: (load: UpdateLoad) => void) => Promise<() => void>;
}

/** The backend's installer. */
export const backendInstaller: UpdateInstaller = {
  begin: async (when, shown) => {
    const result = await commands.loadUpdate(when, shown);
    if (result.status === "error") throw new Error(result.error);
  },
  now: async () => (await commands.getUpdateLoad()) ?? { state: "idle" },
  follow: (heard) =>
    events.updateLoadChanged.listen((event) => {
      if (event.payload) heard(event.payload);
    }),
};
