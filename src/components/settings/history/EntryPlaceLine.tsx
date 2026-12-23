// DanyWhere: the app and the window of an entry with a button at each to
// give it another one afterwards (user, 2026-12-23: what went into the wrong
// app by mistake can be given to the right one). A click on a name shows its
// dictations as before (`EntryWindowLine`); the button beside it opens a
// field with the same list as the search's above History, for one value, of
// what History has. An entry without an app has a button that says so in the
// place of the name. What is chosen is stored at once by the backend
// (`history_places::assign`), which tells every list of the entry; the
// notice above the list takes it back (`HistoryPlaceNotice.tsx`).
import React, { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, PanelTop } from "lucide-react";
import { commands, type ChosenApp, type HistoryEntry } from "@/bindings";
import { isComposingKeyEvent } from "@/lib/utils/keyboard";
import { notify } from "@/stores/noticeStore";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import {
  EntryWindowLine,
  type ShowApp,
  type ShowWindow,
} from "../dictation-context/EntryContext";
import { Combobox } from "../../ui/Combobox";
import { FloatingMenus } from "../../ui/Dropdown";
import type { TextMatcher } from "./historySearch";
import { appId, appOf, windowId, windowOf } from "./placeChoice";
import {
  APP_ICON,
  WINDOW_ICON,
  loadAppOptions,
  loadWindowOptions,
  type AppOption,
  type WindowOption,
} from "./placeLists";

const KEYS = "settings.history.place";

/** Which of the two a field is open for. */
type Part = "app" | "window";

/** The button at the app or at the window that opens the field; `children`:
 * what it shows where no name stands before it. */
const ChangeButton = React.forwardRef<
  HTMLButtonElement,
  {
    name: string;
    open: boolean;
    controls: string;
    onClick: () => void;
    children: React.ReactNode;
  }
>(({ name, open, controls, onClick, children }, ref) => (
  <button
    ref={ref}
    type="button"
    onClick={onClick}
    title={name}
    aria-label={name}
    aria-expanded={open}
    aria-controls={open ? controls : undefined}
    className="-my-0.5 flex shrink-0 cursor-pointer items-center gap-1 rounded px-1 py-0.5 text-ink-3 hover:bg-wash hover:text-logo-primary focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
  >
    {children}
    <ChevronDown width={12} height={12} aria-hidden="true" />
  </button>
));
ChangeButton.displayName = "ChangeButton";

export const EntryPlaceLine: React.FC<{
  entry: HistoryEntry;
  onShowWindow: ShowWindow;
  onShowApp: ShowApp;
  highlightApp?: TextMatcher | null;
  highlightTitle?: TextMatcher | null;
  /** The entry was deleted meanwhile. */
  onGone: (id: number) => void;
}> = ({ entry, onGone, ...line }) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState<Part | null>(null);
  const [text, setText] = useState("");
  const fieldId = useId();
  const box = useRef<HTMLDivElement>(null);
  const buttons = {
    app: useRef<HTMLButtonElement>(null),
    window: useRef<HTMLButtonElement>(null),
  };
  const app = appOf(entry.window_context);
  const window = windowOf(entry.window_context);

  const toggle = (part: Part) => {
    setText("");
    setOpen(open === part ? null : part);
  };
  /** Closes the field; the keyboard goes on from its button. */
  const close = (part: Part) => {
    buttons[part].current?.focus();
    setOpen(null);
  };

  // A press anywhere else closes it, as it does a list.
  const { app: appButton, window: windowButton } = buttons;
  useEffect(() => {
    if (open === null) return;
    const onPress = ({ target }: MouseEvent) => {
      const own = [box, appButton, windowButton];
      if (!own.some(({ current }) => current?.contains(target as Node))) {
        setOpen(null);
      }
    };
    document.addEventListener("mousedown", onPress);
    return () => document.removeEventListener("mousedown", onPress);
  }, [open, appButton, windowButton]);

  const change = async (chosen: { app: ChosenApp; title: string | null }) => {
    try {
      const result = await commands.changeHistoryEntryPlace(entry.id, chosen);
      if (result.status !== "ok") throw new Error(result.error);
      const { data } = result;
      if (data.kind === "changed") {
        useHistoryPlaceStore.getState().show(entry.id, data.before, data.after);
      } else if (data.kind === "entry_gone") {
        onGone(entry.id);
      } else if (data.kind === "place_gone") {
        notify({ cause: "person", title: t(`${KEYS}.gone`) });
      }
    } catch (error) {
      console.error("Failed to change the entry's app:", error);
      notify({
        cause: { app: "HistoryNotChanged" },
        title: t(`${KEYS}.failed`),
      });
    }
  };
  const pick = (part: Part, chosen: ChosenApp | null, title: string | null) => {
    close(part);
    if (chosen !== null) void change({ app: chosen, title });
  };

  const field = {
    text,
    onText: setText,
    single: true,
    openAtOnce: true,
    clearLabel: t("settings.history.search.clear"),
    sayCount: (count: number) => t("settings.history.entriesCount", { count }),
  };

  return (
    <div className="flex w-full flex-col items-start gap-1">
      <EntryWindowLine
        entry={entry}
        {...line}
        changeApp={
          <ChangeButton
            ref={appButton}
            name={t(app ? `${KEYS}.changeApp` : `${KEYS}.assignApp`)}
            open={open === "app"}
            controls={fieldId}
            onClick={() => toggle("app")}
          >
            {!app && <span>{t(`${KEYS}.assignApp`)}</span>}
          </ChangeButton>
        }
        changeWindow={
          app && (
            <ChangeButton
              ref={windowButton}
              name={t(window ? `${KEYS}.changeWindow` : `${KEYS}.assignWindow`)}
              open={open === "window"}
              controls={fieldId}
              onClick={() => toggle("window")}
            >
              {!window && (
                <PanelTop width={12} height={12} aria-hidden="true" />
              )}
            </ChangeButton>
          )
        }
      />
      {open !== null && (
        <div
          ref={box}
          id={fieldId}
          className="w-full max-w-sm"
          // Heard only without an open list, which takes the first Escape.
          onKeyDownCapture={(event) => {
            if (event.key !== "Escape") return;
            if (isComposingKeyEvent(event.nativeEvent)) return;
            event.preventDefault();
            event.stopPropagation();
            close(open);
          }}
          onBlur={({ relatedTarget }) => {
            if (relatedTarget && !box.current?.contains(relatedTarget)) {
              setOpen(null);
            }
          }}
        >
          <FloatingMenus.Provider value={true}>
            {open === "app" ? (
              <Combobox<AppOption>
                key="app"
                {...field}
                load={loadAppOptions}
                chosen={app ? [appId(app)] : []}
                onPick={({ choice }) => pick("app", choice.app, null)}
                label={t(`${KEYS}.chooseApp`)}
                title={t(`${KEYS}.chooseApp`)}
                emptyText={t(`${KEYS}.noApps`)}
                icon={APP_ICON}
              />
            ) : (
              <Combobox<WindowOption>
                key="window"
                {...field}
                load={() =>
                  loadWindowOptions(
                    app ? [app] : [],
                    t("settings.history.search.file"),
                  )
                }
                chosen={window ? [windowId(window)] : []}
                onPick={({ choice }) =>
                  choice.window.kind === "window"
                    ? pick("window", choice.window.app, choice.window.title)
                    : pick("window", null, null)
                }
                label={t(`${KEYS}.chooseWindow`)}
                title={t(`${KEYS}.chooseWindow`)}
                emptyText={t(`${KEYS}.noWindows`)}
                icon={WINDOW_ICON}
              />
            )}
          </FloatingMenus.Provider>
        </div>
      )}
    </div>
  );
};
