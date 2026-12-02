// DanyWhere (V5 of the sidecar's
// qa/2026-12-02_2350_einstellungen-struktur-vorschlaege.md): "Compact |
// Detailed" in History's header, as a segmented control of two icons whose
// names say what each view does. Compact: one line per entry, the newest
// open. Detailed: every entry open.
import React from "react";
import { useTranslation } from "react-i18next";
import { Rows2, Rows4 } from "lucide-react";
import type { HistoryView } from "./historyRow";

export const HistoryViewSwitch: React.FC<{
  view: HistoryView;
  onChange: (view: HistoryView) => void;
}> = ({ view, onChange }) => {
  const { t } = useTranslation();
  const options = [
    {
      value: "compact",
      label: t("settings.history.view.compact"),
      Icon: Rows4,
    },
    {
      value: "detailed",
      label: t("settings.history.view.detailed"),
      Icon: Rows2,
    },
  ] as const;
  return (
    <div
      role="group"
      aria-label={t("settings.history.view.label")}
      className="flex items-center gap-0.5 rounded-md border border-line-strong p-0.5"
    >
      {options.map(({ value, label, Icon }) => (
        <button
          key={value}
          type="button"
          aria-pressed={view === value}
          aria-label={label}
          title={label}
          onClick={() => onChange(value)}
          className={`p-1 rounded flex items-center justify-center transition-colors cursor-pointer ${
            view === value
              ? "bg-logo-primary/15 text-logo-primary"
              : "text-ink-3 hover:text-logo-primary"
          }`}
        >
          <Icon width={16} height={16} />
        </button>
      ))}
    </div>
  );
};
