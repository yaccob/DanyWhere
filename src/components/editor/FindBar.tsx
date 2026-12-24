// DanyWhere: the bar of the search in the editor window's sheet, a line of
// its own above the text, so it covers none of it.
import React, { useEffect } from "react";
import { ChevronDown, ChevronUp, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/Input";
import { useOsType } from "@/hooks/useOsType";
import {
  formatKeyCombination,
  isComposingKeyEvent,
} from "@/lib/utils/keyboard";
import { findKeys } from "@/lib/windowKeys";
import type { EditorFind } from "./useEditorFind";

const BarButton: React.FC<{
  label: string;
  keys: string;
  icon: React.ComponentType<{ className?: string }>;
  onClick: () => void;
  disabled?: boolean;
}> = ({ label, keys, icon: Icon, onClick, disabled }) => (
  <button
    type="button"
    aria-label={label}
    title={`${label} (${keys})`}
    onClick={onClick}
    disabled={disabled}
    className="shrink-0 cursor-pointer rounded-md p-1 max-[240px]:p-0.5 text-ink-2 hover:bg-wash hover:text-text focus:outline-hidden focus-visible:ring-2 focus-visible:ring-logo-primary disabled:cursor-not-allowed disabled:opacity-50"
  >
    <Icon className="h-4 w-4" />
  </button>
);

/** `onSystemStep`: the system's own "Undo" or "Redo" came for the field. */
export const FindBar: React.FC<{
  find: EditorFind;
  onSystemStep: (event: Event) => void;
}> = ({ find, onSystemStep }) => {
  const { t } = useTranslation();
  const os = useOsType();
  const { query, places, at, field } = find;
  const all = places.length;
  const count = !query
    ? ""
    : all === 0
      ? t("editor.find.none")
      : at < 0
        ? t("editor.find.all", { all })
        : t("editor.find.at", { at: at + 1, all });

  useEffect(() => {
    const input = field.current;
    input?.addEventListener("beforeinput", onSystemStep);
    return () => input?.removeEventListener("beforeinput", onSystemStep);
  }, [field, onSystemStep]);

  return (
    <div
      ref={find.bar}
      role="search"
      className="flex shrink-0 flex-wrap items-center gap-x-1 gap-y-1.5 max-[240px]:gap-x-0.5"
    >
      <Input
        ref={field}
        type="text"
        dir="auto"
        aria-label={t("editor.find.field")}
        placeholder={t("editor.find.field")}
        title={t("editor.find.field")}
        value={query}
        onChange={(event) => {
          const { inputType = "" } = event.nativeEvent as InputEvent;
          // The system's own step that couldn't be stopped: `onSystemStep`
          // has made the bar's in its place.
          if (inputType.startsWith("history")) return;
          find.seek(event.target.value, inputType);
        }}
        onKeyDown={(event) => {
          if (event.key !== "Enter" || isComposingKeyEvent(event.nativeEvent))
            return;
          event.preventDefault();
          find.step(event.shiftKey ? "previous" : "next");
        }}
        spellCheck={false}
        autoComplete="off"
        // The rest of the line gives the width, not the twenty letters.
        size={1}
        variant="compact"
        className="min-w-12 max-w-md flex-1 select-text"
      />
      <span role="status" className="shrink-0 px-1 text-xs text-ink-2">
        <span className="max-[240px]:sr-only">{count}</span>
      </span>
      {/* The smallest window at 200 % has no room for words. */}
      {query && (
        <span
          aria-hidden="true"
          className="shrink-0 text-xs text-ink-2 min-[241px]:hidden"
        >
          {`${at + 1}/${all}`}
        </span>
      )}
      <BarButton
        label={t("editor.find.previous")}
        keys={formatKeyCombination(findKeys("previous", os), os, t)}
        icon={ChevronUp}
        onClick={() => find.step("previous")}
        disabled={all === 0}
      />
      <BarButton
        label={t("editor.find.next")}
        keys={formatKeyCombination(findKeys("next", os), os, t)}
        icon={ChevronDown}
        onClick={() => find.step("next")}
        disabled={all === 0}
      />
      <BarButton
        label={t("common.close")}
        keys={formatKeyCombination("escape", os, t)}
        icon={X}
        onClick={find.close}
      />
    </div>
  );
};
