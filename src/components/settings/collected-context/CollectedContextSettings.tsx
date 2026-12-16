import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Trash2 } from "lucide-react";
import { commands, events, type CollectedContext } from "@/bindings";
import { Button } from "../../ui/Button";
import { InfoTooltip } from "../../ui/InfoTooltip";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { notify } from "@/stores/noticeStore";
import { useSelectionOnRequest } from "@/hooks/useSelectionOnRequest";
import {
  beginningOf,
  questionKeyOf,
  takenAtLabel,
  unreadableKeyOf,
  useCounts,
  useEmptySentence,
} from "./collectedContext";

/** The collection as the backend last listed it; `null` until it answers.
 * Listed again on every `collectedContextChanged`, so a piece added or
 * removed elsewhere shows without reopening the page. */
const useCollection = () => {
  const [shown, setShown] = useState<CollectedContext | null>(null);
  const load = useCallback(async () => {
    try {
      setShown(await commands.getCollectedContext());
    } catch (error) {
      console.error("Failed to list the collected context:", error);
    }
  }, []);
  useEffect(() => {
    void load();
    const unlisten = events.collectedContextChanged.listen(() => void load());
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [load]);
  return { shown, setShown };
};

interface RowProps {
  piece: CollectedContext["pieces"][number];
  open: boolean;
  onToggle: () => void;
  onRemove: (row: HTMLElement) => void;
  removing: boolean;
}

/** One piece: a toggle with its application, window title, time, the
 * beginning of its text on one line and its length, then a remove that
 * acts at once. Open, it shows the whole text, scrolling inside at most 12
 * lines; Escape there closes it. */
const PieceRow: React.FC<RowProps> = ({
  piece,
  open,
  onToggle,
  onRemove,
  removing,
}) => {
  const { t, i18n } = useTranslation();
  const { chars } = useCounts();
  const wholeId = useId();
  const rowRef = useRef<HTMLLIElement>(null);
  const toggleRef = useRef<HTMLButtonElement>(null);
  const app = piece.app_name ?? t("settings.collectedContext.unknownApp");
  const time = takenAtLabel(piece.taken_at_ms, i18n.language);
  const length = chars(piece.chars);

  return (
    <li ref={rowRef} data-piece={piece.id} className="px-4 py-2">
      <div className="flex min-w-0 items-center gap-3">
        <button
          ref={toggleRef}
          type="button"
          aria-expanded={open}
          aria-controls={open ? wholeId : undefined}
          onClick={onToggle}
          className="flex min-w-0 flex-1 cursor-pointer flex-col gap-0.5 rounded-[7px] text-start focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
        >
          <span className="flex w-full min-w-0 items-baseline gap-2 text-sm">
            <span className="min-w-0 shrink-0 max-w-[40%] truncate font-medium text-text">
              {app}
            </span>
            {piece.window_title && (
              <span
                data-window-title=""
                title={piece.window_title}
                className="min-w-0 flex-1 truncate text-ink-2"
              >
                {piece.window_title}
              </span>
            )}
            <span className="ms-auto shrink-0 text-xs text-ink-3 tabular-nums">
              {time}
            </span>
          </span>
          <span
            data-beginning=""
            className="block w-full min-w-0 truncate text-xs text-ink-3"
          >
            {beginningOf(piece.text)}
          </span>
        </button>
        <span
          data-length=""
          className="shrink-0 text-xs text-ink-3 tabular-nums"
        >
          {length}
        </span>
        <ChevronDown
          className={`size-4 shrink-0 text-ink-3 transition-transform ${
            open ? "rotate-180" : ""
          }`}
          aria-hidden="true"
        />
        <button
          type="button"
          data-remove=""
          onClick={() => rowRef.current && onRemove(rowRef.current)}
          disabled={removing}
          title={t("settings.collectedContext.removePiece", { app, time })}
          aria-label={t("settings.collectedContext.removePiece", { app, time })}
          className="grid size-[28px] shrink-0 cursor-pointer place-items-center rounded-[7px] text-ink-3 hover:bg-line hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary disabled:cursor-default disabled:opacity-50"
        >
          <Trash2 className="size-[15px]" aria-hidden="true" />
        </button>
      </div>
      {open && (
        <div
          id={wholeId}
          data-whole-text=""
          tabIndex={0}
          role="region"
          aria-label={t("settings.collectedContext.wholeText", { app })}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.preventDefault();
              e.stopPropagation();
              onToggle();
              toggleRef.current?.focus();
            }
          }}
          className="mt-2 max-h-60 overflow-y-auto whitespace-pre-wrap break-words rounded-md border border-line bg-background p-2 text-sm leading-5 text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
        >
          {piece.text}
        </div>
      )}
    </li>
  );
};

/** Where the focus goes once `row` is removed: the next row's remove, else
 * the one before, else the group itself. */
const focusAfter = (row: HTMLElement, group: HTMLElement | null) => {
  const removeOf = (el: Element | null) =>
    el?.querySelector<HTMLElement>("[data-remove]") ?? null;
  return (
    removeOf(row.nextElementSibling) ??
    removeOf(row.previousElementSibling) ??
    group
  );
};

/**
 * DanyWhere: the group "Pieces" on the page Post Process, below
 * "Context from Earlier Dictations": the texts collected for later
 * dictations (`danywhere_core::context_collection`), which never expire
 * and go along with every post-processed dictation whose shortcut has
 * "Send Pieces" ticked, to whatever provider the profile uses.
 * Above the list the number of pieces and characters; one row per piece,
 * the newest first, which opens to its whole text; a remove per row that
 * acts at once, and Remove All, which asks first. The list comes from the
 * backend only when the group asks (`get_collected_context`), at its start
 * and on every `collectedContextChanged`; an open row stays open meanwhile.
 * A file that couldn't be read or opened is said in one sentence, and
 * Remove All deletes it too. The collection belongs to the app, not to a
 * profile, so the group is the same in every scope. Where no selection can
 * be read on request (`selection_request::reads_on_request`), the group
 * says so once at its top instead of naming a shortcut that does nothing.
 */
export const CollectedContextSettings: React.FC = () => {
  const { t } = useTranslation();
  const { pieces: piecesWord, chars, number } = useCounts();
  const { shown, setShown } = useCollection();
  const emptySentence = useEmptySentence();
  const readsSelection = useSelectionOnRequest() !== false;
  const [openId, setOpenId] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [refocusAll, setRefocusAll] = useState(false);
  const groupRef = useRef<HTMLDivElement>(null);
  const askRef = useRef<HTMLDivElement>(null);
  const questionId = useId();

  useEffect(() => {
    if (asking) askRef.current?.querySelector("button")?.focus();
  }, [asking]);

  useEffect(() => {
    if (!refocusAll || asking) return;
    setRefocusAll(false);
    groupRef.current?.querySelector<HTMLElement>("[data-remove-all]")?.focus();
  }, [refocusAll, asking]);

  const failed = (error: string) =>
    notify({
      title: t("settings.collectedContext.removeFailed"),
      detail: error,
    });

  const removeOne = async (id: string, row: HTMLElement) => {
    const next = focusAfter(row, groupRef.current);
    setRemoving(id);
    const result = await commands.removeCollectedPiece(id);
    setRemoving(null);
    if (result.status === "error") {
      failed(result.error);
      return;
    }
    setShown(result.data);
    if (next?.isConnected) next.focus();
    else groupRef.current?.focus();
  };

  const cancel = () => {
    setAsking(false);
    setRefocusAll(true);
  };

  const removeEverything = async () => {
    setAsking(false);
    const result = await commands.removeAllCollectedContext();
    if (result.status === "error") {
      failed(result.error);
      setRefocusAll(true);
      return;
    }
    setShown(result.data);
    groupRef.current?.focus();
  };

  const pieces = shown?.pieces ?? [];
  const unreadable = shown?.unreadable ?? null;
  const anything = pieces.length > 0 || unreadable !== null;

  return (
    <SettingsGroup
      title={t("settings.collectedContext.title")}
      titleAction={
        <InfoTooltip text={t("settings.collectedContext.description")} />
      }
    >
      <div
        ref={groupRef}
        data-collected-context=""
        tabIndex={-1}
        className="focus:outline-none"
      >
        {!readsSelection && (
          <p className="m-0 px-4 py-3 text-sm text-ink-3">
            {t("settings.collectedContext.notOnThisSystem")}
          </p>
        )}
        {shown && (
          <>
            {anything && (
              <div className="flex flex-wrap items-center gap-2 px-4 py-2">
                <p className="m-0 me-auto min-w-0 text-sm text-ink-2 tabular-nums">
                  {pieces.length > 0 &&
                    t("settings.collectedContext.tally", {
                      pieces: piecesWord(shown.tally.pieces),
                      characters: chars(shown.tally.chars),
                    })}
                </p>
                {!asking && (
                  <Button
                    data-remove-all=""
                    type="button"
                    variant="secondary"
                    size="sm"
                    onClick={() => setAsking(true)}
                  >
                    {t("settings.collectedContext.removeAll")}
                  </Button>
                )}
              </div>
            )}
            {asking && (
              <div
                ref={askRef}
                role="group"
                aria-labelledby={questionId}
                className="flex flex-wrap items-center justify-end gap-2 px-4 pb-2"
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    e.preventDefault();
                    e.stopPropagation();
                    cancel();
                  }
                }}
              >
                <span className="sr-only" id={questionId}>
                  {t("settings.collectedContext.removeAll")}
                </span>
                <span className="me-auto min-w-0 text-sm text-text break-words">
                  {t(questionKeyOf(pieces.length), {
                    count: pieces.length,
                    n: number(pieces.length),
                  })}
                  {pieces.length > 0 &&
                    unreadable !== null &&
                    ` ${t("settings.collectedContext.fileGoesToo")}`}
                </span>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  onClick={cancel}
                >
                  {t("settings.collectedContext.cancel")}
                </Button>
                <Button
                  type="button"
                  variant="danger"
                  size="sm"
                  onClick={() => void removeEverything()}
                >
                  {t("settings.collectedContext.removeAll")}
                </Button>
              </div>
            )}
            {unreadable !== null && (
              <p className="m-0 px-4 pb-2 text-sm text-warning">
                {t(unreadableKeyOf(unreadable))}
              </p>
            )}
            {readsSelection && pieces.length === 0 && unreadable === null && (
              <p className="m-0 px-4 py-3 text-sm text-ink-3">
                {emptySentence}
              </p>
            )}
            {pieces.length > 0 && (
              <ul className="m-0 list-none divide-y divide-line border-t border-line p-0">
                {pieces.map((piece) => (
                  <PieceRow
                    key={piece.id}
                    piece={piece}
                    open={openId === piece.id}
                    onToggle={() =>
                      setOpenId((open) => (open === piece.id ? null : piece.id))
                    }
                    onRemove={(row) => void removeOne(piece.id, row)}
                    removing={removing === piece.id}
                  />
                ))}
              </ul>
            )}
          </>
        )}
      </div>
    </SettingsGroup>
  );
};
