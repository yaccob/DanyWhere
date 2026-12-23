// DanyWhere: what History shows about context from earlier dictations
// (`dictation_context.rs`): the app and the window an entry was dictated in
// (the two criteria context is chosen by, so the user sees what to correct,
// each a link to the dictations it stands for), the
// entries that went along as its context, and the text selected when it was
// dictated, when that went along (`selected_text`). Whether it went out as
// context of a later dictation, and to whom, says History's line "Sent"
// (`SentLine`, V2 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md).
import React, { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AppWindow,
  ChevronDown,
  ChevronRight,
  Send,
  TextSelect,
  X,
} from "lucide-react";
import { commands, type EntrySelection, type HistoryEntry } from "@/bindings";
import { formatDateTime } from "@/utils/dateFormat";
import { ContextOutcomeText } from "./ContextOutcomeText";
import { entryText } from "../history/versions";
import { windowLineParts, type TextMatcher } from "../history/historySearch";
import { Highlighted } from "../../ui/Highlighted";
import {
  appFilterOf,
  firstWords,
  windowFilterOf,
  type AppFilter,
  type WindowFilter,
} from "./dictationContext";

/** How many words of an earlier entry the context list shows. */
const PREVIEW_WORDS = 8;

/** Shows the History of one window, optionally scrolled to an entry. */
export type ShowWindow = (filter: WindowFilter, focusId?: number) => void;

/** Shows the History of one app, whatever its window. */
export type ShowApp = (filter: AppFilter) => void;

/** The window an entry was dictated in, on a line of its own so a long
 * title stays readable: the app and the title with History's dash between
 * them, each a link of its own (sidecar qa 2026-12-08_1554, part D). A click
 * on the app shows every dictation of that app, the set a profile that takes
 * "the same app" chooses its context from; a click on the title shows that
 * window's dictations, the set "the same window" chooses from. A window
 * without a title of its own (Signal, WhatsApp) shows only its app. An app
 * without an id, and a title without one, are named and can't be clicked:
 * both filters go by the app's id. Where the search's app field
 * (`highlightApp`) matches is highlighted in the app, where its title field
 * (`highlightTitle`) matches in the title; the dash belongs to neither.
 * `changeApp` and `changeWindow`: what stands behind each to change it,
 * also where the entry has none (`EntryPlaceLine.tsx`). */
export const EntryWindowLine: React.FC<{
  entry: HistoryEntry;
  onShowWindow: ShowWindow;
  onShowApp: ShowApp;
  highlightApp?: TextMatcher | null;
  highlightTitle?: TextMatcher | null;
  changeApp?: React.ReactNode;
  changeWindow?: React.ReactNode;
}> = ({
  entry,
  onShowWindow,
  onShowApp,
  highlightApp = null,
  highlightTitle = null,
  changeApp,
  changeWindow,
}) => {
  const { t } = useTranslation();
  const context = entry.window_context;
  const line = windowLineParts(context, highlightApp, highlightTitle);
  if (!line.app && !line.title && !changeApp) return null;
  const appFilter = appFilterOf(context);
  const windowFilter = windowFilterOf(context);
  const link = "text-start hover:text-logo-primary cursor-pointer";
  // Beside a title the app stays on one line; alone it may take two, as the
  // title does.
  const appShape = line.title
    ? "shrink-0 max-w-[50%] truncate"
    : "min-w-0 line-clamp-2 break-words";
  const titleShape = "min-w-0 line-clamp-2 break-words";
  return (
    <span className="flex items-start gap-1 w-full text-start text-xs text-ink-3">
      <AppWindow width={12} height={12} className="shrink-0 mt-0.5" />
      <span className="flex min-w-0 items-start">
        {line.app &&
          (appFilter ? (
            <button
              type="button"
              onClick={() => onShowApp(appFilter)}
              title={`${line.app.text}\n${t("settings.history.showAppEntries")}`}
              className={`${appShape} ${link}`}
            >
              <Highlighted text={line.app.text} ranges={line.app.ranges} />
            </button>
          ) : (
            <span title={line.app.text} className={appShape}>
              <Highlighted text={line.app.text} ranges={line.app.ranges} />
            </span>
          ))}
        {changeApp}
        {line.app && line.title && (
          <span className="shrink-0 whitespace-pre"> – </span>
        )}
        {line.title &&
          (windowFilter ? (
            <button
              type="button"
              onClick={() => onShowWindow(windowFilter)}
              title={`${windowFilter.label}\n${t("settings.history.showWindowEntries")}`}
              className={`${titleShape} ${link}`}
            >
              <Highlighted text={line.title.text} ranges={line.title.ranges} />
            </button>
          ) : (
            <span title={line.title.text} className={titleShape}>
              <Highlighted text={line.title.text} ranges={line.title.ranges} />
            </span>
          ))}
        {changeWindow}
      </span>
    </span>
  );
};

/** The text selected when the entry was dictated: with its app and when it
 * was sent, its text to open (user, 2026-11-29). */
const EntrySelectionInfo: React.FC<{ selection: EntrySelection }> = ({
  selection,
}) => {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  const textId = useId();
  const keys = "settings.history.selection";
  const app = selection.app_name?.trim() ? selection.app_name : null;
  return (
    <div className="flex flex-col gap-1 w-full">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        <button
          type="button"
          onClick={() => setOpen(!open)}
          aria-expanded={open}
          aria-controls={open ? textId : undefined}
          className="flex items-center gap-1 font-medium hover:text-logo-primary cursor-pointer"
        >
          {open ? (
            <ChevronDown width={12} height={12} aria-hidden="true" />
          ) : (
            <ChevronRight
              width={12}
              height={12}
              aria-hidden="true"
              className="rtl:rotate-180"
            />
          )}
          <TextSelect width={12} height={12} aria-hidden="true" />
          {app ? t(`${keys}.inApp`, { app }) : t(`${keys}.title`)}
        </button>
        {selection.sent_at !== null ? (
          <span className="flex items-center gap-1">
            <Send width={12} height={12} aria-hidden="true" />
            {t(`${keys}.sent`, {
              date: formatDateTime(String(selection.sent_at), i18n.language),
            })}
          </span>
        ) : (
          <span>{t(`${keys}.notSent`)}</span>
        )}
      </div>
      {open && (
        <div id={textId} className="flex flex-col gap-1 ps-4">
          <p className="whitespace-pre-wrap break-words max-h-48 overflow-y-auto rounded-md bg-wash px-2 py-1 text-ink-2">
            {selection.text}
          </p>
          {selection.truncated && <p className="italic">{t(`${keys}.cut`)}</p>}
        </div>
      )}
    </div>
  );
};

/** Under the text: the entries that went along as context (to open and
 * jump to), and the text selected when it was dictated. */
export const EntryContextInfo: React.FC<{
  entry: HistoryEntry;
  onShowWindow: ShowWindow;
}> = ({ entry, onShowWindow }) => {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  const [contextEntries, setContextEntries] = useState<HistoryEntry[] | null>(
    null,
  );
  const context = entry.window_context;
  const ids = context?.context_entry_ids ?? [];
  // DanyWhere (user, 2026-12-08, "88"): an entry that keeps what became of
  // its context (`context_outcome`) says it in its line "Context"
  // (`ContextOutcomeText`): with earlier dictations the line opens to list
  // them, as before; without, it says why. An entry from before that was
  // kept has a line only where context went along (user, 2026-12-06).
  const outcome = context?.context_outcome ?? null;
  const sentEarlier = outcome
    ? outcome.kind === "sent"
    : (context?.context_requested ?? false) && ids.length > 0;
  const selection = entry.selection ?? null;
  if (!sentEarlier && outcome === null && selection === null) return null;

  const toggle = async () => {
    const next = !open;
    setOpen(next);
    if (next && contextEntries === null) {
      try {
        const result = await commands.getHistoryEntriesByIds(ids);
        setContextEntries(result.status === "ok" ? result.data : []);
      } catch (error) {
        console.error("Failed to load the context entries:", error);
        setContextEntries([]);
      }
    }
  };

  const ownWindow = windowFilterOf(context);

  return (
    <div className="flex flex-col gap-1 w-full text-xs text-ink-3">
      {sentEarlier && (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
          {/* The chevron spaced like the icons of History's other lines
              (12px and 6px), so their texts align. */}
          <button
            type="button"
            onClick={() => void toggle()}
            aria-expanded={open}
            className="flex items-center gap-1.5 font-medium hover:text-logo-primary cursor-pointer"
          >
            {open ? (
              <ChevronDown width={12} height={12} />
            ) : (
              <ChevronRight width={12} height={12} />
            )}
            {outcome ? (
              <ContextOutcomeText entry={entry} outcome={outcome} />
            ) : (
              t("settings.history.contextUsed", { count: ids.length })
            )}
          </button>
        </div>
      )}
      {/* Without earlier dictations: no chevron, its text under the
          others' (12px and 6px, as above). */}
      {outcome && !sentEarlier && (
        <p className="ps-[18px]">
          <ContextOutcomeText entry={entry} outcome={outcome} />
        </p>
      )}
      {open && (
        <ul className="flex flex-col gap-1 ps-4">
          {contextEntries === null ? (
            <li>…</li>
          ) : (
            contextEntries.map((earlier) => {
              const filter =
                windowFilterOf(earlier.window_context) ?? ownWindow;
              return (
                <li key={earlier.id}>
                  <button
                    type="button"
                    disabled={!filter}
                    onClick={() => filter && onShowWindow(filter, earlier.id)}
                    title={t("settings.history.contextEntryJump")}
                    className="text-start hover:text-logo-primary cursor-pointer disabled:cursor-default"
                  >
                    <span className="font-medium">
                      {formatDateTime(String(earlier.timestamp), i18n.language)}
                    </span>{" "}
                    {firstWords(entryText(earlier), PREVIEW_WORDS)}
                  </button>
                </li>
              );
            })
          )}
        </ul>
      )}
      {selection && <EntrySelectionInfo selection={selection} />}
    </div>
  );
};

/** The way back from a filtered list to the whole History. */
export const ShowAllButton: React.FC<{ onClear: () => void }> = ({
  onClear,
}) => {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      onClick={onClear}
      className="flex items-center gap-1 rounded-md border border-logo-primary px-2 py-1 text-xs font-medium text-logo-primary hover:bg-logo-primary/10 cursor-pointer"
    >
      <X width={12} height={12} />
      {t("settings.history.showAll")}
    </button>
  );
};

/** Above the list while it shows one window: which one, and the way back. */
export const WindowFilterChip: React.FC<{
  filter: WindowFilter;
  count: number;
  onClear: () => void;
}> = ({ filter, count, onClear }) => {
  const { t } = useTranslation();
  return (
    <div className="px-4 flex flex-wrap items-center gap-2">
      <span
        className="flex items-start gap-1 min-w-0 max-w-full rounded-md border border-line px-2 py-1 text-xs text-ink-2"
        title={filter.label}
      >
        <AppWindow width={12} height={12} className="shrink-0 mt-0.5" />
        <span className="break-words">
          {t("settings.history.windowFilter", {
            window: filter.label,
            count,
          })}
        </span>
      </span>
      <ShowAllButton onClear={onClear} />
    </div>
  );
};

/** Above the list while it shows one app's dictations, whatever their
 * window: which app, how many dictations History has of it (`count`, null
 * while that isn't known: the chip then names the app alone), and the way
 * back. */
export const AppFilterChip: React.FC<{
  filter: AppFilter;
  count: number | null;
  onClear: () => void;
}> = ({ filter, count, onClear }) => {
  const { t } = useTranslation();
  return (
    <div className="px-4 flex flex-wrap items-center gap-2">
      <span
        className="flex items-start gap-1 min-w-0 max-w-full rounded-md border border-line px-2 py-1 text-xs text-ink-2"
        title={filter.label}
      >
        <AppWindow width={12} height={12} className="shrink-0 mt-0.5" />
        <span className="break-words">
          {count === null
            ? t("settings.history.appFilter", { app: filter.label })
            : t("settings.history.appFilterCount", {
                app: filter.label,
                count,
              })}
        </span>
      </span>
      <ShowAllButton onClear={onClear} />
    </div>
  );
};
