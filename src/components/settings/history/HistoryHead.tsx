// DanyWhere: the head of the page History, on one line whatever the
// window's width and the language: the title with the manual's chapter, the
// choice of the view (narrow form only), the page's buttons and the ways to
// the editor and the settings, whose texts give way one after the other where they
// don't fit (`headButtons.ts`).
import React, { useCallback, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  FilePlus,
  FolderOpen,
  PencilLine,
  Settings,
  Trash2,
} from "lucide-react";
import { commands } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { editorKeys, settingsKeys } from "@/lib/windowKeys";
import { MANUAL_PAGES } from "@/lib/manual";
import { Button } from "../../ui/Button";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import {
  GIVES_WAY,
  textsShown,
  type HeadButton,
  type TextsShown,
} from "./headButtons";
import type { HistoryView } from "./historyRow";
import { HistoryViewSwitch } from "./HistoryViewSwitch";

const ALL_SHOWN: TextsShown = {
  folder: true,
  clear: true,
  transcribe: true,
  editor: true,
  settings: true,
};

const same = (a: TextsShown, b: TextsShown) =>
  GIVES_WAY.every((name) => a[name] === b[name]);

const width = (element: Element): number =>
  element.getBoundingClientRect().width;

const pixels = (value: string): number => parseFloat(value) || 0;

/** Measures the head as it is drawn. A text that isn't shown is still there
 * for a screen reader (`sr-only`), in a box of one pixel whose content keeps
 * its width, so what it would take is known without showing it. */
const measured = (head: HTMLElement, was: TextsShown): TextsShown => {
  const style = getComputedStyle(head);
  const room =
    head.clientWidth - pixels(style.paddingLeft) - pixels(style.paddingRight);
  const [start, end] = head.children;
  const texts = { folder: 0, clear: 0, transcribe: 0, editor: 0, settings: 0 };
  let shownTexts = 0;
  for (const name of GIVES_WAY) {
    const button = end.querySelector(`[data-head-button="${name}"]`);
    const text = button?.querySelector("span");
    if (!button || !text) continue;
    texts[name] = text.scrollWidth + pixels(getComputedStyle(button).columnGap);
    if (!text.classList.contains("sr-only")) shownTexts += texts[name];
  }
  const rest = width(start) + pixels(style.columnGap) + width(end) - shownTexts;
  return textsShown(room, rest, texts, was);
};

const HeadButtonView: React.FC<{
  name: HeadButton;
  onClick: () => void;
  label: string;
  icon: React.ComponentType<{ className?: string }>;
  showsText: boolean;
  /** Said with the label when one points at it. */
  keys?: string;
}> = ({ name, onClick, label, icon: Icon, showsText, keys }) => (
  <Button
    data-head-button={name}
    onClick={onClick}
    variant="secondary"
    size="sm"
    className="flex shrink-0 items-center gap-2"
    title={keys ? `${label} (${keys})` : label}
  >
    <Icon className="w-4 h-4 shrink-0" />
    <span className={showsText ? "whitespace-nowrap" : "sr-only"}>{label}</span>
  </Button>
);

export const HistoryHead: React.FC<{
  view: HistoryView;
  /** `null` in the wide form, where one entry is open beside the list. */
  onView: ((view: HistoryView) => void) | null;
  onTranscribeFile: () => void;
  onClear: () => void;
  onOpenFolder: () => void;
}> = ({ view, onView, onTranscribeFile, onClear, onOpenFolder }) => {
  const { t } = useTranslation();
  const osType = useOsType();
  const head = useRef<HTMLDivElement>(null);
  const [shown, setShown] = useState(ALL_SHOWN);
  const look = useCallback(() => {
    if (!head.current) return;
    const now = measured(head.current, shown);
    if (!same(shown, now)) setShown(now);
  }, [shown]);
  // After each drawing, before it is painted: another language or form has
  // other widths.
  useLayoutEffect(look);
  useLayoutEffect(() => {
    if (!head.current) return;
    const observer = new ResizeObserver(look);
    observer.observe(head.current);
    return () => observer.disconnect();
  }, [look]);

  return (
    <div
      ref={head}
      className="px-4 flex items-center justify-between gap-3 narrow:flex-wrap narrow:gap-y-1.5"
    >
      <div className="flex shrink-0 items-center gap-3">
        <div className="flex items-center gap-1">
          <h2 className="text-xs font-medium text-ink-3 uppercase tracking-wide whitespace-nowrap">
            {t("settings.history.title")}
          </h2>
          {/* DanyWhere: the manual's chapter on History. */}
          <ManualHelpButton
            page={MANUAL_PAGES.history}
            chapter={t("manual.chapters.history")}
          />
        </div>
        {/* DanyWhere (V5): compact or detailed. */}
        {onView && <HistoryViewSwitch view={view} onChange={onView} />}
      </div>
      <div className="flex shrink-0 items-center gap-2">
        <HeadButtonView
          name="transcribe"
          onClick={onTranscribeFile}
          label={t("settings.history.transcribeFile")}
          icon={FilePlus}
          showsText={shown.transcribe}
        />
        <HeadButtonView
          name="clear"
          onClick={onClear}
          label={t("settings.history.clear.button")}
          icon={Trash2}
          showsText={shown.clear}
        />
        <HeadButtonView
          name="folder"
          onClick={onOpenFolder}
          label={t("settings.history.openFolder")}
          icon={FolderOpen}
          showsText={shown.folder}
        />
        {/* DanyWhere: the editor's and the settings' windows, apart from what the page itself
            does; a button that begins something new goes before it. */}
        <div aria-hidden="true" className="h-5 border-s border-line" />
        <HeadButtonView
          name="editor"
          onClick={() => void commands.openPage("editor")}
          label={t("editor.name")}
          keys={formatKeyCombination(editorKeys(osType), osType, t)}
          icon={PencilLine}
          showsText={shown.editor}
        />
        <HeadButtonView
          name="settings"
          // As its key does (`lib/windowKeys.ts`).
          onClick={() => void commands.openPage("settings")}
          label={t("sidebar.areas.settings")}
          keys={formatKeyCombination(settingsKeys(osType), osType, t)}
          icon={Settings}
          showsText={shown.settings}
        />
      </div>
    </div>
  );
};
