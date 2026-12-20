import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowDown,
  ArrowUp,
  ChevronDown,
  GripVertical,
  Trash2,
} from "lucide-react";
import {
  commands,
  events,
  type CollectedContext,
  type ListedPiece,
  type Role,
} from "@/bindings";
import { Button } from "../../ui/Button";
import { InfoTooltip } from "../../ui/InfoTooltip";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { useSettingsScope } from "../profiles/scope/SettingsScope";
import { notify } from "@/stores/noticeStore";
import { useCollectedPieceRequest } from "@/stores/collectedPieceRequest";
import { useSelectionOnRequest } from "@/hooks/useSelectionOnRequest";
import { useOsType } from "@/hooks/useOsType";
import { followPointer } from "@/lib/dragCancel";
import { cancelOnEscape } from "@/lib/escapeLayers";
import {
  ROLES,
  beginningOf,
  placeByKey,
  placeByPointer,
  questionKeyOf,
  samePlace,
  takenAtLabel,
  unreadableKeyOf,
  useCounts,
  useEmptySentence,
  type MeasuredList,
  type Place,
} from "./collectedContext";

/** The collection as the backend last listed it; `null` until it answers.
 * Listed again on every `collectedContextChanged`, so a piece added,
 * moved or removed elsewhere (a shortcut, the tray) shows without
 * reopening the page. */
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

/** The words of a collection: its name, the sentence beside it and its
 * clearing, as the tray and the overlay name it too. */
const ROLE_KEYS: Record<
  Role,
  { title: string; hint: string; clear: string; moveTo: string }
> = {
  text: {
    title: "settings.collectedContext.textTitle",
    hint: "settings.collectedContext.textHint",
    clear: "settings.collectedContext.clearText",
    moveTo: "settings.collectedContext.moveToContext",
  },
  context: {
    title: "settings.collectedContext.contextTitle",
    hint: "settings.collectedContext.contextHint",
    clear: "settings.collectedContext.clearContext",
    moveTo: "settings.collectedContext.moveToText",
  },
};

interface RowProps {
  piece: ListedPiece;
  index: number;
  count: number;
  open: boolean;
  dragged: boolean;
  dropBefore: boolean;
  onToggle: () => void;
  onRemove: (row: HTMLElement) => void;
  onMoveToOther: () => void;
  /** Switches a disabled piece on again. */
  onEnable: () => void;
  onKeyMove: (key: "ArrowUp" | "ArrowDown") => void;
  onDragStart: (event: React.PointerEvent<HTMLButtonElement>) => void;
  busy: boolean;
}

/** One piece: its grip (dragged, or moved with the arrow keys), a toggle
 * with its application, window title, time, the beginning of its text on
 * one line and its length, the word "Disabled" and a button that
 * switches it on where it is text a result already went in with
 * (`context_collection::disabled`), a move to the other collection and a
 * remove, each acting at once. A screen
 * reader hears the collection and the piece's place first. Open, it
 * shows the whole text, scrolling inside at most 12 lines; Escape there
 * closes it. */
const PieceRow: React.FC<RowProps> = ({
  piece,
  index,
  count,
  open,
  dragged,
  dropBefore,
  onToggle,
  onRemove,
  onMoveToOther,
  onEnable,
  onKeyMove,
  onDragStart,
  busy,
}) => {
  const { t, i18n } = useTranslation();
  const { chars } = useCounts();
  const wholeId = useId();
  const rowRef = useRef<HTMLLIElement>(null);
  const toggleRef = useRef<HTMLButtonElement>(null);
  const app = piece.app_name ?? t("settings.collectedContext.unknownApp");
  const time = takenAtLabel(piece.taken_at_ms, i18n.language);
  const length = chars(piece.chars);
  const collection = t(ROLE_KEYS[piece.role].title);
  const iconButton =
    "grid size-[28px] shrink-0 cursor-pointer place-items-center rounded-[7px] text-ink-3 hover:bg-line hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary disabled:cursor-default disabled:opacity-50";

  return (
    <li
      ref={rowRef}
      data-piece={piece.id}
      data-role={piece.role}
      className={`px-2 py-2 ${dragged ? "bg-wash opacity-60" : ""} ${
        dropBefore ? "shadow-[inset_0_2px_0_0_var(--color-logo-primary)]" : ""
      }`}
    >
      <div className="flex min-w-0 items-center gap-2">
        <button
          type="button"
          data-grip=""
          disabled={busy}
          onPointerDown={onDragStart}
          onKeyDown={(event) => {
            if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
            event.preventDefault();
            onKeyMove(event.key);
          }}
          title={t("settings.collectedContext.dragHandle", { app })}
          aria-label={t("settings.collectedContext.dragHandle", { app })}
          className={`${iconButton} touch-none cursor-grab active:cursor-grabbing`}
        >
          <GripVertical className="size-4" aria-hidden="true" />
        </button>
        <button
          ref={toggleRef}
          type="button"
          aria-expanded={open}
          aria-controls={open ? wholeId : undefined}
          onClick={onToggle}
          className="flex min-w-0 flex-1 cursor-pointer flex-col gap-0.5 rounded-[7px] text-start focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
        >
          <span className="sr-only">
            {t("settings.collectedContext.pieceLabel", {
              collection,
              index: index + 1,
              count,
            })}
          </span>
          <span className="flex w-full min-w-0 items-baseline gap-2 text-sm">
            <span className="min-w-0 shrink-0 max-w-[40%] truncate font-medium text-text">
              {app}
            </span>
            {piece.disabled && (
              // In words, not by colour alone: a screen reader reads it
              // as part of the toggle's name.
              <span
                data-disabled-piece=""
                className="shrink-0 rounded-[5px] border border-line px-1 text-xs text-ink-2"
              >
                {t("settings.collectedContext.disabled")}
              </span>
            )}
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
        {piece.disabled && (
          <Button
            data-enable=""
            type="button"
            variant="secondary"
            size="sm"
            onClick={onEnable}
            disabled={busy}
            aria-label={t("settings.collectedContext.enablePiece", {
              app,
              time,
            })}
          >
            {t("settings.collectedContext.enable")}
          </Button>
        )}
        <button
          type="button"
          data-move-other=""
          onClick={onMoveToOther}
          disabled={busy}
          title={t(ROLE_KEYS[piece.role].moveTo)}
          aria-label={`${t(ROLE_KEYS[piece.role].moveTo)}: ${app}, ${time}`}
          className={iconButton}
        >
          {/* Text lies above Context: down into it, up out of it. */}
          {piece.role === "text" ? (
            <ArrowDown className="size-[15px]" aria-hidden="true" />
          ) : (
            <ArrowUp className="size-[15px]" aria-hidden="true" />
          )}
        </button>
        <button
          type="button"
          data-remove=""
          onClick={() => rowRef.current && onRemove(rowRef.current)}
          disabled={busy}
          title={t("settings.collectedContext.removePiece", { app, time })}
          aria-label={t("settings.collectedContext.removePiece", { app, time })}
          className={iconButton}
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
          className="mt-2 ms-9 max-h-60 overflow-y-auto whitespace-pre-wrap break-words rounded-md border border-line bg-background p-2 text-sm leading-5 text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
        >
          {piece.text}
        </div>
      )}
    </li>
  );
};

/** Where the focus goes once `row` is removed: the next row's remove, else
 * the one before, else `fallback`. */
const focusAfter = (row: HTMLElement, fallback: HTMLElement | null) => {
  const removeOf = (el: Element | null) =>
    el?.querySelector<HTMLElement>("[data-remove]") ?? null;
  return (
    removeOf(row.nextElementSibling) ??
    removeOf(row.previousElementSibling) ??
    fallback
  );
};

/** A question asked in place of the button that asked it: the sentence,
 * Cancel (and Escape) and the action, which is focused when it opens. */
const Question: React.FC<{
  label: string;
  question: string;
  action: string;
  onCancel: () => void;
  onConfirm: () => void;
}> = ({ label, question, action, onCancel, onConfirm }) => {
  const { t } = useTranslation();
  const questionId = useId();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector("button")?.focus();
  }, []);
  return (
    <div
      ref={ref}
      role="group"
      aria-labelledby={questionId}
      className="flex flex-wrap items-center justify-end gap-2 px-4 pb-2"
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          onCancel();
        }
      }}
    >
      <span className="sr-only" id={questionId}>
        {label}
      </span>
      <span className="me-auto min-w-0 text-sm text-text break-words">
        {question}
      </span>
      <Button type="button" variant="secondary" size="sm" onClick={onCancel}>
        {t("settings.collectedContext.cancel")}
      </Button>
      <Button type="button" variant="danger" size="sm" onClick={onConfirm}>
        {action}
      </Button>
    </div>
  );
};

interface Drag {
  id: string;
  from: Place;
  to: Place;
  lists: MeasuredList[];
}

/**
 * DanyWhere: the group "Pieces" on the page Post Process, below
 * "Context from Earlier Dictations": the texts collected for later
 * dictations (`danywhere_core::context_collection`) in their two
 * collections, each a list of its own in its order: Text, which the next
 * dictation puts in with what was spoken and then disables (a spoken
 * instruction without a dictation works on it again, Enable lets it go
 * along again), and Context,
 * which goes along with every post-processed dictation whose shortcut has
 * "Send Pieces" ticked, to whatever provider the profile uses, until it is
 * removed. A piece moves within its list and into the other by dragging
 * its grip, by the arrow keys on the grip (past the end of Text into the
 * start of Context and back) and by its button for the other list; a
 * screen reader hears where it went. One row per piece, which opens to its
 * whole text; a remove per row that acts at once; "Clear Text" and "Clear
 * Context" beside each list and Remove All above both, which ask first.
 * The list comes from the backend only when the group asks
 * (`get_collected_context`), at its start and on every
 * `collectedContextChanged`; an open row stays open meanwhile. A file that
 * couldn't be read or opened is said in one sentence, and Remove All
 * deletes it too. The collection belongs to the app, not to a profile, so
 * the group is the same in every scope. Where no selection can be read on
 * request (`selection_request::reads_on_request`), the group says so once
 * at its top instead of naming a shortcut that does nothing. The tray's
 * "Look at It …" opens a piece in the defaults' group, with its heading in
 * view (`stores/collectedPieceRequest.ts`).
 */
export const CollectedContextSettings: React.FC = () => {
  const { t } = useTranslation();
  const { pieces: piecesWord, chars, number } = useCounts();
  const { shown, setShown } = useCollection();
  const emptySentence = useEmptySentence();
  const readsSelection = useSelectionOnRequest() !== false;
  // Linux takes the primary selection, which can't always say where it
  // came from (`danywhere_core::selection_request::primary`).
  const osType = useOsType();
  const requested = useCollectedPieceRequest((s) => s.piece);
  const asked = useCollectedPieceRequest((s) => s.pending);
  // The tray asks for the defaults' page (`PIECES_PAGE`): a profile's page
  // that shows meanwhile leaves the request to it, which the window then
  // builds anew.
  const scope = useSettingsScope();
  const takesRequests = scope === null || scope.kind === "defaults";
  const [openId, setOpenId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Which question is open: Remove All, or a collection's clearing. */
  const [asking, setAsking] = useState<Role | "all" | null>(null);
  const [refocus, setRefocus] = useState<string | null>(null);
  /** The control that gets the focus once the list shows a removal: the
   * buttons are disabled while it runs, and a disabled one takes none. */
  const [focusNext, setFocusNext] = useState<HTMLElement | null>(null);
  const [focusPiece, setFocusPiece] = useState<{
    id: string;
    control: string;
  } | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const [drag, setDragState] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const setDrag = useCallback((next: Drag | null) => {
    dragRef.current = next;
    setDragState(next);
  }, []);
  const groupRef = useRef<HTMLDivElement>(null);
  /** The group with its heading, which a jump brings into view. */
  const wholeRef = useRef<HTMLDivElement>(null);
  const listRefs = useRef(new Map<Role, HTMLElement>());

  const lists: Record<Role, ListedPiece[]> = {
    text: shown?.text ?? [],
    context: shown?.context ?? [],
  };
  const total = lists.text.length + lists.context.length;
  const unreadable = shown?.unreadable ?? null;
  const anything = total > 0 || unreadable !== null;

  // The tray's lines: the group comes into view, and for "Look at It …"
  // the piece opens once it is listed.
  useEffect(() => {
    if (!asked || shown === null || !takesRequests) return;
    useCollectedPieceRequest.getState().taken();
    wholeRef.current?.scrollIntoView?.({ block: "start" });
    const listed =
      requested !== null &&
      [...shown.text, ...shown.context].some((piece) => piece.id === requested);
    if (listed) {
      setOpenId(requested);
      setFocusPiece({ id: requested, control: "button[aria-expanded]" });
      return;
    }
    groupRef.current?.focus({ preventScroll: true });
  }, [asked, requested, shown, takesRequests]);

  // After a move, the focus stays on the moved piece's control that moved
  // it, once the piece shows in its new place.
  useEffect(() => {
    if (!focusPiece) return;
    const element = groupRef.current?.querySelector<HTMLElement>(
      `[data-piece="${CSS.escape(focusPiece.id)}"] ${focusPiece.control}`,
    );
    if (!element) return;
    setFocusPiece(null);
    element.focus();
    element.closest("li")?.scrollIntoView?.({ block: "nearest" });
  }, [focusPiece, shown]);

  useEffect(() => {
    if (!refocus || asking) return;
    setRefocus(null);
    groupRef.current?.querySelector<HTMLElement>(refocus)?.focus();
  }, [refocus, asking]);

  const failed = (title: string, error: string) =>
    notify({
      cause: { app: "PiecesNotChanged" },
      title: t(title),
      detail: error,
    });

  const enableOne = async (id: string) => {
    setBusy(true);
    const result = await commands.enableCollectedPiece(id);
    setBusy(false);
    if (result.status === "error") {
      failed("settings.collectedContext.enableFailed", result.error);
      return;
    }
    setShown(result.data);
    // The button went with the mark: the focus stays on the row.
    setFocusNext(
      groupRef.current?.querySelector<HTMLElement>(
        `[data-piece="${id}"] [aria-expanded]`,
      ) ?? null,
    );
  };

  const removeOne = async (id: string, row: HTMLElement) => {
    const next = focusAfter(row, groupRef.current);
    setBusy(true);
    const result = await commands.removeCollectedPiece(id);
    setBusy(false);
    if (result.status === "error") {
      failed("settings.collectedContext.removeFailed", result.error);
      // Back to its remove, which was disabled while it ran.
      setFocusNext(row.querySelector<HTMLElement>("[data-remove]"));
      return;
    }
    setShown(result.data);
    setFocusNext(next ?? groupRef.current);
  };

  useEffect(() => {
    if (!focusNext || busy) return;
    setFocusNext(null);
    if (focusNext.isConnected) focusNext.focus();
    else groupRef.current?.focus();
  }, [focusNext, busy, shown]);

  const place = async (piece: ListedPiece, to: Place, control: string) => {
    setBusy(true);
    const result = await commands.placeCollectedPiece(
      piece.id,
      to.role,
      to.index,
    );
    setBusy(false);
    if (result.status === "error") {
      failed("settings.collectedContext.moveFailed", result.error);
      // The control was disabled while it ran, which took its focus.
      setFocusPiece({ id: piece.id, control });
      return;
    }
    setShown(result.data);
    const now = to.role === "text" ? result.data.text : result.data.context;
    const at = now.findIndex((listed) => listed.id === piece.id);
    if (at >= 0) {
      setAnnouncement(
        t("settings.collectedContext.moved", {
          app: piece.app_name ?? t("settings.collectedContext.unknownApp"),
          index: at + 1,
          count: now.length,
          collection: t(ROLE_KEYS[to.role].title),
        }),
      );
    }
    setFocusPiece({ id: piece.id, control });
  };

  const counts = { text: lists.text.length, context: lists.context.length };

  // Dragging starts on a grip; the window follows the pointer from there.
  // The lists are measured once, as the drag begins; Escape ends it where
  // it began.
  const dragging = drag !== null;
  useEffect(() => {
    if (!dragging) return;
    const stopEscape = cancelOnEscape(window, () => setDrag(null));
    const stopPointer = followPointer(window, {
      onMove: (clientY) => {
        const current = dragRef.current;
        if (!current) return;
        const to = placeByPointer(clientY, current.lists);
        if (to && !samePlace(to, current.to.role, current.to.index))
          setDrag({ ...current, to });
      },
      onEnd: () => {
        const current = dragRef.current;
        setDrag(null);
        if (
          !current ||
          samePlace(current.to, current.from.role, current.from.index)
        )
          return;
        const piece = [...lists.text, ...lists.context].find(
          (listed) => listed.id === current.id,
        );
        if (piece) void place(piece, current.to, "[data-grip]");
      },
      onCancel: () => setDrag(null),
    });
    return () => {
      stopEscape();
      stopPointer();
    };
    // `place` and `lists` are read at the drop, as the drag began with them.
  }, [dragging, setDrag]);

  const beginDrag = (
    event: React.PointerEvent<HTMLButtonElement>,
    piece: ListedPiece,
    index: number,
  ) => {
    if (event.button !== 0 || busy) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    const measured: MeasuredList[] = ROLES.flatMap((role) => {
      const list = listRefs.current.get(role);
      if (!list) return [];
      const box = list.getBoundingClientRect();
      const midpoints = Array.from(
        list.querySelectorAll<HTMLElement>("[data-piece]"),
      )
        .filter((row) => row.dataset.piece !== piece.id)
        .map((row) => {
          const rect = row.getBoundingClientRect();
          return rect.top + rect.height / 2;
        });
      return [{ role, top: box.top, bottom: box.bottom, midpoints }];
    });
    const from = { role: piece.role, index };
    setDrag({ id: piece.id, from, to: from, lists: measured });
  };

  const clear = async (role: Role) => {
    setAsking(null);
    const result = await commands.clearCollectedRole(role);
    if (result.status === "error") {
      failed("settings.collectedContext.removeFailed", result.error);
      setRefocus(`[data-clear="${role}"]`);
      return;
    }
    setShown(result.data);
    groupRef.current?.focus();
  };

  const removeEverything = async () => {
    setAsking(null);
    const result = await commands.removeAllCollectedContext();
    if (result.status === "error") {
      failed("settings.collectedContext.removeFailed", result.error);
      setRefocus("[data-remove-all]");
      return;
    }
    setShown(result.data);
    groupRef.current?.focus();
  };

  /** Where the dragged piece would land: before which row of which list,
   * or at the end of one. */
  const dropBefore = (role: Role, index: number) =>
    drag !== null &&
    drag.to.role === role &&
    drag.to.index === index &&
    !samePlace(drag.to, drag.from.role, drag.from.index);

  const list = (role: Role) => {
    const pieces = lists[role];
    const tally =
      role === "text" ? shown?.tallies.text : shown?.tallies.context;
    const headingId = `collected-${role}-heading`;
    // The rows other than the dragged one, as the drop counts them.
    const others = pieces.filter((piece) => piece.id !== drag?.id);
    const endsHere =
      drag !== null &&
      drag.to.role === role &&
      drag.to.index >= others.length &&
      !samePlace(drag.to, drag.from.role, drag.from.index);
    return (
      <section
        key={role}
        data-collection={role}
        aria-labelledby={headingId}
        className="border-t border-line"
      >
        <div className="flex flex-wrap items-center gap-2 px-4 pt-3 pb-1">
          <h3 id={headingId} className="m-0 text-sm font-semibold text-text">
            {t(ROLE_KEYS[role].title)}
          </h3>
          {tally && tally.pieces > 0 && (
            <span className="text-xs text-ink-3 tabular-nums">
              {t("settings.collectedContext.tally", {
                pieces: piecesWord(tally.pieces),
                characters: chars(tally.chars),
              })}
            </span>
          )}
          {asking !== role && pieces.length > 0 && (
            <Button
              data-clear={role}
              type="button"
              variant="secondary"
              size="sm"
              className="ms-auto"
              onClick={() => setAsking(role)}
            >
              {t(ROLE_KEYS[role].clear)}
            </Button>
          )}
        </div>
        <p className="m-0 px-4 pb-2 text-xs text-ink-3">
          {t(ROLE_KEYS[role].hint)}
        </p>
        {role === "context" && pieces.some((piece) => piece.disabled) && (
          // A workflow's rule may disable the context that went along
          // (`context_collection::disabled`): what that means, in words.
          <p
            data-disabled-context-hint=""
            className="m-0 px-4 pb-2 text-xs text-ink-3"
          >
            {t("settings.collectedContext.contextDisabledHint")}
          </p>
        )}
        {asking === role && (
          <Question
            label={t(ROLE_KEYS[role].clear)}
            question={t("settings.collectedContext.clearQuestion", {
              pieces: piecesWord(pieces.length),
              collection: t(ROLE_KEYS[role].title),
            })}
            action={t(ROLE_KEYS[role].clear)}
            onCancel={() => {
              setAsking(null);
              setRefocus(`[data-clear="${role}"]`);
            }}
            onConfirm={() => void clear(role)}
          />
        )}
        <ul
          ref={(element) => {
            if (element) listRefs.current.set(role, element);
            else listRefs.current.delete(role);
          }}
          aria-labelledby={headingId}
          className={`m-0 min-h-10 list-none divide-y divide-line p-0 ${
            endsHere
              ? "shadow-[inset_0_-2px_0_0_var(--color-logo-primary)]"
              : ""
          }`}
        >
          {pieces.length === 0 && (
            <li className="px-4 py-2 text-sm text-ink-3">
              {t("settings.collectedContext.listEmpty")}
            </li>
          )}
          {pieces.map((piece, index) => {
            // The row's place among the others, as the drop counts it.
            const among = others.findIndex((other) => other.id === piece.id);
            return (
              <PieceRow
                key={piece.id}
                piece={piece}
                index={index}
                count={pieces.length}
                open={openId === piece.id}
                dragged={drag?.id === piece.id}
                dropBefore={among >= 0 && dropBefore(role, among)}
                busy={busy}
                onToggle={() =>
                  setOpenId((open) => (open === piece.id ? null : piece.id))
                }
                onRemove={(row) => void removeOne(piece.id, row)}
                onEnable={() => void enableOne(piece.id)}
                onMoveToOther={() =>
                  void place(
                    piece,
                    {
                      role: role === "text" ? "context" : "text",
                      index: counts[role === "text" ? "context" : "text"],
                    },
                    "[data-move-other]",
                  )
                }
                onKeyMove={(key) => {
                  const to = placeByKey(key, role, index, counts);
                  if (to) void place(piece, to, "[data-grip]");
                }}
                onDragStart={(event) => beginDrag(event, piece, index)}
              />
            );
          })}
        </ul>
      </section>
    );
  };

  return (
    <div ref={wholeRef}>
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
          <p role="status" className="sr-only">
            {announcement}
          </p>
          {!readsSelection && (
            <p className="m-0 px-4 py-3 text-sm text-ink-3">
              {osType === "linux"
                ? t("settings.collectedContext.notInThisSession")
                : t("settings.collectedContext.notOnThisSystem")}
            </p>
          )}
          {readsSelection && osType === "linux" && (
            <p className="m-0 px-4 py-3 text-sm text-ink-3">
              {t("settings.collectedContext.linuxPrimary")}
            </p>
          )}
          {shown && (
            <>
              {anything && (
                <div className="flex flex-wrap items-center gap-2 px-4 py-2">
                  <p className="m-0 me-auto min-w-0 text-xs text-ink-3">
                    {total > 1 && t("settings.collectedContext.dragHint")}
                  </p>
                  {asking !== "all" && (
                    <Button
                      data-remove-all=""
                      type="button"
                      variant="secondary"
                      size="sm"
                      onClick={() => setAsking("all")}
                    >
                      {t("settings.collectedContext.removeAll")}
                    </Button>
                  )}
                </div>
              )}
              {asking === "all" && (
                <Question
                  label={t("settings.collectedContext.removeAll")}
                  question={`${t(questionKeyOf(total), {
                    count: total,
                    n: number(total),
                  })}${
                    total > 0 && unreadable !== null
                      ? ` ${t("settings.collectedContext.fileGoesToo")}`
                      : ""
                  }`}
                  action={t("settings.collectedContext.removeAll")}
                  onCancel={() => {
                    setAsking(null);
                    setRefocus("[data-remove-all]");
                  }}
                  onConfirm={() => void removeEverything()}
                />
              )}
              {unreadable !== null && (
                <p className="m-0 px-4 pb-2 text-sm text-warning">
                  {t(unreadableKeyOf(unreadable))}
                </p>
              )}
              {readsSelection && total === 0 && unreadable === null && (
                <p className="m-0 px-4 py-3 text-sm text-ink-3">
                  {emptySentence}
                </p>
              )}
              {ROLES.map(list)}
            </>
          )}
        </div>
      </SettingsGroup>
    </div>
  );
};
