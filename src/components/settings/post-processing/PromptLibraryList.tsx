// DanyWhere: the prompt library as an editable list (idea 1, E2). Each
// prompt is one row (sidecar qa 2026-12-02_2350, V4): its name, the length
// of its text and a pencil that opens the editor under the row; a prompt
// that runs alone says so in a badge, and so does one with something begun
// and not saved. "Active" decides whether it runs, and
// the active ones carry their number (1, 2, 3 …), the order they run in. Entries move by dragging
// their handle (pointer events: Tauri's file drop, on by default, turns
// HTML5 drag and drop off on Windows), with ↑/↓ while the handle has the
// focus, or, for an active prompt, by typing its new place into its number
// (`PlaceField`), which moves it with the same `moved` a drag drops with.
//
// A controlled component: it shows `prompts` in `order` and reports a new
// order through `onOrderChange`, so it can edit any profile's order (or the
// defaults'); the library itself changes through the callbacks.
import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { GripVertical, Pencil } from "lucide-react";
import type { LLMPrompt, PromptOrderEntry } from "@/bindings";
import { Textarea } from "@/components/ui";
import { useSettingsScope } from "@/components/settings/profiles/scope/SettingsScope";
import { useScopedDraft } from "@/hooks/useScopedDraft";
import { NO_PLACE } from "@/stores/scopedDraftStore";
import type { PromptDraft } from "@/stores/promptUndoStore";
import { Alert } from "../../ui/Alert";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";
import { Tooltip } from "../../ui/Tooltip";
import { PromptAlong } from "./PromptAlong";
import {
  discardPromptDraft,
  draftName,
  NEW_PROMPT,
  OPEN_PROMPT,
  promptDraftIs,
  setPromptDraft,
  storedDraft,
  usePromptUnsaved,
} from "./promptUndo";
import { followPointer } from "@/lib/dragCancel";
import { titleWhenCut } from "@/lib/cutText";
import { cancelOnEscape } from "@/lib/escapeLayers";
import {
  dropIndex,
  isNameTaken,
  moved,
  movedBy,
  movedToPlace,
  normalizedOrder,
  parsePlace,
  promptRows,
  runsAlone,
  withActive,
} from "@/lib/promptLibrary";

export interface PromptLibraryListProps {
  /** The library, shared by all profiles. */
  prompts: LLMPrompt[];
  /** Which prompts are active, and the order of the whole list. */
  order: PromptOrderEntry[];
  onOrderChange: (order: PromptOrderEntry[]) => void;
  /** Saves a prompt's name and text; whether it was saved. */
  onSave: (id: string, name: string, text: string) => Promise<boolean>;
  /** Adds a prompt at the end; whether it was added. */
  onCreate: (name: string, text: string) => Promise<boolean>;
  /** Deletes a prompt, after asking where it is active. */
  onDelete: (prompt: LLMPrompt) => Promise<void>;
}

/**
 * An active prompt's number as a field: click it or reach it with Tab, type
 * the place, and Enter asks to move it there (`onPlace`). Escape, and
 * leaving the field without Enter, show the number again and move nothing.
 */
const PlaceField = React.forwardRef<
  HTMLInputElement,
  { number: number; name: string; onPlace: (text: string) => void }
>(({ number, name, onPlace }, ref) => {
  const { t } = useTranslation();
  // What is typed while the field has the focus; `null` shows the number.
  const [draft, setDraft] = useState<string | null>(null);
  const label = t("settings.postProcessing.prompts.library.place", { name });
  return (
    <input
      data-saves-on-blur
      ref={ref}
      type="text"
      inputMode="numeric"
      autoComplete="off"
      spellCheck={false}
      value={draft ?? String(number)}
      aria-label={label}
      title={t("settings.postProcessing.prompts.library.placeTip")}
      onFocus={(event) => event.currentTarget.select()}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => setDraft(null)}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          const typed = draft;
          setDraft(null);
          if (typed !== null) onPlace(typed);
        } else if (event.key === "Escape" && draft !== null) {
          // Only the field's own Escape: without a draft it is the page's.
          event.preventDefault();
          event.stopPropagation();
          setDraft(null);
        }
      }}
      className="w-6 shrink-0 rounded border border-transparent bg-transparent px-0.5 text-end text-sm font-semibold tabular-nums hover:border-line-strong focus:border-logo-primary focus:outline-none"
    />
  );
});
PlaceField.displayName = "PlaceField";

/** Says of a prompt that what is begun in its editor isn't saved; the button
 * that opens the editor is described by it (`id`). */
const UnsavedBadge: React.FC<{ id: string }> = ({ id }) => {
  const { t } = useTranslation();
  return (
    <span
      id={id}
      className="shrink-0 whitespace-nowrap rounded-full bg-wash px-2 py-0.5 text-xs font-medium text-ink-2"
    >
      {t("settings.postProcessing.prompts.library.unsaved")}
    </span>
  );
};

interface Drag {
  from: number;
  to: number;
  /** The rows' vertical middles when the drag began. */
  midpoints: number[];
  /** The whole order when the drag began, which the drop rearranges. */
  order: PromptOrderEntry[];
}

export const PromptLibraryList: React.FC<PromptLibraryListProps> = ({
  prompts,
  order,
  onOrderChange,
  onSave,
  onCreate,
  onDelete,
}) => {
  const { t } = useTranslation();
  const inDefaults = useSettingsScope()?.kind === "defaults";
  // Which editor is open, and what is begun in it, are the library's as the
  // prompts are: every profile's page shows them, and they stay while
  // another prompt's editor or another page does.
  const [open, setOpen] = useScopedDraft<string | null>(OPEN_PROMPT, null, {
    place: NO_PLACE,
  });
  const editedPrompt = prompts.find((prompt) => prompt.id === open) ?? null;
  const [begun] = useScopedDraft<PromptDraft | null>(
    draftName(editedPrompt?.id ?? null),
    null,
    { place: NO_PLACE },
  );
  const draft = begun ?? storedDraft(editedPrompt);
  const editing = editedPrompt !== null || open === NEW_PROMPT;
  const change = (part: Partial<PromptDraft>) =>
    setPromptDraft(editedPrompt, { ...draft, ...part });
  const isUnsaved = usePromptUnsaved();
  const badgeId = useId();
  const [busy, setBusy] = useState(false);
  const [drag, setDragState] = useState<Drag | null>(null);
  // The window's listeners read the drag here, so a move and a release in
  // the same frame never see a stale one.
  const dragRef = useRef<Drag | null>(null);
  const setDrag = useCallback((next: Drag | null) => {
    dragRef.current = next;
    setDragState(next);
  }, []);
  const rowRefs = useRef<(HTMLLIElement | null)[]>([]);
  const dragging = drag !== null;
  // The active prompts' place fields by id, the prompt whose field gets the
  // focus back once its move shows, and what a screen reader hears of it.
  const placeRefs = useRef(new Map<string, HTMLInputElement>());
  const [placed, setPlaced] = useState<{ id: string; number: number } | null>(
    null,
  );
  const [announcement, setAnnouncement] = useState("");

  // While a prompt is dragged, the window hears the pointer and Escape. The
  // rows show the new order meanwhile, and dragged down, the dragged row's
  // own node moves, which drops the handle's pointer capture, so a handler
  // on the handle never got the release (qa 2026-11-22_0233, point 10).
  // Escape ends the drag and leaves the order as it was: the pressed handle
  // has no keyboard focus in WebKit.
  useEffect(() => {
    if (!dragging) return;
    const stopEscape = cancelOnEscape(window, () => setDrag(null));
    const stopPointer = followPointer(window, {
      onMove: (clientY) => {
        const current = dragRef.current;
        if (!current) return;
        const to = dropIndex(clientY, current.midpoints, current.from);
        if (to !== current.to) setDrag({ ...current, to });
      },
      onEnd: () => {
        const current = dragRef.current;
        setDrag(null);
        if (current && current.from !== current.to) {
          onOrderChange(moved(current.order, current.from, current.to));
        }
      },
      onCancel: () => setDrag(null),
    });
    return () => {
      stopEscape();
      stopPointer();
    };
  }, [dragging, setDrag, onOrderChange]);

  const fullOrder = normalizedOrder(prompts, order);

  // After a typed move the focus stays on the moved prompt's number and its
  // row comes into view, once the order shown has it in its new place (the
  // page saves it first).
  const placedNow =
    placed === null
      ? null
      : (promptRows(prompts, fullOrder).find(
          (row) => row.prompt.id === placed.id,
        )?.number ?? null);
  useEffect(() => {
    if (placed === null || placedNow !== placed.number) return;
    const input = placeRefs.current.get(placed.id);
    setPlaced(null);
    if (!input) return;
    if (document.activeElement !== input) input.focus();
    input.closest("li")?.scrollIntoView({ block: "nearest" });
  }, [placed, placedNow]);

  const shownOrder = drag ? moved(fullOrder, drag.from, drag.to) : fullOrder;
  const rows = promptRows(prompts, shownOrder);
  const draggedId = drag ? fullOrder[drag.from]?.id : null;
  const anyActive = rows.some((row) => row.active);

  const nameTaken = isNameTaken(prompts, draft.name, editedPrompt?.id);
  const canSave =
    !busy &&
    draft.name.trim() !== "" &&
    draft.text.trim() !== "" &&
    !nameTaken &&
    (editedPrompt === null ||
      draft.name.trim() !== editedPrompt.name ||
      draft.text.trim() !== editedPrompt.prompt.trim());

  const save = async () => {
    if (!canSave || !editing) return;
    setBusy(true);
    try {
      const saved =
        editedPrompt === null
          ? await onCreate(draft.name.trim(), draft.text.trim())
          : await onSave(editedPrompt.id, draft.name.trim(), draft.text.trim());
      // What was typed on while it was being stored stays begun.
      if (saved && promptDraftIs(editedPrompt, draft)) {
        setPromptDraft(editedPrompt, null);
        setOpen((now) => (now === open ? null : now));
      }
    } finally {
      setBusy(false);
    }
  };

  /** "Cancel": what was begun can be had back for ten seconds. */
  const cancel = () => {
    discardPromptDraft(editedPrompt);
    setOpen(null);
  };

  const remove = async (prompt: LLMPrompt) => {
    setBusy(true);
    try {
      await onDelete(prompt);
    } finally {
      setBusy(false);
    }
  };

  // Dragging starts on the handle; the window follows it from there.
  const beginDrag = (
    event: React.PointerEvent<HTMLButtonElement>,
    index: number,
  ) => {
    if (event.button !== 0 || editing) return;
    event.preventDefault();
    // While the capture holds, a release outside the window still comes; it
    // bubbles up to the window's listener like every other.
    event.currentTarget.setPointerCapture(event.pointerId);
    const midpoints = fullOrder.map((_, i) => {
      const rect = rowRefs.current[i]?.getBoundingClientRect();
      return rect ? rect.top + rect.height / 2 : 0;
    });
    setDrag({ from: index, to: index, midpoints, order: fullOrder });
  };

  const moveWithKeys = (
    event: React.KeyboardEvent<HTMLButtonElement>,
    id: string,
  ) => {
    const delta =
      event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
    if (delta === 0) return;
    event.preventDefault();
    const next = movedBy(fullOrder, id, delta);
    if (next !== fullOrder) onOrderChange(next);
  };

  const moveToPlace = (prompt: LLMPrompt, typed: string) => {
    const place = parsePlace(typed);
    if (place === null) return;
    const next = movedToPlace(fullOrder, prompt.id, place);
    if (next === fullOrder) return;
    onOrderChange(next);
    const number =
      promptRows(prompts, next).find((row) => row.prompt.id === prompt.id)
        ?.number ?? place;
    setPlaced({ id: prompt.id, number });
    setAnnouncement(
      t("settings.postProcessing.prompts.library.movedTo", {
        name: prompt.name,
        place: number,
      }),
    );
  };

  const editor = (prompt: LLMPrompt | null) => (
    <div className="space-y-3">
      <div className="space-y-2 flex flex-col">
        <label className="text-sm font-semibold">
          {t("settings.postProcessing.prompts.promptLabel")}
        </label>
        <Input
          type="text"
          value={draft.name}
          onChange={(e) => change({ name: e.target.value })}
          placeholder={t(
            "settings.postProcessing.prompts.promptLabelPlaceholder",
          )}
          variant="compact"
        />
        {nameTaken && (
          <Alert variant="warning">
            {t("settings.postProcessing.prompts.library.nameTaken", {
              name: draft.name.trim(),
            })}
          </Alert>
        )}
      </div>
      <div className="space-y-2 flex flex-col">
        <label className="text-sm font-semibold">
          {t("settings.postProcessing.prompts.promptInstructions")}
        </label>
        <Textarea
          value={draft.text}
          onChange={(e) => change({ text: e.target.value })}
          placeholder={t("settings.postProcessing.prompts.frame.placeholder")}
        />
        <PromptAlong prompt={draft.text} />
      </div>
      <div className="flex gap-2 pt-1">
        <Button onClick={save} variant="primary" size="md" disabled={!canSave}>
          {prompt
            ? t("settings.postProcessing.prompts.updatePrompt")
            : t("settings.postProcessing.prompts.createPrompt")}
        </Button>
        <Button onClick={cancel} variant="secondary" size="md">
          {t("settings.postProcessing.prompts.cancel")}
        </Button>
        {prompt && (
          <Button
            onClick={() => remove(prompt)}
            variant="danger-ghost"
            size="md"
            disabled={busy || prompts.length <= 1}
            className="ms-auto"
          >
            {t("settings.postProcessing.prompts.deletePrompt")}
          </Button>
        )}
      </div>
    </div>
  );

  return (
    <div className="space-y-3">
      {prompts.length === 0 && (
        <p className="text-sm text-ink-3">
          {t("settings.postProcessing.prompts.library.empty")}
        </p>
      )}
      {prompts.length > 0 && !anyActive && (
        <Alert variant="warning">
          {inDefaults
            ? t("settings.postProcessing.prompts.library.noActiveInDefaults")
            : t("settings.postProcessing.prompts.library.noActive")}
        </Alert>
      )}
      <p role="status" className="sr-only">
        {announcement}
      </p>
      <ul className="space-y-2">
        {rows.map((row, index) => {
          const { prompt } = row;
          const isEditing = editedPrompt?.id === prompt.id;
          const unsaved = isUnsaved(prompt.id);
          return (
            <li
              key={prompt.id}
              ref={(element) => {
                rowRefs.current[index] = element;
              }}
              className={`rounded-md border border-line px-2 py-1 space-y-2 ${
                draggedId === prompt.id ? "opacity-60 bg-wash" : ""
              }`}
            >
              <div className="flex items-center gap-2 min-w-0 min-h-8 narrow:flex-wrap">
                <button
                  type="button"
                  className="touch-none cursor-grab active:cursor-grabbing rounded p-1 text-ink-3 hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
                  aria-label={t(
                    "settings.postProcessing.prompts.library.move",
                    {
                      name: prompt.name,
                    },
                  )}
                  title={t("settings.postProcessing.prompts.library.move", {
                    name: prompt.name,
                  })}
                  // Not while dragging, so `index` is the row's place in
                  // `fullOrder`.
                  onPointerDown={(event) => beginDrag(event, index)}
                  onKeyDown={(event) => moveWithKeys(event, prompt.id)}
                >
                  <GripVertical className="h-4 w-4" />
                </button>
                {row.number !== null ? (
                  <PlaceField
                    ref={(element) => {
                      if (element) placeRefs.current.set(prompt.id, element);
                      else placeRefs.current.delete(prompt.id);
                    }}
                    number={row.number}
                    name={prompt.name}
                    onPlace={(typed) => moveToPlace(prompt, typed)}
                  />
                ) : (
                  <span
                    className="w-6 shrink-0 border border-transparent px-0.5 text-end text-sm font-semibold tabular-nums"
                    aria-hidden={row.number === null}
                  >
                    {row.number ?? ""}
                  </span>
                )}
                <label className="flex shrink-0 items-center gap-1 text-xs text-ink-3">
                  <input
                    type="checkbox"
                    checked={row.active}
                    onChange={(event) =>
                      onOrderChange(
                        withActive(fullOrder, prompt.id, event.target.checked),
                      )
                    }
                    aria-label={t(
                      "settings.postProcessing.prompts.library.activeFor",
                      { name: prompt.name },
                    )}
                  />
                  {t("settings.postProcessing.prompts.library.active")}
                </label>
                <span
                  data-may-cut=""
                  onMouseEnter={(event) => titleWhenCut(event)}
                  className="min-w-0 truncate text-sm font-semibold narrow:-order-1 narrow:basis-full"
                >
                  {prompt.name}
                </span>
                <span className="ms-auto shrink-0 text-xs text-ink-3 tabular-nums">
                  {t("settings.postProcessing.prompts.library.length", {
                    count: prompt.prompt.length,
                  })}
                </span>
                {unsaved && <UnsavedBadge id={`${badgeId}-${index}`} />}
                {runsAlone(prompts, fullOrder, prompt.id) && (
                  <Tooltip
                    text={t(
                      "settings.postProcessing.prompts.library.runsAlone",
                    )}
                    showOnPress
                    explains
                  >
                    {/* A button that only explains, as an info button
                        does: named by its word, described by its text. */}
                    <button
                      type="button"
                      className="shrink-0 cursor-help whitespace-nowrap rounded-full bg-warning-wash px-2 py-0.5 text-xs font-medium text-warning focus:outline-none focus-visible:ring-1 focus-visible:ring-warning"
                    >
                      {t(
                        "settings.postProcessing.prompts.library.runsAloneBadge",
                      )}
                    </button>
                  </Tooltip>
                )}
                <button
                  type="button"
                  data-edits-prompt={prompt.id}
                  onClick={() => setOpen(isEditing ? null : prompt.id)}
                  disabled={busy}
                  aria-expanded={isEditing}
                  aria-describedby={unsaved ? `${badgeId}-${index}` : undefined}
                  aria-label={t(
                    "settings.postProcessing.prompts.library.edit",
                    {
                      name: prompt.name,
                    },
                  )}
                  title={t("settings.postProcessing.prompts.library.edit", {
                    name: prompt.name,
                  })}
                  className={`shrink-0 rounded p-1 hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary cursor-pointer disabled:cursor-not-allowed ${
                    isEditing ? "text-logo-primary" : "text-ink-3"
                  }`}
                >
                  <Pencil className="h-4 w-4" aria-hidden="true" />
                </button>
              </div>
              {isEditing && <div className="pb-2">{editor(prompt)}</div>}
            </li>
          );
        })}
      </ul>
      {open === NEW_PROMPT ? (
        <div className="rounded-md border border-line p-2">{editor(null)}</div>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <Button
            onClick={() => setOpen(NEW_PROMPT)}
            variant="primary"
            size="md"
            disabled={busy}
            aria-describedby={isUnsaved(null) ? `${badgeId}-new` : undefined}
          >
            {t("settings.postProcessing.prompts.createNew")}
          </Button>
          {isUnsaved(null) && <UnsavedBadge id={`${badgeId}-new`} />}
        </div>
      )}
    </div>
  );
};
