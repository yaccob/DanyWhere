import React from "react";
import { useTranslation } from "react-i18next";
import { Trash2 } from "lucide-react";
import type { StartKey } from "@/bindings";
import { EndKeyShortcut } from "../end-keys/EndKeyShortcut";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import {
  KEY_ROW_DELETE,
  KEY_ROW_FRAME,
  KEY_ROW_SLOT,
  ProblemLines,
} from "../end-keys/keyRows";
import type { ShownProblem } from "../end-keys/describeEndKeyError";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { useOsType } from "@/hooks/useOsType";
import { removeEndKey, updateEndKey } from "@/lib/endKeys";
import { newStartKey } from "@/lib/startKeys";

interface StartKeysEditorProps {
  /** The start shortcuts, in their order. */
  value: StartKey[];
  /** The changed list. */
  onChange: (next: StartKey[]) => Promise<void> | void;
  /** Whether an entry may go: a start or hold shortcut must stay. */
  removable: boolean;
  /** The grey line beside an entry ("Also a hold shortcut"), if any. */
  hintOf?: (entry: StartKey) => string | null;
  /** What is wrong with an entry, shown under its row. */
  problemsOf?: (entry: StartKey) => ShownProblem[];
  disabled?: boolean;
}

/**
 * DanyWhere: the list of start shortcuts (qa 2026-11-26_1713,
 * "Konzeptvorschlag"; 2026-11-26_1810): each only a key combination, since
 * a start shortcut has no values; click it to record another one. "Add
 * Start Shortcut" records a combination first. A controlled component, as
 * the end shortcuts' editor is. Each is one row in the frame of the other
 * lists' compact rows (sidecar qa
 * 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2): its combination
 * where they show a name, since it has none, its hint beside it, its delete
 * button rightmost, in the same column as theirs (sidecar qa
 * 2026-12-06_0545, question 3); a problem shows under it.
 */
export const StartKeysEditor: React.FC<StartKeysEditorProps> = ({
  value,
  onChange,
  removable,
  hintOf,
  problemsOf,
  disabled = false,
}) => {
  const { t } = useTranslation();
  const osType = useOsType();

  return (
    <div className="flex flex-col divide-y divide-line">
      {value.length > 0 && (
        <ul className="flex flex-col divide-y divide-line">
          {value.map((start) => {
            const keys = formatKeyCombination(start.shortcut, osType, t);
            const hint = hintOf?.(start) ?? null;
            const remove = t("settings.startKeys.delete", { shortcut: keys });
            return (
              <li key={start.id} id={`start-key-row-${start.id}`}>
                <div className={KEY_ROW_FRAME}>
                  <div className="flex min-w-0 flex-1 items-center gap-3 py-1">
                    <span className="shrink-0">
                      <EndKeyShortcut
                        captureId={`start_key:${start.id}`}
                        value={start.shortcut}
                        onChange={(shortcut) =>
                          onChange(updateEndKey(value, start.id, { shortcut }))
                        }
                        hint={t("settings.startKeys.shortcutHint")}
                        compact
                        disabled={disabled}
                      />
                    </span>
                    <span className="min-w-0 text-xs text-ink-3">{hint}</span>
                  </div>
                  <span className={KEY_ROW_SLOT} />
                  <span className={KEY_ROW_SLOT} />
                  <span className={KEY_ROW_SLOT}>
                    <button
                      type="button"
                      disabled={disabled || !removable}
                      onClick={() =>
                        void onChange(removeEndKey(value, start.id))
                      }
                      aria-label={remove}
                      title={
                        removable ? remove : t("settings.startKeys.lastOne")
                      }
                      className={KEY_ROW_DELETE}
                    >
                      <Trash2 className="h-4 w-4" aria-hidden="true" />
                    </button>
                  </span>
                </div>
                <ProblemLines problems={problemsOf?.(start) ?? []} />
              </li>
            );
          })}
        </ul>
      )}
      <div className="px-4 py-3">
        <AddKeyButton
          captureId={(now) => `start_key:start_${now}`}
          label={t("settings.startKeys.add")}
          pressKeys={t("settings.startKeys.addPressKeys")}
          onAdd={(shortcut, now) =>
            onChange([...value, newStartKey(value, shortcut, now)])
          }
          disabled={disabled}
        />
      </div>
    </div>
  );
};
