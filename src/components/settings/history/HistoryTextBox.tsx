// DanyWhere: the box a History entry shows its text in, and edits it in.
// As tall as its text up to a maximum per kind of entry (the newest, the
// others); beyond it the box scrolls inside, under the pointer, and the list
// scrolls on once the box reaches its end. The grip at its bottom edge sets
// that maximum for every box of the kind; a double-click on it goes back to
// the default. A click into the text edits it. For the keyboard, screen
// readers and scripts a hidden button named like the edit field sits next to
// the text, as in Atlassian's inline edit: Tab reaches it, Enter or Space
// press it, and the box shows its focus ring; the text itself stays plain
// text. The logic lives in `historyBox.ts`.
import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSettingsStore } from "@/stores/settingsStore";
import { Highlighted } from "../../ui/Highlighted";
import {
  FALLBACK_METRICS,
  activatesEditing,
  boxHeightSetting,
  boxKind,
  boxMetrics,
  boxSize,
  dragHeight,
  editBoxHeight,
  fitEditBoxHeight,
  heightOnRelease,
  maxBoxHeight,
  returnsFocusAfterEditing,
  scrollToShow,
} from "./historyBox";

export interface HistoryTextBoxProps {
  /** The text shown while not editing. */
  text: string;
  /** Where the search matches `text` (`matchRanges`); the box scrolls the
   * first match into view when it is hidden. */
  highlights: [number, number][];
  /** The first entry of the list shown: its own default (8 lines instead
   * of 4) and its own dragged height. */
  newest: boolean;
  /** Beside the list, where there is room for more lines (12). */
  beside?: boolean;
  /** Edit mode: a textarea in the same box, at the box's height. */
  editing?: boolean;
  /** The textarea's text while editing. */
  draft?: string;
  onDraftChange?: (draft: string) => void;
  /** Keys in the textarea (e.g. Escape, ⌘↩). */
  onKeyDown?: (event: React.KeyboardEvent<HTMLTextAreaElement>) => void;
  /** A click on the shown text that selected nothing (a drag that selects
   * text doesn't count), or a press of the hidden edit button. `caret` is
   * where in `text` it was clicked, the end for the button; editing that
   * starts right after it puts the caret there. While set, the box has
   * that button. */
  onActivate?: (caret: number) => void;
  /** The accessible name of the textarea and of the hidden edit button. */
  editLabel?: string;
  /** Classes added to the text and the textarea, e.g. `italic`. */
  className?: string;
}

/** Where in `container`'s text the point `node`/`offset` lies. */
const textOffset = (
  container: HTMLElement,
  node: Node | null,
  offset: number,
): number | null => {
  if (!node || !container.contains(node)) return null;
  const range = document.createRange();
  range.selectNodeContents(container);
  range.setEnd(node, offset);
  return range.toString().length;
};

/** Where in `container`'s text a click at `x`/`y` put the caret. */
const clickedOffset = (
  container: HTMLElement,
  x: number,
  y: number,
): number | null => {
  const selection = window.getSelection();
  if (selection && selection.rangeCount > 0) {
    const found = textOffset(
      container,
      selection.focusNode,
      selection.focusOffset,
    );
    if (found !== null) return found;
  }
  const point = document.caretRangeFromPoint?.(x, y);
  return point
    ? textOffset(container, point.startContainer, point.startOffset)
    : null;
};

const BOX =
  "relative block w-full overflow-y-auto rounded-md border px-2 py-1.5 text-sm text-text whitespace-pre-wrap break-words";

/** Measures `area`'s natural height (content + padding + borders) without
 * letting its current inline `height` inflate `scrollHeight`. */
const textareaContentHeight = (area: HTMLTextAreaElement): number => {
  const previousHeight = area.style.height;
  const previousScrollTop = area.scrollTop;
  const borders = area.offsetHeight - area.clientHeight;
  area.style.height = "0px";
  const contentHeight = area.scrollHeight + borders;
  area.style.height = previousHeight;
  area.scrollTop = previousScrollTop;
  return contentHeight;
};

export const HistoryTextBox: React.FC<HistoryTextBoxProps> = ({
  text,
  highlights,
  newest,
  beside = false,
  editing = false,
  draft = "",
  onDraftChange,
  onKeyDown,
  onActivate,
  editLabel,
  className = "",
}) => {
  const { t } = useTranslation();
  const kind = boxKind(newest);
  const setting = boxHeightSetting(kind);
  const stored = useSettingsStore((state) => state.settings?.[setting] ?? null);
  const updateSetting = useSettingsStore((state) => state.updateSetting);

  const viewRef = useRef<HTMLDivElement>(null);
  const areaRef = useRef<HTMLTextAreaElement>(null);
  const editButtonRef = useRef<HTMLButtonElement>(null);
  const [metrics, setMetrics] = useState(FALLBACK_METRICS);
  // The height while the grip is dragged; null otherwise.
  const [dragged, setDragged] = useState<number | null>(null);
  const drag = useRef<{ startY: number; startHeight: number } | null>(null);
  // The shown box's last height and the scroll position of either field,
  // so editing starts at the same height and place and returns there.
  const viewHeight = useRef(0);
  const scrollTop = useRef(0);
  const pendingCaret = useRef<number | null>(null);
  const press = useRef<{ x: number; y: number; onScrollbar: boolean } | null>(
    null,
  );

  // The edit field's height, set when editing starts (during render, so
  // the textarea never shows at another height). A box that starts out
  // editing has no shown height yet; the layout effect below fits it to its
  // text before paint.
  const [wasEditing, setWasEditing] = useState(editing);
  const [editHeight, setEditHeight] = useState(() =>
    maxBoxHeight(kind, stored, FALLBACK_METRICS, beside),
  );
  const needsInitialFit = useRef(editing);
  const userDraggedThisEdit = useRef(false);
  if (editing !== wasEditing) {
    setWasEditing(editing);
    if (editing) {
      userDraggedThisEdit.current = false;
      if (viewHeight.current > 0) {
        needsInitialFit.current = false;
        setEditHeight(editBoxHeight(viewHeight.current, metrics));
      } else {
        needsInitialFit.current = true;
      }
    } else {
      userDraggedThisEdit.current = false;
      needsInitialFit.current = false;
    }
  }

  const maxHeight = maxBoxHeight(kind, stored, metrics, beside);
  const size = boxSize({ editing, dragged, maxHeight, editHeight });

  useLayoutEffect(() => {
    const element = viewRef.current ?? areaRef.current;
    if (!element) return;
    const measured = boxMetrics(getComputedStyle(element));
    setMetrics((previous) =>
      previous.lineHeight === measured.lineHeight &&
      previous.chrome === measured.chrome
        ? previous
        : measured,
    );
  }, []);

  // Whether the last press while editing was a key or the pointer, so only
  // a key that ends the edit brings the focus back to the box.
  const lastPressByKey = useRef(false);
  useEffect(() => {
    if (!editing) return;
    lastPressByKey.current = false;
    const byKey = () => {
      lastPressByKey.current = true;
    };
    const byPointer = () => {
      lastPressByKey.current = false;
    };
    document.addEventListener("keydown", byKey, true);
    document.addEventListener("pointerdown", byPointer, true);
    return () => {
      document.removeEventListener("keydown", byKey, true);
      document.removeEventListener("pointerdown", byPointer, true);
    };
  }, [editing]);

  // Each field takes over the other's scroll position; the edit field
  // also the caret where the text was clicked, and the focus when editing
  // begins in this box, not when an entry being corrected shows again (the
  // arrow keys pass it in the list, a search gives it back); and the edit
  // button the focus back when a key ended the edit (Escape, ⌘↩, Enter on
  // Save or Cancel), so the keyboard goes on from the entry instead of the
  // window's start.
  const editedBefore = useRef(editing);
  useLayoutEffect(() => {
    const beganEditing = !editedBefore.current && editing;
    const endedEditing = editedBefore.current && !editing;
    editedBefore.current = editing;
    if (editing) {
      const area = areaRef.current;
      if (!area) return;
      area.scrollTop = scrollTop.current;
      const caret = Math.min(
        pendingCaret.current ?? area.value.length,
        area.value.length,
      );
      pendingCaret.current = null;
      if (beganEditing) area.focus({ preventScroll: true });
      area.setSelectionRange(caret, caret);
    } else if (viewRef.current) {
      const view = viewRef.current;
      view.scrollTop = scrollTop.current;
      const active = document.activeElement;
      if (
        returnsFocusAfterEditing({
          endedEditing,
          nothingFocused: active === null || active === document.body,
          byKey: lastPressByKey.current,
        })
      ) {
        editButtonRef.current?.focus({ preventScroll: true });
      }
    }
  }, [editing]);

  useLayoutEffect(() => {
    const view = viewRef.current;
    if (!view || editing) return;
    const measure = () => {
      viewHeight.current = view.getBoundingClientRect().height;
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(view);
    return () => observer.disconnect();
  }, [editing]);

  // Fit the edit field to its text when mounting already editing (switching
  // entries and back, or opening a draft after a window resize), when
  // `beside` changes its line limit, and when its width changes — unless
  // the person dragged the grip during this edit.
  const lastAreaWidth = useRef<number | null>(null);
  const prevBeside = useRef(beside);
  useLayoutEffect(() => {
    if (!editing) {
      lastAreaWidth.current = null;
      prevBeside.current = beside;
      return;
    }
    const area = areaRef.current;
    if (!area) return;
    const fit = () => {
      const measured = boxMetrics(getComputedStyle(area));
      const max = maxBoxHeight(kind, stored, measured, beside);
      const fitted = fitEditBoxHeight(
        textareaContentHeight(area),
        max,
        measured,
      );
      setEditHeight((previous) => (previous === fitted ? previous : fitted));
    };
    const besideChanged = prevBeside.current !== beside;
    prevBeside.current = beside;
    if (
      needsInitialFit.current ||
      (besideChanged && !userDraggedThisEdit.current)
    ) {
      needsInitialFit.current = false;
      fit();
    }
    lastAreaWidth.current = area.clientWidth;
    const observer = new ResizeObserver(() => {
      const width = area.clientWidth;
      if (width === lastAreaWidth.current) return;
      lastAreaWidth.current = width;
      if (!userDraggedThisEdit.current) fit();
    });
    observer.observe(area);
    return () => observer.disconnect();
  }, [editing, beside, kind, stored]);

  // A search match the box hides is scrolled into view.
  useLayoutEffect(() => {
    const view = viewRef.current;
    if (!view || editing || highlights.length === 0) return;
    const mark = view.querySelector("mark");
    if (!mark) return;
    const target = scrollToShow({
      top: mark.offsetTop,
      height: mark.offsetHeight,
      scrollTop: view.scrollTop,
      clientHeight: view.clientHeight,
    });
    if (target !== null) view.scrollTop = target;
  }, [highlights, editing]);

  // A box that goes away mid-drag (the list changed) gives the cursor back.
  useEffect(
    () => () => {
      if (drag.current) document.body.style.removeProperty("cursor");
    },
    [],
  );

  const field = () => (editing ? areaRef.current : viewRef.current);

  const endDrag = () => {
    drag.current = null;
    setDragged(null);
    document.body.style.removeProperty("cursor");
  };

  const handlePointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    const element = field();
    if (event.button !== 0 || !element) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = {
      startY: event.clientY,
      startHeight: element.getBoundingClientRect().height,
    };
    document.body.style.cursor = "ns-resize";
  };

  const handlePointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    const current = drag.current;
    if (!current) return;
    setDragged(
      dragHeight(current.startHeight, current.startY, event.clientY, metrics),
    );
  };

  const handlePointerUp = (event: React.PointerEvent<HTMLDivElement>) => {
    const current = drag.current;
    if (!current) return;
    const height = heightOnRelease(
      current.startY,
      event.clientY,
      dragHeight(current.startHeight, current.startY, event.clientY, metrics),
    );
    endDrag();
    if (height === null) return;
    if (editing) {
      userDraggedThisEdit.current = true;
      setEditHeight(height);
    }
    void updateSetting(setting, height);
  };

  // A double-click puts the kind back to its default. Read from the click's
  // count: `pointerdown` is cancelled (no text selection, the edit field
  // keeps the focus), which may cost the `dblclick` event, never `click`.
  const handleClick = (event: React.MouseEvent<HTMLDivElement>) => {
    if (event.detail !== 2) return;
    void updateSetting(setting, null);
    const area = areaRef.current;
    if (editing && area) {
      // The edit field shrinks to its text, up to the default lines.
      userDraggedThisEdit.current = false;
      setEditHeight(
        fitEditBoxHeight(
          textareaContentHeight(area),
          maxBoxHeight(kind, null, metrics, beside),
          metrics,
        ),
      );
    }
  };

  const handleMouseDown = (event: React.MouseEvent<HTMLDivElement>) => {
    const view = event.currentTarget;
    const rect = view.getBoundingClientRect();
    press.current = {
      x: event.clientX,
      y: event.clientY,
      // Right of or below the content: a classic scroll bar.
      onScrollbar:
        event.clientX - rect.left >= view.clientLeft + view.clientWidth ||
        event.clientY - rect.top >= view.clientTop + view.clientHeight,
    };
  };

  const handleMouseUp = (event: React.MouseEvent<HTMLDivElement>) => {
    const pressed = press.current;
    press.current = null;
    if (!pressed || !onActivate) return;
    const selection = window.getSelection();
    const click = {
      button: event.button,
      collapsed: !selection || selection.isCollapsed,
      distance: Math.hypot(
        event.clientX - pressed.x,
        event.clientY - pressed.y,
      ),
      onScrollbar: pressed.onScrollbar,
    };
    if (!activatesEditing(click)) return;
    const view = event.currentTarget;
    activate(
      view,
      clickedOffset(view, event.clientX, event.clientY) ?? text.length,
    );
  };

  // The hidden edit button (Enter, Space, a screen reader) edits with the
  // caret at the end of the text.
  const handleEditButton = () => {
    const view = viewRef.current;
    if (view) activate(view, text.length);
  };

  const activate = (view: HTMLDivElement, caret: number) => {
    pendingCaret.current = caret;
    scrollTop.current = view.scrollTop;
    viewHeight.current = view.getBoundingClientRect().height;
    onActivate?.(caret);
  };

  const gripTitle =
    kind === "newest"
      ? t("settings.history.box.resizeNewest")
      : t("settings.history.box.resizeOther");

  return (
    <div className="group/box relative w-full">
      {editing ? (
        <textarea
          ref={areaRef}
          value={draft}
          onChange={(event) => onDraftChange?.(event.target.value)}
          onKeyDown={onKeyDown}
          onScroll={(event) => {
            scrollTop.current = event.currentTarget.scrollTop;
          }}
          aria-label={editLabel}
          style={size}
          className={`${BOX} resize-none bg-wash border-logo-primary focus:outline-none ${className}`}
        />
      ) : (
        <>
          {/* Before the text, so the box can show its focus (`peer`). */}
          {onActivate && (
            <button
              ref={editButtonRef}
              type="button"
              aria-label={editLabel}
              onClick={handleEditButton}
              className="peer sr-only"
            />
          )}
          <div
            ref={viewRef}
            onMouseDown={handleMouseDown}
            onMouseUp={handleMouseUp}
            onScroll={(event) => {
              scrollTop.current = event.currentTarget.scrollTop;
            }}
            style={size}
            className={`${BOX} select-text cursor-text border-line hover:border-line-strong transition-colors peer-focus-visible:ring-1 peer-focus-visible:ring-logo-primary ${className}`}
          >
            <Highlighted text={text} ranges={highlights} />
          </div>
        </>
      )}
      <div
        role="separator"
        aria-orientation="horizontal"
        aria-label={gripTitle}
        title={gripTitle}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={endDrag}
        onClick={handleClick}
        className={`group/grip absolute inset-x-0 -bottom-1 h-2.5 flex items-center justify-center cursor-ns-resize touch-none transition-opacity ${
          dragged !== null
            ? "opacity-100"
            : "opacity-0 group-hover/box:opacity-100"
        }`}
      >
        <span
          className={`h-1 w-10 rounded-full transition-colors ${
            dragged !== null
              ? "bg-logo-primary"
              : "bg-line-strong group-hover/grip:bg-logo-primary"
          }`}
        />
      </div>
    </div>
  );
};
