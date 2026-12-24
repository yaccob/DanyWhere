import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import "./App.css";
import SecureInputWarning from "./components/SecureInputWarning";
import { SettingsPage } from "./components/SettingsPage";
import { Sidebar } from "./components/Sidebar";
import { NoticePanel } from "./components/notices/NoticePanel";
import { WordListUndoNotices } from "./components/settings/WordListUndoNotices";
import { WorkflowGuard } from "./components/shared/WorkflowGuard";
import { useDebugShortcut } from "./hooks/useDebugShortcut";
import { useFoundSetting } from "./hooks/useFoundSetting";
import { useLanguageDirection } from "./hooks/useLanguageDirection";
import { OpenManualProvider } from "./hooks/useOpenManual";
import { useOwnSelectionNote } from "./hooks/useOwnSelectionNote";
import { useSettings } from "./hooks/useSettings";
import { useUnsavedInputNote } from "./hooks/useUnsavedInputNote";
import { useWindowKeys } from "./hooks/useWindowKeys";
import { useWindowUseNote } from "./hooks/useWindowUseNote";
import { commands, type AppSettings } from "@/bindings";
import { leaveField } from "@/lib/fieldSaves";
import {
  fillsWindow,
  locationKey,
  navContext,
  placeStillThere,
  resolveLocation,
  sameLocation,
  startLocation,
  type SettingsLocation,
} from "@/lib/navigation";
import { keepPageOfThisWindow, pageOfThisWindow } from "@/lib/shownPage";
import {
  searchSettingsHere,
  showManual,
  useNavigationRequest,
} from "@/stores/navigationRequestStore";

/** The page the window begins with: the one it showed before its page was
 * loaded anew, else its first one or the one it was open at last. */
const firstPage = (settings: AppSettings): SettingsLocation => {
  const before = pageOfThisWindow();
  return before ? placeStillThere(before, settings) : startLocation(settings);
};

/** Ctrl+F (⌘F) is this window's on every page, also where a dialog keeps the
 * cursor: never History's. */
const searchHere = (): boolean => {
  searchSettingsHere();
  return true;
};

/** DanyWhere: the settings window: the sidebar's tree and the page it leads
 * to. Made the first time somebody asks for it (`app_ports::windows`);
 * closing hides it, so it comes back with the page, the profile and the spot
 * it was left at, and with what was typed in it. */
export default function SettingsWindow() {
  const { settings, refreshAudioDevices, refreshOutputDevices } = useSettings();
  // DanyWhere: a selection here is DanyWhere's own for "Add to Text" on
  // Linux's Wayland, which names no selection's owner.
  useOwnSelectionNote();
  useWindowUseNote();
  // Text typed and not saved holds a restart into a replaced package up,
  // whichever window it is in.
  useUnsavedInputNote();
  useDebugShortcut();
  useWindowKeys(true, searchHere);
  const direction = useLanguageDirection();

  // Where the navigation is (`lib/navigation.ts`); nowhere yet until a page
  // was asked for or the settings are read, which say where to begin.
  const [asked, setLocation] = useState<SettingsLocation | null>(null);
  const location = asked ?? (settings ? firstPage(settings) : null);
  // A page or profile that went away (debug mode ended, the profile was
  // deleted) gives way to its area's first page or the overview; the state
  // follows, so it doesn't come back later.
  const shown =
    location && settings
      ? resolveLocation(location, navContext(settings))
      : null;
  const moved =
    shown !== null && (asked === null || !sameLocation(shown, asked));
  useEffect(() => {
    // A place asked for meanwhile stays.
    if (moved) setLocation((now) => (now === asked ? shown : now));
  }, [moved, asked, shown]);
  const shownKey = shown && locationKey(shown);
  useFoundSetting(shownKey);

  // The one way to another page. A field that saves as it is left is left
  // first (`lib/fieldSaves.ts`): nothing tells it once its page is gone, and
  // a page that turns to another profile keeps its fields
  // (`hooks/useDraft.ts`). The same page again leaves the cursor where it is.
  const goTo = useCallback(
    (to: SettingsLocation) => {
      const next = settings ? resolveLocation(to, navContext(settings)) : to;
      if (shownKey !== null && locationKey(next) !== shownKey) leaveField();
      setLocation(to);
    },
    [settings, shownKey],
  );
  // A place asked for from outside this page, by a notice's button or the
  // other window (stores/navigationRequestStore.ts).
  const requested = useNavigationRequest((s) => s.requested);
  useEffect(() => {
    if (
      !requested ||
      requested.kind === "history" ||
      requested.kind === "manual" ||
      requested.kind === "editor"
    )
      return;
    // A place asked for again is asked for anew.
    useNavigationRequest.getState().done();
    goTo({ ...requested });
  }, [requested, goTo]);

  // The page shown is kept for this window, should its page be loaded anew,
  // and told to the backend, which keeps it for the next start of the app
  // where that is to show the windows open last (`start_page`).
  useEffect(() => {
    if (shownKey === null) return;
    keepPageOfThisWindow(shownKey);
    commands
      .noteShownPage(shownKey)
      .catch((e) => console.warn("Failed to tell the page shown:", e));
  }, [shownKey]);
  useEffect(() => {
    void refreshAudioDevices();
    void refreshOutputDevices();
  }, [refreshAudioDevices, refreshOutputDevices]);

  const scrolls = useRef<HTMLDivElement>(null);
  // Another page begins at its top.
  useLayoutEffect(() => {
    scrolls.current?.scrollTo({ top: 0 });
  }, [shownKey]);

  return (
    <>
      {shown && (
        <div
          dir={direction}
          className="h-screen flex select-none cursor-default overflow-hidden narrow:flex-col"
        >
          <Sidebar location={shown} onNavigate={goTo} />
          {/* `relative`: a text for screen readers only (`sr-only`) is
              placed, and one below the fold would else lengthen the window,
              which then scrolls as a whole. */}
          <div
            ref={scrolls}
            data-scrolls-page=""
            className="relative min-h-0 min-w-0 flex-1 overflow-y-auto"
          >
            {/* Models fills the window: its table scrolls, not the page, but in
                one too low for that. */}
            <div
              className={`flex flex-col items-center p-4 gap-4 ${fillsWindow(shown) ? "h-full low:h-auto" : ""}`}
            >
              <OpenManualProvider value={showManual}>
                <SecureInputWarning />
              </OpenManualProvider>
              <SettingsPage location={shown} onNavigate={goTo} />
              <WordListUndoNotices />
            </div>
          </div>
        </div>
      )}
      <NoticePanel />
      <WorkflowGuard />
    </>
  );
}
